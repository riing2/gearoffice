# GEARAI SPECIALIZED TOOL REGISTRY (`AI_TOOL_REGISTRY.md`)

**Date:** 2026-12-09  
**Isolation Rule:** Writer AI and Spreadsheet AI expose **strictly disjoint** domain tool sets to DeepSeek Chat Completions native `tools` (with `document_id` and `expected_revision` stripped from model-facing schemas and injected authoritatively by GearEngine). Neither registry exposes `agent_describe_tools` or `agent_list_capabilities` to prevent discovery loops.

---

## 1. GearAI Writer Intelligence Tools (`WriterToolRegistry`)

**Allowed Prefixes:** `docx_*`, `legal_*` (included in prompt/native tools only when Legal or Administrative pack is active), `system_*`, `app_undo_document`, `app_redo_document`.  
**Blocked:** ALL `xlsx_*` and `pptx_*` tools (`is_writer_domain_tool` returns `false`).

| Tool Name | Access | Description |
|---|---|---|
| `docx_create_structured_document` | Edit | Semantic JSON document generator (headings, paragraphs, tables, lists, signature blocks, Quality Gate) |
| `docx_review_document` | Read | Real-location Rust document reviewer (`spelling_spacing`, `structure_format`, `missing_info`, `duplicate_content`) |
| `docx_get_text` / `docx_find_text` / `docx_get_page_setup` | Read | Read paragraphs, locate text spans, inspect page size/margins/headers/footers |
| `docx_replace_text` / `docx_insert_text` / `docx_delete_text` | Edit | Surgical partial edits preserving unrelated fonts, tables, images, headers/footers |
| `docx_insert_paragraph` / `docx_set_run_format` / `docx_set_paragraph_format` | Edit | Paragraph insertion and semantic character/paragraph formatting |
| `docx_insert_table` / `docx_set_table_cell` | Edit | Table creation and cell content updates |
| `docx_set_page_setup` / `docx_set_header` / `docx_set_footer` | Edit | Page size/margins and header/footer editing |
| `legal_search` / `legal_verify_citation` / `legal_review_document` | Read | Verified Vietnamese Legal KB search, statute validity check, Nghị định 30/2020/NĐ-CP review |
| `legal_autofix_formatting` / `legal_generate_template` | Edit/Read | Safe administrative page/font formatting autofix & structured template lookup |
| `system_get_current_date` / `system_get_current_time` / `system_get_timezone` / `system_get_locale` | Read | Live OS clock, timezone & locale |
| `app_undo_document` / `app_redo_document` | Edit | Atomic single-step Undo/Redo |

---

## 2. GearAI Spreadsheet Intelligence Tools (`SpreadsheetToolRegistry`)

**Allowed Prefixes:** `xlsx_*`, `system_*`, `app_undo_document`, `app_redo_document`.  
**Blocked:** ALL `docx_*`, `legal_*`, and `pptx_*` tools (`is_spreadsheet_domain_tool` returns `false`).

| Tool Name | Access | Description |
|---|---|---|
| `xlsx_copy_range` | Edit | Native Rust bulk copy/overwrite across cells/ranges/columns/rows/sheets; `mode: all|values|formulas|formatting`, `overwrite: replace|skip_non_empty`, `skip_empty`, `include_header`, `preserve_target_formatting`, `convert_to_text` |
| `xlsx_move_range` | Edit | Atomic bulk copy + clear non-overlapping source cells in 1 Undo transaction |
| `xlsx_convert_range_type` | Edit | Real data-type conversion (`text` -> `CellValue::Text` + `@`; `number` -> `CellValue::Number`) preserving leading zeros & formulas |
| `xlsx_replace_values` | Edit | Bulk find-and-replace across range/column/sheet with `match_case`, `whole_cell`, `preserve_as_text` |
| `xlsx_statistical_analysis` | Read | Local Rust descriptive stats: count, missing %, sum, mean, median, mode, min/max, sample/pop variance, std_dev, Q1/Q3/IQR, outliers, top frequencies, growth rate, Pearson correlation |
| `xlsx_reconcile_records` | Read | Multi-key & Vietnamese normalized + Levenshtein fuzzy reconciliation across 2 sheets (`exact_match`, `suspected_match`, `only_in_a`, `only_in_b`, `value_mismatch`; `source_modified: false`) |
| `xlsx_audit_formulas` | Read | Workbook/sheet formula auditor: total formulas, cross-sheet refs, volatile functions, exact error coordinates (`#REF!`, `#DIV/0!`, `#VALUE!`, `#NAME?`, `#N/A`, `#NUM!`) |
| `xlsx_profile_sheet` / `xlsx_find_duplicates` / `xlsx_compare_ranges` / `xlsx_summarize_group` | Read | High-speed local Rust sheet profiling, duplicate scanning, range diff, grouped aggregation |
| `xlsx_remove_duplicates` / `xlsx_normalize_range` / `xlsx_fill_formula_column` / `xlsx_sort_range` | Edit | Bulk local deduplication, normalization, formula column fill with ref shifting, sorting |
| `xlsx_get_cells` / `xlsx_set_cells` / `xlsx_batch_set_cells` / `xlsx_clear_cells` / `xlsx_set_format` | Read/Edit | Direct range read, batch sparse writes, clear contents/formats, cell styling |
| `xlsx_list_sheets` / `xlsx_add_sheet` / `xlsx_rename_sheet` / `xlsx_delete_sheet` | Read/Edit | Multi-sheet workbook management |
| `xlsx_insert_rows` / `xlsx_delete_rows` / `xlsx_insert_columns` / `xlsx_delete_columns` / `xlsx_add_chart` | Edit | Structural row/column manipulation and chart creation |
| `system_get_current_date` / `system_get_current_time` / `system_get_timezone` / `system_get_locale` | Read | Live OS clock, timezone & locale |
| `app_undo_document` / `app_redo_document` | Edit | Atomic single-step Undo/Redo |
