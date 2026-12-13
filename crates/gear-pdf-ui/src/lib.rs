// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! `gear-pdf-ui` 1.0 — Independent Native PDF Session Controller, Virtualized Viewer,
//! Object-Level Editing Coordinator, Privacy Policy & Local OCR Contract.
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO direct or transitive `ibis-*` dependencies.
//! Dependency chain: `gear-pdf-ui -> gear-pdf + gear-render + gear-core`.

pub mod ocr;
pub mod session;
pub mod viewer;

#[cfg(test)]
mod tests;

pub use ocr::{LocalOcrAdapter, LocalOcrPageResult, LocalOcrPolicy};
pub use session::{NativePdfSession, PdfEditOutcome, PdfPrivacyPolicy};
pub use viewer::{
    BoundedDisplayListCache, BoundedPageCache, PdfPrintPageSpec, PdfSearchHit, PdfTextSelection,
    PdfViewMode, PdfViewerController,
};
