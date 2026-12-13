# GEARPDF NATIVE 2.2 – FINAL SAVE INTEGRITY & PRODUCTION VERIFICATION REPORT

**Date:** 2026-12-13  
**Repository:** `https://github.com/riing2/gearoffice`  
**Baseline Commit:** `8ed857b1aa19ee3769e2283defd7631a7821f7b3`

---

## 1. Root Causes Fixed in GearPDF Native 2.2

1. **Dual-Session Both-Dirty Silent Drop (§1):**
   - In GearPDF 2.1, `save.rs` guarded `if is_pdf && !ui_has_pdf_edits { if rt.session.is_dirty() ... }`. If **both** `State::session` (interactive UI) AND `native_pdf_session` (`NativePdfSession`) had pending mutations simultaneously, `native_pdf_session`'s changeset would be silently skipped and then discarded during post-save rebind.
   - **Fix:** Added explicit `PdfSaveOwner` and `resolve_pdf_save_ownership(ui_dirty, native_dirty) -> Result<PdfSaveOwner, String>` in `crates/ibis-office-shell/src/native_pdf.rs`, wired into `crates/ibis-office-shell/src/save.rs::save_to()`. When both sessions are dirty (`(true, true)`), Save aborts immediately with a clear conflict error, preserving **all** unsaved edits in both sessions and leaving the original file on disk untouched.
2. **Ignored Post-Save Viewer Reload Result (§2):**
   - `crates/ibis-office-pdf/src/editor.rs::after_save_bytes()` previously executed `let _ = viewer.reload_pdf_bytes_dirty_pages(...)`, swallowing reload errors.
   - **Fix:** Changed `FormatEditor::after_save_bytes()` to return `Result<(), String>`. In `PdfDocument::after_save_bytes()`:
     - Always rebinds `presentation().pdf_bytes` and `State::session.rebind_after_save(...)` after a successful atomic disk write so already-saved mutations are **never** re-applied on a subsequent `Ctrl+S`.
     - Distinguishes disk-save success from viewer reload failure: if reload returns `Err(err)`, sets `state.open_error` and returns `Err(notice)`, which `save.rs` surfaces in `self.save_note` without falsely claiming the disk save failed.
3. **Area-Only Image Classification Cutoff (§3):**
   - `detect_floating_stamps` previously skipped every image with `area / page_area >= 0.65`, which misclassified large standalone charts/diagrams (~65–80% of page area on hybrid pages with text) as non-selectable background images.
   - **Fix:** Added multi-signal `classify_draw_image_kind()` in `crates/ibis-office-pdf/src/engine.rs` combining `page_kind` (`ScannedImageOnly` vs `EditableHybrid`/`NativeText`), z-order relative to text/vector commands (`is_behind_text`), and dual-axis page span (`width_ratio >= 0.88 && height_ratio >= 0.88`).
     - Flattened full-page scans → `EmbeddedScanImage` (protected, never deleted).
     - Full-page backgrounds behind text (`>= 85%` area & both axes `>= 88%`) → `PageBackgroundImage` (protected).
     - Large standalone charts/photos on hybrid pages → `RasterImage` (selectable & deletable without affecting text or other objects).

---

## 2. Changed Functions & Files

- [native_pdf.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/native_pdf.rs): Added `PdfSaveOwner`, `resolve_pdf_save_ownership()`.
- [format.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/format.rs): Updated `FormatEditor::after_save_bytes` & `FormatDriver::after_save_bytes` return type to `Result<(), String>`.
- [save.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/save.rs): Enforced `resolve_pdf_save_ownership()` in `save_to()`, and propagated `after_save_bytes()` reload warnings into `self.save_note` while keeping disk-save success state accurate.
- [editor.rs (pdf)](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/editor.rs): Updated `PdfDocument::after_save_bytes()` to inspect `reload_pdf_bytes_dirty_pages()` result explicitly, rebind session safely, and surface reload errors in `state.open_error`.
- [engine.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/engine.rs): Added multi-signal `classify_draw_image_kind()` and updated `detect_floating_stamps()` to take `page_kind`.
- [pdf_native_2_1_regression.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/tests/pdf_native_2_1_regression.rs): Expanded from 4 to **8 automated regression tests**.

---

## 3. Verified Automated Test Results (`cargo +1.95.0`)

| Suite / Command | Result | Duration |
|---|---|---|
| `cargo +1.95.0 test -p ibis-office-pdf --test pdf_native_2_1_regression` | **PASS (8/8 passed, 0 failed)** | `0.01 s` |
| `cargo +1.95.0 test -p gear-pdf -p gear-pdf-ui` | **PASS (4/4 passed, 0 failed)** | `0.07 s` |
| `cargo +1.95.0 check -p ibis-office-app --bin GearOffice` | **PASS (0 errors)** | `3.89 s` |

### All 8 Passing Regression Tests in `pdf_native_2_1_regression.rs`
1. `case_a_b_c_edit_save_rebind_and_repeated_ctrl_s` — **PASS**
2. `case_d_e_f_explicit_stamp_vs_image_deletion_and_undo_redo` — **PASS**
3. `case_g_flattened_scan_preserves_original_and_has_no_independent_objects` — **PASS**
4. `case_h_and_j_signed_pdf_authenticity_guard_and_unsigned_copy` — **PASS**
5. `case_2_2_dual_session_both_dirty_returns_explicit_conflict` — **PASS**
6. `case_2_2_post_save_reload_failure_is_surfaced_and_prevents_duplicate_mutations` — **PASS**
7. `case_2_2_large_independent_image_on_hybrid_page_is_classified_as_raster_image` — **PASS**
8. `case_2_2_shared_form_xobject_across_two_pages_preserves_page_2` — **PASS**

---

## 4. Actual Release Build & Manual GUI Verification Status

- **Last Built Release Binary:** `target\release\GearOffice.exe` (`117.09 MB`, SHA-256 `98BFD21088AD751392AA7248AC8F8DCB405CC213FFCFAF9BFB42DF8B028A42CC`) was built at GearPDF 2.1 **prior** to these 2.2 source fixes.
- **GearPDF 2.2 Release Rebuild:** **PENDING** (not rebuilt in this turn yet — run `cargo +1.95.0 build --release -p ibis-office-app --bin GearOffice` when ready to package 2.2 into `GearOffice.exe`).
- **Manual GUI Acceptance & Independent PDF Reader Check (Edge / Acrobat):** **`NOT VERIFIED`** in this pass (automated test suites verified actual serialized PDF bytes, content streams, `/Annots`, and Form XObjects, but live interactive GUI click/save testing has not yet been executed on a 2.2 Release build).

---

## 5. Remaining Native Migration Roadmap (§6)

Ordered remaining blockers before full `ibis-*` independence:
- **A.** Native PDF GPU renderer (`gear-pdf` + `hayro-interpret`), XRef streams, Object Streams, and supported encryption.
- **B.** Native PowerPoint GPU canvas, editing, and slideshow (`gear-presentation-*`).
- **C.** `GearShell` actual GPUI ribbon, tabs, and document workspace.
- **D.** `GearApp` actual GPUI window loop (`crates/gear-app`).
- **E.** Profile and reduce Home RAM footprint from `187.03 MB` WS toward `< 100 MB` as legacy `ibis-*` crates are removed.
- **F.** Final Release dependency audit & SBOM verification.
