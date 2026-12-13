// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Compressed Repeated Row & Cell Storage Engine (`gear-odf` 1.0, §8).
//!
//! Guarantees:
//! - `1,002,659` trailing repeated empty rows = ZERO allocated row/cell objects!
//! - `5,000` repeated populated rows = ONE [`RepeatedRowSpan`] (never expanded into 5,000×N cells!).
//! - `O(log R + log C)` random cell lookup across 1,048,576 × 16,384 logical grid.
//! - Virtualized `query_viewport(r0, r1, c0, c1)` expands ONLY visible cells.
//! - Exact interval splitting on `set_cell(row, col, val)` with Undo/Redo!

use std::sync::Arc;

use gear_spreadsheet::{CellError, CellValue, StreamedCell};

use crate::error::OdfError;

pub const MAX_LOGICAL_ROWS: u32 = 1_048_576;
pub const MAX_LOGICAL_COLS: u32 = 16_384;

#[derive(Clone, Debug, PartialEq)]
pub enum OdfCellValue {
    Blank,
    Text(Arc<str>),
    Number { raw: Arc<str>, value: f64 },
    Percentage { raw: Arc<str>, value: f64 },
    Currency { raw: Arc<str>, value: f64, currency: Option<Arc<str>> },
    Date { iso: Arc<str>, excel_serial: Option<f64> },
    Time { iso: Arc<str> },
    Boolean(bool),
    Error(Arc<str>),
}

impl OdfCellValue {
    pub fn is_blank(&self) -> bool {
        matches!(self, Self::Blank)
    }

    pub fn to_gear_cell_value(&self, formula: Option<&str>) -> CellValue {
        let base = match self {
            Self::Blank => CellValue::Blank,
            Self::Text(s) => {
                if s.is_empty() {
                    CellValue::EmptyString
                } else {
                    CellValue::Text(Arc::clone(s))
                }
            }
            Self::Number { raw, value }
            | Self::Percentage { raw, value }
            | Self::Currency { raw, value, .. } => CellValue::Number {
                value: *value,
                raw: Some(Arc::clone(raw)),
            },
            Self::Date { iso, excel_serial } => {
                if let Some(serial) = excel_serial {
                    CellValue::DateSerial {
                        serial: *serial,
                        is_1904: false,
                    }
                } else {
                    CellValue::Text(Arc::clone(iso))
                }
            }
            Self::Time { iso } => CellValue::Text(Arc::clone(iso)),
            Self::Boolean(b) => CellValue::Boolean(*b),
            Self::Error(e) => CellValue::Error(CellError::from_code(e)),
        };
        if let Some(f) = formula {
            CellValue::Formula {
                expr: Arc::from(f),
                cached: Box::new(base),
                cache_stale: false,
                is_shared: false,
            }
        } else {
            base
        }
    }

    pub fn raw_display_string(&self) -> String {
        match self {
            Self::Blank => String::new(),
            Self::Text(s) => s.to_string(),
            Self::Number { raw, .. }
            | Self::Percentage { raw, .. }
            | Self::Currency { raw, .. } => raw.to_string(),
            Self::Date { iso, .. } | Self::Time { iso } => iso.to_string(),
            Self::Boolean(b) => if *b { "TRUE" } else { "FALSE" }.to_string(),
            Self::Error(e) => e.to_string(),
        }
    }
}

/// Run-length compressed horizontal span of identical cells `[start_col .. start_col + count)`.
#[derive(Clone, Debug, PartialEq)]
pub struct RepeatedCellSpan {
    pub start_col: u32,
    pub count: u32,
    pub value: OdfCellValue,
    pub formula: Option<Arc<str>>,
    pub style_name: Option<Arc<str>>,
    pub span_cols: u32,
    pub span_rows: u32,
}

impl RepeatedCellSpan {
    pub fn end_col_exclusive(&self) -> u32 {
        self.start_col.saturating_add(self.count)
    }

    pub fn is_effectively_empty(&self) -> bool {
        self.value.is_blank() && self.formula.is_none() && self.style_name.is_none()
    }
}

/// Run-length compressed vertical span of identical rows `[start_row .. start_row + count)`.
#[derive(Clone, Debug, PartialEq)]
pub struct RepeatedRowSpan {
    pub start_row: u32,
    pub count: u32,
    pub style_name: Option<Arc<str>>,
    pub hidden: bool,
    /// Sorted, non-overlapping [`RepeatedCellSpan`]s within this row span.
    pub cells: Vec<RepeatedCellSpan>,
}

impl RepeatedRowSpan {
    pub fn end_row_exclusive(&self) -> u32 {
        self.start_row.saturating_add(self.count)
    }

    pub fn find_cell(&self, col: u32) -> Option<&RepeatedCellSpan> {
        let idx = self
            .cells
            .binary_search_by(|sp| {
                if col < sp.start_col {
                    std::cmp::Ordering::Greater
                } else if col >= sp.end_col_exclusive() {
                    std::cmp::Ordering::Less
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .ok()?;
        Some(&self.cells[idx])
    }
}

#[derive(Clone, Debug)]
struct UndoMutation {
    row: u32,
    col: u32,
    old_val: OdfCellValue,
    old_formula: Option<Arc<str>>,
    new_val: OdfCellValue,
    new_formula: Option<Arc<str>>,
}

/// Sparse, run-length compressed worksheet storage supporting `1,048,576 × 16,384` logical grids
/// with exact interval splitting on mutation and O(log R + log C) lookup.
#[derive(Clone, Debug, Default)]
pub struct CompressedSheetStore {
    /// Sorted, non-overlapping populated (or styled) row spans.
    row_spans: Vec<RepeatedRowSpan>,
    pub logical_rows: u32,
    pub logical_cols: u32,
    pub max_populated_row: Option<u32>,
    pub max_populated_col: Option<u32>,
    pub populated_cell_count: u64,
    undo_stack: Vec<UndoMutation>,
    redo_stack: Vec<UndoMutation>,
}

impl CompressedSheetStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn row_span_count(&self) -> usize {
        self.row_spans.len()
    }

    pub fn row_spans(&self) -> &[RepeatedRowSpan] {
        &self.row_spans
    }

    /// Appends a sorted row span during sequential streaming. Trailing empty unstyled rows only
    /// advance `logical_rows` (ZERO allocations!).
    pub fn push_streamed_row_span(&mut self, span: RepeatedRowSpan) -> Result<(), OdfError> {
        let end_row = span
            .start_row
            .checked_add(span.count)
            .ok_or_else(|| OdfError::ArithmeticOverflow("row repeat overflow".to_string()))?;
        if end_row > MAX_LOGICAL_ROWS {
            return Err(OdfError::OutOfBounds(format!(
                "Row span [{}, {}) exceeds {MAX_LOGICAL_ROWS} logical row limit",
                span.start_row, end_row
            )));
        }
        self.logical_rows = self.logical_rows.max(end_row);

        let has_populated_cells = span
            .cells
            .iter()
            .any(|c| !c.value.is_blank() || c.formula.is_some());

        if has_populated_cells {
            let last_row = end_row - 1;
            self.max_populated_row = Some(self.max_populated_row.map_or(last_row, |m| m.max(last_row)));
            for c in &span.cells {
                let end_col = c
                    .start_col
                    .checked_add(c.count)
                    .ok_or_else(|| OdfError::ArithmeticOverflow("col repeat overflow".to_string()))?;
                if end_col > MAX_LOGICAL_COLS {
                    return Err(OdfError::OutOfBounds(format!(
                        "Col span [{}, {}) exceeds {MAX_LOGICAL_COLS} logical col limit",
                        c.start_col, end_col
                    )));
                }
                self.logical_cols = self.logical_cols.max(end_col);
                if !c.value.is_blank() || c.formula.is_some() {
                    let last_col = end_col - 1;
                    self.max_populated_col =
                        Some(self.max_populated_col.map_or(last_col, |m| m.max(last_col)));
                    self.populated_cell_count = self
                        .populated_cell_count
                        .saturating_add((span.count as u64).saturating_mul(c.count as u64));
                }
            }
            self.row_spans.push(span);
        } else if span.hidden || span.style_name.is_some() {
            // Preserve hidden/styled empty row metadata without expanding into cell objects!
            if !span.cells.is_empty() || span.hidden {
                self.row_spans.push(span);
            }
        }
        Ok(())
    }

    fn find_row_span_index(&self, row: u32) -> Result<usize, usize> {
        self.row_spans.binary_search_by(|sp| {
            if row < sp.start_row {
                std::cmp::Ordering::Greater
            } else if row >= sp.end_row_exclusive() {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
    }

    /// O(log R + log C) lookup across compressed repeated spans.
    pub fn get_cell(&self, row: u32, col: u32) -> Option<(OdfCellValue, Option<Arc<str>>, Option<Arc<str>>)> {
        let r_idx = self.find_row_span_index(row).ok()?;
        let c_span = self.row_spans[r_idx].find_cell(col)?;
        if c_span.value.is_blank() && c_span.formula.is_none() {
            return None;
        }
        Some((
            c_span.value.clone(),
            c_span.formula.clone(),
            c_span.style_name.clone(),
        ))
    }

    /// Virtualized viewport query: expands ONLY cells intersecting `[r0..=r1] x [c0..=c1]`
    /// into [`StreamedCell`]s ready for GPUI rendering!
    pub fn query_viewport(
        &self,
        r0: u32,
        r1: u32,
        c0: u32,
        c1: u32,
        style_index_for: impl Fn(Option<&str>) -> u32,
    ) -> Vec<StreamedCell> {
        if r0 > r1 || c0 > c1 || self.row_spans.is_empty() {
            return Vec::new();
        }
        let start_idx = match self.find_row_span_index(r0) {
            Ok(i) => i,
            Err(i) => i,
        };
        let mut out = Vec::new();
        for r_span in &self.row_spans[start_idx..] {
            if r_span.start_row > r1 {
                break;
            }
            let rr_start = r_span.start_row.max(r0);
            let rr_end = (r_span.end_row_exclusive().saturating_sub(1)).min(r1);
            if rr_start > rr_end {
                continue;
            }
            for c_span in &r_span.cells {
                if c_span.start_col > c1 {
                    break;
                }
                let cc_end_ex = c_span.end_col_exclusive();
                if cc_end_ex <= c0 {
                    continue;
                }
                if c_span.value.is_blank() && c_span.formula.is_none() {
                    continue;
                }
                let cc_start = c_span.start_col.max(c0);
                let cc_end = (cc_end_ex.saturating_sub(1)).min(c1);
                let style_idx = style_index_for(c_span.style_name.as_deref());
                let raw_val = c_span.value.raw_display_string();
                let typed = c_span.value.to_gear_cell_value(c_span.formula.as_deref());
                let formula_str = c_span.formula.as_ref().map(|f| f.to_string());

                let is_str = matches!(c_span.value, OdfCellValue::Text(_) | OdfCellValue::Time { .. });
                for r in rr_start..=rr_end {
                    for c in cc_start..=cc_end {
                        out.push(StreamedCell {
                            row: r,
                            col: c,
                            raw_value: raw_val.clone(),
                            is_string: is_str,
                            typed: typed.clone(),
                            style_idx,
                            formula: formula_str.clone(),
                        });
                    }
                }
            }
        }
        out
    }

    /// Mutates `(row, col)` with exact interval splitting on both row and column repeat spans!
    /// Records Undo step and clears Redo stack.
    pub fn set_cell(
        &mut self,
        row: u32,
        col: u32,
        new_val: OdfCellValue,
        new_formula: Option<Arc<str>>,
    ) -> Result<(), OdfError> {
        if row >= MAX_LOGICAL_ROWS || col >= MAX_LOGICAL_COLS {
            return Err(OdfError::OutOfBounds(format!(
                "Cell ({row}, {col}) exceeds logical bounds"
            )));
        }
        let (old_val, old_formula) = self
            .get_cell(row, col)
            .map(|(v, f, _)| (v, f))
            .unwrap_or((OdfCellValue::Blank, None));

        self.apply_cell_raw(row, col, new_val.clone(), new_formula.clone());
        self.undo_stack.push(UndoMutation {
            row,
            col,
            old_val,
            old_formula,
            new_val,
            new_formula,
        });
        self.redo_stack.clear();
        Ok(())
    }

    pub fn undo(&mut self) -> bool {
        let Some(m) = self.undo_stack.pop() else {
            return false;
        };
        self.apply_cell_raw(m.row, m.col, m.old_val.clone(), m.old_formula.clone());
        self.redo_stack.push(m);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(m) = self.redo_stack.pop() else {
            return false;
        };
        self.apply_cell_raw(m.row, m.col, m.new_val.clone(), m.new_formula.clone());
        self.undo_stack.push(m);
        true
    }

    fn apply_cell_raw(
        &mut self,
        row: u32,
        col: u32,
        new_val: OdfCellValue,
        new_formula: Option<Arc<str>>,
    ) {
        self.logical_rows = self.logical_rows.max(row + 1);
        self.logical_cols = self.logical_cols.max(col + 1);
        if !new_val.is_blank() || new_formula.is_some() {
            self.max_populated_row = Some(self.max_populated_row.map_or(row, |m| m.max(row)));
            self.max_populated_col = Some(self.max_populated_col.map_or(col, |m| m.max(col)));
        }

        match self.find_row_span_index(row) {
            Ok(idx) => {
                let span = self.row_spans.remove(idx);
                let mut insert_at = idx;

                // 1. Split BEFORE `row`
                if span.start_row < row {
                    let before_cnt = row - span.start_row;
                    self.row_spans.insert(
                        insert_at,
                        RepeatedRowSpan {
                            start_row: span.start_row,
                            count: before_cnt,
                            style_name: span.style_name.clone(),
                            hidden: span.hidden,
                            cells: span.cells.clone(),
                        },
                    );
                    insert_at += 1;
                }

                // 2. Single edited row at `row` with column interval splitting
                let mut edited_cells = span.cells.clone();
                split_and_set_col(&mut edited_cells, col, new_val, new_formula);
                self.row_spans.insert(
                    insert_at,
                    RepeatedRowSpan {
                        start_row: row,
                        count: 1,
                        style_name: span.style_name.clone(),
                        hidden: span.hidden,
                        cells: edited_cells,
                    },
                );
                insert_at += 1;

                // 3. Split AFTER `row`
                let end_ex = span.end_row_exclusive();
                if row + 1 < end_ex {
                    self.row_spans.insert(
                        insert_at,
                        RepeatedRowSpan {
                            start_row: row + 1,
                            count: end_ex - (row + 1),
                            style_name: span.style_name,
                            hidden: span.hidden,
                            cells: span.cells,
                        },
                    );
                }
            }
            Err(insert_idx) => {
                if new_val.is_blank() && new_formula.is_none() {
                    return;
                }
                self.row_spans.insert(
                    insert_idx,
                    RepeatedRowSpan {
                        start_row: row,
                        count: 1,
                        style_name: None,
                        hidden: false,
                        cells: vec![RepeatedCellSpan {
                            start_col: col,
                            count: 1,
                            value: new_val,
                            formula: new_formula,
                            style_name: None,
                            span_cols: 1,
                            span_rows: 1,
                        }],
                    },
                );
            }
        }
    }
}

fn split_and_set_col(
    cells: &mut Vec<RepeatedCellSpan>,
    col: u32,
    new_val: OdfCellValue,
    new_formula: Option<Arc<str>>,
) {
    let pos = cells.binary_search_by(|sp| {
        if col < sp.start_col {
            std::cmp::Ordering::Greater
        } else if col >= sp.end_col_exclusive() {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Equal
        }
    });
    match pos {
        Ok(idx) => {
            let sp = cells.remove(idx);
            let mut at = idx;
            if sp.start_col < col {
                cells.insert(
                    at,
                    RepeatedCellSpan {
                        start_col: sp.start_col,
                        count: col - sp.start_col,
                        value: sp.value.clone(),
                        formula: sp.formula.clone(),
                        style_name: sp.style_name.clone(),
                        span_cols: sp.span_cols,
                        span_rows: sp.span_rows,
                    },
                );
                at += 1;
            }
            if !new_val.is_blank() || new_formula.is_some() || sp.style_name.is_some() {
                cells.insert(
                    at,
                    RepeatedCellSpan {
                        start_col: col,
                        count: 1,
                        value: new_val,
                        formula: new_formula,
                        style_name: sp.style_name.clone(),
                        span_cols: sp.span_cols,
                        span_rows: sp.span_rows,
                    },
                );
                at += 1;
            }
            let end_ex = sp.end_col_exclusive();
            if col + 1 < end_ex {
                cells.insert(
                    at,
                    RepeatedCellSpan {
                        start_col: col + 1,
                        count: end_ex - (col + 1),
                        value: sp.value,
                        formula: sp.formula,
                        style_name: sp.style_name,
                        span_cols: sp.span_cols,
                        span_rows: sp.span_rows,
                    },
                );
            }
        }
        Err(idx) => {
            if !new_val.is_blank() || new_formula.is_some() {
                cells.insert(
                    idx,
                    RepeatedCellSpan {
                        start_col: col,
                        count: 1,
                        value: new_val,
                        formula: new_formula,
                        style_name: None,
                        span_cols: 1,
                        span_rows: 1,
                    },
                );
            }
        }
    }
}
