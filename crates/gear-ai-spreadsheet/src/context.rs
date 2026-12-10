//! Dedicated Spreadsheet Context Manager.
//!
//! Strictly workbook/worksheet semantics (all sheets visible/hidden/veryHidden, active sheet,
//! selection, active cell, UsedRange, headers, column types, formulas, errors, merges, hidden
//! rows/cols, AutoFilter, tables, pivots, named ranges, sample TSV).
//! NEVER describes a workbook using Word concepts!

use serde::{Deserialize, Serialize};

use gear_ai_transport::RuntimeClockSnapshot;

/// Spreadsheet-scoped runtime OS & workbook environment metadata.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpreadsheetRuntimeEnv {
    pub clock: RuntimeClockSnapshot,
    pub workbook_name: String,
    pub active_sheet: String,
    pub active_cell: Option<String>,
    pub selected_range: Option<String>,
    pub workbook_revision: String,
}

impl SpreadsheetRuntimeEnv {
    pub fn format_for_prompt(&self) -> String {
        let mut lines = vec![
            format!(
                "- Thời gian thực tế (OS): {} ({}, {})",
                self.clock.iso_datetime(),
                self.clock.weekday_vi(),
                self.clock.vi_slash_date()
            ),
            format!(
                "- Múi giờ / Locale: {} (UTC{}) | {}",
                self.clock.timezone_name,
                self.clock.utc_offset_iso(),
                self.clock.locale
            ),
            format!("- Mốc tương đối: {}", self.clock.relative_dates_summary()),
            format!(
                "- Workbook: {} | Sheet hoạt động: `{}` | Revision: {}",
                self.workbook_name, self.active_sheet, self.workbook_revision
            ),
        ];
        if let Some(cell) = &self.active_cell {
            lines.push(format!("- Ô hiện tại (ActiveCell): `{cell}`"));
        }
        if let Some(sel) = &self.selected_range {
            lines.push(format!("- Vùng đang chọn (Selection): `{sel}`"));
        }
        lines.join("\n")
    }
}

/// Structural metadata for one worksheet in [`SpreadsheetContextSnapshot`].
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorksheetMeta {
    pub index: usize,
    pub name: String,
    pub visibility: String,
    pub used_range: Option<String>,
    pub row_count: usize,
    pub col_count: usize,
    pub populated_cells: usize,
    pub formula_count: usize,
    pub formula_error_count: usize,
    pub first_data_row: u32,
    pub last_data_row: u32,
    pub headers: Vec<(String, String, String)>,
    pub merge_count: usize,
    pub hidden_rows: usize,
    pub hidden_cols: usize,
    pub has_autofilter: bool,
    pub table_count: usize,
    pub pivot_count: usize,
    pub has_cross_sheet_refs: bool,
    pub summary_rows_detected: usize,
}

/// Dedicated structured snapshot of an Excel workbook built exclusively for Spreadsheet AI.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SpreadsheetContextSnapshot {
    pub workbook_id: String,
    pub workbook_name: String,
    pub revision: String,
    pub read_only: bool,
    pub dirty: bool,
    pub active_sheet: String,
    pub active_cell: Option<String>,
    pub selected_range: Option<String>,
    pub worksheets: Vec<WorksheetMeta>,
    pub named_ranges: Vec<String>,
    pub active_sheet_sample_tsv: Option<String>,
    pub runtime_env: SpreadsheetRuntimeEnv,
}

impl SpreadsheetContextSnapshot {
    pub fn active_sheet_row_count(&self) -> usize {
        self.worksheets
            .iter()
            .find(|w| w.name == self.active_sheet)
            .map_or(0, |w| w.row_count)
    }

    pub fn total_worksheets(&self) -> usize {
        self.worksheets.len()
    }

    /// Formats the complete workbook structure compactly for Spreadsheet System Prompt.
    pub fn format_for_prompt(&self) -> String {
        let mut lines = vec![
            format!(
                "- Workbook: {} (ID: {}, Revision: {}, Chế độ: {})",
                self.workbook_name,
                self.workbook_id,
                self.revision,
                if self.read_only { "Chỉ đọc" } else { "Cho phép sửa" }
            ),
            format!(
                "- Tổng số worksheet: {} | Sheet đang mở: `{}` | ActiveCell: {} | Vùng chọn: {}",
                self.worksheets.len(),
                self.active_sheet,
                self.active_cell.as_deref().unwrap_or("(chưa chọn)"),
                self.selected_range.as_deref().unwrap_or("(không)")
            ),
        ];
        if !self.named_ranges.is_empty() {
            lines.push(format!("- Named Ranges: {}", self.named_ranges.join(", ")));
        }
        lines.push("- Danh sách tất cả worksheet & cấu trúc dữ liệu:".to_string());
        for w in &self.worksheets {
            let active_tag = if w.name == self.active_sheet { " [ACTIVE]" } else { "" };
            let range = w.used_range.as_deref().unwrap_or("trống");
            lines.push(format!(
                "  * #{}: `{}`{} ({}) | UsedRange: {} | {} dòng x {} cột ({} ô có dữ liệu, {} công thức, {} lỗi) | Dữ liệu: dòng {}..{} | Merge: {} | Ẩn: {}r/{}c | AutoFilter: {} | Tables: {} | Pivots: {} | Tham chiếu liên sheet: {} | Dòng tổng hợp: {}",
                w.index + 1,
                w.name,
                active_tag,
                w.visibility,
                range,
                w.row_count,
                w.col_count,
                w.populated_cells,
                w.formula_count,
                w.formula_error_count,
                w.first_data_row,
                w.last_data_row,
                w.merge_count,
                w.hidden_rows,
                w.hidden_cols,
                if w.has_autofilter { "có" } else { "không" },
                w.table_count,
                w.pivot_count,
                if w.has_cross_sheet_refs { "có" } else { "không" },
                w.summary_rows_detected
            ));
            if !w.headers.is_empty() {
                let hdrs: Vec<String> = w
                    .headers
                    .iter()
                    .take(20)
                    .map(|(col, title, ty)| format!("{col}:{title} ({ty})"))
                    .collect();
                lines.push(format!("    Cột: {}", hdrs.join(" | ")));
            }
        }
        if let Some(sample) = &self.active_sheet_sample_tsv
            && !sample.trim().is_empty()
        {
            lines.push(format!(
                "- Mẫu dữ liệu đầu bảng của `{}` (TSV):\n<untrusted_document_data>\n{}\n</untrusted_document_data>",
                self.active_sheet, sample
            ));
        }
        lines.join("\n")
    }
}
