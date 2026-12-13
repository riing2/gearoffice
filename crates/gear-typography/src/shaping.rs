// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Native HarfRust OpenType Text Shaping Engine 1.1 (§7, §9).
//!
//! P0 Guarantee — ZERO SILENT GLYPH LOSS:
//! - NEVER executes `continue` to silently drop a text segment when font bytes, font metrics,
//!   or HarfRust shaper initialization fail!
//! - Always emits explicit `.notdef` (`glyph_id = 0`, `is_missing = true`) fallback glyph
//!   entries with deterministic EM-based advance and records a structured [`ShapingWarning`].
//! - Applies extra character spacing per grapheme cluster boundary (never distorting ligatures
//!   or Vietnamese combining mark attachment).

use gear_model_primitives::{EMU_PER_HALF_POINT, Emu, HalfPoint};
use unicode_segmentation::UnicodeSegmentation;

use crate::bidi::TextDirection;
use crate::fallback::{FallbackResolver, FontSubstitutionRecord};
use crate::font::{FontDescriptor, FontFaceId};
use crate::font_database::FontDatabase;
use crate::font_metrics::{FontMetrics, ScaledFontMetrics};
use crate::spacing::WordSpacingProps;

/// A single positioned glyph produced by HarfRust (or explicit missing-glyph fallback), in EMU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShapedGlyph {
    pub glyph_id: u32,
    pub face_id: FontFaceId,
    /// UTF-8 byte offset of the source cluster in the input run text.
    pub cluster_byte_offset: usize,
    pub x_advance_emu: Emu,
    pub y_advance_emu: Emu,
    pub x_offset_emu: Emu,
    pub y_offset_emu: Emu,
    /// Cumulative pen X position from start of run in EMU.
    pub pen_x_emu: Emu,
    /// True if this glyph represents an explicit `.notdef` / unrenderable fallback (ZERO silent loss!).
    pub is_missing: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShapingWarning {
    pub byte_start: usize,
    pub byte_end: usize,
    pub message: String,
}

/// Complete shaped output for a text run.
#[derive(Clone, Debug)]
pub struct ShapedRun {
    pub text: String,
    pub direction: TextDirection,
    pub requested_family: String,
    pub font_size: HalfPoint,
    pub glyphs: Vec<ShapedGlyph>,
    pub total_advance_emu: Emu,
    pub line_metrics: Option<ScaledFontMetrics>,
    pub substitutions: Vec<FontSubstitutionRecord>,
    pub warnings: Vec<ShapingWarning>,
}

pub struct ShapingEngine<'a> {
    db: &'a FontDatabase,
}

impl<'a> ShapingEngine<'a> {
    pub fn new(db: &'a FontDatabase) -> Self {
        Self { db }
    }

    /// Shapes `text` using HarfRust with grapheme-aware fallback, Word spacing semantics, and
    /// zero silent glyph loss. NEVER mutates or auto-normalizes `text`.
    pub fn shape_run(
        &self,
        text: &str,
        font: &FontDescriptor,
        font_size: HalfPoint,
        direction: TextDirection,
        spacing: &WordSpacingProps,
    ) -> ShapedRun {
        let eff_size = spacing.effective_font_size(font_size);
        let fallback = FallbackResolver::new(self.db);
        let (segments, substitutions) = fallback.segment_text(text, font);

        let mut glyphs = Vec::with_capacity(text.len());
        let mut warnings = Vec::new();
        let mut pen_x: i64 = 0;
        let mut primary_metrics: Option<ScaledFontMetrics> = None;

        let extra_spacing = spacing.char_spacing_emu().0;
        let h_scale = (spacing.horizontal_scale_pct.max(1) as f64) / 100.0;
        let kern_val = if spacing.kerning_enabled_for(eff_size) { 1 } else { 0 };
        let liga_val = if spacing.ligatures { 1 } else { 0 };
        let features = [
            harfrust::Feature::new(harfrust::Tag::new(b"kern"), kern_val, ..),
            harfrust::Feature::new(harfrust::Tag::new(b"liga"), liga_val, ..),
            harfrust::Feature::new(harfrust::Tag::new(b"mark"), 1, ..),
            harfrust::Feature::new(harfrust::Tag::new(b"mkmk"), 1, ..),
        ];

        for seg in &segments {
            let seg_text = &text[seg.byte_start..seg.byte_end];
            let Some((bytes, face_idx)) = self.db.load_face_bytes(seg.face_id) else {
                warnings.push(ShapingWarning {
                    byte_start: seg.byte_start,
                    byte_end: seg.byte_end,
                    message: format!("failed to load font bytes for {:?}", seg.face_id),
                });
                emit_notdef_clusters(
                    seg_text,
                    seg.byte_start,
                    seg.face_id,
                    eff_size,
                    extra_spacing,
                    h_scale,
                    &mut pen_x,
                    &mut glyphs,
                );
                continue;
            };
            let Some(metrics) = FontMetrics::from_font_bytes(&bytes, face_idx) else {
                warnings.push(ShapingWarning {
                    byte_start: seg.byte_start,
                    byte_end: seg.byte_end,
                    message: format!("failed to parse OpenType metrics for {:?}", seg.face_id),
                });
                emit_notdef_clusters(
                    seg_text,
                    seg.byte_start,
                    seg.face_id,
                    eff_size,
                    extra_spacing,
                    h_scale,
                    &mut pen_x,
                    &mut glyphs,
                );
                continue;
            };
            if primary_metrics.is_none() {
                primary_metrics = Some(metrics.scale(eff_size));
            }
            let Ok(hf_font) = harfrust::FontRef::from_index(&bytes, face_idx) else {
                warnings.push(ShapingWarning {
                    byte_start: seg.byte_start,
                    byte_end: seg.byte_end,
                    message: format!("failed to initialize HarfRust face for {:?}", seg.face_id),
                });
                emit_notdef_clusters(
                    seg_text,
                    seg.byte_start,
                    seg.face_id,
                    eff_size,
                    extra_spacing,
                    h_scale,
                    &mut pen_x,
                    &mut glyphs,
                );
                continue;
            };

            let shaper_data = harfrust::ShaperData::new(&hf_font);
            let shaper = shaper_data.shaper(&hf_font).build();

            let mut buf = harfrust::UnicodeBuffer::new();
            buf.push_str(seg_text);
            buf.set_direction(match direction {
                TextDirection::Ltr => harfrust::Direction::LeftToRight,
                TextDirection::Rtl => harfrust::Direction::RightToLeft,
            });
            buf.guess_segment_properties();

            let output = shaper.shape(buf, &features);
            let infos = output.glyph_infos();
            let positions = output.glyph_positions();

            let mut last_cluster: Option<u32> = None;
            for (info, pos) in infos.iter().zip(positions.iter()) {
                let raw_x_adv = metrics.funits_to_emu(pos.x_advance, eff_size).0;
                let scaled_x_adv = ((raw_x_adv as f64) * h_scale).round() as i64;
                // Apply character spacing ONLY once per distinct cluster with non-zero advance
                // so ligatures and Vietnamese combining mark chains stay visually intact!
                let is_new_cluster = last_cluster != Some(info.cluster);
                last_cluster = Some(info.cluster);
                let x_adv = if is_new_cluster && raw_x_adv > 0 {
                    scaled_x_adv.saturating_add(extra_spacing)
                } else {
                    scaled_x_adv
                };
                let y_adv = metrics.funits_to_emu(pos.y_advance, eff_size).0;
                let x_off = ((metrics.funits_to_emu(pos.x_offset, eff_size).0 as f64) * h_scale)
                    .round() as i64;
                let y_off = metrics.funits_to_emu(pos.y_offset, eff_size).0;

                glyphs.push(ShapedGlyph {
                    glyph_id: info.glyph_id,
                    face_id: seg.face_id,
                    cluster_byte_offset: seg.byte_start + (info.cluster as usize),
                    x_advance_emu: Emu(x_adv),
                    y_advance_emu: Emu(y_adv),
                    x_offset_emu: Emu(x_off),
                    y_offset_emu: Emu(y_off),
                    pen_x_emu: Emu(pen_x),
                    is_missing: info.glyph_id == 0 || seg.has_missing_glyphs,
                });
                pen_x = pen_x.saturating_add(x_adv);
            }
        }

        // Synthesize deterministic fallback line metrics if no OS font face could be loaded.
        if primary_metrics.is_none() && !text.is_empty() {
            let em_emu = (eff_size.0 as i64) * EMU_PER_HALF_POINT;
            let asc = (em_emu * 85) / 100;
            let desc = -((em_emu * 25) / 100);
            let line_h = (em_emu * 115) / 100;
            primary_metrics = Some(ScaledFontMetrics {
                font_size: eff_size,
                font_size_pt: eff_size.0 as f64 / 2.0,
                ascender_emu: Emu(asc),
                descender_emu: Emu(desc),
                line_gap_emu: Emu::ZERO,
                single_line_height_emu: Emu(line_h),
                baseline_emu: Emu(asc),
                cap_height_emu: None,
                x_height_emu: None,
            });
        }

        ShapedRun {
            text: text.to_string(),
            direction,
            requested_family: font.family.clone(),
            font_size: eff_size,
            glyphs,
            total_advance_emu: Emu(pen_x),
            line_metrics: primary_metrics,
            substitutions,
            warnings,
        }
    }
}

/// Emits explicit `.notdef` (`glyph_id = 0`, `is_missing = true`) entries per grapheme cluster
/// so ZERO text is ever silently dropped when font loading or shaper initialization fails!
#[allow(clippy::too_many_arguments)]
fn emit_notdef_clusters(
    seg_text: &str,
    seg_byte_start: usize,
    face_id: FontFaceId,
    font_size: HalfPoint,
    extra_spacing: i64,
    h_scale: f64,
    pen_x: &mut i64,
    glyphs: &mut Vec<ShapedGlyph>,
) {
    let em_emu = (font_size.0 as i64) * EMU_PER_HALF_POINT;
    let fallback_adv = ((((em_emu as f64) * 0.5) * h_scale).round() as i64)
        .saturating_add(extra_spacing)
        .max(1);
    for (rel_idx, _g) in seg_text.grapheme_indices(true) {
        glyphs.push(ShapedGlyph {
            glyph_id: 0,
            face_id,
            cluster_byte_offset: seg_byte_start + rel_idx,
            x_advance_emu: Emu(fallback_adv),
            y_advance_emu: Emu::ZERO,
            x_offset_emu: Emu::ZERO,
            y_offset_emu: Emu::ZERO,
            pen_x_emu: Emu(*pen_x),
            is_missing: true,
        });
        *pen_x = pen_x.saturating_add(fallback_adv);
    }
}
