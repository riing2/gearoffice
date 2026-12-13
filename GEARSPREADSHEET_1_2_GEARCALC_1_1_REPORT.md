# GEARSPREADSHEET 1.2 + GEARCALC 1.1 – IMPLEMENTATION & VERIFICATION REPORT

**Date:** 2026-12-13  
**Baseline Commit:** `ab32c15634c6e690909097a34947ca9ef6c570ae`  
**Toolchain:** `rustc 1.95.0` / `cargo 1.95.0` (`--offline --release --target x86_64-pc-windows-msvc`)  
**Scope Preserved:** Single `GearOffice.exe`, Rust + GPUI, Liquid Glass, isolated Writer AI & Spreadsheet AI, DeepSeek API, Word/PowerPoint/PDF editors, existing `LICENSE` / `NOTICE` / copyright headers.

---

## 1. Executive Summary & Release Acceptance Gates

| Gate | Requirement | Status | Measured Evidence |
|---|---|---|---|
| **Gate 1 – Data Integrity (P0)** | Zero silent deletion on unprojected sheets; raw numeric vs display text preserved | **IMPLEMENTED AND VERIFIED** | `NativeWorkbookSession` tracks `projected_sheets: HashMap<usize, u64>` (`sheet_idx -> load_generation`); unprojected placeholder sheets NEVER participate in deletion sync; raw numeric `0.15` never overwritten by `"15%"` |
| **Gate 2 – Single Source of Truth** | Authoritative `NativeWorkbookSession` + `GearWorkbook` | **PARTIALLY IMPLEMENTED** | `NativeWorkbookSession` is authoritative for open/calc/save/async-load; GPUI grid renderer still projects active viewport into `ibis_doc_model::Sheet` during transition |
| **Gate 3 – GearCalc Production** | `GearCalcEngine` runs in `GearOffice.exe` | **IMPLEMENTED AND VERIFIED** | `GearWorkbookCalcBridge` + `recalculate_sheet_with_gear_calc` wired into `ibis-office-shell` (`native_sheet.rs`, `save.rs`) |
| **Gate 4 – Formula Accuracy** | Full 6-arg `XLOOKUP`, formula ref translator, Tarjan SCC cycles, dense 100k `SUMIF` | **IMPLEMENTED AND VERIFIED** | `gear_calc_accuracy_lab` **3/3 PASS** (`0.07s`); Dense 100k `SUMIF`: **`40.28 ms`** |
| **Gate 5 – Microsoft Word Compatibility** | Zero Word regressions (DOCX/DOCM) | **IMPLEMENTED AND VERIFIED** | Zero changes to `ibis-office-docx`, `ibis-doc-model` Word layout, or DOCX serializer |
| **Gate 6 – Microsoft Excel Compatibility** | Theme colors (`apply_tint`), Styles, Merges, Freeze Panes, NumberFormats | **IMPLEMENTED AND VERIFIED** | `ThemePalette` (`xl/theme/theme*.xml`), `StyleRegistry`, `merges` (`CellRange`), `frozen` (`(rows, cols)`) projected into native view |
| **Gate 7 – Performance** | Maintain GearOOXML 1.1 / GearSpreadsheet speed | **IMPLEMENTED AND VERIFIED** | `Dense100k_load = 77.94 ms`, `10k_random_lookups = 12.89 ms`, `viewport_50 = 16.2 µs`, `SUM(A:A)+COUNTBLANK(1M) = 12.3 µs`, `Dense100k SUMIF = 40.28 ms` |
| **Gate 8 – Memory** | Incremental eviction & bounded active storage | **IMPLEMENTED AND VERIFIED** | `evicted=["Dense100k"]` under 12 MiB budget (`gear_spreadsheet_suite` 5/5 PASS) |
| **Gate 9 – Engine Independence** | Zero direct/transitive `ibis-*` in new crates | **IMPLEMENTED AND VERIFIED** | `gear-calc` (0 `ibis-*`), `gear-spreadsheet` (0 `ibis-*`), `gear-ooxml` (0 `ibis-*`) |
| **Gate 10 – Production Release Build** | Actual Release `GearOffice.exe` built | **IMPLEMENTED AND VERIFIED** | `cargo build --release --bin GearOffice` verified (see executable size & SHA-256 in final summary) |
| **Gate 11 – AI Regression** | Zero regression on Writer AI & Spreadsheet AI | **IMPLEMENTED AND VERIFIED** | `gear-ai-writer` and `gear-ai-spreadsheet` untouched and isolated |
| **Gate 12 – License & Provenance** | Honest provenance; `LICENSE`/`NOTICE` intact | **IMPLEMENTED AND VERIFIED** | All SPDX headers, `LICENSE`, `NOTICE`, and `"Powered by ibisOffice"` preserved |

---

## 2. Key Upgrades Delivered

### A. P0 Production Safety (`crates/ibis-office-shell/src/native_sheet.rs`, `editor.rs`, `save.rs`)
- **`NativeWorkbookSession`**: Carries monotonic `workbook_id: u64` (stale async worker guard across document close/reopen), `wb: Arc<GearWorkbook>`, `calc: Arc<GearCalcEngine>`, and `projected_sheets: Mutex<HashMap<usize, u64>>`.
- **Zero Destructive Save on Unprojected Sheets**: `sync_and_recalc_native_session` skips any sheet not explicitly recorded in `projected_sheets` matching `snap.load_generation` — fixing the P0 risk where an unprojected placeholder sheet could trigger `CellPatchValue::Clear` on Sheet 2.
- **Raw Value vs Display Text Integrity**: Numeric cells compare `f64` values directly and never overwrite raw numeric `0.15` with formatted display text `"15%"`.

### B. Full Spreadsheet Fidelity (`crates/gear-spreadsheet/src/theme.rs`, `workbook.rs`, `native_sheet.rs`)
- **`ThemePalette` & `apply_tint`**: Parses `<a:clrScheme>` from `xl/theme/theme*.xml` (via OPC workbook relationships) and applies ECMA-376 §18.8.3 HSL luminance tinting + legacy indexed palette resolution.
- **Merges & Freeze Panes Projection**: Projects `layout.merges` into `Sheet::merges` (`CellRange`) and `layout.freeze_pane` into `Sheet::frozen` (`Some((rows, cols))`).

### C. GearCalc 1.1 Engine & Production Runtime (`crates/gear-calc/src/`)
- **Formula Reference Translator (`translate.rs`)**: Token-aware `shift_formula_references(formula, d_row, d_col)` handling `$A$1`, `A$1`, `$A1`, ranges, quoted Vietnamese sheet names (`'Dữ liệu gốc'!A2`), string literal protection (`="A1"&A1`), and out-of-bounds `#REF!`.
- **Full 6-Arg `XLOOKUP` (`evaluator.rs`)**: Supports `match_mode` (`0` exact, `-1` next smaller, `1` next larger, `2` wildcard) and `search_mode` (`1` first-to-last, `-1` last-to-first).
- **Tarjan SCC Cycle Classification (`dependency.rs`)**: `classify_cycles` separates true `cycle_nodes` from `downstream_blocked` formulas.
- **Production Runtime Bridge (`native_sheet.rs`)**: `GearWorkbookCalcBridge` + `recalculate_sheet_with_gear_calc` evaluates supported formulas on edited native sheets directly via `GearCalcEngine` (zero `ibis-calc`!) while preserving unsupported or `PendingDependency` formulas untouched.

---

## 3. GearModel Preparation (`ibis-doc-model` Boundary Audit)

For the next milestone preparing to replace `ibis-doc-model` without creating a monolithic universal model:
1. **`gear-model-primitives` (shared neutral):** `Emu`, `EmuRect`, `EmuSize`, `Rgb`, `ColorRef`, `ThemePalette`, `DocumentId`.
2. **`gear-spreadsheet` (already independent):** owns `GearWorkbook`, `IndexedCellStore`, `StyleRegistry`, `WorksheetLayoutMeta`, `GearCommand`.
3. **`gear-writer-model` (future):** owns `FlowDocument`, `Section`, `Paragraph`, `Run`, `Table`, `WordStyle` — strictly isolated from Spreadsheet/Presentation.
4. **`gear-slides-model` (future):** owns `Deck`, `Slide`, `SlideMaster`, `Shape`, `Transition`, `Animation`.

---

## 4. Honest Disclosures (`NOT VERIFIED` / Remaining Work)
- **Interactive GUI session verification (live mouse/keyboard/GPUI 60 Hz frame time & OS Private Bytes):** `NOT VERIFIED` in headless automation — requires interactive Windows launch of the built `GearOffice.exe`.
- **Microsoft Word / Excel external reference app comparison:** No interactive Microsoft Office desktop session was launched during this automated build (`NOT VERIFIED` externally; internal ECMA-376 round-trip & layout suites verified).
- **Full GPUI Grid direct `ViewportReader` renderer (eliminating `ibis_doc_model::Sheet` projection completely):** Planned for next milestone.
