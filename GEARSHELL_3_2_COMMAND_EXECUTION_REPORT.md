# GEARSHELL 3.2 – COMMAND EXECUTION & DATA INTEGRITY REPORT

- **Date:** 2026-12-13
- **Crate:** `crates/gear-shell/` (ZERO direct or transitive `ibis-*` dependencies)

## 1. Phase 0 Data Integrity Fixes (Verified)

1. **Safe Document Closing (`§1`):**
   - Implemented `CloseDecision { Save, Discard, Cancel }`, `CloseRequestOutcome { Closed, NeedsUnsavedConfirmation, SaveFailed, Cancelled }`, `request_close_document()`, and `resolve_close_document()` in `crates/gear-shell/src/workspace.rs`.
   - Closing a dirty tab NEVER drops the session or deletes its recovery journal; `Cancel` leaves both intact; `Save` closes only if transactional save succeeds (returning `SaveFailed` and keeping the tab open on error); `Discard` explicitly cleans up the journal, cancels workers, and releases memory.
2. **Exact Source Format Identity (`§2`):**
   - `NativeDocumentSession::Writer { format, session }` preserves exact `DOCX`/`DOCM`/`DOTX`/`DOTM` identity instead of hardcoding `SourceFormat::Docx`. Spreadsheet preserves `XLSX`/`XLSM`/`XLTX`/`XLTM`/`ODS`/`OTS`; Presentation preserves `PPTX`/`PPTM`/`PPSX`/`PPSM`/`POTX`/`POTM`.
3. **ODS Transactional Save As & Source Conflict (`§3`):**
   - `save_document()` / `save_document_as()` ALWAYS pass `expected_stamp` for the original source ODS file on BOTH Save and Save As, and detect same-file aliases via `is_same_file_path()` (`std::fs::canonicalize`).
   - Verified: external modification of the source ODS aborts Save As without overwriting or clearing dirty state.
4. **Reversible ODS Editing History (`§4`):**
   - Implemented `OdfCellTransaction { before, after }`, `apply_ods_cell_edit()`, `undo_ods_edit()`, and `redo_ods_edit()` on `NativeSpreadsheetBackend::Odf`, updating BOTH `CompressedSheetStore` and `pending_edits` (`BTreeMap`) while tracking `saved_undo_depth`.
   - Verified: `Edit ("00123" -> "00999") -> Save -> Undo -> Save -> Reopen` restores exact `"00123"` (leading zero intact!) on disk.
5. **Capability Enforcement (`§5`):**
   - Added `SessionCapabilities { native_read, native_render, native_edit, native_save, has_digital_signatures }` derived from actual engine gates (`NativeWordSession::capability_gate`, `NativePresentationSession::capabilities`, `NativePdfSession::capabilities()`).

## 2. Phase I Real Command Executor (`§6`–`§8`)

- Replaced diagnostic-only command dispatch with `NativeWorkspaceRouter::execute_command(doc_id, command_id) -> CommandExecutionResult` executing real `file.save`, `file.close`, `edit.undo`, `edit.redo`, `view.zoom-in`, `view.zoom-out`, `view.zoom-reset`, `slide.next`, `slide.prev`, `pdf.next-page`, and `pdf.prev-page`.
- `GearAppShellView` tracks real `in_text_input` (`self.inline_target.is_some()`) and `ime_composing`, committing pending inline edits before `Ctrl+S` Save.

## 3. Automated Test Evidence

- Command: `$env:CARGO_INCREMENTAL='0'; cargo +1.95.0 test -p gear-shell`
- Result: **6/6 PASS**:
  - `writer_commands_never_route_to_spreadsheet` — PASS
  - `lifecycle_and_recovery_preserve_original_documents` — PASS
  - `closing_document_cancels_associated_workers` — PASS
  - `workspace_opens_real_xlsx_ods_pptx_saves_and_rolls_back_on_error` — PASS
  - `safe_close_ods_undo_after_save_conflict_and_command_execution` — PASS
  - `synthetic_3_sheet_45917_row_ods_scroll_edit_save_reopen` — PASS (3 sheets, Sheet 3 has 45,917 rows × 10 cols + 1,002,659 trailing empty rows, scroll bottom/top, edit rows 0 / 22,958 / 45,916, transactional Save, independent Reopen verification)
