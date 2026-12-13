// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice contributors.
//! First Production Consumer for `gear-writer-formats` 1.0 and `gear-typography` 1.0 (§23, §24).
//!
//! Responsibilities (low-risk, non-breaking production integration):
//! - Native read-only semantic inspection of `.docx`/`.docm`/`.dotx`/`.dotm` packages via
//!   `gear-writer-formats` (preserving legacy Word editor rendering & pagination untouched).
//! - Lazy on-demand font resolution & substitution auditing via `gear-typography` (ZERO startup
//!   cost; never initialized when opening Spreadsheet, Presentation, or PDF).
//! - Exposes safe targeted lossless Word changeset save (`gear_writer_formats::save_word_changeset_lossless`).

#[cfg(not(target_family = "wasm"))]
use std::path::Path;

#[cfg(not(target_family = "wasm"))]
use gear_model_primitives::HalfPoint;
#[cfg(not(target_family = "wasm"))]
use gear_typography::{
    FontDatabase, FontDescriptor, TextDirection, TextMeasurementEngine, WordSpacingProps,
};
#[cfg(not(target_family = "wasm"))]
use gear_writer_formats::{
    WordChangeset, WordInspectionSummary, WordSaveReport, WriterFormatError, read_word_file,
    save_word_changeset_lossless,
};

/// Production read-only semantic & typography inspection result for an opened Word document.
#[cfg(not(target_family = "wasm"))]
#[derive(Clone, Debug)]
pub struct NativeWordInspection {
    pub summary: WordInspectionSummary,
    pub default_requested_font: Option<String>,
    pub default_actual_font: Option<String>,
    pub default_font_substituted: bool,
    pub sample_line_height_emu: Option<i64>,
}

/// Inspects a `.docx`/`.docm`/`.dotx`/`.dotm` file using independent `gear-writer-formats` 1.0
/// and lazily resolves its primary font & line metrics via `gear-typography` 1.0.
///
/// Returns `None` for non-Word files or encrypted packages without failing the legacy open path.
#[cfg(not(target_family = "wasm"))]
pub fn inspect_word_document_native(path: &Path) -> Option<NativeWordInspection> {
    let ext = path.extension().and_then(|e| e.to_str())?;
    let is_word = ext.eq_ignore_ascii_case("docx")
        || ext.eq_ignore_ascii_case("docm")
        || ext.eq_ignore_ascii_case("dotx")
        || ext.eq_ignore_ascii_case("dotm");
    if !is_word {
        return None;
    }

    let pkg = match read_word_file(path) {
        Ok(p) => p,
        Err(e) => {
            log::debug!(
                "GearWriter Formats 1.0 inspection skipped for {}: {e}",
                path.display()
            );
            return None;
        }
    };

    let summary = pkg.inspection_summary();
    let default_requested_font = pkg
        .document
        .styles
        .doc_defaults_r
        .font_ascii
        .as_deref()
        .map(|f| pkg.theme.resolve_theme_font(f).to_string())
        .or_else(|| pkg.theme.minor_latin.clone());

    let default_font_size = pkg
        .document
        .styles
        .doc_defaults_r
        .font_size
        .unwrap_or(HalfPoint(22)); // Word 11pt default

    // Lazy typography initialization (§21): `FontDatabase::global()` is ONLY initialized here
    // when an actual Word document is opened!
    let (default_actual_font, default_font_substituted, sample_line_height_emu) =
        if let Some(ref req_family) = default_requested_font {
            let db = FontDatabase::global();
            let desc = FontDescriptor::new(req_family.clone());
            let res = db.resolve(&desc);
            let meas = TextMeasurementEngine::new(db).measure_run(
                "Tiếng Việt",
                &desc,
                default_font_size,
                TextDirection::Ltr,
                &WordSpacingProps::default(),
            );
            (
                res.as_ref().map(|r| r.actual_family.clone()),
                res.as_ref().is_some_and(|r| r.is_fallback),
                meas.baseline_metrics.map(|m| m.single_line_height_emu.0),
            )
        } else {
            (None, false, None)
        };

    log::info!(
        "GearWriter Formats 1.0 + GearTypography 1.0 inspected {:?} ({:?}): main={}, paras={}, tables={}, styles={}, vba={}, signed={}, font={:?} -> {:?} (substituted={})",
        summary.format_kind,
        summary.conformance,
        summary.main_part,
        summary.paragraph_count,
        summary.table_count,
        summary.style_count,
        summary.has_vba,
        summary.has_digital_signatures,
        default_requested_font,
        default_actual_font,
        default_font_substituted,
    );

    Some(NativeWordInspection {
        summary,
        default_requested_font,
        default_actual_font,
        default_font_substituted,
        sample_line_height_emu,
    })
}

/// Applies a targeted lossless Word changeset via `gear-writer-formats` 1.0.
#[cfg(not(target_family = "wasm"))]
pub fn apply_targeted_word_changeset(
    src_path: &Path,
    dst_path: &Path,
    changeset: &WordChangeset,
) -> Result<WordSaveReport, WriterFormatError> {
    save_word_changeset_lossless(src_path, dst_path, changeset, None)
}
