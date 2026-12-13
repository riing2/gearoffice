// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Structured Tables, Conditional Formatting & Native Chart Descriptors (`gear-spreadsheet` 3.1, §7).

use crate::cell::CellValue;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructuredTableSpec {
    pub name: String,
    pub sheet_index: usize,
    pub range: (u32, u32, u32, u32), // (r0, c0, r1, c1)
    pub column_headers: Vec<String>,
    pub has_header_row: bool,
    pub has_totals_row: bool,
    pub autofilter_enabled: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ConditionalFormatRule {
    GreaterThan { threshold: f64, fill_rgb: u32 },
    LessThan { threshold: f64, fill_rgb: u32 },
    Between { min: f64, max: f64, fill_rgb: u32 },
    ContainsText { needle: String, fill_rgb: u32 },
}

impl ConditionalFormatRule {
    /// Evaluates whether a typed cell matches this conditional formatting rule, returning its RGB highlight.
    pub fn evaluate(&self, value: &CellValue, raw_text: &str) -> Option<u32> {
        let num = match value {
            CellValue::Number { value, .. } => Some(*value),
            CellValue::DateSerial { serial, .. } => Some(*serial),
            _ => raw_text.trim().parse::<f64>().ok(),
        };
        match self {
            Self::GreaterThan {
                threshold,
                fill_rgb,
            } => num.filter(|&v| v > *threshold).map(|_| *fill_rgb),
            Self::LessThan {
                threshold,
                fill_rgb,
            } => num.filter(|&v| v < *threshold).map(|_| *fill_rgb),
            Self::Between { min, max, fill_rgb } => {
                num.filter(|&v| v >= *min && v <= *max).map(|_| *fill_rgb)
            }
            Self::ContainsText { needle, fill_rgb } => raw_text
                .to_lowercase()
                .contains(&needle.to_lowercase())
                .then_some(*fill_rgb),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeChartKind {
    Bar,
    Column,
    Line,
    Pie,
    Scatter,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeChartSpec {
    pub title: String,
    pub kind: NativeChartKind,
    pub sheet_index: usize,
    pub category_range: (u32, u32, u32, u32),
    pub value_ranges: Vec<(u32, u32, u32, u32)>,
}
