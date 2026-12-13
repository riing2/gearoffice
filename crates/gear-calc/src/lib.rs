// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! `gear-calc` 1.0 — Independent Native Excel-Compatible Calculation Engine for GearOffice.
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO direct or transitive `ibis-*` dependencies.
//! Dependency chain: `gear-calc -> gear-core`.

pub mod ast;
pub mod coercion;
pub mod dependency;
pub mod error;
pub mod evaluator;
pub mod lexer;
pub mod parser;
pub mod session;
pub mod translate;
pub mod value;

pub use ast::{BinaryOp, CellRef, Expr, RangeRef, UnaryOp, parse_cell_ref};
pub use coercion::{
    coerce_scalar_bool, coerce_scalar_number, coerce_to_string, compare_excel, matches_criteria,
    wildcard_match,
};
pub use dependency::{CellAddr, DependencyGraph, RangeDep};
pub use error::CalcError;
pub use evaluator::{EvalDataSource, FunctionMeta, FunctionRegistry, GearCalcEngine};
pub use lexer::{Token, tokenize};
pub use parser::parse_formula;
pub use session::{CacheEntryState, CalcMode, CalculationSession, RecalcReport};
pub use translate::shift_formula_references;
pub use value::CalcValue;
