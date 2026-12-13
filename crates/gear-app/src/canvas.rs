// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Clean-Room Native GPUI GPU Canvas Painters (`crates/gear-app/src/canvas.rs`).
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO `ibis-*` dependencies.
//! Directly consumes:
//! - `gear_presentation::SlideDisplayList` (PowerPoint Editor & Fullscreen Slideshow)
//! - `gear_pdf::GearPdfPageDisplayList` (GearPDF Native Vector/Glyph/Image Renderer)
//! - `gear_render::PageDisplayList` + `gear_layout::PageLayout` (GearWriter Paginated A4 Canvas)

use std::collections::HashMap;
use std::sync::Arc;

use gear_layout::PageSnapshot;
use gear_pdf::{GearPdfDrawOp, GearPdfPageDisplayList, GearPdfPathSeg};
use gear_presentation::{SlideCanvasCommand, SlideDisplayList};
use gear_render::{PageDisplayList, RenderCommand};
use gpui_kit::{
    Bounds, ContentMask, Corners, Font, FontStyle, FontWeight, Hsla, PathBuilder, Pixels, Point,
    RenderImage, Rgba, SharedString, TextRun, Window, fill, point, px, size,
};
use image::{Frame, RgbaImage};

fn rgba_u8_to_hsla(c: [u8; 4], alpha_mul: f32) -> Hsla {
    let rgba = Rgba {
        r: c[0] as f32 / 255.0,
        g: c[1] as f32 / 255.0,
        b: c[2] as f32 / 255.0,
        a: (c[3] as f32 / 255.0) * alpha_mul.clamp(0.0, 1.0),
    };
    rgba.into()
}

fn rgb24_to_hsla(rgb24: u32, alpha_u8: u8) -> Hsla {
    rgba_u8_to_hsla(
        [
            ((rgb24 >> 16) & 0xFF) as u8,
            ((rgb24 >> 8) & 0xFF) as u8,
            (rgb24 & 0xFF) as u8,
            alpha_u8,
        ],
        1.0,
    )
}

fn build_gpui_path_from_pdf_segs(
    segs: &[GearPdfPathSeg],
    origin: Point<Pixels>,
    scale: f32,
    stroke_width: Option<f32>,
) -> Option<gpui_kit::Path<Pixels>> {
    if segs.is_empty() {
        return None;
    }
    let mut pb = match stroke_width {
        Some(w) => PathBuilder::stroke(px((w * scale).max(0.5))),
        None => PathBuilder::fill(),
    };
    let ox = f32::from(origin.x);
    let oy = f32::from(origin.y);
    let map = |x: f32, y: f32| point(px(ox + x * scale), px(oy + y * scale));
    let mut has_move = false;
    for seg in segs {
        match *seg {
            GearPdfPathSeg::MoveTo(x, y) => {
                pb.move_to(map(x, y));
                has_move = true;
            }
            GearPdfPathSeg::LineTo(x, y) => {
                if has_move {
                    pb.line_to(map(x, y));
                }
            }
            GearPdfPathSeg::QuadTo(cx, cy, x, y) => {
                if has_move {
                    pb.curve_to(map(x, y), map(cx, cy));
                }
            }
            GearPdfPathSeg::CurveTo(c1x, c1y, c2x, c2y, x, y) => {
                if has_move {
                    pb.cubic_bezier_to(map(x, y), map(c1x, c1y), map(c2x, c2y));
                }
            }
            GearPdfPathSeg::Close => {
                if has_move {
                    pb.close();
                }
            }
        }
    }
    pb.build().ok()
}

/// Paints a complete `SlideDisplayList` into exact EMU-scaled GPUI coordinates (§7 & §8).
/// Used identically by both the interactive PowerPoint Canvas and Fullscreen Slideshow!
pub fn paint_slide_display_list(
    dl: &SlideDisplayList,
    selected_shape_id: Option<u32>,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) {
    let slide_w_emu = dl.slide_size_emu.width.0.max(1) as f32;
    let slide_h_emu = dl.slide_size_emu.height.0.max(1) as f32;
    let bw = f32::from(bounds.size.width).max(1.0);
    let bh = f32::from(bounds.size.height).max(1.0);
    let scale = (bw / slide_w_emu).min(bh / slide_h_emu);
    let rendered_w = slide_w_emu * scale;
    let rendered_h = slide_h_emu * scale;
    let ox = f32::from(bounds.origin.x) + (bw - rendered_w) * 0.5;
    let oy = f32::from(bounds.origin.y) + (bh - rendered_h) * 0.5;

    let slide_rect = Bounds {
        origin: point(px(ox), px(oy)),
        size: size(px(rendered_w), px(rendered_h)),
    };
    // Subtle elevation shadow + white default slide backdrop
    window.paint_quad(
        fill(
            Bounds {
                origin: point(px(ox + 2.0), px(oy + 4.0)),
                size: size(px(rendered_w), px(rendered_h)),
            },
            rgba_u8_to_hsla([15, 23, 42, 32], 1.0),
        )
        .corner_radii(px(4.0)),
    );
    window.paint_quad(
        fill(slide_rect, rgba_u8_to_hsla([255, 255, 255, 255], 1.0))
            .border_widths(px(1.0))
            .border_color(rgba_u8_to_hsla([203, 213, 225, 255], 1.0)),
    );

    window.with_content_mask(Some(ContentMask { bounds: slide_rect }), |window| {
        for cmd in &dl.commands {
            match cmd {
                SlideCanvasCommand::Background { color_rgba, .. } => {
                    window.paint_quad(fill(slide_rect, rgba_u8_to_hsla(*color_rgba, 1.0)));
                }
                SlideCanvasCommand::FillRect {
                    xml_shape_id,
                    rect_emu,
                    rgba,
                    ..
                } => {
                    let r = Bounds {
                        origin: point(
                            px(ox + rect_emu.x.0 as f32 * scale),
                            px(oy + rect_emu.y.0 as f32 * scale),
                        ),
                        size: size(
                            px((rect_emu.width.0 as f32 * scale).max(1.0)),
                            px((rect_emu.height.0 as f32 * scale).max(1.0)),
                        ),
                    };
                    let mut q = fill(r, rgba_u8_to_hsla(*rgba, 1.0));
                    if selected_shape_id == Some(*xml_shape_id) {
                        q = q
                            .border_widths(px(2.0))
                            .border_color(rgba_u8_to_hsla([234, 88, 12, 255], 1.0));
                    }
                    window.paint_quad(q);
                }
                SlideCanvasCommand::StrokeRect {
                    rect_emu,
                    stroke_width_emu,
                    rgba,
                    ..
                } => {
                    let r = Bounds {
                        origin: point(
                            px(ox + rect_emu.x.0 as f32 * scale),
                            px(oy + rect_emu.y.0 as f32 * scale),
                        ),
                        size: size(
                            px((rect_emu.width.0 as f32 * scale).max(1.0)),
                            px((rect_emu.height.0 as f32 * scale).max(1.0)),
                        ),
                    };
                    let sw = (*stroke_width_emu as f32 * scale).max(1.0);
                    window.paint_quad(
                        fill(r, rgba_u8_to_hsla([0, 0, 0, 0], 0.0))
                            .border_widths(px(sw))
                            .border_color(rgba_u8_to_hsla(*rgba, 1.0)),
                    );
                }
                SlideCanvasCommand::DrawConnector { rect_emu, rgba, .. } => {
                    let x0 = ox + rect_emu.x.0 as f32 * scale;
                    let y0 = oy + rect_emu.y.0 as f32 * scale;
                    let x1 = x0 + rect_emu.width.0 as f32 * scale;
                    let y1 = y0 + rect_emu.height.0 as f32 * scale;
                    let mut pb = PathBuilder::stroke(px(1.5));
                    pb.move_to(point(px(x0), px(y0)));
                    pb.line_to(point(px(x1), px(y1)));
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, rgba_u8_to_hsla(*rgba, 1.0));
                    }
                }
                SlideCanvasCommand::DrawPicture {
                    xml_shape_id,
                    rect_emu,
                    ..
                } => {
                    let r = Bounds {
                        origin: point(
                            px(ox + rect_emu.x.0 as f32 * scale),
                            px(oy + rect_emu.y.0 as f32 * scale),
                        ),
                        size: size(
                            px((rect_emu.width.0 as f32 * scale).max(1.0)),
                            px((rect_emu.height.0 as f32 * scale).max(1.0)),
                        ),
                    };
                    window.paint_quad(
                        fill(r, rgba_u8_to_hsla([226, 232, 240, 200], 1.0))
                            .border_widths(px(if selected_shape_id == Some(*xml_shape_id) {
                                2.0
                            } else {
                                1.0
                            }))
                            .border_color(rgba_u8_to_hsla([100, 116, 139, 255], 1.0)),
                    );
                }
                SlideCanvasCommand::DrawTextRun {
                    xml_shape_id,
                    rect_emu,
                    text,
                    font_family,
                    font_size_half_pt,
                    bold,
                    italic,
                    rgba,
                    ..
                } => {
                    if text.is_empty() {
                        continue;
                    }
                    let rx = ox + rect_emu.x.0 as f32 * scale;
                    let ry = oy + rect_emu.y.0 as f32 * scale;
                    let rw = (rect_emu.width.0 as f32 * scale).max(1.0);
                    let rh = (rect_emu.height.0 as f32 * scale).max(1.0);
                    if selected_shape_id == Some(*xml_shape_id) {
                        window.paint_quad(
                            fill(
                                Bounds {
                                    origin: point(px(rx - 2.0), px(ry - 2.0)),
                                    size: size(px(rw + 4.0), px(rh + 4.0)),
                                },
                                rgba_u8_to_hsla([234, 88, 12, 20], 1.0),
                            )
                            .border_widths(px(1.0))
                            .border_color(rgba_u8_to_hsla([234, 88, 12, 180], 1.0)),
                        );
                    }
                    // 1 half-point = 6,350 EMU -> scale to screen pixels
                    let font_px = ((*font_size_half_pt as f32) * 6_350.0 * scale).clamp(8.0, 160.0);
                    let run = TextRun {
                        len: text.len(),
                        font: Font {
                            family: SharedString::from(font_family.clone()),
                            weight: if *bold {
                                FontWeight::BOLD
                            } else {
                                FontWeight::NORMAL
                            },
                            style: if *italic {
                                FontStyle::Italic
                            } else {
                                FontStyle::Normal
                            },
                            ..Default::default()
                        },
                        color: rgba_u8_to_hsla(*rgba, 1.0),
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let shaped = window.text_system().shape_line(
                        SharedString::from(text.clone()),
                        px(font_px),
                        &[run],
                        None,
                    );
                    let _ = shaped.paint(
                        point(px(rx), px(ry)),
                        px(rh.max(font_px * 1.15)),
                        gpui_kit::TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }
            }
        }
    });
}

/// Paints a `GearPdfPageDisplayList` (vector paths, glyph outlines, RGBA images, clips, transparency)
/// directly onto GPUI GPU canvas with ZERO `ibis-pdf` dependencies (§9)!
pub fn paint_gear_pdf_display_list(
    dl: &GearPdfPageDisplayList,
    bounds: Bounds<Pixels>,
    window: &mut Window,
) {
    let pw_pt = dl.width_pt.max(1.0);
    let ph_pt = dl.height_pt.max(1.0);
    let bw = f32::from(bounds.size.width).max(1.0);
    let bh = f32::from(bounds.size.height).max(1.0);
    let scale = (bw / pw_pt).min(bh / ph_pt);
    let rendered_w = pw_pt * scale;
    let rendered_h = ph_pt * scale;
    let ox = f32::from(bounds.origin.x) + (bw - rendered_w) * 0.5;
    let oy = f32::from(bounds.origin.y) + (bh - rendered_h) * 0.5;
    let origin = point(px(ox), px(oy));
    let page_rect = Bounds {
        origin,
        size: size(px(rendered_w), px(rendered_h)),
    };

    // White PDF paper sheet + soft border
    window.paint_quad(
        fill(page_rect, rgba_u8_to_hsla([255, 255, 255, 255], 1.0))
            .border_widths(px(1.0))
            .border_color(rgba_u8_to_hsla([203, 213, 225, 255], 1.0)),
    );

    let mut opacity_stack: Vec<f32> = vec![1.0];
    let mut clip_stack: Vec<Bounds<Pixels>> = vec![page_rect];

    for op in &dl.ops {
        let cur_alpha = *opacity_stack.last().unwrap_or(&1.0);
        let cur_clip = *clip_stack.last().unwrap_or(&page_rect);
        match op {
            GearPdfDrawOp::PushTransparency { opacity, .. } => {
                opacity_stack.push((cur_alpha * opacity.clamp(0.0, 1.0)).clamp(0.0, 1.0));
            }
            GearPdfDrawOp::PopTransparency => {
                if opacity_stack.len() > 1 {
                    opacity_stack.pop();
                }
            }
            GearPdfDrawOp::PushClip { bounds: cb } => {
                let next = Bounds {
                    origin: point(px(ox + cb.llx as f32 * scale), px(oy + cb.lly as f32 * scale)),
                    size: size(
                        px(((cb.urx - cb.llx).max(0.0) as f32) * scale),
                        px(((cb.ury - cb.lly).max(0.0) as f32) * scale),
                    ),
                };
                clip_stack.push(cur_clip.intersect(&next));
            }
            GearPdfDrawOp::PopClip => {
                if clip_stack.len() > 1 {
                    clip_stack.pop();
                }
            }
            GearPdfDrawOp::Path {
                segments,
                fill_rgba,
                stroke_rgba,
                stroke_width,
                ..
            } => {
                window.with_content_mask(Some(ContentMask { bounds: cur_clip }), |window| {
                    if let Some(rgba) = fill_rgba {
                        if let Some(p) = build_gpui_path_from_pdf_segs(segments, origin, scale, None)
                        {
                            window.paint_path(p, rgba_u8_to_hsla(*rgba, cur_alpha));
                        }
                    }
                    if let Some(rgba) = stroke_rgba {
                        if let Some(p) = build_gpui_path_from_pdf_segs(
                            segments,
                            origin,
                            scale,
                            Some(*stroke_width),
                        ) {
                            window.paint_path(p, rgba_u8_to_hsla(*rgba, cur_alpha));
                        }
                    }
                });
            }
            GearPdfDrawOp::Glyph {
                outline,
                fill_rgba,
                stroke_rgba,
                invisible,
                ..
            } => {
                if *invisible {
                    continue;
                }
                window.with_content_mask(Some(ContentMask { bounds: cur_clip }), |window| {
                    if let Some(rgba) = fill_rgba {
                        if let Some(p) = build_gpui_path_from_pdf_segs(outline, origin, scale, None)
                        {
                            window.paint_path(p, rgba_u8_to_hsla(*rgba, cur_alpha));
                        }
                    }
                    if let Some(rgba) = stroke_rgba {
                        if let Some(p) =
                            build_gpui_path_from_pdf_segs(outline, origin, scale, Some(0.5))
                        {
                            window.paint_path(p, rgba_u8_to_hsla(*rgba, cur_alpha));
                        }
                    }
                });
            }
            GearPdfDrawOp::Image {
                width,
                height,
                rgba,
                bounds: ib,
                ..
            } => {
                let expected = (*width as usize)
                    .checked_mul(*height as usize)
                    .and_then(|pxs| pxs.checked_mul(4));
                if expected != Some(rgba.len()) || *width == 0 || *height == 0 {
                    continue;
                }
                // Convert RGBA -> BGRA for GPUI RenderImage on Windows
                let mut bgra = rgba.clone();
                for chunk in bgra.chunks_exact_mut(4) {
                    chunk.swap(0, 2);
                }
                if let Some(img_buf) = RgbaImage::from_raw(*width, *height, bgra) {
                    let render_img = Arc::new(RenderImage::new(vec![Frame::new(img_buf)]));
                    let dest = Bounds {
                        origin: point(px(ox + ib.llx as f32 * scale), px(oy + ib.lly as f32 * scale)),
                        size: size(
                            px(((ib.urx - ib.llx).max(1.0) as f32) * scale),
                            px(((ib.ury - ib.lly).max(1.0) as f32) * scale),
                        ),
                    };
                    window.with_content_mask(Some(ContentMask { bounds: cur_clip }), |window| {
                        let _ = window.paint_image(
                            dest,
                            dest,
                            Corners::default(),
                            render_img,
                            0,
                            false,
                        );
                    });
                }
            }
        }
    }
}

/// Paints a paginated GearWriter A4 page using `gear_render::PageDisplayList` + `gear_layout::PageSnapshot`
/// at exact EMU page coordinates (ZERO hardcoded `take(60)` block truncation, §5)!
pub fn paint_word_page(
    dl: &PageDisplayList,
    page: &PageSnapshot,
    para_texts: &HashMap<usize, String>,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) {
    let page_w_emu = page.geometry.page_size.width.0.max(1) as f32;
    let page_h_emu = page.geometry.page_size.height.0.max(1) as f32;
    let bw = f32::from(bounds.size.width).max(1.0);
    let bh = f32::from(bounds.size.height).max(1.0);
    let scale = (bw / page_w_emu).min(bh / page_h_emu);
    let rendered_w = page_w_emu * scale;
    let rendered_h = page_h_emu * scale;
    let ox = f32::from(bounds.origin.x) + (bw - rendered_w) * 0.5;
    let oy = f32::from(bounds.origin.y) + (bh - rendered_h) * 0.5;

    let page_rect = Bounds {
        origin: point(px(ox), px(oy)),
        size: size(px(rendered_w), px(rendered_h)),
    };
    window.paint_quad(
        fill(page_rect, rgba_u8_to_hsla([255, 255, 255, 255], 1.0))
            .border_widths(px(1.0))
            .border_color(rgba_u8_to_hsla([203, 213, 225, 255], 1.0)),
    );

    // 1. Paint rectangles, borders, and text decorations from `gear-render::PageDisplayList`
    window.with_content_mask(Some(ContentMask { bounds: page_rect }), |window| {
        for cmd in &dl.commands {
            match cmd {
                RenderCommand::DrawRectangle {
                    rect_emu,
                    fill_color,
                    alpha_u8,
                    ..
                } => {
                    let r = Bounds {
                        origin: point(
                            px(ox + rect_emu.x.0 as f32 * scale),
                            px(oy + rect_emu.y.0 as f32 * scale),
                        ),
                        size: size(
                            px((rect_emu.width.0 as f32 * scale).max(1.0)),
                            px((rect_emu.height.0 as f32 * scale).max(1.0)),
                        ),
                    };
                    window.paint_quad(fill(r, rgb24_to_hsla(fill_color.0, *alpha_u8)));
                }
                RenderCommand::DrawBorder {
                    x0_emu,
                    y0_emu,
                    x1_emu,
                    y1_emu,
                    thickness_emu,
                    color,
                    ..
                } => {
                    let mut pb = PathBuilder::stroke(px((*thickness_emu).0 as f32 * scale).max(px(0.75)));
                    pb.move_to(point(
                        px(ox + x0_emu.0 as f32 * scale),
                        px(oy + y0_emu.0 as f32 * scale),
                    ));
                    pb.line_to(point(
                        px(ox + x1_emu.0 as f32 * scale),
                        px(oy + y1_emu.0 as f32 * scale),
                    ));
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, rgb24_to_hsla(color.0, 255));
                    }
                }
                RenderCommand::DrawTextDecoration {
                    rect_emu, color, ..
                } => {
                    let r = Bounds {
                        origin: point(
                            px(ox + rect_emu.x.0 as f32 * scale),
                            px(oy + rect_emu.y.0 as f32 * scale),
                        ),
                        size: size(
                            px((rect_emu.width.0 as f32 * scale).max(1.0)),
                            px((rect_emu.height.0 as f32 * scale).max(1.0)),
                        ),
                    };
                    window.paint_quad(fill(r, rgb24_to_hsla(color.0, 255)));
                }
                _ => {}
            }
        }

        // 2. Paint positioned laid-out lines from `gear-layout::PageSnapshot`
        for frag in &page.paragraphs {
            let Some(full_text) = para_texts.get(&frag.source_index) else {
                continue;
            };
            for line in &frag.lines {
                let start = line.byte_start.min(full_text.len());
                let end = line.byte_end.min(full_text.len());
                if start >= end || !full_text.is_char_boundary(start) || !full_text.is_char_boundary(end) {
                    continue;
                }
                let slice = &full_text[start..end];
                if slice.is_empty() {
                    continue;
                }
                let lx = ox + (frag.rect_emu.x.0 + line.x_offset_emu.0) as f32 * scale;
                let ly = oy + (frag.rect_emu.y.0 + line.y_offset_emu.0) as f32 * scale;
                let lh = (line.height_emu.0 as f32 * scale).max(10.0);
                let font_px = (lh * 0.78).clamp(8.0, 96.0);
                let run = TextRun {
                    len: slice.len(),
                    font: Font {
                        family: SharedString::new_static("Times New Roman"),
                        weight: FontWeight::NORMAL,
                        style: FontStyle::Normal,
                        ..Default::default()
                    },
                    color: rgba_u8_to_hsla([15, 23, 42, 255], 1.0),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped = window.text_system().shape_line(
                    SharedString::from(slice.to_string()),
                    px(font_px),
                    &[run],
                    None,
                );
                let _ = shaped.paint(
                    point(px(lx), px(ly)),
                    px(lh),
                    gpui_kit::TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
        }
    });
}
