// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice contributors.
//! Real GPUI GPU Adapter & Virtualized Page Canvas for `gear-render` 1.0 (§3, §4, §5, §6).
//!
//! - Renders pre-shaped `PositionedGlyph`s directly via GPUI's GPU glyph atlas
//!   (`window.paint_glyph`) using the exact `(FontFaceId, glyph_id, x_emu, y_emu)` computed by
//!   `GearTypography` + `GearLayout` — ZERO re-shaping!
//! - Implements `PushClip`/`PopClip` via `window.with_content_mask` and `DrawPath` via
//!   `PathBuilder` + `window.paint_path`.
//! - Virtualizes page painting via `gear_render::PageViewportScheduler` (visible pages + ±1
//!   overscan ONLY), NEVER rasterizing the entire document and NEVER resetting scroll offset!

#[cfg(not(target_family = "wasm"))]
use std::cell::RefCell;
#[cfg(not(target_family = "wasm"))]
use std::collections::HashMap;
#[cfg(not(target_family = "wasm"))]
use std::sync::{Arc, Mutex};

#[cfg(not(target_family = "wasm"))]
use gear_layout::emu_to_px;
#[cfg(not(target_family = "wasm"))]
use gear_model_primitives::{Emu, RgbColor};
#[cfg(not(target_family = "wasm"))]
use gear_render::{
    PageDisplayList, PageInteractionOverlay, PageViewportScheduler, RenderCommand,
};
#[cfg(not(target_family = "wasm"))]
use gear_typography::{FontDatabase, FontFaceId, FontStyle as GearFontStyle};
#[cfg(not(target_family = "wasm"))]
use gear_writer::NativeWordSession;
#[cfg(not(target_family = "wasm"))]
use gpui_kit::{
    AnyElement, Bounds, ContentMask, Font, FontFeatures, FontId, FontStyle, FontWeight, GlyphId,
    Hsla, IntoElement, ParentElement, PathBuilder, Pixels, Point, SharedString, Styled, Window,
    canvas, div, fill, point, px, rgba, size,
};

#[cfg(not(target_family = "wasm"))]
const PAGE_GAP_PX: f64 = 16.0;
#[cfg(not(target_family = "wasm"))]
const MAX_GPUI_FONT_ID_CACHE: usize = 128;
#[cfg(not(target_family = "wasm"))]
const MAX_GPUI_IMAGE_TEXTURE_CACHE: usize = 64;

#[cfg(not(target_family = "wasm"))]
thread_local! {
    /// Bounded cache mapping `gear_typography::FontFaceId -> gpui_kit::FontId` for GPU glyph atlas reuse.
    static GPUI_FONT_IDS: RefCell<HashMap<FontFaceId, Option<FontId>>> =
        RefCell::new(HashMap::new());
    /// Bounded GPU texture cache for decoded inline/floating DOCX images (`resource_key -> RenderImage`).
    static GPUI_IMAGE_TEXTURES: RefCell<HashMap<String, Arc<gpui_kit::RenderImage>>> =
        RefCell::new(HashMap::new());
}

/// Registers decoded RGBA image bytes into the bounded GPU texture cache so `RenderCommand::DrawImage`
/// paints real GPU textures without re-decoding every frame (`GearRender` 1.1).
#[cfg(not(target_family = "wasm"))]
pub fn register_native_word_image_texture(
    resource_key: String,
    image: Arc<gpui_kit::RenderImage>,
) {
    GPUI_IMAGE_TEXTURES.with(|cache| {
        let mut map = cache.borrow_mut();
        if map.len() >= MAX_GPUI_IMAGE_TEXTURE_CACHE {
            map.clear();
        }
        map.insert(resource_key, image);
    });
}

#[cfg(not(target_family = "wasm"))]
fn resolve_gpui_font_id(face_id: FontFaceId, window: &Window) -> Option<FontId> {
    GPUI_FONT_IDS.with(|cache| {
        if let Some(&hit) = cache.borrow().get(&face_id) {
            return hit;
        }
        let db = FontDatabase::global();
        let resolved = db.face_info(face_id).map(|info| {
            let font = Font {
                family: SharedString::from(info.family.clone()),
                features: FontFeatures::default(),
                fallbacks: None,
                weight: FontWeight(info.weight.0 as f32),
                style: match info.style {
                    GearFontStyle::Normal => FontStyle::Normal,
                    GearFontStyle::Italic => FontStyle::Italic,
                    GearFontStyle::Oblique => FontStyle::Oblique,
                },
            };
            window.text_system().resolve_font(&font)
        });
        let mut map = cache.borrow_mut();
        if map.len() >= MAX_GPUI_FONT_ID_CACHE {
            map.clear();
        }
        map.insert(face_id, resolved);
        resolved
    })
}

#[cfg(not(target_family = "wasm"))]
#[inline]
fn rgb_to_hsla(rgb: RgbColor, alpha_u8: u8) -> Hsla {
    let packed = ((rgb.0 & 0x00FF_FFFF) << 8) | (alpha_u8 as u32);
    rgba(packed).into()
}

#[cfg(not(target_family = "wasm"))]
#[inline]
fn scale_emu(v: Emu, dpi: f64, zoom: f64) -> Pixels {
    px(emu_to_px(v, dpi, zoom) as f32)
}

/// Paints a single cached `PageDisplayList` + transient `PageInteractionOverlay` into a GPUI
/// `Window` at `page_origin` using GPU-accelerated GPUI primitives (`paint_quad`, `paint_glyph`,
/// `paint_path`, `with_content_mask`).
#[cfg(not(target_family = "wasm"))]
pub fn paint_gear_page_display_list(
    display_list: &PageDisplayList,
    overlay: Option<&PageInteractionOverlay>,
    page_origin: Point<Pixels>,
    dpi: f64,
    zoom: f64,
    window: &mut Window,
) {
    paint_command_slice(&display_list.commands, page_origin, dpi, zoom, window);
    if let Some(ov) = overlay {
        paint_command_slice(&ov.commands, page_origin, dpi, zoom, window);
    }
}

#[cfg(not(target_family = "wasm"))]
fn paint_command_slice(
    commands: &[RenderCommand],
    base_origin: Point<Pixels>,
    dpi: f64,
    base_zoom: f64,
    window: &mut Window,
) {
    let mut origin = base_origin;
    let mut zoom = base_zoom;
    let mut i = 0usize;
    while i < commands.len() {
        match &commands[i] {
            RenderCommand::PushClip { rect_emu } => {
                // Find matching PopClip at the same nesting depth and execute inside `with_content_mask`.
                let mut depth = 1usize;
                let mut end = i + 1;
                while end < commands.len() && depth > 0 {
                    match commands[end] {
                        RenderCommand::PushClip { .. } => depth += 1,
                        RenderCommand::PopClip => depth -= 1,
                        _ => {}
                    }
                    if depth > 0 {
                        end += 1;
                    }
                }
                let clip_bounds = Bounds::new(
                    point(
                        origin.x + scale_emu(rect_emu.x, dpi, zoom),
                        origin.y + scale_emu(rect_emu.y, dpi, zoom),
                    ),
                    size(
                        scale_emu(rect_emu.width, dpi, zoom),
                        scale_emu(rect_emu.height, dpi, zoom),
                    ),
                );
                let inner = &commands[i + 1..end.min(commands.len())];
                window.with_content_mask(Some(ContentMask { bounds: clip_bounds }), |window| {
                    paint_command_slice(inner, origin, dpi, zoom, window);
                });
                i = end.saturating_add(1);
                continue;
            }
            RenderCommand::PopClip => {}
            RenderCommand::DrawRectangle {
                rect_emu,
                fill_color,
                alpha_u8,
                ..
            } => {
                let bounds = Bounds::new(
                    point(
                        origin.x + scale_emu(rect_emu.x, dpi, zoom),
                        origin.y + scale_emu(rect_emu.y, dpi, zoom),
                    ),
                    size(
                        scale_emu(rect_emu.width, dpi, zoom),
                        scale_emu(rect_emu.height, dpi, zoom),
                    ),
                );
                window.paint_quad(fill(bounds, rgb_to_hsla(*fill_color, *alpha_u8)));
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
                let x0 = emu_to_px(*x0_emu, dpi, zoom) as f32;
                let y0 = emu_to_px(*y0_emu, dpi, zoom) as f32;
                let x1 = emu_to_px(*x1_emu, dpi, zoom) as f32;
                let y1 = emu_to_px(*y1_emu, dpi, zoom) as f32;
                let t = (emu_to_px(*thickness_emu, dpi, zoom) as f32).max(1.0);
                let bounds = Bounds::new(
                    point(origin.x + px(x0.min(x1)), origin.y + px(y0.min(y1))),
                    size(px((x1 - x0).abs().max(t)), px((y1 - y0).abs().max(t))),
                );
                window.paint_quad(fill(bounds, rgb_to_hsla(*color, 255)));
            }
            RenderCommand::DrawTextDecoration {
                rect_emu, color, ..
            } => {
                let bounds = Bounds::new(
                    point(
                        origin.x + scale_emu(rect_emu.x, dpi, zoom),
                        origin.y + scale_emu(rect_emu.y, dpi, zoom),
                    ),
                    size(
                        scale_emu(rect_emu.width, dpi, zoom),
                        scale_emu(rect_emu.height, dpi, zoom).max(px(1.0)),
                    ),
                );
                window.paint_quad(fill(bounds, rgb_to_hsla(*color, 255)));
            }
            RenderCommand::DrawPath {
                points_emu,
                stroke_width_emu,
                color,
                ..
            } => {
                if points_emu.len() >= 2 {
                    let sw = (emu_to_px(*stroke_width_emu, dpi, zoom) as f32).max(1.0);
                    let mut pb = PathBuilder::stroke(px(sw));
                    let p0 = point(
                        origin.x + scale_emu(points_emu[0].0, dpi, zoom),
                        origin.y + scale_emu(points_emu[0].1, dpi, zoom),
                    );
                    pb.move_to(p0);
                    for &(px_emu, py_emu) in &points_emu[1..] {
                        pb.line_to(point(
                            origin.x + scale_emu(px_emu, dpi, zoom),
                            origin.y + scale_emu(py_emu, dpi, zoom),
                        ));
                    }
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, rgb_to_hsla(*color, 255));
                    }
                }
            }
            RenderCommand::SelectionHighlight {
                rect_emu,
                color,
                alpha_u8,
            } => {
                let bounds = Bounds::new(
                    point(
                        origin.x + scale_emu(rect_emu.x, dpi, zoom),
                        origin.y + scale_emu(rect_emu.y, dpi, zoom),
                    ),
                    size(
                        scale_emu(rect_emu.width, dpi, zoom),
                        scale_emu(rect_emu.height, dpi, zoom),
                    ),
                );
                window.paint_quad(fill(bounds, rgb_to_hsla(*color, *alpha_u8)));
            }
            RenderCommand::Caret { rect_emu, color } => {
                let bounds = Bounds::new(
                    point(
                        origin.x + scale_emu(rect_emu.x, dpi, zoom),
                        origin.y + scale_emu(rect_emu.y, dpi, zoom),
                    ),
                    size(
                        scale_emu(rect_emu.width, dpi, zoom).max(px(1.5)),
                        scale_emu(rect_emu.height, dpi, zoom),
                    ),
                );
                window.paint_quad(fill(bounds, rgb_to_hsla(*color, 255)));
            }
            RenderCommand::DrawGlyphRun {
                face_id,
                font_size,
                color,
                glyphs,
                ..
            } => {
                // Single typography truth (§3, §4): paint exact pre-shaped glyph IDs directly into
                // GPUI's GPU glyph atlas without re-shaping!
                let font_px = ((font_size.0 as f64) * 0.5 * dpi * zoom / 72.0).max(2.0) as f32;
                let glyph_color = rgb_to_hsla(*color, 255);
                let gpui_font = resolve_gpui_font_id(*face_id, window);

                for g in glyphs {
                    let gx = emu_to_px(g.x_emu, dpi, zoom) as f32;
                    let gy = emu_to_px(g.y_emu, dpi, zoom) as f32;
                    if !g.is_missing {
                        if let Some(fid) = gpui_font {
                            let _ = window.paint_glyph(
                                point(origin.x + px(gx), origin.y + px(gy)),
                                fid,
                                GlyphId(g.glyph_id),
                                px(font_px),
                                glyph_color,
                            );
                            continue;
                        }
                    }
                    // Explicit `.notdef` box so missing glyphs are NEVER silently dropped!
                    let gw = (emu_to_px(g.advance_emu, dpi, zoom) as f32).max(font_px * 0.45);
                    let bounds = Bounds::new(
                        point(origin.x + px(gx), origin.y + px(gy - font_px * 0.8)),
                        size(px(gw), px(font_px * 0.85)),
                    );
                    window.paint_quad(fill(bounds, glyph_color.opacity(0.25)));
                }
            }
            RenderCommand::DrawImage {
                resource_key,
                rect_emu,
                crop,
                ..
            } => {
                // Real GPU image texture adapter with DrawingML crop clipping (GearRender 1.1).
                let dst_x = origin.x + scale_emu(rect_emu.x, dpi, zoom);
                let dst_y = origin.y + scale_emu(rect_emu.y, dpi, zoom);
                let dst_w = scale_emu(rect_emu.width, dpi, zoom).max(px(1.0));
                let dst_h = scale_emu(rect_emu.height, dpi, zoom).max(px(1.0));
                let target_bounds = Bounds::new(point(dst_x, dst_y), size(dst_w, dst_h));

                let cached_tex = GPUI_IMAGE_TEXTURES.with(|c| c.borrow().get(resource_key).cloned());
                if let Some(tex) = cached_tex {
                    // Apply DrawingML srcRect crop via content mask + expanded source draw bounds.
                    let cl = (crop.left as f32 / 1000.0).clamp(0.0, 0.49);
                    let ct = (crop.top as f32 / 1000.0).clamp(0.0, 0.49);
                    let cr = (crop.right as f32 / 1000.0).clamp(0.0, 0.49);
                    let cb = (crop.bottom as f32 / 1000.0).clamp(0.0, 0.49);
                    let vis_w = (1.0 - cl - cr).max(0.01);
                    let vis_h = (1.0 - ct - cb).max(0.01);
                    let full_w = dst_w / vis_w;
                    let full_h = dst_h / vis_h;
                    let img_bounds = Bounds::new(
                        point(dst_x - full_w * cl, dst_y - full_h * ct),
                        size(full_w, full_h),
                    );
                    window.with_content_mask(
                        Some(ContentMask {
                            bounds: target_bounds,
                        }),
                        |window| {
                            let _ = window.paint_image(
                                target_bounds,
                                img_bounds,
                                gpui_kit::Corners::default(),
                                tex,
                                0,
                                false,
                            );
                        },
                    );
                } else {
                    // Explicit missing-media placeholder frame (NEVER silent empty branch!).
                    window.paint_quad(fill(target_bounds, rgba(0xE5E7EBFF)));
                }
            }
            RenderCommand::Transform {
                translate_x_emu,
                translate_y_emu,
                scale_milli,
            } => {
                // Real coordinate transform propagation for all subsequent draw commands (GearRender 1.1).
                origin = point(
                    base_origin.x + scale_emu(*translate_x_emu, dpi, base_zoom),
                    base_origin.y + scale_emu(*translate_y_emu, dpi, base_zoom),
                );
                let factor = (*scale_milli as f64 / 1000.0).clamp(0.05, 16.0);
                zoom = base_zoom * factor;
            }
        }
        i += 1;
    }
}

/// Real virtualized GPUI Word preview canvas (§5, §6):
/// Computes ONLY visible pages + ±1 overscan via `PageViewportScheduler`, progressively resumes
/// pagination if scrolling reaches the end of partially loaded pages, and NEVER resets scroll offset!
#[cfg(not(target_family = "wasm"))]
pub fn render_native_word_preview_element(
    session: Arc<Mutex<NativeWordSession>>,
    dpi: f64,
    zoom: f64,
) -> AnyElement {
    let (total_w_px, total_h_px) = {
        let guard = session.lock().unwrap();
        let mut max_w = 100.0f64;
        let mut total_h = PAGE_GAP_PX;
        for page in &guard.layout.pages {
            max_w = max_w.max(emu_to_px(page.geometry.page_size.width, dpi, zoom));
            total_h += emu_to_px(page.geometry.page_size.height, dpi, zoom) + PAGE_GAP_PX;
        }
        (max_w + 32.0, total_h.max(200.0))
    };

    div()
        .relative()
        .flex_none()
        .w(px(total_w_px as f32))
        .h(px(total_h_px as f32))
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _cx| {
                    let visible = window.content_mask().bounds;
                    let scroll_y = f32::from(visible.top() - bounds.origin.y).max(0.0) as f64;
                    let view_h = f32::from(visible.size.height).max(1.0) as f64;

                    let Ok(mut sess) = session.lock() else {
                        return;
                    };

                    // Progressive pagination resume when scrolling approaches the last materialized page.
                    let scheduler = PageViewportScheduler::new(1);
                    let Some(win) = scheduler.compute_visible_window(
                        &sess.layout,
                        scroll_y,
                        view_h,
                        PAGE_GAP_PX,
                        dpi,
                        zoom,
                    ) else {
                        return;
                    };
                    if !sess.layout.is_complete && win.render_end >= sess.layout.pages.len() {
                        let db = FontDatabase::global();
                        sess.resume_pagination(db, Some(4));
                    }

                    // Precompute Y origins for pages up to `win.render_end` and paint ONLY `[render_start..render_end)`!
                    let mut y_acc = PAGE_GAP_PX;
                    let mut page_ys = Vec::with_capacity(win.render_end);
                    for p in sess.layout.pages.iter().take(win.render_end) {
                        let pw = emu_to_px(p.geometry.page_size.width, dpi, zoom);
                        let ph = emu_to_px(p.geometry.page_size.height, dpi, zoom);
                        let x_center = ((total_w_px - pw) * 0.5).max(16.0);
                        page_ys.push((x_center, y_acc));
                        y_acc += ph + PAGE_GAP_PX;
                    }

                    for page_idx in win.render_start..win.render_end {
                        if let Some(dl) = sess.page_display_list(page_idx) {
                            let overlay = sess.interaction_overlay(page_idx);
                            let (px_x, px_y) = page_ys[page_idx];
                            let origin = point(
                                bounds.origin.x + px(px_x as f32),
                                bounds.origin.y + px(px_y as f32),
                            );
                            paint_gear_page_display_list(
                                &dl,
                                overlay.as_ref(),
                                origin,
                                dpi,
                                zoom,
                                window,
                            );
                        }
                    }
                },
            )
            .size_full(),
        )
        .into_any_element()
}
