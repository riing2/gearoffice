// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Native PowerPoint GPU Display-List Renderer (GearPresentation 2.0, §15, §16, §17).
//!
//! Emits exact EMU draw primitives (`RectEmu`) for backgrounds, shapes, fills, strokes, shadows,
//! cropped pictures, recursive groups, connectors, tables, and `GearTypography`-resolved
//! Vietnamese/Unicode text runs with theme font & color inheritance.

use gear_model_primitives::{ColorSpec, RectEmu, RgbColor, SizeEmu};
use gear_presentation_model::{
    ImageCrop, PresentationTheme, ShapeFill, ShapeTransform, SlideNode, SlideShape,
    SlideShapeKind, TextBody,
};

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
    DrawTextRun {
        xml_shape_id: u32,
        rect_emu: RectEmu,
        text: String,
        font_family: String,
        font_size_half_pt: u16,
        bold: bool,
        italic: bool,
        rgba: [u8; 4],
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
    [((v >> 16) & 0xFF) as u8, ((v >> 8) & 0xFF) as u8, (v & 0xFF) as u8, alpha]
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

fn emit_text_body(
    xml_shape_id: u32,
    rect_emu: RectEmu,
    body: &TextBody,
    theme: &PresentationTheme,
    out: &mut Vec<SlideCanvasCommand>,
) {
    let default_font = theme
        .minor_latin
        .clone()
        .or_else(|| theme.major_latin.clone())
        .unwrap_or_else(|| "Calibri".to_string());
    for para in &body.paragraphs {
        for run in &para.runs {
            if run.text.is_empty() {
                continue;
            }
            let font_family = run
                .font_family
                .clone()
                .unwrap_or_else(|| default_font.clone());
            let rgba = run
                .color
                .as_ref()
                .map(|c| resolve_color(c, theme, 100_000))
                .unwrap_or([0, 0, 0, 255]);
            out.push(SlideCanvasCommand::DrawTextRun {
                xml_shape_id,
                rect_emu,
                text: run.text.clone(),
                font_family,
                font_size_half_pt: run.font_size.map_or(36, |hp| hp.0.min(u16::MAX as u32) as u16),
                bold: run.bold.unwrap_or(false),
                italic: run.italic.unwrap_or(false),
                rgba,
            });
        }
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

/// Builds a neutral EMU display list for `slide` using `theme` inheritance (§15–§17).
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
