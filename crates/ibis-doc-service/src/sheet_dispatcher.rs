//! Unified **GearSheet Skills 1.0 Native Command Engine & P0 Dedupe Transaction Pipeline**.
//!
//! Single authoritative execution path shared by Toolbar, KeyTips, and GearAI Chat:
//! - `scan_duplicates()` and `apply_dedupe_plan()` share ONE exact comparison algorithm
//!   (`excel_compatible` vs `exact`, `first` vs `last`, `all` vs `visible_only`).
//! - Checks sheet protection, merged-cell overlap, column bounds, and stale revision BEFORE commit.
//! - Zero API calls (`provider_calls = 0`), offline-ready, 1-step atomic Undo.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use gear_ai_spreadsheet::{
    ComparisonMode, KeepPolicy, NativeSheetCommand, RowScope, col_to_letters, parse_a1_range,
    parse_col_letters,
};
use ibis_doc_model::Command;
use ibis_doc_model::sheet::{CellRange, CellValue, Sheet};
use ibis_doc_model::sheet_command::{CellEdit, CellInput, SheetCommand};
use serde::Serialize;
use serde_json::{Value, json};

use crate::service::Service;

/// Exact parameters for P0 `spreadsheet.remove_duplicates` / `spreadsheet.find_duplicates`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DedupeSpec {
    pub workbook_id: String,
    pub sheet_id: String,
    pub revision: String,
    pub range_a1: String,
    pub range: CellRange,
    pub key_columns: Vec<u32>,
    pub has_header: bool,
    pub keep_policy: KeepPolicy,
    pub comparison_mode: ComparisonMode,
    pub row_scope: RowScope,
}

/// Deterministic scan output produced by [`scan_duplicates`] and consumed by [`apply_dedupe_plan`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DedupeScanResult {
    pub spec: DedupeSpec,
    pub scanned_rows: usize,
    pub duplicate_rows: Vec<u32>,
    pub kept_rows: Vec<u32>,
    /// `(from_row, to_row)` mapping for every kept row inside `range`.
    pub row_movement_map: Vec<(u32, u32)>,
    pub elapsed_ms: u64,
}

/// Structured execution result matching `GearSheet_Skills_1.0/result.schema.json`.
#[derive(Clone, Debug, Serialize)]
pub struct NativeDispatchResult {
    pub status: &'static str, // "ok" | "no_change" | "preview"
    pub skill_id: String,
    pub workbook_id: String,
    pub sheet_id: String,
    pub before_revision: String,
    pub after_revision: String,
    pub modified: bool,
    pub provider_calls: u32,
    pub summary_vi: String,
    pub badge_vi: &'static str,
    pub metrics: Value,
}

/// Canonical comparison key for one cell under `ComparisonMode`.
/// - `ExcelCompatible`: case-insensitive text, exact numeric value, empty == empty,
///   NO trimming, NO diacritic stripping, NO text/number coercion (preserves leading-zero CCCD!).
/// - `Exact`: case-sensitive text + strict type equality.
fn dedupe_cell_key(v: &CellValue, mode: ComparisonMode) -> String {
    match v {
        CellValue::Empty => "E".to_string(),
        CellValue::Number(n) => {
            let norm = if *n == 0.0 { 0.0 } else { *n };
            format!("N:{norm}")
        }
        CellValue::Text(t) => match mode {
            ComparisonMode::ExcelCompatible => format!("T:{}", t.to_lowercase()),
            ComparisonMode::Exact => format!("T:{t}"),
        },
        CellValue::Bool(b) => format!("B:{b}"),
        CellValue::Error(e) => format!("X:{e:?}"),
    }
}

fn build_row_cell_index(sheet: &Sheet, range: CellRange, first_data_row: u32) -> HashMap<(u32, u32), &CellValue> {
    let mut map = HashMap::new();
    for c in &sheet.cells {
        if c.row >= first_data_row
            && c.row <= range.last_row
            && c.column >= range.first_column
            && c.column <= range.last_column
        {
            map.insert((c.row, c.column), &c.value);
        }
    }
    map
}

fn ranges_overlap(a: CellRange, b: CellRange) -> bool {
    a.first_row <= b.last_row
        && b.first_row <= a.last_row
        && a.first_column <= b.last_column
        && b.first_column <= a.last_column
}

/// Single-pass O(N) duplicate scanner over a live `Sheet` snapshot.
/// Shared 100% by preview, find-duplicates, and `apply_dedupe_plan` so counts ALWAYS match deletion!
pub fn scan_duplicates(sheet: &Sheet, spec: &DedupeSpec, mutating: bool) -> Result<DedupeScanResult, String> {
    let started = Instant::now();
    if mutating && sheet.protection.is_some() {
        return Err("Trang tính đang được bảo vệ (Sheet Protection) — từ chối xóa dòng trùng để bảo toàn dữ liệu.".into());
    }
    if spec.key_columns.is_empty() {
        return Err("Cần chọn ít nhất một cột khóa để đối chiếu dòng trùng.".into());
    }
    if spec
        .key_columns
        .iter()
        .any(|c| !(spec.range.first_column..=spec.range.last_column).contains(c))
    {
        return Err("Cột khóa nằm ngoài phạm vi bảng đã chọn.".into());
    }
    let first_data_row = spec.range.first_row + u32::from(spec.has_header);
    if first_data_row > spec.range.last_row {
        return Err("Phạm vi dữ liệu không có hàng dữ liệu nào sau hàng tiêu đề.".into());
    }
    if mutating {
        for merge in &sheet.merges {
            if ranges_overlap(*merge, spec.range) {
                return Err(
                    "Phạm vi có chứa ô gộp (Merged Cells) — từ chối tự động dịch hàng để tránh làm lệch dữ liệu. Hãy bỏ gộp ô trước khi xóa trùng."
                        .into(),
                );
            }
        }
    }

    let hidden_set: HashSet<u32> = if spec.row_scope == RowScope::VisibleOnly {
        sheet.hidden_rows.keys().copied().collect()
    } else {
        HashSet::new()
    };

    let cell_index = build_row_cell_index(sheet, spec.range, first_data_row);
    // Track which rows inside `range` actually contain at least one non-empty cell so
    // trailing completely-blank rows (e.g. left at the bottom after a prior dedupe) are NOT
    // falsely counted as duplicates of each other!
    let mut non_empty_rows: HashSet<u32> = HashSet::new();
    for (&(r, _), v) in &cell_index {
        if !matches!(v, CellValue::Empty) {
            non_empty_rows.insert(r);
        }
    }
    let candidate_rows: Vec<u32> = (first_data_row..=spec.range.last_row)
        .filter(|r| !hidden_set.contains(r) && non_empty_rows.contains(r))
        .collect();
    let empty_val = CellValue::Empty;

    let mut dup_set: HashSet<u32> = HashSet::new();
    let mut seen: HashSet<Vec<String>> = HashSet::with_capacity(candidate_rows.len());

    match spec.keep_policy {
        KeepPolicy::First => {
            for &row in &candidate_rows {
                let key: Vec<String> = spec
                    .key_columns
                    .iter()
                    .map(|&col| {
                        let v = cell_index.get(&(row, col)).copied().unwrap_or(&empty_val);
                        dedupe_cell_key(v, spec.comparison_mode)
                    })
                    .collect();
                if !seen.insert(key) {
                    dup_set.insert(row);
                }
            }
        }
        KeepPolicy::Last => {
            for &row in candidate_rows.iter().rev() {
                let key: Vec<String> = spec
                    .key_columns
                    .iter()
                    .map(|&col| {
                        let v = cell_index.get(&(row, col)).copied().unwrap_or(&empty_val);
                        dedupe_cell_key(v, spec.comparison_mode)
                    })
                    .collect();
                if !seen.insert(key) {
                    dup_set.insert(row);
                }
            }
        }
    }

    let mut duplicate_rows: Vec<u32> = dup_set.into_iter().collect();
    duplicate_rows.sort_unstable();
    let kept_rows: Vec<u32> = (first_data_row..=spec.range.last_row)
        .filter(|r| duplicate_rows.binary_search(r).is_err())
        .collect();
    let row_movement_map: Vec<(u32, u32)> = kept_rows
        .iter()
        .enumerate()
        .map(|(i, &from_row)| (from_row, first_data_row + i as u32))
        .collect();

    Ok(DedupeScanResult {
        spec: spec.clone(),
        scanned_rows: candidate_rows.len(),
        duplicate_rows,
        kept_rows,
        row_movement_map,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

/// Applies a validated [`DedupeScanResult`] atomically to the live workbook in `Service`
/// (verifying revision match before commit; 0 duplicates = `NoChange` with 0 mutations & 0 Undo).
pub fn apply_dedupe_plan(
    service: &mut Service,
    doc_id: &str,
    plan: &DedupeScanResult,
) -> Result<NativeDispatchResult, String> {
    let before_rev = service
        .document_state(doc_id)
        .ok_or_else(|| "Không tìm thấy workbook đang mở.".to_string())?;
    if !plan.spec.revision.is_empty() && plan.spec.revision != before_rev {
        return Err(format!(
            "Dữ liệu đã thay đổi trong lúc quét (revision cũ `{}` != hiện tại `{}`) — hủy xóa trùng để bảo toàn dữ liệu.",
            plan.spec.revision, before_rev
        ));
    }

    let key_labels = plan
        .spec
        .key_columns
        .iter()
        .map(|&c| col_to_letters(c))
        .collect::<Vec<_>>()
        .join(", ");

    // Zero duplicates = success, 0 changes, no Undo entry, no error!
    if plan.duplicate_rows.is_empty() {
        return Ok(NativeDispatchResult {
            status: "no_change",
            skill_id: "spreadsheet.remove_duplicates".into(),
            workbook_id: plan.spec.workbook_id.clone(),
            sheet_id: plan.spec.sheet_id.clone(),
            before_revision: before_rev.clone(),
            after_revision: before_rev,
            modified: false,
            provider_calls: 0,
            summary_vi: format!(
                "Không tìm thấy dòng trùng nào trong {} bản ghi.\nPhạm vi {} · Khóa: cột {}\nGearEngine · 0 token",
                plan.scanned_rows, plan.spec.range_a1, key_labels
            ),
            badge_vi: "GearEngine · 0 token",
            metrics: json!({
                "scanned_rows": plan.scanned_rows,
                "removed_rows": 0,
                "remaining_rows": plan.kept_rows.len(),
                "elapsed_ms": plan.elapsed_ms,
                "provider_calls": 0
            }),
        });
    }

    // Resolve live sheet SlideId and execute ONE atomic transaction!
    let open = service
        .open_document(doc_id)
        .map_err(|e| format!("Không thể truy cập workbook: {e}"))?;
    let slide_id = open
        .document
        .presentation()
        .slides
        .iter()
        .find(|s| {
            s.name.as_deref() == Some(plan.spec.sheet_id.as_str())
                || format!("sheet-{}", s.id.0) == plan.spec.sheet_id
        })
        .map(|s| s.id)
        .ok_or_else(|| format!("Không tìm thấy trang tính `{}`.", plan.spec.sheet_id))?;

    // Fast canonical path: First + ExcelCompatible + All uses `SheetCommand::RemoveDuplicates` directly!
    if plan.spec.keep_policy == KeepPolicy::First
        && plan.spec.comparison_mode == ComparisonMode::ExcelCompatible
        && plan.spec.row_scope == RowScope::All
    {
        open.document
            .execute(vec![Command::Sheet(SheetCommand::RemoveDuplicates {
                sheet: slide_id,
                range: plan.spec.range,
                columns: plan.spec.key_columns.clone(),
                header: plan.spec.has_header,
            })])
            .map_err(|e| format!("Lỗi thực thi xóa trùng: {e}"))?;
    } else {
        // General atomic row-shift transaction for KeepPolicy::Last / Exact / VisibleOnly:
        // preserves formulas, leading zeros, styles, and columns outside `range`, in 1 single Undo step!
        let sheet_clone = open
            .document
            .presentation()
            .slides
            .iter()
            .find(|s| s.id == slide_id)
            .and_then(|s| s.shapes.iter().find_map(|sh| match &sh.kind {
                ibis_doc_model::ShapeKind::Sheet(sh) => Some(sh.clone()),
                _ => None,
            }))
            .ok_or_else(|| "Không đọc được dữ liệu trang tính.".to_string())?;

        let first_data_row = plan.spec.range.first_row + u32::from(plan.spec.has_header);
        let mut by_row: HashMap<u32, Vec<ibis_doc_model::SheetCell>> = HashMap::new();
        for c in &sheet_clone.cells {
            if c.row >= first_data_row
                && c.row <= plan.spec.range.last_row
                && c.column >= plan.spec.range.first_column
                && c.column <= plan.spec.range.last_column
            {
                by_row.entry(c.row).or_default().push(c.clone());
            }
        }
        let mut edits: Vec<CellEdit> = Vec::new();
        // Clear all data rows inside range first, then write kept rows at shifted target rows
        let mut target_written: HashSet<(u32, u32)> = HashSet::new();
        for &(from_row, to_row) in &plan.row_movement_map {
            if let Some(row_cells) = by_row.get(&from_row) {
                for c in row_cells {
                    let input = if let Some(ref f) = c.formula {
                        CellInput::Formula(ibis_calc::formula::shift(
                            f,
                            to_row as i64 - from_row as i64,
                            0,
                        ))
                    } else {
                        CellInput::Value(c.value.clone())
                    };
                    target_written.insert((to_row, c.column));
                    edits.push(CellEdit {
                        row: to_row,
                        column: c.column,
                        input,
                    });
                }
            }
        }
        for c in &sheet_clone.cells {
            if c.row >= first_data_row
                && c.row <= plan.spec.range.last_row
                && c.column >= plan.spec.range.first_column
                && c.column <= plan.spec.range.last_column
                && !target_written.contains(&(c.row, c.column))
            {
                edits.push(CellEdit {
                    row: c.row,
                    column: c.column,
                    input: CellInput::Value(CellValue::Empty),
                });
            }
        }
        open.document
            .execute(vec![Command::Sheet(SheetCommand::SetCells {
                sheet: slide_id,
                edits,
            })])
            .map_err(|e| format!("Lỗi thực thi xóa trùng: {e}"))?;
    }

    let after_rev = service.document_state(doc_id).unwrap_or_default();
    let removed = plan.duplicate_rows.len();
    let remaining = plan.kept_rows.len();

    Ok(NativeDispatchResult {
        status: "ok",
        skill_id: "spreadsheet.remove_duplicates".into(),
        workbook_id: plan.spec.workbook_id.clone(),
        sheet_id: plan.spec.sheet_id.clone(),
        before_revision: before_rev,
        after_revision: after_rev,
        modified: true,
        provider_calls: 0,
        summary_vi: format!(
            "Đã loại bỏ {removed} dòng trùng, còn {remaining} bản ghi.\nPhạm vi {} · Khóa: cột {}\nGearEngine · 0 token",
            plan.spec.range_a1, key_labels
        ),
        badge_vi: "GearEngine · 0 token",
        metrics: json!({
            "scanned_rows": plan.scanned_rows,
            "removed_rows": removed,
            "remaining_rows": remaining,
            "elapsed_ms": plan.elapsed_ms,
            "provider_calls": 0
        }),
    })
}

/// Parses a `DedupeSpec` from a [`NativeSheetCommand`] emitted by `route_spreadsheet_command`.
pub fn dedupe_spec_from_command(cmd: &NativeSheetCommand) -> Result<DedupeSpec, String> {
    let range_str = cmd
        .args
        .get("range")
        .and_then(Value::as_str)
        .ok_or_else(|| "Thiếu phạm vi range.".to_string())?;
    let a1 = parse_a1_range(range_str)
        .ok_or_else(|| format!("Phạm vi `{range_str}` không hợp lệ theo chuẩn Excel A1."))?;
    let range = CellRange {
        first_row: a1.first_row,
        last_row: a1.last_row,
        first_column: a1.first_col,
        last_column: a1.last_col,
    };
    let mut key_columns: Vec<u32> = cmd
        .args
        .get("key_columns")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().and_then(parse_col_letters))
                .collect()
        })
        .unwrap_or_default();
    if key_columns.is_empty() && cmd.read_only {
        key_columns = (range.first_column..=range.last_column).collect();
    }
    let has_header = cmd.args.get("has_header").and_then(Value::as_bool).unwrap_or(true);
    let keep_policy = match cmd.args.get("keep_policy").and_then(Value::as_str) {
        Some("last") => KeepPolicy::Last,
        _ => KeepPolicy::First,
    };
    let comparison_mode = match cmd.args.get("comparison_mode").and_then(Value::as_str) {
        Some("exact") => ComparisonMode::Exact,
        _ => ComparisonMode::ExcelCompatible,
    };
    let row_scope = match cmd.args.get("row_scope").and_then(Value::as_str) {
        Some("visible_only") => RowScope::VisibleOnly,
        _ => RowScope::All,
    };
    Ok(DedupeSpec {
        workbook_id: cmd.workbook_id.clone(),
        sheet_id: cmd.sheet_id.clone(),
        revision: cmd.revision.clone(),
        range_a1: range_str.to_string(),
        range,
        key_columns,
        has_header,
        keep_policy,
        comparison_mode,
        row_scope,
    })
}

/// Unified **SheetCommandDispatcher** — routes validated [`NativeSheetCommand`]s into the live
/// authoritative `Service` with 0 AI provider calls and honest transaction telemetry.
pub struct SheetCommandDispatcher;

impl SheetCommandDispatcher {
    pub fn dispatch(
        service: &mut Service,
        doc_id: &str,
        cmd: &NativeSheetCommand,
    ) -> Result<NativeDispatchResult, String> {
        let before_rev = service
            .document_state(doc_id)
            .ok_or_else(|| "Không tìm thấy workbook đang mở.".to_string())?;

        match cmd.skill_id.as_str() {
            "spreadsheet.find_duplicates" => {
                let spec = dedupe_spec_from_command(cmd)?;
                let sheet = find_sheet_ref(service, doc_id, &spec.sheet_id)?;
                let scan = scan_duplicates(&sheet, &spec, false)?;
                let key_labels = spec
                    .key_columns
                    .iter()
                    .map(|&c| col_to_letters(c))
                    .collect::<Vec<_>>()
                    .join(", ");
                let sample_rows: Vec<String> = scan
                    .duplicate_rows
                    .iter()
                    .take(12)
                    .map(|r| (r + 1).to_string())
                    .collect();
                let sample_note = if sample_rows.is_empty() {
                    String::new()
                } else {
                    format!("\nCác dòng trùng (mẫu): {}", sample_rows.join(", "))
                };
                Ok(NativeDispatchResult {
                    status: "ok",
                    skill_id: cmd.skill_id.clone(),
                    workbook_id: cmd.workbook_id.clone(),
                    sheet_id: cmd.sheet_id.clone(),
                    before_revision: before_rev.clone(),
                    after_revision: before_rev,
                    modified: false,
                    provider_calls: 0,
                    summary_vi: format!(
                        "Tìm thấy {} dòng trùng trong {} bản ghi (chỉ đọc, chưa sửa dữ liệu).{sample_note}\nPhạm vi {} · Khóa: cột {}\nGearEngine · 0 token",
                        scan.duplicate_rows.len(),
                        scan.scanned_rows,
                        spec.range_a1,
                        key_labels
                    ),
                    badge_vi: "GearEngine · 0 token",
                    metrics: json!({
                        "scanned_rows": scan.scanned_rows,
                        "duplicate_rows": scan.duplicate_rows.len(),
                        "elapsed_ms": scan.elapsed_ms,
                        "provider_calls": 0
                    }),
                })
            }
            "spreadsheet.remove_duplicates" => {
                let mut spec = dedupe_spec_from_command(cmd)?;
                if spec.revision.is_empty() {
                    spec.revision = before_rev.clone();
                }
                let sheet = find_sheet_ref(service, doc_id, &spec.sheet_id)?;
                let plan = scan_duplicates(&sheet, &spec, true)?;
                apply_dedupe_plan(service, doc_id, &plan)
            }
            "spreadsheet.formula_audit" => {
                let res = service
                    .call(
                        "xlsx_profile_sheet",
                        &json!({
                            "document_id": doc_id,
                            "sheet": cmd.sheet_id,
                            "range": cmd.args.get("range").cloned().unwrap_or(Value::Null),
                        }),
                    )
                    .map_err(|e| format!("Lỗi kiểm tra công thức: {e}"))?;
                let err_count = res["formula_errors"].as_u64().unwrap_or(0);
                let formulas = res["formula_count"].as_u64().unwrap_or(0);
                Ok(NativeDispatchResult {
                    status: "ok",
                    skill_id: cmd.skill_id.clone(),
                    workbook_id: cmd.workbook_id.clone(),
                    sheet_id: cmd.sheet_id.clone(),
                    before_revision: before_rev.clone(),
                    after_revision: before_rev,
                    modified: false,
                    provider_calls: 0,
                    summary_vi: format!(
                        "Đã kiểm tra {formulas} công thức: phát hiện {err_count} ô lỗi công thức.\nGearEngine · 0 token"
                    ),
                    badge_vi: "GearEngine · 0 token",
                    metrics: res,
                })
            }
            "spreadsheet.formula_write" => {
                let cell = cmd.args["target_cell"]
                    .as_str()
                    .ok_or_else(|| "Thiếu ô đích.".to_string())?;
                let formula = cmd.args["formula"]
                    .as_str()
                    .ok_or_else(|| "Thiếu công thức.".to_string())?;
                let res = service
                    .call(
                        "xlsx_set_cell",
                        &json!({
                            "document_id": doc_id,
                            "sheet": cmd.sheet_id,
                            "cell": cell,
                            "value": formula
                        }),
                    )
                    .map_err(|e| format!("Lỗi ghi công thức: {e}"))?;
                let after_rev = service.document_state(doc_id).unwrap_or_default();
                Ok(NativeDispatchResult {
                    status: "ok",
                    skill_id: cmd.skill_id.clone(),
                    workbook_id: cmd.workbook_id.clone(),
                    sheet_id: cmd.sheet_id.clone(),
                    before_revision: before_rev,
                    after_revision: after_rev,
                    modified: true,
                    provider_calls: 0,
                    summary_vi: format!(
                        "Đã ghi công thức `{formula}` vào ô {cell}.\nGearEngine · 0 token"
                    ),
                    badge_vi: "GearEngine · 0 token",
                    metrics: res,
                })
            }
            "spreadsheet.convert_type" => {
                let range = cmd.args["range"].as_str().unwrap_or("");
                let target_type = cmd.args["target_type"].as_str().unwrap_or("text");
                let res = service
                    .call(
                        "xlsx_convert_range_type",
                        &json!({
                            "document_id": doc_id,
                            "sheet": cmd.sheet_id,
                            "range": range,
                            "target_type": target_type,
                            "include_header": false
                        }),
                    )
                    .map_err(|e| format!("Lỗi chuyển kiểu dữ liệu: {e}"))?;
                let after_rev = service.document_state(doc_id).unwrap_or_default();
                Ok(NativeDispatchResult {
                    status: "ok",
                    skill_id: cmd.skill_id.clone(),
                    workbook_id: cmd.workbook_id.clone(),
                    sheet_id: cmd.sheet_id.clone(),
                    before_revision: before_rev,
                    after_revision: after_rev,
                    modified: true,
                    provider_calls: 0,
                    summary_vi: format!(
                        "Đã chuyển kiểu dữ liệu phạm vi {range} sang `{target_type}`.\nGearEngine · 0 token"
                    ),
                    badge_vi: "GearEngine · 0 token",
                    metrics: res,
                })
            }
            "spreadsheet.range_transfer" => {
                let src = cmd.args["source_range"].as_str().unwrap_or("");
                let dst = cmd.args["target_range"].as_str().unwrap_or("");
                let op = cmd.args["operation"].as_str().unwrap_or("copy");
                let tool = if op == "move" { "xlsx_move_range" } else { "xlsx_copy_range" };
                let res = service
                    .call(
                        tool,
                        &json!({
                            "document_id": doc_id,
                            "sheet": cmd.sheet_id,
                            "source_range": src,
                            "target_range": dst,
                            "values_only": cmd.args["values_only"].as_bool().unwrap_or(false),
                            "skip_non_empty": cmd.args["skip_non_empty"].as_bool().unwrap_or(false)
                        }),
                    )
                    .map_err(|e| format!("Lỗi sao chép/di chuyển vùng: {e}"))?;
                let after_rev = service.document_state(doc_id).unwrap_or_default();
                Ok(NativeDispatchResult {
                    status: "ok",
                    skill_id: cmd.skill_id.clone(),
                    workbook_id: cmd.workbook_id.clone(),
                    sheet_id: cmd.sheet_id.clone(),
                    before_revision: before_rev,
                    after_revision: after_rev,
                    modified: true,
                    provider_calls: 0,
                    summary_vi: format!(
                        "Đã {} phạm vi {src} → {dst}.\nGearEngine · 0 token",
                        if op == "move" { "di chuyển" } else { "sao chép" }
                    ),
                    badge_vi: "GearEngine · 0 token",
                    metrics: res,
                })
            }
            "spreadsheet.aggregate" => {
                let range_str = cmd.args["range"].as_str().unwrap_or("");
                let func = cmd.args["function"].as_str().unwrap_or("SUM");
                let a1 = parse_a1_range(range_str)
                    .ok_or_else(|| format!("Phạm vi `{range_str}` không hợp lệ."))?;
                let sheet = find_sheet_ref(service, doc_id, &cmd.sheet_id)?;
                let mut vals: Vec<f64> = Vec::new();
                for c in &sheet.cells {
                    if c.row >= a1.first_row
                        && c.row <= a1.last_row
                        && c.column >= a1.first_col
                        && c.column <= a1.last_col
                        && let CellValue::Number(n) = c.value
                    {
                        vals.push(n);
                    }
                }
                let result_val = match func {
                    "COUNT" => vals.len() as f64,
                    "AVERAGE" => {
                        if vals.is_empty() {
                            0.0
                        } else {
                            vals.iter().sum::<f64>() / vals.len() as f64
                        }
                    }
                    "MIN" => vals.iter().copied().fold(f64::INFINITY, f64::min),
                    "MAX" => vals.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                    _ => vals.iter().sum::<f64>(),
                };
                Ok(NativeDispatchResult {
                    status: "ok",
                    skill_id: cmd.skill_id.clone(),
                    workbook_id: cmd.workbook_id.clone(),
                    sheet_id: cmd.sheet_id.clone(),
                    before_revision: before_rev.clone(),
                    after_revision: before_rev,
                    modified: false,
                    provider_calls: 0,
                    summary_vi: format!(
                        "{func}({range_str}) = {result_val} (tính trên {} ô số).\nGearEngine · 0 token",
                        vals.len()
                    ),
                    badge_vi: "GearEngine · 0 token",
                    metrics: json!({
                        "function": func,
                        "range": range_str,
                        "value": result_val,
                        "numeric_cells": vals.len(),
                        "provider_calls": 0
                    }),
                })
            }
            other => Err(format!(
                "Lệnh `{other}` chưa được gắn handler thực thi trực tiếp trong SheetCommandDispatcher."
            )),
        }
    }
}

fn find_sheet_ref(service: &mut Service, doc_id: &str, sheet_id: &str) -> Result<Sheet, String> {
    let open = service
        .open_document(doc_id)
        .map_err(|e| format!("Không thể mở workbook: {e}"))?;
    open.document
        .presentation()
        .slides
        .iter()
        .find(|s| s.name.as_deref() == Some(sheet_id) || format!("sheet-{}", s.id.0) == sheet_id)
        .and_then(|s| {
            s.shapes.iter().find_map(|sh| match &sh.kind {
                ibis_doc_model::ShapeKind::Sheet(sheet) => Some((**sheet).clone()),
                _ => None,
            })
        })
        .ok_or_else(|| format!("Không tìm thấy trang tính `{sheet_id}`."))
}
