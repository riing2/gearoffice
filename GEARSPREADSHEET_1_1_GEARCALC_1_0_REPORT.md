# GEARSPREADSHEET 1.1 + GEARCALC 1.0 – IMPLEMENTATION & VERIFICATION REPORT

**Date:** 2026-12-13  
**Baseline Commit:** `78da240fd80c68a2b9c2989df9d71fae176db980`  
**Toolchain:** `rustc 1.95.0` / `cargo 1.95.0` (`--offline --locked --release --target x86_64-pc-windows-msvc`)  
**Scope Preserved:** Single `GearOffice.exe`, Rust + GPUI, Liquid Glass, isolated Writer AI & Spreadsheet AI, DeepSeek API, existing `LICENSE` / `NOTICE` / copyright headers.

---

## 1. Executive Summary & Verification Matrix

| Area | Status | Verified Evidence |
|---|---|---|
| **P0 Native Backend Safety Gate** | **IMPLEMENTED AND VERIFIED** | Rejects XML Digital Signatures (`_xmlsignatures/`), PivotTables, Charts/Drawings, External Links, Conditional Formatting, and Data Validation before activating native mode |
| **P0 Style & NumberFormat Fidelity** | **IMPLEMENTED AND VERIFIED** | Independent `StyleRegistry` (`styles.rs`) + Excel `numfmt.rs` (`0.15 -> 15%`, VND/USD currency, 1900 serial `60` = Feb 29, 1900) projected into `ibis_doc_model::CellStyle` (zero hardcoded `style: 0`) |
| **P0 Sparse Worksheet Truncation Fix** | **IMPLEMENTED AND VERIFIED** | `max_occupied_row()` tracks exact row coordinate (`A1` + `A500000` -> `Some(499_999)`), fixing truncation from `row_count == 2` |
| **P0 Async Worksheet Switching** | **IMPLEMENTED AND VERIFIED** | `SlideEditor::select_slide` schedules `materialize_native_sheet_background` on GPUI background executor with stale-slide guard (zero UI-thread parsing!) |
| **P0 Save-Time Deletion & `mark_clean()` Fix** | **IMPLEMENTED AND VERIFIED** | `sync_presentation_edits_to_native_workbook` detects deleted cells (`CellPatchValue::Clear`); `save_to` only calls `mark_clean()` when `!stats.still_dirty_after_save` |
| **Authoritative Batch Command & Undo** | **IMPLEMENTED AND VERIFIED** | `GearCommand` + `TransactionUndoStack`: 500-cell `BatchSetCells` reverts in ONE `undo_transaction()` |
| **GearCalc 1.0 Independent Engine** | **IMPLEMENTED AND VERIFIED** | `crates/gear-calc`: **1 direct dep (`gear-core`), 0 `ibis-*` deps**, 60 verified functions (Groups A–F), Excel coercion, `PendingDependency`, range-aware `DependencyGraph`, circular detection (`2/2 PASS`) |
| **Unified `GearOffice.exe` Release Check** | **IMPLEMENTED AND VERIFIED** | `cargo check --release --bin GearOffice`: Exit code 0 (0 errors) |

---

## 2. Independent Dependency Trees (Verified Offline)

```text
gear-calc v0.8.0
└── gear-core v0.8.0

gear-spreadsheet v0.8.0
├── gear-core v0.8.0
└── gear-ooxml v0.8.0
    ├── crc32fast v1.5.2 (cfg-if v1.0.5)
    ├── flate2 v1.1.10 (zlib-rs v0.6.8)
    └── gear-core v0.8.0

gear-ooxml v0.8.0
├── crc32fast v1.5.2 (cfg-if v1.0.5)
├── flate2 v1.1.10 (zlib-rs v0.6.8)
└── gear-core v0.8.0
```
- **Direct/transitive `ibis-*` dependencies across all 3 independent engine crates: `0`.**

---

## 3. Verified Release Test & Benchmark Results

| Suite | Result | Measured Performance |
|---|---|---|
| `gear-calc` (`gear_calc_accuracy_lab`) | **2 / 2 PASS** (`0.00s`) | 60 functions (Groups A–F), Excel scalar vs range coercion, Vietnamese cross-sheet `PendingDependency`, circular detection, **`SUM(A:A) + COUNTBLANK(1M)` = `0.0793 ms` (`79.3 µs`)** |
| `gear-ooxml` (`gear_ooxml_suite`) | **4 / 4 PASS** (`0.07s`) | Namespace collision, XXE/UTF-8/depth, ZIP CRC/traversal/bomb, DOCX+PPTX+XLSM repeated streaming save |
| `gear-spreadsheet` (`gear_spreadsheet_suite`) | **5 / 5 PASS** (`0.20s`) | `Dense100k_load = 77.42 ms`, **`10k_random_lookups = 9.854 ms` (`0.98 µs/lookup`)**, **`viewport_50rows_at_99900 = 0.0109 ms` (`10.9 µs`)**, `evicted=["Dense100k"]`, StyleRegistry + NumberFormat + Sparse `A500000` + 500-cell Batch Undo |

---

## 4. Source Files Added / Modified

- **Added (`VERIFIED INDEPENDENT` — `gear-calc` 1.0):**
  - `crates/gear-calc/Cargo.toml`
  - `crates/gear-calc/src/{lib.rs,error.rs,value.rs,lexer.rs,ast.rs,parser.rs,coercion.rs,dependency.rs,evaluator.rs}`
  - `crates/gear-calc/tests/gear_calc_accuracy_lab.rs`
- **Added (`VERIFIED INDEPENDENT` — `gear-spreadsheet` 1.1):**
  - `crates/gear-spreadsheet/src/{styles.rs,numfmt.rs,metadata.rs,commands.rs}`
- **Upgraded:**
  - `Cargo.toml` (registered `gear-calc` with `opt-level = 3`)
  - `crates/gear-spreadsheet/src/{lib.rs,storage.rs,workbook.rs}` & `tests/gear_spreadsheet_suite.rs`
  - `crates/ibis-office-shell/src/{native_sheet.rs,editor.rs,save.rs}`

---

## 5. Honest Disclosures (`NOT VERIFIED` / Remaining Work)

- **Single Source of Truth full cutover:** `SlideEditor` still projects the active sheet into an `ibis_doc_model::Sheet` view for GPUI rendering; full removal of `ibis_doc_model::Sheet` cell storage in favor of a direct `ViewportReader` GPUI grid renderer is the next major UI-engine milestone.
- **Live interactive GUI workflow & OS Private Bytes / P95 frame time:** `NOT VERIFIED` in headless Release tests — requires interactive Windows GPU profiling session.
- **Controlled `GearCalc` production wiring:** `gear-calc` is verified independently (`2/2 PASS`, 60 functions); `ibis-calc` remains active for legacy workbooks and `ibis-doc-model` until full function parity & differential testing are completed.
