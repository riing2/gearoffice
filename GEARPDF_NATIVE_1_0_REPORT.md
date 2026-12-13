# GEARPDF NATIVE 1.0 REPORT

**Date:** 2026-12-13  
**Mode:** `SOURCE_ONLY` (No `cargo build`, `cargo check`, `cargo test`, or benchmarks executed)  
**Verification Status:** `NOT VERIFIED`

---

## 1. Independent Native PDF Session & Viewer Controller (`crates/gear-pdf-ui/`)

Created `crates/gear-pdf-ui` (`0` `ibis-*` dependencies; depends strictly on `gear-pdf`, `gear-render`, `gear-core`):

- **`src/session.rs` (`NativePdfSession`)**:
  - Uses `gear_pdf::PdfDocument` as the single authoritative PDF document model.
  - Manages `path`, `source_identity`, `revision`, `pending_changeset`, transactional `undo()`/`redo()`, `invalidated_pages`, and `PdfPrivacyPolicy`.
  - **Privacy by default (§6):** `send_pdf_to_ai_by_default = false` (PDF content is NEVER sent to DeepSeek AI by default), `log_confidential_content = false`, `prefer_local_ocr = true`.
- **`src/viewer.rs` (`PdfViewerController`, `BoundedPageCache`)**:
  - Virtualized page window (`visible_page_range(doc, overscan)`) supporting `ContinuousScroll`, `SinglePage`, `FitWidth`, `FitPage`, and `zoom_percent` (`25%..500%`).
  - Byte-budgeted LRU cache (`BoundedPageCache`, default 32 MiB) with per-page invalidation (`invalidate_page`) so multi-hundred-page or scanned PDFs never load unboundedly into RAM.
  - Supports bounded `thumbnail_window`, `bookmarks`, on-demand `search_text` with hit cap, `selection` + `copy_selected_text`, and exact `print_plan` geometry.
- **`src/ocr.rs` (`LocalOcrPolicy`, `LocalOcrAdapter`)**:
  - Local-first, opt-in OCR trait (`allow_cloud_ocr = false`, `modify_source_automatically = false`).

---

## 2. Actual Object-Level PDF Text Editing (`crates/gear-pdf/src/text.rs` & `writer.rs`)

- `extract_editable_text_objects()` parses decoded page content streams (`BT..ET`, `Tf`, `Td`/`TD`, `Tm`, `Tj`) and records each text operator's exact `operand_byte_range`, font, size, coordinates, estimated `PdfRect`, and `is_safely_editable`.
- `ToUnicodeMap` now parses both `beginbfchar` and `beginbfrange` and provides inverse lookup (`encode_single_byte`) + `encode_replacement_text()`.
- `PdfMutation::EditTextObject` patches the exact literal operand bytes in the page's real content stream:
  - **NEVER** leaves original text underneath new text.
  - **NEVER** draws a background-colored rectangle to fake deletion.
  - **Safe fallback:** if the source font lacks a verified reversible encoding for the replacement text (e.g. non-ASCII characters in a single-byte ASCII font), `NativePdfSession::edit_text_object()` returns `PdfEditOutcome::RequiresAnnotationMode { reason }` so the caller can inform the user or explicitly offer labeled Annotation Mode.

---

## 3. Professional PDF Tools & Real Content-Stream Redaction

### Implemented `PdfMutation` Operations (`crates/gear-pdf/src/writer.rs`)
- `EditTextObject` (true source-stream replacement)
- `AddText` (real `BT..ET` text object)
- `RemoveImageXObject` (removes `/<name> Do` invocation from content stream)
- `AddTextAnnotation` & `AddHighlightAnnotation` (real `/Highlight` with `/QuadPoints` and RGB `/C`)
- `SetFormFieldValue` (updates AcroForm `/V`)
- Page management: `RotatePage`, `ReorderPages`, `DeletePage`, `InsertBlankPage`, `CropPage` (`/CropBox`)
- `AddWatermark` (rotated diagonal text operator in content stream)
- `SetMetadata` (`/Info` dictionary)

### Real Redaction & Explicit Limitations (`crates/gear-pdf/src/redaction.rs`)
- `apply_redaction_and_rewrite_transactional()` removes matched text operands from page content streams, optionally scrubs `/Info` metadata, and rewrites all live COS objects into a **fresh single-revision PDF (no `/Prev` chain)** so sensitive strings cannot be recovered from earlier incremental revisions.
- **Explicit Redaction Limitations (NEVER claimed as certified secure redaction without verification):**
  1. Rasterized/scanned images and nested Form XObjects are not pixel-scrubbed in GearPDF 1.0.
  2. Custom CID/hex-encoded text without standard literal `Tj` operators requires manual audit.
  3. Compilation and runtime verification are **`NOT VERIFIED`** in `SOURCE_ONLY` mode.

---

## 4. Transactional Save, Repeated Save & Production Shell Integration

- Registered `crates/gear-pdf-ui` in root `Cargo.toml` and `crates/ibis-office-shell/Cargo.toml`.
- Upgraded `crates/ibis-office-shell/src/native_pdf.rs` (`NativePdfRuntime`, `open_native_pdf_session_if_supported`, `edit_native_pdf_text_object`).
- Attached `SlideEditor.native_pdf_session` in `crates/ibis-office-shell/src/editor.rs` on `.pdf` open (returns `None` cleanly for unsupported PDFs so legacy `ibis-pdf` fallback stays active).
- Wired `SlideEditor::save_to()` in `crates/ibis-office-shell/src/save.rs` to route `.pdf` Ctrl+S / Save As through `NativePdfSession::save_transactional(Some(&path))`:
  - Validates `PdfSourceIdentity`, page tree, xref, and full re-parse on staging file before atomic `ReplaceFileW`.
  - On failure: original file on disk AND unsaved `pending_changeset` in memory remain intact.
  - On success: reloads authoritative `PdfDocument` and rebinds `source_identity` & `path`, enabling reliable **repeated Ctrl+S / Save As** across multiple revisions.

---

## 5. Remaining Legacy Dependencies (`ibis-pdf` / `ibis-office-pdf`)

- **Visual GPU PDF Page Rendering:** Still served by `ibis-pdf` / `ibis-office-pdf` until `hayro-interpret` → `gear-render` GPU adapter is implemented and verified (`can_native_render` remains `false`).
- **Unsupported PDF Structures:** PDF 1.5+ Cross-Reference Streams (`/Type /XRef`), compressed Object Streams (`/ObjStm`), and credentialed `/Encrypt` decryption fall back safely to `ibis-pdf` until `hayro-syntax` integration.
- **Verification:** `cargo +1.95.0 check`, `cargo +1.95.0 test -p gear-pdf -p gear-pdf-ui`, and real-world PDF editing/save/redaction tests are **`NOT VERIFIED`** (`SOURCE_ONLY` mode).
