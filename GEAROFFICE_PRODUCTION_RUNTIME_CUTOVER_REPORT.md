# GEAROFFICE PRODUCTION RUNTIME CUTOVER REPORT

- **Date:** 2026-12-13
- **Baseline Commit:** `b813a5a65b698d13861aee1bad1c2afa0e1a97f9`
- **Architecture:** Unified All-in-One Rust + GPUI (`GearOffice.exe`, one installer, no separate EXEs)

## 1. Phase I Engine & Runtime Fixes Completed

### 1.1 GearPDF Unique Document Identity & Non-Blocking Paint (`crates/ibis-office-pdf/src/editor.rs`)
- Replaced `doc_id = rt.session.doc.source_identity.file_size` with a monotonic per-session `native_doc_id: u64` (`NEXT_PDF_NATIVE_DOC_ID: AtomicU64`), eliminating `PdfNativeTextureCache` collisions between same-size PDFs.
- Removed synchronous `render_native_pdf_page_on_demand()` from the GPUI `canvas` paint closure: paint now performs an O(1) non-blocking `rt.viewer.render_cache.get(idx, rev)` lookup. On cache miss, a deduplicated (`native_inflight: HashSet<(usize, u64)>`) background thread builds the display list while the frame cleanly falls back to whole-page legacy rendering without mixing renderers or blocking the UI thread.

### 1.2 GearPresentation Structural Serializer & Bidi/Multi-Line Layout
- **Structural Slide Reordering:** Added `PresentationMutation::ReorderSlides { new_slide_id_order }` + `patch_presentation_slide_order()` in `crates/gear-presentation-formats/src/writer.rs` (patching `<p:sldIdLst>` in `ppt/presentation.xml` while preserving all other parts and `<p:extLst>`), and `PresentationCommand::ReorderSlides { from_index, to_index }` with exact `ReversibleTransaction` in `crates/gear-presentation/src/session.rs`.
- **Verified Round-Trip:** `ReorderSlides -> Save -> Reopen -> Undo -> Save -> Reopen` restores exact slide order on disk (`gear-shell::tests::workspace_opens_real_xlsx_ods_pptx_saves_and_rolls_back_on_error`).
- **Multi-Line Word Wrap & Bidi Direction:** Upgraded `crates/gear-presentation/src/canvas.rs::emit_text_body()` to analyze paragraph/run direction via `gear_typography::BidiParagraph::analyze()` (supporting RTL right-alignment & UAX #9 base direction) and wrap long text across whitespace boundaries within `inner_w` using real HarfRust shaping advances.

## 2. Active Backend Matrix

| Domain | `gear-shell` / `gear-app` (`GearOffice-native`) | Production `ibis-office-app` (`GearOffice.exe`) |
|---|---|---|
| **Writer (DOCX/DOCM)** | `gear_writer::NativeWordSession` (authoritative) | `ibis-office-docx` + on-demand `gear-writer` / `gear-layout` |
| **Spreadsheet (XLSX/XLSM/ODS)** | `GearWorkbook` (OOXML) + `OdfWorkbook` (ODS/OTS) (authoritative) | `ibis-office-xlsx` + `gear-spreadsheet` / `gear-odf` / `gear-calc` |
| **Presentation (PPTX/PPTM)** | `gear_presentation::NativePresentationSession` (authoritative) | `ibis-office-pptx` + on-demand `gear-presentation` |
| **PDF** | `gear_pdf_ui::NativePdfSession` (authoritative) | `ibis-office-pdf` + opt-in `GEAROFFICE_NATIVE_PDF_CANVAS=1` (`gear-pdf` 3.3) |

## 3. Verified Automated Tests & Compile Checks

All commands executed with `$env:CARGO_INCREMENTAL='0'; cargo +1.95.0 ...`:

| Target | Result | Duration |
|---|---|---|
| `cargo +1.95.0 test -p gear-shell` | **4/4 PASS** | `0.07s` |
| `cargo +1.95.0 test -p gear-presentation` | **3/3 PASS** | `0.16s` |
| `cargo +1.95.0 test -p gear-presentation-formats` | **1/1 PASS** | `0.01s` |
| `cargo +1.95.0 test -p gear-pdf` | **2/2 PASS** | `0.04s` |
| `cargo +1.95.0 test -p gear-pdf-ui` | **3/3 PASS** | `0.02s` |
| `cargo +1.95.0 test -p ibis-office-pdf --test pdf_native_2_1_regression` | **10/10 PASS** | `0.02s` |
| `cargo +1.95.0 check -p gear-app` | **PASS (0 errors)** | — |
| `cargo +1.95.0 check -p ibis-office-app --bin GearOffice` | **PASS (0 errors)** | — |

## 4. Explicit `NOT VERIFIED` Items & Remaining Legacy Separation

- **Release Build & Live Windows GUI Verification:** `NOT VERIFIED` in this milestone (Release `GearOffice.exe` / `GearOffice-native.exe` were not rebuilt or launched interactively).
- **License / Provenance Status:** Production `GearOffice.exe` (`ibis-office-app`) still links legacy `ibis-*` crates (`AGPL-3.0-only`) while interactive canvas parity is being completed; `gear-app` (`GearOffice-native`) and all 27 `gear-*` crates have ZERO `ibis-*` dependencies. No `LICENSE`, `NOTICE`, or attribution files were modified or removed.
