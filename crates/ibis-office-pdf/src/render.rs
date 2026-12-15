// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc. and masanork (contributed under the ibisOffice CLA, https://github.com/ibisjp/ibis-office/issues/235)
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! GPUI drawing pass for [`ibis_pdf::PageScene`].

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::{
    App, Bounds, ContentMask, Font, FontStyle, FontWeight, Hsla, PathBuilder, Pixels, Point,
    Radians, RenderImage, Rgba, ScaledPixels, SharedString, TextAlign, TextRun,
    TransformationMatrix, Window, fill, point, px, size,
};
use ibis_pdf::scene::{DisplayCmd, PageScene, PathCmd, PdfRect};

fn rgba_to_hsla([r, g, b, a]: [u8; 4]) -> Hsla {
    Rgba {
        r: f32::from(r) / 255.0,
        g: f32::from(g) / 255.0,
        b: f32::from(b) / 255.0,
        a: f32::from(a) / 255.0,
    }
    .into()
}

fn map_pt(origin: Point<Pixels>, scale: f32, x: f32, y: f32) -> Point<Pixels> {
    point(origin.x + px(x * scale), origin.y + px(y * scale))
}

fn map_rect(origin: Point<Pixels>, scale: f32, r: PdfRect) -> Bounds<Pixels> {
    let x0 = r.x0.min(r.x1);
    let y0 = r.y0.min(r.y1);
    Bounds::new(
        map_pt(origin, scale, x0, y0),
        size(px(r.width() * scale), px(r.height() * scale)),
    )
}

fn build_gpui_path(
    commands: &[PathCmd],
    origin: Point<Pixels>,
    scale: f32,
    stroke_width: Option<f32>,
) -> Option<gpui_kit::Path<Pixels>> {
    let mut builder = match stroke_width {
        Some(w) => PathBuilder::stroke(px((w * scale).max(0.5))),
        None => PathBuilder::fill(),
    };
    let mut has_point = false;
    for &cmd in commands {
        match cmd {
            PathCmd::MoveTo(x, y) => {
                builder.move_to(map_pt(origin, scale, x, y));
                has_point = true;
            }
            PathCmd::LineTo(x, y) => {
                builder.line_to(map_pt(origin, scale, x, y));
                has_point = true;
            }
            PathCmd::QuadTo(cx, cy, x, y) => {
                builder.curve_to(map_pt(origin, scale, x, y), map_pt(origin, scale, cx, cy));
                has_point = true;
            }
            PathCmd::CubicTo(cx1, cy1, cx2, cy2, x, y) => {
                builder.cubic_bezier_to(
                    map_pt(origin, scale, x, y),
                    map_pt(origin, scale, cx1, cy1),
                    map_pt(origin, scale, cx2, cy2),
                );
                has_point = true;
            }
            PathCmd::Close => builder.close(),
        }
    }
    if !has_point {
        return None;
    }
    builder.build().ok()
}

fn rgba_to_render_image(width: u32, height: u32, rgba: &[u8]) -> Option<Arc<RenderImage>> {
    if width == 0 || height == 0 || rgba.len() != (width as usize) * (height as usize) * 4 {
        return None;
    }
    let mut bgra = Vec::with_capacity(rgba.len());
    for px_rgba in rgba.chunks_exact(4) {
        bgra.extend_from_slice(&[px_rgba[2], px_rgba[1], px_rgba[0], px_rgba[3]]);
    }
    let buffer = image::RgbaImage::from_raw(width, height, bgra)?;
    Some(Arc::new(RenderImage::new([image::Frame::new(buffer)])))
}

/// Result of off-thread page rasterization ready for single-quad GPU painting in GPUI.
///
/// Carries its own `fallback_text_runs` coupled to the bitmap's lifecycle so evicting
/// `scene_cache` can NEVER drop `DrawGlyphRun` / `DrawStyledGlyphRun` text from the page!
#[derive(Clone)]
pub struct RasterizedPageBitmap {
    pub image: Arc<RenderImage>,
    pub width_px: u32,
    pub height_px: u32,
    pub byte_size: usize,
    pub document_id: u64,
    pub viewport_generation: u64,
    pub scale_bucket_pct: u32,
    pub dpi_bucket_pct: u32,
    pub revision: u64,
    /// Any fallback `DrawGlyphRun` / `DrawStyledGlyphRun` commands (with their clip rect)
    /// retained directly on the bitmap so they survive `scene_cache` eviction.
    pub fallback_text_runs: Arc<Vec<(Option<PdfRect>, DisplayCmd)>>,
}

const MAX_PAGE_BITMAP_DIM: u32 = 2200;

fn intersect_rect(a: Option<tiny_skia::Rect>, b: tiny_skia::Rect) -> Option<tiny_skia::Rect> {
    match a {
        None => Some(b),
        Some(prev) => {
            let x0 = prev.left().max(b.left());
            let y0 = prev.top().max(b.top());
            let x1 = prev.right().min(b.right());
            let y1 = prev.bottom().min(b.bottom());
            tiny_skia::Rect::from_ltrb(x0, y0, x1, y1)
        }
    }
}

fn pdf_rect_to_px_rect(r: PdfRect, final_scale: f32, px_w: u32, px_h: u32) -> Option<tiny_skia::Rect> {
    let x0 = (r.x0.min(r.x1) * final_scale).clamp(0.0, px_w as f32);
    let y0 = (r.y0.min(r.y1) * final_scale).clamp(0.0, px_h as f32);
    let x1 = (r.x0.max(r.x1) * final_scale).clamp(0.0, px_w as f32);
    let y1 = (r.y0.max(r.y1) * final_scale).clamp(0.0, px_h as f32);
    tiny_skia::Rect::from_ltrb(x0, y0, x1, y1)
}

fn build_clip_mask(rect: Option<tiny_skia::Rect>, px_w: u32, px_h: u32) -> Option<tiny_skia::Mask> {
    let tr = rect?;
    let mut mask = tiny_skia::Mask::new(px_w, px_h)?;
    let path = tiny_skia::PathBuilder::from_rect(tr);
    mask.fill_path(&path, tiny_skia::FillRule::Winding, false, tiny_skia::Transform::identity());
    Some(mask)
}

/// Rasterize a [`PageScene`] into a GPU-ready [`RasterizedPageBitmap`] completely OFF the UI thread.
///
/// Faithfully handles:
/// - `DrawRect`, `DrawPath` (including vector glyph outlines from `hayro-interpret`), `DrawImage`
/// - Nested clipping stack (`PushClip` / `PopClip` + `SetClipRect` intersection)
/// - Nested transparency groups (`PushTransparencyGroup { opacity }` / `PopTransparencyGroup`)
/// - Preserves `DrawGlyphRun` / `DrawStyledGlyphRun` overlay runs inside the bitmap itself so
///   evicting `scene_cache` never loses text; returns `None` (exact vector fallback) if a glyph
///   run is covered by a later opaque layer or if an offscreen group allocation fails.
pub fn rasterize_page_scene_to_image(
    scene: &PageScene,
    document_id: u64,
    viewport_generation: u64,
    scale: f32,
    dpi_scale: f32,
    revision: u64,
) -> Option<RasterizedPageBitmap> {
    let (rw, rh) = scene.info.render_dimensions();
    if rw <= 0.0 || rh <= 0.0 {
        return None;
    }
    let eff_scale = (scale * dpi_scale).clamp(0.25, 4.0);
    let mut px_w = (rw * eff_scale).round().max(1.0) as u32;
    let mut px_h = (rh * eff_scale).round().max(1.0) as u32;
    let max_dim = px_w.max(px_h);
    let final_scale = if max_dim > MAX_PAGE_BITMAP_DIM {
        let ratio = MAX_PAGE_BITMAP_DIM as f32 / max_dim as f32;
        px_w = ((px_w as f32 * ratio).round().max(1.0)) as u32;
        px_h = ((px_h as f32 * ratio).round().max(1.0)) as u32;
        eff_scale * ratio
    } else {
        eff_scale
    };

    let mut base_pixmap = tiny_skia::Pixmap::new(px_w, px_h)?;
    base_pixmap.fill(tiny_skia::Color::WHITE);

    let transform = tiny_skia::Transform::from_scale(final_scale, final_scale);
    let mut group_stack: Vec<(tiny_skia::Pixmap, f32)> = Vec::new();
    let mut clip_stack: Vec<Option<tiny_skia::Rect>> = Vec::new();
    let mut current_clip_pdf: Option<PdfRect> = None;
    let mut active_clip_rect: Option<tiny_skia::Rect> = None;
    let mut clip_mask: Option<tiny_skia::Mask> = None;
    let mut clip_empty = false;
    let mut fallback_text_runs: Vec<(Option<PdfRect>, DisplayCmd)> = Vec::new();

    for cmd in &scene.display_list {
        match cmd {
            DisplayCmd::SetClipRect(rect) => {
                current_clip_pdf = *rect;
                match rect {
                    None => {
                        active_clip_rect = clip_stack.last().copied().flatten();
                        clip_empty = false;
                        clip_mask = build_clip_mask(active_clip_rect, px_w, px_h);
                    }
                    Some(r) => {
                        if let Some(px_r) = pdf_rect_to_px_rect(*r, final_scale, px_w, px_h) {
                            let base = clip_stack.last().copied().flatten();
                            active_clip_rect = intersect_rect(base, px_r);
                            clip_empty = active_clip_rect.is_none();
                            clip_mask = build_clip_mask(active_clip_rect, px_w, px_h);
                        } else {
                            active_clip_rect = None;
                            clip_empty = true;
                            clip_mask = None;
                        }
                    }
                }
            }
            DisplayCmd::PushClip(r) => {
                clip_stack.push(active_clip_rect);
                current_clip_pdf = Some(*r);
                if clip_empty {
                    // Stays empty until PopClip restores non-empty ancestor.
                } else if let Some(px_r) = pdf_rect_to_px_rect(*r, final_scale, px_w, px_h) {
                    active_clip_rect = intersect_rect(active_clip_rect, px_r);
                    clip_empty = active_clip_rect.is_none();
                    clip_mask = build_clip_mask(active_clip_rect, px_w, px_h);
                } else {
                    active_clip_rect = None;
                    clip_empty = true;
                    clip_mask = None;
                }
            }
            DisplayCmd::PopClip => {
                if let Some(prev) = clip_stack.pop() {
                    active_clip_rect = prev;
                    clip_empty = false;
                    clip_mask = build_clip_mask(active_clip_rect, px_w, px_h);
                }
                if clip_stack.is_empty() {
                    current_clip_pdf = None;
                }
            }
            DisplayCmd::PushTransparencyGroup { opacity } => {
                let offscreen = tiny_skia::Pixmap::new(px_w, px_h)?;
                group_stack.push((offscreen, opacity.clamp(0.0, 1.0)));
            }
            DisplayCmd::PopTransparencyGroup => {
                if let Some((group_pm, opacity)) = group_stack.pop() {
                    let target = group_stack
                        .last_mut()
                        .map(|(pm, _)| pm)
                        .unwrap_or(&mut base_pixmap);
                    let paint = tiny_skia::PixmapPaint {
                        opacity,
                        blend_mode: tiny_skia::BlendMode::SourceOver,
                        quality: tiny_skia::FilterQuality::Nearest,
                    };
                    target.draw_pixmap(
                        0,
                        0,
                        group_pm.as_ref(),
                        &paint,
                        tiny_skia::Transform::identity(),
                        clip_mask.as_ref(),
                    );
                }
            }
            DisplayCmd::DrawRect { rect, fill_rgba } => {
                if clip_empty {
                    continue;
                }
                if !fallback_text_runs.is_empty() {
                    // Vector/rect drawn AFTER fallback text run -> fall back to exact vector z-order!
                    return None;
                }
                if let Some([r, g, b, a]) = fill_rgba
                    && *a > 0
                    && let Some(tr) = tiny_skia::Rect::from_ltrb(
                        rect.x0.min(rect.x1),
                        rect.y0.min(rect.y1),
                        rect.x0.max(rect.x1),
                        rect.y0.max(rect.y1),
                    )
                {
                    let target = group_stack
                        .last_mut()
                        .map(|(pm, _)| pm)
                        .unwrap_or(&mut base_pixmap);
                    let mut paint = tiny_skia::Paint::default();
                    paint.set_color_rgba8(*r, *g, *b, *a);
                    paint.anti_alias = true;
                    target.fill_rect(tr, &paint, transform, clip_mask.as_ref());
                }
            }
            DisplayCmd::DrawPath {
                commands,
                fill_rgba,
                stroke_rgba,
                stroke_width,
                fill_rule,
                ..
            } => {
                if clip_empty {
                    continue;
                }
                if !fallback_text_runs.is_empty() {
                    return None;
                }
                let mut pb = tiny_skia::PathBuilder::new();
                for &pc in commands {
                    match pc {
                        PathCmd::MoveTo(x, y) => pb.move_to(x, y),
                        PathCmd::LineTo(x, y) => pb.line_to(x, y),
                        PathCmd::QuadTo(cx, cy, x, y) => pb.quad_to(cx, cy, x, y),
                        PathCmd::CubicTo(cx1, cy1, cx2, cy2, x, y) => {
                            pb.cubic_to(cx1, cy1, cx2, cy2, x, y)
                        }
                        PathCmd::Close => pb.close(),
                    }
                }
                if let Some(path) = pb.finish() {
                    let target = group_stack
                        .last_mut()
                        .map(|(pm, _)| pm)
                        .unwrap_or(&mut base_pixmap);
                    if let Some([r, g, b, a]) = fill_rgba
                        && *a > 0
                    {
                        let mut paint = tiny_skia::Paint::default();
                        paint.set_color_rgba8(*r, *g, *b, *a);
                        paint.anti_alias = true;
                        let rule = match fill_rule {
                            ibis_pdf::scene::FillRule::EvenOdd => tiny_skia::FillRule::EvenOdd,
                            ibis_pdf::scene::FillRule::NonZero => tiny_skia::FillRule::Winding,
                        };
                        target.fill_path(&path, &paint, rule, transform, clip_mask.as_ref());
                    }
                    if let Some([r, g, b, a]) = stroke_rgba
                        && *a > 0
                    {
                        let mut paint = tiny_skia::Paint::default();
                        paint.set_color_rgba8(*r, *g, *b, *a);
                        paint.anti_alias = true;
                        let stroke = tiny_skia::Stroke {
                            width: (*stroke_width).max(0.35),
                            ..Default::default()
                        };
                        target.stroke_path(&path, &paint, &stroke, transform, clip_mask.as_ref());
                    }
                }
            }
            DisplayCmd::DrawImage {
                bounds,
                width,
                height,
                rgba,
            } => {
                if clip_empty {
                    continue;
                }
                if !fallback_text_runs.is_empty() {
                    return None;
                }
                if *width > 0
                    && *height > 0
                    && rgba.len() == (*width as usize) * (*height as usize) * 4
                    && let Some(mut img_pm) = tiny_skia::Pixmap::new(*width, *height)
                {
                    // Premultiply RGBA into tiny-skia pixmap.
                    let dst = img_pm.data_mut();
                    for (src_px, dst_px) in rgba.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
                        let a = src_px[3] as u16;
                        if a == 255 {
                            dst_px.copy_from_slice(src_px);
                        } else if a == 0 {
                            dst_px.copy_from_slice(&[0, 0, 0, 0]);
                        } else {
                            dst_px[0] = ((src_px[0] as u16 * a + 127) / 255) as u8;
                            dst_px[1] = ((src_px[1] as u16 * a + 127) / 255) as u8;
                            dst_px[2] = ((src_px[2] as u16 * a + 127) / 255) as u8;
                            dst_px[3] = src_px[3];
                        }
                    }
                    let bw = bounds.width();
                    let bh = bounds.height();
                    if bw > 0.0 && bh > 0.0 {
                        let target = group_stack
                            .last_mut()
                            .map(|(pm, _)| pm)
                            .unwrap_or(&mut base_pixmap);
                        let x0 = bounds.x0.min(bounds.x1) * final_scale;
                        let y0 = bounds.y0.min(bounds.y1) * final_scale;
                        let sx = (bw * final_scale) / (*width as f32);
                        let sy = (bh * final_scale) / (*height as f32);
                        let img_tx = tiny_skia::Transform::from_scale(sx, sy).post_translate(x0, y0);
                        let paint = tiny_skia::PixmapPaint {
                            opacity: 1.0,
                            blend_mode: tiny_skia::BlendMode::SourceOver,
                            quality: tiny_skia::FilterQuality::Bilinear,
                        };
                        target.draw_pixmap(0, 0, img_pm.as_ref(), &paint, img_tx, clip_mask.as_ref());
                    }
                }
            }
            DisplayCmd::DrawGlyphRun { .. } | DisplayCmd::DrawStyledGlyphRun { .. } => {
                if !clip_empty {
                    if !group_stack.is_empty() {
                        // Text inside a transparency group needs exact compositing -> vector fallback!
                        return None;
                    }
                    fallback_text_runs.push((current_clip_pdf, cmd.clone()));
                }
            }
        }
    }

    // Flush any unclosed transparency groups safely.
    while let Some((group_pm, opacity)) = group_stack.pop() {
        let target = group_stack
            .last_mut()
            .map(|(pm, _)| pm)
            .unwrap_or(&mut base_pixmap);
        let paint = tiny_skia::PixmapPaint {
            opacity,
            blend_mode: tiny_skia::BlendMode::SourceOver,
            quality: tiny_skia::FilterQuality::Nearest,
        };
        target.draw_pixmap(
            0,
            0,
            group_pm.as_ref(),
            &paint,
            tiny_skia::Transform::identity(),
            None,
        );
    }

    // Convert premultiplied RGBA -> BGRA for GPUI RenderImage (base_pixmap is opaque white so a==255).
    let raw = base_pixmap.data();
    let mut bgra = Vec::with_capacity(raw.len());
    for px_rgba in raw.chunks_exact(4) {
        bgra.extend_from_slice(&[px_rgba[2], px_rgba[1], px_rgba[0], px_rgba[3]]);
    }
    let text_runs_bytes: usize = fallback_text_runs
        .iter()
        .map(|(_, c)| match c {
            DisplayCmd::DrawGlyphRun { text, .. } | DisplayCmd::DrawStyledGlyphRun { text, .. } => {
                std::mem::size_of::<DisplayCmd>() + text.len()
            }
            _ => std::mem::size_of::<DisplayCmd>(),
        })
        .sum();
    let byte_size = bgra.len().saturating_add(text_runs_bytes);
    let buffer = image::RgbaImage::from_raw(px_w, px_h, bgra)?;
    let image = Arc::new(RenderImage::new([image::Frame::new(buffer)]));
    Some(RasterizedPageBitmap {
        image,
        width_px: px_w,
        height_px: px_h,
        byte_size,
        document_id,
        viewport_generation,
        scale_bucket_pct: (scale * 100.0).round().max(10.0) as u32,
        dpi_bucket_pct: (dpi_scale * 100.0).round().max(50.0) as u32,
        revision,
        fallback_text_runs: Arc::new(fallback_text_runs),
    })
}

/// Paint ONLY the retained `DrawGlyphRun` / `DrawStyledGlyphRun` overlay slice coupled to a
/// [`RasterizedPageBitmap`] (survives `scene_cache` eviction with ZERO text loss!).
pub fn paint_fallback_text_runs_slice(
    runs: &[(Option<PdfRect>, DisplayCmd)],
    page_bounds: Bounds<Pixels>,
    scale: f32,
    window: &mut Window,
    cx: &mut App,
) {
    if runs.is_empty() {
        return;
    }
    let origin = page_bounds.origin;
    let mut font_names = None;
    for (clip_rect, cmd) in runs {
        let mask = clip_rect.map(|r| ContentMask {
            bounds: map_rect(origin, scale, r).intersect(&page_bounds),
        });
        window.with_content_mask(mask, |window| match cmd {
            DisplayCmd::DrawGlyphRun {
                text,
                origin: (gx, gy),
                font_size,
                rgba,
            } if !text.is_empty() => {
                let size_px = (*font_size * scale).max(1.0);
                let run = TextRun {
                    len: text.len(),
                    font: Font {
                        family: SharedString::from(".SystemUIFont"),
                        ..Default::default()
                    },
                    color: rgba_to_hsla(*rgba),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped = window.text_system().shape_line(
                    SharedString::from(text.clone()),
                    px(size_px),
                    &[run],
                    None,
                );
                let pos = point(
                    origin.x + px(*gx * scale),
                    origin.y + px(*gy * scale) - shaped.ascent,
                );
                let _ = shaped.paint(
                    pos,
                    shaped.ascent + shaped.descent,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
            DisplayCmd::DrawStyledGlyphRun {
                text,
                origin: (x, y),
                font_size,
                family,
                weight,
                italic,
                angle,
                horizontal_scale,
                max_width,
                rgba,
            } if !text.is_empty() && *font_size > 0.0 => {
                let names = font_names.get_or_insert_with(|| window.text_system().all_font_names());
                let family = names
                    .iter()
                    .find(|name| name.eq_ignore_ascii_case(family))
                    .map(String::as_str)
                    .unwrap_or(".SystemUIFont");
                let color = rgba_to_hsla(*rgba);
                let font_size = px(*font_size * scale);
                let run = TextRun {
                    len: text.len(),
                    font: Font {
                        family: SharedString::from(family.to_owned()),
                        weight: FontWeight(f32::from(*weight).clamp(100.0, 900.0)),
                        style: if *italic { FontStyle::Italic } else { FontStyle::Normal },
                        ..Default::default()
                    },
                    color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped = window.text_system().shape_line(
                    SharedString::from(text.clone()),
                    font_size,
                    &[run],
                    None,
                );
                let mut sx = *horizontal_scale;
                if let Some(width) = max_width && shaped.width > px(0.0) {
                    sx = sx.min(width * scale / f32::from(shaped.width));
                }
                let baseline = map_pt(origin, scale, *x, *y);
                let (sin, cos) = angle.sin_cos();
                let device_scale = window.scale_factor();
                for run in &shaped.runs {
                    for glyph in &run.glyphs {
                        let dx = f32::from(glyph.position.x) * sx;
                        let dy = f32::from(glyph.position.y);
                        let at = point(
                            baseline.x + px(dx * cos - dy * sin),
                            baseline.y + px(dx * sin + dy * cos),
                        );
                        if glyph.is_emoji {
                            let _ = window.paint_emoji(at, run.font_id, glyph.id, font_size);
                        } else if *angle == 0.0 && sx == 1.0 {
                            let _ = window.paint_glyph(at, run.font_id, glyph.id, font_size, color);
                        } else {
                            let pivot = point(
                                ScaledPixels(f32::from(at.x) * device_scale),
                                ScaledPixels(f32::from(at.y) * device_scale),
                            );
                            let transform = TransformationMatrix::unit()
                                .translate(pivot)
                                .rotate(Radians(*angle))
                                .scale(size(sx, 1.0))
                                .translate(point(ScaledPixels(-pivot.x.0), ScaledPixels(-pivot.y.0)));
                            let _ = window.paint_glyph_transformed(at, run.font_id, glyph.id, font_size, color, transform);
                        }
                    }
                }
            }
            _ => {}
        });
    }
}

/// Paint a [`PageScene`] onto the GPUI `window` within `page_bounds`.
pub fn paint_page_scene(
    page_index: usize,
    scene: &PageScene,
    page_bounds: Bounds<Pixels>,
    scale: f32,
    image_cache: &mut HashMap<(usize, usize), Option<Arc<RenderImage>>>,
    window: &mut Window,
    cx: &mut App,
) {
    let empty = HashMap::new();
    paint_page_scene_with_offsets(page_index, scene, page_bounds, scale, &empty, image_cache, window, cx);
}

/// Paint a [`PageScene`] onto the GPUI `window`, applying independent `(dx, dy)` point offsets
/// to any moved [`crate::engine::FloatingStamp`] layers without shifting underlying text.
pub fn paint_page_scene_with_offsets(
    page_index: usize,
    scene: &PageScene,
    page_bounds: Bounds<Pixels>,
    scale: f32,
    stamp_offsets: &HashMap<usize, (f32, f32)>,
    image_cache: &mut HashMap<(usize, usize), Option<Arc<RenderImage>>>,
    window: &mut Window,
    cx: &mut App,
) {
    // White page paper background.
    window.paint_quad(fill(page_bounds, gpui_kit::white()));

    let origin = page_bounds.origin;
    let mut mask = None;
    let mut font_names = None;
    for (cmd_idx, cmd) in scene.display_list.iter().enumerate() {
        if let DisplayCmd::SetClipRect(rect) = cmd {
            mask = rect.map(|rect| ContentMask {
                bounds: map_rect(origin, scale, rect).intersect(&page_bounds),
            });
            continue;
        }
        let cmd_origin = match stamp_offsets.get(&cmd_idx) {
            Some(&(dx, dy)) => point(origin.x + px(dx * scale), origin.y + px(dy * scale)),
            None => origin,
        };
        window.with_content_mask(mask, |window| match cmd {
            DisplayCmd::DrawRect { rect, fill_rgba } => {
                if let Some(rgba) = fill_rgba {
                    window.paint_quad(fill(map_rect(cmd_origin, scale, *rect), rgba_to_hsla(*rgba)));
                }
            }
            DisplayCmd::DrawPath {
                commands,
                fill_rgba,
                stroke_rgba,
                stroke_width,
                ..
            } => {
                if let Some(rgba) = fill_rgba
                    && let Some(path) = build_gpui_path(commands, cmd_origin, scale, None)
                {
                    window.paint_path(path, rgba_to_hsla(*rgba));
                }
                if let Some(rgba) = stroke_rgba
                    && let Some(path) =
                        build_gpui_path(commands, cmd_origin, scale, Some(*stroke_width))
                {
                    window.paint_path(path, rgba_to_hsla(*rgba));
                }
            }
            DisplayCmd::DrawImage {
                bounds,
                width,
                height,
                rgba,
            } => {
                let img = image_cache
                    .entry((page_index, cmd_idx))
                    .or_insert_with(|| rgba_to_render_image(*width, *height, rgba))
                    .clone();
                if let Some(img) = img {
                    let dest = map_rect(cmd_origin, scale, *bounds);
                    let _ =
                        window.paint_image(dest, dest, gpui_kit::Corners::default(), img, 0, false);
                }
            }
            DisplayCmd::DrawGlyphRun {
                text,
                origin: (gx, gy),
                font_size,
                rgba,
            } => {
                if !text.is_empty() {
                    let size_px = (*font_size * scale).max(1.0);
                    let run = TextRun {
                        len: text.len(),
                        font: Font {
                            family: SharedString::from(".SystemUIFont"),
                            ..Default::default()
                        },
                        color: rgba_to_hsla(*rgba),
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let shaped = window.text_system().shape_line(
                        SharedString::from(text.clone()),
                        px(size_px),
                        &[run],
                        None,
                    );
                    let pos = point(
                        origin.x + px(*gx * scale),
                        origin.y + px(*gy * scale) - shaped.ascent,
                    );
                    let _ = shaped.paint(
                        pos,
                        shaped.ascent + shaped.descent,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }
            }
            DisplayCmd::DrawStyledGlyphRun {
                text,
                origin: (x, y),
                font_size,
                family,
                weight,
                italic,
                angle,
                horizontal_scale,
                max_width,
                rgba,
            } => {
                if text.is_empty() || *font_size <= 0.0 {
                    return;
                }
                let names = font_names.get_or_insert_with(|| window.text_system().all_font_names());
                let family = names
                    .iter()
                    .find(|name| name.eq_ignore_ascii_case(family))
                    .map(String::as_str)
                    .unwrap_or(".SystemUIFont");
                let color = rgba_to_hsla(*rgba);
                let font_size = px(*font_size * scale);
                let run = TextRun {
                    len: text.len(),
                    font: Font {
                        family: SharedString::from(family.to_owned()),
                        weight: FontWeight(f32::from(*weight).clamp(100.0, 900.0)),
                        style: if *italic {
                            FontStyle::Italic
                        } else {
                            FontStyle::Normal
                        },
                        ..Default::default()
                    },
                    color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped = window.text_system().shape_line(
                    SharedString::from(text.clone()),
                    font_size,
                    &[run],
                    None,
                );
                let mut sx = *horizontal_scale;
                if let Some(width) = max_width
                    && shaped.width > px(0.0)
                {
                    sx = sx.min(width * scale / f32::from(shaped.width));
                }
                let baseline = map_pt(origin, scale, *x, *y);
                let (sin, cos) = angle.sin_cos();
                let device_scale = window.scale_factor();
                for run in &shaped.runs {
                    for glyph in &run.glyphs {
                        let dx = f32::from(glyph.position.x) * sx;
                        let dy = f32::from(glyph.position.y);
                        let at = point(
                            baseline.x + px(dx * cos - dy * sin),
                            baseline.y + px(dx * sin + dy * cos),
                        );
                        if glyph.is_emoji {
                            let _ = window.paint_emoji(at, run.font_id, glyph.id, font_size);
                        } else if *angle == 0.0 && sx == 1.0 {
                            let _ = window.paint_glyph(at, run.font_id, glyph.id, font_size, color);
                        } else {
                            let pivot = point(
                                ScaledPixels(f32::from(at.x) * device_scale),
                                ScaledPixels(f32::from(at.y) * device_scale),
                            );
                            let transform = TransformationMatrix::unit()
                                .translate(pivot)
                                .rotate(Radians(*angle))
                                .scale(size(sx, 1.0))
                                .translate(point(
                                    ScaledPixels(-pivot.x.0),
                                    ScaledPixels(-pivot.y.0),
                                ));
                            let _ = window.paint_glyph_transformed(
                                at,
                                run.font_id,
                                glyph.id,
                                font_size,
                                color,
                                transform,
                            );
                        }
                    }
                }
            }
            DisplayCmd::SetClipRect(_)
            | DisplayCmd::PushClip(_)
            | DisplayCmd::PopClip
            | DisplayCmd::PushTransparencyGroup { .. }
            | DisplayCmd::PopTransparencyGroup => {}
        });
    }
}
