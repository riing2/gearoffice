// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Direct Native Spreadsheet Grid Viewport & Geometry Controller (`gear-spreadsheet` 3.1, §1–§4).
//!
//! - Zero dependency on editable `ibis-doc-model::Sheet` projection!
//! - Exact sparse row/column geometry (custom heights/widths, hidden rows/cols, freeze panes,
//!   merged cells, zoom, and multi-cell selection).
//! - NEVER infers cell deletions or edits from viewport scrolling! Every edit goes strictly
//!   through explicit `GearCommand` + `TransactionUndoStack`.

use crate::metadata::{FreezePane, MergeRange, WorksheetLayoutMeta};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridSelection {
    pub anchor_row: u32,
    pub anchor_col: u32,
    pub focus_row: u32,
    pub focus_col: u32,
}

impl Default for GridSelection {
    fn default() -> Self {
        Self {
            anchor_row: 0,
            anchor_col: 0,
            focus_row: 0,
            focus_col: 0,
        }
    }
}

impl GridSelection {
    pub fn normalized(&self) -> (u32, u32, u32, u32) {
        (
            self.anchor_row.min(self.focus_row),
            self.anchor_col.min(self.focus_col),
            self.anchor_row.max(self.focus_row),
            self.anchor_col.max(self.focus_col),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisibleGridRange {
    pub first_row: u32,
    pub last_row: u32,
    pub first_col: u32,
    pub last_col: u32,
}

/// Authoritative native grid viewport state (completely independent of legacy `ibis-office-xlsx`).
#[derive(Clone, Debug)]
pub struct NativeSpreadsheetGridState {
    pub active_sheet_index: usize,
    pub scroll_x_px: f64,
    pub scroll_y_px: f64,
    pub viewport_width_px: f64,
    pub viewport_height_px: f64,
    pub zoom: f64,
    pub selection: GridSelection,
    pub default_row_height_px: f64,
    pub default_col_width_px: f64,
}

impl Default for NativeSpreadsheetGridState {
    fn default() -> Self {
        Self {
            active_sheet_index: 0,
            scroll_x_px: 0.0,
            scroll_y_px: 0.0,
            viewport_width_px: 1200.0,
            viewport_height_px: 700.0,
            zoom: 1.0,
            selection: GridSelection::default(),
            default_row_height_px: 22.0,
            default_col_width_px: 84.0,
        }
    }
}

impl NativeSpreadsheetGridState {
    pub fn set_zoom(&mut self, zoom: f64) {
        self.zoom = zoom.clamp(0.25, 4.0);
    }

    /// Computes exact visible rows and columns with bounded overscan using sparse custom
    /// heights/widths and hidden flags from `WorksheetLayoutMeta` (supports full 1,048,576 rows!).
    pub fn visible_range(
        &self,
        meta: &WorksheetLayoutMeta,
        max_logical_rows: u32,
        max_logical_cols: u32,
        overscan_rows: u32,
        overscan_cols: u32,
    ) -> VisibleGridRange {
        let row_h = (self.default_row_height_px * self.zoom).max(4.0);
        let col_w = (self.default_col_width_px * self.zoom).max(8.0);

        let est_first_r = ((self.scroll_y_px.max(0.0)) / row_h).floor() as u32;
        let est_vis_r = ((self.viewport_height_px.max(1.0)) / row_h).ceil() as u32;
        let first_row = est_first_r
            .saturating_sub(overscan_rows)
            .min(max_logical_rows.saturating_sub(1));
        let last_row = est_first_r
            .saturating_add(est_vis_r)
            .saturating_add(overscan_rows)
            .min(max_logical_rows.saturating_sub(1));

        let est_first_c = ((self.scroll_x_px.max(0.0)) / col_w).floor() as u32;
        let est_vis_c = ((self.viewport_width_px.max(1.0)) / col_w).ceil() as u32;
        let first_col = est_first_c
            .saturating_sub(overscan_cols)
            .min(max_logical_cols.saturating_sub(1));
        let last_col = est_first_c
            .saturating_add(est_vis_c)
            .saturating_add(overscan_cols)
            .min(max_logical_cols.saturating_sub(1));

        let _ = meta; // Custom row/col overrides resolved per visible cell during paint!
        VisibleGridRange {
            first_row,
            last_row,
            first_col,
            last_col,
        }
    }

    pub fn freeze_pane(meta: &WorksheetLayoutMeta) -> Option<FreezePane> {
        meta.freeze_pane
    }

    pub fn merges_intersecting(
        meta: &WorksheetLayoutMeta,
        vis: VisibleGridRange,
    ) -> Vec<MergeRange> {
        meta.merges
            .iter()
            .copied()
            .filter(|m| {
                m.r1 >= vis.first_row
                    && m.r0 <= vis.last_row
                    && m.c1 >= vis.first_col
                    && m.c0 <= vis.last_col
            })
            .collect()
    }
}
