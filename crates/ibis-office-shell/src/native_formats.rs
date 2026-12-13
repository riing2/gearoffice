// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice contributors.
//! Unified Content-First Format Detection & Conversion Contract Bridge (`gear-formats` 1.0).
//!
//! Routes file identification, OpenDocument (ODS/ODT/ODP) native identity preservation,
//! media/metafile audit, and explicit format conversion checks through independent `gear-formats`
//! without disturbing working ODS/Spreadsheet/Writer/Presentation/PDF fallbacks.

#[cfg(not(target_family = "wasm"))]
use std::path::Path;

#[cfg(not(target_family = "wasm"))]
use gear_formats::{
    ConversionPlan, FormatDetectionResult, MediaAuditInfo, SourceFormat,
    detect_format_from_bytes, detect_format_from_file, inspect_media_bytes, plan_format_conversion,
};

#[cfg(not(target_family = "wasm"))]
pub fn detect_source_format(path: &Path) -> std::io::Result<FormatDetectionResult> {
    detect_format_from_file(path)
}

#[cfg(not(target_family = "wasm"))]
pub fn detect_source_format_bytes(bytes: &[u8], path_hint: Option<&Path>) -> FormatDetectionResult {
    detect_format_from_bytes(bytes, path_hint)
}

#[cfg(not(target_family = "wasm"))]
pub fn validate_save_conversion(
    source: SourceFormat,
    target: SourceFormat,
    user_confirmed: bool,
) -> ConversionPlan {
    plan_format_conversion(source, target, user_confirmed)
}

#[cfg(not(target_family = "wasm"))]
pub fn audit_embedded_media(bytes: &[u8]) -> MediaAuditInfo {
    inspect_media_bytes(bytes)
}
