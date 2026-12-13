// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Native HarfRust OpenType Text Shaping Engine (§14, §15).
//!
//! Performs real OpenType GSUB/GPOS shaping (kerning, ligatures, Vietnamese combining marks &
//! diacritic anchor attachment, complex scripts, RTL/LTR direction) with exact per-character
//! fallback segmentation and cluster-preserving UTF-8 byte offsets.

use gear_model_primitives::{Emu, HalfPoint};

use crate::bidi::TextDirection;
use crate::fallback::{FallbackResolver, FontSubstitutionRecord};
use crate::font::{FontDescriptor, FontFaceId};
use crate::font_database::FontDatabase;
use crate::font_metrics::{FontMetrics, ScaledFontMetrics};
use crate::spacing::WordSpacingProps;

/// A single positioned glyph produced by HarfRust, scaled into exact EMU.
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
}

pub struct ShapingEngine<'a> {
    db: &'a FontDatabase,
}

impl<'a> ShapingEngine<'a> {
    pub fn new(db: &'a FontDatabase) -> Self {
        Self { db }
    }

    /// Shapes `text` using HarfRust with per-character glyph-coverage fallback and Word spacing semantics.
    /// NEVER mutates or auto-normalizes `text` (preserving NFC/NFD Vietnamese offsets!).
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
        let mut pen_x: i64 = 0;
        let mut primary_metrics: Option<ScaledFontMetrics> = None;

        let extra_spacing = spacing.char_spacing_emu().0;
        let h_scale = (spacing.horizontal_scale_pct.max(1) as f64) / 100.0;
        let kern_val = if spacing.kerning_enabled_for(eff_size) { 1 } else { 0 };
        let features = [
            harfrust::Feature::new(harfrust::Tag::new(b"kern"), kern_val, ..),
            harfrust::Feature::new(harfrust::Tag::new(b"liga"), 1, ..),
            harfrust::Feature::new(harfrust::Tag::new(b"mark"), 1, ..),
            harfrust::Feature::new(harfrust::Tag::new(b"mkmk"), 1, ..),
        ];

        for seg in &segments {
            let seg_text = &text[seg.byte_start..seg.byte_end];
            let Some((bytes, face_idx)) = self.db.load_face_bytes(seg.face_id) else {
                continue;
            };
            let Some(metrics) = FontMetrics::from_font_bytes(&bytes, face_idx) else {
                continue;
            };
            if primary_metrics.is_none() {
                primary_metrics = Some(metrics.scale(eff_size));
            }
            let Ok(hf_font) = harfrust::FontRef::from_index(&bytes, face_idx) else {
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

            for (info, pos) in infos.iter().zip(positions.iter()) {
                let raw_x_adv = metrics.funits_to_emu(pos.x_advance, eff_size).0;
                let scaled_x_adv = ((raw_x_adv as f64) * h_scale).round() as i64;
                // Only add extra character spacing on base glyphs with non-zero advance
                // (never push combining Vietnamese marks away from their base glyph!).
                let x_adv = if raw_x_adv > 0 {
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
                });
                pen_x = pen_x.saturating_add(x_adv);
            }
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
        }
    }
}
