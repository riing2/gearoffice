// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Revision-safe Worksheet ChangeSet and Undo/Redo journal for `gear-spreadsheet`.
//!
//! Solves P0 Concurrent Save Data Loss: every mutation is stamped with a monotonic
//! `ChangeSequence` (`seq: u64`). After a save completes for `snapshot_seq`, ONLY mutations
//! with `seq <= snapshot_seq` are retired — newer edits (even to the exact same cell!)
//! remain intact and keep the worksheet Dirty.

use std::collections::BTreeMap;

use crate::cell::{CellError, CellValue, StreamedCell};

/// Exact typed formula cached result (P0 Fix §5): preserves full OOXML cell type
/// semantics (`t="b"`, `t="e"`, `t="str"`, numeric, empty string, or omitted `<v>`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormulaCache {
    Missing,
    Stale,
    Pending,
    Number(String),
    Text(String),
    EmptyString,
    Boolean(bool),
    Error(String),
}

impl FormulaCache {
    pub fn to_cell_value(&self) -> CellValue {
        match self {
            Self::Missing | Self::Stale | Self::Pending => CellValue::Blank,
            Self::EmptyString => CellValue::EmptyString,
            Self::Text(s) => CellValue::Text(std::sync::Arc::from(s.as_str())),
            Self::Number(raw) => CellValue::Number {
                value: raw.parse::<f64>().unwrap_or(0.0),
                raw: Some(std::sync::Arc::from(raw.as_str())),
            },
            Self::Boolean(b) => CellValue::Boolean(*b),
            Self::Error(e) => CellValue::Error(CellError::from_code(e)),
        }
    }

    pub fn is_stale_or_missing(&self) -> bool {
        matches!(self, Self::Missing | Self::Stale | Self::Pending)
    }
}

/// Exact typed cell mutation payload for lossless XML patching and overlay storage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CellPatchValue {
    /// Clears the cell completely (removes `<c>` or clears value/formula).
    Clear,
    /// Numeric value (`<c r="..."><v>123.45</v></c>`).
    Numeric(String),
    /// Inline Unicode string (`<c r="..." t="inlineStr"><is><t>...</t></is></c>`).
    InlineString(String),
    /// Reference into `xl/sharedStrings.xml` (`<c r="..." t="s"><v>idx</v></c>`).
    SharedStringIndex(u32),
    /// Boolean (`<c r="..." t="b"><v>0|1</v></c>`).
    Boolean(bool),
    /// Error (`<c r="..." t="e"><v>#REF!</v></c>`).
    Error(String),
    /// Formula with optional cached value (backward-compatible struct variant).
    Formula {
        formula: String,
        cached_value: Option<String>,
        cached_is_string: bool,
    },
    /// Formula with exact typed [`FormulaCache`] (`Number`, `Text`, `EmptyString`, `Boolean`,
    /// `Error`, `Missing`, `Stale`, `Pending`).
    TypedFormula {
        formula: String,
        cache: FormulaCache,
    },
}

impl CellPatchValue {
    pub fn to_cell_value(&self) -> CellValue {
        match self {
            Self::Clear => CellValue::Blank,
            Self::Numeric(raw) => CellValue::Number {
                value: raw.parse::<f64>().unwrap_or(0.0),
                raw: Some(std::sync::Arc::from(raw.as_str())),
            },
            Self::InlineString(s) => {
                if s.is_empty() {
                    CellValue::EmptyString
                } else {
                    CellValue::Text(std::sync::Arc::from(s.as_str()))
                }
            }
            Self::SharedStringIndex(idx) => CellValue::SharedString {
                index: *idx,
                resolved: std::sync::Arc::from(idx.to_string().as_str()),
            },
            Self::Boolean(b) => CellValue::Boolean(*b),
            Self::Error(e) => CellValue::Error(CellError::from_code(e)),
            Self::Formula {
                formula,
                cached_value,
                cached_is_string,
            } => {
                let cached = match cached_value {
                    None => CellValue::Blank,
                    Some(v) if *cached_is_string => CellValue::Text(std::sync::Arc::from(v.as_str())),
                    Some(v) => {
                        if let Ok(num) = v.parse::<f64>() {
                            CellValue::Number {
                                value: num,
                                raw: Some(std::sync::Arc::from(v.as_str())),
                            }
                        } else {
                            CellValue::Text(std::sync::Arc::from(v.as_str()))
                        }
                    }
                };
                CellValue::Formula {
                    expr: std::sync::Arc::from(formula.as_str()),
                    cached: Box::new(cached),
                    cache_stale: cached_value.is_none(),
                    is_shared: false,
                }
            }
            Self::TypedFormula { formula, cache } => CellValue::Formula {
                expr: std::sync::Arc::from(formula.as_str()),
                cached: Box::new(cache.to_cell_value()),
                cache_stale: cache.is_stale_or_missing(),
                is_shared: false,
            },
        }
    }
}

/// A single cell mutation targeting `(row, col)` (0-based).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellPatch {
    pub row: u32,
    pub col: u32,
    pub value: CellPatchValue,
    pub style_override: Option<u32>,
}

/// A cell mutation stamped with its monotonic workbook `ChangeSequence`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionedCellPatch {
    pub seq: u64,
    pub patch: CellPatch,
}

/// Versioned row height / visibility mutation (0-based row index).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RowLayoutPatch {
    pub height_pt: Option<f64>,
    pub hidden: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VersionedRowPatch {
    pub seq: u64,
    pub patch: RowLayoutPatch,
}

/// Versioned column width / visibility mutation (0-based col index).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColLayoutPatch {
    pub width_chars: Option<f64>,
    pub hidden: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VersionedColPatch {
    pub seq: u64,
    pub patch: ColLayoutPatch,
}

/// Authoritative dirty change set for a single worksheet, ordered by `(row, col)`.
#[derive(Clone, Debug, Default)]
pub struct WorksheetChangeSet {
    /// Map `(row, col)` -> latest `VersionedCellPatch`.
    pub entries: BTreeMap<(u32, u32), VersionedCellPatch>,
    /// Map `row_0based` -> latest `VersionedRowPatch` (height / hidden).
    pub row_patches: BTreeMap<u32, VersionedRowPatch>,
    /// Map `col_0based` -> latest `VersionedColPatch` (width / hidden).
    pub col_patches: BTreeMap<u32, VersionedColPatch>,
    /// Authoritative merge cells list override when user merged/unmerged ranges.
    pub merges_override: Option<(u64, Vec<crate::metadata::MergeRange>)>,
}

impl WorksheetChangeSet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_cell_versioned(&mut self, seq: u64, patch: CellPatch) {
        self.entries
            .insert((patch.row, patch.col), VersionedCellPatch { seq, patch });
    }

    /// Convenience helper for callers without explicit sequence numbering (uses `seq = 1`).
    pub fn set_cell(&mut self, patch: CellPatch) {
        let next_seq = self
            .entries
            .values()
            .map(|v| v.seq)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        self.set_cell_versioned(next_seq, patch);
    }

    pub fn set_row_layout_versioned(&mut self, seq: u64, row: u32, patch: RowLayoutPatch) {
        let merged = if let Some(prev) = self.row_patches.get(&row) {
            RowLayoutPatch {
                height_pt: patch.height_pt.or(prev.patch.height_pt),
                hidden: patch.hidden.or(prev.patch.hidden),
            }
        } else {
            patch
        };
        self.row_patches.insert(row, VersionedRowPatch { seq, patch: merged });
    }

    pub fn set_col_layout_versioned(&mut self, seq: u64, col: u32, patch: ColLayoutPatch) {
        let merged = if let Some(prev) = self.col_patches.get(&col) {
            ColLayoutPatch {
                width_chars: patch.width_chars.or(prev.patch.width_chars),
                hidden: patch.hidden.or(prev.patch.hidden),
            }
        } else {
            patch
        };
        self.col_patches.insert(col, VersionedColPatch { seq, patch: merged });
    }

    pub fn set_merges_override_versioned(&mut self, seq: u64, merges: Vec<crate::metadata::MergeRange>) {
        self.merges_override = Some((seq, merges));
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
            && self.row_patches.is_empty()
            && self.col_patches.is_empty()
            && self.merges_override.is_none()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
            + self.row_patches.len()
            + self.col_patches.len()
            + usize::from(self.merges_override.is_some())
    }

    pub fn get(&self, row: u32, col: u32) -> Option<&CellPatch> {
        self.entries.get(&(row, col)).map(|v| &v.patch)
    }

    /// Creates an immutable snapshot of all mutations with `seq <= max_seq`.
    pub fn snapshot_up_to(&self, max_seq: u64) -> Self {
        let entries = self
            .entries
            .iter()
            .filter(|(_, v)| v.seq <= max_seq)
            .map(|(&k, v)| (k, v.clone()))
            .collect();
        let row_patches = self
            .row_patches
            .iter()
            .filter(|(_, v)| v.seq <= max_seq)
            .map(|(&k, v)| (k, v.clone()))
            .collect();
        let col_patches = self
            .col_patches
            .iter()
            .filter(|(_, v)| v.seq <= max_seq)
            .map(|(&k, v)| (k, v.clone()))
            .collect();
        let merges_override = self
            .merges_override
            .as_ref()
            .filter(|(seq, _)| *seq <= max_seq)
            .cloned();
        Self {
            entries,
            row_patches,
            col_patches,
            merges_override,
        }
    }

    /// **P0 Concurrent Save Fix**: Retires ONLY mutations that were actually included in the
    /// saved snapshot (`seq <= saved_seq`). Any newer edit (on another cell OR on the same cell!)
    /// is preserved, and `self.is_empty()` remains `false` so the sheet stays Dirty!
    pub fn commit_saved_up_to(&mut self, saved_seq: u64) {
        self.entries.retain(|_, v| v.seq > saved_seq);
        self.row_patches.retain(|_, v| v.seq > saved_seq);
        self.col_patches.retain(|_, v| v.seq > saved_seq);
        if self.merges_override.as_ref().is_some_and(|(seq, _)| *seq <= saved_seq) {
            self.merges_override = None;
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.row_patches.clear();
        self.col_patches.clear();
        self.merges_override = None;
    }
}

/// A single reversible edit entry for revision-safe Undo/Redo.
#[derive(Clone, Debug)]
pub struct UndoStep {
    pub sheet_index: usize,
    pub row: u32,
    pub col: u32,
    pub before: Option<StreamedCell>,
    pub after_patch: CellPatch,
}

/// Bounded per-workbook Undo/Redo stack.
#[derive(Clone, Debug, Default)]
pub struct UndoRedoStack {
    undo: Vec<UndoStep>,
    redo: Vec<UndoStep>,
}

impl UndoRedoStack {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record(&mut self, step: UndoStep) {
        self.undo.push(step);
        self.redo.clear();
    }

    pub fn pop_undo(&mut self) -> Option<UndoStep> {
        let step = self.undo.pop()?;
        self.redo.push(step.clone());
        Some(step)
    }

    pub fn pop_redo(&mut self) -> Option<UndoStep> {
        let step = self.redo.pop()?;
        self.undo.push(step.clone());
        Some(step)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}
