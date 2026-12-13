// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! `gear-formats` 1.0 — Unified Multi-Format Office I/O Registry, Content-First Signature
//! Detection, Legacy Format Readers, Media/Metafile Auditor & Explicit Import/Export Contract.
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO direct or transitive `ibis-*` dependencies.

pub mod contract;
pub mod emf;
pub mod eot;
pub mod legacy;
pub mod media;
pub mod registry;
pub mod rich_export;
pub mod xps;

#[cfg(test)]
mod tests;

pub use contract::{
    ConversionPlan, ConversionWarning, OpenDisposition, plan_format_conversion,
};
pub use legacy::{
    FormatSecurityLimits, LegacyImportDocument, OleCfbInspection, OleLegacyKind,
    inspect_ole_cfb_header, read_csv_tsv_bounded, read_html_text_bounded, read_plain_txt_bounded,
    read_rtf_text_bounded,
};
pub use emf::{MetafileBounds, VectorCommand, VectorMetafileScene, decode_emf, decode_wmf};
pub use eot::{UnpackedEotFont, unpack_eot_font};
pub use media::{MediaAuditInfo, MediaFormat, inspect_media_bytes};
pub use registry::{
    DocumentDomain, FormatCapability, FormatDetectionResult, ProtectionState, RuntimeBackend,
    SourceFormat, detect_format_from_bytes, detect_format_from_file, format_capability,
};
pub use rich_export::{
    RichParagraph, export_grid_to_csv_tsv, export_paragraphs_to_offline_html,
    export_paragraphs_to_rtf,
};
pub use xps::{XpsDocumentIndex, XpsGlyphRun, XpsPageContent};
