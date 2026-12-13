// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice contributors.
//! On-Demand Native PDF Production Controller (`gear-pdf` 1.0 + `gear-pdf-ui` 1.0).
//!
//! - Uses `gear_pdf_ui::NativePdfSession` + `PdfViewerController` as the authoritative PDF model
//!   for object-level editing, virtualized viewing, real content-stream redaction, and
//!   transactional incremental save (Ctrl+S / Save As / repeated save).
//! - Unsupported PDFs (e.g. PDF 1.5+ XRef streams, encrypted PDFs) return `None` from
//!   `open_native_pdf_session_if_supported()` so the existing `ibis-pdf` / `ibis-office-pdf`
//!   viewer continues serving as a safe fallback.
//! - Privacy: NEVER sends PDF content to DeepSeek AI by default; NEVER logs confidential text.

#[cfg(not(target_family = "wasm"))]
use std::path::Path;

#[cfg(not(target_family = "wasm"))]
use gear_pdf::{
    PdfChangeset, PdfDocument, PdfError, PdfSaveReport, PdfSourceIdentity,
    save_pdf_changeset_transactional,
};
#[cfg(not(target_family = "wasm"))]
use gear_pdf_ui::{NativePdfSession, PdfEditOutcome, PdfViewerController};

#[cfg(not(target_family = "wasm"))]
pub struct NativePdfRuntime {
    pub session: NativePdfSession,
    pub viewer: PdfViewerController,
}

#[cfg(not(target_family = "wasm"))]
pub fn open_pdf_progressive_on_demand(path: &Path) -> Result<PdfDocument, PdfError> {
    PdfDocument::open(path)
}

/// Attaches a `NativePdfRuntime` when `gear-pdf` supports reading and editing the file;
/// returns `None` cleanly for unsupported documents so legacy `ibis-pdf` fallback stays active.
#[cfg(not(target_family = "wasm"))]
pub fn open_native_pdf_session_if_supported(path: &Path) -> Option<NativePdfRuntime> {
    let session = NativePdfSession::open(path).ok()?;
    if !session.capabilities().native_read_supported {
        return None;
    }
    Some(NativePdfRuntime {
        session,
        viewer: PdfViewerController::default(),
    })
}

/// Performs an object-level PDF text edit (NEVER draws a white overlay rectangle!) and
/// invalidates the affected page in the virtualized viewer cache.
#[cfg(not(target_family = "wasm"))]
pub fn edit_native_pdf_text_object(
    rt: &mut NativePdfRuntime,
    page_index: usize,
    object_index: usize,
    new_text: String,
) -> Result<PdfEditOutcome, PdfError> {
    let outcome = rt.session.edit_text_object(page_index, object_index, new_text)?;
    for p in rt.session.take_invalidated_pages() {
        rt.viewer.cache.invalidate_page(p);
    }
    Ok(outcome)
}

#[cfg(not(target_family = "wasm"))]
pub fn save_native_pdf_changeset(
    src_path: &Path,
    dst_path: &Path,
    changeset: &PdfChangeset,
    expected_identity: &PdfSourceIdentity,
) -> Result<PdfSaveReport, PdfError> {
    save_pdf_changeset_transactional(src_path, dst_path, changeset, Some(expected_identity))
}
