// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! `gear-odf` 1.0 — Independent Native OpenDocument Spreadsheet (ODS/OTS) Engine.
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO direct or transitive `ibis-*` dependencies.
//! Dependency chain: `gear-odf -> gear-spreadsheet -> gear-ooxml -> gear-core`.

pub mod error;
pub mod formula;
pub mod package;
pub mod reader;
pub mod repeated;
pub mod styles;
pub mod writer;

pub use error::OdfError;
pub use formula::{translate_a1_to_openformula, translate_openformula_to_a1};
pub use package::{MIMETYPE_ODS, MIMETYPE_OTS, ManifestEntry, OdfPackage};
pub use reader::{OdfLoadMetrics, OdfSheet, OdfWorkbook, iso_date_to_excel_serial};
pub use repeated::{
    CompressedSheetStore, MAX_LOGICAL_COLS, MAX_LOGICAL_ROWS, OdfCellValue, RepeatedCellSpan,
    RepeatedRowSpan,
};
pub use styles::{OdfCellStyle, OdfStyleSheet, parse_odf_length_pt};
pub use writer::{
    OdfCellEdit, OdfSaveStats, SourceFileStamp, patch_ods_cells_lossless,
    patch_ods_cells_transactional,
};
