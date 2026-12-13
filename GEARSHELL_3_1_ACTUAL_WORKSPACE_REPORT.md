# GEARSHELL 3.1 – ACTUAL WORKSPACE REPORT

- **Date:** 2026-12-13
- **Baseline Commit:** `b813a5a65b698d13861aee1bad1c2afa0e1a97f9`
- **Crate:** `crates/gear-shell/` (ZERO direct or transitive `ibis-*` dependencies)

## 1. Phase 0 Fixes Completed (Verified)

| Checkpoint | Defect at Baseline | Implemented Fix | File & Symbol |
|---|---|---|---|
| **Checkpoint 0 (Spreadsheet)** | `NativeWorkspaceRouter::open_file` created empty `NativeSpreadsheetGridState::default()` | Connected authoritative `NativeSpreadsheetBackend`: `GearWorkbook::open()` + progressive `activate_sheet(first_vis)` for `XLSX`/`XLSM`/`XLTX`/`XLTM`, and `OdfWorkbook::open()` + `SourceFileStamp` for `ODS`/`OTS`. Exact source format identity preserved (`ODS` never converted to `XLSX`). | `crates/gear-shell/src/workspace.rs` (`NativeSpreadsheetBackend`, `NativeWorkspaceRouter::open_file`) |
| **Checkpoint 0 (Presentation)** | `NativeWorkspaceRouter::open_file` only loaded metadata `PresentationDocument` | Replaced with `gear_presentation::NativePresentationSession::open(path)` supporting lazy slide loading, reversible transactions, and structural editing. | `crates/gear-shell/src/workspace.rs` (`NativeDocumentSession::Presentation`) |
| **Checkpoint 1 (All-4-Domain Save)** | `save_document()` returned error for Spreadsheet & Presentation | Wired all 4 domains: `NativeWordSession::save_lossless`, `GearWorkbook::save_lossless_with_mode` (`InPlace`/`SaveAsRebind`), `patch_ods_cells_transactional`, `NativePresentationSession::save_transactional`, `NativePdfSession::save_transactional`. Updates path, display title, `recent_files`, recovery journal cleanup, and tab dirty state ONLY after verified write. Preserves Undo/Redo after Save. | `crates/gear-shell/src/workspace.rs` (`save_document`, `save_document_as`), `crates/gear-shell/src/lifecycle.rs` (`mark_saved`) |
| **Checkpoint 2 (Open Rollback)** | `open_file()` registered lifecycle & worker tasks before opening engine | Reordered `open_file()` to open & validate the native engine BEFORE calling `lifecycle.register_opened_metadata()`, `tasks.register_document()`, or mutating `tabs`/`active_id`. Failed opens leave zero ghost documents, zero leaked task groups, and preserve existing active tab. | `crates/gear-shell/src/workspace.rs` (`open_file`), `crates/gear-shell/src/lifecycle.rs` (`register_opened_metadata`) |

## 2. Phase II Tab Lifecycle & Command Router Wiring

- **Tab Management:** Implemented `tabs`, `tab_view_states: HashMap<DocumentId, TabViewState>`, `activate_tab()`, `reorder_tab()`, `rename_tab()`, and neighbor-activating `close_document()` preserving scroll, zoom, and active sheet/slide/page state.
- **Shortcut Bug Fix & Wiring:** Fixed `"file.save_as"` -> `"file.save-as"` mismatch in `crates/gear-shell/src/commands.rs::dispatch_keyboard_shortcut()` and wired `NativeWorkspaceRouter::dispatch_keyboard_shortcut()` directly to the active document session, honoring modal dialogs and Vietnamese/CJK IME composition.

## 3. Automated Verification Evidence

- Command: `$env:CARGO_INCREMENTAL='0'; cargo +1.95.0 test -p gear-shell`
- Result: **4/4 PASS (`0.07s`)**:
  - `writer_commands_never_route_to_spreadsheet` — PASS (includes `Ctrl+Shift+S` -> `file.save-as` & IME suppression)
  - `lifecycle_and_recovery_preserve_original_documents` — PASS
  - `closing_document_cancels_associated_workers` — PASS
  - `workspace_opens_real_xlsx_ods_pptx_saves_and_rolls_back_on_error` — PASS (opens real synthetic XLSX, ODS, PPTX; verifies viewport cells, ODS identity, PPTX `ReorderSlides` -> Save -> Reopen -> Undo -> Save -> Reopen, corrupt file rollback with zero ghost docs, and tab state preservation)
