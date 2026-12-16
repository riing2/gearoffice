//! Unified **GearSheet Skills 1.1 Native Command Engine, P0.2 Dedupe Pipeline & Excel-Accurate Aggregator**.
//!
//! Single authoritative execution path shared by Toolbar, KeyTips, Dialogs, and GearAI Chat:
//! - **P0.1:** All 25 native skills bound to real Rust handlers (fail-closed `Unsupported` when unsafe/missing).
//! - **P0.2:** Single scanner (`scan_duplicates`) -> single `DedupePlan` -> single `SheetCommand::ApplyDedupePlan`
//!   executor (preserving full `SheetCell` styles, formulas, rich runs, comments, threads, hyperlinks & hidden rows!).
//! - **P0.4:** Typed tool adapters matching actual `tools_xlsx*.rs` contracts (`mode`/`overwrite`, `xlsx_set_cells`,
//!   `xlsx_audit_formulas`, real `dd/MM/yyyy` date converter).
//! - **P0.5:** Excel-accurate `SUM`, `COUNT`, `COUNTA`, `AVERAGE`, `MIN`, `MAX`, `COUNTIF`, `SUMIF`
//!   (NO default fallback to `SUM`, propagates `#REF!`/`#DIV/0!`, empty `AVERAGE` -> `#DIV/0!`, zero `Infinity`/`NaN`).

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use gear_ai_spreadsheet::{
    ComparisonMode, KeepPolicy, NativeSheetCommand, RowScope, col_to_letters, parse_a1_cell,
    parse_a1_range, parse_col_letters,
};
use ibis_doc_model::Command;
use ibis_doc_model::sheet::{CellRange, CellValue, Sheet};
use ibis_doc_model::sheet_command::SheetCommand;
use serde::Serialize;
use serde_json::{Value, json};

use crate::service::Service;

/// Authoritative list of all 25 native skill IDs in `GearSheet_Skills_1.0/registry.json`.
pub const ALL_25_NATIVE_SKILLS: [&str; 25] = [
    "spreadsheet.remove_duplicates",
    "spreadsheet.find_duplicates",
    "spreadsheet.find",
    "spreadsheet.replace",
    "spreadsheet.sort",
    "spreadsheet.filter",
    "spreadsheet.cleanup_text",
    "spreadsheet.convert_type",
    "spreadsheet.delete_blank_rows",
    "spreadsheet.range_transfer",
    "spreadsheet.fill",
    "spreadsheet.aggregate",
    "spreadsheet.formula_write",
    "spreadsheet.formula_audit",
    "spreadsheet.format_cells",
    "spreadsheet.merge_cells",
    "spreadsheet.clear_cells",
    "spreadsheet.autofit",
    "spreadsheet.row_column_structure",
    "spreadsheet.sheet_management",
    "spreadsheet.group_summary",
    "spreadsheet.reconcile_exact",
    "spreadsheet.text_to_columns",
    "spreadsheet.validate_data",
    "spreadsheet.navigation",
];

/// Exact parameters for P0.2 `spreadsheet.remove_duplicates` / `spreadsheet.find_duplicates`.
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

/// Deterministic scan output produced by [`scan_duplicates`] and consumed verbatim by [`apply_dedupe_plan`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DedupeScanResult {
    pub spec: DedupeSpec,
    pub scanned_rows: usize,
    pub duplicate_rows: Vec<u32>,
    pub kept_rows: Vec<u32>,
    /// Exact `(from_row, to_row)` mapping for every kept row inside `range`.
    pub row_movement_map: Vec<(u32, u32)>,
    pub elapsed_ms: u64,
}

/// Structured execution result matching `GearSheet_Skills_1.0/result.schema.json`.
#[derive(Clone, Debug, Serialize)]
pub struct NativeDispatchResult {
    pub status: &'static str, // "ok" | "no_change" | "unsupported"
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
/// Preview and `apply_dedupe_plan` use THIS EXACT result — zero divergence!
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
        for tbl in &sheet.tables {
            if ranges_overlap(tbl.range, spec.range) && tbl.range != spec.range {
                return Err(format!(
                    "Phạm vi chồng lấn một phần với bảng Excel `{}` — từ chối tự động dịch hàng để tránh hỏng cấu trúc bảng.",
                    tbl.name
                ));
            }
        }
    }

    let hidden_set: HashSet<u32> = if spec.row_scope == RowScope::VisibleOnly {
        sheet.hidden_rows.keys().copied().collect()
    } else {
        HashSet::new()
    };

    let cell_index = build_row_cell_index(sheet, spec.range, first_data_row);
    // Distinguish completely-blank rows from data rows that have an empty key column cell!
    let mut non_empty_rows: HashSet<u32> = HashSet::new();
    for (&(r, _), v) in &cell_index {
        if !matches!(v, CellValue::Empty) {
            non_empty_rows.insert(r);
        }
    }

    // Candidate data rows (in `VisibleOnly`, hidden rows are NEVER scanned or moved!)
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
    let kept_rows: Vec<u32> = candidate_rows
        .iter()
        .copied()
        .filter(|r| duplicate_rows.binary_search(r).is_err())
        .collect();

    // Build exact movement map:
    // - In `VisibleOnly`: map kept visible rows strictly onto visible slots (hidden rows stay UNTOUCHED!).
    // - In `All`: compact kept data rows cleanly from `first_data_row` upward.
    let target_slots: Vec<u32> = if spec.row_scope == RowScope::VisibleOnly {
        (first_data_row..=spec.range.last_row)
            .filter(|r| !hidden_set.contains(r))
            .collect()
    } else {
        (first_data_row..=spec.range.last_row).collect()
    };
    let row_movement_map: Vec<(u32, u32)> = kept_rows
        .iter()
        .enumerate()
        .filter_map(|(i, &from_row)| target_slots.get(i).map(|&to_row| (from_row, to_row)))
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

/// Applies the EXACT pre-validated [`DedupeScanResult`] atomically via `SheetCommand::ApplyDedupePlan`
/// (single transaction, single `Ctrl+Z`, preserves styles/formulas/comments/hyperlinks/hidden rows!).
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
            "Dữ liệu đã thay đổi sau khi xem trước (revision cũ `{}` != hiện tại `{}`) — hủy xóa trùng, vui lòng xem trước lại.",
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

    // Zero duplicates = NoChange (0 mutations, 0 Undo entry, 0 errors)!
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

    // Execute the EXACT pre-validated plan via `SheetCommand::ApplyDedupePlan`!
    open.document
        .execute(vec![Command::Sheet(SheetCommand::ApplyDedupePlan {
            sheet: slide_id,
            range: plan.spec.range,
            row_movement: plan.row_movement_map.clone(),
            remove_rows: plan.duplicate_rows.clone(),
            header: plan.spec.has_header,
        })])
        .map_err(|e| format!("Lỗi thực thi xóa trùng: {e}"))?;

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
    let has_header = cmd.args.get("has_header").and_then(Value::as_bool).unwrap_or(false);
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

/// Evaluates Excel `COUNTIF` / `SUMIF` criteria (`>N`, `>=N`, `<N`, `<=N`, `<>val`, `=val`, wildcards `*`/`?`).
fn matches_excel_criteria(val: &CellValue, criteria: &str) -> bool {
    let c = criteria.trim();
    if let Some(rest) = c.strip_prefix(">=") {
        return rest.trim().parse::<f64>().ok().is_some_and(|rhs| matches!(val, CellValue::Number(n) if *n >= rhs));
    }
    if let Some(rest) = c.strip_prefix("<=") {
        return rest.trim().parse::<f64>().ok().is_some_and(|rhs| matches!(val, CellValue::Number(n) if *n <= rhs));
    }
    if let Some(rest) = c.strip_prefix("<>") {
        let rhs = rest.trim();
        if rhs.is_empty() {
            return !matches!(val, CellValue::Empty);
        }
        return !matches_excel_criteria(val, rhs);
    }
    if let Some(rest) = c.strip_prefix('>') {
        return rest.trim().parse::<f64>().ok().is_some_and(|rhs| matches!(val, CellValue::Number(n) if *n > rhs));
    }
    if let Some(rest) = c.strip_prefix('<') {
        return rest.trim().parse::<f64>().ok().is_some_and(|rhs| matches!(val, CellValue::Number(n) if *n < rhs));
    }
    let target = c.strip_prefix('=').unwrap_or(c).trim();
    if target.is_empty() {
        return matches!(val, CellValue::Empty);
    }
    if let Ok(rhs_num) = target.parse::<f64>() {
        return matches!(val, CellValue::Number(n) if (*n - rhs_num).abs() < 1e-12);
    }
    match val {
        CellValue::Text(t) => {
            let tl = t.to_lowercase();
            let ql = target.to_lowercase();
            if ql.contains('*') || ql.contains('?') {
                simple_wildcard(&tl.chars().collect::<Vec<_>>(), &ql.chars().collect::<Vec<_>>())
            } else {
                tl == ql
            }
        }
        CellValue::Bool(b) => target.eq_ignore_ascii_case(if *b { "TRUE" } else { "FALSE" }),
        _ => false,
    }
}

fn simple_wildcard(t: &[char], p: &[char]) -> bool {
    let (mut ti, mut pi) = (0usize, 0usize);
    let (mut star_p, mut star_t) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            ti += 1;
            pi += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_p = Some(pi);
            pi += 1;
            star_t = ti;
        } else if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Parses `dd/MM/yyyy` (or `d/M/yyyy`, `yyyy-MM-dd`) into an Excel 1900 serial date number.
pub fn parse_vietnamese_date_to_excel_serial(raw: &str) -> Option<f64> {
    let t = raw.trim();
    if t.is_empty() {
        return None;
    }
    let (d, m, y): (u32, u32, i32) = if let Some((a, rest)) = t.split_once('/') {
        let (b, c) = rest.split_once('/')?;
        (a.trim().parse().ok()?, b.trim().parse().ok()?, c.trim().parse().ok()?)
    } else if let Some((a, rest)) = t.split_once('-') {
        let (b, c) = rest.split_once('-')?;
        if a.trim().len() == 4 {
            (c.trim().parse().ok()?, b.trim().parse().ok()?, a.trim().parse().ok()?)
        } else {
            (a.trim().parse().ok()?, b.trim().parse().ok()?, c.trim().parse().ok()?)
        }
    } else {
        return None;
    };
    if !(1900..=9999).contains(&y) || !(1..=12).contains(&m) {
        return None;
    }
    let is_leap = (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0);
    let max_d = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => if is_leap { 29 } else { 28 },
        _ => return None,
    };
    if d == 0 || d > max_d {
        return None;
    }
    // Howard Hinnant civil-from-days formula relative to Excel epoch 1899-12-30 (accounts for Excel 1900 leap bug)
    let adj_y = y - if m <= 2 { 1 } else { 0 };
    let era = if adj_y >= 0 { adj_y } else { adj_y - 399 } / 400;
    let yoe = (adj_y - era * 400) as u32;
    let doy = (153 * (m + if m > 2 { 0 } else { 12 } - 3) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days_since_epoch = era * 146_097 + doe as i32 - 719_468; // days since 1970-01-01
    let excel_serial = days_since_epoch + 25_569; // 1970-01-01 is serial 25569 in Excel
    Some(excel_serial as f64)
}

/// Unified **SheetCommandDispatcher** covering all 25 native skills in `GearSheet_Skills_1.0/registry.json`.
pub struct SheetCommandDispatcher;

impl SheetCommandDispatcher {
    /// Checks authoritative read-only state from live `Service` & `Sheet` (NEVER trusts `cmd.read_only`!).
    fn ensure_writable(service: &mut Service, doc_id: &str, sheet_id: &str) -> Result<(), String> {
        let sheet = find_sheet_ref(service, doc_id, sheet_id)?;
        if sheet.protection.is_some() {
            return Err("Trang tính đang được bảo vệ (Sheet Protection) — không thể ghi dữ liệu.".into());
        }
        Ok(())
    }

    pub fn dispatch(
        service: &mut Service,
        doc_id: &str,
        cmd: &NativeSheetCommand,
    ) -> Result<NativeDispatchResult, String> {
        let before_rev = service
            .document_state(doc_id)
            .ok_or_else(|| "Không tìm thấy workbook đang mở.".to_string())?;

        // Enforce strict revision check when caller supplied a non-empty revision
        if !cmd.revision.is_empty() && cmd.revision != before_rev {
            return Err(format!(
                "Revision không khớp (yêu cầu `{}` != hiện tại `{}`) — hủy thao tác để bảo toàn dữ liệu.",
                cmd.revision, before_rev
            ));
        }

        match cmd.skill_id.as_str() {
            "spreadsheet.find_duplicates" => {
                let spec = dedupe_spec_from_command(cmd)?;
                let sheet = find_sheet_ref(service, doc_id, &spec.sheet_id)?;
                let scan = scan_duplicates(&sheet, &spec, false)?;
                let key_labels = spec.key_columns.iter().map(|&c| col_to_letters(c)).collect::<Vec<_>>().join(", ");
                let sample_rows: Vec<String> = scan.duplicate_rows.iter().take(12).map(|r| (r + 1).to_string()).collect();
                let sample_note = if sample_rows.is_empty() { String::new() } else { format!("\nCác dòng trùng (mẫu): {}", sample_rows.join(", ")) };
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
                        scan.duplicate_rows.len(), scan.scanned_rows, spec.range_a1, key_labels
                    ),
                    badge_vi: "GearEngine · 0 token",
                    metrics: json!({ "scanned_rows": scan.scanned_rows, "duplicate_rows": scan.duplicate_rows.len(), "elapsed_ms": scan.elapsed_ms, "provider_calls": 0 }),
                })
            }
            "spreadsheet.remove_duplicates" => {
                Self::ensure_writable(service, doc_id, &cmd.sheet_id)?;
                let mut spec = dedupe_spec_from_command(cmd)?;
                if spec.revision.is_empty() {
                    spec.revision = before_rev;
                }
                let sheet = find_sheet_ref(service, doc_id, &spec.sheet_id)?;
                let plan = scan_duplicates(&sheet, &spec, true)?;
                apply_dedupe_plan(service, doc_id, &plan)
            }
            "spreadsheet.find" => {
                let query = cmd.args.get("query").and_then(Value::as_str).unwrap_or("").trim();
                if query.is_empty() {
                    return Err("Thiếu từ khóa `query` để tìm kiếm.".into());
                }
                let match_opts = gear_spreadsheet::MatchOptions {
                    match_case: cmd.args.get("match_case").and_then(Value::as_bool).unwrap_or(false),
                    whole_cell: cmd.args.get("whole_cell").and_then(Value::as_bool).unwrap_or(false),
                    wildcard: cmd.args.get("wildcard").and_then(Value::as_bool).unwrap_or(true),
                    accent_insensitive: cmd.args.get("accent_insensitive").and_then(Value::as_bool).unwrap_or(false),
                    normalize_whitespace: true,
                };
                let search_wb = cmd.args.get("search_workbook").and_then(Value::as_bool).unwrap_or(false);
                let bounds = cmd.args.get("range").and_then(Value::as_str).and_then(parse_a1_range);
                let open = service.open_document(doc_id).map_err(|e| format!("{e}"))?;
                let pres = open.document.presentation();
                let mut hits = Vec::new();
                let mut scanned = 0usize;
                for slide in &pres.slides {
                    let sname = slide.name.clone().unwrap_or_else(|| format!("sheet-{}", slide.id.0));
                    if !search_wb && sname != cmd.sheet_id && format!("sheet-{}", slide.id.0) != cmd.sheet_id {
                        continue;
                    }
                    let Some(sheet) = slide.shapes.iter().find_map(|sh| match &sh.kind {
                        ibis_doc_model::ShapeKind::Sheet(s) => Some(s.as_ref()),
                        _ => None,
                    }) else {
                        continue;
                    };
                    for c in &sheet.cells {
                        if let Some(ref b) = bounds
                            && (c.row < b.first_row || c.row > b.last_row || c.column < b.first_col || c.column > b.last_col)
                        {
                            continue;
                        }
                        scanned += 1;
                        if !c.text.is_empty() && gear_spreadsheet::is_text_match(&c.text, query, match_opts) {
                            hits.push(json!({
                                "sheet": sname,
                                "cell": format!("{}{}", col_to_letters(c.column), c.row + 1),
                                "row": c.row,
                                "column": c.column,
                                "text": c.text
                            }));
                        }
                    }
                }
                let count = hits.len();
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
                        "Tìm thấy {count} ô khớp `{query}` (đã quét {scanned} ô).\nGearEngine · 0 token"
                    ),
                    badge_vi: "GearEngine · 0 token",
                    metrics: json!({
                        "exact_total": count,
                        "scanned_cells": scanned,
                        "complete": true,
                        "matches": hits,
                        "provider_calls": 0
                    }),
                })
            }
            "spreadsheet.replace" => {
                Self::ensure_writable(service, doc_id, &cmd.sheet_id)?;
                let find_q = cmd.args.get("query").and_then(Value::as_str).ok_or_else(|| "Thiếu `query` cần thay thế.".to_string())?;
                let repl = cmd.args.get("replacement").and_then(Value::as_str).ok_or_else(|| "Thiếu `replacement` thay thế.".to_string())?;
                let match_opts = gear_spreadsheet::MatchOptions {
                    match_case: cmd.args.get("match_case").and_then(Value::as_bool).unwrap_or(false),
                    whole_cell: cmd.args.get("whole_cell").and_then(Value::as_bool).unwrap_or(false),
                    wildcard: cmd.args.get("wildcard").and_then(Value::as_bool).unwrap_or(true),
                    accent_insensitive: cmd.args.get("accent_insensitive").and_then(Value::as_bool).unwrap_or(false),
                    normalize_whitespace: true,
                };
                let _ = gear_spreadsheet::safe_replace_text("__probe__", find_q, repl, match_opts)?;
                let bounds = match cmd.args.get("range").and_then(Value::as_str) {
                    Some(r_str) => Some(
                        parse_a1_range(r_str)
                            .ok_or_else(|| format!("Phạm vi `{r_str}` không hợp lệ cho thay thế."))?,
                    ),
                    None => None,
                };
                let sheet = find_sheet_ref(service, doc_id, &cmd.sheet_id)?;
                if sheet.protection.is_some() {
                    return Err(format!("Sheet `{}` đang được bảo vệ (protected), không thể thay thế.", cmd.sheet_id));
                }
                let mut edits = Vec::new();
                for c in &sheet.cells {
                    if let Some(ref b) = bounds
                        && (c.row < b.first_row || c.row > b.last_row || c.column < b.first_col || c.column > b.last_col)
                    {
                        continue;
                    }
                    if sheet.formula_is_hidden(c) || c.formula.is_some() {
                        continue;
                    }
                    if let CellValue::Text(ref t) = c.value
                        && let Some(after) = gear_spreadsheet::safe_replace_text(t, find_q, repl, match_opts)?
                        && after != *t
                    {
                        edits.push(ibis_doc_model::sheet_command::CellEdit {
                            row: c.row,
                            column: c.column,
                            input: ibis_doc_model::sheet_command::CellInput::Value(CellValue::Text(after)),
                        });
                    }
                }
                let changed = edits.len() as u64;
                if changed > 0 {
                    let open = service.open_document(doc_id).map_err(|e| format!("{e}"))?;
                    let slide_id = open
                        .document
                        .presentation()
                        .slides
                        .iter()
                        .find(|s| s.name.as_deref() == Some(cmd.sheet_id.as_str()) || format!("sheet-{}", s.id.0) == cmd.sheet_id)
                        .map(|s| s.id)
                        .ok_or_else(|| "Không tìm thấy sheet.".to_string())?;
                    open.document
                        .execute(vec![Command::Sheet(SheetCommand::SetCells { sheet: slide_id, edits })])
                        .map_err(|e| format!("Lỗi thay thế: {e}"))?;
                }
                let after_rev = service.document_state(doc_id).unwrap_or_default();
                Ok(NativeDispatchResult {
                    status: if changed == 0 { "no_change" } else { "ok" },
                    skill_id: cmd.skill_id.clone(),
                    workbook_id: cmd.workbook_id.clone(),
                    sheet_id: cmd.sheet_id.clone(),
                    before_revision: before_rev,
                    after_revision: after_rev,
                    modified: changed > 0,
                    provider_calls: 0,
                    summary_vi: format!("Đã thay thế `{find_q}` → `{repl}` ({changed} ô).\nGearEngine · 0 token"),
                    badge_vi: "GearEngine · 0 token",
                    metrics: json!({ "replaced": changed, "provider_calls": 0 }),
                })
            }
            "spreadsheet.sort" => {
                Self::ensure_writable(service, doc_id, &cmd.sheet_id)?;
                let range = cmd.args.get("range").and_then(Value::as_str).ok_or_else(|| "Thiếu `range` để sắp xếp.".to_string())?;
                let cols: Vec<&str> = cmd
                    .args
                    .get("key_columns")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                if cols.is_empty() {
                    return Err("Thiếu cột sắp xếp.".to_string());
                }
                let desc = cmd.args.get("descending").and_then(Value::as_bool).unwrap_or(false);
                let has_header = cmd.args.get("has_header").and_then(Value::as_bool).unwrap_or(true);
                let keys: Vec<Value> = cols
                    .iter()
                    .map(|&c| json!({ "column": c, "order": if desc { "descending" } else { "ascending" } }))
                    .collect();
                let res = service
                    .call("xlsx_sort_range", &json!({
                        "document_id": doc_id,
                        "sheet": cmd.sheet_id,
                        "range": range,
                        "keys": keys,
                        "has_header": has_header
                    }))
                    .map_err(|e| format!("Lỗi sắp xếp: {e}"))?;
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
                    summary_vi: format!("Đã sắp xếp {range} theo cột {} ({}).\nGearEngine · 0 token", cols.join(", "), if desc { "giảm dần" } else { "tăng dần" }),
                    badge_vi: "GearEngine · 0 token",
                    metrics: res,
                })
            }
            "spreadsheet.filter" => {
                Self::ensure_writable(service, doc_id, &cmd.sheet_id)?;
                let range = cmd.args.get("range").and_then(Value::as_str).ok_or_else(|| "Thiếu `range` để bật bộ lọc.".to_string())?;
                let res = service
                    .call("xlsx_set_auto_filter", &json!({ "document_id": doc_id, "sheet": cmd.sheet_id, "range": range }))
                    .map_err(|e| format!("Lỗi bộ lọc: {e}"))?;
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
                    summary_vi: format!("Đã áp dụng bộ lọc AutoFilter cho phạm vi {range}.\nGearEngine · 0 token"),
                    badge_vi: "GearEngine · 0 token",
                    metrics: res,
                })
            }
            "spreadsheet.cleanup_text" => {
                Self::ensure_writable(service, doc_id, &cmd.sheet_id)?;
                let range = cmd.args.get("range").and_then(Value::as_str).ok_or_else(|| "Thiếu `range` cần làm sạch.".to_string())?;
                let res = service
                    .call("xlsx_normalize_range", &json!({
                        "document_id": doc_id,
                        "sheet": cmd.sheet_id,
                        "range": range,
                        "operations": ["trim", "collapse_spaces"]
                    }))
                    .map_err(|e| format!("Lỗi làm sạch văn bản: {e}"))?;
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
                    summary_vi: format!("Đã chuẩn hóa khoảng trắng trong phạm vi {range}.\nGearEngine · 0 token"),
                    badge_vi: "GearEngine · 0 token",
                    metrics: res,
                })
            }
            "spreadsheet.delete_blank_rows" => {
                Self::ensure_writable(service, doc_id, &cmd.sheet_id)?;
                let range_str = cmd.args.get("range").and_then(Value::as_str).ok_or_else(|| "Thiếu `range` cần xóa dòng trống.".to_string())?;
                let a1 = parse_a1_range(range_str).ok_or_else(|| format!("Phạm vi `{range_str}` không hợp lệ."))?;
                let range = CellRange { first_row: a1.first_row, last_row: a1.last_row, first_column: a1.first_col, last_column: a1.last_col };
                let sheet = find_sheet_ref(service, doc_id, &cmd.sheet_id)?;
                let mut non_empty = HashSet::new();
                for c in &sheet.cells {
                    if c.row >= range.first_row && c.row <= range.last_row && c.column >= range.first_column && c.column <= range.last_column && !matches!(c.value, CellValue::Empty) {
                        non_empty.insert(c.row);
                    }
                }
                let mut kept = Vec::new();
                let mut removed = Vec::new();
                for r in range.first_row..=range.last_row {
                    if non_empty.contains(&r) { kept.push(r); } else { removed.push(r); }
                }
                let movement: Vec<(u32, u32)> = kept.iter().enumerate().map(|(i, &from)| (from, range.first_row + i as u32)).collect();
                let needs_shift = movement.iter().any(|(f, t)| f != t);
                if !needs_shift {
                    return Ok(NativeDispatchResult {
                        status: "no_change",
                        skill_id: cmd.skill_id.clone(),
                        workbook_id: cmd.workbook_id.clone(),
                        sheet_id: cmd.sheet_id.clone(),
                        before_revision: before_rev.clone(),
                        after_revision: before_rev,
                        modified: false,
                        provider_calls: 0,
                        summary_vi: format!("Không có dòng trống xen kẽ cần xóa trong phạm vi {range_str}.\nGearEngine · 0 token"),
                        badge_vi: "GearEngine · 0 token",
                        metrics: json!({ "removed_blank_rows": 0, "provider_calls": 0 }),
                    });
                }
                let open = service.open_document(doc_id).map_err(|e| format!("{e}"))?;
                let slide_id = open.document.presentation().slides.iter().find(|s| s.name.as_deref() == Some(cmd.sheet_id.as_str()) || format!("sheet-{}", s.id.0) == cmd.sheet_id).map(|s| s.id).ok_or_else(|| "Không tìm thấy sheet.".to_string())?;
                open.document
                    .execute(vec![Command::Sheet(SheetCommand::ApplyDedupePlan {
                        sheet: slide_id,
                        range,
                        row_movement: movement,
                        remove_rows: removed.clone(),
                        header: false,
                    })])
                    .map_err(|e| format!("Lỗi xóa dòng trống: {e}"))?;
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
                    summary_vi: format!("Đã loại bỏ {} dòng trống trong phạm vi {range_str}, còn {} hàng dữ liệu.\nGearEngine · 0 token", removed.len(), kept.len()),
                    badge_vi: "GearEngine · 0 token",
                    metrics: json!({ "removed_blank_rows": removed.len(), "remaining_rows": kept.len(), "provider_calls": 0 }),
                })
            }
            "spreadsheet.convert_type" => {
                Self::ensure_writable(service, doc_id, &cmd.sheet_id)?;
                let range_str = cmd.args.get("range").and_then(Value::as_str).ok_or_else(|| "Thiếu `range` cần chuyển kiểu.".to_string())?;
                let target_type = cmd.args.get("target_type").and_then(Value::as_str).ok_or_else(|| "Thiếu `target_type` (text|number|date).".to_string())?;
                if target_type == "date" {
                    // P0.4: Dedicated Vietnamese dd/MM/yyyy -> Excel Date Serial converter (rejects invalid dates!).
                    let a1 = parse_a1_range(range_str).ok_or_else(|| format!("Phạm vi `{range_str}` không hợp lệ."))?;
                    let sheet = find_sheet_ref(service, doc_id, &cmd.sheet_id)?;
                    let mut converted = 0usize;
                    let mut invalid_cells = Vec::new();
                    let mut edits = Vec::new();
                    for c in &sheet.cells {
                        if c.row >= a1.first_row && c.row <= a1.last_row && c.column >= a1.first_col && c.column <= a1.last_col {
                            if let CellValue::Text(ref t) = c.value {
                                if t.trim().is_empty() { continue; }
                                if let Some(serial) = parse_vietnamese_date_to_excel_serial(t) {
                                    edits.push(ibis_doc_model::sheet_command::CellEdit {
                                        row: c.row,
                                        column: c.column,
                                        input: ibis_doc_model::sheet_command::CellInput::Value(CellValue::Number(serial)),
                                    });
                                    converted += 1;
                                } else {
                                    invalid_cells.push(format!("{}{}:`{}`", col_to_letters(c.column), c.row + 1, t));
                                }
                            }
                        }
                    }
                    if !invalid_cells.is_empty() && !cmd.args.get("skip_invalid").and_then(Value::as_bool).unwrap_or(false) {
                        return Err(format!("Phát hiện {} ngày không hợp lệ (chưa ghi): {}.", invalid_cells.len(), invalid_cells.into_iter().take(5).collect::<Vec<_>>().join(", ")));
                    }
                    if edits.is_empty() {
                        return Ok(NativeDispatchResult {
                            status: "no_change",
                            skill_id: cmd.skill_id.clone(),
                            workbook_id: cmd.workbook_id.clone(),
                            sheet_id: cmd.sheet_id.clone(),
                            before_revision: before_rev.clone(),
                            after_revision: before_rev,
                            modified: false,
                            provider_calls: 0,
                            summary_vi: format!("Không có chuỗi ngày cần chuyển đổi trong {range_str}.\nGearEngine · 0 token"),
                            badge_vi: "GearEngine · 0 token",
                            metrics: json!({ "converted": 0, "provider_calls": 0 }),
                        });
                    }
                    let open = service.open_document(doc_id).map_err(|e| format!("{e}"))?;
                    let slide_id = open.document.presentation().slides.iter().find(|s| s.name.as_deref() == Some(cmd.sheet_id.as_str()) || format!("sheet-{}", s.id.0) == cmd.sheet_id).map(|s| s.id).ok_or_else(|| "Không tìm thấy sheet.".to_string())?;
                    open.document.execute(vec![Command::Sheet(SheetCommand::SetCells { sheet: slide_id, edits })]).map_err(|e| format!("{e}"))?;
                    let _ = service.call("xlsx_set_format", &json!({ "document_id": doc_id, "sheet": cmd.sheet_id, "range": range_str, "number_format": "dd/mm/yyyy" }));
                    let after_rev = service.document_state(doc_id).unwrap_or_default();
                    return Ok(NativeDispatchResult {
                        status: "ok",
                        skill_id: cmd.skill_id.clone(),
                        workbook_id: cmd.workbook_id.clone(),
                        sheet_id: cmd.sheet_id.clone(),
                        before_revision: before_rev,
                        after_revision: after_rev,
                        modified: true,
                        provider_calls: 0,
                        summary_vi: format!("Đã chuẩn hóa {converted} ô ngày sang định dạng dd/MM/yyyy trong {range_str}.\nGearEngine · 0 token"),
                        badge_vi: "GearEngine · 0 token",
                        metrics: json!({ "converted": converted, "provider_calls": 0 }),
                    });
                }
                if !matches!(target_type, "text" | "number") {
                    return Err(format!("target_type `{target_type}` không hợp lệ (chỉ hỗ trợ text|number|date)."));
                }
                let res = service
                    .call("xlsx_convert_range_type", &json!({
                        "document_id": doc_id,
                        "sheet": cmd.sheet_id,
                        "range": range_str,
                        "target_type": target_type,
                        "include_header": cmd.args.get("include_header").and_then(Value::as_bool).unwrap_or(false)
                    }))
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
                    summary_vi: format!("Đã chuyển kiểu dữ liệu phạm vi {range_str} sang `{target_type}`.\nGearEngine · 0 token"),
                    badge_vi: "GearEngine · 0 token",
                    metrics: res,
                })
            }
            "spreadsheet.range_transfer" => {
                // P0.4: Exact typed contract adapter matching `tools_xlsx_analytics.rs::copy_or_move_range` (`mode`, `overwrite`, `target_sheet`)!
                let src = cmd.args.get("source_range").and_then(Value::as_str).ok_or_else(|| "Thiếu `source_range`.".to_string())?;
                let dst = cmd.args.get("target_range").and_then(Value::as_str).ok_or_else(|| "Thiếu `target_range`.".to_string())?;
                let target_sheet = cmd.args.get("target_sheet").and_then(Value::as_str).unwrap_or(&cmd.sheet_id);
                Self::ensure_writable(service, doc_id, target_sheet)?;
                let op = cmd.args.get("operation").and_then(Value::as_str).unwrap_or("copy");
                if op == "move" {
                    Self::ensure_writable(service, doc_id, &cmd.sheet_id)?;
                }
                let mode = cmd.args.get("mode").and_then(Value::as_str).unwrap_or_else(|| {
                    if cmd.args.get("values_only").and_then(Value::as_bool).unwrap_or(false) { "values" } else { "all" }
                });
                if !matches!(mode, "all" | "values" | "formulas" | "formatting") {
                    return Err(format!("Tham số `mode` không hợp lệ: `{mode}`."));
                }
                let overwrite_policy = cmd.args.get("overwrite").and_then(Value::as_str).unwrap_or_else(|| {
                    if cmd.args.get("skip_non_empty").and_then(Value::as_bool).unwrap_or(false) { "skip_non_empty" } else { "replace" }
                });
                // Preflight `reject_non_empty` before calling backend!
                if overwrite_policy == "reject_non_empty" {
                    let dst_a1 = parse_a1_range(dst).ok_or_else(|| format!("Phạm vi đích `{dst}` không hợp lệ."))?;
                    let tgt_sheet_ref = find_sheet_ref(service, doc_id, target_sheet)?;
                    let occupied = tgt_sheet_ref.cells.iter().any(|c| {
                        c.row >= dst_a1.first_row && c.row <= dst_a1.last_row && c.column >= dst_a1.first_col && c.column <= dst_a1.last_col && !matches!(c.value, CellValue::Empty)
                    });
                    if occupied {
                        return Err(format!("Vùng đích {target_sheet}!{dst} đã có dữ liệu — từ chối ghi đè theo chính sách `reject_non_empty`."));
                    }
                }
                let backend_overwrite = if overwrite_policy == "skip_non_empty" { "skip_non_empty" } else { "replace" };
                let tool = if op == "move" { "xlsx_move_range" } else { "xlsx_copy_range" };
                let res = service
                    .call(tool, &json!({
                        "document_id": doc_id,
                        "sheet": cmd.sheet_id,
                        "target_sheet": target_sheet,
                        "source_range": src,
                        "target_range": dst,
                        "mode": mode,
                        "overwrite": backend_overwrite
                    }))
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
                    summary_vi: format!("Đã {} {src} → {target_sheet}!{dst} (mode={mode}, overwrite={overwrite_policy}).\nGearEngine · 0 token", if op == "move" { "di chuyển" } else { "sao chép" }),
                    badge_vi: "GearEngine · 0 token",
                    metrics: res,
                })
            }
            "spreadsheet.fill" => {
                Self::ensure_writable(service, doc_id, &cmd.sheet_id)?;
                let target_range = cmd.args.get("range").and_then(Value::as_str).ok_or_else(|| "Thiếu `range` cần fill.".to_string())?;
                let a1 = parse_a1_range(target_range).ok_or_else(|| format!("Phạm vi `{target_range}` không hợp lệ."))?;
                let formula = cmd.args.get("formula").and_then(Value::as_str).ok_or_else(|| "Thiếu `formula` mẫu để fill.".to_string())?;
                let col_lbl = col_to_letters(a1.first_col);
                let res = service
                    .call("xlsx_fill_formula_column", &json!({
                        "document_id": doc_id,
                        "sheet": cmd.sheet_id,
                        "column": col_lbl,
                        "from_row": a1.first_row + 1,
                        "to_row": a1.last_row + 1,
                        "formula_template": formula
                    }))
                    .map_err(|e| format!("Lỗi điền công thức: {e}"))?;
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
                    summary_vi: format!("Đã fill công thức `{formula}` xuống {target_range}.\nGearEngine · 0 token"),
                    badge_vi: "GearEngine · 0 token",
                    metrics: res,
                })
            }
            "spreadsheet.aggregate" => {
                // P0.5: Excel-accurate read-only aggregation (ZERO fallback to SUM, propagates Excel errors,
                // empty AVERAGE -> #DIV/0!, never returns Infinity/NaN!).
                let range_str = cmd.args.get("range").and_then(Value::as_str).ok_or_else(|| "Thiếu `range` cần tính toán.".to_string())?;
                let func = cmd.args.get("function").and_then(Value::as_str).ok_or_else(|| "Thiếu tên hàm `function`.".to_string())?.to_ascii_uppercase();
                let a1 = parse_a1_range(range_str).ok_or_else(|| format!("Phạm vi `{range_str}` không hợp lệ."))?;
                let sheet = find_sheet_ref(service, doc_id, &cmd.sheet_id)?;

                let mut nums: Vec<f64> = Vec::new();
                let mut non_empty_count = 0usize;
                for c in &sheet.cells {
                    if c.row >= a1.first_row && c.row <= a1.last_row && c.column >= a1.first_col && c.column <= a1.last_col {
                        match &c.value {
                            CellValue::Error(e) => {
                                if !matches!(func.as_str(), "COUNT" | "COUNTA" | "COUNTIF") {
                                    return Err(format!("Phạm vi {range_str} chứa lỗi công thức Excel ({e:?}) tại {}{}.", col_to_letters(c.column), c.row + 1));
                                }
                                non_empty_count += 1;
                            }
                            CellValue::Number(n) => {
                                if n.is_finite() {
                                    nums.push(*n);
                                }
                                non_empty_count += 1;
                            }
                            CellValue::Empty => {}
                            _ => {
                                non_empty_count += 1;
                            }
                        }
                    }
                }

                let result_val: f64 = match func.as_str() {
                    "SUM" => nums.iter().sum(),
                    "COUNT" => nums.len() as f64,
                    "COUNTA" => non_empty_count as f64,
                    "AVERAGE" => {
                        if nums.is_empty() {
                            return Err(format!("#DIV/0!: Phạm vi {range_str} không có giá trị số nào để tính AVERAGE."));
                        }
                        nums.iter().sum::<f64>() / nums.len() as f64
                    }
                    "MIN" => nums.iter().copied().reduce(f64::min).unwrap_or(0.0),
                    "MAX" => nums.iter().copied().reduce(f64::max).unwrap_or(0.0),
                    "COUNTIF" => {
                        let criteria = cmd.args.get("criteria").and_then(Value::as_str).ok_or_else(|| "COUNTIF bắt buộc có tham số `criteria`.".to_string())?;
                        let mut matched = 0usize;
                        for r in a1.first_row..=a1.last_row {
                            for col in a1.first_col..=a1.last_col {
                                let v = sheet.cell(r, col).map(|c| &c.value).unwrap_or(&CellValue::Empty);
                                if matches_excel_criteria(v, criteria) {
                                    matched += 1;
                                }
                            }
                        }
                        matched as f64
                    }
                    "SUMIF" => {
                        let criteria = cmd.args.get("criteria").and_then(Value::as_str).ok_or_else(|| "SUMIF bắt buộc có tham số `criteria`.".to_string())?;
                        let sum_a1 = match cmd.args.get("sum_range").and_then(Value::as_str) {
                            Some(sr) => parse_a1_range(sr).ok_or_else(|| format!("Phạm vi `sum_range` `{sr}` không hợp lệ."))?,
                            None => a1,
                        };
                        let rows_h = a1.last_row - a1.first_row + 1;
                        let cols_w = a1.last_col - a1.first_col + 1;
                        let mut total = 0.0f64;
                        for dr in 0..rows_h {
                            for dc in 0..cols_w {
                                let crit_v = sheet.cell(a1.first_row + dr, a1.first_col + dc).map(|c| &c.value).unwrap_or(&CellValue::Empty);
                                if matches_excel_criteria(crit_v, criteria) {
                                    let sv = sheet.cell(sum_a1.first_row + dr, sum_a1.first_col + dc).map(|c| &c.value).unwrap_or(&CellValue::Empty);
                                    match sv {
                                        CellValue::Number(n) if n.is_finite() => total += *n,
                                        CellValue::Error(e) => return Err(format!("SUMIF gặp lỗi Excel ({e:?}) tại ô đích.")),
                                        _ => {}
                                    }
                                }
                            }
                        }
                        total
                    }
                    other => return Err(format!("Hàm `{other}` chưa được hỗ trợ trong GearCalc aggregate (chỉ hỗ trợ SUM, COUNT, COUNTA, AVERAGE, MIN, MAX, COUNTIF, SUMIF).")),
                };
                if !result_val.is_finite() {
                    return Err(format!("Kết quả {func}({range_str}) không hợp lệ (NaN/Infinity)."));
                }
                Ok(NativeDispatchResult {
                    status: "ok",
                    skill_id: cmd.skill_id.clone(),
                    workbook_id: cmd.workbook_id.clone(),
                    sheet_id: cmd.sheet_id.clone(),
                    before_revision: before_rev.clone(),
                    after_revision: before_rev,
                    modified: false,
                    provider_calls: 0,
                    summary_vi: format!("{func}({range_str}) = {result_val} (tính chính xác trên {} ô số).\nGearEngine · 0 token", nums.len()),
                    badge_vi: "GearEngine · 0 token",
                    metrics: json!({ "function": func, "range": range_str, "value": result_val, "numeric_cells": nums.len(), "provider_calls": 0 }),
                })
            }
            "spreadsheet.formula_write" => {
                // P0.4: Uses real registered `xlsx_set_cells` + non-empty target overwrite preflight!
                Self::ensure_writable(service, doc_id, &cmd.sheet_id)?;
                let cell_str = cmd.args.get("target_cell").and_then(Value::as_str).ok_or_else(|| "Thiếu `target_cell`.".to_string())?;
                let formula = cmd.args.get("formula").and_then(Value::as_str).ok_or_else(|| "Thiếu `formula`.".to_string())?;
                if !formula.trim().starts_with('=') {
                    return Err("Biểu thức công thức bắt buộc phải bắt đầu bằng dấu `=`.".into());
                }
                let cell_pos = parse_a1_cell(cell_str).ok_or_else(|| format!("Tọa độ ô đích `{cell_str}` không hợp lệ."))?;
                let allow_overwrite = cmd.args.get("overwrite").and_then(Value::as_bool).unwrap_or(false);
                if !allow_overwrite {
                    let sheet = find_sheet_ref(service, doc_id, &cmd.sheet_id)?;
                    if sheet.cell(cell_pos.row, cell_pos.col).is_some_and(|c| !matches!(c.value, CellValue::Empty)) {
                        return Err(format!("Ô đích {cell_str} đã có dữ liệu — cần xác nhận `overwrite: true` trước khi ghi đè công thức."));
                    }
                }
                let res = service
                    .call("xlsx_set_cells", &json!({
                        "document_id": doc_id,
                        "sheet": cmd.sheet_id,
                        "range": format!("{cell_str}:{cell_str}"),
                        "values": [[formula]]
                    }))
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
                    summary_vi: format!("Đã ghi công thức `{formula}` vào ô {cell_str}.\nGearEngine · 0 token"),
                    badge_vi: "GearEngine · 0 token",
                    metrics: res,
                })
            }
            "spreadsheet.formula_audit" => {
                // P0.4: Calls real `xlsx_audit_formulas` and reads exact returned fields (no silent 0 defaults!).
                let res = service
                    .call("xlsx_audit_formulas", &json!({ "document_id": doc_id, "sheet": cmd.sheet_id }))
                    .map_err(|e| format!("Lỗi kiểm tra công thức: {e}"))?;
                let formulas = res.get("total_formulas").and_then(Value::as_u64).ok_or_else(|| "Phản hồi xlsx_audit_formulas thiếu `total_formulas`.".to_string())?;
                let err_count = res.get("error_count").and_then(Value::as_u64).ok_or_else(|| "Phản hồi xlsx_audit_formulas thiếu `error_count`.".to_string())?;
                Ok(NativeDispatchResult {
                    status: "ok",
                    skill_id: cmd.skill_id.clone(),
                    workbook_id: cmd.workbook_id.clone(),
                    sheet_id: cmd.sheet_id.clone(),
                    before_revision: before_rev.clone(),
                    after_revision: before_rev,
                    modified: false,
                    provider_calls: 0,
                    summary_vi: format!("Đã kiểm tra {formulas} công thức: phát hiện {err_count} ô lỗi công thức.\nGearEngine · 0 token"),
                    badge_vi: "GearEngine · 0 token",
                    metrics: res,
                })
            }
            "spreadsheet.format_cells" => {
                Self::ensure_writable(service, doc_id, &cmd.sheet_id)?;
                let range = cmd.args.get("range").and_then(Value::as_str).ok_or_else(|| "Thiếu `range` để định dạng.".to_string())?;
                let mut fmt_args = serde_json::Map::new();
                fmt_args.insert("document_id".into(), Value::String(doc_id.into()));
                fmt_args.insert("sheet".into(), Value::String(cmd.sheet_id.clone()));
                fmt_args.insert("range".into(), Value::String(range.into()));
                if cmd.args.get("bold").and_then(Value::as_bool).unwrap_or(false) { fmt_args.insert("bold".into(), Value::Bool(true)); }
                if cmd.args.get("italic").and_then(Value::as_bool).unwrap_or(false) { fmt_args.insert("italic".into(), Value::Bool(true)); }
                if cmd.args.get("wrap").and_then(Value::as_bool).unwrap_or(false) { fmt_args.insert("wrap".into(), Value::Bool(true)); }
                if cmd.args.get("center").and_then(Value::as_bool).unwrap_or(false) { fmt_args.insert("horizontal".into(), Value::String("center".into())); }
                let res = service.call("xlsx_set_format", &Value::Object(fmt_args)).map_err(|e| format!("Lỗi định dạng: {e}"))?;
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
                    summary_vi: format!("Đã định dạng phạm vi {range}.\nGearEngine · 0 token"),
                    badge_vi: "GearEngine · 0 token",
                    metrics: res,
                })
            }
            "spreadsheet.merge_cells" => {
                Self::ensure_writable(service, doc_id, &cmd.sheet_id)?;
                let range = cmd.args.get("range").and_then(Value::as_str).ok_or_else(|| "Thiếu `range` để gộp/tách ô.".to_string())?;
                let unmerge = cmd.args.get("unmerge").and_then(Value::as_bool).unwrap_or(false);
                let tool = if unmerge { "xlsx_unmerge_cells" } else { "xlsx_merge_cells" };
                let res = service.call(tool, &json!({ "document_id": doc_id, "sheet": cmd.sheet_id, "range": range })).map_err(|e| format!("Lỗi gộp/tách ô: {e}"))?;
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
                    summary_vi: format!("Đã {} ô phạm vi {range}.\nGearEngine · 0 token", if unmerge { "bỏ gộp" } else { "gộp" }),
                    badge_vi: "GearEngine · 0 token",
                    metrics: res,
                })
            }
            "spreadsheet.clear_cells" => {
                Self::ensure_writable(service, doc_id, &cmd.sheet_id)?;
                let range = cmd.args.get("range").and_then(Value::as_str).ok_or_else(|| "Thiếu `range` cần xóa.".to_string())?;
                // P0 FIX (GearSheet 1.2 §6): NEVER default to destructive `"contents"` when `what`/`clear_mode` is missing or invalid!
                let raw_what = cmd
                    .args
                    .get("what")
                    .or_else(|| cmd.args.get("clear_mode"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| "Thiếu tham số `what` (contents|formats|all) — từ chối tự mặc định xóa dữ liệu.".to_string())?;
                let what = match raw_what {
                    "contents" | "formats" | "all" => raw_what,
                    other => {
                        return Err(format!(
                            "Giá trị `what = {other}` không hợp lệ (chỉ chấp nhận contents | formats | all)."
                        ));
                    }
                };
                let res = service
                    .call("xlsx_clear_cells", &json!({ "document_id": doc_id, "sheet": cmd.sheet_id, "range": range, "what": what }))
                    .map_err(|e| format!("Lỗi xóa ô: {e}"))?;
                let after_rev = service.document_state(doc_id).unwrap_or_default();
                let label_vi = match what {
                    "formats" => "định dạng (giữ nguyên dữ liệu/công thức)",
                    "all" => "toàn bộ nội dung và định dạng",
                    _ => "nội dung (giữ nguyên định dạng)",
                };
                Ok(NativeDispatchResult {
                    status: "ok",
                    skill_id: cmd.skill_id.clone(),
                    workbook_id: cmd.workbook_id.clone(),
                    sheet_id: cmd.sheet_id.clone(),
                    before_revision: before_rev,
                    after_revision: after_rev,
                    modified: true,
                    provider_calls: 0,
                    summary_vi: format!("Đã xóa {label_vi} trong phạm vi {range}.\nGearEngine · 0 token"),
                    badge_vi: "GearEngine · 0 token",
                    metrics: res,
                })
            }
            "spreadsheet.autofit" => {
                Self::ensure_writable(service, doc_id, &cmd.sheet_id)?;
                let range_str = cmd.args.get("range").and_then(Value::as_str).ok_or_else(|| "Thiếu `range` để AutoFit.".to_string())?;
                let a1 = parse_a1_range(range_str).ok_or_else(|| format!("Phạm vi `{range_str}` không hợp lệ."))?;
                let sheet = find_sheet_ref(service, doc_id, &cmd.sheet_id)?;
                let mut resized = 0usize;
                for col in a1.first_col..=a1.last_col {
                    let max_chars = sheet.cells.iter().filter(|c| c.column == col && c.row >= a1.first_row && c.row <= a1.last_row).map(|c| c.text.chars().count()).max().unwrap_or(8);
                    let width_pt = ((max_chars as f64 * 7.2) + 16.0).clamp(48.0, 360.0);
                    let col_lbl = col_to_letters(col);
                    service.call("xlsx_set_size", &json!({ "document_id": doc_id, "sheet": cmd.sheet_id, "axis": "column", "at": col_lbl, "size": width_pt })).map_err(|e| format!("Lỗi AutoFit: {e}"))?;
                    resized += 1;
                }
                let after_rev = service.document_state(doc_id).unwrap_or_default();
                Ok(NativeDispatchResult {
                    status: "ok",
                    skill_id: cmd.skill_id.clone(),
                    workbook_id: cmd.workbook_id.clone(),
                    sheet_id: cmd.sheet_id.clone(),
                    before_revision: before_rev,
                    after_revision: after_rev,
                    modified: resized > 0,
                    provider_calls: 0,
                    summary_vi: format!("Đã tự động chỉnh độ rộng {resized} cột trong {range_str}.\nGearEngine · 0 token"),
                    badge_vi: "GearEngine · 0 token",
                    metrics: json!({ "resized_columns": resized, "provider_calls": 0 }),
                })
            }
            "spreadsheet.row_column_structure" => {
                Self::ensure_writable(service, doc_id, &cmd.sheet_id)?;
                let op = cmd.args.get("operation").and_then(Value::as_str).ok_or_else(|| "Thiếu `operation` (insert_rows|delete_rows|insert_columns|delete_columns).".to_string())?;
                let at = cmd.args.get("at").and_then(Value::as_u64).ok_or_else(|| "Thiếu vị trí `at`.".to_string())?;
                let count = cmd.args.get("count").and_then(Value::as_u64).unwrap_or(1);
                let tool = match op {
                    "insert_rows" => "xlsx_insert_rows",
                    "delete_rows" => "xlsx_delete_rows",
                    "insert_columns" => "xlsx_insert_columns",
                    "delete_columns" => "xlsx_delete_columns",
                    other => return Err(format!("Thao tác cấu trúc `{other}` không được hỗ trợ.")),
                };
                let res = service.call(tool, &json!({ "document_id": doc_id, "sheet": cmd.sheet_id, "at": at, "count": count })).map_err(|e| format!("Lỗi cấu trúc hàng/cột: {e}"))?;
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
                    summary_vi: format!("Đã thực hiện `{op}` ({count} mục tại vị trí {at}).\nGearEngine · 0 token"),
                    badge_vi: "GearEngine · 0 token",
                    metrics: res,
                })
            }
            "spreadsheet.sheet_management" => {
                let op = cmd.args.get("operation").and_then(Value::as_str).ok_or_else(|| "Thiếu `operation` (add|rename|delete).".to_string())?;
                let res = match op {
                    "add" => {
                        let name = cmd.args.get("new_name").and_then(Value::as_str).ok_or_else(|| "Thiếu `new_name` khi thêm sheet.".to_string())?;
                        service.call("xlsx_add_sheet", &json!({ "document_id": doc_id, "name": name }))
                    }
                    "rename" => {
                        let name = cmd.args.get("new_name").and_then(Value::as_str).ok_or_else(|| "Thiếu `new_name` khi đổi tên sheet.".to_string())?;
                        service.call("xlsx_rename_sheet", &json!({ "document_id": doc_id, "sheet": cmd.sheet_id, "name": name }))
                    }
                    "delete" => service.call("xlsx_delete_sheet", &json!({ "document_id": doc_id, "sheet": cmd.sheet_id })),
                    other => return Err(format!("Thao tác quản lý sheet `{other}` không được hỗ trợ.")),
                }
                .map_err(|e| format!("Lỗi quản lý sheet: {e}"))?;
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
                    summary_vi: format!("Đã thực hiện thao tác quản lý sheet `{op}`.\nGearEngine · 0 token"),
                    badge_vi: "GearEngine · 0 token",
                    metrics: res,
                })
            }
            "spreadsheet.group_summary" => {
                let group_col = cmd.args.get("group_column").and_then(Value::as_str)
                    .or_else(|| cmd.args.get("key_columns").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_str))
                    .ok_or_else(|| "Thiếu cột nhóm `group_column`.".to_string())?;
                let res = service
                    .call("xlsx_summarize_group", &json!({
                        "document_id": doc_id,
                        "sheet": cmd.sheet_id,
                        "range": cmd.args.get("range").cloned().unwrap_or(Value::Null),
                        "group_by": group_col
                    }))
                    .map_err(|e| format!("Lỗi thống kê nhóm: {e}"))?;
                Ok(NativeDispatchResult {
                    status: "ok",
                    skill_id: cmd.skill_id.clone(),
                    workbook_id: cmd.workbook_id.clone(),
                    sheet_id: cmd.sheet_id.clone(),
                    before_revision: before_rev.clone(),
                    after_revision: before_rev,
                    modified: false,
                    provider_calls: 0,
                    summary_vi: format!("Đã thống kê nhóm theo cột {group_col}.\nGearEngine · 0 token"),
                    badge_vi: "GearEngine · 0 token",
                    metrics: res,
                })
            }
            "spreadsheet.reconcile_exact" => {
                let sheet_b = cmd.args.get("sheet_b").and_then(Value::as_str).ok_or_else(|| "Thiếu `sheet_b` để đối chiếu.".to_string())?;
                let key_a = cmd.args.get("key_column_a").and_then(Value::as_str).ok_or_else(|| "Thiếu `key_column_a`.".to_string())?;
                let res = service
                    .call("xlsx_reconcile_records", &json!({
                        "document_id": doc_id,
                        "sheet_a": cmd.sheet_id,
                        "sheet_b": sheet_b,
                        "key_columns_a": [key_a],
                        "key_columns_b": [cmd.args.get("key_column_b").and_then(Value::as_str).unwrap_or(key_a)]
                    }))
                    .map_err(|e| format!("Lỗi đối chiếu dữ liệu: {e}"))?;
                Ok(NativeDispatchResult {
                    status: "ok",
                    skill_id: cmd.skill_id.clone(),
                    workbook_id: cmd.workbook_id.clone(),
                    sheet_id: cmd.sheet_id.clone(),
                    before_revision: before_rev.clone(),
                    after_revision: before_rev,
                    modified: false,
                    provider_calls: 0,
                    summary_vi: format!("Đã đối chiếu chính xác `{}` ↔ `{sheet_b}` theo cột {key_a}.\nGearEngine · 0 token", cmd.sheet_id),
                    badge_vi: "GearEngine · 0 token",
                    metrics: res,
                })
            }
            "spreadsheet.validate_data" => {
                // Honest capability check (GearSheet 1.2 §6): if caller asks to write/create validation rules,
                // report `unsupported` rather than falsely claiming success after read-only listing!
                if cmd.args.get("rule_type").is_some()
                    || cmd.args.get("values").is_some()
                    || cmd.args.get("formula1").is_some()
                    || cmd.args.get("action").and_then(Value::as_str) == Some("set")
                {
                    return Ok(NativeDispatchResult {
                        status: "unsupported",
                        skill_id: cmd.skill_id.clone(),
                        workbook_id: cmd.workbook_id.clone(),
                        sheet_id: cmd.sheet_id.clone(),
                        before_revision: before_rev.clone(),
                        after_revision: before_rev,
                        modified: false,
                        provider_calls: 0,
                        summary_vi: "Tạo/ghi quy tắc Data Validation mới chưa hỗ trợ qua native dispatcher (hiện chỉ hỗ trợ liệt kê/kiểm tra quy tắc hiện có).\nGearEngine · 0 token".to_string(),
                        badge_vi: "GearEngine · Chưa hỗ trợ",
                        metrics: json!({ "supported": false, "provider_calls": 0 }),
                    });
                }
                let res = service
                    .call("xlsx_list_validations", &json!({ "document_id": doc_id, "sheet": cmd.sheet_id }))
                    .map_err(|e| format!("Lỗi đọc ràng buộc dữ liệu: {e}"))?;
                Ok(NativeDispatchResult {
                    status: "ok",
                    skill_id: cmd.skill_id.clone(),
                    workbook_id: cmd.workbook_id.clone(),
                    sheet_id: cmd.sheet_id.clone(),
                    before_revision: before_rev.clone(),
                    after_revision: before_rev,
                    modified: false,
                    provider_calls: 0,
                    summary_vi: format!("Đã kiểm tra quy tắc ràng buộc dữ liệu trên `{}`.\nGearEngine · 0 token", cmd.sheet_id),
                    badge_vi: "GearEngine · 0 token",
                    metrics: res,
                })
            }
            "spreadsheet.navigation" => {
                if let Some(rows) = cmd.args.get("freeze_rows").and_then(Value::as_u64) {
                    let cols = cmd.args.get("freeze_columns").and_then(Value::as_u64).unwrap_or(0);
                    let cell_val = if rows == 0 && cols == 0 {
                        Value::Null
                    } else {
                        Value::String(format!("{}{}", col_to_letters(cols as u32), rows + 1))
                    };
                    let res = service.call("xlsx_set_freeze_panes", &json!({ "document_id": doc_id, "sheet": cmd.sheet_id, "cell": cell_val })).map_err(|e| format!("Lỗi cố định vùng: {e}"))?;
                    let after_rev = service.document_state(doc_id).unwrap_or_default();
                    return Ok(NativeDispatchResult {
                        status: "ok",
                        skill_id: cmd.skill_id.clone(),
                        workbook_id: cmd.workbook_id.clone(),
                        sheet_id: cmd.sheet_id.clone(),
                        before_revision: before_rev,
                        after_revision: after_rev,
                        modified: true,
                        provider_calls: 0,
                        summary_vi: format!("Đã cố định {rows} hàng, {cols} cột (Freeze Panes).\nGearEngine · 0 token"),
                        badge_vi: "GearEngine · 0 token",
                        metrics: res,
                    });
                }
                let res = service.call("xlsx_get_used_range", &json!({ "document_id": doc_id, "sheet": cmd.sheet_id })).map_err(|e| format!("Lỗi đọc vùng sử dụng: {e}"))?;
                Ok(NativeDispatchResult {
                    status: "ok",
                    skill_id: cmd.skill_id.clone(),
                    workbook_id: cmd.workbook_id.clone(),
                    sheet_id: cmd.sheet_id.clone(),
                    before_revision: before_rev.clone(),
                    after_revision: before_rev,
                    modified: false,
                    provider_calls: 0,
                    summary_vi: format!("Vùng dữ liệu đang sử dụng trên `{}`: {}.\nGearEngine · 0 token", cmd.sheet_id, res["used_range"].as_str().unwrap_or("(trống)")),
                    badge_vi: "GearEngine · 0 token",
                    metrics: res,
                })
            }
            "spreadsheet.text_to_columns" => {
                // Fail-closed until dedicated delimiter + target-column overwrite preflight UI is bound
                Ok(NativeDispatchResult {
                    status: "unsupported",
                    skill_id: cmd.skill_id.clone(),
                    workbook_id: cmd.workbook_id.clone(),
                    sheet_id: cmd.sheet_id.clone(),
                    before_revision: before_rev.clone(),
                    after_revision: before_rev,
                    modified: false,
                    provider_calls: 0,
                    summary_vi: "Chức năng tách cột (Text to Columns) cần chọn dấu phân tách và xác nhận cột đích qua hộp thoại chuyên dụng — chưa tự ghi để tránh ghi đè cột kế bên.".into(),
                    badge_vi: "GearEngine · Chưa hỗ trợ tự động",
                    metrics: json!({ "supported": false, "provider_calls": 0 }),
                })
            }
            other => Err(format!(
                "Skill `{other}` chưa được đăng ký trong SheetCommandDispatcher (fail-closed)."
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
