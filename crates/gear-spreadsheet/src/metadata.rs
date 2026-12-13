// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Sparse Row/Column Metadata, Merged Ranges, and Freeze Panes (`gear-spreadsheet`).
//!
//! Uses sparse `BTreeMap` structures instead of allocating million-element vectors for default
//! row heights or column widths.

use std::collections::BTreeMap;

use crate::patch::parse_a1_ref;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RowMeta {
    pub height_pt: Option<f64>,
    pub hidden: bool,
    pub outline_level: u8,
    pub collapsed: bool,
    pub style_idx: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColMeta {
    pub width_chars: Option<f64>,
    pub hidden: bool,
    pub outline_level: u8,
    pub collapsed: bool,
    pub style_idx: Option<u32>,
}

/// Rectangular merged cell range (0-based inclusive `(r0, c0)..=(r1, c1)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MergeRange {
    pub r0: u32,
    pub c0: u32,
    pub r1: u32,
    pub c1: u32,
}

impl MergeRange {
    pub fn parse_a1(range_ref: &str) -> Option<Self> {
        let (start, end) = range_ref.split_once(':')?;
        let (r0, c0) = parse_a1_ref(start);
        let (r1, c1) = parse_a1_ref(end);
        Some(Self {
            r0: r0.min(r1),
            c0: c0.min(c1),
            r1: r0.max(r1),
            c1: c0.max(c1),
        })
    }

    #[inline]
    pub fn contains(&self, row: u32, col: u32) -> bool {
        row >= self.r0 && row <= self.r1 && col >= self.c0 && col <= self.c1
    }

    #[inline]
    pub fn is_anchor(&self, row: u32, col: u32) -> bool {
        row == self.r0 && col == self.c0
    }

    #[inline]
    pub fn is_covered(&self, row: u32, col: u32) -> bool {
        self.contains(row, col) && !self.is_anchor(row, col)
    }
}

/// Frozen pane configuration parsed from `<sheetViews><sheetView><pane .../>`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FreezePane {
    pub frozen_rows: u32,
    pub frozen_cols: u32,
}

/// Complete sparse layout & structural metadata for a worksheet.
#[derive(Clone, Debug, PartialEq)]
pub struct WorksheetLayoutMeta {
    pub default_row_height_pt: f64,
    pub default_col_width_chars: f64,
    pub show_gridlines: bool,
    pub rows: BTreeMap<u32, RowMeta>,
    pub cols: BTreeMap<u32, ColMeta>,
    pub merges: Vec<MergeRange>,
    pub freeze_pane: Option<FreezePane>,
    /// True maximum occupied row coordinate (0-based) — distinct from `populated_row_count`!
    pub max_occupied_row: Option<u32>,
    /// True maximum occupied column coordinate (0-based).
    pub max_occupied_col: Option<u32>,
}

impl Default for WorksheetLayoutMeta {
    fn default() -> Self {
        Self {
            default_row_height_pt: 15.0,
            default_col_width_chars: 8.43,
            show_gridlines: true,
            rows: BTreeMap::new(),
            cols: BTreeMap::new(),
            merges: Vec::new(),
            freeze_pane: None,
            max_occupied_row: None,
            max_occupied_col: None,
        }
    }
}

impl WorksheetLayoutMeta {
    pub fn row_height_pt(&self, row: u32) -> f64 {
        self.rows
            .get(&row)
            .and_then(|r| {
                if r.hidden {
                    Some(0.0)
                } else {
                    r.height_pt
                }
            })
            .unwrap_or(self.default_row_height_pt)
    }

    pub fn col_width_chars(&self, col: u32) -> f64 {
        self.cols
            .get(&col)
            .and_then(|c| {
                if c.hidden {
                    Some(0.0)
                } else {
                    c.width_chars
                }
            })
            .unwrap_or(self.default_col_width_chars)
    }

    pub fn is_row_hidden(&self, row: u32) -> bool {
        self.rows.get(&row).is_some_and(|r| r.hidden)
    }

    pub fn is_col_hidden(&self, col: u32) -> bool {
        self.cols.get(&col).is_some_and(|c| c.hidden)
    }

    /// Returns the enclosing [`MergeRange`] if `(row, col)` is a covered (non-anchor) merged cell.
    pub fn covered_by_merge(&self, row: u32, col: u32) -> Option<MergeRange> {
        self.merges.iter().copied().find(|m| m.is_covered(row, col))
    }

    pub fn record_occupied(&mut self, row: u32, col: u32) {
        self.max_occupied_row = Some(self.max_occupied_row.map_or(row, |m| m.max(row)));
        self.max_occupied_col = Some(self.max_occupied_col.map_or(col, |m| m.max(col)));
    }
}
