// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! `gear-calc` 1.0 — Independent Native Excel-Compatible Calculation Engine for GearOffice.
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO direct or transitive `ibis-*` dependencies.
//! Dependency chain: `gear-calc -> gear-core`.

pub mod ast;
pub mod auditing;
pub mod coercion;
pub mod dependency;
pub mod error;
pub mod evaluator;
pub mod functions_2_0;
pub mod lexer;
pub mod openformula;
pub mod parser;
pub mod session;
pub mod translate;
pub mod value;

pub use ast::{BinaryOp, CellRef, Expr, RangeRef, UnaryOp, parse_cell_ref};
pub use auditing::{FormulaAuditReport, audit_formula_cell, check_spill_collision};
pub use coercion::{
    coerce_scalar_bool, coerce_scalar_number, coerce_to_string, compare_excel, matches_criteria,
    wildcard_match,
};
pub use dependency::{CellAddr, DependencyGraph, RangeDep};
pub use error::CalcError;
pub use evaluator::{EvalDataSource, FunctionMeta, FunctionRegistry, GearCalcEngine};
pub use functions_2_0::{
    DateSystem, EXCEL_1900_TO_1904_OFFSET, SpillGrid, convert_date_serial, fn_filter_grid,
    fn_fv, fn_irr, fn_kth_extreme, fn_median, fn_npv, fn_percentile_inc, fn_pmt, fn_pv,
    fn_sequence, fn_sln, fn_sort_grid, fn_stdev_p, fn_stdev_s, fn_textsplit, fn_unique_rows,
    fn_var_p, fn_var_s, fn_xlookup, fn_xmatch,
};
pub use lexer::{Token, tokenize};
pub use openformula::openformula_to_excel_formula;
pub use parser::parse_formula;
pub use session::{CacheEntryState, CalcMode, CalculationSession, RecalcReport};
pub use translate::shift_formula_references;
pub use value::CalcValue;
