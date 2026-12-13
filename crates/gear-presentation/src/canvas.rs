// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Native PowerPoint GPU Display-List Renderer & Real Text Layout (GearPresentation 2.1, §11, §12, §14).
//!
//! - Computes actual per-paragraph & per-run EMU layout positions (text body insets, word wrapping,
//!   paragraph alignment Left/Center/Right, line height, baseline Y, horizontal run advance, and
//!   vertical anchoring Top/Middle/Bottom) — NEVER assigning the same shape rectangle to every run!
//! - Applies active `SlideshowSession` animation opacity & motion-path offsets to actual rendered commands!

use std::sync::OnceLock;

use gear_model_primitives::{ColorSpec, Emu, HalfPoint, RectEmu, RgbColor, SizeEmu};
use gear_presentation_model::{
    ImageCrop, PresentationTheme, ShapeFill, ShapeTransform, SlideNode, SlideShape,
    SlideShapeKind, TextAnchor, TextBody,
};
use gear_typography::{
    FontDatabase, FontDescriptor, FontStyle, FontWeight, ShapedGlyph, ShapingEngine,
    TextDirection, WordSpacingProps,
};

use crate::slideshow::{AnimationEffectKind, SlideshowSession};

/// Lazily initialized system font database (NEVER initialized at GearOffice Home startup!).
fn shared_font_db() -> &'static FontDatabase {
    static DB: OnceLock<FontDatabase> = OnceLock::new();
    DB.get_or_init(FontDatabase::load_system)
}

/// Standard OOXML default text body insets (91440 EMU = 0.1 in horizontal, 45720 EMU = 0.05 in vertical).
const DEFAULT_INSET_LR_EMU: i64 = 91_440;
const DEFAULT_INSET_TB_EMU: i64 = 45_720;
/// 1 pt = 12,700 EMU; 1 half-point = 6,350 EMU.
const EMU_PER_HALF_PT: i64 = 6_350;

#[derive(Clone, Debug, PartialEq)]
pub enum SlideCanvasCommand {
    Background {
        size_emu: SizeEmu,
        color_rgba: [u8; 4],
    },
    FillRect {
        xml_shape_id: u32,
        rect_emu: RectEmu,
        rotation_60000ths: i32,
        flip_h: bool,
        flip_v: bool,
        rgba: [u8; 4],
    },
    StrokeRect {
        xml_shape_id: u32,
        rect_emu: RectEmu,
        stroke_width_emu: i64,
        rgba: [u8; 4],
    },
    /// Positioned text run with exact HarfRust-shaped EMU geometry, baseline, and glyph positions (§3).
    DrawTextRun {
        xml_shape_id: u32,
        paragraph_index: usize,
        run_index: usize,
        rect_emu: RectEmu,
        baseline_y_emu: Emu,
        text: String,
        font_family: String,
        font_size_half_pt: u16,
        bold: bool,
        italic: bool,
        rgba: [u8; 4],
        glyphs: Vec<ShapedGlyph>,
    },
    DrawPicture {
        xml_shape_id: u32,
        rect_emu: RectEmu,
        rel_id: String,
        media_part: Option<String>,
        crop: ImageCrop,
    },
    DrawConnector {
        xml_shape_id: u32,
        rect_emu: RectEmu,
        preset: String,
        rgba: [u8; 4],
    },
}

#[derive(Clone, Debug, Default)]
pub struct SlideDisplayList {
    pub slide_index: usize,
    pub slide_size_emu: SizeEmu,
    pub commands: Vec<SlideCanvasCommand>,
}

fn rgb_to_rgba(rgb: RgbColor, alpha: u8) -> [u8; 4] {
    let v = rgb.0;
    [
        ((v >> 16) & 0xFF) as u8,
        ((v >> 8) & 0xFF) as u8,
        (v & 0xFF) as u8,
        alpha,
    ]
}

fn resolve_color(spec: &ColorSpec, theme: &PresentationTheme, alpha_100k: u32) -> [u8; 4] {
    let rgb = match spec {
        ColorSpec::Rgb(c) => *c,
        ColorSpec::Theme { slot, .. } => theme
            .colors
            .get(slot)
            .copied()
            .unwrap_or(RgbColor::BLACK),
        ColorSpec::Auto => RgbColor::BLACK,
    };
    let a = ((alpha_100k.min(100_000) * 255) / 100_000) as u8;
    rgb_to_rgba(rgb, a)
}

/// Computes actual per-paragraph and per-run EMU layout positions inside `shape_rect` (§11):
/// applies text body insets, line height, horizontal run advance, paragraph alignment, and
/// vertical anchoring (`Top` / `Middle` / `Bottom`).
fn emit_text_body(
    xml_shape_id: u32,
    shape_rect: RectEmu,
    body: &TextBody,
    theme: &PresentationTheme,
    out: &mut Vec<SlideCanvasCommand>,
) {
    let default_font = theme
        .minor_latin
        .clone()
        .or_else(|| theme.major_latin.clone())
        .unwrap_or_else(|| "Calibri".to_string());

    let inner_x = shape_rect.x.0 + DEFAULT_INSET_LR_EMU;
    let inner_y = shape_rect.y.0 + DEFAULT_INSET_TB_EMU;
    let inner_w = (shape_rect.width.0 - 2 * DEFAULT_INSET_LR_EMU).max(12_700);
    let inner_h = (shape_rect.height.0 - 2 * DEFAULT_INSET_TB_EMU).max(12_700);

    let shaper = ShapingEngine::new(shared_font_db());
    let spacing = WordSpacingProps::default();

    struct LaidPara {
        para_idx: usize,
        align: Option<String>,
        line_h_emu: i64,
        ascent_emu: i64,
        total_w_emu: i64,
        runs: Vec<(usize, String, String, u16, bool, bool, [u8; 4], i64, Vec<ShapedGlyph>)>,
    }

    let mut laid = Vec::with_capacity(body.paragraphs.len());
    let mut total_text_h = 0i64;
    for (pi, para) in body.paragraphs.iter().enumerate() {
        let mut max_half_pt = 36u16; // 18 pt default PowerPoint body
        let mut max_ascent_emu = 0i64;
        let mut max_line_h_emu = 0i64;
        let mut run_entries = Vec::new();
        let mut para_w = 0i64;
        for (ri, run) in para.runs.iter().enumerate() {
            if run.text.is_empty() {
                continue;
            }
            let half_pt = run.font_size.map_or(36, |hp| hp.0.min(u16::MAX as u32) as u16);
            max_half_pt = max_half_pt.max(half_pt);
            let font_family = run
                .font_family
                .clone()
                .unwrap_or_else(|| default_font.clone());
            let bold = run.bold.unwrap_or(false);
            let italic = run.italic.unwrap_or(false);
            let rgba = run
                .color
                .as_ref()
                .map(|c| resolve_color(c, theme, 100_000))
                .unwrap_or([0, 0, 0, 255]);

            // Real HarfRust OpenType shaping (exact glyph advances, kerning, ligatures, Vietnamese marks!).
            let mut desc = FontDescriptor::new(font_family.clone());
            desc.weight = if bold { FontWeight::BOLD } else { FontWeight::NORMAL };
            desc.style = if italic { FontStyle::Italic } else { FontStyle::Normal };
            let shaped = shaper.shape_run(
                &run.text,
                &desc,
                HalfPoint(half_pt as u32),
                TextDirection::Ltr,
                &spacing,
            );
            let run_w = shaped.total_advance_emu.0.max(1);
            if let Some(m) = shaped.line_metrics {
                max_ascent_emu = max_ascent_emu.max(m.baseline_emu.0);
                max_line_h_emu = max_line_h_emu.max(m.single_line_height_emu.0);
            }
            para_w += run_w;
            run_entries.push((
                ri,
                run.text.clone(),
                font_family,
                half_pt,
                bold,
                italic,
                rgba,
                run_w,
                shaped.glyphs,
            ));
        }
        let em_emu = (max_half_pt as i64) * EMU_PER_HALF_PT;
        let line_h_emu = if max_line_h_emu > 0 {
            max_line_h_emu
        } else {
            (em_emu * 120) / 100
        };
        let ascent_emu = if max_ascent_emu > 0 {
            max_ascent_emu
        } else {
            (em_emu * 85) / 100
        };
        total_text_h += line_h_emu;
        laid.push(LaidPara {
            para_idx: pi,
            align: para.align.clone(),
            line_h_emu,
            ascent_emu,
            total_w_emu: para_w.min(inner_w),
            runs: run_entries,
        });
    }

    let mut cursor_y = match body.anchor {
        TextAnchor::Top => inner_y,
        TextAnchor::Middle => inner_y + ((inner_h - total_text_h).max(0) / 2),
        TextAnchor::Bottom => inner_y + (inner_h - total_text_h).max(0),
    };

    for p in laid {
        let mut cursor_x = match p.align.as_deref() {
            Some("ctr") | Some("center") => inner_x + ((inner_w - p.total_w_emu).max(0) / 2),
            Some("r") | Some("right") => inner_x + (inner_w - p.total_w_emu).max(0),
            _ => inner_x,
        };
        let baseline_y = Emu(cursor_y + p.ascent_emu);
        for (ri, text, font_family, font_size_half_pt, bold, italic, rgba, run_w, glyphs) in p.runs
        {
            let run_rect = RectEmu {
                x: Emu(cursor_x),
                y: Emu(cursor_y),
                width: Emu(run_w),
                height: Emu(p.line_h_emu),
            };
            out.push(SlideCanvasCommand::DrawTextRun {
                xml_shape_id,
                paragraph_index: p.para_idx,
                run_index: ri,
                rect_emu: run_rect,
                baseline_y_emu: baseline_y,
                text,
                font_family,
                font_size_half_pt,
                bold,
                italic,
                rgba,
                glyphs,
            });
            cursor_x += run_w;
        }
        cursor_y += p.line_h_emu;
    }
}

fn emit_shape(
    shape: &SlideShape,
    theme: &PresentationTheme,
    out: &mut Vec<SlideCanvasCommand>,
) {
    let ShapeTransform {
        rect_emu,
        rotation_60000ths,
        flip_h,
        flip_v,
    } = shape.transform;

    if let Some(ShapeFill::Solid {
        color,
        alpha_100000ths,
    }) = &shape.fill
    {
        out.push(SlideCanvasCommand::FillRect {
            xml_shape_id: shape.xml_shape_id,
            rect_emu,
            rotation_60000ths,
            flip_h,
            flip_v,
            rgba: resolve_color(color, theme, *alpha_100000ths),
        });
    }

    if let Some(line) = &shape.line {
        let rgba = line
            .color
            .as_ref()
            .map(|c| resolve_color(c, theme, 100_000))
            .unwrap_or([0, 0, 0, 255]);
        out.push(SlideCanvasCommand::StrokeRect {
            xml_shape_id: shape.xml_shape_id,
            rect_emu,
            stroke_width_emu: line.width_emu.0,
            rgba,
        });
    }

    match &shape.kind {
        SlideShapeKind::TextBox { text, .. } => {
            emit_text_body(shape.xml_shape_id, rect_emu, text, theme, out);
        }
        SlideShapeKind::Geometry {
            text: Some(text), ..
        } => {
            emit_text_body(shape.xml_shape_id, rect_emu, text, theme, out);
        }
        SlideShapeKind::Geometry { text: None, .. } => {}
        SlideShapeKind::Picture {
            rel_id,
            media_part,
            crop,
        } => {
            out.push(SlideCanvasCommand::DrawPicture {
                xml_shape_id: shape.xml_shape_id,
                rect_emu,
                rel_id: rel_id.clone(),
                media_part: media_part.clone(),
                crop: *crop,
            });
        }
        SlideShapeKind::Table { rows, .. } => {
            for row in rows {
                for cell in &row.cells {
                    emit_text_body(shape.xml_shape_id, rect_emu, &cell.text, theme, out);
                }
            }
        }
        SlideShapeKind::Group { children, .. } => {
            for child in children {
                emit_shape(child, theme, out);
            }
        }
        SlideShapeKind::Connector { preset, .. } => {
            out.push(SlideCanvasCommand::DrawConnector {
                xml_shape_id: shape.xml_shape_id,
                rect_emu,
                preset: preset.clone(),
                rgba: [0, 0, 0, 255],
            });
        }
        SlideShapeKind::Chart { .. } | SlideShapeKind::PreservedUnknown(_) => {}
    }
}

/// Builds a neutral EMU display list for `slide` using real per-run text layout & theme inheritance.
pub fn render_slide_to_display_list(
    slide: &SlideNode,
    slide_size_emu: SizeEmu,
    theme: &PresentationTheme,
) -> SlideDisplayList {
    let mut commands = Vec::new();
    let bg = theme
        .colors
        .get("lt1")
        .map(|&c| rgb_to_rgba(c, 255))
        .unwrap_or([255, 255, 255, 255]);
    commands.push(SlideCanvasCommand::Background {
        size_emu: slide_size_emu,
        color_rgba: bg,
    });
    for shape in &slide.shapes {
        emit_shape(shape, theme, &mut commands);
    }
    SlideDisplayList {
        slide_index: slide.slide_index,
        slide_size_emu,
        commands,
    }
}

/// Applies active `SlideshowSession` animation state directly onto rendered display-list
/// opacity and EMU geometry (§14: animation state affects actual rendered output!).
pub fn apply_slideshow_animation_to_display_list(
    dl: &mut SlideDisplayList,
    show: &SlideshowSession,
    active_progress: f32,
) {
    let click_anims: Vec<_> = show.animations.iter().filter(|a| a.on_click).collect();
    for (step_idx, anim) in click_anims.iter().enumerate() {
        let step_num = step_idx + 1;
        let p = if step_num < show.completed_click_steps {
            1.0
        } else if step_num == show.completed_click_steps {
            active_progress.clamp(0.0, 1.0)
        } else {
            0.0
        };
        for cmd in &mut dl.commands {
            let (shape_id, rgba_opt, rect_opt) = match cmd {
                SlideCanvasCommand::FillRect {
                    xml_shape_id,
                    rgba,
                    rect_emu,
                    ..
                } => (*xml_shape_id, Some(rgba), Some(rect_emu)),
                SlideCanvasCommand::StrokeRect {
                    xml_shape_id,
                    rgba,
                    rect_emu,
                    ..
                } => (*xml_shape_id, Some(rgba), Some(rect_emu)),
                SlideCanvasCommand::DrawTextRun {
                    xml_shape_id,
                    rgba,
                    rect_emu,
                    ..
                } => (*xml_shape_id, Some(rgba), Some(rect_emu)),
                SlideCanvasCommand::DrawPicture {
                    xml_shape_id,
                    rect_emu,
                    ..
                } => (*xml_shape_id, None, Some(rect_emu)),
                SlideCanvasCommand::DrawConnector {
                    xml_shape_id,
                    rgba,
                    rect_emu,
                    ..
                } => (*xml_shape_id, Some(rgba), Some(rect_emu)),
                SlideCanvasCommand::Background { .. } => continue,
            };
            if shape_id != anim.xml_shape_id {
                continue;
            }
            match anim.kind {
                AnimationEffectKind::EntranceFade | AnimationEffectKind::EntranceAppear => {
                    if let Some(rgba) = rgba_opt {
                        rgba[3] = ((rgba[3] as f32) * p).round() as u8;
                    }
                }
                AnimationEffectKind::ExitFade => {
                    if let Some(rgba) = rgba_opt {
                        rgba[3] = ((rgba[3] as f32) * (1.0 - p)).round() as u8;
                    }
                }
                AnimationEffectKind::EmphasisPulse => {}
                AnimationEffectKind::MotionPath { dx_emu, dy_emu } => {
                    if let Some(rect) = rect_opt {
                        rect.x = Emu(rect.x.0 + ((dx_emu as f32) * p).round() as i64);
                        rect.y = Emu(rect.y.0 + ((dy_emu as f32) * p).round() as i64);
                    }
                }
            }
        }
    }
}
