// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent adapter — license to be finalized by the project owner.
//! GearPDF 3.3 Actual GPUI GPU Paint Adapter & Byte-Budgeted Texture Cache (§1, §2, §5, §6).
//!
//! Production path:
//! `GearPdfNativeRenderer` -> `GearPdfPageDisplayList` -> `paint_gear_pdf_display_list()` -> GPUI GPU canvas.
//!
//! - **Strict Pre-Flight Fidelity Gate (§1):** Rejects `even_odd` fill rules, rotated/flipped/sheared
//!   image transforms, non-Normal blend modes, and nested isolated transparency groups BEFORE
//!   painting any GPU primitives so whole-page legacy fallback engages cleanly without partial or
//!   mixed rendering.
//! - **Exact Nested Clipping Intersection (§1):** Intersects nested `PushClip` rectangles instead
//!   of replacing outer clip bounds.
//! - **Revision-Aware Byte-Budgeted Texture Cache (§2):** Keyed by `(doc_id, doc_revision,
//!   page_index, op_idx, scale_milli)` with checked overflow arithmetic and LRU eviction.
//! - **Strict Error Propagation (§1 & §2):** NEVER ignores `paint_image()` errors or decode failures.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use gear_pdf::{GearPdfDrawOp, GearPdfPageDisplayList, GearPdfPathSeg};
use gpui_kit::{
    Bounds, ContentMask, Hsla, PathBuilder, Pixels, Point, RenderImage, Rgba, Window, point, px,
    size,
};

/// Stable texture cache key binding GPU textures to document identity, revision, page, op, and zoom (§2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PdfTextureKey {
    pub doc_id: u64,
    pub doc_revision: u64,
    pub page_index: usize,
    pub op_index: usize,
    pub scale_milli: u32,
}

/// Byte-budgeted LRU GPU texture cache for `GearPdfPageDisplayList` images (§2).
#[derive(Debug)]
pub struct PdfNativeTextureCache {
    max_bytes: usize,
    current_bytes: usize,
    entries: HashMap<PdfTextureKey, (Arc<RenderImage>, usize)>,
    lru: VecDeque<PdfTextureKey>,
}

impl Default for PdfNativeTextureCache {
    fn default() -> Self {
        Self::new(32 * 1024 * 1024)
    }
}

impl PdfNativeTextureCache {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            max_bytes: max_bytes.max(512 * 1024),
            current_bytes: 0,
            entries: HashMap::new(),
            lru: VecDeque::new(),
        }
    }

    pub fn current_bytes(&self) -> usize {
        self.current_bytes
    }

    pub fn get(&mut self, key: PdfTextureKey) -> Option<Arc<RenderImage>> {
        let img = self.entries.get(&key).map(|(img, _)| img.clone())?;
        self.lru.retain(|k| *k != key);
        self.lru.push_back(key);
        Some(img)
    }

    pub fn insert(&mut self, key: PdfTextureKey, img: Arc<RenderImage>, byte_size: usize) {
        if let Some((_, old_bytes)) = self.entries.remove(&key) {
            self.current_bytes = self.current_bytes.saturating_sub(old_bytes);
            self.lru.retain(|k| *k != key);
        }
        if byte_size > self.max_bytes {
            return;
        }
        while self.current_bytes + byte_size > self.max_bytes {
            let Some(oldest) = self.lru.pop_front() else {
                break;
            };
            if let Some((_, removed_bytes)) = self.entries.remove(&oldest) {
                self.current_bytes = self.current_bytes.saturating_sub(removed_bytes);
            }
        }
        self.current_bytes += byte_size;
        self.entries.insert(key, (img, byte_size));
        self.lru.push_back(key);
    }

    pub fn invalidate_document_revision(&mut self, doc_id: u64, keep_revision: u64) {
        let stale: Vec<PdfTextureKey> = self
            .entries
            .keys()
            .copied()
            .filter(|k| k.doc_id == doc_id && k.doc_revision != keep_revision)
            .collect();
        for k in stale {
            if let Some((_, bytes)) = self.entries.remove(&k) {
                self.current_bytes = self.current_bytes.saturating_sub(bytes);
            }
            self.lru.retain(|x| *x != k);
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.lru.clear();
        self.current_bytes = 0;
    }
}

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

/// Decodes RGBA pixels to BGRA `RenderImage` with checked overflow arithmetic (§2).
fn rgba_bytes_to_render_image(
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<(Arc<RenderImage>, usize), String> {
    if width == 0 || height == 0 {
        return Err("image has zero width or height".to_string());
    }
    let expected_bytes = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| "image dimensions overflow byte allocation".to_string())?;
    if rgba.len() != expected_bytes {
        return Err(format!(
            "image buffer length {} != expected {} ({width}x{height}x4)",
            rgba.len(),
            expected_bytes
        ));
    }
    let mut bgra = Vec::with_capacity(expected_bytes);
    for chunk in rgba.chunks_exact(4) {
        bgra.extend_from_slice(&[chunk[2], chunk[1], chunk[0], chunk[3]]);
    }
    let buf = image::RgbaImage::from_raw(width, height, bgra)
        .ok_or_else(|| "failed to construct RgbaImage from decoded PDF bytes".to_string())?;
    Ok((Arc::new(RenderImage::new([image::Frame::new(buf)])), expected_bytes))
}

fn intersect_bounds(a: Bounds<Pixels>, b: Bounds<Pixels>) -> Bounds<Pixels> {
    let ax0 = f32::from(a.origin.x);
    let ay0 = f32::from(a.origin.y);
    let ax1 = ax0 + f32::from(a.size.width);
    let ay1 = ay0 + f32::from(a.size.height);

    let bx0 = f32::from(b.origin.x);
    let by0 = f32::from(b.origin.y);
    let bx1 = bx0 + f32::from(b.size.width);
    let by1 = by0 + f32::from(b.size.height);

    let x0 = ax0.max(bx0);
    let y0 = ay0.max(by0);
    let x1 = ax1.min(bx1).max(x0);
    let y1 = ay1.min(by1).max(y0);
    Bounds::new(point(px(x0), px(y0)), size(px(x1 - x0), px(y1 - y0)))
}

/// Strict pre-flight fidelity check (§1): verifies EVERY draw op can be rendered accurately by
/// GPUI before painting a single primitive. Returns `Err(reason)` to trigger whole-page fallback.
pub fn check_display_list_fidelity(dl: &GearPdfPageDisplayList) -> Result<usize, String> {
    let mut transparency_depth = 0usize;
    for op in &dl.ops {
        match op {
            GearPdfDrawOp::Path {
                fill_rgba,
                even_odd,
                ..
            } => {
                if fill_rgba.is_some() && *even_odd {
                    return Err(
                        "even-odd fill rule requires whole-page fallback for exact fidelity"
                            .to_string(),
                    );
                }
            }
            GearPdfDrawOp::Image {
                width,
                height,
                rgba,
                transform,
                ..
            } => {
                // Reject rotated/sheared/flipped image transforms until GPUI supports textured quads with affine matrix.
                let has_rot_or_shear = transform[1].abs() > 1e-4 || transform[2].abs() > 1e-4;
                let has_flip = transform[0] < 0.0 || transform[3] < 0.0;
                if has_rot_or_shear || has_flip {
                    return Err(
                        "rotated/sheared/flipped PDF image transform requires whole-page fallback"
                            .to_string(),
                    );
                }
                let expected = (*width as usize)
                    .checked_mul(*height as usize)
                    .and_then(|n| n.checked_mul(4))
                    .ok_or_else(|| "PDF image dimensions overflow".to_string())?;
                if *width == 0 || *height == 0 || rgba.len() != expected {
                    return Err("PDF image payload invalid or undecoded".to_string());
                }
            }
            GearPdfDrawOp::PushTransparency {
                opacity,
                blend_mode,
            } => {
                if blend_mode != "Normal" {
                    return Err(format!(
                        "unsupported PDF blend mode '{blend_mode}' — whole-page fallback required"
                    ));
                }
                if transparency_depth > 0 && *opacity < 0.999 {
                    return Err(
                        "nested isolated transparency group requires whole-page fallback"
                            .to_string(),
                    );
                }
                transparency_depth += 1;
            }
            GearPdfDrawOp::PopTransparency => {
                transparency_depth = transparency_depth.saturating_sub(1);
            }
            GearPdfDrawOp::Glyph { .. }
            | GearPdfDrawOp::PushClip { .. }
            | GearPdfDrawOp::PopClip => {}
        }
    }
    Ok(dl.ops.len())
}

/// Paints a `GearPdfPageDisplayList` directly into a GPUI `Window` (§1, §2, §5).
///
/// Pre-validates fidelity before emitting any GPU commands; propagates all image decode and
/// `window.paint_image()` errors; intersects nested clip stacks; uses revision-aware LRU cache.
pub fn paint_gear_pdf_display_list(
    doc_id: u64,
    doc_revision: u64,
    dl: &GearPdfPageDisplayList,
    origin: Point<Pixels>,
    scale: f32,
    texture_cache: &mut PdfNativeTextureCache,
    window: &mut Window,
) -> Result<usize, String> {
    check_display_list_fidelity(dl)?;

    let ox = f32::from(origin.x);
    let oy = f32::from(origin.y);
    let scale_milli = (scale * 1000.0).round().max(1.0) as u32;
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
                let key = PdfTextureKey {
                    doc_id,
                    doc_revision,
                    page_index: dl.page_index,
                    op_index: op_idx,
                    scale_milli,
                };
                let img = match texture_cache.get(key) {
                    Some(hit) => hit,
                    None => {
                        let (uploaded, bytes) = rgba_bytes_to_render_image(*width, *height, rgba)?;
                        texture_cache.insert(key, uploaded.clone(), bytes);
                        uploaded
                    }
                };
                let x0 = ox + (bounds.llx.min(bounds.urx) as f32) * scale;
                let y0 = oy + (bounds.lly.min(bounds.ury) as f32) * scale;
                let w = ((bounds.urx - bounds.llx).abs() as f32) * scale;
                let h = ((bounds.ury - bounds.lly).abs() as f32) * scale;
                let dest = Bounds::new(point(px(x0), px(y0)), size(px(w), px(h)));
                let mut paint_err: Option<String> = None;
                window.with_content_mask(active_mask, |window| {
                    if let Err(e) = window.paint_image(
                        dest,
                        dest,
                        gpui_kit::Corners::default(),
                        img,
                        0,
                        false,
                    ) {
                        paint_err = Some(format!("GPUI paint_image failed: {e}"));
                    }
                });
                if let Some(err) = paint_err {
                    return Err(err);
                }
                painted_ops += 1;
            }
            GearPdfDrawOp::PushClip { bounds } => {
                let x0 = ox + (bounds.llx.min(bounds.urx) as f32) * scale;
                let y0 = oy + (bounds.lly.min(bounds.ury) as f32) * scale;
                let w = ((bounds.urx - bounds.llx).abs() as f32) * scale;
                let h = ((bounds.ury - bounds.lly).abs() as f32) * scale;
                let next_rect = Bounds::new(point(px(x0), px(y0)), size(px(w), px(h)));
                let intersected = match clip_stack.last().copied() {
                    Some(outer) => intersect_bounds(outer, next_rect),
                    None => next_rect,
                };
                clip_stack.push(intersected);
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
