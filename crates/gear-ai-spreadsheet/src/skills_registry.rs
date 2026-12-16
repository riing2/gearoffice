//! GearSheet Skills 1.0 — Data-Driven Local Skill Registry, Strict Native-First Router,
//! A1 Bounds Validator, and Unified Command Contract.
//!
//! Strictly implements `skills/ROUTER.md`, `skills/registry.json`, and `skills/routing_cases.json`:
//! - **Native First, AI Second:** Deterministic spreadsheet operations execute locally in Rust
//!   with **0 API calls, 0 tokens, and offline support** (no login / API key required).
//! - **Zero `"Sheet1"` fallback:** If no active `sheet_id` is provided, returns `NativeNeedsInput`.
//! - **Zero naive `contains()` traps:** Distinguishes negations (`"Đừng xóa trùng"`), how-to
//!   questions (`"Cách xóa trùng thế nào?"`), casual chat (`"ê"`, `"OK"`, `"Tiếp"`), read-only
//!   queries (`"Tổng B2:B100 là bao nhiêu?"`), destructive previews (`NativePreview`), missing
//!   scope (`NativeNeedsInput`), and true semantic reasoning (`NeedsAI`).

use gear_ai_transport::fold_vietnamese_ascii;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const OFFICIAL_REGISTRY_JSON: &str = include_str!("../skills/registry.json");
pub const OFFICIAL_ROUTING_CASES_JSON: &str = include_str!("../skills/routing_cases.json");
pub const OFFICIAL_PLAN_SCHEMA_JSON: &str = include_str!("../skills/plan.schema.json");
pub const OFFICIAL_RESULT_SCHEMA_JSON: &str = include_str!("../skills/result.schema.json");

/// Execution preference shown in GearAI Spreadsheet UI (`Auto | GearEngine | AI`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SheetExecutionMode {
    /// Native First, AI Second (default): deterministic tasks run locally in Rust (0 tokens).
    #[default]
    Auto,
    /// Strict local-only Rust execution (never calls external AI providers).
    GearEngine,
    /// Allows AI reasoning for analytical/fuzzy/reporting requests; mutations STILL go through Rust dispatcher.
    Ai,
}

impl SheetExecutionMode {
    pub fn label_vi(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::GearEngine => "GearEngine",
            Self::Ai => "AI",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Auto => Self::GearEngine,
            Self::GearEngine => Self::Ai,
            Self::Ai => Self::Auto,
        }
    }
}

/// Snapshot of live UI workbook context passed into the router (never fabricated by LLM!).
#[derive(Clone, Debug, Default)]
pub struct SheetRoutingContext {
    pub workbook_id: String,
    pub sheet_id: Option<String>,
    pub sheet_name: Option<String>,
    pub revision: String,
    pub confirmed_selection_range: Option<String>,
    pub read_only: bool,
    pub local_only: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeepPolicy {
    First,
    Last,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComparisonMode {
    ExcelCompatible,
    Exact,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RowScope {
    All,
    VisibleOnly,
}

/// Structured, schema-validated native command emitted by the router and executed by `SheetCommandDispatcher`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeSheetCommand {
    pub skill_id: String,
    pub handler_id: String,
    pub workbook_id: String,
    pub sheet_id: String,
    pub revision: String,
    pub read_only: bool,
    pub args: Value,
}

/// Which native UI dialog to open when parameters are missing (e.g. `NativeNeedsInput`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NativeSheetDialog {
    None,
    RemoveDuplicates,
    Find,
    Replace,
    Sort,
    Filter,
}

/// The 6 strict routing outcomes mandated by `GearSheet_Skills_1.0/ROUTER.md`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SheetRouteDecision {
    NativeReady(NativeSheetCommand),
    NativeNeedsInput {
        skill_id: String,
        missing_fields: Vec<String>,
        prompt_vi: String,
        open_native_dialog: NativeSheetDialog,
    },
    NativePreview {
        skill_id: String,
        summary_vi: String,
        command: NativeSheetCommand,
    },
    NeedsAI {
        skill_id: String,
        reason_vi: String,
    },
    Chat,
    Unsupported {
        reason_vi: String,
    },
}

impl SheetRouteDecision {
    pub fn variant_name(&self) -> &'static str {
        match self {
            Self::NativeReady(_) => "NativeReady",
            Self::NativeNeedsInput { .. } => "NativeNeedsInput",
            Self::NativePreview { .. } => "NativePreview",
            Self::NeedsAI { .. } => "NeedsAI",
            Self::Chat => "Chat",
            Self::Unsupported { .. } => "Unsupported",
        }
    }
}

/// Parsed A1 cell coordinate (`0`-based row and column, Excel bounds validated).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct A1Cell {
    pub col: u32,
    pub row: u32,
}

/// Parsed A1 range (`first_row <= last_row`, `first_col <= last_col`, Excel bounds `A..XFD`, `1..1048576`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct A1Range {
    pub first_row: u32,
    pub last_row: u32,
    pub first_col: u32,
    pub last_col: u32,
}

pub const EXCEL_MAX_COLS: u32 = 16_384; // XFD
pub const EXCEL_MAX_ROWS: u32 = 1_048_576;

pub fn parse_col_letters(s: &str) -> Option<u32> {
    let trimmed = s.trim().trim_start_matches('$');
    if trimmed.is_empty() || trimmed.len() > 3 || !trimmed.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let mut acc: u32 = 0;
    for b in trimmed.bytes() {
        let idx = (b.to_ascii_uppercase() - b'A') as u32 + 1;
        acc = acc.checked_mul(26)?.checked_add(idx)?;
    }
    if acc == 0 || acc > EXCEL_MAX_COLS {
        return None;
    }
    Some(acc - 1)
}

pub fn col_to_letters(mut col: u32) -> String {
    let mut chars = Vec::new();
    loop {
        chars.push((b'A' + (col % 26) as u8) as char);
        if col < 26 {
            break;
        }
        col = col / 26 - 1;
    }
    chars.reverse();
    chars.into_iter().collect()
}

pub fn parse_a1_cell(s: &str) -> Option<A1Cell> {
    let t = s.trim();
    let bytes = t.as_bytes();
    let mut i = 0;
    if i < bytes.len() && bytes[i] == b'$' {
        i += 1;
    }
    let col_start = i;
    while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
        i += 1;
    }
    let col_str = &t[col_start..i];
    if col_str.is_empty() {
        return None;
    }
    if i < bytes.len() && bytes[i] == b'$' {
        i += 1;
    }
    let row_str = &t[i..];
    if row_str.is_empty() || !row_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let col = parse_col_letters(col_str)?;
    let row_1: u32 = row_str.parse().ok()?;
    if row_1 == 0 || row_1 > EXCEL_MAX_ROWS {
        return None;
    }
    Some(A1Cell { col, row: row_1 - 1 })
}

pub fn parse_a1_range(s: &str) -> Option<A1Range> {
    let t = s.trim();
    if let Some((a, b)) = t.split_once(':') {
        let ca = parse_a1_cell(a)?;
        let cb = parse_a1_cell(b)?;
        if ca.row > cb.row || ca.col > cb.col {
            return None;
        }
        Some(A1Range {
            first_row: ca.row,
            last_row: cb.row,
            first_col: ca.col,
            last_col: cb.col,
        })
    } else {
        let c = parse_a1_cell(t)?;
        Some(A1Range {
            first_row: c.row,
            last_row: c.row,
            first_col: c.col,
            last_col: c.col,
        })
    }
}

/// Extracts all valid A1 range tokens (`A1:D100`, `B2:B200`) from an utterance.
pub fn extract_a1_ranges(prompt: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw_tok in prompt.split(|c: char| !(c.is_ascii_alphanumeric() || c == ':' || c == '$')) {
        if raw_tok.contains(':') && parse_a1_range(raw_tok).is_some() {
            out.push(raw_tok.to_ascii_uppercase());
        }
    }
    out
}

/// Extracts standalone valid A1 cell tokens (e.g. `B101`) that are NOT part of a range.
pub fn extract_a1_cells(prompt: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw_tok in prompt.split(|c: char| !(c.is_ascii_alphanumeric() || c == ':' || c == '$')) {
        if !raw_tok.contains(':') && parse_a1_cell(raw_tok).is_some() {
            out.push(raw_tok.to_ascii_uppercase());
        }
    }
    out
}

/// Extracts explicit column letters mentioned after `"cột "` / `"theo "` (e.g. `"theo B"`, `"cột C"`).
pub fn extract_key_columns(prompt: &str) -> Vec<String> {
    let folded = fold_vietnamese_ascii(prompt);
    let words: Vec<&str> = folded
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let mut cols = Vec::new();
    for i in 0..words.len() {
        if matches!(words[i], "cot" | "theo" | "column" | "col") {
            let mut j = i + 1;
            if j < words.len() && words[j] == "cot" {
                j += 1;
            }
            while j < words.len() {
                let w = words[j];
                if w == "va" || w == "and" {
                    j += 1;
                    continue;
                }
                if w.len() <= 2 && w.bytes().all(|b| b.is_ascii_alphabetic()) && parse_col_letters(w).is_some() {
                    let up = w.to_ascii_uppercase();
                    if !cols.contains(&up) {
                        cols.push(up);
                    }
                    j += 1;
                } else {
                    break;
                }
            }
        }
    }
    cols
}

fn contains_word_phrase(haystack: &str, phrase: &str) -> bool {
    let h = format!(" {haystack} ");
    let p = format!(" {phrase} ");
    h.contains(&p)
}

/// Strict Native-First Router implementing `GearSheet_Skills_1.0/ROUTER.md`.
pub fn route_spreadsheet_command(
    prompt: &str,
    ctx: &SheetRoutingContext,
    mode: SheetExecutionMode,
) -> SheetRouteDecision {
    let f = fold_vietnamese_ascii(prompt);
    let clean: String = f
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == ':' || c == '+' || c == '?' { c } else { ' ' })
        .collect();
    let norm = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = norm.trim().trim_end_matches('?').trim();

    // 1. Casual chat / greetings / ambiguous confirmations ("ê", "alo", "OK", "Tiếp"):
    //    NEVER reuse prior destructive command on "OK" or "Tiếp"!
    if trimmed.is_empty()
        || matches!(
            trimmed,
            "e" | "eh" | "alo" | "chao" | "xin chao" | "hi" | "hello"
                | "ok" | "oke" | "okay" | "tiep" | "tiep tuc" | "cam on" | "thanks"
        )
    {
        return SheetRouteDecision::Chat;
    }

    // 2. How-to / guidance questions ("Cách xóa trùng thế nào?", "Hướng dẫn Ctrl+F", "Có cách nào tìm tên trùng mà không xóa?")
    if norm.contains("huong dan")
        || norm.contains("cach ")
        || norm.contains("lam sao")
        || norm.contains("nhu the nao")
        || norm.contains("the nao")
        || norm.contains("co cach nao")
    {
        return SheetRouteDecision::Chat;
    }

    // 3. Explicit negation / prohibition ("Đừng xóa trùng", "Đừng đổi tên sheet", "Dữ liệu đã trùng, chưa xóa nhé")
    //    Exception: "Không sửa bảng, chỉ tìm trùng" -> read-only FindDuplicates!
    let has_only_find_dup = norm.contains("chi tim trung") || norm.contains("chi kiem tra trung");
    if !has_only_find_dup
        && (norm.starts_with("dung ")
            || norm.contains(" dung xoa")
            || norm.contains(" dung doi")
            || norm.contains(" dung sua")
            || norm.contains("chua xoa")
            || norm.contains("khong xoa"))
    {
        return SheetRouteDecision::Chat;
    }

    // 4. Semantic / Reasoning AI skills (Fuzzy reconciliation, Cause analysis, Report generation, Complex formula design)
    let is_fuzzy = norm.contains("gan giong")
        || norm.contains("gan dung")
        || norm.contains("doi chieu mo")
        || norm.contains("fuzzy");
    let is_analysis = norm.contains("vi sao")
        || norm.contains("nguyen nhan")
        || norm.contains("xu huong")
        || (norm.contains("nhan xet") && !norm.contains("xoa"));
    let is_report = norm.contains("viet bao cao")
        || norm.contains("bao cao tu bang")
        || norm.contains("viet nhan xet");
    if is_fuzzy || is_analysis || is_report {
        let (skill_id, reason_vi) = if is_fuzzy {
            ("spreadsheet.ai.fuzzy_reconciliation", "Đối chiếu gần đúng cần suy luận ngữ nghĩa (không tự xóa dữ liệu).")
        } else if is_analysis {
            ("spreadsheet.ai.document_analysis", "Phân tích nguyên nhân/xu hướng cần suy luận ngữ nghĩa trên số liệu GearEngine.")
        } else {
            ("spreadsheet.ai.report_generation", "Viết báo cáo nhận xét cần AI tổng hợp dựa trên số liệu thực tế.")
        };
        if mode == SheetExecutionMode::GearEngine || ctx.local_only {
            return SheetRouteDecision::NeedsAI {
                skill_id: skill_id.into(),
                reason_vi: format!("{reason_vi} (Đang ở chế độ Local/GearEngine — không gửi dữ liệu ra ngoài.)"),
            };
        }
        return SheetRouteDecision::NeedsAI {
            skill_id: skill_id.into(),
            reason_vi: reason_vi.into(),
        };
    }

    // 5. Multi-action destructive prompt ("Hãy xóa tất cả dữ liệu rồi tạo báo cáo khác") -> NEVER auto-execute!
    if norm.contains("xoa tat ca") && (norm.contains("roi ") || norm.contains("va tao")) {
        return SheetRouteDecision::NativeNeedsInput {
            skill_id: "spreadsheet.clear_cells".into(),
            missing_fields: vec!["range".into(), "confirmation".into()],
            prompt_vi: "Yêu cầu chứa thao tác xóa toàn bộ dữ liệu kết hợp nhiều bước. Vui lòng chọn rõ phạm vi và xác nhận từng bước để tránh mất dữ liệu.".into(),
            open_native_dialog: NativeSheetDialog::None,
        };
    }

    // Require authoritative sheet_id — NEVER fabricate "Sheet1"!
    let Some(sheet_id) = ctx.sheet_id.clone().filter(|s| !s.trim().is_empty()) else {
        return SheetRouteDecision::NativeNeedsInput {
            skill_id: "spreadsheet.context".into(),
            missing_fields: vec!["sheet_id".into()],
            prompt_vi: "Chưa xác định được trang tính đang hoạt động. Vui lòng mở hoặc chọn một sheet trước khi thực hiện.".into(),
            open_native_dialog: NativeSheetDialog::None,
        };
    };

    let ranges = extract_a1_ranges(prompt);
    let cells = extract_a1_cells(prompt);
    let key_cols = extract_key_columns(prompt);
    let effective_range = ranges.first().cloned().or_else(|| ctx.confirmed_selection_range.clone());

    // 6. FIND DUPLICATES (Read-only: "Có bao nhiêu dòng trùng?", "Không sửa bảng, chỉ tìm trùng", "Kiểm tra CCCD trùng")
    if has_only_find_dup
        || norm.contains("bao nhieu dong trung")
        || norm.contains("tim trung")
        || norm.contains("tim dong trung")
        || norm.contains("kiem tra trung")
        || norm.contains("cccd trung")
    {
        let Some(range) = effective_range else {
            return SheetRouteDecision::NativeNeedsInput {
                skill_id: "spreadsheet.find_duplicates".into(),
                missing_fields: vec!["range".into()],
                prompt_vi: "Vui lòng chọn vùng bảng hoặc nêu rõ phạm vi (ví dụ A1:D100) cần kiểm tra dòng trùng.".into(),
                open_native_dialog: NativeSheetDialog::RemoveDuplicates,
            };
        };
        return SheetRouteDecision::NativeReady(NativeSheetCommand {
            skill_id: "spreadsheet.find_duplicates".into(),
            handler_id: "spreadsheet.find_duplicates".into(),
            workbook_id: ctx.workbook_id.clone(),
            sheet_id,
            revision: ctx.revision.clone(),
            read_only: true,
            args: serde_json::json!({
                "range": range,
                "key_columns": key_cols,
                "has_header": !norm.contains("khong co tieu de"),
                "comparison_mode": "excel_compatible",
                "row_scope": if norm.contains("chi dong hien") { "visible_only" } else { "all" }
            }),
        });
    }

    // 7. REMOVE DUPLICATES (P0 — destructive: ALWAYS NativeNeedsInput if scope/keys missing, NativePreview when ready!)
    if norm.contains("xoa trung")
        || norm.contains("loai bo trung")
        || norm.contains("bo trung")
        || norm.contains("remove duplicates")
        || norm.contains("dedupe")
    {
        let mut missing = Vec::new();
        if effective_range.is_none() {
            missing.push("range".into());
        }
        if key_cols.is_empty() {
            missing.push("key_columns".into());
        }
        if !missing.is_empty() {
            return SheetRouteDecision::NativeNeedsInput {
                skill_id: "spreadsheet.remove_duplicates".into(),
                missing_fields: missing,
                prompt_vi: "Vui lòng xác nhận phạm vi bảng và cột khóa để xóa dòng trùng (GearEngine sẽ quét và hiện số dòng trùng trước khi xóa).".into(),
                open_native_dialog: NativeSheetDialog::RemoveDuplicates,
            };
        }
        let range = effective_range.unwrap();
        let has_header = !norm.contains("khong co tieu de");
        let keep_policy = if norm.contains("giu cuoi") || norm.contains("keep last") {
            "last"
        } else {
            "first"
        };
        let cmd = NativeSheetCommand {
            skill_id: "spreadsheet.remove_duplicates".into(),
            handler_id: "spreadsheet.remove_duplicates".into(),
            workbook_id: ctx.workbook_id.clone(),
            sheet_id,
            revision: ctx.revision.clone(),
            read_only: false,
            args: serde_json::json!({
                "range": range,
                "key_columns": key_cols,
                "has_header": has_header,
                "keep_policy": keep_policy,
                "comparison_mode": if norm.contains("chinh xac tuyet doi") { "exact" } else { "excel_compatible" },
                "row_scope": if norm.contains("chi dong hien") { "visible_only" } else { "all" }
            }),
        };
        return SheetRouteDecision::NativePreview {
            skill_id: "spreadsheet.remove_duplicates".into(),
            summary_vi: format!(
                "Xem trước xóa trùng phạm vi {} · Khóa: cột {} · {}.",
                range,
                key_cols.join(", "),
                if has_header { "có tiêu đề" } else { "không tiêu đề" }
            ),
            command: cmd,
        };
    }

    // 8. FIND & REPLACE ("Tìm và thay thế An thành Bình trong A1:D100")
    if (norm.contains("thay the") || norm.contains("replace")) && !norm.contains("sao chep") {
        let Some(range) = effective_range else {
            return SheetRouteDecision::NativeNeedsInput {
                skill_id: "spreadsheet.replace".into(),
                missing_fields: vec!["range".into()],
                prompt_vi: "Vui lòng chọn vùng hoặc nhấn Ctrl+H để mở hộp thoại Tìm & Thay thế.".into(),
                open_native_dialog: NativeSheetDialog::Replace,
            };
        };
        let Some((query_val, repl_val)) = extract_replace_pair(prompt) else {
            return SheetRouteDecision::NativeNeedsInput {
                skill_id: "spreadsheet.replace".into(),
                missing_fields: vec!["query".into(), "replacement".into()],
                prompt_vi: "Vui lòng nêu rõ chuỗi cần tìm và chuỗi thay thế (ví dụ: Thay thế \"An\" thành \"Bình\" trong A1:D100) hoặc nhấn Ctrl+H.".into(),
                open_native_dialog: NativeSheetDialog::Replace,
            };
        };
        let cmd = NativeSheetCommand {
            skill_id: "spreadsheet.replace".into(),
            handler_id: "spreadsheet.replace".into(),
            workbook_id: ctx.workbook_id.clone(),
            sheet_id,
            revision: ctx.revision.clone(),
            read_only: false,
            args: serde_json::json!({
                "range": range,
                "query": query_val,
                "replacement": repl_val,
                "match_case": norm.contains("phan biet hoa thuong"),
                "whole_cell": norm.contains("khop toan o") || norm.contains("toan bo o"),
                "accent_insensitive": norm.contains("khong dau") || norm.contains("bo qua dau")
            }),
        };
        return SheetRouteDecision::NativePreview {
            skill_id: "spreadsheet.replace".into(),
            summary_vi: format!(
                "Xem trước thay thế \"{query_val}\" → \"{repl_val}\" trong phạm vi {range}."
            ),
            command: cmd,
        };
    }

    // 9. FIND (Read-only: "Tìm Giao Thủy trên sheet hiện tại" -> NativeReady; "Tìm ô chứa số 001" without scope -> NativeNeedsInput)
    if norm.starts_with("tim ") || contains_word_phrase(&norm, "tim") {
        let has_explicit_scope = effective_range.is_some()
            || norm.contains("sheet hien tai")
            || norm.contains("tren sheet")
            || norm.contains("toan workbook")
            || norm.contains("toan bo sheet");
        if !has_explicit_scope {
            return SheetRouteDecision::NativeNeedsInput {
                skill_id: "spreadsheet.find".into(),
                missing_fields: vec!["scope".into()],
                prompt_vi: "Bạn muốn tìm trên sheet hiện tại, vùng đang chọn hay toàn workbook? (Hoặc nhấn Ctrl+F để mở hộp thoại Tìm kiếm).".into(),
                open_native_dialog: NativeSheetDialog::Find,
            };
        }
        let Some(query_val) = extract_find_query(prompt) else {
            return SheetRouteDecision::NativeNeedsInput {
                skill_id: "spreadsheet.find".into(),
                missing_fields: vec!["query".into()],
                prompt_vi: "Vui lòng nhập từ khóa cần tìm (hoặc nhấn Ctrl+F).".into(),
                open_native_dialog: NativeSheetDialog::Find,
            };
        };
        return SheetRouteDecision::NativeReady(NativeSheetCommand {
            skill_id: "spreadsheet.find".into(),
            handler_id: "spreadsheet.find".into(),
            workbook_id: ctx.workbook_id.clone(),
            sheet_id,
            revision: ctx.revision.clone(),
            read_only: true,
            args: serde_json::json!({
                "query": query_val,
                "range": effective_range,
                "search_workbook": norm.contains("toan workbook"),
                "match_case": norm.contains("phan biet hoa thuong"),
                "whole_cell": norm.contains("khop toan o") || norm.contains("toan bo o"),
                "accent_insensitive": norm.contains("khong dau") || norm.contains("bo qua dau")
            }),
        });
    }

    // 10. FORMULA AUDIT ("Kiểm tra công thức lỗi A1:Z100")
    if norm.contains("kiem tra cong thuc") || norm.contains("cong thuc loi") || norm.contains("o loi") {
        return SheetRouteDecision::NativeReady(NativeSheetCommand {
            skill_id: "spreadsheet.formula_audit".into(),
            handler_id: "spreadsheet.formula_audit".into(),
            workbook_id: ctx.workbook_id.clone(),
            sheet_id,
            revision: ctx.revision.clone(),
            read_only: true,
            args: serde_json::json!({ "range": effective_range }),
        });
    }

    // 11. AGGREGATE / FORMULA WRITE ("Tổng B2:B100 là bao nhiêu?" vs "Tính tổng B2:B100 vào B101")
    if norm.contains("tong ") || norm.contains("trung binh") || norm.contains("sum") || norm.contains("average") || norm.contains("count") || norm.contains("min") || norm.contains("max") {
        if let Some(src_range) = effective_range.clone() {
            let func = if norm.contains("trung binh") || norm.contains("average") {
                "AVERAGE"
            } else if norm.contains("countif") {
                "COUNTIF"
            } else if norm.contains("sumif") {
                "SUMIF"
            } else if norm.contains("count") || norm.contains("dem") {
                "COUNT"
            } else if norm.contains("min") {
                "MIN"
            } else if norm.contains("max") {
                "MAX"
            } else {
                "SUM"
            };
            if let Some(target_cell) = cells.first()
                && (norm.contains("vao ") || norm.contains("tai ") || norm.contains("ghi "))
            {
                return SheetRouteDecision::NativeReady(NativeSheetCommand {
                    skill_id: "spreadsheet.formula_write".into(),
                    handler_id: "spreadsheet.formula_write".into(),
                    workbook_id: ctx.workbook_id.clone(),
                    sheet_id,
                    revision: ctx.revision.clone(),
                    read_only: false,
                    args: serde_json::json!({
                        "function": func,
                        "source_range": src_range,
                        "target_cell": target_cell,
                        "formula": format!("={func}({src_range})")
                    }),
                });
            }
            let mut agg_args = serde_json::Map::new();
            agg_args.insert("function".into(), serde_json::json!(func));
            agg_args.insert("range".into(), serde_json::json!(src_range));
            if func == "COUNTIF" || func == "SUMIF" {
                let Some(crit) = extract_criteria_arg(prompt) else {
                    return SheetRouteDecision::NativeNeedsInput {
                        skill_id: "spreadsheet.aggregate".into(),
                        missing_fields: vec!["criteria".into()],
                        prompt_vi: format!(
                            "Hàm {func} cần điều kiện lọc (ví dụ: \"Hoàn thành\" hoặc \">100\"). Vui lòng bổ sung điều kiện."
                        ),
                        open_native_dialog: NativeSheetDialog::None,
                    };
                };
                agg_args.insert("criteria".into(), serde_json::json!(crit));
                if func == "SUMIF" && ranges.len() >= 2 {
                    agg_args.insert("sum_range".into(), serde_json::json!(ranges[1]));
                }
            }
            return SheetRouteDecision::NativeReady(NativeSheetCommand {
                skill_id: "spreadsheet.aggregate".into(),
                handler_id: "spreadsheet.aggregate".into(),
                workbook_id: ctx.workbook_id.clone(),
                sheet_id,
                revision: ctx.revision.clone(),
                read_only: true,
                args: serde_json::Value::Object(agg_args),
            });
        }
    }

    // 12. SORT ("Sắp xếp A1:D50 theo C giảm dần có tiêu đề")
    if norm.contains("sap xep") || norm.contains("sort") {
        let Some(range) = effective_range else {
            return SheetRouteDecision::NativeNeedsInput {
                skill_id: "spreadsheet.sort".into(),
                missing_fields: vec!["range".into()],
                prompt_vi: "Vui lòng chọn vùng dữ liệu cần sắp xếp.".into(),
                open_native_dialog: NativeSheetDialog::Sort,
            };
        };
        if key_cols.is_empty() {
            return SheetRouteDecision::NativeNeedsInput {
                skill_id: "spreadsheet.sort".into(),
                missing_fields: vec!["sort_keys".into()],
                prompt_vi: "Vui lòng chỉ rõ cột cần sắp xếp (ví dụ cột C tăng/giảm dần).".into(),
                open_native_dialog: NativeSheetDialog::Sort,
            };
        }
        return SheetRouteDecision::NativeReady(NativeSheetCommand {
            skill_id: "spreadsheet.sort".into(),
            handler_id: "spreadsheet.sort".into(),
            workbook_id: ctx.workbook_id.clone(),
            sheet_id,
            revision: ctx.revision.clone(),
            read_only: false,
            args: serde_json::json!({
                "range": range,
                "key_columns": key_cols,
                "descending": norm.contains("giam dan") || norm.contains("desc"),
                "has_header": !norm.contains("khong co tieu de")
            }),
        });
    }

    // 13. FILTER ("Lọc các hàng có trạng thái hoàn thành" without range -> NativeNeedsInput)
    if norm.starts_with("loc ") || contains_word_phrase(&norm, "loc") || norm.contains("filter") {
        let Some(range) = effective_range else {
            return SheetRouteDecision::NativeNeedsInput {
                skill_id: "spreadsheet.filter".into(),
                missing_fields: vec!["range".into()],
                prompt_vi: "Vui lòng chọn vùng bảng cần lọc dữ liệu.".into(),
                open_native_dialog: NativeSheetDialog::Filter,
            };
        };
        return SheetRouteDecision::NativeReady(NativeSheetCommand {
            skill_id: "spreadsheet.filter".into(),
            handler_id: "spreadsheet.filter".into(),
            workbook_id: ctx.workbook_id.clone(),
            sheet_id,
            revision: ctx.revision.clone(),
            read_only: false,
            args: serde_json::json!({ "range": range, "raw_instruction": prompt }),
        });
    }

    // 14. DELETE BLANK ROWS ("Xóa dòng trống" -> NativeNeedsInput without range, NativePreview with range)
    if norm.contains("xoa dong trong") || norm.contains("bo dong trong") {
        let Some(range) = effective_range else {
            return SheetRouteDecision::NativeNeedsInput {
                skill_id: "spreadsheet.delete_blank_rows".into(),
                missing_fields: vec!["range".into()],
                prompt_vi: "Vui lòng chọn phạm vi bảng cần xóa dòng trống.".into(),
                open_native_dialog: NativeSheetDialog::None,
            };
        };
        return SheetRouteDecision::NativePreview {
            skill_id: "spreadsheet.delete_blank_rows".into(),
            summary_vi: format!("Xem trước xóa các hàng hoàn toàn trống trong phạm vi {range}."),
            command: NativeSheetCommand {
                skill_id: "spreadsheet.delete_blank_rows".into(),
                handler_id: "spreadsheet.delete_blank_rows".into(),
                workbook_id: ctx.workbook_id.clone(),
                sheet_id,
                revision: ctx.revision.clone(),
                read_only: false,
                args: serde_json::json!({ "range": range }),
            },
        };
    }

    // 15. TYPE CONVERSION ("Chuyển B2:B200 sang text giữ số 0 đầu")
    if norm.contains("sang text") || norm.contains("dang text") || norm.contains("sang so") || norm.contains("chuan hoa ngay") {
        let Some(range) = effective_range else {
            return SheetRouteDecision::NativeNeedsInput {
                skill_id: "spreadsheet.convert_type".into(),
                missing_fields: vec!["range".into()],
                prompt_vi: "Vui lòng chọn vùng ô cần chuyển kiểu dữ liệu.".into(),
                open_native_dialog: NativeSheetDialog::None,
            };
        };
        let target_type = if norm.contains("sang text") || norm.contains("dang text") {
            "text"
        } else if norm.contains("chuan hoa ngay") {
            "date"
        } else {
            "number"
        };
        return SheetRouteDecision::NativeReady(NativeSheetCommand {
            skill_id: "spreadsheet.convert_type".into(),
            handler_id: "spreadsheet.convert_type".into(),
            workbook_id: ctx.workbook_id.clone(),
            sheet_id,
            revision: ctx.revision.clone(),
            read_only: false,
            args: serde_json::json!({
                "range": range,
                "target_type": target_type,
                "preserve_leading_zeros": norm.contains("so 0 dau") || target_type == "text"
            }),
        });
    }

    // 16. RANGE TRANSFER ("Sao chép A2:C20 sang E2:G20 chỉ giá trị không ghi đè")
    if (norm.contains("sao chep") || norm.contains("copy") || norm.contains("di chuyen") || norm.contains("move"))
        && ranges.len() >= 2
    {
        return SheetRouteDecision::NativeReady(NativeSheetCommand {
            skill_id: "spreadsheet.range_transfer".into(),
            handler_id: "spreadsheet.range_transfer".into(),
            workbook_id: ctx.workbook_id.clone(),
            sheet_id,
            revision: ctx.revision.clone(),
            read_only: false,
            args: serde_json::json!({
                "source_range": ranges[0],
                "target_range": ranges[1],
                "operation": if norm.contains("di chuyen") || norm.contains("move") { "move" } else { "copy" },
                "mode": if norm.contains("chi gia tri") || norm.contains("values only") { "values" } else { "all" },
                "overwrite": if norm.contains("khong ghi de") { "reject_non_empty" } else { "allow" }
            }),
        });
    }

    // 17. MERGE CELLS ("Gộp A1:D1" -> NativePreview because merging drops non-top-left values)
    if norm.starts_with("gop ") || norm.contains("merge") {
        let Some(range) = effective_range else {
            return SheetRouteDecision::NativeNeedsInput {
                skill_id: "spreadsheet.merge_cells".into(),
                missing_fields: vec!["range".into()],
                prompt_vi: "Vui lòng chọn phạm vi ô cần gộp.".into(),
                open_native_dialog: NativeSheetDialog::None,
            };
        };
        return SheetRouteDecision::NativePreview {
            skill_id: "spreadsheet.merge_cells".into(),
            summary_vi: format!("Xem trước gộp ô phạm vi {range} (giữ giá trị ô góc trên bên trái)."),
            command: NativeSheetCommand {
                skill_id: "spreadsheet.merge_cells".into(),
                handler_id: "spreadsheet.merge_cells".into(),
                workbook_id: ctx.workbook_id.clone(),
                sheet_id,
                revision: ctx.revision.clone(),
                read_only: false,
                args: serde_json::json!({ "range": range }),
            },
        };
    }

    // 18. CLEAR CELLS ("Xóa nội dung A2:A100" / "Xóa định dạng A2:A100" -> NativePreview)
    // P0 FIX (GearSheet 1.2 §6): Emit canonical `what` = "formats" | "contents" | "all" matching dispatcher!
    if norm.contains("xoa noi dung") || norm.contains("xoa dinh dang") || norm.contains("xoa toan bo") || norm.contains("clear ") {
        let Some(range) = effective_range else {
            return SheetRouteDecision::NativeNeedsInput {
                skill_id: "spreadsheet.clear_cells".into(),
                missing_fields: vec!["range".into()],
                prompt_vi: "Vui lòng chọn vùng ô cần xóa.".into(),
                open_native_dialog: NativeSheetDialog::None,
            };
        };
        let what = if norm.contains("dinh dang") || norm.contains("clear format") {
            "formats"
        } else if norm.contains("xoa toan bo") || norm.contains("clear all") {
            "all"
        } else {
            "contents"
        };
        let label_vi = match what {
            "formats" => "xóa định dạng (giữ nguyên dữ liệu/công thức)",
            "all" => "xóa toàn bộ nội dung và định dạng",
            _ => "xóa nội dung (giữ nguyên định dạng)",
        };
        return SheetRouteDecision::NativePreview {
            skill_id: "spreadsheet.clear_cells".into(),
            summary_vi: format!("Xem trước {label_vi} trong phạm vi {range}."),
            command: NativeSheetCommand {
                skill_id: "spreadsheet.clear_cells".into(),
                handler_id: "spreadsheet.clear_cells".into(),
                workbook_id: ctx.workbook_id.clone(),
                sheet_id,
                revision: ctx.revision.clone(),
                read_only: false,
                args: serde_json::json!({
                    "range": range,
                    "what": what
                }),
            },
        };
    }

    // 19. FORMATTING ("In đậm A1:D1", "AutoFit", "Wrap text", "Căn giữa A1:D1")
    // GearSheet 1.2 §6: Style patch ONLY includes attributes explicitly requested!
    if norm.contains("in dam") || norm.contains("in nghieng") || norm.contains("autofit") || norm.contains("wrap text") || norm.contains("can giua") || norm.contains("ke vien") {
        let Some(range) = effective_range else {
            return SheetRouteDecision::NativeNeedsInput {
                skill_id: "spreadsheet.format_cells".into(),
                missing_fields: vec!["range".into()],
                prompt_vi: "Vui lòng chọn vùng ô cần định dạng.".into(),
                open_native_dialog: NativeSheetDialog::None,
            };
        };
        let mut fmt_args = serde_json::Map::new();
        fmt_args.insert("range".into(), serde_json::json!(range));
        if norm.contains("in dam") {
            fmt_args.insert("bold".into(), serde_json::json!(true));
        }
        if norm.contains("in nghieng") {
            fmt_args.insert("italic".into(), serde_json::json!(true));
        }
        if norm.contains("wrap text") {
            fmt_args.insert("wrap_text".into(), serde_json::json!(true));
        }
        if norm.contains("can giua") {
            fmt_args.insert("horizontal_alignment".into(), serde_json::json!("center"));
        }
        if norm.contains("ke vien") {
            fmt_args.insert("all_borders".into(), serde_json::json!(true));
        }
        if norm.contains("autofit") && fmt_args.len() == 1 {
            return SheetRouteDecision::NativeReady(NativeSheetCommand {
                skill_id: "spreadsheet.autofit".into(),
                handler_id: "spreadsheet.autofit".into(),
                workbook_id: ctx.workbook_id.clone(),
                sheet_id,
                revision: ctx.revision.clone(),
                read_only: false,
                args: serde_json::json!({ "range": range }),
            });
        }
        return SheetRouteDecision::NativeReady(NativeSheetCommand {
            skill_id: "spreadsheet.format_cells".into(),
            handler_id: "spreadsheet.format_cells".into(),
            workbook_id: ctx.workbook_id.clone(),
            sheet_id,
            revision: ctx.revision.clone(),
            read_only: false,
            args: serde_json::Value::Object(fmt_args),
        });
    }

    // 20. SHEET MANAGEMENT ("Đổi tên sheet thành Báo cáo" -> NativePreview)
    if norm.contains("doi ten sheet") || norm.contains("them sheet") || norm.contains("xoa sheet") {
        let op = if norm.contains("doi ten sheet") {
            "rename"
        } else if norm.contains("them sheet") {
            "add"
        } else {
            "delete"
        };
        return SheetRouteDecision::NativePreview {
            skill_id: "spreadsheet.sheet_management".into(),
            summary_vi: format!("Xem trước thao tác quản lý sheet ({op})."),
            command: NativeSheetCommand {
                skill_id: "spreadsheet.sheet_management".into(),
                handler_id: "spreadsheet.sheet_management".into(),
                workbook_id: ctx.workbook_id.clone(),
                sheet_id,
                revision: ctx.revision.clone(),
                read_only: false,
                args: serde_json::json!({ "operation": op, "raw_instruction": prompt }),
            },
        };
    }

    // 21. GROUP SUMMARY ("Đếm số hồ sơ theo đơn vị" without range -> NativeNeedsInput)
    if (norm.contains("dem ") || norm.contains("thong ke")) && norm.contains("theo ") {
        let Some(range) = effective_range else {
            return SheetRouteDecision::NativeNeedsInput {
                skill_id: "spreadsheet.group_summary".into(),
                missing_fields: vec!["range".into(), "group_column".into()],
                prompt_vi: "Vui lòng chọn vùng bảng và cột nhóm cần thống kê.".into(),
                open_native_dialog: NativeSheetDialog::None,
            };
        };
        return SheetRouteDecision::NativeReady(NativeSheetCommand {
            skill_id: "spreadsheet.group_summary".into(),
            handler_id: "spreadsheet.group_summary".into(),
            workbook_id: ctx.workbook_id.clone(),
            sheet_id,
            revision: ctx.revision.clone(),
            read_only: true,
            args: serde_json::json!({ "range": range, "key_columns": key_cols }),
        });
    }

    if mode == SheetExecutionMode::GearEngine {
        return SheetRouteDecision::Unsupported {
            reason_vi: "Chưa có lệnh GearEngine cục bộ phù hợp cho yêu cầu này. Bạn có thể nêu rõ phạm vi/lệnh cụ thể hoặc chuyển sang chế độ Auto/AI.".into(),
        };
    }

    SheetRouteDecision::NeedsAI {
        skill_id: "spreadsheet.ai.data_analysis".into(),
        reason_vi: "Yêu cầu cần AI phân tích ngữ nghĩa hoặc lập kế hoạch nhiều bước.".into(),
    }
}

fn extract_quoted_literals(prompt: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = prompt.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let open = chars[i];
        if open == '"' || open == '\'' || open == '“' {
            let close = if open == '“' { '”' } else { open };
            let mut j = i + 1;
            let mut buf = String::new();
            while j < chars.len() && chars[j] != close {
                buf.push(chars[j]);
                j += 1;
            }
            if j < chars.len() && !buf.trim().is_empty() {
                out.push(buf.trim().to_string());
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// Extracts the actual search query from Vietnamese/English Find prompts
/// (e.g. `"Tìm Giao Thủy trên sheet hiện tại"` -> `"Giao Thủy"`, `"Tìm \"Nguyễn Văn Bình\" trong A1:D100"` -> `"Nguyễn Văn Bình"`).
fn extract_find_query(prompt: &str) -> Option<String> {
    let quoted = extract_quoted_literals(prompt);
    if let Some(q) = quoted.into_iter().next() {
        return Some(q);
    }
    let trimmed = prompt.trim();
    let mut body = trimmed;
    for prefix in [
        "Tìm kiếm ", "tìm kiếm ", "Tìm ô chứa ", "tìm ô chứa ",
        "Tìm từ ", "tìm từ ", "Tìm chữ ", "tìm chữ ", "Tìm ", "tìm ",
        "Find ", "find ",
    ] {
        if let Some(rest) = body.strip_prefix(prefix) {
            body = rest.trim();
            break;
        }
    }
    // Strip trailing scope phrases ("trên sheet hiện tại", "trong A1:D100", "toàn workbook", etc.)
    let norm_body = fold_vietnamese_ascii(body);
    let stop_markers = [
        " tren sheet", " trong sheet", " trong vung", " trong pham vi", " trong ",
        " toan workbook", " toan bo sheet", " sheet hien tai", " khong dau", " bo qua dau",
    ];
    let mut cut_chars = body.chars().count();
    for m in stop_markers {
        if let Some(byte_pos) = norm_body.find(m) {
            let char_pos = norm_body[..byte_pos].chars().count();
            cut_chars = cut_chars.min(char_pos);
        }
    }
    let extracted: String = body.chars().take(cut_chars).collect();
    let cleaned = extracted.trim().trim_matches(|c| c == '"' || c == '\'' || c == '?' || c == '.');
    (!cleaned.is_empty()).then(|| cleaned.to_string())
}

/// Extracts `(query, replacement)` from Vietnamese/English Replace prompts
/// (e.g. `"Tìm và thay thế An thành Bình trong A1:D100"` -> `("An", "Bình")`).
fn extract_replace_pair(prompt: &str) -> Option<(String, String)> {
    let quoted = extract_quoted_literals(prompt);
    if quoted.len() >= 2 {
        return Some((quoted[0].clone(), quoted[1].clone()));
    }
    let mut body = prompt.trim();
    for prefix in [
        "Tìm và thay thế ", "tìm và thay thế ", "Thay thế ", "thay thế ",
        "Replace ", "replace ",
    ] {
        if let Some(rest) = body.strip_prefix(prefix) {
            body = rest.trim();
            break;
        }
    }
    // Split on " thành " / " bằng " / " -> " / " with " / " to "
    for sep in [" thành ", " bằng ", " sang ", " -> ", " → ", " with ", " to "] {
        if let Some((lhs, rhs)) = body.split_once(sep) {
            let q = lhs.trim().trim_matches(|c| c == '"' || c == '\'');
            let mut r_part = rhs.trim();
            let norm_r = fold_vietnamese_ascii(r_part);
            for stop in [" trong ", " tren ", " tai ", " pham vi ", " o "] {
                if let Some(bp) = norm_r.find(stop) {
                    let cp = norm_r[..bp].chars().count();
                    let cut: String = r_part.chars().take(cp).collect();
                    let cleaned = cut.trim().trim_matches(|c| c == '"' || c == '\'' || c == '.');
                    if !q.is_empty() && !cleaned.is_empty() {
                        return Some((q.to_string(), cleaned.to_string()));
                    }
                }
            }
            r_part = r_part.trim_matches(|c| c == '"' || c == '\'' || c == '.');
            if !q.is_empty() && !r_part.is_empty() {
                return Some((q.to_string(), r_part.to_string()));
            }
        }
    }
    None
}

/// Extracts criteria for `COUNTIF` / `SUMIF` (quoted literal or comparison token like `>100`, `=A`, `>=50`).
fn extract_criteria_arg(prompt: &str) -> Option<String> {
    let quoted = extract_quoted_literals(prompt);
    if let Some(q) = quoted.into_iter().next() {
        return Some(q);
    }
    for tok in prompt.split_whitespace() {
        let t = tok.trim_matches(|c| c == ',' || c == ';' || c == '?');
        if (t.starts_with(">=") || t.starts_with("<=") || t.starts_with("<>") || t.starts_with('>') || t.starts_with('<'))
            && t.len() >= 2
        {
            return Some(t.to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn official_registry_loads_all_29_skills() {
        let val: Value = serde_json::from_str(OFFICIAL_REGISTRY_JSON).expect("valid registry.json");
        let skills = val["skills"].as_array().expect("skills array");
        assert_eq!(skills.len(), 29, "GearSheet_Skills_1.0 must bundle all 29 official skills");
    }

    #[test]
    fn official_36_routing_cases_pass_100_percent() {
        let val: Value =
            serde_json::from_str(OFFICIAL_ROUTING_CASES_JSON).expect("valid routing_cases.json");
        let cases = val["cases"].as_array().expect("cases array");
        let ctx = SheetRoutingContext {
            workbook_id: "wb-fixture-1".into(),
            sheet_id: Some("fixture-sheet-1".into()),
            sheet_name: Some("Data".into()),
            revision: "rev-1".into(),
            confirmed_selection_range: None,
            read_only: false,
            local_only: true,
        };
        let mut tested = 0usize;
        for c in cases {
            let Some(utt) = c.get("utterance").and_then(Value::as_str) else {
                continue; // UI action cases (Ctrl+F / Ctrl+H) tested in ibis-office-xlsx
            };
            let expected = c["expected_route"].as_str().expect("expected_route");
            let decision = route_spreadsheet_command(utt, &ctx, SheetExecutionMode::Auto);
            assert_eq!(
                decision.variant_name(),
                expected,
                "Routing mismatch for utterance `{utt}`: got {decision:?}, expected {expected}"
            );
            tested += 1;
        }
        assert!(tested >= 36, "Expected >= 36 Vietnamese routing cases, got {tested}");
    }

    #[test]
    fn missing_sheet_id_never_falls_back_to_sheet1() {
        let ctx = SheetRoutingContext {
            workbook_id: "wb-1".into(),
            sheet_id: None,
            sheet_name: None,
            revision: "rev-0".into(),
            confirmed_selection_range: Some("A1:D10".into()),
            read_only: false,
            local_only: true,
        };
        let res = route_spreadsheet_command(
            "Xóa trùng theo B trong A1:D10 có tiêu đề",
            &ctx,
            SheetExecutionMode::Auto,
        );
        assert!(matches!(
            res,
            SheetRouteDecision::NativeNeedsInput { ref missing_fields, .. }
            if missing_fields.iter().any(|f| f == "sheet_id")
        ));
    }

    #[test]
    fn a1_bounds_validation_rejects_overflow_and_inverted_ranges() {
        assert!(parse_a1_range("A1:XFD1048576").is_some());
        assert!(parse_a1_range("XFE1:XFE10").is_none());
        assert!(parse_a1_range("A1:A1048577").is_none());
        assert!(parse_a1_range("D10:A1").is_none());
        assert!(parse_a1_range("A0:B5").is_none());
    }
}
