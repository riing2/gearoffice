// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Neutral Calculation Provider boundary (`gear-spreadsheet`).
//!
//! ZERO `ibis-calc` dependencies: any calculation engine (future `gear-calc` or an external
//! adapter for `ibis-calc`) implements [`CalcProvider`] outside `gear-spreadsheet`.
//!
//! Enforces strict unloaded-dependency semantics:
//! - NEVER treats an unloaded referenced worksheet as blank or returns fake `0`.
//! - Explicitly reports [`DependencyReadiness::PendingDependency`] so callers request
//!   materialization before computing.

use crate::cell::{CellError, CellValue};

/// Readiness of a referenced cell or worksheet for formula evaluation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DependencyReadiness {
    Ready,
    PendingDependency { sheet_index: usize },
    InvalidReference,
}

/// Evaluation outcome returned by a [`CalcProvider`].
#[derive(Clone, Debug, PartialEq)]
pub enum CalcOutcome {
    Value(CellValue),
    PendingDependencies(Vec<usize>),
    Error(CellError),
}

/// Read-only cell/range lookup interface exposed by [`crate::GearWorkbook`] to any calculation engine.
pub trait CalcDataSource {
    fn sheet_count(&self) -> usize;
    fn sheet_index_by_name(&self, name: &str) -> Option<usize>;
    fn is_sheet_ready(&self, sheet_index: usize) -> bool;
    fn lookup_cell(
        &self,
        sheet_index: usize,
        row: u32,
        col: u32,
    ) -> Result<CellValue, DependencyReadiness>;
    fn lookup_range(
        &self,
        sheet_index: usize,
        r0: u32,
        c0: u32,
        r1: u32,
        c1: u32,
    ) -> Result<Vec<(u32, u32, CellValue)>, DependencyReadiness>;
}

/// Neutral calculation engine trait implemented outside `gear-spreadsheet`.
pub trait CalcProvider: Send + Sync {
    fn evaluate_formula(
        &self,
        source: &dyn CalcDataSource,
        sheet_index: usize,
        row: u32,
        col: u32,
        formula: &str,
    ) -> CalcOutcome;
}
