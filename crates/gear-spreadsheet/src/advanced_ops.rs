// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearSpreadsheet 3.0 Native Editing Operations: Fill Handle, Sort, AutoFilter,
//! Find & Replace, Named Ranges, and Data Validation (§4, §6).
//!
//! Operates strictly on sparse populated cells — NEVER allocates 1,048,576 x 16,384 grids
//! and NEVER infers deletion from cells outside the active viewport!

use std::collections::{HashMap, HashSet};

use crate::cell::{CellValue, StreamedCell};
use crate::changeset::{CellPatch, CellPatchValue};

/// Generates Fill Handle patches from a source range `(src_r0..=src_r1, src_c0..=src_c1)` into
/// destination `(dst_r0..=dst_r1, dst_c0..=dst_c1)`, detecting linear numeric series (e.g. `1, 2 -> 3, 4`)
/// and copying text/leading-zero strings verbatim!
pub fn compute_fill_handle_patches(
    source_cells: &[StreamedCell],
    src_r0: u32,
    src_r1: u32,
    src_c0: u32,
    src_c1: u32,
    dst_r0: u32,
    dst_r1: u32,
    dst_c0: u32,
    dst_c1: u32,
) -> Vec<CellPatch> {
    let mut src_map: HashMap<(u32, u32), &StreamedCell> = HashMap::new();
    for c in source_cells {
        src_map.insert((c.row, c.col), c);
    }
    let src_rows = src_r1.saturating_sub(src_r0).saturating_add(1).max(1);
    let src_cols = src_c1.saturating_sub(src_c0).saturating_add(1).max(1);

    let mut patches = Vec::new();
    for r in dst_r0..=dst_r1 {
        for c in dst_c0..=dst_c1 {
            if r >= src_r0 && r <= src_r1 && c >= src_c0 && c <= src_c1 {
                continue;
            }
            // Linear numeric series detection when filling vertically with >= 2 numeric source rows!
            if src_rows >= 2 && c >= src_c0 && c <= src_c1 && r > src_r1 {
                if let (
                    Some(CellValue::Number { value: v0, .. }),
                    Some(CellValue::Number { value: v1, .. }),
                ) = (
                    src_map.get(&(src_r0, c)).map(|x| &x.typed),
                    src_map.get(&(src_r0 + 1, c)).map(|x| &x.typed),
                ) {
                    let step = v1 - v0;
                    let steps = (r - src_r0) as f64;
                    let val = v0 + step * steps;
                    let style = src_map.get(&(src_r1, c)).map(|x| x.style_idx);
                    patches.push(CellPatch {
                        row: r,
                        col: c,
                        value: CellPatchValue::Numeric(val.to_string()),
                        style_override: style,
                    });
                    continue;
                }
            }

            // Tile-repeat source pattern (preserving exact text & leading zeros!).
            let sr = src_r0 + (r.wrapping_sub(src_r0) % src_rows);
            let sc = src_c0 + (c.wrapping_sub(src_c0) % src_cols);
            if let Some(orig) = src_map.get(&(sr, sc)) {
                let patch_val = match &orig.typed {
                    CellValue::Blank => CellPatchValue::Clear,
                    CellValue::Number { value, .. } => CellPatchValue::Numeric(value.to_string()),
                    CellValue::DateSerial { serial, .. } => {
                        CellPatchValue::Numeric(serial.to_string())
                    }
                    CellValue::Boolean(b) => CellPatchValue::Boolean(*b),
                    CellValue::Error(e) => CellPatchValue::Error(e.as_str().to_string()),
                    CellValue::EmptyString => CellPatchValue::InlineString(String::new()),
                    CellValue::Text(s) | CellValue::RichText(s) => {
                        CellPatchValue::InlineString(s.to_string())
                    }
                    CellValue::SharedString { resolved, .. } => {
                        CellPatchValue::InlineString(resolved.to_string())
                    }
                    CellValue::Formula { .. } => {
                        if let Some(ref f) = orig.formula {
                            CellPatchValue::Formula {
                                formula: f.clone(),
                                cached_value: Some(orig.raw_value.clone()),
                                cached_is_string: orig.is_string,
                            }
                        } else {
                            CellPatchValue::InlineString(orig.raw_value.clone())
                        }
                    }
                };
                patches.push(CellPatch {
                    row: r,
                    col: c,
                    value: patch_val,
                    style_override: Some(orig.style_idx),
                });
            }
        }
    }
    patches
}

/// AutoFilter predicate evaluated against a single column's display values.
#[derive(Clone, Debug)]
pub enum FilterPredicate {
    AllowedValues(HashSet<String>),
    ContainsText(String),
    NumberGreaterThan(f64),
    NumberLessThan(f64),
    NonEmpty,
}

/// Returns the set of row indices inside `r0..=r1` that should be HIDDEN by `predicate` on `col`.
pub fn evaluate_autofilter_hidden_rows(
    cells: &[StreamedCell],
    r0: u32,
    r1: u32,
    col: u32,
    predicate: &FilterPredicate,
) -> HashSet<u32> {
    let mut col_vals: HashMap<u32, &StreamedCell> = HashMap::new();
    for c in cells {
        if c.col == col && c.row >= r0 && c.row <= r1 {
            col_vals.insert(c.row, c);
        }
    }
    let mut hidden = HashSet::new();
    for r in r0..=r1 {
        let cell = col_vals.get(&r).copied();
        let text = cell.map(|c| c.raw_value.as_str()).unwrap_or("");
        let keep = match predicate {
            FilterPredicate::AllowedValues(set) => set.contains(text),
            FilterPredicate::ContainsText(q) => {
                text.to_lowercase().contains(&q.to_lowercase())
            }
            FilterPredicate::NumberGreaterThan(thresh) => cell.is_some_and(|c| match c.typed {
                CellValue::Number { value, .. } => value > *thresh,
                _ => false,
            }),
            FilterPredicate::NumberLessThan(thresh) => cell.is_some_and(|c| match c.typed {
                CellValue::Number { value, .. } => value < *thresh,
                _ => false,
            }),
            FilterPredicate::NonEmpty => !text.is_empty(),
        };
        if !keep {
            hidden.insert(r);
        }
    }
    hidden
}

/// Sparse Find across populated cells (returns matching `(row, col)` coordinates).
pub fn find_matching_cells(
    cells: &[StreamedCell],
    needle: &str,
    case_sensitive: bool,
) -> Vec<(u32, u32)> {
    if needle.is_empty() {
        return Vec::new();
    }
    let q = if case_sensitive {
        needle.to_string()
    } else {
        needle.to_lowercase()
    };
    let mut hits = Vec::new();
    for c in cells {
        let matched = if case_sensitive {
            c.raw_value.contains(&q)
        } else {
            c.raw_value.to_lowercase().contains(&q)
        };
        if matched {
            hits.push((c.row, c.col));
        }
    }
    hits
}

/// Workbook & sheet-scoped Named Range registry (§4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedRangeDef {
    pub name: String,
    /// `None` = workbook-global scope; `Some(idx)` = local worksheet scope.
    pub sheet_scope: Option<usize>,
    pub refers_to: String,
}

#[derive(Clone, Debug, Default)]
pub struct NamedRangeRegistry {
    entries: Vec<NamedRangeDef>,
}

impl NamedRangeRegistry {
    pub fn define(&mut self, def: NamedRangeDef) {
        self.entries.retain(|e| {
            !(e.name.eq_ignore_ascii_case(&def.name) && e.sheet_scope == def.sheet_scope)
        });
        self.entries.push(def);
    }

    /// Resolves `name` preferring active sheet scope first, then workbook-global scope.
    pub fn resolve(&self, name: &str, active_sheet: usize) -> Option<&NamedRangeDef> {
        self.entries
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(name) && e.sheet_scope == Some(active_sheet))
            .or_else(|| {
                self.entries
                    .iter()
                    .find(|e| e.name.eq_ignore_ascii_case(name) && e.sheet_scope.is_none())
            })
    }

    pub fn remove(&mut self, name: &str, sheet_scope: Option<usize>) -> bool {
        let before = self.entries.len();
        self.entries
            .retain(|e| !(e.name.eq_ignore_ascii_case(name) && e.sheet_scope == sheet_scope));
        self.entries.len() < before
    }
}

/// Cell Data Validation rule (§6).
#[derive(Clone, Debug, PartialEq)]
pub enum DataValidationRule {
    WholeNumberBetween { min: i64, max: i64 },
    DecimalBetween { min: f64, max: f64 },
    ListValues(Vec<String>),
    TextLengthMax(usize),
}

impl DataValidationRule {
    pub fn validate(&self, raw: &str) -> Result<(), String> {
        match self {
            Self::WholeNumberBetween { min, max } => {
                let v = raw
                    .trim()
                    .parse::<i64>()
                    .map_err(|_| format!("Value must be a whole number between {min} and {max}"))?;
                if v < *min || v > *max {
                    return Err(format!("Value {v} is outside allowed range [{min}, {max}]"));
                }
                Ok(())
            }
            Self::DecimalBetween { min, max } => {
                let v = raw
                    .trim()
                    .parse::<f64>()
                    .map_err(|_| format!("Value must be a number between {min} and {max}"))?;
                if !v.is_finite() || v < *min || v > *max {
                    return Err(format!("Value {v} is outside allowed range [{min}, {max}]"));
                }
                Ok(())
            }
            Self::ListValues(allowed) => {
                if allowed.iter().any(|a| a == raw) {
                    Ok(())
                } else {
                    Err(format!("Value '{raw}' is not in the allowed list"))
                }
            }
            Self::TextLengthMax(max_len) => {
                let len = raw.chars().count();
                if len <= *max_len {
                    Ok(())
                } else {
                    Err(format!("Text length {len} exceeds maximum {max_len}"))
                }
            }
        }
    }
}
