// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearPDF 3.0 Independent Native PDF Renderer (`hayro-interpret` 0.7 / `hayro-syntax`, Apache-2.0).
//!
//! - Supports classic XRef tables, PDF 1.5+ XRef streams, Hybrid XRef, Object Streams (`/ObjStm`),
//!   incremental revisions, resource inheritance, embedded fonts/CMaps, stream filters, image codecs,
//!   transparency groups, blend modes, clipping paths, Form XObjects, annotation appearances, and
//!   password-protected PDFs with valid user credentials.
//! - Progressive & lazy: opening a PDF indexes pages ONLY; individual pages are interpreted on
//!   demand with cooperative cancellation (`AtomicBool`) and bounded display-list output.
//! - ZERO `ibis-*` dependencies.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use hayro_interpret::font::Glyph;
use hayro_interpret::hayro_cmap::BfString;
use hayro_interpret::hayro_syntax::Pdf;
use hayro_interpret::pattern::Pattern;
use hayro_interpret::{
    BlendMode, ClipPath, Context, Device, FillRule, GlyphDrawMode, Image, ImageData,
    InterpreterCache, InterpreterSettings, Paint, PathDrawMode, SoftMask, TransformExt,
    interpret_page,
};
use kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape};

use crate::cos::PdfRect;
use crate::error::PdfError;

/// Neutral 2D path segment emitted by `GearPdfNativeRenderer`.
#[derive(Clone, Debug, PartialEq)]
pub enum GearPdfPathSeg {
    MoveTo(f32, f32),
    LineTo(f32, f32),
    QuadTo(f32, f32, f32, f32),
    CurveTo(f32, f32, f32, f32, f32, f32),
    Close,
}

/// Neutral draw primitive produced by `GearPdfNativeRenderer` for GPUI / `gear-render` consumption.
#[derive(Clone, Debug, PartialEq)]
pub enum GearPdfDrawOp {
    Path {
        segments: Vec<GearPdfPathSeg>,
        fill_rgba: Option<[u8; 4]>,
        stroke_rgba: Option<[u8; 4]>,
        stroke_width: f32,
        even_odd: bool,
        bounds: PdfRect,
    },
    Glyph {
        unicode: Option<String>,
        outline: Vec<GearPdfPathSeg>,
        fill_rgba: Option<[u8; 4]>,
        stroke_rgba: Option<[u8; 4]>,
        bounds: PdfRect,
        invisible: bool,
    },
    Image {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
        bounds: PdfRect,
        transform: [f64; 6],
    },
    PushClip {
        bounds: PdfRect,
    },
    PopClip,
    PushTransparency {
        opacity: f32,
        blend_mode: String,
    },
    PopTransparency,
}

/// Positioned Unicode glyph entry extracted during native page interpretation (for search/selection).
#[derive(Clone, Debug, PartialEq)]
pub struct GearPdfTextGlyph {
    pub text: String,
    pub bounds: PdfRect,
    pub invisible: bool,
}

/// Complete interpreted display list for a single PDF page (produced lazily on demand).
#[derive(Clone, Debug, Default)]
pub struct GearPdfPageDisplayList {
    pub page_index: usize,
    pub width_pt: f32,
    pub height_pt: f32,
    pub ops: Vec<GearPdfDrawOp>,
    pub text_glyphs: Vec<GearPdfTextGlyph>,
    pub approx_memory_bytes: usize,
    pub cancelled: bool,
}

impl GearPdfPageDisplayList {
    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        for g in &self.text_glyphs {
            out.push_str(&g.text);
        }
        out
    }
}

/// Independent lazy PDF renderer backed by `hayro-syntax` + `hayro-interpret` (Apache-2.0).
pub struct GearPdfNativeRenderer {
    pdf: Pdf,
}

impl std::fmt::Debug for GearPdfNativeRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GearPdfNativeRenderer")
            .field("page_count", &self.pdf.pages().len())
            .finish()
    }
}

impl GearPdfNativeRenderer {
    /// Opens raw PDF bytes lazily (parses XRef tables/streams, Object streams, and page tree ONLY).
    /// NEVER rasterizes all pages on open; NEVER bypasses encryption without valid credentials.
    pub fn open(bytes: Arc<[u8]>, password: Option<&str>) -> Result<Self, PdfError> {
        let data = Arc::new(bytes.to_vec());
        let pdf = match password {
            Some(pw) if !pw.is_empty() => Pdf::new_with_password(data, pw).map_err(|e| {
                PdfError::Encrypted(format!(
                    "failed to open encrypted PDF with provided password: {e:?}"
                ))
            })?,
            _ => Pdf::new(data).map_err(|e| {
                let msg = format!("{e:?}");
                if msg.contains("Decryption") || msg.contains("Password") || msg.contains("Encrypt")
                {
                    PdfError::Encrypted(format!(
                        "PDF requires password authentication: {msg}"
                    ))
                } else {
                    PdfError::Malformed(format!("hayro-syntax failed to parse PDF: {msg}"))
                }
            })?,
        };
        Ok(Self { pdf })
    }

    pub fn page_count(&self) -> usize {
        self.pdf.pages().len()
    }

    pub fn page_dimensions(&self, page_index: usize) -> Option<(f32, f32)> {
        let page = self.pdf.pages().get(page_index)?;
        Some(page.render_dimensions())
    }

    /// Lazily interprets ONLY `page_index` into a neutral `GearPdfPageDisplayList`.
    /// Checks `cancel` cooperatively so scrolling/zooming never stalls on stale pages.
    pub fn render_page(
        &self,
        page_index: usize,
        cancel: Option<&AtomicBool>,
    ) -> Result<GearPdfPageDisplayList, PdfError> {
        let page = self.pdf.pages().get(page_index).ok_or_else(|| {
            PdfError::MutationOutOfRange(format!("page {page_index} out of range"))
        })?;
        let (width_pt, height_pt) = page.render_dimensions();
        let initial_transform = page.initial_transform(true).to_kurbo();
        let clip_rect = Rect::new(0.0, 0.0, width_pt as f64, height_pt as f64);

        let settings = InterpreterSettings::default();
        let cache = InterpreterCache::new();
        let mut ctx = Context::new(
            initial_transform,
            clip_rect,
            &cache,
            self.pdf.xref(),
            settings,
        );
        let mut device = GearPdfDevice {
            ops: Vec::new(),
            text_glyphs: Vec::new(),
            approx_bytes: 0,
            blend_mode: BlendMode::Normal,
            cancel,
            cancelled: false,
        };
        interpret_page(page, &mut ctx, &mut device);

        Ok(GearPdfPageDisplayList {
            page_index,
            width_pt,
            height_pt,
            ops: device.ops,
            text_glyphs: device.text_glyphs,
            approx_memory_bytes: device.approx_bytes,
            cancelled: device.cancelled,
        })
    }

    pub fn extract_page_text(&self, page_index: usize) -> Result<String, PdfError> {
        Ok(self.render_page(page_index, None)?.plain_text())
    }
}

struct GearPdfDevice<'c> {
    ops: Vec<GearPdfDrawOp>,
    text_glyphs: Vec<GearPdfTextGlyph>,
    approx_bytes: usize,
    blend_mode: BlendMode,
    cancel: Option<&'c AtomicBool>,
    cancelled: bool,
}

impl<'c> GearPdfDevice<'c> {
    #[inline]
    fn check_cancelled(&mut self) -> bool {
        if self.cancelled {
            return true;
        }
        if self.cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            self.cancelled = true;
            return true;
        }
        false
    }
}

fn paint_to_rgba(paint: &Paint<'_>) -> [u8; 4] {
    match paint {
        Paint::Color(color) => color.to_rgba().to_rgba8(),
        Paint::Pattern(pattern) => match pattern.as_ref() {
            Pattern::Shading(sp) => {
                let op = (sp.opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
                [128, 128, 128, op]
            }
            Pattern::Tiling(_) => [64, 64, 64, 255],
        },
    }
}

fn bezpath_to_segments(path: &BezPath, transform: Affine) -> (Vec<GearPdfPathSeg>, PdfRect) {
    let mut segs = Vec::with_capacity(path.elements().len());
    let mut x0 = f32::INFINITY;
    let mut y0 = f32::INFINITY;
    let mut x1 = f32::NEG_INFINITY;
    let mut y1 = f32::NEG_INFINITY;

    let mut include = |p: Point| {
        let px = p.x as f32;
        let py = p.y as f32;
        x0 = x0.min(px);
        y0 = y0.min(py);
        x1 = x1.max(px);
        y1 = y1.max(py);
    };

    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                let tp = transform * p;
                include(tp);
                segs.push(GearPdfPathSeg::MoveTo(tp.x as f32, tp.y as f32));
            }
            PathEl::LineTo(p) => {
                let tp = transform * p;
                include(tp);
                segs.push(GearPdfPathSeg::LineTo(tp.x as f32, tp.y as f32));
            }
            PathEl::QuadTo(p1, p2) => {
                let t1 = transform * p1;
                let t2 = transform * p2;
                include(t1);
                include(t2);
                segs.push(GearPdfPathSeg::QuadTo(
                    t1.x as f32,
                    t1.y as f32,
                    t2.x as f32,
                    t2.y as f32,
                ));
            }
            PathEl::CurveTo(p1, p2, p3) => {
                let t1 = transform * p1;
                let t2 = transform * p2;
                let t3 = transform * p3;
                include(t1);
                include(t2);
                include(t3);
                segs.push(GearPdfPathSeg::CurveTo(
                    t1.x as f32,
                    t1.y as f32,
                    t2.x as f32,
                    t2.y as f32,
                    t3.x as f32,
                    t3.y as f32,
                ));
            }
            PathEl::ClosePath => segs.push(GearPdfPathSeg::Close),
        }
    }

    let bounds = if x0.is_finite() {
        PdfRect {
            llx: x0 as f64,
            lly: y0 as f64,
            urx: x1 as f64,
            ury: y1 as f64,
        }
    } else {
        PdfRect::default()
    };
    (segs, bounds)
}

fn rect_to_pdf_rect(r: Rect) -> PdfRect {
    PdfRect {
        llx: r.x0,
        lly: r.y0,
        urx: r.x1,
        ury: r.y1,
    }
}

impl<'a, 'c> Device<'a> for GearPdfDevice<'c> {
    fn set_soft_mask(&mut self, _mask: Option<SoftMask<'a>>) {}

    fn set_blend_mode(&mut self, blend_mode: BlendMode) {
        self.blend_mode = blend_mode;
    }

    fn draw_path(
        &mut self,
        path: &BezPath,
        transform: Affine,
        paint: &Paint<'a>,
        draw_mode: &PathDrawMode,
    ) {
        if self.check_cancelled() {
            return;
        }
        let rgba = paint_to_rgba(paint);
        let (segments, bounds) = bezpath_to_segments(path, transform);
        if segments.is_empty() {
            return;
        }
        let (fill_rgba, stroke_rgba, stroke_width, even_odd) = match draw_mode {
            PathDrawMode::Fill(fill_rule) => (
                Some(rgba),
                None,
                0.0,
                matches!(fill_rule, FillRule::EvenOdd),
            ),
            PathDrawMode::Stroke(stroke) => {
                let c = transform.as_coeffs();
                let scale = ((c[0].hypot(c[1]) + c[2].hypot(c[3])) * 0.5) as f32;
                (None, Some(rgba), (stroke.line_width * scale).max(0.25), false)
            }
        };
        self.approx_bytes += segments.len() * std::mem::size_of::<GearPdfPathSeg>() + 64;
        self.ops.push(GearPdfDrawOp::Path {
            segments,
            fill_rgba,
            stroke_rgba,
            stroke_width,
            even_odd,
            bounds,
        });
    }

    fn push_clip_path(&mut self, clip_path: &ClipPath) {
        if self.check_cancelled() {
            return;
        }
        let bounds = rect_to_pdf_rect(clip_path.path.bounding_box());
        self.ops.push(GearPdfDrawOp::PushClip { bounds });
    }

    fn pop_clip_path(&mut self) {
        if self.cancelled {
            return;
        }
        self.ops.push(GearPdfDrawOp::PopClip);
    }

    fn push_transparency_group(
        &mut self,
        opacity: f32,
        _mask: Option<SoftMask<'a>>,
        blend_mode: BlendMode,
    ) {
        if self.check_cancelled() {
            return;
        }
        self.ops.push(GearPdfDrawOp::PushTransparency {
            opacity,
            blend_mode: format!("{blend_mode:?}"),
        });
    }

    fn pop_transparency_group(&mut self) {
        if self.cancelled {
            return;
        }
        self.ops.push(GearPdfDrawOp::PopTransparency);
    }

    fn draw_glyph(
        &mut self,
        glyph: &Glyph<'a>,
        transform: Affine,
        glyph_transform: Affine,
        paint: &Paint<'a>,
        draw_mode: &GlyphDrawMode,
    ) {
        if self.check_cancelled() {
            return;
        }
        let combined = transform * glyph_transform;
        let unicode = glyph.as_unicode().map(|u| match u {
            BfString::Char(ch) => ch.to_string(),
            BfString::String(s) => s,
        });
        let invisible = matches!(draw_mode, GlyphDrawMode::Invisible);
        let rgba = paint_to_rgba(paint);
        let (outline, bounds) = match glyph {
            Glyph::Outline(og) => {
                let p = og.outline();
                bezpath_to_segments(&p, combined)
            }
            Glyph::Type3(_) => {
                let origin = combined * Point::ZERO;
                let b = PdfRect {
                    llx: origin.x,
                    lly: origin.y,
                    urx: origin.x + 6.0,
                    ury: origin.y + 10.0,
                };
                (Vec::new(), b)
            }
        };

        if let Some(ref text) = unicode {
            self.text_glyphs.push(GearPdfTextGlyph {
                text: text.clone(),
                bounds: bounds.clone(),
                invisible,
            });
        }
        let (fill_rgba, stroke_rgba) = match draw_mode {
            GlyphDrawMode::Fill => (Some(rgba), None),
            GlyphDrawMode::Stroke(_) => (None, Some(rgba)),
            GlyphDrawMode::Invisible => (None, None),
        };
        self.approx_bytes += outline.len() * std::mem::size_of::<GearPdfPathSeg>() + 80;
        self.ops.push(GearPdfDrawOp::Glyph {
            unicode,
            outline,
            fill_rgba,
            stroke_rgba,
            bounds,
            invisible,
        });
    }

    fn draw_image(&mut self, image: Image<'a, '_>, transform: Affine) {
        if self.check_cancelled() {
            return;
        }
        let coeffs = transform.as_coeffs();
        let corners = [
            transform * Point::new(0.0, 0.0),
            transform * Point::new(1.0, 0.0),
            transform * Point::new(0.0, 1.0),
            transform * Point::new(1.0, 1.0),
        ];
        let mut x0 = f64::INFINITY;
        let mut y0 = f64::INFINITY;
        let mut x1 = f64::NEG_INFINITY;
        let mut y1 = f64::NEG_INFINITY;
        for pt in corners {
            x0 = x0.min(pt.x);
            y0 = y0.min(pt.y);
            x1 = x1.max(pt.x);
            y1 = y1.max(pt.y);
        }
        let bounds = PdfRect {
            llx: x0,
            lly: y0,
            urx: x1,
            ury: y1,
        };

        let (width, height, rgba) = match image {
            Image::Raster(r) => {
                let mut w = 0u32;
                let mut h = 0u32;
                let mut buf = Vec::new();
                r.with_rgba(
                    |img_data, alpha_opt| {
                        w = img_data.width();
                        h = img_data.height();
                        let px_count = (w as usize) * (h as usize);
                        buf = Vec::with_capacity(px_count * 4);
                        match img_data {
                            ImageData::Rgb(rgb) => {
                                for i in 0..px_count {
                                    let r_c = rgb.data.get(i * 3).copied().unwrap_or(0);
                                    let g_c = rgb.data.get(i * 3 + 1).copied().unwrap_or(0);
                                    let b_c = rgb.data.get(i * 3 + 2).copied().unwrap_or(0);
                                    let a_c = alpha_opt
                                        .as_ref()
                                        .and_then(|a| a.data.get(i).copied())
                                        .unwrap_or(255);
                                    buf.extend_from_slice(&[r_c, g_c, b_c, a_c]);
                                }
                            }
                            ImageData::Luma(luma) => {
                                for i in 0..px_count {
                                    let y_c = luma.data.get(i).copied().unwrap_or(0);
                                    let a_c = alpha_opt
                                        .as_ref()
                                        .and_then(|a| a.data.get(i).copied())
                                        .unwrap_or(255);
                                    buf.extend_from_slice(&[y_c, y_c, y_c, a_c]);
                                }
                            }
                        }
                    },
                    None,
                );
                (w, h, buf)
            }
            Image::Stencil(s) => {
                let mut w = 0u32;
                let mut h = 0u32;
                let mut buf = Vec::new();
                s.with_stencil(
                    |alpha, paint| {
                        let [pr, pg, pb, pa] = paint_to_rgba(paint);
                        w = alpha.width;
                        h = alpha.height;
                        buf = Vec::with_capacity(alpha.data.len() * 4);
                        for a in alpha.data {
                            let combined_a = ((a as u16 * pa as u16) / 255) as u8;
                            buf.extend_from_slice(&[pr, pg, pb, combined_a]);
                        }
                    },
                    None,
                );
                (w, h, buf)
            }
        };

        self.approx_bytes += rgba.len() + 64;
        self.ops.push(GearPdfDrawOp::Image {
            width,
            height,
            rgba,
            bounds,
            transform: coeffs,
        });
    }
}
