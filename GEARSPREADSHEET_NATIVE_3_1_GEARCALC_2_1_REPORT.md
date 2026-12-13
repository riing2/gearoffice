# GEARSPREADSHEET NATIVE 3.1 + GEARCALC 2.1 REPORT

**Date:** 2026-12-13  
**Mode:** `SOURCE_ONLY` (DO NOT BUILD, DO NOT COMPILE, DO NOT TEST)  
**Verification Status:** `NOT VERIFIED`

---

## 1. Preserved Working Production Paths

- Zero modifications made to working ODS upward/downward scrolling, sheet switching (`select_slide`), or transactional ODS/XLSX Save in `editor.rs`, `native_sheet.rs`, `sheet_view.rs`, or `save.rs`.
- Legacy `ibis-office-xlsx` grid remains active by default; direct native GPUI grid is gated behind `GEAROFFICE_NATIVE_GRID=1` until verified.

---

## 2. GearCalc 2.1 — Live Formula Dispatcher Wiring (`crates/gear-calc/src/evaluator.rs`)

Wired all GearCalc 2.0 financial, statistical, lookup, and dynamic-array functions directly into `Evaluator::eval_call()` and the active function registry (`specs`):
- **Financial:** `PMT`, `FV`, `PV`, `NPV`, `IRR`, `SLN`.
- **Statistical:** `MEDIAN`, `VAR`, `VAR.S`, `VARP`, `VAR.P`, `STDEV`, `STDEV.S`, `STDEVP`, `STDEV.P`, `PERCENTILE`, `PERCENTILE.INC`, `LARGE`, `SMALL`.
- **Lookup & Dynamic Arrays:** `XMATCH`, `SEQUENCE`, `TEXTSPLIT` (complementing existing `XLOOKUP`, `VLOOKUP`, `HLOOKUP`, `INDEX`, `MATCH`, `SUMIFS`, `COUNTIFS`, `AVERAGEIFS`, `SUMPRODUCT`).
- Fixed `CalcError::Na`, `compare_excel` `Result<Ordering, CalcValue>` handling, `Arc<str>` text allocation, and `classify_cycles` 3-tuple destructuring in `auditing.rs` & `functions_2_0.rs`.
- Note: Function dispatch count alone is NOT claimed as full Excel compatibility; full verification against Excel reference fixtures remains **`NOT VERIFIED`**.

---

## 3. GearSpreadsheet Native 3.1 (`crates/gear-spreadsheet/`)

- **`src/native_grid.rs` (`NativeSpreadsheetGridState`)**: Direct native viewport controller with sparse geometry, freeze panes, intersecting merges, zoom (`25%..400%`), multi-cell selection, and full logical dimensions (`1,048,576 x 16,384`) — zero dependency on editable `ibis-doc-model::Sheet` projection and **zero mutation inference from viewport scrolling**.
- **`src/pivot.rs` (`PivotTableSpec`, `compute_pivot_table`)**: Independent PivotTable model & grouped aggregation engine (`Sum`, `Count`, `Average`, `Min`, `Max`) directly over sparse `IndexedCellStore`, preserving `source_xml_part` metadata when untouched.
- **`src/features.rs`**: `StructuredTableSpec`, `ConditionalFormatRule` (`GreaterThan`, `LessThan`, `Between`, `ContainsText`) + typed evaluator, and `NativeChartSpec` (`Bar`, `Column`, `Line`, `Pie`, `Scatter`).
- **`src/large_fixture.rs` & `src/advanced_ops.rs`**: Fixed `build_synthetic_large_sheet_store(45_917, 10)` to emit bounded 512-row `RowChunk`s with leading-zero `CellValue::Text` IDs (`{:012}`), Vietnamese Unicode labels, and exact `CellValue::Number { value, raw }`; aligned `CellPatchValue::Formula { cached_value, cached_is_string }`.

---

## 4. Direct Native GPUI Grid Adapter (`crates/ibis-office-shell/src/native_sheet_grid.rs`)

- Added opt-in (`GEAROFFICE_NATIVE_GRID=1`) virtualized GPUI canvas (`render_native_spreadsheet_grid_canvas`) painting only visible rows/columns and selection directly from `NativeSpreadsheetGridState` + `WorksheetLayoutMeta`.
- **Verification Status:** `NOT VERIFIED` (`SOURCE_ONLY` mode).
