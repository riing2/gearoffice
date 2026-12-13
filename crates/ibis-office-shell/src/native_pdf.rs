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

/// Authoritative PDF Save ownership decision (§1 Dual-Session Data Integrity).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdfSaveOwner {
    /// Interactive UI `PdfEditSession` owns pending edits (or both sessions are clean).
    UiSession,
    /// Programmatic / GearAI `NativePdfSession` exclusively owns pending edits.
    NativeSession,
}

/// Resolves authoritative PDF Save ownership before any disk write (§1).
/// NEVER silently drops a dirty changeset when BOTH sessions hold unsaved mutations!
pub fn resolve_pdf_save_ownership(
    ui_dirty: bool,
    native_dirty: bool,
) -> Result<PdfSaveOwner, String> {
    match (ui_dirty, native_dirty) {
        (true, true) => Err(
            "Xung đột phiên chỉnh sửa PDF: cả phiên giao diện và phiên Native PDF đều có thay đổi chưa lưu. Đã hủy thao tác lưu để bảo toàn toàn bộ dữ liệu chưa lưu."
                .to_string(),
        ),
        (false, true) => Ok(PdfSaveOwner::NativeSession),
        (true, false) | (false, false) => Ok(PdfSaveOwner::UiSession),
    }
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

/// Renders a single visible page on demand via GearPDF 3.1's persistent `GearPdfNativeRenderer`
/// with bounded LRU caching and cooperative cancellation (§3, §4, §7).
#[cfg(not(target_family = "wasm"))]
pub fn render_native_pdf_page_on_demand(
    rt: &mut NativePdfRuntime,
    page_index: usize,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<std::sync::Arc<gear_pdf::GearPdfPageDisplayList>, PdfError> {
    let rev = rt.session.revision;
    rt.viewer
        .render_page_cached(&rt.session.doc, page_index, rev, cancel)
}

/// Validates and paints a `GearPdfPageDisplayList` into GPUI primitives (§5 & §6).
/// Contains ZERO empty match branches: returns `Err(reason)` if an unsupported blend mode
/// or draw capability is encountered so the caller cleanly falls back to whole-page legacy
/// rendering without mixing two renderers.
#[cfg(not(target_family = "wasm"))]
pub fn validate_display_list_for_gpui_paint(
    dl: &gear_pdf::GearPdfPageDisplayList,
) -> Result<usize, String> {
    use gear_pdf::GearPdfDrawOp;
    let mut supported_ops = 0usize;
    for op in &dl.ops {
        match op {
            GearPdfDrawOp::Path { .. }
            | GearPdfDrawOp::Glyph { .. }
            | GearPdfDrawOp::Image { .. }
            | GearPdfDrawOp::PushClip { .. }
            | GearPdfDrawOp::PopClip
            | GearPdfDrawOp::PopTransparency => {
                supported_ops += 1;
            }
            GearPdfDrawOp::PushTransparency { blend_mode, .. } => {
                if blend_mode == "Normal" {
                    supported_ops += 1;
                } else {
                    return Err(format!(
                        "unsupported PDF blend mode '{blend_mode}' for direct GPUI paint — fallback required"
                    ));
                }
            }
        }
    }
    Ok(supported_ops)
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
