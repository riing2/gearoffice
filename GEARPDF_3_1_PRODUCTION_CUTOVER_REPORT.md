# GEARPDF 3.1 – PRODUCTION CUTOVER & KEYBOARD INTEGRITY REPORT

**Date:** 2026-12-13  
**Repository:** `https://github.com/riing2/gearoffice`  
**Baseline:** `26739c2bc3cb9a3b780dcee11927091033cfbd80`

---

## 1. Phase 0 — P0 PDF Hotfixes Completed (Checkpoints 0 & 1)

1. **`Ctrl+S` & `Ctrl+Shift+S` Fixed Across All Focus Contexts (§1):**
   - [editor.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/editor.rs) (`PdfDocument::format_key`): Moved `(m.control || m.platform) && !m.alt && key == "s"` **ahead of** `if in_field` so `Ctrl+S` (Save) and `Ctrl+Shift+S` (Save As) work reliably whether the PDF canvas, inline `text_edit_input`, `find_input`, or `page_input` holds focus.
   - Routes through the exact same `SlideEditor::save()` / `save_as()` path as File menu (commits pending inline text via `enter_pending_edit`, preserves signed-PDF unsigned-copy confirmation dialogs, never double-dispatches, never breaks Vietnamese IME).
2. **Post-Save Undo/Redo History & Saved Checkpoint (§2):**
   - [engine.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/engine.rs): Added `saved_undo_depth`, `saved_pages`, `mark_saved_preserving_history()`, and `is_dirty_since_save()` on `PdfEditSession`.
   - [editor.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/editor.rs): Unified Menu Undo, Toolbar Undo, and `Ctrl+Z` into `perform_pdf_undo()` (and Redo into `perform_pdf_redo()`). Normal PDF saves call `mark_saved_preserving_history()` so **Edit → Save → Undo → Save → Redo** works with exact dirty-state tracking and zero full-PDF-per-keystroke memory bloat. Only signed-to-unsigned copy conversion resets base bytes.
3. **Undo Rendering Cache Invalidation (§3):**
   - Added `last_synced_pages` + `take_pages_needing_invalidation()` on `PdfEditSession`, wired into `sync_live_pdf_from_session()`. Computes `prev_modified ∪ curr_modified` so when Undo reverts a page back to unmodified, that page is STILL invalidated in `PdfViewerState` (scene, GPU image cache, and text index).

---

## 2. Phase I — Persistent GearPDF Renderer & GPUI Paint Adapter (Checkpoints 2 & 3)

- **Persistent Parsed Renderer ([reader.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-pdf/src/reader.rs), [render.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-pdf/src/render.rs)):**
  - Added `cached_renderer: Arc<OnceLock<Result<Arc<GearPdfNativeRenderer>, String>>>` on `PdfDocument`.
  - Parses PDF with `hayro-syntax` **at most once** per document and reuses the persistent renderer across all 500–1,000 page requests with zero document-wide locks and cooperative cancellation (`AtomicBool`).
- **GPUI Paint Capability Validator ([native_pdf.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/native_pdf.rs)):**
  - Added `validate_display_list_for_gpui_paint()` covering every `GearPdfDrawOp` variant with **zero empty match branches** (returns explicit `Err` for unsupported blend modes so whole-page legacy fallback engages cleanly without mixing two renderers).

---

## 3. Verified Automated Test Results (`cargo +1.95.0`)

| Suite / Check | Result | Duration |
|---|---|---|
| `cargo +1.95.0 test -p gear-pdf` | **PASS (2/2 passed, 0 failed)** | `0.04 s` |
| `cargo +1.95.0 test -p gear-pdf-ui` | **PASS (3/3 passed, 0 failed)** | `0.02 s` |
| `cargo +1.95.0 test -p ibis-office-pdf --test pdf_native_2_1_regression` | **PASS (10/10 passed, 0 failed)** | `0.01 s` |
| `cargo +1.95.0 check -p ibis-office-app --bin GearOffice` | **PASS (0 errors)** | `27.19 s` |

---

## 4. Remaining Limitations & `NOT VERIFIED` Items

- **Live GPUI Canvas Paint Cutover:** Live desktop PDF rendering still uses `ibis-office-pdf` / `ibis-pdf` fallback while `GearPdfNativeRenderer` is wired opt-in via `render_native_pdf_page_on_demand()`.
- **Large PDF Memory-Mapping:** `PdfDocument::open_with_password()` currently reads into shared `Arc<[u8]>` (`std::fs::read`); memory-mapped file-backed `PdfData` is pending.
- **Manual GUI Acceptance & Visual Parity (Edge / Acrobat):** **`NOT VERIFIED`** on a rebuilt Release 3.1 `GearOffice.exe`.
