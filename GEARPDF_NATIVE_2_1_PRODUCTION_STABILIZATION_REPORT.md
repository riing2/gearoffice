# GEARPDF NATIVE 2.1 + GEAROFFICE PRODUCTION STABILIZATION REPORT

**Date:** 2026-12-13  
**Repository:** `https://github.com/riing2/gearoffice`  
**Baseline Commit:** `03fc4be85ebd60fea625f444d0db9dd6676e7238` (plus `gear-calc` `CompiledCriteria` fix)

---

## 1. Exact Root Causes of PDF Save Failure (Phase 0)

Direct code-path tracing from UI input through `SlideEditor::save` / `save_as` / `save_to` revealed **four compounding production defects**:

1. **Dual PDF Session Hijack on Save As (`crates/ibis-office-shell/src/save.rs:343-383`):**
   - Opening a PDF attached `SlideEditor::native_pdf_session` (`gear_pdf_ui::NativePdfSession`, initially clean with an empty `PdfChangeset`), while **all live UI PDF edits** in `crates/ibis-office-pdf/src/editor.rs` mutated `State::session` (`ibis_office_pdf::engine::PdfEditSession`).
   - `save_to()` checked `if rt.session.is_dirty() || self.path.as_deref().is_some_and(|p| p != path.as_path())`. Whenever a user edited a PDF in the UI and chose **Save As** to a different path (`p != path`), the empty `native_pdf_session` hijacked the save, wrote the **unmodified original PDF bytes**, marked `self.document.mark_clean()`, and silently discarded all edits.
2. **Uncommitted Inline Text Edits & Missing Dirty Tracking (`crates/ibis-office-pdf/src/editor.rs`):**
   - `PdfDocument` did not implement `FormatEditor::enter_pending_edit`, `FormatEditor::has_pending_edit`, or `FormatEditor::own_edit_open`.
   - Pressing `Ctrl+S` while typing in `state.text_edit_input` (before pressing Enter) failed to commit the active edit prior to serialization.
   - `SlideEditor::is_dirty()` returned `false` even after PDF edits, bypassing unsaved-changes indicators and close confirmation.
3. **Missing Post-Save Rebind & Duplicate Mutation Risk (`crates/ibis-office-shell/src/save.rs:543-572`):**
   - After `write_replacing(&path, &written_bytes)` succeeded, `presentation().pdf_bytes` still held the **old pre-edit PDF bytes**, `State::session` retained already-applied edits, and `native_pdf_session` held a stale `PdfSourceIdentity` from the old file. Repeated `Ctrl+S` or subsequent edits operated against stale state.
4. **Save As Policy & Empty Format Filter (`save.rs:520`, `editor.rs:316`):**
   - `save.rs` passed `copy = false` (`PdfSavePolicy::Strict`) even when saving a PDF to a brand-new path (`Save As`), blocking Save As on signed PDFs instead of writing an explicit unsigned copy while preserving the signed original.
   - `PdfDocument::INFO.save_formats` was `&[]` (empty) instead of `&[("PDF (*.pdf)", "pdf")]`.

---

## 2. Authoritative Session Ownership & Save Architecture

| Layer | Active Backend | Ownership Rule |
|---|---|---|
| **Interactive UI Editing** | `ibis-office-pdf::State::session` (`PdfEditSession`) | Authoritative session for all live GUI text edits, image moves/deletions, stamp annotation deletions, and Undo/Redo. |
| **Native Programmatic Session** | `SlideEditor::native_pdf_session` (`gear_pdf_ui::NativePdfSession`) | Only serializes in `save_to()` when `rt.session.is_dirty() && !ui_has_pdf_edits`; **never** hijacks Save or Save As when `State::session` holds edits. |
| **Pre-Save Commit** | `PdfDocument::enter_pending_edit()` | Commits any open inline `text_edit_input` directly into `State::session` before serialization. |
| **Save Validation Gate** | `stream_edit::validate_saved_pdf()` + `save.rs::validate_pdf_bytes_before_write()` | Verifies `%PDF-`, `%%EOF`, container parseability, and non-zero page count **before** `write_replacing()` touches the destination file. |
| **Post-Save Rebind** | `PdfDocument::after_save_bytes()` + `SlideEditor::rebind_pdf_bytes()` | Updates `presentation().pdf_bytes`, reloads `PdfViewerState`, calls `PdfEditSession::rebind_after_save()`, and rebinds `native_pdf_session` + `file_watch` stamp so repeated `Ctrl+S` works cleanly without re-applying old mutations. |

---

## 3. Source Changes Summary

- [format.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/format.rs): Added default hook `FormatEditor::after_save_bytes(&mut SlideEditor, &Path, &[u8])`.
- [editor.rs (shell)](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/editor.rs): Added `SlideEditor::rebind_pdf_bytes(Vec<u8>)` to update `Arc<[u8]>` base bytes atomically after save.
- [save.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/save.rs):
  - Fixed dual-session conflict guard (`if is_pdf && !ui_has_pdf_edits { if rt.session.is_dirty() ... }`).
  - Passed `is_pdf_save_as` as `copy` to `bytes_for_path` so Save As to a new path uses `PdfSavePolicy::SaveUnsignedCopy` while leaving signed originals untouched.
  - Added `validate_pdf_bytes_before_write(&bytes)` pre-write structural gate.
  - Added post-save `after_save_bytes` and `native_pdf_session` rebind.
- [engine.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/engine.rs):
  - Added explicit structural `PdfObjectKind` (`RasterImage`, `StampAnnotation`, `OtherAnnotation`, `DigitalSignatureField`, `FormXObject`, `PageBackgroundImage`, `EmbeddedScanImage`).
  - Added `StreamAnnotationInfo`, `PdfObjectDeletionFilter` (`StampsOnly`, `ImagesOnly`, `StampsAndImages`, `AnnotationsAndImages`), `PdfObjectDeletionReport`, multi-selection (`selected_objects`, `select_object`, `selected_object_counts`), `delete_selected_objects`, and `rebind_after_save`.
  - Updated `detect_floating_stamps` to classify content-stream images and `/Annots` entries strictly from PDF object structure (never inferring stamp identity from color/size).
- [stream_edit.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/stream_edit.rs):
  - Added `extract_page_annotations` to inspect page `/Annots` (`/Subtype /Stamp`, `/FT /Sig` widgets, other annotations) in render coordinates.
  - Added `remove_selected_page_annotations` to surgically remove ONLY selected non-signature annotations from `/Annots` while preserving all unrelated annotations, signature fields, images, text, and other pages.
  - Guarded `match_stamp_do` so annotation deletions never touch content-stream `Do` image operators.
- [editor.rs (pdf)](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/editor.rs):
  - Implemented `own_edit_open`, `has_pending_edit`, `enter_pending_edit`, `after_save_bytes`, and `save_formats: &[("PDF (*.pdf)", "pdf")]`.
  - Added Shift+Click multi-selection, color-coded selection frames (amber for stamps, blue for images, green protected frame for digital signatures), Edit menu items and Liquid Glass selection bar actions: **"Xóa dấu được chọn"**, **"Xóa hình ảnh được chọn"**, and **"Xóa cả hai đối tượng đã chọn"**.
  - Added explicit flattened-scan (`ScannedImageOnly`) and digital-signature authenticity status notices.
- [pdf_native_2_1_regression.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/tests/pdf_native_2_1_regression.rs): Added synthetic regression test suite covering Cases A–H & J.

---

## 4. Object Classification, Preservation & Authenticity Guarantees

- **Explicit Classification:** Independent raster images (`Do` `/Subtype /Image`) are classified as `RasterImage`; `/Annots` with `/Subtype /Stamp` are classified as `StampAnnotation`; `/Subtype /Widget` with `/FT /Sig` (or `/V /Type /Sig`) are classified as `DigitalSignatureField`.
- **Selective Deletion:**
  - `StampsOnly` removes only selected `StampAnnotation` entries from `/Annots`, leaving all raster images and text untouched.
  - `ImagesOnly` removes only selected `RasterImage` / `FormXObject` `Do` operators, leaving all stamp annotations, unselected images, and text untouched.
  - `StampsAndImages` removes both selected classes in a single Undo/Redo transaction.
- **Flattened Scans:** Full-page scans (`>= 65%` page area, no text layer) are classified as `PageContentKind::ScannedImageOnly` with zero fake independent objects; attempting object editing reports that no independent layer exists and preserves the original scan.
- **Digital Signatures:** `DigitalSignatureField` widgets cannot be deleted via stamp/image deletion (`skipped_signatures` counter + explicit notice). `PdfSavePolicy::Strict` blocks overwriting signed PDFs and preserves unsaved edits in memory; explicit Save As to a new path uses `SaveUnsignedCopy` so the original signed file on disk remains byte-for-byte untouched.

---

## 5. Verification Results (Executed with `cargo +1.95.0`)

| Check / Test Suite | Result | Duration |
|---|---|---|
| `cargo +1.95.0 test -p ibis-office-pdf --test pdf_native_2_1_regression` | **PASS (4/4 passed, 0 failed)** | `0.02 s` |
| `cargo +1.95.0 test -p gear-pdf -p gear-pdf-ui` | **PASS (4/4 passed, 0 failed)** | `0.07 s` |
| `cargo +1.95.0 check -p ibis-office-app --bin GearOffice` | **PASS (0 errors)** | `1m 07s` |

Verified synthetic acceptance cases in `pdf_native_2_1_regression`:
- `case_a_b_c_edit_save_rebind_and_repeated_ctrl_s`: **PASS** (Cases A, B, C — verified actual PDF content stream text & absence of old text across two sequential saves).
- `case_d_e_f_explicit_stamp_vs_image_deletion_and_undo_redo`: **PASS** (Cases D, E, F — verified `/Annots` vs `image_dos` preservation and Undo/Redo).
- `case_g_flattened_scan_preserves_original_and_has_no_independent_objects`: **PASS** (Case G).
- `case_h_and_j_signed_pdf_authenticity_guard_and_unsigned_copy`: **PASS** (Cases H & J).

---

## 6. Remaining Limitations, `ibis-*` Consumers & Pending Verification

- **Remaining PDF Rendering Limitations:** Native GPU rendering via `gear-pdf` (`hayro-interpret` integration, XRef streams, object streams, AES/RC4 decryption) is not yet enabled as the live GUI renderer; live PDF viewing still uses `ibis-pdf` / `ibis-office-pdf`.
- **Remaining `ibis-*` Consumers:** `GearOffice.exe` still boots from `ibis-office-app` + `ibis-office-shell`, with legacy `ibis-office-pptx`, `ibis-office-pdf`, `ibis-office-docx`, `ibis-office-xlsx`, and `ibis-doc-model` linked for live GUI modules.
- **Pending Verification (`NOT VERIFIED` in this pass):**
  - Fresh Release rebuild of `GearOffice.exe` containing the GearPDF 2.1 fixes (not rebuilt yet; only `cargo check` and debug unit/integration tests were run).
  - Interactive manual GUI testing of `Ctrl+S`, `Save As`, and opening the saved PDF in an external reader (Adobe Acrobat / Edge / Chrome — Case K).
  - Multi-page shared Form XObject copy-on-write test inside `pdf_native_2_1_regression` (Case I — copy-on-write logic exists in `stream_edit.rs::rewrite_form_xobject_recursive`, dedicated automated test pending).
  - Re-measurement of Release GUI startup/RAM baseline after a new Release build.
