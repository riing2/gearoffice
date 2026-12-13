// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! `gear-pdf` 1.0 + Native 1.0 — Independent ISO 32000 PDF COS Model, Hardened Progressive Parser,
//! Explicit ToUnicode Text Extractor, Object-Level Editor, Real Redaction & Transactional Writer.
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO direct or transitive `ibis-*` dependencies.
//! Dependency chain: `gear-pdf -> gear-model-primitives + gear-core + flate2`.

pub mod cos;
pub mod error;
pub mod limits;
pub mod reader;
pub mod redaction;
pub mod render;
pub mod text;
pub mod writer;

#[cfg(test)]
mod tests;

pub use cos::{
    CosObject, ObjRef, PdfAnnotation, PdfCapabilityGate, PdfFormField, PdfMetadata, PdfOutlineItem,
    PdfPageIndexEntry, PdfRect,
};
pub use error::PdfError;
pub use limits::{PdfSecurityLimits, PdfSourceIdentity};
pub use reader::{PdfDocument, decode_stream};
pub use redaction::{
    RedactionPlan, RedactionReport, RedactionTarget, apply_redaction_and_rewrite_transactional,
};
pub use render::{
    GearPdfDrawOp, GearPdfNativeRenderer, GearPdfPageDisplayList, GearPdfPathSeg, GearPdfTextGlyph,
};
pub use text::{
    EditableTextObject, ExtractedTextRun, ToUnicodeMap, encode_replacement_text,
    extract_editable_text_objects, extract_text_runs_from_stream,
};
pub use writer::{PdfChangeset, PdfMutation, PdfSaveReport, save_pdf_changeset_transactional};
