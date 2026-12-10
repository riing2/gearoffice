# GEARAI SPREADSHEET INTELLIGENCE ENGINE (`SPREADSHEET_AI_ENGINE.md`)

**Module:** `crates/ibis-doc-service/src/gear_ai/spreadsheet/`  
**UI Title:** `GearAI Spreadsheet Intelligence`  
**Domain Boundary:** Excel (`.xlsx`, `.xlsm`, `.xltx`, `.xltm`) — ZERO Word/Writer/Legal rules or tools.

---

## 1. Architecture Components

| Component | Source File | Responsibility |
|---|---|---|
| Core Engine & Loop | `crates/ibis-doc-service/src/gear_ai/spreadsheet/mod.rs` | `SpreadsheetIntelligenceEngine::prepare_turn`, `run_turn`, Fast Path 0-API execution, multi-step loop, `SpecializedEngineConfig`, `AiTurnMetrics` |
| Modular Prompt System | `crates/ibis-doc-service/src/gear_ai/spreadsheet/prompts.rs` | Section 43 Spreadsheet Core Prompt + 10 dynamic prompt packs (`Core`, `Formula`, `DataCleaning`, `DataAnalysis`, `Statistics`, `DataReconciliation`, `BatchProcessing`, `Reporting`, `Chart`, `WorkbookManagement`) |
| Context Manager | `crates/ibis-doc-service/src/gear_ai/spreadsheet/context.rs` | `SpreadsheetContextSnapshot`: ALL worksheets (`visible`/`hidden`/`very_hidden`), active sheet/cell/selection, `UsedRange`, rows×cols, column headers + inferred types, formulas, formula errors, merges, hidden rows/cols, AutoFilter, Tables, Pivots, Named Ranges, cross-sheet refs, compact sample preview (NEVER word counts) |
| Tool Registry | `crates/ibis-doc-service/src/gear_ai/spreadsheet/tools.rs` | `SpreadsheetToolRegistry`: strictly `xlsx_*`, `system_*`, `app_undo_document`, `app_redo_document` |
| Conversation Memory | `crates/ibis-doc-service/src/gear_ai/spreadsheet/memory.rs` | `SpreadsheetConversationMemory`: keyed by `workbook_id`, tracks active sheet, schema, matching rules, affected ranges, unfinished data tasks (`last_substantive_prompt` for `"làm đi"` continuations) |
| Analysis Plan Validator | `crates/ibis-doc-service/src/gear_ai/spreadsheet/planner.rs` | `SpreadsheetAnalysisPlan::validate`: validates multi-step plans strictly against registered `SpreadsheetToolRegistry` operators & schemas; rejects arbitrary code/shell/cross-workbook access |
| Verification Engine | `crates/ibis-doc-service/src/gear_ai/spreadsheet/verify.rs` | `SpreadsheetVerificationEngine`: inspects live target `Sheet` cells (`CellValue::Text` + `@`, zero scientific notation), verifies dedup row conservation (`input == removed + remaining`), formula error scan, and guards against accidental worksheet loss |
| Native Rust Bulk & Analytics | `crates/ibis-doc-service/src/tools_xlsx_analytics.rs` | `xlsx_copy_range`, `xlsx_move_range`, `xlsx_convert_range_type`, `xlsx_replace_values`, `xlsx_statistical_analysis`, `xlsx_reconcile_records`, `xlsx_audit_formulas`, `xlsx_profile_sheet`, `xlsx_find_duplicates`, `xlsx_remove_duplicates`, `xlsx_normalize_range`, `xlsx_compare_ranges`, `xlsx_summarize_group`, `xlsx_fill_formula_column`, `xlsx_sort_range` |

---

## 2. Fast Path Bulk Execution (0 DeepSeek API Calls)

Unambiguous single-sheet bulk column/range operations (and short follow-ups like `"làm đi"`, `"thay thế đi"`, `"tiếp tục"`) execute directly via `SpreadsheetIntelligenceEngine`:
1. `try_resolve_spreadsheet_fast_path` resolves natural Vietnamese & English phrasings into a schema-validated `xlsx_copy_range` / `xlsx_move_range` / `xlsx_convert_range_type` request.
2. Executes locally in **1 atomic Rust `SheetCommand::PasteCells` transaction** (O(N) undo tracking, 1-step `Ctrl+Z` Undo/Redo).
3. Verifies real destination cells via `SpreadsheetVerificationEngine::verify`.
4. Complex, conditional, formula-generating, or cross-sheet prompts automatically return `None` from Fast Path and route cleanly to DeepSeek with native `tools`.

---

## 3. Data Analysis, Vietnamese Reconciliation & Formula Intelligence

- **`xlsx_statistical_analysis`:** Exact local Rust calculation of `count`, `non_empty`, `missing_count`, `missing_pct`, `sum`, `mean`, `median`, `mode`, `min`, `max`, sample & population `variance`, `std_dev`, `q1`/`q3`/`iqr`, IQR outliers (with 1-based row numbers), `growth_rate_pct`, top frequencies, and Pearson `correlation`.
- **`xlsx_reconcile_records`:** Composite multi-key matching across two sheets/ranges with optional Vietnamese diacritic normalization + Levenshtein fuzzy threshold classifying `exact_match`, `suspected_match` (nghi trùng), `only_in_a`, `only_in_b`, and `value_mismatch` without mutating source data (`source_modified: false`).
- **`xlsx_audit_formulas`:** Audits one sheet or all worksheets for total formulas, cross-sheet references (`!`), volatile functions (`NOW`, `TODAY`, `RAND`, `INDIRECT`, `OFFSET`), and exact coordinates of formula errors (`#REF!`, `#DIV/0!`, `#VALUE!`, `#NAME?`, `#N/A`, `#NUM!`).
- **Vietnamese Administrative Data Preservation:** `convert_to_text: true` / `target_type: "text"` converts numeric IDs (12–15 digit CCCD, phone, BHYT/BHXH) into genuine `CellValue::Text` + `"@"` format (`xf = None`) — preserving leading zeros, masked values (`001099***789`), and eliminating scientific notation across `.xlsx` Save & Reopen.
