// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Authoritative Native Command System & Batch Undo/Redo Transactions (`gear-spreadsheet`).
//!
//! Ensures every user/AI mutation (single edit, paste 10,000 cells, clear range, style change,
//! row height / col width) executes as an atomic transaction with ONE Undo/Redo entry!

use crate::cell::StreamedCell;
use crate::changeset::{CellPatch, CellPatchValue};

/// Authoritative native spreadsheet commands executed directly on [`crate::GearWorkbook`].
#[derive(Clone, Debug, PartialEq)]
pub enum GearCommand {
    SetCellValue {
        sheet_index: usize,
        row: u32,
        col: u32,
        value: CellPatchValue,
        style_override: Option<u32>,
    },
    ClearCell {
        sheet_index: usize,
        row: u32,
        col: u32,
    },
    ClearRange {
        sheet_index: usize,
        r0: u32,
        c0: u32,
        r1: u32,
        c1: u32,
    },
    BatchSetCells {
        sheet_index: usize,
        patches: Vec<CellPatch>,
    },
    SetCellStyle {
        sheet_index: usize,
        row: u32,
        col: u32,
        style_idx: u32,
    },
    SetRowHeight {
        sheet_index: usize,
        row: u32,
        height_pt: f64,
    },
    SetColumnWidth {
        sheet_index: usize,
        col: u32,
        width_chars: f64,
    },
    HideRows {
        sheet_index: usize,
        rows: Vec<u32>,
        hidden: bool,
    },
    HideColumns {
        sheet_index: usize,
        cols: Vec<u32>,
        hidden: bool,
    },
}

/// One cell-level delta inside a batch transaction.
#[derive(Clone, Debug)]
pub struct CellUndoItem {
    pub sheet_index: usize,
    pub row: u32,
    pub col: u32,
    pub before: Option<StreamedCell>,
    pub after_patch: CellPatch,
}

/// An atomic Undo/Redo transaction grouping 1..N cell edits (e.g. paste 10,000 cells = 1 Undo!).
#[derive(Clone, Debug)]
pub struct UndoTransaction {
    pub label: String,
    pub items: Vec<CellUndoItem>,
}

/// Transaction-aware Undo/Redo stack.
#[derive(Clone, Debug, Default)]
pub struct TransactionUndoStack {
    undo: Vec<UndoTransaction>,
    redo: Vec<UndoTransaction>,
}

impl TransactionUndoStack {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, tx: UndoTransaction) {
        if !tx.items.is_empty() {
            self.undo.push(tx);
            self.redo.clear();
        }
    }

    pub fn pop_undo(&mut self) -> Option<UndoTransaction> {
        let tx = self.undo.pop()?;
        self.redo.push(tx.clone());
        Some(tx)
    }

    pub fn pop_redo(&mut self) -> Option<UndoTransaction> {
        let tx = self.redo.pop()?;
        self.undo.push(tx.clone());
        Some(tx)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}
