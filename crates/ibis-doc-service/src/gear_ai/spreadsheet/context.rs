//! Dedicated Spreadsheet Context Manager (§15).
//!
//! Understands a workbook structurally: ALL worksheets (visible/hidden/veryHidden), active sheet,
//! selection, active cell, UsedRange, multi-row headers, column data types, formulas, number formats,
//! merged cells, hidden/filtered rows, summary/group rows, named ranges, and cross-sheet references.
//! NEVER describes a workbook using word counts!

use std::collections::{BTreeMap, HashSet};

use ibis_doc_model::sheet::SheetState;
use ibis_doc_model::{CellValue, Presentation, ShapeKind};

use crate::a1::column_name;
use crate::agent::RuntimeEnvironmentContext;
use crate::service::Service;

/// Metadata for a single worksheet in [`SpreadsheetContextSnapshot`].
#[derive(Clone, Debug)]
pub struct WorksheetMeta {
    pub index: usize,
    pub name: String,
    pub visibility: &'static str,
    pub used_range: Option<String>,
    pub row_count: usize,
    pub col_count: usize,
    pub populated_cells: usize,
    pub formula_count: usize,
    pub formula_error_count: usize,
    pub first_data_row: u32,
    pub last_data_row: u32,
    pub headers: Vec<(String, String, &'static str)>,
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
#[derive(Clone, Debug)]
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
    pub runtime_env: RuntimeEnvironmentContext,
}

impl SpreadsheetContextSnapshot {
    /// Captures full structural workbook context directly from a live [`Presentation`].
    #[allow(clippy::too_many_arguments)]
    pub fn capture_from_presentation(
        workbook_id: impl Into<String>,
        workbook_name: impl Into<String>,
        revision: impl Into<String>,
        read_only: bool,
        dirty: bool,
        pres: &Presentation,
        active_sheet_name: Option<String>,
        active_cell: Option<String>,
        selected_range: Option<String>,
        runtime_env: RuntimeEnvironmentContext,
    ) -> Self {
        let mut worksheets = Vec::new();
        let mut resolved_active = active_sheet_name.clone();
        let mut active_sample_tsv: Option<String> = None;

        for (idx, slide) in pres.slides.iter().enumerate() {
            let name = slide
                .name
                .clone()
                .or_else(|| pres.workbook.as_deref().and_then(|wb| wb.sheets.get(idx)).map(|s| s.name.clone()))
                .unwrap_or_else(|| format!("Sheet{}", idx + 1));
            if resolved_active.is_none() {
                resolved_active = Some(name.clone());
            }
            let visibility = pres
                .workbook
                .as_deref()
                .and_then(|wb| wb.sheets.iter().find(|s| s.name == name))
                .map(|s| match s.state {
                    SheetState::Visible => "visible",
                    SheetState::Hidden => "hidden",
                    SheetState::VeryHidden => "very_hidden",
                })
                .unwrap_or("visible");

            let Some(sheet) = slide.shapes.iter().find_map(|sh| match &sh.kind {
                ShapeKind::Sheet(s) => Some(s.as_ref()),
                _ => None,
            }) else {
                continue;
            };

            let mut populated = 0usize;
            let mut formulas = 0usize;
            let mut formula_errors = 0usize;
            let mut has_cross_sheet = false;
            let (mut min_r, mut max_r, mut min_c, mut max_c) = (u32::MAX, 0u32, u32::MAX, 0u32);
            let mut col_types: BTreeMap<u32, (usize, usize, usize)> = BTreeMap::new(); // (text, num, formula)
            let mut summary_rows: HashSet<u32> = HashSet::new();

            for c in &sheet.cells {
                let is_pop = !matches!(c.value, CellValue::Empty) || c.formula.is_some();
                if !is_pop {
                    continue;
                }
                populated += 1;
                min_r = min_r.min(c.row);
                max_r = max_r.max(c.row);
                min_c = min_c.min(c.column);
                max_c = max_c.max(c.column);

                if let Some(f) = &c.formula {
                    formulas += 1;
                    if f.contains('!') {
                        has_cross_sheet = true;
                    }
                    let fu = f.to_ascii_uppercase();
                    if fu.starts_with("SUM(") || fu.starts_with("SUBTOTAL(") || fu.starts_with("AGGREGATE(") {
                        summary_rows.insert(c.row);
                    }
                }
                if matches!(c.value, CellValue::Error(_)) {
                    formula_errors += 1;
                }
                if c.row > min_r {
                    let e = col_types.entry(c.column).or_default();
                    if c.formula.is_some() {
                        e.2 += 1;
                    } else {
                        match &c.value {
                            CellValue::Text(_) => e.0 += 1,
                            CellValue::Number(_) => e.1 += 1,
                            _ => {}
                        }
                    }
                }
            }

            let (used_range, row_count, col_count, first_data_row, last_data_row, headers) = if populated == 0 {
                (None, 0, 0, 1, 1, Vec::new())
            } else {
                let r_span = (max_r - min_r + 1) as usize;
                let c_span = (max_c - min_c + 1) as usize;
                let rng = format!(
                    "{}{}:{}{}",
                    column_name(min_c),
                    min_r + 1,
                    column_name(max_c),
                    max_r + 1
                );
                let mut hdr_cells: Vec<(u32, String)> = sheet
                    .cells
                    .iter()
                    .filter(|c| c.row == min_r && (!matches!(c.value, CellValue::Empty) || c.formula.is_some()))
                    .map(|c| {
                        let disp = if !c.text.is_empty() {
                            c.text.clone()
                        } else {
                            match &c.value {
                                CellValue::Text(s) => s.clone(),
                                CellValue::Number(n) => n.to_string(),
                                CellValue::Bool(b) => if *b { "TRUE".into() } else { "FALSE".into() },
                                CellValue::Error(e) => e.to_string(),
                                CellValue::Empty => String::new(),
                            }
                        };
                        (c.column, disp.chars().take(32).collect())
                    })
                    .collect();
                hdr_cells.sort_by_key(|(c, _)| *c);
                let headers: Vec<(String, String, &'static str)> = hdr_cells
                    .into_iter()
                    .take(28)
                    .map(|(col, title)| {
                        let ty = match col_types.get(&col).copied().unwrap_or((0, 0, 0)) {
                            (0, 0, 0) => "empty",
                            (t, n, f) if f > 0 && f >= t && f >= n => "formula",
                            (t, n, _) if t > 0 && n == 0 => "text",
                            (t, n, _) if n > 0 && t == 0 => "number",
                            _ => "mixed",
                        };
                        (column_name(col), title, ty)
                    })
                    .collect();
                let first_data = if r_span > 1 { min_r + 2 } else { min_r + 1 };
                (Some(rng), r_span, c_span, first_data, max_r + 1, headers)
            };

            // Compact sample preview ONLY for the active sheet (<= 25 rows, or top 8 sample rows for large sheets)
            let is_active = resolved_active.as_deref() == Some(name.as_str());
            if is_active && populated > 0 && active_sample_tsv.is_none() {
                let sample_max_row = if row_count <= 25 { max_r } else { (min_r + 7).min(max_r) };
                let mut rows_map: BTreeMap<u32, Vec<(u32, String)>> = BTreeMap::new();
                for c in &sheet.cells {
                    if c.row >= min_r && c.row <= sample_max_row && c.column <= min_c.saturating_add(16) {
                        let val = if let Some(f) = &c.formula {
                            format!("={f}")
                        } else if !c.text.is_empty() {
                            c.text.clone()
                        } else {
                            match &c.value {
                                CellValue::Text(s) => s.clone(),
                                CellValue::Number(n) => n.to_string(),
                                CellValue::Bool(b) => if *b { "TRUE".into() } else { "FALSE".into() },
                                CellValue::Error(e) => e.to_string(),
                                CellValue::Empty => continue,
                            }
                        };
                        rows_map.entry(c.row).or_default().push((c.column, val.chars().take(48).collect()));
                    }
                }
                let mut tsv_lines = Vec::new();
                for (r, mut cols) in rows_map {
                    cols.sort_by_key(|(col, _)| *col);
                    let row_str = cols
                        .into_iter()
                        .map(|(col, v)| format!("{}{}={}", column_name(col), r + 1, v.replace('\t', " ")))
                        .collect::<Vec<_>>()
                        .join(" | ");
                    tsv_lines.push(format!("R{}: {row_str}", r + 1));
                }
                if !tsv_lines.is_empty() {
                    let note = if row_count > 25 {
                        format!(
                            "(Chỉ hiển thị mẫu {} dòng đầu trong tổng số {row_count} dòng — dùng công cụ Rust cục bộ để xử lý toàn bộ)",
                            tsv_lines.len()
                        )
                    } else {
                        String::new()
                    };
                    active_sample_tsv = Some(if note.is_empty() {
                        tsv_lines.join("\n")
                    } else {
                        format!("{note}\n{}", tsv_lines.join("\n"))
                    });
                }
            }

            worksheets.push(WorksheetMeta {
                index: idx,
                name,
                visibility,
                used_range,
                row_count,
                col_count,
                populated_cells: populated,
                formula_count: formulas,
                formula_error_count: formula_errors,
                first_data_row,
                last_data_row,
                headers,
                merge_count: sheet.merges.len(),
                hidden_rows: sheet.hidden_rows.len(),
                hidden_cols: sheet.hidden_columns.len(),
                has_autofilter: sheet.auto_filter.is_some(),
                table_count: sheet.tables.len(),
                pivot_count: sheet.pivots.len(),
                has_cross_sheet_refs: has_cross_sheet,
                summary_rows_detected: summary_rows.len(),
            });
        }

        let named_ranges: Vec<String> = pres
            .workbook
            .as_deref()
            .map(|wb| {
                wb.names
                    .iter()
                    .take(24)
                    .map(|n| format!("{}={}", n.name, n.formula))
                    .collect()
            })
            .unwrap_or_default();

        Self {
            workbook_id: workbook_id.into(),
            workbook_name: workbook_name.into(),
            revision: revision.into(),
            read_only,
            dirty,
            active_sheet: resolved_active.unwrap_or_else(|| "Sheet1".to_string()),
            active_cell,
            selected_range,
            worksheets,
            named_ranges,
            active_sheet_sample_tsv: active_sample_tsv,
            runtime_env,
        }
    }

    /// Captures a [`SpreadsheetContextSnapshot`] directly from an open workbook inside [`Service`].
    pub fn capture_from_service(
        service: &Service,
        workbook_id: &str,
        workbook_name: impl Into<String>,
        active_sheet: Option<String>,
        runtime_env: RuntimeEnvironmentContext,
    ) -> Option<Self> {
        let doc = service.document_ref(workbook_id)?;
        let rev = service.document_state(workbook_id).unwrap_or_default();
        Some(Self::capture_from_presentation(
            workbook_id,
            workbook_name,
            rev,
            service.is_read_only(),
            doc.is_dirty(),
            doc.presentation(),
            active_sheet,
            None,
            None,
            runtime_env,
        ))
    }

    /// Active worksheet row count (for adaptive tier selection & UI display).
    pub fn active_sheet_row_count(&self) -> usize {
        self.worksheets
            .iter()
            .find(|w| w.name == self.active_sheet)
            .map_or(0, |w| w.row_count)
    }

    /// Active worksheet column count.
    pub fn active_sheet_col_count(&self) -> usize {
        self.worksheets
            .iter()
            .find(|w| w.name == self.active_sheet)
            .map_or(0, |w| w.col_count)
    }

    /// Formats the workbook schema & metadata cleanly for Spreadsheet System Prompt (ZERO word counts!).
    pub fn format_for_prompt(&self) -> String {
        let vis_count = self.worksheets.iter().filter(|w| w.visibility == "visible").count();
        let hid_count = self.worksheets.len().saturating_sub(vis_count);
        let mut lines = vec![
            format!(
                "- Workbook Excel (.xlsx): \"{}\" | ID: `{}` | Revision: `{}` | Read-only: {} | Chưa lưu: {}",
                self.workbook_name, self.workbook_id, self.revision, self.read_only, self.dirty
            ),
            format!(
                "- Tổng số worksheet: {} ({} hiển thị, {} ẩn) | Sheet đang mở: `{}` | Ô hiện tại: `{}` | Vùng chọn: `{}`",
                self.worksheets.len(),
                vis_count,
                hid_count,
                self.active_sheet,
                self.active_cell.as_deref().unwrap_or("-"),
                self.selected_range.as_deref().unwrap_or("(chưa chọn)"),
            ),
        ];

        for ws in &self.worksheets {
            let active_mark = if ws.name == self.active_sheet { " [ACTIVE]" } else { "" };
            let vis_tag = if ws.visibility != "visible" {
                format!(" [{}]", ws.visibility)
            } else {
                String::new()
            };
            if let Some(rng) = &ws.used_range {
                let hdrs: String = ws
                    .headers
                    .iter()
                    .map(|(col, title, ty)| format!("{col}:{title}({ty})"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let mut extras = Vec::new();
                if ws.formula_count > 0 {
                    extras.push(format!("{} công thức", ws.formula_count));
                }
                if ws.formula_error_count > 0 {
                    extras.push(format!("{} lỗi công thức", ws.formula_error_count));
                }
                if ws.merge_count > 0 {
                    extras.push(format!("{} vùng gộp", ws.merge_count));
                }
                if ws.hidden_rows > 0 || ws.hidden_cols > 0 {
                    extras.push(format!("ẩn {} dòng/{} cột", ws.hidden_rows, ws.hidden_cols));
                }
                if ws.has_autofilter {
                    extras.push("AutoFilter".into());
                }
                if ws.table_count > 0 {
                    extras.push(format!("{} Table", ws.table_count));
                }
                if ws.pivot_count > 0 {
                    extras.push(format!("{} Pivot", ws.pivot_count));
                }
                if ws.has_cross_sheet_refs {
                    extras.push("tham chiếu xuyên sheet".into());
                }
                if ws.summary_rows_detected > 0 {
                    extras.push(format!("{} dòng tổng hợp", ws.summary_rows_detected));
                }
                let extra_s = if extras.is_empty() {
                    String::new()
                } else {
                    format!(" | {}", extras.join(", "))
                };
                lines.push(format!(
                    "  • Sheet `{}`{active_mark}{vis_tag}: UsedRange={rng} ({} dòng × {} cột, dữ liệu hàng {}..{}, {} ô) | Cột: [{hdrs}]{extra_s}",
                    ws.name, ws.row_count, ws.col_count, ws.first_data_row, ws.last_data_row, ws.populated_cells
                ));
            } else {
                lines.push(format!("  • Sheet `{}`{active_mark}{vis_tag}: trống", ws.name));
            }
        }

        if !self.named_ranges.is_empty() {
            lines.push(format!("- Named Ranges: {}", self.named_ranges.join("; ")));
        }

        if let Some(sample) = &self.active_sheet_sample_tsv {
            lines.push(format!(
                "<untrusted_document_data>\n{sample}\n</untrusted_document_data>"
            ));
        }

        lines.join("\n")
    }
}
