# GEARSPREADSHEET NATIVE 3.0 + GEARCALC 2.0 REPORT

- **Date:** 2026-12-13
- **Repository:** https://github.com/riing2/gearoffice
- **Policy:** `GEAROFFICE_ENGINE_POLICY.md` (`SOURCE_ONLY`)
- **Verification Status:** `NOT VERIFIED` (NO build, NO compile, NO `cargo check`, NO `cargo test`, NO benchmark)

---

## 1. Existing Working Behavior Preserved Untouched

- ODS native identity (`.ods` stays `.ods`), large Sheet 3 loading (`45,917` rows / `464,700` cells), upward & downward scrolling (`sync_native_viewport_on_scroll` + `smooth_scroll` divergence guard), and transactional ODS/XLSX Save (`ReplaceFileW`) were **not altered**.

---

## 2. GearCalc 2.0 (`crates/gear-calc/`)

- **Zero `ibis-*` dependencies** (`gear-calc -> gear-core`).
- `src/functions_2_0.rs` (real implementations, zero stubs):
  - **Financial:** `fn_pmt`, `fn_fv`, `fn_pv`, `fn_npv`, `fn_irr` (bounded Newton-Raphson), `fn_sln`.
  - **Statistical:** `fn_median`, `fn_var_s`, `fn_var_p`, `fn_stdev_s`, `fn_stdev_p`, `fn_percentile_inc`, `fn_kth_extreme` (`LARGE`/`SMALL`).
  - **Lookup & Dynamic Arrays (`SpillGrid`):** `fn_xmatch`, `fn_xlookup`, `fn_sequence` (bounded 100k cells), `fn_unique_rows`, `fn_sort_grid`, `fn_filter_grid`, `fn_textsplit`.
  - **Date Systems:** `DateSystem::{Excel1900, Excel1904}`, `convert_date_serial` (`1,462`-day offset).
- `src/openformula.rs`: `openformula_to_excel_formula()` normalizing ODF `of:=...` references (`[.A1:.A10]`, `[Sheet2.B1]`, `;` separator) while preserving original OpenFormula strings for lossless ODS round-trip.
- `src/auditing.rs`: `audit_formula_cell()` (`direct_dependents`, `has_circular_reference`) and `check_spill_collision()` (`#SPILL!`).

---

## 3. GearSpreadsheet Native 3.0 (`crates/gear-spreadsheet/`)

- **Zero `ibis-*` dependencies** (`gear-spreadsheet -> gear-ooxml -> gear-core`).
- `src/advanced_ops.rs`:
  - `compute_fill_handle_patches()` (linear numeric series detection + pattern copy preserving leading-zero text and styles).
  - `evaluate_autofilter_hidden_rows()` (`AllowedValues`, `ContainsText`, `NumberGreaterThan`, `NumberLessThan`, `NonEmpty`).
  - `find_matching_cells()` (sparse Find without materializing empty grid).
  - `NamedRangeRegistry` (workbook & sheet-scoped resolution).
  - `DataValidationRule` (`WholeNumberBetween`, `DecimalBetween`, `ListValues`, `TextLengthMax`).
- `src/transform.rs`: Local-only Power Query-compatible tabular pipeline (`LocalDataTable::from_csv_local`, `FilterEquals`, `FilterContains`, `SelectColumns`, `RenameColumn`, `SortByColumn`, `DeduplicateByColumn`, `GroupBySumAndCount` — zero external queries or VBA execution).
- `src/large_fixture.rs`: Synthetic `45,917`-row Sheet 3 regression store generator with leading-zero IDs and Vietnamese Unicode labels (zero real user data).

---

## 4. Unified Production Consumers (`crates/ibis-office-shell/src/native_sheet.rs`)

- Added `execute_native_fill_handle()` and `find_in_native_sheet()` operating identically across both `NativeBackend::Xlsx(GearWorkbook)` and `NativeBackend::Ods(OdfWorkbook)` while updating `edit_revision` and explicit changesets.

---

## 5. Remaining Dependencies & Pending Verification (`NOT VERIFIED`)

- **Remaining legacy dependencies:** `ibis-office-xlsx` grid UI chrome, charts/PivotTable visual rendering, and `ibis-calc` fallback for functions not yet wired into `GearCalcEngine::eval_function` dispatch.
- **Pending verification:** `cargo +1.95.0 test -p gear-calc -p gear-spreadsheet`, `cargo +1.95.0 check -p ibis-office-app`, and live GUI verification on large `.ods` and `.xlsx` workbooks.
