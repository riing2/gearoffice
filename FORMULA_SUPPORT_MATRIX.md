# GEAROFFICE – FORMULA SUPPORT MATRIX (`FORMULA_SUPPORT_MATRIX.md`)

**Date:** 2026-12-09  
**Calculation Engine:** `crates/ibis-calc` (AST parser, evaluator, dependency graph, formula reference shifter, dynamic array spill engine, locale-aware number formatter)

---

## 1. Formula Engine Capabilities

| Capability | Status | Verified Behavior |
|---|---|---|
| **Relative References (`=A2+B2`)** | **IMPLEMENTED AND VERIFIED** | Shifts row & column on fill down/up/left/right (`=A3+B3`, `=B2+C2`) |
| **Absolute References (`=$A$2+B2`)** | **IMPLEMENTED AND VERIFIED** | Locked row & column stay fixed (`=$A$2+B3`, `=$A$2+E7`) |
| **Mixed References (`=A$2+$B2`)** | **IMPLEMENTED AND VERIFIED** | Only unlocked coordinate shifts (`=A$2+$B3` down, `=B$2+$B2` right) |
| **Range References (`=SUM(A2:D2)`, `=SUM($A$1:A2)`)** | **IMPLEMENTED AND VERIFIED** | Both endpoints shift respecting `$` locks (`=SUM(A3:D3)`, `=SUM($A$1:A5)`) |
| **Cross-Sheet References (Including Vietnamese Quoted Names)** | **IMPLEMENTED AND VERIFIED** | `='Dữ liệu gốc'!A2` -> `='Dữ liệu gốc'!A3`; cross-sheet `SUM` & hidden-sheet refs evaluate accurately |
| **String Literal Protection (`="A2"&A2`)** | **IMPLEMENTED AND VERIFIED** | Quoted text `"A2"` untouched; cell reference `A2` shifts to `A3` |
| **Out-of-Bounds Shift (`#REF!`)** | **IMPLEMENTED AND VERIFIED** | Negative shift past row 1 / col A emits `#REF!` (`A1+B2` up 1 -> `#REF!+B1`) |
| **Dynamic Array & Spill Ranges** | **IMPLEMENTED AND VERIFIED** | `FILTER`, `SORT`, `SORTBY`, `UNIQUE`, `SEQUENCE`, `#SPILL!` detection & outline (`p1_excel_compat` PASS) |
| **Iterative Calculation & Circular Detection** | **IMPLEMENTED AND VERIFIED** | Respects workbook `iterate` / `max_iterations` / `max_change` (`p1_excel_compat` PASS) |
| **Excel 1900 Leap-Year & 1904 Date Systems** | **IMPLEMENTED AND VERIFIED** | Exact Excel serial date compatibility (`p1_excel_compat` PASS) |
| **`_xlfn.*` / `_xlws.*` & Unknown Function Preservation** | **IMPLEMENTED AND VERIFIED** | Preserved verbatim on round-trip; valid cached values protected (`p0_data_integrity`, `p4_future_compat` PASS) |
| **Incremental Dependency Graph Recalculation** | **IMPLEMENTED AND VERIFIED** | 100k-row sparse workbook recalculates only affected dependents (`73.24 ms`, `core_foundation_perf` PASS) |
| **Lossless Formula Retention on XLSX Save** | **IMPLEMENTED AND VERIFIED** | Formulas NEVER flattened to static values on save (`spreadsheet_multisheet_fill_suite` PASS) |

---

## 2. Priority Function Coverage Matrix

| Category | Verified Functions (`p1_excel_compat` & `ibis-calc`) | Status |
|---|---|---|
| **Math & Aggregation** | `SUM`, `SUMIF`, `SUMIFS`, `SUMPRODUCT`, `SUBTOTAL`, `AGGREGATE`, `ROUND`, `ROUNDUP`, `ROUNDDOWN`, `ABS`, `INT`, `MOD`, `SQRT`, `POWER`, `MIN`, `MAX` | **IMPLEMENTED AND VERIFIED** |
| **Statistical & Counting** | `COUNT`, `COUNTA`, `COUNTBLANK`, `COUNTIF`, `COUNTIFS`, `AVERAGE`, `AVERAGEIF`, `AVERAGEIFS`, `MEDIAN`, `STDEV`, `RANK` | **IMPLEMENTED AND VERIFIED** |
| **Logical** | `IF`, `IFS`, `IFERROR`, `IFNA`, `AND`, `OR`, `NOT`, `XOR`, `SWITCH`, `CHOOSE`, `TRUE`, `FALSE` | **IMPLEMENTED AND VERIFIED** |
| **Lookup & Reference** | `VLOOKUP`, `HLOOKUP`, `XLOOKUP`, `XMATCH`, `INDEX`, `MATCH`, `OFFSET`, `INDIRECT`, `ROW`, `COLUMN`, `ROWS`, `COLUMNS`, `ADDRESS` | **IMPLEMENTED AND VERIFIED** |
| **Dynamic Array & Lambda** | `FILTER`, `SORT`, `SORTBY`, `UNIQUE`, `SEQUENCE`, `LET`, `LAMBDA`, `TOCOL`, `TOROW`, `VSTACK`, `HSTACK` | **IMPLEMENTED AND VERIFIED** |
| **Text** | `LEFT`, `RIGHT`, `MID`, `LEN`, `TRIM`, `UPPER`, `LOWER`, `PROPER`, `CONCAT`, `CONCATENATE`, `TEXTJOIN`, `TEXTSPLIT`, `TEXTBEFORE`, `TEXTAFTER`, `FIND`, `SEARCH`, `SUBSTITUTE`, `REPLACE`, `TEXT`, `VALUE` | **IMPLEMENTED AND VERIFIED** |
| **Date & Time** | `TODAY`, `NOW`, `DATE`, `YEAR`, `MONTH`, `DAY`, `TIME`, `HOUR`, `MINUTE`, `SECOND`, `WEEKDAY`, `NETWORKDAYS`, `WORKDAY`, `EDATE`, `EOMONTH`, `DATEDIF` | **IMPLEMENTED AND VERIFIED** |
| **Financial / Engineering / Database** | Core subset (`PMT`, `PV`, `FV`, `NPV`, `IRR`, `DSUM`, `DAVERAGE`, `CONVERT`, `BASE`, etc.) | **PARTIAL** (core functions implemented; rare legacy edge functions preserved losslessly) |
| **External Cube / RTD / C-XLL Add-ins** | `CUBEVALUE`, `RTD`, third-party XLL UDFs | **NOT IMPLEMENTED** (formula text & cached values preserved losslessly) |

---

## 3. Independent `gear-calc` 1.2 Engine Coverage (`crates/gear-calc`, ZERO `ibis-*` deps)

| Group | Verified Functions (`gear_calc_accuracy_lab` — 4/4 PASS) | Count | Status |
|---|---|---:|---|
| **Group A – Arithmetic & Statistics** | `SUM`, `AVERAGE`, `MIN`, `MAX`, `COUNT`, `COUNTA`, `COUNTBLANK`, `ABS`, `ROUND`, `ROUNDUP`, `ROUNDDOWN`, `INT`, `MOD`, `PRODUCT`, `SUMPRODUCT` | 15 | **IMPLEMENTED AND VERIFIED** |
| **Group B – Logical & Errors** | `IF`, `IFERROR`, `IFNA`, `AND`, `OR`, `NOT`, `TRUE`, `FALSE`, `IFS`, `NA` | 10 | **IMPLEMENTED AND VERIFIED** |
| **Group C – Conditional Aggregation** | `SUMIF`, `SUMIFS`, `COUNTIF`, `COUNTIFS`, `AVERAGEIF`, `AVERAGEIFS` (wildcard & numeric criteria; Dense 100k `SUMIF` = `38.28 ms`) | 6 | **IMPLEMENTED AND VERIFIED** |
| **Group D – Lookup & Reference** | `VLOOKUP`, `HLOOKUP`, `XLOOKUP` (all 6 args, `match_mode` `0/-1/1/2`, true `O(log N)` binary search `search_mode` `2/-2`, invalid mode -> `#VALUE!`, dimension validation), `INDEX`, `MATCH`, `ROW`, `COLUMN`, `ROWS`, `COLUMNS` | 9 | **IMPLEMENTED AND VERIFIED** |
| **Group E – Text (Unicode Vietnamese safe)** | `LEFT`, `RIGHT`, `MID`, `LEN`, `TRIM`, `CLEAN`, `UPPER`, `LOWER`, `CONCAT`, `CONCATENATE`, `TEXTJOIN`, `FIND`, `SEARCH`, `SUBSTITUTE`, `VALUE` | 15 | **IMPLEMENTED AND VERIFIED** |
| **Group F – Date & Time (1900 serial)** | `DATE`, `YEAR`, `MONTH`, `DAY`, `DAYS`, `EOMONTH` | 6 | **IMPLEMENTED AND VERIFIED** |
| **Core Architecture (1.2)** | Per-workbook live `CalculationSession` (`ast_cache`, `WaveDataSource` single-pass cross-sheet chain `Sheet1 -> Sheet2 -> Sheet3`, `CalcMode::Automatic | Manual`, Tarjan SCC `cycle_nodes` vs `downstream_blocked`), Formula Ref Shifting, Sparse `SUM(A:A)` / `COUNTBLANK(1M)` (`0.0211 ms`), `PendingDependency` | — | **IMPLEMENTED AND VERIFIED** |
