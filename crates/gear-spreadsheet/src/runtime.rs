// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Unified Neutral Native Workbook Runtime Contract (`gear-spreadsheet` 2.1, §4).
//!
//! Serves BOTH `.xlsx`/`.xlsm` (`GearWorkbook`) and `.ods`/`.ots` (`gear_odf::OdfWorkbook`)
//! through one neutral runtime interface without creating circular crate dependencies or
//! duplicating authoritative workbook state!

use crate::cell::StreamedCell;
use crate::metadata::WorksheetLayoutMeta;
use crate::styles::StyleRegistry;
use crate::workbook::WorksheetVisibility;

/// Stable workbook source format identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkbookFormatKind {
    Xlsx,
    Xlsm,
    Ods,
    Ots,
}

/// Summary metadata for a worksheet tab.
#[derive(Clone, Debug)]
pub struct RuntimeSheetMeta {
    pub index: usize,
    pub name: String,
    pub visibility: WorksheetVisibility,
    pub max_populated_row: Option<u32>,
    pub max_populated_col: Option<u32>,
    pub logical_rows: u32,
    pub logical_cols: u32,
}

/// Bounded viewport slice returned by [`NativeWorkbookRuntime::query_viewport`].
#[derive(Clone, Debug)]
pub struct ViewportSlice {
    pub sheet_index: usize,
    pub r0: u32,
    pub r1: u32,
    pub c0: u32,
    pub c1: u32,
    pub cells: Vec<StreamedCell>,
}

/// Neutral runtime contract shared by `GearWorkbook` (OOXML) and `OdfWorkbook` (ODF).
pub trait NativeWorkbookRuntime {
    fn format_kind(&self) -> WorkbookFormatKind;
    fn sheet_count(&self) -> usize;
    fn sheet_meta(&self, sheet_idx: usize) -> Option<RuntimeSheetMeta>;
    /// Returns the first visible worksheet index (never auto-selects a hidden sheet as active!).
    fn first_visible_sheet_index(&self) -> usize {
        for i in 0..self.sheet_count() {
            if let Some(m) = self.sheet_meta(i) {
                if m.visibility == WorksheetVisibility::Visible {
                    return i;
                }
            }
        }
        0
    }
    fn get_cell_runtime(&self, sheet_idx: usize, row: u32, col: u32) -> Option<StreamedCell>;
    /// Bounded virtualized viewport query — MUST NEVER materialize the full worksheet!
    fn query_viewport(
        &self,
        sheet_idx: usize,
        r0: u32,
        r1: u32,
        c0: u32,
        c1: u32,
    ) -> ViewportSlice;
    fn layout_meta(&self, sheet_idx: usize) -> Option<WorksheetLayoutMeta>;
    fn styles_registry(&self) -> StyleRegistry;
}

impl NativeWorkbookRuntime for crate::workbook::GearWorkbook {
    fn format_kind(&self) -> WorkbookFormatKind {
        WorkbookFormatKind::Xlsx
    }

    fn sheet_count(&self) -> usize {
        self.sheet_names().len()
    }

    fn sheet_meta(&self, sheet_idx: usize) -> Option<RuntimeSheetMeta> {
        let snap = self.sheet_state(sheet_idx)?;
        let layout = self.sheet_layout_meta(sheet_idx);
        Some(RuntimeSheetMeta {
            index: sheet_idx,
            name: snap.name,
            visibility: snap.visibility,
            max_populated_row: self.max_occupied_row(sheet_idx),
            max_populated_col: layout.as_ref().and_then(|l| l.max_occupied_col),
            logical_rows: 1_048_576,
            logical_cols: 16_384,
        })
    }

    fn get_cell_runtime(&self, sheet_idx: usize, row: u32, col: u32) -> Option<StreamedCell> {
        self.get_cell(sheet_idx, row, col)
    }

    fn query_viewport(
        &self,
        sheet_idx: usize,
        r0: u32,
        r1: u32,
        c0: u32,
        c1: u32,
    ) -> ViewportSlice {
        let cells = self.query_viewport(sheet_idx, r0, r1, c0, c1);
        ViewportSlice {
            sheet_index: sheet_idx,
            r0,
            r1,
            c0,
            c1,
            cells,
        }
    }

    fn layout_meta(&self, sheet_idx: usize) -> Option<WorksheetLayoutMeta> {
        self.sheet_layout_meta(sheet_idx)
    }

    fn styles_registry(&self) -> StyleRegistry {
        (*self.styles()).clone()
    }
}
