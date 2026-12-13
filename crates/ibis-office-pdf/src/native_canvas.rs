// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent adapter — license to be finalized by the project owner.
//! GearPDF 3.2 Actual GPUI GPU Paint Adapter (§5 & §6).
//!
//! Production path:
//! `GearPdfNativeRenderer` -> `GearPdfPageDisplayList` -> `paint_gear_pdf_display_list()` -> GPUI GPU canvas.
//!
//! - Pre-validates every `GearPdfDrawOp` BEFORE painting so unsupported blend modes trigger
//!   clean whole-page fallback without mixing two renderers.
//! - ZERO empty match branches.

use std::collections::HashMap;
use std::sync::Arc;

use gear_pdf::{GearPdfDrawOp, GearPdfPageDisplayList, GearPdfPathSeg};
use gpui_kit::{
    Bounds, ContentMask, Hsla, PathBuilder, Pixels, Point, RenderImage, Rgba, Window, point, px,
    size,
};

fn rgba_with_opacity(rgba: [u8; 4], opacity: f32) -> Hsla {
    let a = ((rgba[3] as f32 / 255.0) * opacity.clamp(0.0, 1.0)).clamp(0.0, 1.0);
    Rgba {
        r: rgba[0] as f32 / 255.0,
        g: rgba[1] as f32 / 255.0,
        b: rgba[2] as f32 / 255.0,
        a,
    }
    .into()
}

fn build_gpui_path(
    segs: &[GearPdfPathSeg],
    origin: Point<Pixels>,
    scale: f32,
    stroke_width: Option<f32>,
) -> Option<gpui_kit::Path<Pixels>> {
    let mut builder = match stroke_width {
        Some(w) => PathBuilder::stroke(px((w * scale).max(0.5))),
        None => PathBuilder::fill(),
    };
    let ox = f32::from(origin.x);
    let oy = f32::from(origin.y);
    let mut has_cmd = false;
    for seg in segs {
        match *seg {
            GearPdfPathSeg::MoveTo(x, y) => {
                builder.move_to(point(px(ox + x * scale), px(oy + y * scale)));
                has_cmd = true;
            }
            GearPdfPathSeg::LineTo(x, y) => {
                builder.line_to(point(px(ox + x * scale), px(oy + y * scale)));
                has_cmd = true;
            }
            GearPdfPathSeg::QuadTo(cx, cy, x, y) => {
                builder.curve_to(
                    point(px(ox + x * scale), px(oy + y * scale)),
                    point(px(ox + cx * scale), px(oy + cy * scale)),
                );
                has_cmd = true;
            }
            GearPdfPathSeg::CurveTo(c1x, c1y, c2x, c2y, x, y) => {
                builder.cubic_bezier_to(
                    point(px(ox + x * scale), px(oy + y * scale)),
                    point(px(ox + c1x * scale), px(oy + c1y * scale)),
                    point(px(ox + c2x * scale), px(oy + c2y * scale)),
                );
                has_cmd = true;
            }
            GearPdfPathSeg::Close => {
                builder.close();
            }
        }
    }
    if !has_cmd {
        return None;
    }
    builder.build().ok()
}

fn rgba_bytes_to_render_image(width: u32, height: u32, rgba: &[u8]) -> Option<Arc<RenderImage>> {
    if width == 0 || height == 0 || rgba.len() != (width as usize) * (height as usize) * 4 {
        return None;
    }
    // GPUI RenderImage expects BGRA pixel order on Windows DirectX.
    let mut bgra = Vec::with_capacity(rgba.len());
    for chunk in rgba.chunks_exact(4) {
        bgra.extend_from_slice(&[chunk[2], chunk[1], chunk[0], chunk[3]]);
    }
    let buf = image::RgbaImage::from_raw(width, height, bgra)?;
    Some(Arc::new(RenderImage::new([image::Frame::new(buf)])))
}

/// Paints a `GearPdfPageDisplayList` directly into a GPUI `Window` (§5 & §6).
///
/// Pre-validates all draw ops before emitting any GPU commands; returns `Err(reason)` if an
/// unsupported blend mode is encountered so the caller cleanly falls back to whole-page legacy
/// rendering without ever mixing native and legacy paint output.
pub fn paint_gear_pdf_display_list(
    dl: &GearPdfPageDisplayList,
    origin: Point<Pixels>,
    scale: f32,
    image_cache: &mut HashMap<(usize, usize), Option<Arc<RenderImage>>>,
    window: &mut Window,
) -> Result<usize, String> {
    // 1. Pre-flight capability check (zero partial/mixed painting!).
    for op in &dl.ops {
        if let GearPdfDrawOp::PushTransparency { blend_mode, .. } = op
            && blend_mode != "Normal"
        {
            return Err(format!(
                "unsupported PDF blend mode '{blend_mode}' — falling back to whole-page legacy renderer"
            ));
        }
    }

    let ox = f32::from(origin.x);
    let oy = f32::from(origin.y);
    let mut opacity_stack: Vec<f32> = vec![1.0];
    let mut clip_stack: Vec<Bounds<Pixels>> = Vec::new();
    let mut painted_ops = 0usize;

    for (op_idx, op) in dl.ops.iter().enumerate() {
        let cur_opacity = *opacity_stack.last().unwrap_or(&1.0);
        let active_mask = clip_stack.last().copied().map(|bounds| ContentMask { bounds });

        match op {
            GearPdfDrawOp::Path {
                segments,
                fill_rgba,
                stroke_rgba,
                stroke_width,
                even_odd: _,
                bounds: _,
            } => {
                window.with_content_mask(active_mask, |window| {
                    if let Some(rgba) = fill_rgba
                        && let Some(path) = build_gpui_path(segments, origin, scale, None)
                    {
                        window.paint_path(path, rgba_with_opacity(*rgba, cur_opacity));
                    }
                    if let Some(rgba) = stroke_rgba
                        && let Some(path) =
                            build_gpui_path(segments, origin, scale, Some(*stroke_width))
                    {
                        window.paint_path(path, rgba_with_opacity(*rgba, cur_opacity));
                    }
                });
                painted_ops += 1;
            }
            GearPdfDrawOp::Glyph {
                unicode: _,
                outline,
                fill_rgba,
                stroke_rgba,
                bounds: _,
                invisible,
            } => {
                if !*invisible {
                    window.with_content_mask(active_mask, |window| {
                        if let Some(rgba) = fill_rgba
                            && let Some(path) = build_gpui_path(outline, origin, scale, None)
                        {
                            window.paint_path(path, rgba_with_opacity(*rgba, cur_opacity));
                        }
                        if let Some(rgba) = stroke_rgba
                            && let Some(path) = build_gpui_path(outline, origin, scale, Some(0.5))
                        {
                            window.paint_path(path, rgba_with_opacity(*rgba, cur_opacity));
                        }
                    });
                }
                painted_ops += 1;
            }
            GearPdfDrawOp::Image {
                width,
                height,
                rgba,
                bounds,
                transform: _,
            } => {
                let key = (dl.page_index, op_idx);
                let img_opt = image_cache
                    .entry(key)
                    .or_insert_with(|| rgba_bytes_to_render_image(*width, *height, rgba))
                    .clone();
                if let Some(img) = img_opt {
                    let x0 = ox + (bounds.llx.min(bounds.urx) as f32) * scale;
                    let y0 = oy + (bounds.lly.min(bounds.ury) as f32) * scale;
                    let w = ((bounds.urx - bounds.llx).abs() as f32) * scale;
                    let h = ((bounds.ury - bounds.lly).abs() as f32) * scale;
                    let dest = Bounds::new(point(px(x0), px(y0)), size(px(w), px(h)));
                    window.with_content_mask(active_mask, |window| {
                        let _ = window.paint_image(
                            dest,
                            dest,
                            gpui_kit::Corners::default(),
                            img,
                            0,
                            false,
                        );
                    });
                }
                painted_ops += 1;
            }
            GearPdfDrawOp::PushClip { bounds } => {
                let x0 = ox + (bounds.llx.min(bounds.urx) as f32) * scale;
                let y0 = oy + (bounds.lly.min(bounds.ury) as f32) * scale;
                let w = ((bounds.urx - bounds.llx).abs() as f32) * scale;
                let h = ((bounds.ury - bounds.lly).abs() as f32) * scale;
                clip_stack.push(Bounds::new(point(px(x0), px(y0)), size(px(w), px(h))));
                painted_ops += 1;
            }
            GearPdfDrawOp::PopClip => {
                clip_stack.pop();
                painted_ops += 1;
            }
            GearPdfDrawOp::PushTransparency { opacity, .. } => {
                opacity_stack.push((cur_opacity * *opacity).clamp(0.0, 1.0));
                painted_ops += 1;
            }
            GearPdfDrawOp::PopTransparency => {
                if opacity_stack.len() > 1 {
                    opacity_stack.pop();
                }
                painted_ops += 1;
            }
        }
    }

    Ok(painted_ops)
}
