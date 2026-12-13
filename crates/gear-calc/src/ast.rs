// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Typed Formula AST & Cell/Range Reference types for `gear-calc`.

use crate::error::CalcError;

/// A single A1 cell coordinate (0-based row & col) with optional sheet name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CellRef {
    pub sheet: Option<String>,
    pub row: u32,
    pub col: u32,
    pub abs_row: bool,
    pub abs_col: bool,
}

/// Rectangular range reference (e.g. `A1:C10`, `A:A`, `1:10`, `'Sheet2'!$A$1:$B$5`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RangeRef {
    pub sheet: Option<String>,
    pub r0: u32,
    pub c0: u32,
    pub r1: u32,
    pub c1: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOp {
    Plus,
    Minus,
    Percent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Concat,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Number(f64),
    String(String),
    Boolean(bool),
    Error(CalcError),
    Cell(CellRef),
    Range(RangeRef),
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Call {
        name: String,
        args: Vec<Expr>,
    },
}

/// Parses an A1 reference like `$B$12` or `AA5` into `(row0, col0, abs_row, abs_col)`.
pub fn parse_cell_ref(token: &str, sheet: Option<String>) -> Option<CellRef> {
    let bytes = token.as_bytes();
    let mut i = 0usize;
    let abs_col = if i < bytes.len() && bytes[i] == b'$' {
        i += 1;
        true
    } else {
        false
    };
    let col_start = i;
    let mut col = 0u32;
    while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
        col = col.checked_mul(26)?.checked_add((bytes[i].to_ascii_uppercase() - b'A') as u32 + 1)?;
        i += 1;
    }
    if i == col_start || col == 0 || col > 16_384 {
        return None;
    }
    let abs_row = if i < bytes.len() && bytes[i] == b'$' {
        i += 1;
        true
    } else {
        false
    };
    let row_start = i;
    let mut row = 0u32;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        row = row.checked_mul(10)?.checked_add((bytes[i] - b'0') as u32)?;
        i += 1;
    }
    if i == row_start || i != bytes.len() || row == 0 || row > 1_048_576 {
        return None;
    }
    Some(CellRef {
        sheet,
        row: row - 1,
        col: col - 1,
        abs_row,
        abs_col,
    })
}

/// Parses a pure column token (`A`, `$C`) into 0-based column index (for `A:A` whole-column ranges).
pub fn parse_col_only(token: &str) -> Option<u32> {
    let s = token.strip_prefix('$').unwrap_or(token);
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let mut col = 0u32;
    for b in s.bytes() {
        col = col.checked_mul(26)?.checked_add((b.to_ascii_uppercase() - b'A') as u32 + 1)?;
    }
    (1..=16_384).contains(&col).then(|| col - 1)
}
