// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! High-speed local Rust data-analytics & batch-automation tools for large
//! spreadsheets (`AI.md` §9 & §12).
//!
//! All algorithms run directly over `ibis_doc_model::sheet::Sheet` in native Rust
//! (processing 100,000+ rows in milliseconds without pushing raw rows through an
//! LLM context window) and execute edits atomically through `SheetCommand` with
//! full Undo/Redo support.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Instant;

use ibis_calc::CellValue;
use ibis_doc_model::sheet::{CellRange, CellStyle, Sheet};
use ibis_doc_model::sheet_command::{CellEdit, CellInput, PutCell, SheetCommand, StyleChange};
use serde_json::{Map, Value, json};

use crate::a1::{column_name, parse_range, range_text};
use crate::catalog::{Access, Tool, boolean, document_id, integer, object, string};
use crate::edit::{edited, only_known};
use crate::error::ToolError;
use crate::service::{Args, Service};
use crate::tools_xlsx::{column_arg, input_of, sheet_edit, sheet_id};
use crate::tools_xlsx_read::sheet_named as sheet_ref;

pub(crate) fn read_tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "xlsx_profile_sheet",
            description: "Analyze an entire worksheet or range locally in Rust (handles 100,000+ rows). Detects headers, row/column counts, column data types, blank/missing cells, unique counts, min/max/sum/mean/median for numeric columns, formula count, formula errors, whitespace anomalies, and duplicate row count.",
            access: Access::Read,
            returns_content: true,
            schema: &|| {
                object(
                    &[
                        document_id(),
                        ("sheet", string("The sheet's name.")),
                        ("range", string("Optional A1 range; defaults to the sheet's entire used range.")),
                        ("has_header", boolean("Whether the first row is headers (auto-detected if omitted).")),
                    ],
                    &["document_id", "sheet"],
                )
            },
            run: profile_sheet,
        },
        Tool {
            name: "xlsx_find_duplicates",
            description: "Scan an entire sheet or range locally in Rust for duplicate rows without mutating data. Returns exact duplicate row count, unique group count, and sample duplicate row numbers (1-based). Use before and after xlsx_remove_duplicates to inspect and verify.",
            access: Access::Read,
            returns_content: true,
            schema: &|| {
                object(
                    &[
                        document_id(),
                        ("sheet", string("The sheet's name.")),
                        ("range", string("Optional A1 range; defaults to the sheet's entire used range.")),
                        ("columns", json!({ "type": "array", "items": { "type": ["string", "integer"] }, "description": "Columns to compare (e.g. [\"A\", \"C\"]); defaults to all columns in range." })),
                        ("has_header", boolean("Treat the first row as headers (default true).")),
                        ("case_sensitive", boolean("Case-sensitive comparison (default false).")),
                        ("trim_whitespace", boolean("Ignore leading/trailing whitespace when comparing (default true).")),
                        ("sample_limit", integer("Maximum duplicate groups to include in samples (default 20).")),
                    ],
                    &["document_id", "sheet"],
                )
            },
            run: find_duplicates,
        },
        Tool {
            name: "xlsx_compare_ranges",
            description: "Reconcile and compare two ranges across the same sheet or two different sheets locally in Rust by key column(s). Finds rows only in A, rows only in B, and value mismatches on compared columns.",
            access: Access::Read,
            returns_content: true,
            schema: &|| {
                object(
                    &[
                        document_id(),
                        ("sheet_a", string("First sheet name.")),
                        ("range_a", string("Optional A1 range on sheet_a; defaults to its used range.")),
                        ("sheet_b", string("Second sheet name.")),
                        ("range_b", string("Optional A1 range on sheet_b; defaults to its used range.")),
                        ("key_columns_a", json!({ "type": "array", "minItems": 1, "items": { "type": ["string", "integer"] }, "description": "Key column(s) in range_a." })),
                        ("key_columns_b", json!({ "type": "array", "minItems": 1, "items": { "type": ["string", "integer"] }, "description": "Key column(s) in range_b (defaults to key_columns_a)." })),
                        ("compare_columns_a", json!({ "type": "array", "items": { "type": ["string", "integer"] }, "description": "Optional value columns in range_a to compare for matched keys." })),
                        ("compare_columns_b", json!({ "type": "array", "items": { "type": ["string", "integer"] }, "description": "Optional value columns in range_b matching compare_columns_a." })),
                        ("has_header", boolean("Treat the first row of each range as headers (default true).")),
                        ("sample_limit", integer("Maximum sample rows per category (default 25).")),
                    ],
                    &["document_id", "sheet_a", "sheet_b", "key_columns_a"],
                )
            },
            run: compare_ranges,
        },
        Tool {
            name: "xlsx_summarize_group",
            description: "Group rows by a key column locally in Rust and compute count, sum, mean, min, and max on value column(s) across the entire dataset (100,000+ rows).",
            access: Access::Read,
            returns_content: true,
            schema: &|| {
                object(
                    &[
                        document_id(),
                        ("sheet", string("The sheet's name.")),
                        ("range", string("Optional A1 range; defaults to the sheet's used range.")),
                        ("group_by", json!({ "type": ["string", "integer"], "description": "Column letter or 1-based index to group by." })),
                        ("value_columns", json!({ "type": "array", "items": { "type": ["string", "integer"] }, "description": "Numeric columns to aggregate (optional; if omitted returns row counts per group)." })),
                        ("has_header", boolean("Treat the first row as headers (default true).")),
                        ("sort_by", json!({ "enum": ["group", "count_desc", "sum_desc"], "description": "Sort order for output groups (default count_desc)." })),
                        ("limit", integer("Maximum number of groups returned (default 100).")),
                    ],
                    &["document_id", "sheet", "group_by"],
                )
            },
            run: summarize_group,
        },
        Tool {
            name: "xlsx_statistical_analysis",
            description: "Compute deep descriptive statistics locally in Rust on a column or range (handles 100,000+ rows): count, non_empty, missing_count, missing_pct, sum, mean, median, mode, min, max, sample/population variance, std_dev, Q1/Q3/IQR, outliers with row numbers, top frequencies, growth rate, and optional Pearson correlation against a second column.",
            access: Access::Read,
            returns_content: true,
            schema: &|| {
                object(
                    &[
                        document_id(),
                        ("sheet", string("The sheet's name.")),
                        ("column", json!({ "type": ["string", "integer"], "description": "Primary column letter (e.g. \"D\") or 1-based column index to analyze." })),
                        ("range", string("Optional A1 range; defaults to the sheet's used range.")),
                        ("correlate_with", json!({ "type": ["string", "integer"], "description": "Optional second numeric column to compute Pearson correlation r." })),
                        ("has_header", boolean("Treat first row as header (default true).")),
                        ("top_k", integer("Maximum frequency items to return (default 10).")),
                    ],
                    &["document_id", "sheet", "column"],
                )
            },
            run: statistical_analysis,
        },
        Tool {
            name: "xlsx_reconcile_records",
            description: "Reconcile two ranges/worksheets locally in Rust using exact, Vietnamese accent-normalized composite keys, and optional Levenshtein fuzzy matching. Distinguishes exact_match, suspected_match (nghi trùng), only_in_a, only_in_b, and value_mismatch without modifying source data.",
            access: Access::Read,
            returns_content: true,
            schema: &|| {
                object(
                    &[
                        document_id(),
                        ("sheet_a", string("First sheet name.")),
                        ("range_a", string("Optional A1 range on sheet_a; defaults to used range.")),
                        ("sheet_b", string("Second sheet name.")),
                        ("range_b", string("Optional A1 range on sheet_b; defaults to used range.")),
                        ("key_columns_a", json!({ "type": "array", "minItems": 1, "items": { "type": ["string", "integer"] }, "description": "Composite key column(s) in sheet_a (e.g. [\"B\", \"C\"] for Name + DOB, or [\"E\"] for CCCD)." })),
                        ("key_columns_b", json!({ "type": "array", "minItems": 1, "items": { "type": ["string", "integer"] }, "description": "Composite key column(s) in sheet_b (defaults to key_columns_a)." })),
                        ("compare_columns_a", json!({ "type": "array", "items": { "type": ["string", "integer"] }, "description": "Optional value columns in A to compare on matched records." })),
                        ("compare_columns_b", json!({ "type": "array", "items": { "type": ["string", "integer"] }, "description": "Optional value columns in B matching compare_columns_a." })),
                        ("normalize_vietnamese", boolean("Fold Vietnamese diacritics & whitespace when normalizing keys (default true).")),
                        ("fuzzy_threshold", json!({ "type": "number", "minimum": 0.5, "maximum": 1.0, "description": "Optional similarity threshold (e.g. 0.85) to flag suspected_match (nghi trùng) among unmatched records." })),
                        ("has_header", boolean("Treat first row as header (default true).")),
                        ("sample_limit", integer("Maximum sample rows per classification (default 25).")),
                    ],
                    &["document_id", "sheet_a", "sheet_b", "key_columns_a"],
                )
            },
            run: reconcile_records,
        },
        Tool {
            name: "xlsx_audit_formulas",
            description: "Audit formulas across one worksheet or the entire workbook locally in Rust: counts total formulas, cross-sheet references, volatile functions, and lists exact cell coordinates of formula errors (#REF!, #DIV/0!, #VALUE!, #NAME?, #N/A, #NUM!).",
            access: Access::Read,
            returns_content: true,
            schema: &|| {
                object(
                    &[
                        document_id(),
                        ("sheet", string("Optional sheet name; if omitted audits ALL worksheets in the workbook.")),
                        ("sample_limit", integer("Maximum error/cross-sheet cells to list (default 50).")),
                    ],
                    &["document_id"],
                )
            },
            run: audit_formulas,
        },
    ]
}

pub(crate) fn edit_tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "xlsx_normalize_range",
            description: "Clean and normalize cell values across a range locally in Rust in one atomic Undo step (preserves formulas by default). Supports operations: trim, collapse_spaces, upper, lower, title_case, phone_vn (normalizes +84/84/separators and forces Text '@' format to preserve leading 0), preserve_leading_zeros (sets '@' text format), date_iso (DD/MM/YYYY -> YYYY-MM-DD), number_clean (strips currency/thousands separators to number), unicode_clean (removes zero-width/control chars).",
            access: Access::Edit,
            returns_content: false,
            schema: &|| {
                object(
                    &[
                        document_id(),
                        ("sheet", string("The sheet's name.")),
                        ("range", string("Optional A1 range; defaults to the sheet's used range.")),
                        ("columns", json!({ "type": "array", "items": { "type": ["string", "integer"] }, "description": "Optional subset of columns to normalize." })),
                        ("operations", json!({ "type": "array", "minItems": 1, "items": { "enum": ["trim", "collapse_spaces", "upper", "lower", "title_case", "phone_vn", "preserve_leading_zeros", "date_iso", "number_clean", "unicode_clean"] } })),
                        ("has_header", boolean("Skip the first row as headers (default true).")),
                        ("include_formulas", boolean("Also overwrite formula cells (default false: formulas are skipped safely).")),
                    ],
                    &["document_id", "sheet", "operations"],
                )
            },
            run: normalize_range,
        },
        Tool {
            name: "xlsx_fill_formula_column",
            description: "Apply a formula template down an entire column (from_row to to_row, 1-based) in one atomic Undo step and recalculate via GearEngine. Use `{row}` placeholder for the 1-based row number, e.g. `=B{row}*C{row}` or `=SUM(B{row}:D{row})`.",
            access: Access::Edit,
            returns_content: false,
            schema: &|| {
                object(
                    &[
                        document_id(),
                        ("sheet", string("The sheet's name.")),
                        ("column", json!({ "type": ["string", "integer"], "description": "Target column letter (e.g. \"E\") or 1-based column number." })),
                        ("from_row", json!({ "type": "integer", "minimum": 1, "description": "First 1-based row number." })),
                        ("to_row", json!({ "type": "integer", "minimum": 1, "description": "Last 1-based row number." })),
                        ("formula_template", string("Excel formula starting with '=', optionally using `{row}` for each row's 1-based index.")),
                    ],
                    &["document_id", "sheet", "column", "from_row", "to_row", "formula_template"],
                )
            },
            run: fill_formula_column,
        },
        Tool {
            name: "xlsx_batch_set_cells",
            description: "Apply multiple sparse or contiguous cell edits in one atomic Undo step and recalculate dependent formulas. Ideal for filling classification columns (e.g. gender/category), targeted replacements, or updating non-contiguous rows while skipping group headers/subtotals. Each item in `edits` is `{ \"cell\": \"E2\" (or A1 range), \"value\": string|number|boolean|null (string starting with '=' sets a formula; null clears the cell) }`.",
            access: Access::Edit,
            returns_content: false,
            schema: &|| {
                object(
                    &[
                        document_id(),
                        ("sheet", string("The sheet's name.")),
                        (
                            "edits",
                            json!({
                                "type": "array",
                                "minItems": 1,
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "cell": { "type": "string", "description": "A1 cell address or range (e.g. 'E2' or 'E2:E4')." },
                                        "value": { "type": ["string", "number", "boolean", "null"], "description": "Value, '=formula', or null to clear." }
                                    },
                                    "required": ["cell"]
                                },
                                "description": "List of cell edits to apply atomically."
                            }),
                        ),
                    ],
                    &["document_id", "sheet", "edits"],
                )
            },
            run: batch_set_cells,
        },
        Tool {
            name: "xlsx_copy_range",
            description: "High-speed native Rust bulk copy between two cells, columns (e.g. 'E' -> 'H'), ranges, or worksheets in ONE atomic Undo step (handles 100,000+ rows in milliseconds without passing row data through the LLM). Supports mode (all|values|formulas|formatting), overwrite (replace|skip_non_empty), skip_empty, include_header (default false for column-only refs to keep table headers), preserve_target_formatting, and convert_to_text (converts actual cell types to Text '@' preserving leading zeros, 12-digit CCCD/IDs without scientific notation, and masked values verbatim).",
            access: Access::Edit,
            returns_content: false,
            schema: &|| {
                object(
                    &[
                        document_id(),
                        ("sheet", string("Source worksheet name.")),
                        ("source_range", string("Source A1 range or column letter(s), e.g. 'E', 'E:E', 'E2:E500', 'A1:D100'.")),
                        ("target_range", string("Target A1 range, top-left cell, or column letter(s), e.g. 'H', 'H2', 'H2:H500'.")),
                        ("target_sheet", string("Optional destination worksheet name (defaults to source sheet).")),
                        ("mode", json!({ "enum": ["all", "values", "formulas", "formatting"], "description": "What to copy (default 'all')." })),
                        ("overwrite", json!({ "enum": ["replace", "skip_non_empty"], "description": "Overwrite policy on target cells (default 'replace')." })),
                        ("skip_empty", boolean("Skip empty source cells instead of clearing target cells (default false).")),
                        ("include_header", boolean("For whole-column specs like 'E' -> 'H', include the detected header row (default false: keeps headers intact).")),
                        ("preserve_target_formatting", boolean("Keep existing destination cell styling unchanged (default false).")),
                        ("convert_to_text", boolean("Convert copied values to actual Text data type with '@' number format, preserving leading zeros and masked IDs (default false).")),
                    ],
                    &["document_id", "sheet", "source_range", "target_range"],
                )
            },
            run: copy_range,
        },
        Tool {
            name: "xlsx_move_range",
            description: "Atomically move a cell, column, or range to a target range (same or different worksheet) in ONE Undo step, clearing the source cells after copying. Supports all xlsx_copy_range options including convert_to_text and include_header.",
            access: Access::Edit,
            returns_content: false,
            schema: &|| {
                object(
                    &[
                        document_id(),
                        ("sheet", string("Source worksheet name.")),
                        ("source_range", string("Source A1 range or column letter(s), e.g. 'E', 'E2:E500'.")),
                        ("target_range", string("Target A1 range, anchor cell, or column letter(s), e.g. 'H', 'H2'.")),
                        ("target_sheet", string("Optional destination worksheet name (defaults to source sheet).")),
                        ("mode", json!({ "enum": ["all", "values", "formulas", "formatting"], "description": "What to copy before clearing source (default 'all')." })),
                        ("overwrite", json!({ "enum": ["replace", "skip_non_empty"], "description": "Overwrite policy on target cells (default 'replace')." })),
                        ("skip_empty", boolean("Skip empty source cells (default false).")),
                        ("include_header", boolean("For whole-column specs, include the detected header row (default false).")),
                        ("preserve_target_formatting", boolean("Keep existing destination styling unchanged (default false).")),
                        ("convert_to_text", boolean("Convert moved values to actual Text data type with '@' format (default false).")),
                    ],
                    &["document_id", "sheet", "source_range", "target_range"],
                )
            },
            run: move_range,
        },
        Tool {
            name: "xlsx_convert_range_type",
            description: "Convert actual stored cell data types across a range or column(s) locally in Rust in ONE Undo step. target_type='text' converts numbers/booleans/strings into real Text cells with '@' format (preserving leading zeros, preventing scientific notation on CCCD/BHYT/BHXH/phone IDs, and keeping masked strings verbatim). target_type='number' parses numeric strings into real Numbers.",
            access: Access::Edit,
            returns_content: false,
            schema: &|| {
                object(
                    &[
                        document_id(),
                        ("sheet", string("Worksheet name.")),
                        ("range", string("Target A1 range or column letter(s), e.g. 'H', 'H2:H500' (defaults to used range).")),
                        ("target_type", json!({ "enum": ["text", "number"], "description": "Target cell data type." })),
                        ("include_header", boolean("Include detected header row when converting a whole column (default false).")),
                        ("include_formulas", boolean("Also convert formula cells into static values (default false: formulas are preserved safely).")),
                    ],
                    &["document_id", "sheet", "target_type"],
                )
            },
            run: convert_range_type,
        },
        Tool {
            name: "xlsx_replace_values",
            description: "High-speed native Rust bulk find-and-replace across a range, column, or worksheet in ONE atomic Undo step.",
            access: Access::Edit,
            returns_content: false,
            schema: &|| {
                object(
                    &[
                        document_id(),
                        ("sheet", string("Worksheet name.")),
                        ("range", string("Optional A1 range or column letter(s) (defaults to used range).")),
                        ("find", string("Substring or exact value to find.")),
                        ("replace", string("Replacement text.")),
                        ("match_case", boolean("Case-sensitive match (default false).")),
                        ("whole_cell", boolean("Match entire cell value only (default false).")),
                        ("preserve_as_text", boolean("Store replaced values as explicit Text ('@') to preserve leading zeros (default true).")),
                        ("include_formulas", boolean("Also search/replace inside formulas (default false).")),
                    ],
                    &["document_id", "sheet", "find", "replace"],
                )
            },
            run: replace_values,
        },
    ]
}

fn sheet_used_range(sheet: &Sheet) -> Option<CellRange> {
    let mut cells = sheet.cells.iter().filter(|c| !matches!(c.value, CellValue::Empty) || c.formula.is_some());
    let first = cells.next()?;
    let mut r = CellRange {
        first_row: first.row,
        first_column: first.column,
        last_row: first.row,
        last_column: first.column,
    };
    for c in cells {
        r.first_row = r.first_row.min(c.row);
        r.first_column = r.first_column.min(c.column);
        r.last_row = r.last_row.max(c.row);
        r.last_column = r.last_column.max(c.column);
    }
    Some(r)
}

fn resolve_range(sheet: &Sheet, range_arg: Option<&str>) -> Result<CellRange, ToolError> {
    match range_arg {
        Some(r) => parse_range(r),
        None => sheet_used_range(sheet).ok_or_else(|| ToolError::new("out_of_range", "the sheet is empty")),
    }
}

fn resolve_columns(name: &str, value: Option<&Value>, range: &CellRange) -> Result<Vec<u32>, ToolError> {
    let cols: Vec<u32> = match value {
        None | Some(Value::Null) => (range.first_column..=range.last_column).collect(),
        Some(Value::Array(list)) if !list.is_empty() && list.len() <= 128 => {
            list.iter().map(|v| column_arg(name, v)).collect::<Result<_, _>>()?
        }
        _ => return Err(ToolError::invalid(format!("{name} must be a non-empty list of column letters or 1-based indices"))),
    };
    if let Some(c) = cols.iter().find(|c| **c < range.first_column || **c > range.last_column) {
        return Err(ToolError::new("out_of_range", format!("{name}: column {} is outside range {}", column_name(*c), range_text(range))));
    }
    Ok(cols)
}

/// Fast sparse row-indexed view of a sheet inside `range` for O(N) scans over 100k+ rows.
fn build_row_map(sheet: &Sheet, range: &CellRange) -> HashMap<u32, HashMap<u32, (String, CellValue, bool)>> {
    let mut rows: HashMap<u32, HashMap<u32, (String, CellValue, bool)>> = HashMap::new();
    for cell in &sheet.cells {
        if cell.row >= range.first_row
            && cell.row <= range.last_row
            && cell.column >= range.first_column
            && cell.column <= range.last_column
            && (!matches!(cell.value, CellValue::Empty) || cell.formula.is_some())
        {
            let text = if !cell.text.is_empty() {
                cell.text.clone()
            } else {
                cell_value_display(&cell.value)
            };
            rows.entry(cell.row).or_default().insert(cell.column, (text, cell.value.clone(), cell.formula.is_some()));
        }
    }
    rows
}

fn cell_value_display(v: &CellValue) -> String {
    match v {
        CellValue::Empty => String::new(),
        CellValue::Number(n) => {
            if n.fract() == 0.0 && n.abs() < 1e15 {
                format!("{:.0}", n)
            } else {
                n.to_string()
            }
        }
        CellValue::Text(t) => t.clone(),
        CellValue::Bool(b) => if *b { "TRUE".to_string() } else { "FALSE".to_string() },
        CellValue::Error(e) => e.to_string(),
    }
}

fn detect_header_row(row_map: &HashMap<u32, HashMap<u32, (String, CellValue, bool)>>, range: &CellRange) -> bool {
    if range.last_row <= range.first_row {
        return false;
    }
    let Some(first) = row_map.get(&range.first_row) else { return false };
    let text_in_first = first.values().filter(|(_, v, f)| matches!(v, CellValue::Text(_)) && !*f).count();
    if text_in_first == 0 || text_in_first * 2 < first.len() {
        return false;
    }
    // Check if the next populated row has numbers/formulas or different types (typical header -> data).
    for r in (range.first_row + 1)..=(range.first_row + 10).min(range.last_row) {
        if let Some(row) = row_map.get(&r) {
            let non_text = row.values().filter(|(_, v, f)| !matches!(v, CellValue::Text(_)) || *f).count();
            if non_text > 0 {
                return true;
            }
        }
    }
    // Still treat first row as header when every populated cell in row 1 is unique text.
    let unique: HashSet<&str> = first.values().map(|(t, _, _)| t.as_str()).collect();
    unique.len() == first.len()
}

fn profile_sheet(service: &mut Service, args: &Value) -> Result<Value, ToolError> {
    only_known(args, &["document_id", "sheet", "range", "has_header"])?;
    let id = args.str_arg("document_id")?;
    let open = service.open_document(id)?;
    let (sheet_name, sheet) = sheet_ref(open, args.str_arg("sheet")?)?;
    let range = resolve_range(sheet, args.opt_str("range")?)?;
    let row_map = build_row_map(sheet, &range);

    let has_header = match args.opt_bool("has_header")? {
        Some(v) => v,
        None => detect_header_row(&row_map, &range),
    };
    let data_start = range.first_row + u32::from(has_header);
    let total_rows = (range.last_row - range.first_row + 1) as usize;
    let data_rows = if data_start <= range.last_row {
        (range.last_row - data_start + 1) as usize
    } else {
        0
    };

    let col_count = (range.last_column - range.first_column + 1) as usize;
    struct ColAcc {
        col: u32,
        header: String,
        non_empty: usize,
        numbers: Vec<f64>,
        text_count: usize,
        bool_count: usize,
        error_count: usize,
        formula_count: usize,
        whitespace_anomalies: usize,
        uniques: HashSet<String>,
        samples: Vec<String>,
    }

    let mut cols: Vec<ColAcc> = (range.first_column..=range.last_column)
        .map(|col| {
            let header = if has_header {
                row_map
                    .get(&range.first_row)
                    .and_then(|r| r.get(&col))
                    .map(|(t, _, _)| t.clone())
                    .unwrap_or_else(|| column_name(col))
            } else {
                column_name(col)
            };
            ColAcc {
                col,
                header,
                non_empty: 0,
                numbers: Vec::new(),
                text_count: 0,
                bool_count: 0,
                error_count: 0,
                formula_count: 0,
                whitespace_anomalies: 0,
                uniques: HashSet::new(),
                samples: Vec::new(),
            }
        })
        .collect();

    let mut total_formulas = 0usize;
    let mut total_errors = 0usize;
    let mut seen_rows: HashSet<Vec<String>> = HashSet::new();
    let mut duplicate_rows = 0usize;

    for row_idx in data_start..=range.last_row {
        let row_opt = row_map.get(&row_idx);
        let mut row_key = Vec::with_capacity(col_count);
        let mut row_has_any = false;
        for (i, acc) in cols.iter_mut().enumerate() {
            let col = range.first_column + i as u32;
            if let Some((text, val, is_formula)) = row_opt.and_then(|r| r.get(&col)) {
                row_has_any = true;
                acc.non_empty += 1;
                if *is_formula {
                    acc.formula_count += 1;
                    total_formulas += 1;
                }
                match val {
                    CellValue::Number(n) if n.is_finite() => acc.numbers.push(*n),
                    CellValue::Text(s) => {
                        acc.text_count += 1;
                        if s.starts_with(char::is_whitespace) || s.ends_with(char::is_whitespace) || s.contains("  ") {
                            acc.whitespace_anomalies += 1;
                        }
                    }
                    CellValue::Bool(_) => acc.bool_count += 1,
                    CellValue::Error(_) => {
                        acc.error_count += 1;
                        total_errors += 1;
                    }
                    _ => {}
                }
                if acc.uniques.len() < 50_000 {
                    acc.uniques.insert(text.to_lowercase());
                }
                if acc.samples.len() < 5 && !text.is_empty() && !acc.samples.contains(text) {
                    acc.samples.push(text.chars().take(60).collect());
                }
                row_key.push(text.trim().to_lowercase());
            } else {
                row_key.push(String::new());
            }
        }
        if row_has_any && !seen_rows.insert(row_key) {
            duplicate_rows += 1;
        }
    }

    let columns_json: Vec<Value> = cols
        .into_iter()
        .map(|mut acc| {
            let blank = data_rows.saturating_sub(acc.non_empty);
            let num_count = acc.numbers.len();
            let dominant = if acc.non_empty == 0 {
                "empty"
            } else if acc.error_count == acc.non_empty {
                "error"
            } else if num_count * 10 >= acc.non_empty * 8 {
                "number"
            } else if acc.text_count * 10 >= acc.non_empty * 8 {
                "text"
            } else if acc.bool_count * 10 >= acc.non_empty * 8 {
                "boolean"
            } else {
                "mixed"
            };
            let mut obj = json!({
                "column": column_name(acc.col),
                "header": acc.header,
                "non_empty": acc.non_empty,
                "blank": blank,
                "unique_count": acc.uniques.len(),
                "dominant_type": dominant,
                "types": {
                    "number": num_count,
                    "text": acc.text_count,
                    "boolean": acc.bool_count,
                    "error": acc.error_count,
                },
                "formulas": acc.formula_count,
                "whitespace_anomalies": acc.whitespace_anomalies,
                "samples": acc.samples,
            });
            if !acc.numbers.is_empty() {
                acc.numbers.sort_by(|a, b| a.total_cmp(b));
                let sum: f64 = acc.numbers.iter().sum();
                let min = acc.numbers[0];
                let max = *acc.numbers.last().unwrap();
                let mean = sum / acc.numbers.len() as f64;
                let mid = acc.numbers.len() / 2;
                let median = if acc.numbers.len() % 2 == 1 {
                    acc.numbers[mid]
                } else {
                    (acc.numbers[mid - 1] + acc.numbers[mid]) / 2.0
                };
                obj["stats"] = json!({
                    "min": min,
                    "max": max,
                    "sum": sum,
                    "mean": mean,
                    "median": median,
                });
            }
            obj
        })
        .collect();

    Ok(json!({
        "sheet": sheet_name,
        "range": range_text(&range),
        "total_rows": total_rows,
        "data_rows": data_rows,
        "column_count": col_count,
        "has_header": has_header,
        "formula_count": total_formulas,
        "error_cells_count": total_errors,
        "duplicate_row_count": duplicate_rows,
        "columns": columns_json,
    }))
}

fn find_duplicates(service: &mut Service, args: &Value) -> Result<Value, ToolError> {
    only_known(args, &["document_id", "sheet", "range", "columns", "has_header", "case_sensitive", "trim_whitespace", "sample_limit"])?;
    let id = args.str_arg("document_id")?;
    let open = service.open_document(id)?;
    let (sheet_name, sheet) = sheet_ref(open, args.str_arg("sheet")?)?;
    let range = resolve_range(sheet, args.opt_str("range")?)?;
    let columns = resolve_columns("columns", args.get("columns"), &range)?;
    let has_header = args.opt_bool("has_header")?.unwrap_or(true);
    let case_sensitive = args.opt_bool("case_sensitive")?.unwrap_or(false);
    let trim_ws = args.opt_bool("trim_whitespace")?.unwrap_or(true);
    let sample_limit = args.opt_usize("sample_limit")?.unwrap_or(20).min(200);

    let row_map = build_row_map(sheet, &range);
    let data_start = range.first_row + u32::from(has_header);
    let mut groups: HashMap<Vec<String>, Vec<u32>> = HashMap::new();
    let mut data_rows = 0usize;

    for row_idx in data_start..=range.last_row {
        let row_opt = row_map.get(&row_idx);
        let mut any = false;
        let mut key = Vec::with_capacity(columns.len());
        for &col in &columns {
            if let Some((text, _, _)) = row_opt.and_then(|r| r.get(&col)) {
                if !text.is_empty() {
                    any = true;
                }
                let mut s = if trim_ws { text.trim().to_string() } else { text.clone() };
                if !case_sensitive {
                    s = s.to_lowercase();
                }
                key.push(s);
            } else {
                key.push(String::new());
            }
        }
        if any {
            data_rows += 1;
            groups.entry(key).or_default().push(row_idx + 1); // 1-based Excel row number
        }
    }

    let mut dup_groups: Vec<(Vec<String>, Vec<u32>)> = groups
        .into_iter()
        .filter(|(_, rows)| rows.len() > 1)
        .collect();
    let duplicate_row_count: usize = dup_groups.iter().map(|(_, r)| r.len() - 1).sum();
    let duplicate_groups_count = dup_groups.len();
    dup_groups.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.1[0].cmp(&b.1[0])));

    let sample_groups: Vec<Value> = dup_groups
        .into_iter()
        .take(sample_limit)
        .map(|(key, rows)| {
            let capped_rows: Vec<u32> = rows.iter().take(20).copied().collect();
            json!({
                "key": key,
                "count": rows.len(),
                "rows": capped_rows,
            })
        })
        .collect();

    Ok(json!({
        "sheet": sheet_name,
        "range": range_text(&range),
        "checked_columns": columns.iter().map(|c| column_name(*c)).collect::<Vec<_>>(),
        "has_header": has_header,
        "data_rows": data_rows,
        "duplicate_row_count": duplicate_row_count,
        "duplicate_groups_count": duplicate_groups_count,
        "sample_groups": sample_groups,
    }))
}

fn normalize_phone_vn(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    // Keep digits and leading '+' only.
    let mut digits = String::with_capacity(trimmed.len());
    let mut had_plus = false;
    for (i, ch) in trimmed.chars().enumerate() {
        if i == 0 && ch == '+' {
            had_plus = true;
        } else if ch.is_ascii_digit() {
            digits.push(ch);
        }
    }
    if digits.is_empty() {
        return trimmed.to_string();
    }
    // Convert +84xxxxxxxxx or 84xxxxxxxxx (11 digits starting with 84) to 0xxxxxxxxx.
    if (had_plus && digits.starts_with("84") && digits.len() >= 10)
        || (!had_plus && digits.starts_with("84") && digits.len() == 11)
    {
        format!("0{}", &digits[2..])
    } else if digits.len() == 9 && !digits.starts_with('0') {
        // Common Excel stripped-leading-zero Vietnamese mobile (e.g. 912345678 -> 0912345678).
        format!("0{digits}")
    } else {
        digits
    }
}

fn normalize_date_iso(raw: &str) -> Option<String> {
    let s = raw.trim();
    let sep = if s.contains('/') {
        '/'
    } else if s.contains('-') {
        '-'
    } else if s.contains('.') {
        '.'
    } else {
        return None;
    };
    let parts: Vec<&str> = s.split(sep).collect();
    if parts.len() != 3 || !parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    let (y, m, d) = if parts[0].len() == 4 {
        (parts[0].parse::<u32>().ok()?, parts[1].parse::<u32>().ok()?, parts[2].parse::<u32>().ok()?)
    } else if parts[2].len() == 4 {
        // Vietnamese / international DD/MM/YYYY
        (parts[2].parse::<u32>().ok()?, parts[1].parse::<u32>().ok()?, parts[0].parse::<u32>().ok()?)
    } else {
        return None;
    };
    if (1900..=2200).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d) {
        Some(format!("{y:04}-{m:02}-{d:02}"))
    } else {
        None
    }
}

fn clean_number_string(raw: &str) -> Option<f64> {
    let mut s = raw
        .trim()
        .replace(['₫', '$', '€', '¥', '£', ' '], "")
        .replace("VND", "")
        .replace("vnd", "")
        .replace("đ", "")
        .replace("Đ", "");
    if s.is_empty() {
        return None;
    }
    // Handle Vietnamese thousands dots (e.g. 1.250.000 or 1.250.000,50) vs US commas (1,250,000.50).
    let dot_count = s.matches('.').count();
    let comma_count = s.matches(',').count();
    if dot_count > 1 && comma_count <= 1 {
        s = s.replace('.', "").replace(',', ".");
    } else if comma_count > 1 && dot_count <= 1 {
        s = s.replace(',', "");
    } else if dot_count == 1 && comma_count == 1 {
        if s.rfind(',') > s.rfind('.') {
            s = s.replace('.', "").replace(',', ".");
        } else {
            s = s.replace(',', "");
        }
    } else if comma_count == 1 && dot_count == 0 {
        let after = s.rsplit_once(',').map_or(0, |(_, r)| r.len());
        if after == 3 {
            s = s.replace(',', "");
        } else {
            s = s.replace(',', ".");
        }
    } else if dot_count == 1 && comma_count == 0 {
        let after = s.rsplit_once('.').map_or(0, |(_, r)| r.len());
        if after == 3 && s.len() >= 5 {
            // Ambiguous 1.000 — keep float parse unless clearly integer with leading >=1 digits; standard f64 handles decimals.
        }
    }
    s.parse::<f64>().ok().filter(|n| n.is_finite())
}

fn to_title_case_unicode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut start_of_word = true;
    for ch in s.chars() {
        if ch.is_whitespace() || matches!(ch, '-' | '/' | '(' | '[') {
            start_of_word = true;
            out.push(ch);
        } else if start_of_word {
            for up in ch.to_uppercase() {
                out.push(up);
            }
            start_of_word = false;
        } else {
            for lo in ch.to_lowercase() {
                out.push(lo);
            }
        }
    }
    out
}

fn normalize_range(service: &mut Service, args: &Value) -> Result<Value, ToolError> {
    only_known(args, &["document_id", "sheet", "range", "columns", "operations", "has_header", "include_formulas"])?;
    let id = args.str_arg("document_id")?;
    let ops_val = args
        .get("operations")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
        .ok_or_else(|| ToolError::invalid("operations must be a non-empty array of operation names"))?;
    let mut ops = Vec::with_capacity(ops_val.len());
    for v in ops_val {
        let s = v.as_str().ok_or_else(|| ToolError::invalid("each operation must be a string"))?;
        if !matches!(
            s,
            "trim"
                | "collapse_spaces"
                | "upper"
                | "lower"
                | "title_case"
                | "phone_vn"
                | "preserve_leading_zeros"
                | "date_iso"
                | "number_clean"
                | "unicode_clean"
        ) {
            return Err(ToolError::invalid(format!("unknown normalize operation `{s}`")));
        }
        ops.push(s.to_string());
    }
    let has_header = args.opt_bool("has_header")?.unwrap_or(true);
    let include_formulas = args.opt_bool("include_formulas")?.unwrap_or(false);

    let open = service.open_document(id)?;
    let (sheet_slide, sheet_name) = sheet_id(open, args.str_arg("sheet")?)?;
    let (_, sheet) = sheet_ref(open, &sheet_name)?;
    let range = resolve_range(sheet, args.opt_str("range")?)?;
    let columns = resolve_columns("columns", args.get("columns"), &range)?;
    let col_set: HashSet<u32> = columns.iter().copied().collect();
    let data_start = range.first_row + u32::from(has_header);

    let force_text_format = ops.iter().any(|o| o == "phone_vn" || o == "preserve_leading_zeros");
    let mut edits: Vec<CellEdit> = Vec::new();
    let mut text_format_ranges: Vec<CellRange> = Vec::new();
    let mut skipped_formulas = 0usize;
    let mut samples: Vec<Value> = Vec::new();

    for cell in &sheet.cells {
        if cell.row < data_start
            || cell.row > range.last_row
            || !col_set.contains(&cell.column)
            || (matches!(cell.value, CellValue::Empty) && cell.formula.is_none())
        {
            continue;
        }
        if cell.formula.is_some() && !include_formulas {
            skipped_formulas += 1;
            continue;
        }
        let orig_display = if !cell.text.is_empty() {
            cell.text.clone()
        } else {
            cell_value_display(&cell.value)
        };
        let mut current_str = orig_display.clone();
        let mut parsed_num: Option<f64> = None;
        let mut forced_text = false;

        for op in &ops {
            match op.as_str() {
                "unicode_clean" => {
                    current_str = current_str
                        .chars()
                        .filter(|&c| !matches!(c, '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}' | '\u{00A0}') && (!c.is_control() || c == '\n' || c == '\t'))
                        .collect();
                }
                "trim" => {
                    current_str = current_str.trim().to_string();
                }
                "collapse_spaces" => {
                    current_str = current_str.split_whitespace().collect::<Vec<_>>().join(" ");
                }
                "upper" => {
                    current_str = current_str.to_uppercase();
                }
                "lower" => {
                    current_str = current_str.to_lowercase();
                }
                "title_case" => {
                    current_str = to_title_case_unicode(&current_str);
                }
                "phone_vn" => {
                    current_str = normalize_phone_vn(&current_str);
                    forced_text = true;
                }
                "preserve_leading_zeros" => {
                    forced_text = true;
                }
                "date_iso" => {
                    if let Some(iso) = normalize_date_iso(&current_str) {
                        current_str = iso;
                        forced_text = true;
                    }
                }
                "number_clean" => {
                    if let Some(n) = clean_number_string(&current_str) {
                        parsed_num = Some(n);
                    }
                }
                _ => {}
            }
        }

        let new_value = if let Some(n) = parsed_num {
            CellValue::Number(n)
        } else if forced_text || matches!(cell.value, CellValue::Text(_)) {
            CellValue::Text(current_str.clone())
        } else if current_str != orig_display {
            CellValue::Text(current_str.clone())
        } else {
            cell.value.clone()
        };

        let changed = new_value != cell.value || (forced_text && !matches!(cell.value, CellValue::Text(_)));
        if changed {
            if samples.len() < 15 {
                samples.push(json!({
                    "cell": format!("{}{}", column_name(cell.column), cell.row + 1),
                    "before": orig_display,
                    "after": cell_value_display(&new_value),
                }));
            }
            edits.push(CellEdit {
                row: cell.row,
                column: cell.column,
                input: CellInput::Value(new_value),
            });
        }
    }

    if force_text_format && data_start <= range.last_row {
        for &col in &columns {
            text_format_ranges.push(CellRange {
                first_row: data_start,
                last_row: range.last_row,
                first_column: col,
                last_column: col,
            });
        }
    }

    let modified = edits.len();
    let mut commands = Vec::new();
    if !text_format_ranges.is_empty() {
        commands.push(SheetCommand::SetFormat {
            sheet: sheet_slide,
            ranges: text_format_ranges,
            change: StyleChange::NumberFormat("@".to_string()),
        });
    }
    if !edits.is_empty() {
        commands.push(SheetCommand::SetCells { sheet: sheet_slide, edits });
    }
    if commands.is_empty() {
        let open = service.open_document(id)?;
        return Ok(edited(
            id,
            open,
            json!({
                "sheet": sheet_name,
                "range": range_text(&range),
                "modified_cells": 0,
                "skipped_formulas": skipped_formulas,
                "operations": ops,
                "sample_changes": [],
            }),
            Vec::new(),
        ));
    }

    sheet_edit(
        service,
        id,
        commands,
        json!({
            "sheet": sheet_name,
            "range": range_text(&range),
            "modified_cells": modified,
            "skipped_formulas": skipped_formulas,
            "operations": ops,
            "sample_changes": samples,
        }),
    )
}

fn compare_ranges(service: &mut Service, args: &Value) -> Result<Value, ToolError> {
    only_known(
        args,
        &[
            "document_id",
            "sheet_a",
            "range_a",
            "sheet_b",
            "range_b",
            "key_columns_a",
            "key_columns_b",
            "compare_columns_a",
            "compare_columns_b",
            "has_header",
            "sample_limit",
        ],
    )?;
    let id = args.str_arg("document_id")?;
    let has_header = args.opt_bool("has_header")?.unwrap_or(true);
    let sample_limit = args.opt_usize("sample_limit")?.unwrap_or(25).min(200);

    let open = service.open_document(id)?;
    let (name_a, sheet_a) = sheet_ref(open, args.str_arg("sheet_a")?)?;
    let (name_b, sheet_b) = sheet_ref(open, args.str_arg("sheet_b")?)?;
    let range_a = resolve_range(sheet_a, args.opt_str("range_a")?)?;
    let range_b = resolve_range(sheet_b, args.opt_str("range_b")?)?;

    let keys_a = resolve_columns("key_columns_a", args.get("key_columns_a"), &range_a)?;
    let keys_b = if args.get("key_columns_b").is_some() {
        resolve_columns("key_columns_b", args.get("key_columns_b"), &range_b)?
    } else {
        keys_a.clone()
    };
    if keys_a.len() != keys_b.len() {
        return Err(ToolError::invalid("key_columns_a and key_columns_b must have the same length"));
    }

    let cmp_a = match args.get("compare_columns_a") {
        Some(v) if !v.is_null() => resolve_columns("compare_columns_a", Some(v), &range_a)?,
        _ => Vec::new(),
    };
    let cmp_b = match args.get("compare_columns_b") {
        Some(v) if !v.is_null() => resolve_columns("compare_columns_b", Some(v), &range_b)?,
        _ => cmp_a.clone(),
    };
    if cmp_a.len() != cmp_b.len() {
        return Err(ToolError::invalid("compare_columns_a and compare_columns_b must have the same length"));
    }

    let map_a = build_row_map(sheet_a, &range_a);
    let map_b = build_row_map(sheet_b, &range_b);

    let extract = |map: &HashMap<u32, HashMap<u32, (String, CellValue, bool)>>, range: &CellRange, kcols: &[u32], ccols: &[u32]| {
        let start = range.first_row + u32::from(has_header);
        let mut out: HashMap<Vec<String>, (u32, Vec<String>)> = HashMap::new();
        let mut count = 0usize;
        for r in start..=range.last_row {
            let row_opt = map.get(&r);
            let mut key = Vec::with_capacity(kcols.len());
            let mut any = false;
            for &c in kcols {
                let s = row_opt.and_then(|m| m.get(&c)).map(|(t, _, _)| t.trim().to_lowercase()).unwrap_or_default();
                if !s.is_empty() {
                    any = true;
                }
                key.push(s);
            }
            if !any {
                continue;
            }
            count += 1;
            let vals: Vec<String> = ccols
                .iter()
                .map(|c| row_opt.and_then(|m| m.get(c)).map(|(t, _, _)| t.trim().to_string()).unwrap_or_default())
                .collect();
            out.entry(key).or_insert((r + 1, vals));
        }
        (count, out)
    };

    let (rows_a, idx_a) = extract(&map_a, &range_a, &keys_a, &cmp_a);
    let (rows_b, idx_b) = extract(&map_b, &range_b, &keys_b, &cmp_b);

    let mut only_in_a = Vec::new();
    let mut only_in_a_count = 0usize;
    let mut only_in_b = Vec::new();
    let mut only_in_b_count = 0usize;
    let mut matched_keys = 0usize;
    let mut mismatches = Vec::new();
    let mut mismatch_count = 0usize;

    for (k, (row_a, vals_a)) in &idx_a {
        match idx_b.get(k) {
            None => {
                only_in_a_count += 1;
                if only_in_a.len() < sample_limit {
                    only_in_a.push(json!({ "row_a": row_a, "key": k }));
                }
            }
            Some((row_b, vals_b)) => {
                matched_keys += 1;
                if !cmp_a.is_empty() && vals_a != vals_b {
                    mismatch_count += 1;
                    if mismatches.len() < sample_limit {
                        mismatches.push(json!({
                            "key": k,
                            "row_a": row_a,
                            "row_b": row_b,
                            "values_a": vals_a,
                            "values_b": vals_b,
                        }));
                    }
                }
            }
        }
    }
    for (k, (row_b, _)) in &idx_b {
        if !idx_a.contains_key(k) {
            only_in_b_count += 1;
            if only_in_b.len() < sample_limit {
                only_in_b.push(json!({ "row_b": row_b, "key": k }));
            }
        }
    }

    Ok(json!({
        "sheet_a": name_a,
        "range_a": range_text(&range_a),
        "sheet_b": name_b,
        "range_b": range_text(&range_b),
        "rows_a": rows_a,
        "rows_b": rows_b,
        "matched_keys": matched_keys,
        "only_in_a_count": only_in_a_count,
        "only_in_b_count": only_in_b_count,
        "mismatch_count": mismatch_count,
        "samples": {
            "only_in_a": only_in_a,
            "only_in_b": only_in_b,
            "mismatches": mismatches,
        },
    }))
}

fn summarize_group(service: &mut Service, args: &Value) -> Result<Value, ToolError> {
    only_known(args, &["document_id", "sheet", "range", "group_by", "value_columns", "has_header", "sort_by", "limit"])?;
    let id = args.str_arg("document_id")?;
    let has_header = args.opt_bool("has_header")?.unwrap_or(true);
    let limit = args.opt_usize("limit")?.unwrap_or(100).min(1000);
    let sort_by = args.opt_str("sort_by")?.unwrap_or("count_desc");

    let open = service.open_document(id)?;
    let (sheet_name, sheet) = sheet_ref(open, args.str_arg("sheet")?)?;
    let range = resolve_range(sheet, args.opt_str("range")?)?;
    let group_col = column_arg("group_by", args.get("group_by").unwrap_or(&Value::Null))?;
    if group_col < range.first_column || group_col > range.last_column {
        return Err(ToolError::new("out_of_range", "group_by column is outside range"));
    }
    let val_cols = match args.get("value_columns") {
        Some(v) if !v.is_null() => resolve_columns("value_columns", Some(v), &range)?,
        _ => Vec::new(),
    };

    let row_map = build_row_map(sheet, &range);
    let data_start = range.first_row + u32::from(has_header);

    #[derive(Default)]
    struct StatAcc {
        count: usize,
        sum: f64,
        min: f64,
        max: f64,
    }
    struct GroupAcc {
        display_key: String,
        row_count: usize,
        metrics: Vec<StatAcc>,
    }

    let mut groups: HashMap<String, GroupAcc> = HashMap::new();
    let mut total_rows = 0usize;

    for r in data_start..=range.last_row {
        let Some(row) = row_map.get(&r) else { continue };
        let key_display = row.get(&group_col).map(|(t, _, _)| t.trim().to_string()).unwrap_or_default();
        if key_display.is_empty() && row.is_empty() {
            continue;
        }
        total_rows += 1;
        let norm_key = key_display.to_lowercase();
        let entry = groups.entry(norm_key).or_insert_with(|| GroupAcc {
            display_key: if key_display.is_empty() { "(blank)".to_string() } else { key_display },
            row_count: 0,
            metrics: val_cols
                .iter()
                .map(|_| StatAcc { count: 0, sum: 0.0, min: f64::INFINITY, max: f64::NEG_INFINITY })
                .collect(),
        });
        entry.row_count += 1;
        for (i, &vc) in val_cols.iter().enumerate() {
            if let Some((_, CellValue::Number(n), _)) = row.get(&vc)
                && n.is_finite()
            {
                let m = &mut entry.metrics[i];
                m.count += 1;
                m.sum += *n;
                if *n < m.min { m.min = *n; }
                if *n > m.max { m.max = *n; }
            }
        }
    }

    let total_groups = groups.len();
    let mut list: Vec<GroupAcc> = groups.into_values().collect();
    match sort_by {
        "group" => list.sort_by(|a, b| a.display_key.to_lowercase().cmp(&b.display_key.to_lowercase())),
        "sum_desc" if !val_cols.is_empty() => list.sort_by(|a, b| b.metrics[0].sum.total_cmp(&a.metrics[0].sum)),
        _ => list.sort_by(|a, b| b.row_count.cmp(&a.row_count).then_with(|| a.display_key.cmp(&b.display_key))),
    }

    let val_labels: Vec<String> = val_cols
        .iter()
        .map(|&c| {
            if has_header {
                row_map
                    .get(&range.first_row)
                    .and_then(|r| r.get(&c))
                    .map(|(t, _, _)| format!("{} ({})", column_name(c), t))
                    .unwrap_or_else(|| column_name(c))
            } else {
                column_name(c)
            }
        })
        .collect();

    let groups_json: Vec<Value> = list
        .into_iter()
        .take(limit)
        .map(|g| {
            let mut metrics_map = Map::new();
            for (label, m) in val_labels.iter().zip(g.metrics.iter()) {
                if m.count > 0 {
                    metrics_map.insert(
                        label.clone(),
                        json!({
                            "count": m.count,
                            "sum": m.sum,
                            "mean": m.sum / m.count as f64,
                            "min": m.min,
                            "max": m.max,
                        }),
                    );
                } else {
                    metrics_map.insert(label.clone(), json!({ "count": 0 }));
                }
            }
            json!({
                "group": g.display_key,
                "count": g.row_count,
                "metrics": metrics_map,
            })
        })
        .collect();

    Ok(json!({
        "sheet": sheet_name,
        "range": range_text(&range),
        "group_by": column_name(group_col),
        "total_rows": total_rows,
        "total_groups": total_groups,
        "groups": groups_json,
    }))
}

fn fill_formula_column(service: &mut Service, args: &Value) -> Result<Value, ToolError> {
    only_known(args, &["document_id", "sheet", "column", "from_row", "to_row", "formula_template"])?;
    let id = args.str_arg("document_id")?;
    let col = column_arg("column", args.get("column").unwrap_or(&Value::Null))?;
    let from_row = args.usize_arg("from_row")? as u32;
    let to_row = args.usize_arg("to_row")? as u32;
    if from_row == 0 || to_row < from_row {
        return Err(ToolError::invalid("from_row must be >= 1 and <= to_row"));
    }
    let count = (to_row - from_row + 1) as usize;
    if count > 200_000 {
        return Err(ToolError::new("out_of_range", "more than 200,000 rows in one fill_formula_column call"));
    }
    let template = args.str_arg("formula_template")?.trim();
    if !template.starts_with('=') || template.len() < 2 {
        return Err(ToolError::invalid("formula_template must start with '='"));
    }
    let open = service.open_document(id)?;
    let (sheet_slide, sheet_name) = sheet_id(open, args.str_arg("sheet")?)?;

    let mut edits = Vec::with_capacity(count);
    let mut first_formula = String::new();
    let mut last_formula = String::new();

    for row1 in from_row..=to_row {
        let f_str = template.replace("{row}", &row1.to_string());
        if row1 == from_row {
            first_formula = f_str.clone();
        }
        if row1 == to_row {
            last_formula = f_str.clone();
        }
        let body = f_str.strip_prefix('=').unwrap_or(&f_str).to_string();
        edits.push(CellEdit {
            row: row1 - 1,
            column: col,
            input: CellInput::Formula(body),
        });
    }

    let range_str = format!("{}{}:{}{}", column_name(col), from_row, column_name(col), to_row);
    let result = sheet_edit(
        service,
        id,
        vec![SheetCommand::SetCells { sheet: sheet_slide, edits }],
        json!({
            "sheet": sheet_name,
            "range": range_str,
            "filled_rows": count,
            "first_formula": first_formula,
            "last_formula": last_formula,
        }),
    )?;

    // Verify calculated results via GearEngine after recalculation (`AI.md` §14).
    let open = service.open_document(id)?;
    let (_, sheet) = sheet_ref(open, &sheet_name)?;
    let mut error_count = 0usize;
    let mut sample_results: Vec<Value> = Vec::new();
    let mut sample_rows: BTreeMap<u32, String> = BTreeMap::new();
    for cell in &sheet.cells {
        if cell.column == col && cell.row >= from_row - 1 && cell.row <= to_row - 1 {
            if matches!(cell.value, CellValue::Error(_)) {
                error_count += 1;
            }
            if sample_rows.len() < 5 {
                sample_rows.insert(cell.row + 1, cell_value_display(&cell.value));
            }
        }
    }
    for (r, v) in sample_rows {
        sample_results.push(json!({ "cell": format!("{}{r}", column_name(col)), "value": v }));
    }

    let mut final_res = result;
    if let Some(obj) = final_res.as_object_mut() {
        obj.insert("error_count".to_string(), json!(error_count));
        obj.insert("sample_results".to_string(), json!(sample_results));
    }
    Ok(final_res)
}

fn batch_set_cells(service: &mut Service, args: &Value) -> Result<Value, ToolError> {
    only_known(args, &["document_id", "sheet", "edits", "expected_revision"])?;
    let id = args.str_arg("document_id")?;
    let sheet_arg = args.str_arg("sheet")?;
    let items = args
        .get("edits")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
        .ok_or_else(|| ToolError::invalid("edits must be a non-empty array of { cell, value }"))?;

    let mut cell_edits = Vec::with_capacity(items.len());
    let mut touched_rows: HashSet<u32> = HashSet::new();
    let (mut min_r, mut max_r, mut min_c, mut max_c) = (u32::MAX, 0u32, u32::MAX, 0u32);

    for item in items {
        let Some(obj) = item.as_object() else {
            return Err(ToolError::invalid("each item in edits must be an object { cell, value }"));
        };
        let addr = obj
            .get("cell")
            .or_else(|| obj.get("range"))
            .or_else(|| obj.get("address"))
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::invalid("each edit requires a `cell` A1 address"))?;
        let r = parse_range(addr)?;
        let val = obj.get("value").unwrap_or(&Value::Null);
        let input = input_of(val)?;
        for row in r.first_row..=r.last_row {
            for col in r.first_column..=r.last_column {
                if cell_edits.len() >= 100_000 {
                    return Err(ToolError::new("out_of_range", "more than 100000 cells in one batch_set_cells call"));
                }
                min_r = min_r.min(row);
                max_r = max_r.max(row);
                min_c = min_c.min(col);
                max_c = max_c.max(col);
                touched_rows.insert(row);
                cell_edits.push(CellEdit { row, column: col, input: input.clone() });
            }
        }
    }

    let open = service.open_document(id)?;
    let (sheet_slide, sheet_name) = sheet_id(open, sheet_arg)?;
    let affected_cells = cell_edits.len();
    let affected_rows = touched_rows.len();
    let affected_range = if min_r <= max_r && min_c <= max_c {
        range_text(&CellRange {
            first_row: min_r,
            first_column: min_c,
            last_row: max_r,
            last_column: max_c,
        })
    } else {
        String::new()
    };

    sheet_edit(
        service,
        id,
        vec![SheetCommand::SetCells { sheet: sheet_slide, edits: cell_edits }],
        json!({
            "sheet": sheet_name,
            "range": affected_range,
            "cells": affected_cells,
            "modified_cells": affected_cells,
            "rows": affected_rows,
        }),
    )
}

// ---------------------------------------------------------------------------
// Native Bulk Spreadsheet Range Engine (P2 & P3):
// xlsx_copy_range, xlsx_move_range, xlsx_convert_range_type, xlsx_replace_values
// ---------------------------------------------------------------------------

/// Parses a column-only specifier like `"E"`, `"E:E"`, `"$E:$E"`, or `"E:G"`, returning `(first_col, last_col)` (0-based).
fn parse_column_only_spec(spec: &str) -> Option<(u32, u32)> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parse_one = |part: &str| -> Option<u32> {
        let clean = part.trim().trim_start_matches('$');
        if clean.is_empty() || !clean.bytes().all(|b| b.is_ascii_alphabetic()) {
            return None;
        }
        let mut col: u32 = 0;
        for b in clean.bytes() {
            let v = (b.to_ascii_uppercase() - b'A') as u32 + 1;
            col = col.checked_mul(26)?.checked_add(v)?;
        }
        if col == 0 || col > 16_384 {
            return None;
        }
        Some(col - 1)
    };
    if let Some((a, b)) = trimmed.split_once(':') {
        let ca = parse_one(a)?;
        let cb = parse_one(b)?;
        Some((ca.min(cb), ca.max(cb)))
    } else {
        let c = parse_one(trimmed)?;
        Some((c, c))
    }
}

/// Range Resolution Engine: resolves either an explicit A1 range (`E2:E500`) or a whole-column spec
/// (`E`, `E:E`, `E:G`) into concrete bounded coordinates over the sheet's actual used rows (never
/// iterating 1,048,576 empty rows!). Returns `(resolved_range, was_column_only)`.
fn resolve_bulk_source_range(
    sheet: &Sheet,
    spec: &str,
    include_header: Option<bool>,
) -> Result<(CellRange, bool), ToolError> {
    if let Some((c0, c1)) = parse_column_only_spec(spec) {
        let used = sheet_used_range(sheet)
            .ok_or_else(|| ToolError::new("out_of_range", "the source sheet is empty"))?;
        // Find actual populated row span within the requested column(s), falling back to sheet used rows.
        let mut min_r = u32::MAX;
        let mut max_r = 0u32;
        let mut any_in_col = false;
        for cell in &sheet.cells {
            if cell.column >= c0
                && cell.column <= c1
                && (!matches!(cell.value, CellValue::Empty) || cell.formula.is_some())
            {
                min_r = min_r.min(cell.row);
                max_r = max_r.max(cell.row);
                any_in_col = true;
            }
        }
        let (first_r, last_r) = if any_in_col {
            (min_r, max_r)
        } else {
            (used.first_row, used.last_row)
        };
        let row_map = build_row_map(sheet, &used);
        let has_header = detect_header_row(&row_map, &used);
        let keep_header = include_header.unwrap_or(false);
        let start_row = if has_header && !keep_header && first_r == used.first_row && last_r > first_r {
            first_r + 1
        } else {
            first_r
        };
        return Ok((
            CellRange {
                first_row: start_row,
                first_column: c0,
                last_row: last_r.max(start_row),
                last_column: c1,
            },
            true,
        ));
    }
    Ok((parse_range(spec)?, false))
}

/// Resolves target range from a column letter (`"H"`), single anchor cell (`"H2"`), or full range (`"H2:H500"`).
fn resolve_bulk_target_range(
    src_range: &CellRange,
    target_spec: &str,
) -> Result<CellRange, ToolError> {
    let src_rows = src_range.last_row - src_range.first_row;
    let src_cols = src_range.last_column - src_range.first_column;
    if let Some((tc0, tc1)) = parse_column_only_spec(target_spec) {
        let cols = if tc1 > tc0 { tc1 - tc0 } else { src_cols };
        return Ok(CellRange {
            first_row: src_range.first_row,
            first_column: tc0,
            last_row: src_range.first_row + src_rows,
            last_column: tc0 + cols,
        });
    }
    let parsed = parse_range(target_spec)?;
    // If user gave a single anchor cell like "H2", expand to exact source dimensions!
    if parsed.first_row == parsed.last_row && parsed.first_column == parsed.last_column {
        Ok(CellRange {
            first_row: parsed.first_row,
            first_column: parsed.first_column,
            last_row: parsed.first_row + src_rows,
            last_column: parsed.first_column + src_cols,
        })
    } else {
        Ok(parsed)
    }
}

/// Converts any stored cell value into an exact, scientific-notation-free Vietnamese-safe string
/// preserving leading zeros (for Text cells), exact integer digits up to 15 digits (CCCD/CMND/BHYT/SĐT),
/// and masked strings (e.g. `034098***123`) verbatim!
fn exact_text_from_cell(val: &CellValue, cached_text: &str) -> String {
    match val {
        CellValue::Empty => String::new(),
        CellValue::Text(s) => s.clone(),
        CellValue::Number(n) => {
            if n.is_finite() && n.fract() == 0.0 && n.abs() < 1e16 {
                format!("{:.0}", n)
            } else if !cached_text.is_empty() && !cached_text.contains('E') && !cached_text.contains('e') {
                cached_text.to_string()
            } else {
                format!("{n}")
            }
        }
        CellValue::Bool(b) => if *b { "TRUE".to_string() } else { "FALSE".to_string() },
        CellValue::Error(e) => e.to_string(),
    }
}

fn cell_style_of(sheet: &Sheet, style_idx: u32) -> Option<CellStyle> {
    sheet.styles.get(style_idx as usize).cloned()
}

fn copy_or_move_range(service: &mut Service, args: &Value, clear_source: bool) -> Result<Value, ToolError> {
    let started = Instant::now();
    only_known(
        args,
        &[
            "document_id",
            "sheet",
            "source_range",
            "target_range",
            "target_sheet",
            "mode",
            "overwrite",
            "skip_empty",
            "include_header",
            "preserve_target_formatting",
            "convert_to_text",
            "expected_revision",
        ],
    )?;
    let id = args.str_arg("document_id")?;
    let src_sheet_arg = args.str_arg("sheet")?;
    let tgt_sheet_arg = args.opt_str("target_sheet")?.unwrap_or(src_sheet_arg);
    let src_spec = args.str_arg("source_range")?;
    let tgt_spec = args.str_arg("target_range")?;
    let mode = args.opt_str("mode")?.unwrap_or("all");
    let overwrite = args.opt_str("overwrite")?.unwrap_or("replace");
    let skip_empty = args.opt_bool("skip_empty")?.unwrap_or(false);
    let include_header = args.opt_bool("include_header")?;
    let preserve_target_fmt = args.opt_bool("preserve_target_formatting")?.unwrap_or(false);
    let convert_to_text = args.opt_bool("convert_to_text")?.unwrap_or(false);

    if !matches!(mode, "all" | "values" | "formulas" | "formatting") {
        return Err(ToolError::invalid(format!("invalid mode `{mode}`: expected all|values|formulas|formatting")));
    }
    if !matches!(overwrite, "replace" | "skip_non_empty") {
        return Err(ToolError::invalid(format!("invalid overwrite `{overwrite}`: expected replace|skip_non_empty")));
    }

    let open = service.open_document(id)?;
    let (src_slide, src_sheet_name) = sheet_id(open, src_sheet_arg)?;
    let (tgt_slide, tgt_sheet_name) = sheet_id(open, tgt_sheet_arg)?;

    let (_, src_sheet) = sheet_ref(open, &src_sheet_name)?;
    let (mut src_range, col_only) = resolve_bulk_source_range(src_sheet, src_spec, include_header)?;
    let mut tgt_range = resolve_bulk_target_range(&src_range, tgt_spec)?;

    // When replacing an entire column (`"E"` -> `"H"`) with `overwrite == "replace"` and `!skip_empty`,
    // extend `last_row` to also cover any trailing stale rows populated in the target column so replacing
    // column H with column E never leaves behind orphan values in rows where E is empty!
    if col_only && !skip_empty && overwrite == "replace" {
        let (_, tgt_sheet_for_bounds) = sheet_ref(open, &tgt_sheet_name)?;
        let mut tgt_max_r = tgt_range.last_row;
        for c in &tgt_sheet_for_bounds.cells {
            if c.column >= tgt_range.first_column
                && c.column <= tgt_range.last_column
                && c.row >= tgt_range.first_row
                && (!matches!(c.value, CellValue::Empty) || c.formula.is_some())
            {
                tgt_max_r = tgt_max_r.max(c.row);
            }
        }
        if tgt_max_r > tgt_range.last_row {
            let extra = tgt_max_r - tgt_range.last_row;
            tgt_range.last_row = tgt_max_r;
            src_range.last_row += extra;
        }
    }

    let rows = (src_range.last_row - src_range.first_row + 1)
        .min(tgt_range.last_row - tgt_range.first_row + 1);
    let cols = (src_range.last_column - src_range.first_column + 1)
        .min(tgt_range.last_column - tgt_range.first_column + 1);
    let effective_src = CellRange {
        first_row: src_range.first_row,
        first_column: src_range.first_column,
        last_row: src_range.first_row + rows - 1,
        last_column: src_range.first_column + cols - 1,
    };
    let effective_tgt = CellRange {
        first_row: tgt_range.first_row,
        first_column: tgt_range.first_column,
        last_row: tgt_range.first_row + rows - 1,
        last_column: tgt_range.first_column + cols - 1,
    };

    // Index sparse source cells in O(S) without touching empty grid cells!
    let mut src_map: HashMap<(u32, u32), (CellValue, String, Option<String>, Option<CellStyle>)> =
        HashMap::new();
    for cell in &src_sheet.cells {
        if cell.row >= effective_src.first_row
            && cell.row <= effective_src.last_row
            && cell.column >= effective_src.first_column
            && cell.column <= effective_src.last_column
        {
            let st = cell_style_of(src_sheet, cell.style);
            src_map.insert(
                (cell.row, cell.column),
                (cell.value.clone(), cell.text.clone(), cell.formula.clone(), st),
            );
        }
    }

    // Index sparse target cells in O(T) so we know existing values/styles and compute exact `modified_cells`!
    let (_, tgt_sheet) = sheet_ref(open, &tgt_sheet_name)?;
    let mut tgt_map: HashMap<(u32, u32), (CellValue, Option<String>, Option<CellStyle>)> = HashMap::new();
    for cell in &tgt_sheet.cells {
        if cell.row >= effective_tgt.first_row
            && cell.row <= effective_tgt.last_row
            && cell.column >= effective_tgt.first_column
            && cell.column <= effective_tgt.last_column
        {
            tgt_map.insert(
                (cell.row, cell.column),
                (cell.value.clone(), cell.formula.clone(), cell_style_of(tgt_sheet, cell.style)),
            );
        }
    }

    let drow = effective_tgt.first_row as i64 - effective_src.first_row as i64;
    let dcol = effective_tgt.first_column as i64 - effective_src.first_column as i64;

    // Collect only active sparse coordinates (source populated OR target populated when clearing empties).
    let mut active_offsets: BTreeMap<(u32, u32), ()> = BTreeMap::new();
    for &(sr, sc) in src_map.keys() {
        active_offsets.insert((sr - effective_src.first_row, sc - effective_src.first_column), ());
    }
    if !skip_empty && overwrite == "replace" {
        for &(tr, tc) in tgt_map.keys() {
            active_offsets.insert((tr - effective_tgt.first_row, tc - effective_tgt.first_column), ());
        }
    }

    let mut paste_cells: Vec<PutCell> = Vec::with_capacity(active_offsets.len());
    let mut clear_src_edits: Vec<CellEdit> = Vec::new();
    let mut processed_cells = 0usize;
    let mut modified_cells = 0usize;
    let mut skipped_cells = 0usize;
    let failed_cells = 0usize;

    for (dr, dc) in active_offsets.keys().copied() {
        let sr = effective_src.first_row + dr;
        let sc = effective_src.first_column + dc;
        let tr = effective_tgt.first_row + dr;
        let tc = effective_tgt.first_column + dc;
        processed_cells += 1;

        let src_entry = src_map.get(&(sr, sc));
        let src_is_empty = src_entry.is_none_or(|(v, _, f, _)| matches!(v, CellValue::Empty) && f.is_none());
        if skip_empty && src_is_empty {
            skipped_cells += 1;
            continue;
        }

        let tgt_entry = tgt_map.get(&(tr, tc));
        let tgt_has_content = tgt_entry.is_some_and(|(v, f, _)| !matches!(v, CellValue::Empty) || f.is_some());
        if overwrite == "skip_non_empty" && tgt_has_content {
            skipped_cells += 1;
            continue;
        }

        // Compute target input
        let input: CellInput = match mode {
            "formatting" => {
                // Keep target value/formula untouched, update style only.
                if let Some((tv, tf, _)) = tgt_entry {
                    if let Some(f) = tf {
                        CellInput::Formula(f.clone())
                    } else if matches!(tv, CellValue::Empty) {
                        CellInput::Clear
                    } else {
                        CellInput::Value(tv.clone())
                    }
                } else {
                    CellInput::Clear
                }
            }
            "values" => {
                if let Some((sv, stext, _, _)) = src_entry {
                    if matches!(sv, CellValue::Empty) {
                        CellInput::Clear
                    } else if convert_to_text {
                        CellInput::Value(CellValue::Text(exact_text_from_cell(sv, stext)))
                    } else {
                        CellInput::Value(sv.clone())
                    }
                } else {
                    CellInput::Clear
                }
            }
            "formulas" => {
                if let Some((sv, stext, sf, _)) = src_entry {
                    if let Some(formula) = sf {
                        if convert_to_text {
                            CellInput::Value(CellValue::Text(exact_text_from_cell(sv, stext)))
                        } else {
                            let shifted = ibis_calc::formula::shift(formula, drow, dcol);
                            CellInput::Formula(shifted)
                        }
                    } else if matches!(sv, CellValue::Empty) {
                        CellInput::Clear
                    } else if convert_to_text {
                        CellInput::Value(CellValue::Text(exact_text_from_cell(sv, stext)))
                    } else {
                        CellInput::Value(sv.clone())
                    }
                } else {
                    CellInput::Clear
                }
            }
            _ => {
                // "all"
                if let Some((sv, stext, sf, _)) = src_entry {
                    if convert_to_text {
                        if matches!(sv, CellValue::Empty) && sf.is_none() {
                            CellInput::Clear
                        } else {
                            CellInput::Value(CellValue::Text(exact_text_from_cell(sv, stext)))
                        }
                    } else if let Some(formula) = sf {
                        let shifted = ibis_calc::formula::shift(formula, drow, dcol);
                        CellInput::Formula(shifted)
                    } else if matches!(sv, CellValue::Empty) {
                        CellInput::Clear
                    } else {
                        CellInput::Value(sv.clone())
                    }
                } else {
                    CellInput::Clear
                }
            }
        };

        // Compute target style
        let mut style: Option<CellStyle> = match mode {
            "values" | "formulas" => {
                if convert_to_text {
                    let mut base = tgt_entry.and_then(|(_, _, ts)| ts.clone()).unwrap_or_default();
                    base.number_format = "@".to_string();
                    base.xf = None;
                    Some(base)
                } else {
                    None
                }
            }
            _ => {
                if preserve_target_fmt {
                    if convert_to_text {
                        let mut base = tgt_entry.and_then(|(_, _, ts)| ts.clone()).unwrap_or_default();
                        base.number_format = "@".to_string();
                        base.xf = None;
                        Some(base)
                    } else {
                        None
                    }
                } else {
                    let mut st = src_entry.and_then(|(_, _, _, ss)| ss.clone()).unwrap_or_default();
                    if convert_to_text {
                        st.number_format = "@".to_string();
                        st.xf = None;
                    }
                    Some(st)
                }
            }
        };
        if !convert_to_text && mode != "formatting" && preserve_target_fmt {
            style = None;
        }

        // Distinguish checked cells vs cells actually modified!
        let unchanged_content = match (&input, tgt_entry) {
            (CellInput::Clear, None) => true,
            (CellInput::Clear, Some((CellValue::Empty, None, _))) => true,
            (CellInput::Value(nv), Some((tv, None, _))) => nv == tv,
            (CellInput::Formula(nf), Some((_, Some(tf), _))) => nf == tf,
            _ => false,
        };
        let unchanged_style = match (&style, tgt_entry.and_then(|(_, _, ts)| ts.as_ref())) {
            (None, _) => true,
            (Some(ns), Some(ts)) => ns == ts,
            (Some(ns), None) => *ns == CellStyle::default(),
        };
        if !unchanged_content || !unchanged_style {
            modified_cells += 1;
            paste_cells.push(PutCell { row: tr, column: tc, input, style });
        }

        if clear_source && !src_is_empty {
            // Avoid clearing cells that overlap with target destination!
            let overlaps_target = src_slide == tgt_slide
                && sr >= effective_tgt.first_row
                && sr <= effective_tgt.last_row
                && sc >= effective_tgt.first_column
                && sc <= effective_tgt.last_column;
            if !overlaps_target {
                clear_src_edits.push(CellEdit { row: sr, column: sc, input: CellInput::Clear });
            }
        }
    }

    let mut commands = Vec::new();
    if !paste_cells.is_empty() {
        commands.push(SheetCommand::PasteCells { sheet: tgt_slide, cells: paste_cells });
    }
    if !clear_src_edits.is_empty() {
        commands.push(SheetCommand::SetCells { sheet: src_slide, edits: clear_src_edits });
    }

    let src_range_txt = range_text(&effective_src);
    let tgt_range_txt = range_text(&effective_tgt);

    let extra = json!({
        "sheet": tgt_sheet_name,
        "source_sheet": src_sheet_name,
        "source_range": src_range_txt,
        "target_sheet": tgt_sheet_name,
        "target_range": tgt_range_txt,
        "range": tgt_range_txt,
        "mode": mode,
        "convert_to_text": convert_to_text,
        "moved": clear_source,
        "processed_cells": processed_cells,
        "modified_cells": modified_cells,
        "cells": modified_cells,
        "skipped_cells": skipped_cells,
        "failed_cells": failed_cells,
        "duration_ms": started.elapsed().as_millis() as u64,
    });

    let res = if commands.is_empty() {
        let open = service.open_document(id)?;
        edited(id, open, extra, Vec::new())
    } else {
        sheet_edit(service, id, commands, extra)?
    };

    // Re-read real target sample cells after execution for honest verification!
    let open = service.open_document(id)?;
    let (_, verified_tgt) = sheet_ref(open, &tgt_sheet_name)?;
    let mut samples: Vec<Value> = Vec::new();
    for cell in &verified_tgt.cells {
        if cell.row >= effective_tgt.first_row
            && cell.row <= effective_tgt.last_row
            && cell.column >= effective_tgt.first_column
            && cell.column <= effective_tgt.last_column
            && (!matches!(cell.value, CellValue::Empty) || cell.formula.is_some())
        {
            let dtype = match &cell.value {
                CellValue::Text(_) => "text",
                CellValue::Number(_) => "number",
                CellValue::Bool(_) => "bool",
                CellValue::Error(_) => "error",
                CellValue::Empty => "empty",
            };
            samples.push(json!({
                "cell": format!("{}{}", column_name(cell.column), cell.row + 1),
                "value": exact_text_from_cell(&cell.value, &cell.text),
                "type": dtype,
            }));
            if samples.len() >= 5 {
                break;
            }
        }
    }

    let mut out = res;
    if let Some(obj) = out.as_object_mut() {
        obj.insert("sample_target".to_string(), json!(samples));
    }
    Ok(out)
}

fn copy_range(service: &mut Service, args: &Value) -> Result<Value, ToolError> {
    copy_or_move_range(service, args, false)
}

fn move_range(service: &mut Service, args: &Value) -> Result<Value, ToolError> {
    copy_or_move_range(service, args, true)
}

fn convert_range_type(service: &mut Service, args: &Value) -> Result<Value, ToolError> {
    let started = Instant::now();
    only_known(
        args,
        &["document_id", "sheet", "range", "target_type", "include_header", "include_formulas", "expected_revision"],
    )?;
    let id = args.str_arg("document_id")?;
    let sheet_arg = args.str_arg("sheet")?;
    let target_type = args.str_arg("target_type")?;
    if !matches!(target_type, "text" | "number") {
        return Err(ToolError::invalid("target_type must be 'text' or 'number'"));
    }
    let include_header = args.opt_bool("include_header")?;
    let include_formulas = args.opt_bool("include_formulas")?.unwrap_or(false);

    let open = service.open_document(id)?;
    let (slide, sheet_name) = sheet_id(open, sheet_arg)?;
    let (_, sheet) = sheet_ref(open, &sheet_name)?;
    let range = match args.opt_str("range")? {
        Some(spec) => resolve_bulk_source_range(sheet, spec, include_header)?.0,
        None => resolve_range(sheet, None)?,
    };

    let mut paste_cells: Vec<PutCell> = Vec::new();
    let mut processed = 0usize;
    let mut modified = 0usize;
    let mut skipped = 0usize;

    for cell in &sheet.cells {
        if cell.row < range.first_row
            || cell.row > range.last_row
            || cell.column < range.first_column
            || cell.column > range.last_column
        {
            continue;
        }
        if matches!(cell.value, CellValue::Empty) && cell.formula.is_none() {
            continue;
        }
        processed += 1;
        if cell.formula.is_some() && !include_formulas {
            skipped += 1;
            continue;
        }
        match target_type {
            "text" => {
                let text_val = exact_text_from_cell(&cell.value, &cell.text);
                let mut st = cell_style_of(sheet, cell.style).unwrap_or_default();
                let already_text = matches!(&cell.value, CellValue::Text(t) if *t == text_val)
                    && st.number_format == "@"
                    && cell.formula.is_none();
                if already_text {
                    skipped += 1;
                    continue;
                }
                st.number_format = "@".to_string();
                st.xf = None;
                modified += 1;
                paste_cells.push(PutCell {
                    row: cell.row,
                    column: cell.column,
                    input: CellInput::Value(CellValue::Text(text_val)),
                    style: Some(st),
                });
            }
            "number" => {
                if matches!(cell.value, CellValue::Number(_)) && cell.formula.is_none() {
                    skipped += 1;
                    continue;
                }
                let raw = exact_text_from_cell(&cell.value, &cell.text);
                let cleaned = raw.trim().replace([',', ' ', '\u{00a0}'], "");
                if let Ok(num) = cleaned.parse::<f64>()
                    && num.is_finite()
                {
                    let mut st = cell_style_of(sheet, cell.style).unwrap_or_default();
                    if st.number_format == "@" {
                        st.number_format = "General".to_string();
                        st.xf = None;
                    }
                    modified += 1;
                    paste_cells.push(PutCell {
                        row: cell.row,
                        column: cell.column,
                        input: CellInput::Value(CellValue::Number(num)),
                        style: Some(st),
                    });
                } else {
                    skipped += 1;
                }
            }
            _ => {}
        }
    }

    let range_str = range_text(&range);
    let extra = json!({
        "sheet": sheet_name,
        "range": range_str,
        "target_type": target_type,
        "processed_cells": processed,
        "modified_cells": modified,
        "cells": modified,
        "skipped_cells": skipped,
        "failed_cells": 0,
        "duration_ms": started.elapsed().as_millis() as u64,
    });

    if paste_cells.is_empty() {
        let open = service.open_document(id)?;
        Ok(edited(id, open, extra, Vec::new()))
    } else {
        sheet_edit(service, id, vec![SheetCommand::PasteCells { sheet: slide, cells: paste_cells }], extra)
    }
}

fn replace_values(service: &mut Service, args: &Value) -> Result<Value, ToolError> {
    let started = Instant::now();
    only_known(
        args,
        &[
            "document_id",
            "sheet",
            "range",
            "find",
            "replace",
            "match_case",
            "whole_cell",
            "preserve_as_text",
            "include_formulas",
            "expected_revision",
        ],
    )?;
    let id = args.str_arg("document_id")?;
    let sheet_arg = args.str_arg("sheet")?;
    let find = args.str_arg("find")?;
    if find.is_empty() {
        return Err(ToolError::invalid("find must not be empty"));
    }
    let replace = args.str_arg("replace")?;
    let match_case = args.opt_bool("match_case")?.unwrap_or(false);
    let whole_cell = args.opt_bool("whole_cell")?.unwrap_or(false);
    let preserve_as_text = args.opt_bool("preserve_as_text")?.unwrap_or(true);
    let include_formulas = args.opt_bool("include_formulas")?.unwrap_or(false);

    let open = service.open_document(id)?;
    let (slide, sheet_name) = sheet_id(open, sheet_arg)?;
    let (_, sheet) = sheet_ref(open, &sheet_name)?;
    let range = match args.opt_str("range")? {
        Some(spec) => resolve_bulk_source_range(sheet, spec, Some(true))?.0,
        None => resolve_range(sheet, None)?,
    };

    let find_low = find.to_lowercase();
    let mut paste_cells: Vec<PutCell> = Vec::new();
    let mut processed = 0usize;
    let mut modified = 0usize;
    let mut skipped = 0usize;

    for cell in &sheet.cells {
        if cell.row < range.first_row
            || cell.row > range.last_row
            || cell.column < range.first_column
            || cell.column > range.last_column
        {
            continue;
        }
        if matches!(cell.value, CellValue::Empty) && cell.formula.is_none() {
            continue;
        }
        processed += 1;
        if let Some(formula) = &cell.formula {
            if !include_formulas {
                skipped += 1;
                continue;
            }
            let new_f = replace_in_string(formula, find, &find_low, replace, match_case, whole_cell);
            if new_f != *formula {
                modified += 1;
                paste_cells.push(PutCell {
                    row: cell.row,
                    column: cell.column,
                    input: CellInput::Formula(new_f),
                    style: None,
                });
            }
            continue;
        }
        let cur = exact_text_from_cell(&cell.value, &cell.text);
        let replaced = replace_in_string(&cur, find, &find_low, replace, match_case, whole_cell);
        if replaced != cur {
            modified += 1;
            let style = if preserve_as_text {
                let mut st = cell_style_of(sheet, cell.style).unwrap_or_default();
                st.number_format = "@".to_string();
                st.xf = None;
                Some(st)
            } else {
                None
            };
            paste_cells.push(PutCell {
                row: cell.row,
                column: cell.column,
                input: CellInput::Value(CellValue::Text(replaced)),
                style,
            });
        }
    }

    let range_str = range_text(&range);
    let extra = json!({
        "sheet": sheet_name,
        "range": range_str,
        "find": find,
        "replace": replace,
        "processed_cells": processed,
        "modified_cells": modified,
        "cells": modified,
        "skipped_cells": skipped,
        "failed_cells": 0,
        "duration_ms": started.elapsed().as_millis() as u64,
    });

    if paste_cells.is_empty() {
        let open = service.open_document(id)?;
        Ok(edited(id, open, extra, Vec::new()))
    } else {
        sheet_edit(service, id, vec![SheetCommand::PasteCells { sheet: slide, cells: paste_cells }], extra)
    }
}

fn replace_in_string(
    hay: &str,
    find: &str,
    find_low: &str,
    replace: &str,
    match_case: bool,
    whole_cell: bool,
) -> String {
    if whole_cell {
        let eq = if match_case { hay == find } else { hay.to_lowercase() == find_low };
        return if eq { replace.to_string() } else { hay.to_string() };
    }
    if match_case {
        return hay.replace(find, replace);
    }
    // Case-insensitive substring replace preserving original casing of non-matched parts.
    let hay_chars: Vec<char> = hay.chars().collect();
    let needle_chars: Vec<char> = find_low.chars().collect();
    if needle_chars.is_empty() || hay_chars.len() < needle_chars.len() {
        return hay.to_string();
    }
    let hay_low: Vec<char> = hay_chars.iter().flat_map(|c| c.to_lowercase()).collect();
    if hay_low.len() != hay_chars.len() {
        return hay.replace(find, replace);
    }
    let mut out = String::with_capacity(hay.len());
    let mut i = 0usize;
    while i < hay_chars.len() {
        if i + needle_chars.len() <= hay_chars.len() && hay_low[i..i + needle_chars.len()] == needle_chars[..] {
            out.push_str(replace);
            i += needle_chars.len();
        } else {
            out.push(hay_chars[i]);
            i += 1;
        }
    }
    out
}

// =========================================================================
// Deep Statistical Analysis (`xlsx_statistical_analysis`, §21)
// =========================================================================

fn statistical_analysis(service: &mut Service, args: &Value) -> Result<Value, ToolError> {
    let started = Instant::now();
    only_known(args, &["document_id", "sheet", "column", "range", "correlate_with", "has_header", "top_k"])?;
    let id = args.str_arg("document_id")?;
    let sheet_name = args.str_arg("sheet")?;
    let col_val = args.get("column").ok_or_else(|| ToolError::invalid("column is required"))?;
    let col_idx = column_arg("column", col_val)?;
    let corr_col = match args.get("correlate_with") {
        Some(v) if !v.is_null() => Some(column_arg("correlate_with", v)?),
        _ => None,
    };
    let has_header = args.opt_bool("has_header")?.unwrap_or(true);
    let top_k = args.opt_usize("top_k")?.unwrap_or(10).clamp(1, 50);

    let open = service.open_document(id)?;
    let (_, sheet) = sheet_ref(open, sheet_name)?;
    let range = resolve_range(sheet, args.opt_str("range")?)?;
    let data_first = if has_header && range.last_row > range.first_row {
        range.first_row + 1
    } else {
        range.first_row
    };
    let total_rows = (range.last_row.saturating_sub(data_first) + 1) as usize;

    let mut primary_by_row: HashMap<u32, (Option<f64>, String)> = HashMap::new();
    let mut corr_by_row: HashMap<u32, f64> = HashMap::new();
    let mut freq: HashMap<String, usize> = HashMap::new();
    let mut numeric_pairs: Vec<(u32, f64)> = Vec::new();

    for c in &sheet.cells {
        if c.row < data_first || c.row > range.last_row {
            continue;
        }
        if c.column == col_idx {
            if matches!(c.value, CellValue::Empty) && c.formula.is_none() {
                continue;
            }
            let disp = exact_text_from_cell(&c.value, &c.text);
            if disp.trim().is_empty() {
                continue;
            }
            let num = match &c.value {
                CellValue::Number(n) if n.is_finite() => Some(*n),
                CellValue::Text(s) => s.trim().replace([',', ' '], "").parse::<f64>().ok().filter(|n| n.is_finite()),
                _ => None,
            };
            *freq.entry(disp.clone()).or_insert(0) += 1;
            if let Some(n) = num {
                numeric_pairs.push((c.row, n));
            }
            primary_by_row.insert(c.row, (num, disp));
        } else if Some(c.column) == corr_col {
            if let CellValue::Number(n) = c.value
                && n.is_finite()
            {
                corr_by_row.insert(c.row, n);
            }
        }
    }

    let non_empty = primary_by_row.len();
    let missing_count = total_rows.saturating_sub(non_empty);
    let missing_pct = if total_rows > 0 {
        (missing_count as f64 / total_rows as f64) * 100.0
    } else {
        0.0
    };

    // Frequency table + mode
    let mut freq_vec: Vec<(String, usize)> = freq.into_iter().collect();
    freq_vec.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mode = freq_vec.first().map(|(v, cnt)| json!({ "value": v, "count": cnt }));
    let frequency_top: Vec<Value> = freq_vec
        .into_iter()
        .take(top_k)
        .map(|(v, cnt)| {
            let pct = if non_empty > 0 { (cnt as f64 / non_empty as f64) * 100.0 } else { 0.0 };
            json!({ "value": v, "count": cnt, "percentage": (pct * 100.0).round() / 100.0 })
        })
        .collect();

    // Numeric statistics
    numeric_pairs.sort_by_key(|(r, _)| *r);
    let ordered_nums: Vec<f64> = numeric_pairs.iter().map(|(_, v)| *v).collect();
    let mut sorted_nums = ordered_nums.clone();
    sorted_nums.sort_by(|a, b| a.total_cmp(b));

    let num_count = sorted_nums.len();
    let mut stats_obj = serde_json::Map::new();
    let mut outlier_count = 0usize;
    let mut outlier_samples: Vec<Value> = Vec::new();
    let mut growth_rate_pct: Option<f64> = None;

    if num_count > 0 {
        let sum: f64 = sorted_nums.iter().sum();
        let mean = sum / num_count as f64;
        let min = sorted_nums[0];
        let max = sorted_nums[num_count - 1];
        let percentile = |p: f64| -> f64 {
            if num_count == 1 {
                return sorted_nums[0];
            }
            let idx = p * (num_count - 1) as f64;
            let lo = idx.floor() as usize;
            let hi = idx.ceil() as usize;
            let frac = idx - lo as f64;
            sorted_nums[lo] * (1.0 - frac) + sorted_nums[hi] * frac
        };
        let median = percentile(0.5);
        let q1 = percentile(0.25);
        let q3 = percentile(0.75);
        let iqr = q3 - q1;
        let pop_var = sorted_nums.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / num_count as f64;
        let sample_var = if num_count > 1 {
            sorted_nums.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (num_count - 1) as f64
        } else {
            0.0
        };
        let std_dev = sample_var.sqrt();

        // IQR outlier detection (1.5 * IQR fence)
        if iqr > 0.0 {
            let low_fence = q1 - 1.5 * iqr;
            let high_fence = q3 + 1.5 * iqr;
            for &(row, val) in &numeric_pairs {
                if val < low_fence || val > high_fence {
                    outlier_count += 1;
                    if outlier_samples.len() < 15 {
                        outlier_samples.push(json!({ "row": row + 1, "value": val }));
                    }
                }
            }
        }

        // First-to-last growth rate if >= 2 ordered numeric values and first != 0
        if ordered_nums.len() >= 2 && ordered_nums[0].abs() > f64::EPSILON {
            let first = ordered_nums[0];
            let last = *ordered_nums.last().unwrap();
            growth_rate_pct = Some(((last - first) / first.abs()) * 100.0);
        }

        stats_obj.insert("numeric_count".into(), json!(num_count));
        stats_obj.insert("sum".into(), json!(sum));
        stats_obj.insert("mean".into(), json!(mean));
        stats_obj.insert("median".into(), json!(median));
        stats_obj.insert("min".into(), json!(min));
        stats_obj.insert("max".into(), json!(max));
        stats_obj.insert("variance_sample".into(), json!(sample_var));
        stats_obj.insert("variance_population".into(), json!(pop_var));
        stats_obj.insert("std_dev".into(), json!(std_dev));
        stats_obj.insert("q1".into(), json!(q1));
        stats_obj.insert("q3".into(), json!(q3));
        stats_obj.insert("iqr".into(), json!(iqr));
        stats_obj.insert("growth_rate_pct".into(), json!(growth_rate_pct));
    }

    // Optional Pearson correlation between `column` and `correlate_with`
    let pearson_r = corr_col.and_then(|_| {
        let mut xs = Vec::new();
        let mut ys = Vec::new();
        for (&r, &(opt_x, _)) in &primary_by_row {
            if let (Some(x), Some(&y)) = (opt_x, corr_by_row.get(&r)) {
                xs.push(x);
                ys.push(y);
            }
        }
        let n = xs.len();
        if n < 2 {
            return None;
        }
        let mx: f64 = xs.iter().sum::<f64>() / n as f64;
        let my: f64 = ys.iter().sum::<f64>() / n as f64;
        let mut num = 0.0;
        let mut dx2 = 0.0;
        let mut dy2 = 0.0;
        for (x, y) in xs.iter().zip(ys.iter()) {
            let dx = x - mx;
            let dy = y - my;
            num += dx * dy;
            dx2 += dx * dx;
            dy2 += dy * dy;
        }
        let denom = (dx2 * dy2).sqrt();
        if denom > f64::EPSILON { Some(num / denom) } else { None }
    });

    Ok(json!({
        "sheet": sheet_name,
        "column": column_name(col_idx),
        "range": range_text(&range),
        "total_rows": total_rows,
        "non_empty": non_empty,
        "missing_count": missing_count,
        "missing_pct": (missing_pct * 100.0).round() / 100.0,
        "mode": mode,
        "numeric_stats": Value::Object(stats_obj),
        "outlier_count": outlier_count,
        "outlier_samples": outlier_samples,
        "correlation": pearson_r,
        "frequency_top": frequency_top,
        "duration_ms": started.elapsed().as_millis() as u64,
    }))
}

// =========================================================================
// Vietnamese Multi-Key & Fuzzy Data Reconciliation (`xlsx_reconcile_records`, §22–§23)
// =========================================================================

fn normalized_levenshtein_similarity(a: &str, b: &str) -> f64 {
    let av: Vec<char> = a.chars().collect();
    let bv: Vec<char> = b.chars().collect();
    let max_len = av.len().max(bv.len());
    if max_len == 0 {
        return 1.0;
    }
    let mut prev: Vec<usize> = (0..=bv.len()).collect();
    let mut curr = vec![0usize; bv.len() + 1];
    for (i, &ac) in av.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &bc) in bv.iter().enumerate() {
            let cost = usize::from(ac != bc);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    let dist = prev[bv.len()];
    1.0 - (dist as f64 / max_len as f64)
}

fn parse_col_list(name: &str, val: &Value) -> Result<Vec<u32>, ToolError> {
    let arr = val
        .as_array()
        .ok_or_else(|| ToolError::invalid("expected an array of column letters or 1-based indices"))?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        out.push(column_arg(name, item)?);
    }
    Ok(out)
}

fn reconcile_records(service: &mut Service, args: &Value) -> Result<Value, ToolError> {
    let started = Instant::now();
    only_known(
        args,
        &[
            "document_id",
            "sheet_a",
            "range_a",
            "sheet_b",
            "range_b",
            "key_columns_a",
            "key_columns_b",
            "compare_columns_a",
            "compare_columns_b",
            "normalize_vietnamese",
            "fuzzy_threshold",
            "has_header",
            "sample_limit",
        ],
    )?;
    let id = args.str_arg("document_id")?;
    let sheet_a_name = args.str_arg("sheet_a")?;
    let sheet_b_name = args.str_arg("sheet_b")?;
    let keys_a = parse_col_list("key_columns_a", args.get("key_columns_a").ok_or_else(|| ToolError::invalid("key_columns_a is required"))?)?;
    if keys_a.is_empty() {
        return Err(ToolError::invalid("key_columns_a must have at least 1 column"));
    }
    let keys_b = match args.get("key_columns_b") {
        Some(v) if !v.is_null() => parse_col_list("key_columns_b", v)?,
        _ => keys_a.clone(),
    };
    if keys_a.len() != keys_b.len() {
        return Err(ToolError::invalid("key_columns_a and key_columns_b must have the same length"));
    }
    let cmp_a = match args.get("compare_columns_a") {
        Some(v) if !v.is_null() => parse_col_list("compare_columns_a", v)?,
        _ => Vec::new(),
    };
    let cmp_b = match args.get("compare_columns_b") {
        Some(v) if !v.is_null() => parse_col_list("compare_columns_b", v)?,
        _ => cmp_a.clone(),
    };
    if cmp_a.len() != cmp_b.len() {
        return Err(ToolError::invalid("compare_columns_a and compare_columns_b must have the same length"));
    }
    let norm_vi = args.opt_bool("normalize_vietnamese")?.unwrap_or(true);
    let fuzzy_threshold = args.get("fuzzy_threshold").and_then(Value::as_f64);
    let has_header = args.opt_bool("has_header")?.unwrap_or(true);
    let sample_limit = args.opt_usize("sample_limit")?.unwrap_or(25).clamp(1, 200);

    let open = service.open_document(id)?;
    let (_, sheet_a) = sheet_ref(open, sheet_a_name)?;
    let (_, sheet_b) = sheet_ref(open, sheet_b_name)?;
    let rng_a = resolve_range(sheet_a, args.opt_str("range_a")?)?;
    let rng_b = resolve_range(sheet_b, args.opt_str("range_b")?)?;

    let first_a = if has_header && rng_a.last_row > rng_a.first_row { rng_a.first_row + 1 } else { rng_a.first_row };
    let first_b = if has_header && rng_b.last_row > rng_b.first_row { rng_b.first_row + 1 } else { rng_b.first_row };

    let normalize_key_part = |raw: &str| -> String {
        let collapsed: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        if norm_vi {
            crate::legal::kb::fold_vietnamese(&collapsed)
        } else {
            collapsed.to_lowercase()
        }
    };

    let extract_rows = |sheet: &Sheet, first_r: u32, last_r: u32, key_cols: &[u32], cmp_cols: &[u32]| {
        let mut grid: BTreeMap<u32, HashMap<u32, String>> = BTreeMap::new();
        for c in &sheet.cells {
            if c.row >= first_r && c.row <= last_r && (key_cols.contains(&c.column) || cmp_cols.contains(&c.column)) {
                let s = exact_text_from_cell(&c.value, &c.text);
                if !s.trim().is_empty() {
                    grid.entry(c.row).or_default().insert(c.column, s);
                }
            }
        }
        let mut records: Vec<(u32, String, String, Vec<String>)> = Vec::with_capacity(grid.len());
        for (row, cols) in grid {
            let raw_parts: Vec<String> = key_cols.iter().map(|c| cols.get(c).cloned().unwrap_or_default()).collect();
            if raw_parts.iter().all(|p| p.trim().is_empty()) {
                continue;
            }
            let norm_key = raw_parts.iter().map(|p| normalize_key_part(p)).collect::<Vec<_>>().join(" | ");
            let raw_key = raw_parts.join(" | ");
            let cmp_vals: Vec<String> = cmp_cols.iter().map(|c| cols.get(c).cloned().unwrap_or_default()).collect();
            records.push((row, norm_key, raw_key, cmp_vals));
        }
        records
    };

    let rows_a = extract_rows(sheet_a, first_a, rng_a.last_row, &keys_a, &cmp_a);
    let rows_b = extract_rows(sheet_b, first_b, rng_b.last_row, &keys_b, &cmp_b);

    let mut index_b: HashMap<&str, Vec<usize>> = HashMap::with_capacity(rows_b.len());
    for (idx, (_, norm_k, _, _)) in rows_b.iter().enumerate() {
        index_b.entry(norm_k.as_str()).or_default().push(idx);
    }

    let mut matched_b: HashSet<usize> = HashSet::new();
    let mut unmatched_a_indices: Vec<usize> = Vec::new();
    let mut exact_match_count = 0usize;
    let mut mismatch_count = 0usize;
    let mut mismatch_samples: Vec<Value> = Vec::new();

    for (idx_a, (row_a, norm_k, raw_k, vals_a)) in rows_a.iter().enumerate() {
        if let Some(b_list) = index_b.get(norm_k.as_str()) {
            exact_match_count += 1;
            let b_idx = b_list[0];
            for &bi in b_list {
                matched_b.insert(bi);
            }
            if !cmp_a.is_empty() {
                let (row_b, _, _, vals_b) = &rows_b[b_idx];
                if vals_a != vals_b {
                    mismatch_count += 1;
                    if mismatch_samples.len() < sample_limit {
                        mismatch_samples.push(json!({
                            "key": raw_k,
                            "row_a": row_a + 1,
                            "row_b": row_b + 1,
                            "values_a": vals_a,
                            "values_b": vals_b,
                        }));
                    }
                }
            }
        } else {
            unmatched_a_indices.push(idx_a);
        }
    }

    let unmatched_b_indices: Vec<usize> = (0..rows_b.len()).filter(|i| !matched_b.contains(i)).collect();

    // Optional bounded fuzzy matching among unmatched records to flag `suspected_match` (nghi trùng)
    let mut suspected_match_count = 0usize;
    let mut suspected_samples: Vec<Value> = Vec::new();
    let mut fuzzy_used_a: HashSet<usize> = HashSet::new();
    let mut fuzzy_used_b: HashSet<usize> = HashSet::new();

    if let Some(thresh) = fuzzy_threshold
        && unmatched_a_indices.len().saturating_mul(unmatched_b_indices.len()) <= 250_000
    {
        for &ia in &unmatched_a_indices {
            let (row_a, norm_a, raw_a, _) = &rows_a[ia];
            let mut best: Option<(usize, f64)> = None;
            for &ib in &unmatched_b_indices {
                if fuzzy_used_b.contains(&ib) {
                    continue;
                }
                let (_, norm_b, _, _) = &rows_b[ib];
                let sim = normalized_levenshtein_similarity(norm_a, norm_b);
                if sim >= thresh && best.is_none_or(|(_, bs)| sim > bs) {
                    best = Some((ib, sim));
                }
            }
            if let Some((ib, sim)) = best {
                fuzzy_used_a.insert(ia);
                fuzzy_used_b.insert(ib);
                suspected_match_count += 1;
                if suspected_samples.len() < sample_limit {
                    let (row_b, _, raw_b, _) = &rows_b[ib];
                    suspected_samples.push(json!({
                        "status": "suspected_match",
                        "similarity": (sim * 1000.0).round() / 1000.0,
                        "row_a": row_a + 1,
                        "key_a": raw_a,
                        "row_b": row_b + 1,
                        "key_b": raw_b,
                    }));
                }
            }
        }
    }

    let only_a_final: Vec<usize> = unmatched_a_indices.into_iter().filter(|i| !fuzzy_used_a.contains(i)).collect();
    let only_b_final: Vec<usize> = unmatched_b_indices.into_iter().filter(|i| !fuzzy_used_b.contains(i)).collect();

    let only_a_samples: Vec<Value> = only_a_final
        .iter()
        .take(sample_limit)
        .map(|&i| json!({ "row_a": rows_a[i].0 + 1, "key": rows_a[i].2 }))
        .collect();
    let only_b_samples: Vec<Value> = only_b_final
        .iter()
        .take(sample_limit)
        .map(|&i| json!({ "row_b": rows_b[i].0 + 1, "key": rows_b[i].2 }))
        .collect();

    Ok(json!({
        "sheet_a": sheet_a_name,
        "sheet_b": sheet_b_name,
        "records_a": rows_a.len(),
        "records_b": rows_b.len(),
        "exact_match_count": exact_match_count,
        "suspected_match_count": suspected_match_count,
        "only_in_a_count": only_a_final.len(),
        "only_in_b_count": only_b_final.len(),
        "value_mismatch_count": mismatch_count,
        "suspected_samples": suspected_samples,
        "only_in_a_samples": only_a_samples,
        "only_in_b_samples": only_b_samples,
        "value_mismatch_samples": mismatch_samples,
        "source_modified": false,
        "duration_ms": started.elapsed().as_millis() as u64,
    }))
}

// =========================================================================
// Formula Intelligence Auditor (`xlsx_audit_formulas`, §19–§20)
// =========================================================================

fn audit_formulas(service: &mut Service, args: &Value) -> Result<Value, ToolError> {
    let started = Instant::now();
    only_known(args, &["document_id", "sheet", "sample_limit"])?;
    let id = args.str_arg("document_id")?;
    let filter_sheet = args.opt_str("sheet")?;
    let sample_limit = args.opt_usize("sample_limit")?.unwrap_or(50).clamp(1, 200);

    let open = service.open_document(id)?;
    let pres = open.document.presentation();

    let mut total_formulas = 0usize;
    let mut error_count = 0usize;
    let mut cross_sheet_count = 0usize;
    let mut volatile_count = 0usize;
    let mut errors: Vec<Value> = Vec::new();
    let mut cross_sheet_samples: Vec<Value> = Vec::new();
    let mut sheets_audited: Vec<String> = Vec::new();

    for (idx, slide) in pres.slides.iter().enumerate() {
        let name = slide
            .name
            .clone()
            .or_else(|| pres.workbook.as_deref().and_then(|wb| wb.sheets.get(idx)).map(|s| s.name.clone()))
            .unwrap_or_else(|| format!("Sheet{}", idx + 1));
        if let Some(wanted) = filter_sheet
            && name != wanted
        {
            continue;
        }
        let Some(sheet) = slide.shapes.iter().find_map(|sh| match &sh.kind {
            ibis_doc_model::ShapeKind::Sheet(s) => Some(s.as_ref()),
            _ => None,
        }) else {
            continue;
        };
        sheets_audited.push(name.clone());

        for c in &sheet.cells {
            if let Some(formula) = &c.formula {
                total_formulas += 1;
                let addr = format!("{}{}", column_name(c.column), c.row + 1);
                let upper = formula.to_ascii_uppercase();
                if formula.contains('!') {
                    cross_sheet_count += 1;
                    if cross_sheet_samples.len() < sample_limit {
                        cross_sheet_samples.push(json!({
                            "sheet": name,
                            "cell": addr,
                            "formula": format!("={formula}"),
                        }));
                    }
                }
                if upper.contains("NOW(")
                    || upper.contains("TODAY(")
                    || upper.contains("RAND(")
                    || upper.contains("RANDBETWEEN(")
                    || upper.contains("INDIRECT(")
                    || upper.contains("OFFSET(")
                {
                    volatile_count += 1;
                }
                if let CellValue::Error(err) = &c.value {
                    error_count += 1;
                    if errors.len() < sample_limit {
                        errors.push(json!({
                            "sheet": name,
                            "cell": addr,
                            "formula": format!("={formula}"),
                            "error": err.to_string(),
                        }));
                    }
                }
            } else if let CellValue::Error(err) = &c.value {
                error_count += 1;
                if errors.len() < sample_limit {
                    errors.push(json!({
                        "sheet": name,
                        "cell": format!("{}{}", column_name(c.column), c.row + 1),
                        "formula": Value::Null,
                        "error": err.to_string(),
                    }));
                }
            }
        }
    }

    Ok(json!({
        "sheets_audited": sheets_audited,
        "total_formulas": total_formulas,
        "error_count": error_count,
        "cross_sheet_count": cross_sheet_count,
        "volatile_count": volatile_count,
        "errors": errors,
        "cross_sheet_samples": cross_sheet_samples,
        "duration_ms": started.elapsed().as_millis() as u64,
    }))
}
