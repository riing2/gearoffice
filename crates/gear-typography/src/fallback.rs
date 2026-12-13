// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Per-Character / Per-Cluster Glyph-Coverage Font Fallback Resolver (§16).
//!
//! NEVER replaces the entire paragraph font when only a single symbol or script character
//! is missing from the requested font! Distinguishes `requested_family` vs `actual_family`
//! and records every substitution for Microsoft Word compatibility reporting.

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

    /// Segments `text` by actual glyph coverage while keeping every character supported by
    /// the primary requested font in that primary font.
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

        for (byte_idx, ch) in text.char_indices() {
            let char_end = byte_idx + ch.len_utf8();
            let covered_by_primary = ch.is_whitespace()
                || ch.is_control()
                || primary_bytes
                    .as_ref()
                    .is_some_and(|(b, idx)| face_has_glyph(b, *idx, ch));

            let (face_id, actual_family, is_fallback) = if covered_by_primary {
                (
                    primary_res.face_id,
                    primary_res.actual_family.clone(),
                    primary_res.is_fallback,
                )
            } else if let Some((fb_id, fb_family)) = self.find_covering_fallback(ch, &candidates) {
                if !substitutions.iter().any(|s| s.actual_family == fb_family) {
                    substitutions.push(FontSubstitutionRecord {
                        requested_family: primary.family.clone(),
                        actual_family: fb_family.clone(),
                        reason: format!("missing glyph U+{:04X} in requested face", ch as u32),
                    });
                }
                (fb_id, fb_family, true)
            } else {
                // Keep primary face so renderer emits `.notdef` without silently dropping characters.
                (
                    primary_res.face_id,
                    primary_res.actual_family.clone(),
                    primary_res.is_fallback,
                )
            };

            if let Some(last) = segments.last_mut() {
                if last.face_id == face_id && last.byte_end == byte_idx {
                    last.byte_end = char_end;
                    continue;
                }
            }
            segments.push(FallbackSegment {
                byte_start: byte_idx,
                byte_end: char_end,
                requested_family: primary.family.clone(),
                actual_family,
                face_id,
                is_fallback,
            });
        }

        (segments, substitutions)
    }

    fn find_covering_fallback(
        &self,
        ch: char,
        candidates: &[FontFaceId],
    ) -> Option<(FontFaceId, String)> {
        for &cid in candidates {
            if let Some((bytes, idx)) = self.db.load_face_bytes(cid) {
                if face_has_glyph(&bytes, idx, ch) {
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
