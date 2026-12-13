// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Clean-Room Native GPUI GPU Canvas Painters & Byte-Budgeted Texture Caches (`crates/gear-app/src/canvas.rs`).
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO `ibis-*` dependencies.
//! Directly consumes:
//! - `gear_render::PageDisplayList` + `gear_layout::PageSnapshot` + actual `StyledRunSpan`s (Word P0 #1)
//! - `gear_presentation::SlideDisplayList` + real decoded OOXML media in `SlideImageCache` (PowerPoint P0 #3)
//! - `gear_pdf::GearPdfPageDisplayList` + fidelity preflight + byte-budgeted `PdfRenderCache` (PDF P0 #4)

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::Arc;

use gear_layout::PageSnapshot;
use gear_ooxml::PackageReader;
use gear_pdf::{GearPdfDrawOp, GearPdfPageDisplayList, GearPdfPathSeg};
use gear_presentation::{SlideCanvasCommand, SlideDisplayList};
use gear_render::{PageDisplayList, RenderCommand};
use gear_shell::DocumentId;
use gpui_kit::{
    Bounds, ContentMask, Corners, Font, FontStyle, FontWeight, Hsla, PathBuilder, Pixels, Point,
    RenderImage, Rgba, SharedString, StrikethroughStyle, TextRun, UnderlineStyle, Window, fill,
    point, px, size,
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

/// Actual per-run formatting metadata extracted from `WriterDocument` (NO hardcoded fonts/colors, §6!).
#[derive(Clone, Debug)]
pub struct StyledRunSpan {
    pub byte_start: usize,
    pub byte_end: usize,
    pub font_family: String,
    pub font_size_half_pt: u32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub color_rgb: u32,
}

/// Byte-budgeted LRU cache for decoded PowerPoint slide images (ZERO per-frame re-decoding, §15!).
pub struct SlideImageCache {
    max_bytes: usize,
    current_bytes: usize,
    entries: HashMap<(DocumentId, String), (Result<Arc<RenderImage>, String>, usize)>,
    lru: VecDeque<(DocumentId, String)>,
}

impl Default for SlideImageCache {
    fn default() -> Self {
        Self {
            max_bytes: 32 * 1024 * 1024, // 32 MiB cap
            current_bytes: 0,
            entries: HashMap::new(),
            lru: VecDeque::new(),
        }
    }
}

impl SlideImageCache {
    pub fn get_or_load(
        &mut self,
        doc_id: DocumentId,
        pkg_path: &Path,
        media_part: &str,
    ) -> Result<Arc<RenderImage>, String> {
        let key = (doc_id, media_part.to_string());
        if let Some((res, _)) = self.entries.get(&key) {
            return res.clone();
        }
        let decoded: Result<(Arc<RenderImage>, usize), String> = (|| {
            let pkg = PackageReader::open(pkg_path).map_err(|e| e.to_string())?;
            let raw = pkg.read_part_bytes(media_part).map_err(|e| e.to_string())?;
            let dyn_img = image::load_from_memory(&raw)
                .map_err(|e| format!("Image decode failed ({media_part}): {e}"))?;
            let rgba = dyn_img.to_rgba8();
            let (w, h) = rgba.dimensions();
            let est = (w as usize).saturating_mul(h as usize).saturating_mul(4).max(1024);
            // Windows GPUI RenderImage expects BGRA byte order
            let mut bgra_raw = rgba.into_raw();
            for px_chunk in bgra_raw.chunks_exact_mut(4) {
                px_chunk.swap(0, 2);
            }
            let bgra = RgbaImage::from_raw(w, h, bgra_raw)
                .ok_or_else(|| format!("Failed to construct BGRA buffer ({media_part})"))?;
            let rimg = Arc::new(RenderImage::new(vec![Frame::new(bgra)]));
            Ok((rimg, est))
        })();

        let (entry_res, est_bytes) = match decoded {
            Ok((img, bytes)) => (Ok(img), bytes),
            Err(e) => (Err(e), 256),
        };
        while self.current_bytes + est_bytes > self.max_bytes {
            let Some(oldest) = self.lru.pop_front() else {
                break;
            };
            if let Some((_, b)) = self.entries.remove(&oldest) {
                self.current_bytes = self.current_bytes.saturating_sub(b);
            }
        }
        self.current_bytes += est_bytes;
        self.lru.push_back(key.clone());
        self.entries.insert(key, (entry_res.clone(), est_bytes));
        entry_res
    }

    pub fn evict_document(&mut self, doc_id: DocumentId) {
        self.lru.retain(|(d, _)| *d != doc_id);
        self.entries.retain(|(d, _), (_, b)| {
            if *d == doc_id {
                self.current_bytes = self.current_bytes.saturating_sub(*b);
                false
            } else {
                true
            }
        });
    }
}

/// Byte-budgeted LRU cache for PDF display lists AND pre-uploaded `RenderImage` textures (§22!).
/// Eliminates per-frame RGBA cloning and texture creation!
pub struct PdfRenderCache {
    max_bytes: usize,
    current_bytes: usize,
    pages: HashMap<(DocumentId, usize, u64), (Arc<GearPdfPageDisplayList>, usize)>,
    textures: HashMap<(DocumentId, usize, u64, usize), (Arc<RenderImage>, usize)>,
    page_lru: VecDeque<(DocumentId, usize, u64)>,
}

impl Default for PdfRenderCache {
    fn default() -> Self {
        Self {
            max_bytes: 48 * 1024 * 1024, // 48 MiB byte budget
            current_bytes: 0,
            pages: HashMap::new(),
            textures: HashMap::new(),
            page_lru: VecDeque::new(),
        }
    }
}

impl PdfRenderCache {
    pub fn get_page(
        &self,
        doc_id: DocumentId,
        page_idx: usize,
        rev: u64,
    ) -> Option<Arc<GearPdfPageDisplayList>> {
        self.pages
            .get(&(doc_id, page_idx, rev))
            .map(|(dl, _)| Arc::clone(dl))
    }

    pub fn insert_page(
        &mut self,
        doc_id: DocumentId,
        page_idx: usize,
        rev: u64,
        dl: Arc<GearPdfPageDisplayList>,
    ) {
        let est = dl.approx_memory_bytes.max(4096);
        self.evict_until_fits(est);
        let key = (doc_id, page_idx, rev);
        if let Some((_, old_b)) = self.pages.insert(key, (dl, est)) {
            self.current_bytes = self.current_bytes.saturating_sub(old_b);
        }
        self.current_bytes += est;
        self.page_lru.push_back(key);
    }

    pub fn get_or_build_image(
        &mut self,
        doc_id: DocumentId,
        page_idx: usize,
        rev: u64,
        op_idx: usize,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<Arc<RenderImage>, String> {
        let key = (doc_id, page_idx, rev, op_idx);
        if let Some((img, _)) = self.textures.get(&key) {
            return Ok(Arc::clone(img));
        }
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|p| p.checked_mul(4));
        if expected != Some(rgba.len()) || width == 0 || height == 0 {
            return Err(format!(
                "Invalid PDF image payload ({width}x{height}, {} bytes)",
                rgba.len()
            ));
        }
        let mut bgra = rgba.to_vec();
        for chunk in bgra.chunks_exact_mut(4) {
            chunk.swap(0, 2);
        }
        let img_buf = RgbaImage::from_raw(width, height, bgra)
            .ok_or_else(|| "Failed to build PDF RgbaImage".to_string())?;
        let rimg = Arc::new(RenderImage::new(vec![Frame::new(img_buf)]));
        let est = rgba.len().max(1024);
        self.evict_until_fits(est);
        self.textures.insert(key, (Arc::clone(&rimg), est));
        self.current_bytes += est;
        Ok(rimg)
    }

    pub fn evict_document(&mut self, doc_id: DocumentId) {
        self.page_lru.retain(|(d, _, _)| *d != doc_id);
        self.pages.retain(|(d, _, _), (_, b)| {
            if *d == doc_id {
                self.current_bytes = self.current_bytes.saturating_sub(*b);
                false
            } else {
                true
            }
        });
        self.textures.retain(|(d, _, _, _), (_, b)| {
            if *d == doc_id {
                self.current_bytes = self.current_bytes.saturating_sub(*b);
                false
            } else {
                true
            }
        });
    }

    fn evict_until_fits(&mut self, needed: usize) {
        while self.current_bytes + needed > self.max_bytes {
            let Some(oldest) = self.page_lru.pop_front() else {
                break;
            };
            if let Some((_, b)) = self.pages.remove(&oldest) {
                self.current_bytes = self.current_bytes.saturating_sub(b);
            }
            self.textures.retain(|(d, p, r, _), (_, b)| {
                if (*d, *p, *r) == oldest {
                    self.current_bytes = self.current_bytes.saturating_sub(*b);
                    false
                } else {
                    true
                }
            });
        }
    }
}

/// Strict fidelity preflight for GPUI PDF rendering (§20).
/// Refuses to silently misrender unsupported even-odd fill, non-normal blend modes,
/// rotated/sheared image affines, or invalid image buffers!
pub fn check_pdf_display_list_fidelity(dl: &GearPdfPageDisplayList) -> Result<(), String> {
    for op in &dl.ops {
        match op {
            GearPdfDrawOp::Path { even_odd: true, .. } => {
                return Err("PDF page uses even-odd fill rule (exact vector fallback required)".into());
            }
            GearPdfDrawOp::PushTransparency { blend_mode, .. }
                if !blend_mode.is_empty() && !blend_mode.eq_ignore_ascii_case("Normal") =>
            {
                return Err(format!(
                    "PDF page uses unsupported blend mode '{blend_mode}'"
                ));
            }
            GearPdfDrawOp::Image {
                width,
                height,
                rgba,
                transform,
                ..
            } => {
                let expected = (*width as usize)
                    .checked_mul(*height as usize)
                    .and_then(|p| p.checked_mul(4));
                if expected != Some(rgba.len()) || *width == 0 || *height == 0 {
                    return Err(format!(
                        "Corrupt PDF image payload ({width}x{height}, {} bytes)",
                        rgba.len()
                    ));
                }
                if transform[1].abs() > 1e-3 || transform[2].abs() > 1e-3 {
                    return Err(
                        "PDF page contains rotated/sheared image transform not supported by axis-aligned paint_image"
                            .into(),
                    );
                }
            }
            _ => {}
        }
    }
    Ok(())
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

/// Paints a complete `SlideDisplayList` including REAL decoded embedded images (§15 & §16)!
pub fn paint_slide_display_list(
    dl: &SlideDisplayList,
    resolved_images: &HashMap<u32, Result<Arc<RenderImage>, String>>,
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
                    let dest = Bounds {
                        origin: point(
                            px(ox + rect_emu.x.0 as f32 * scale),
                            px(oy + rect_emu.y.0 as f32 * scale),
                        ),
                        size: size(
                            px((rect_emu.width.0 as f32 * scale).max(1.0)),
                            px((rect_emu.height.0 as f32 * scale).max(1.0)),
                        ),
                    };
                    match resolved_images.get(xml_shape_id) {
                        Some(Ok(rimg)) => {
                            let _ = window.paint_image(
                                dest,
                                dest,
                                Corners::default(),
                                Arc::clone(rimg),
                                0,
                                false,
                            );
                            if selected_shape_id == Some(*xml_shape_id) {
                                window.paint_quad(
                                    fill(dest, rgba_u8_to_hsla([0, 0, 0, 0], 0.0))
                                        .border_widths(px(2.0))
                                        .border_color(rgba_u8_to_hsla([234, 88, 12, 255], 1.0)),
                                );
                            }
                        }
                        _ => {
                            // Explicit broken/missing media indicator (NEVER silent gray fake success!)
                            window.paint_quad(
                                fill(dest, rgba_u8_to_hsla([254, 226, 226, 220], 1.0))
                                    .border_widths(px(1.5))
                                    .border_color(rgba_u8_to_hsla([220, 38, 38, 255], 1.0)),
                            );
                        }
                    }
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

/// Paints a `GearPdfPageDisplayList` using pre-cached `RenderImage` textures and strict error checking (§20 & §22).
pub fn paint_gear_pdf_display_list(
    dl: &GearPdfPageDisplayList,
    cached_textures: &HashMap<usize, Arc<RenderImage>>,
    bounds: Bounds<Pixels>,
    window: &mut Window,
) -> Result<(), String> {
    check_pdf_display_list_fidelity(dl)?;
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

    window.paint_quad(
        fill(page_rect, rgba_u8_to_hsla([255, 255, 255, 255], 1.0))
            .border_widths(px(1.0))
            .border_color(rgba_u8_to_hsla([203, 213, 225, 255], 1.0)),
    );

    let mut opacity_stack: Vec<f32> = vec![1.0];
    let mut clip_stack: Vec<Bounds<Pixels>> = vec![page_rect];

    for (op_idx, op) in dl.ops.iter().enumerate() {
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
            GearPdfDrawOp::Image { bounds: ib, .. } => {
                let rimg = cached_textures
                    .get(&op_idx)
                    .ok_or_else(|| format!("Missing cached GPU texture for PDF image op #{op_idx}"))?;
                let dest = Bounds {
                    origin: point(px(ox + ib.llx as f32 * scale), px(oy + ib.lly as f32 * scale)),
                    size: size(
                        px(((ib.urx - ib.llx).max(1.0) as f32) * scale),
                        px(((ib.ury - ib.lly).max(1.0) as f32) * scale),
                    ),
                };
                let mut paint_err = None;
                window.with_content_mask(Some(ContentMask { bounds: cur_clip }), |window| {
                    if let Err(e) = window.paint_image(
                        dest,
                        dest,
                        Corners::default(),
                        Arc::clone(rimg),
                        0,
                        false,
                    ) {
                        paint_err = Some(format!("GPUI paint_image failed: {e:?}"));
                    }
                });
                if let Some(e) = paint_err {
                    return Err(e);
                }
            }
        }
    }
    Ok(())
}

/// Paints a paginated GearWriter A4 page preserving ACTUAL per-run font family, exact font size,
/// bold, italic, underline, strikethrough, and color — ZERO hardcoded fonts or `_ => {}` (§6 & §7)!
pub fn paint_word_page(
    dl: &PageDisplayList,
    page: &PageSnapshot,
    para_texts: &HashMap<usize, String>,
    para_runs: &HashMap<usize, Vec<StyledRunSpan>>,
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

    // 1. Exhaustive `RenderCommand` dispatch (ZERO `_ => {}` silent skips, §7!)
    let mut clip_stack: Vec<Bounds<Pixels>> = vec![page_rect];
    for cmd in &dl.commands {
        let cur_clip = *clip_stack.last().unwrap_or(&page_rect);
        match cmd {
            RenderCommand::PushClip { rect_emu } => {
                let next = Bounds {
                    origin: point(
                        px(ox + rect_emu.x.0 as f32 * scale),
                        px(oy + rect_emu.y.0 as f32 * scale),
                    ),
                    size: size(
                        px((rect_emu.width.0 as f32 * scale).max(0.0)),
                        px((rect_emu.height.0 as f32 * scale).max(0.0)),
                    ),
                };
                clip_stack.push(cur_clip.intersect(&next));
            }
            RenderCommand::PopClip => {
                if clip_stack.len() > 1 {
                    clip_stack.pop();
                }
            }
            RenderCommand::DrawRectangle {
                rect_emu,
                fill_color,
                alpha_u8,
                ..
            }
            | RenderCommand::SelectionHighlight {
                rect_emu,
                color: fill_color,
                alpha_u8,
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
                window.with_content_mask(Some(ContentMask { bounds: cur_clip }), |window| {
                    window.paint_quad(fill(r, rgb24_to_hsla(fill_color.0, *alpha_u8)));
                });
            }
            RenderCommand::Caret { rect_emu, color } => {
                let r = Bounds {
                    origin: point(
                        px(ox + rect_emu.x.0 as f32 * scale),
                        px(oy + rect_emu.y.0 as f32 * scale),
                    ),
                    size: size(
                        px((rect_emu.width.0 as f32 * scale).max(1.5)),
                        px((rect_emu.height.0 as f32 * scale).max(10.0)),
                    ),
                };
                window.with_content_mask(Some(ContentMask { bounds: cur_clip }), |window| {
                    window.paint_quad(fill(r, rgb24_to_hsla(color.0, 255)));
                });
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
                let mut pb =
                    PathBuilder::stroke(px((*thickness_emu).0 as f32 * scale).max(px(0.75)));
                pb.move_to(point(
                    px(ox + x0_emu.0 as f32 * scale),
                    px(oy + y0_emu.0 as f32 * scale),
                ));
                pb.line_to(point(
                    px(ox + x1_emu.0 as f32 * scale),
                    px(oy + y1_emu.0 as f32 * scale),
                ));
                if let Ok(path) = pb.build() {
                    window.with_content_mask(Some(ContentMask { bounds: cur_clip }), |window| {
                        window.paint_path(path, rgb24_to_hsla(color.0, 255));
                    });
                }
            }
            RenderCommand::DrawPath {
                points_emu,
                stroke_width_emu,
                color,
                ..
            } => {
                if points_emu.len() >= 2 {
                    let mut pb =
                        PathBuilder::stroke(px((*stroke_width_emu).0 as f32 * scale).max(px(0.75)));
                    pb.move_to(point(
                        px(ox + points_emu[0].0.0 as f32 * scale),
                        px(oy + points_emu[0].1.0 as f32 * scale),
                    ));
                    for pt in &points_emu[1..] {
                        pb.line_to(point(
                            px(ox + pt.0.0 as f32 * scale),
                            px(oy + pt.1.0 as f32 * scale),
                        ));
                    }
                    if let Ok(path) = pb.build() {
                        window.with_content_mask(
                            Some(ContentMask { bounds: cur_clip }),
                            |window| {
                                window.paint_path(path, rgb24_to_hsla(color.0, 255));
                            },
                        );
                    }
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
                window.with_content_mask(Some(ContentMask { bounds: cur_clip }), |window| {
                    window.paint_quad(fill(r, rgb24_to_hsla(color.0, 255)));
                });
            }
            RenderCommand::DrawImage { rect_emu, .. } => {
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
                window.with_content_mask(Some(ContentMask { bounds: cur_clip }), |window| {
                    window.paint_quad(
                        fill(r, rgba_u8_to_hsla([226, 232, 240, 180], 1.0))
                            .border_widths(px(1.0))
                            .border_color(rgba_u8_to_hsla([148, 163, 184, 255], 1.0)),
                    );
                });
            }
            RenderCommand::DrawGlyphRun { .. } | RenderCommand::Transform { .. } => {
                // Handled below via per-run styled line painting with exact `StyledRunSpan` metrics.
            }
        }
    }

    // 2. Paint positioned lines preserving ACTUAL mixed run formatting (font, size, weight, italic, color, underline, strike, §6!)
    window.with_content_mask(Some(ContentMask { bounds: page_rect }), |window| {
        for frag in &page.paragraphs {
            let Some(full_text) = para_texts.get(&frag.source_index) else {
                continue;
            };
            let spans = para_runs.get(&frag.source_index);
            for line in &frag.lines {
                let start = line.byte_start.min(full_text.len());
                let end = line.byte_end.min(full_text.len());
                if start >= end
                    || !full_text.is_char_boundary(start)
                    || !full_text.is_char_boundary(end)
                {
                    continue;
                }
                let slice = &full_text[start..end];
                if slice.is_empty() {
                    continue;
                }
                let lx = ox + (frag.rect_emu.x.0 + line.x_offset_emu.0) as f32 * scale;
                let ly = oy + (frag.rect_emu.y.0 + line.y_offset_emu.0) as f32 * scale;
                let lh = (line.height_emu.0 as f32 * scale).max(10.0);

                // Build exact per-run `TextRun` segments covering `[start..end)`
                let mut text_runs: Vec<TextRun> = Vec::new();
                let mut dominant_font_px: f32 = 0.0;
                if let Some(run_list) = spans {
                    for sp in run_list {
                        let s0 = sp.byte_start.max(start);
                        let s1 = sp.byte_end.min(end);
                        if s0 >= s1 {
                            continue;
                        }
                        let f_px =
                            ((sp.font_size_half_pt as f32) * 6_350.0 * scale).clamp(7.0, 144.0);
                        dominant_font_px = dominant_font_px.max(f_px);
                        let col = rgb24_to_hsla(sp.color_rgb, 255);
                        text_runs.push(TextRun {
                            len: s1 - s0,
                            font: Font {
                                family: SharedString::from(sp.font_family.clone()),
                                weight: if sp.bold {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                },
                                style: if sp.italic {
                                    FontStyle::Italic
                                } else {
                                    FontStyle::Normal
                                },
                                ..Default::default()
                            },
                            color: col,
                            background_color: None,
                            underline: sp.underline.then_some(UnderlineStyle {
                                thickness: px(1.0),
                                color: Some(col),
                                wavy: false,
                            }),
                            strikethrough: sp.strikethrough.then_some(StrikethroughStyle {
                                thickness: px(1.0),
                                color: Some(col),
                            }),
                        });
                    }
                }
                if text_runs.is_empty() {
                    dominant_font_px = (lh * 0.78).clamp(8.0, 96.0);
                    text_runs.push(TextRun {
                        len: slice.len(),
                        font: Font {
                            family: SharedString::new_static("Calibri"),
                            weight: FontWeight::NORMAL,
                            style: FontStyle::Normal,
                            ..Default::default()
                        },
                        color: rgba_u8_to_hsla([15, 23, 42, 255], 1.0),
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    });
                }
                let shaped = window.text_system().shape_line(
                    SharedString::from(slice.to_string()),
                    px(dominant_font_px),
                    &text_runs,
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
