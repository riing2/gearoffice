// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Exact typed cell data model for `gear-spreadsheet`.
//!
//! Preserves leading zeros (CCCD, BHYT, phone numbers, document codes), Vietnamese Unicode,
//! exact decimal representations, Excel 1900/1904 date semantics, formula vs cached value
//! distinction, shared string references, inline strings, rich text, booleans, and errors.

use std::sync::Arc;

/// Standard Excel formula/cell error values (ECMA-376 §18.17.2.4).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum CellError {
    Null,
    Div0,
    Value,
    Ref,
    Name,
    Num,
    Na,
    GettingData,
    Spill,
    Calc,
    Other(Arc<str>),
}

impl CellError {
    pub fn from_code(code: &str) -> Self {
        match code {
            "#NULL!" => Self::Null,
            "#DIV/0!" => Self::Div0,
            "#VALUE!" => Self::Value,
            "#REF!" => Self::Ref,
            "#NAME?" => Self::Name,
            "#NUM!" => Self::Num,
            "#N/A" => Self::Na,
            "#GETTING_DATA" => Self::GettingData,
            "#SPILL!" => Self::Spill,
            "#CALC!" => Self::Calc,
            other => Self::Other(Arc::from(other)),
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Null => "#NULL!",
            Self::Div0 => "#DIV/0!",
            Self::Value => "#VALUE!",
            Self::Ref => "#REF!",
            Self::Name => "#NAME?",
            Self::Num => "#NUM!",
            Self::Na => "#N/A",
            Self::GettingData => "#GETTING_DATA",
            Self::Spill => "#SPILL!",
            Self::Calc => "#CALC!",
            Self::Other(s) => s.as_ref(),
        }
    }
}

/// Exact Excel cell value taxonomy.
#[derive(Clone, Debug, PartialEq)]
pub enum CellValue {
    /// Truly empty cell (no value).
    Blank,
    /// Explicit empty string `""` (distinct from Blank).
    EmptyString,
    /// Inline or literal text (NEVER coerced to number; preserves leading zeros like `"001234567890"`).
    Text(Arc<str>),
    /// Reference into `sharedStrings.xml` (resolved via shared string table).
    SharedString { index: u32, resolved: Arc<str> },
    /// Rich-text inline string (plain projection preserved alongside raw metadata).
    RichText(Arc<str>),
    /// IEEE-754 numeric value with optional exact raw decimal string for lossless round-trip.
    Number { value: f64, raw: Option<Arc<str>> },
    /// Excel boolean (`TRUE` / `FALSE`).
    Boolean(bool),
    /// Excel error (`#REF!`, `#DIV/0!`, `#N/A`, etc.).
    Error(CellError),
    /// Formula cell with explicit cached value & staleness flag.
    Formula {
        expr: Arc<str>,
        cached: Box<CellValue>,
        cache_stale: bool,
        is_shared: bool,
    },
    /// Excel date serial number paired with workbook date system (`1900` vs `1904`).
    DateSerial { serial: f64, is_1904: bool },
}

impl CellValue {
    pub fn is_blank(&self) -> bool {
        matches!(self, Self::Blank)
    }

    pub fn is_string_like(&self) -> bool {
        matches!(
            self,
            Self::EmptyString | Self::Text(_) | Self::SharedString { .. } | Self::RichText(_)
        )
    }

    pub fn display_text(&self) -> String {
        match self {
            Self::Blank | Self::EmptyString => String::new(),
            Self::Text(s) | Self::RichText(s) => s.to_string(),
            Self::SharedString { resolved, .. } => resolved.to_string(),
            Self::Number { value, raw } => {
                if let Some(r) = raw {
                    r.to_string()
                } else {
                    value.to_string()
                }
            }
            Self::Boolean(b) => if *b { "TRUE" } else { "FALSE" }.to_string(),
            Self::Error(e) => e.as_str().to_string(),
            Self::Formula { cached, .. } => cached.display_text(),
            Self::DateSerial { serial, .. } => serial.to_string(),
        }
    }

    pub fn formula_expr(&self) -> Option<&str> {
        match self {
            Self::Formula { expr, .. } => Some(expr.as_ref()),
            _ => None,
        }
    }
}

/// Compact sparse cell representation produced by the streaming row parser.
///
/// Retains backward-compatible fields (`raw_value`, `is_string`, `formula`, `style_idx`)
/// while carrying the exact [`CellValue`] so leading zeros, booleans, errors, and formulas
/// are never conflated.
#[derive(Clone, Debug, PartialEq)]
pub struct StreamedCell {
    pub row: u32,
    pub col: u32,
    pub raw_value: String,
    pub is_string: bool,
    pub formula: Option<String>,
    pub style_idx: u32,
    pub typed: CellValue,
}

impl StreamedCell {
    pub fn from_typed(row: u32, col: u32, style_idx: u32, typed: CellValue) -> Self {
        let formula = typed.formula_expr().map(str::to_string);
        let (raw_value, is_string) = match &typed {
            CellValue::Blank => (String::new(), false),
            CellValue::EmptyString => (String::new(), true),
            CellValue::Text(s) | CellValue::RichText(s) => (s.to_string(), true),
            CellValue::SharedString { resolved, .. } => (resolved.to_string(), true),
            CellValue::Number { value, raw } => (
                raw.as_ref()
                    .map(|r| r.to_string())
                    .unwrap_or_else(|| value.to_string()),
                false,
            ),
            CellValue::Boolean(b) => (if *b { "1" } else { "0" }.to_string(), false),
            CellValue::Error(e) => (e.as_str().to_string(), false),
            CellValue::DateSerial { serial, .. } => (serial.to_string(), false),
            CellValue::Formula { cached, .. } => {
                let s = cached.display_text();
                let is_s = cached.is_string_like();
                (s, is_s)
            }
        };
        Self {
            row,
            col,
            raw_value,
            is_string,
            formula,
            style_idx,
            typed,
        }
    }
}
