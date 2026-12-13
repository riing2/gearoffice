// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Grapheme-Cluster-Aware Glyph-Coverage Font Fallback Resolver 1.1 (§8, §16).
//!
//! Guarantees:
//! - Segments by **extended grapheme cluster** (`unicode_segmentation::UnicodeSegmentation`),
//!   NEVER splitting a Vietnamese NFD base letter from its combining diacritics across two fonts!
//! - Prefers a font covering ALL non-whitespace scalars of a grapheme cluster.
//! - Keeps every cluster covered by the primary requested font in that primary font.
//! - Records every substitution for Microsoft Word compatibility reporting.

use unicode_segmentation::UnicodeSegmentation;

use crate::font::{FontDescriptor, FontFaceId};
use crate::font_database::FontDatabase;
use crate::font_metrics::face_has_glyph;

/// A contiguous UTF-8 byte slice of text resolved to a single actual font face.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FallbackSegment {
    pub byte_start: usize,
    pub byte_end: usize,
    pub requested_family: String,
    pub actual_family: String,
    pub face_id: FontFaceId,
    pub is_fallback: bool,
    pub has_missing_glyphs: bool,
}

/// Compatibility report entry whenever a requested font or missing glyph required substitution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontSubstitutionRecord {
    pub requested_family: String,
    pub actual_family: String,
    pub reason: String,
}

pub struct FallbackResolver<'a> {
    db: &'a FontDatabase,
}

impl<'a> FallbackResolver<'a> {
    pub fn new(db: &'a FontDatabase) -> Self {
        Self { db }
    }

    /// Segments `text` by extended grapheme cluster glyph coverage so Vietnamese combining marks,
    /// emoji sequences, and variation selectors stay intact within a single font face!
    pub fn segment_text(
        &self,
        text: &str,
        primary: &FontDescriptor,
    ) -> (Vec<FallbackSegment>, Vec<FontSubstitutionRecord>) {
        let mut segments: Vec<FallbackSegment> = Vec::new();
        let mut substitutions: Vec<FontSubstitutionRecord> = Vec::new();
        if text.is_empty() {
            return (segments, substitutions);
        }

        let Some(primary_res) = self.db.resolve(primary) else {
            // Even when NO font exists in the database (e.g. headless/empty DB), emit a single
            // explicit missing-glyph segment so shaping NEVER silently drops text!
            substitutions.push(FontSubstitutionRecord {
                requested_family: primary.family.clone(),
                actual_family: String::new(),
                reason: "no font faces available in FontDatabase".to_string(),
            });
            segments.push(FallbackSegment {
                byte_start: 0,
                byte_end: text.len(),
                requested_family: primary.family.clone(),
                actual_family: String::new(),
                face_id: FontFaceId(0),
                is_fallback: true,
                has_missing_glyphs: true,
            });
            return (segments, substitutions);
        };

        if primary_res.is_fallback {
            substitutions.push(FontSubstitutionRecord {
                requested_family: primary.family.clone(),
                actual_family: primary_res.actual_family.clone(),
                reason: "requested font family not installed on host OS".to_string(),
            });
        }

        let primary_bytes = self.db.load_face_bytes(primary_res.face_id);
        let prefer_serif = primary.family.eq_ignore_ascii_case("Times New Roman")
            || primary.family.eq_ignore_ascii_case("Cambria")
            || primary.family.to_ascii_lowercase().contains("serif");
        let candidates = self.db.fallback_candidate_ids(prefer_serif);

        for (byte_start, grapheme) in text.grapheme_indices(true) {
            let byte_end = byte_start + grapheme.len();
            let covered_by_primary = primary_bytes
                .as_ref()
                .is_some_and(|(b, idx)| face_covers_cluster(b, *idx, grapheme));

            let (face_id, actual_family, is_fallback, has_missing_glyphs) = if covered_by_primary {
                (
                    primary_res.face_id,
                    primary_res.actual_family.clone(),
                    primary_res.is_fallback,
                    false,
                )
            } else if let Some((fb_id, fb_family)) =
                self.find_covering_cluster_fallback(grapheme, &candidates)
            {
                if !substitutions.iter().any(|s| s.actual_family == fb_family) {
                    let first_cp = grapheme.chars().next().map(|c| c as u32).unwrap_or(0);
                    substitutions.push(FontSubstitutionRecord {
                        requested_family: primary.family.clone(),
                        actual_family: fb_family.clone(),
                        reason: format!(
                            "missing cluster glyph (lead U+{first_cp:04X}) in requested face"
                        ),
                    });
                }
                (fb_id, fb_family, true, false)
            } else {
                // Keep primary face and mark missing glyphs explicitly (NEVER drop cluster!).
                (
                    primary_res.face_id,
                    primary_res.actual_family.clone(),
                    primary_res.is_fallback,
                    true,
                )
            };

            if let Some(last) = segments.last_mut() {
                if last.face_id == face_id
                    && last.has_missing_glyphs == has_missing_glyphs
                    && last.byte_end == byte_start
                {
                    last.byte_end = byte_end;
                    continue;
                }
            }
            segments.push(FallbackSegment {
                byte_start,
                byte_end,
                requested_family: primary.family.clone(),
                actual_family,
                face_id,
                is_fallback,
                has_missing_glyphs,
            });
        }

        (segments, substitutions)
    }

    fn find_covering_cluster_fallback(
        &self,
        grapheme: &str,
        candidates: &[FontFaceId],
    ) -> Option<(FontFaceId, String)> {
        for &cid in candidates {
            if let Some((bytes, idx)) = self.db.load_face_bytes(cid) {
                if face_covers_cluster(&bytes, idx, grapheme) {
                    let family = self
                        .db
                        .face_info(cid)
                        .map(|i| i.family.clone())
                        .unwrap_or_default();
                    return Some((cid, family));
                }
            }
        }
        None
    }
}

/// Checks whether a font face covers ALL non-whitespace, non-control, non-variation-selector
/// scalars in an extended grapheme cluster (keeping Vietnamese NFD diacritics together!).
fn face_covers_cluster(bytes: &[u8], face_index: u32, grapheme: &str) -> bool {
    for ch in grapheme.chars() {
        if ch.is_whitespace() || ch.is_control() || is_variation_selector(ch) || ch == '\u{200D}' {
            continue;
        }
        if !face_has_glyph(bytes, face_index, ch) {
            return false;
        }
    }
    true
}

#[inline]
fn is_variation_selector(ch: char) -> bool {
    matches!(ch as u32, 0xFE00..=0xFE0F | 0xE0100..=0xE01EF)
}
