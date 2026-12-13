// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Independent PivotTable Model, Aggregation & Calculation Engine (`gear-spreadsheet` 3.1, §8).

use std::collections::BTreeMap;

use crate::cell::CellValue;
use crate::storage::IndexedCellStore;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PivotAggregation {
    Sum,
    Count,
    Average,
    Min,
    Max,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PivotTableSpec {
    pub name: String,
    pub source_sheet_index: usize,
    pub source_range: (u32, u32, u32, u32), // (r0, c0, r1, c1)
    pub row_field_col: u32,
    pub value_field_col: u32,
    pub aggregation: PivotAggregation,
    /// Original OOXML pivotTable part path preserved when untouched.
    pub source_xml_part: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PivotResultRow {
    pub group_key: String,
    pub aggregated_value: f64,
    pub record_count: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PivotResultGrid {
    pub name: String,
    pub rows: Vec<PivotResultRow>,
    pub grand_total: f64,
}

/// Computes a grouped PivotTable aggregation directly over a sparse `IndexedCellStore` (§8).
pub fn compute_pivot_table(
    store: &IndexedCellStore,
    spec: &PivotTableSpec,
) -> PivotResultGrid {
    let (r0, _, r1, _) = spec.source_range;
    let mut groups: BTreeMap<String, Vec<f64>> = BTreeMap::new();

    // Skip header row (`r0`), iterate populated data rows `r0+1..=r1`.
    for r in (r0 + 1)..=r1 {
        let key = store
            .get_cell(r, spec.row_field_col)
            .map(|c| c.raw_value)
            .unwrap_or_else(|| "(Blank)".to_string());
        let val = store.get_cell(r, spec.value_field_col).and_then(|c| match c.typed {
            CellValue::Number { value, .. } => Some(value),
            CellValue::DateSerial { serial, .. } => Some(serial),
            _ => c.raw_value.trim().parse::<f64>().ok(),
        });
        let entry = groups.entry(key).or_default();
        if let Some(v) = val {
            entry.push(v);
        } else if spec.aggregation == PivotAggregation::Count {
            entry.push(1.0);
        }
    }

    let mut rows = Vec::with_capacity(groups.len());
    let mut grand_sum = 0.0f64;
    let mut grand_count = 0usize;

    for (key, vals) in groups {
        let cnt = vals.len();
        grand_count += cnt;
        let agg = match spec.aggregation {
            PivotAggregation::Sum => vals.iter().sum(),
            PivotAggregation::Count => cnt as f64,
            PivotAggregation::Average => {
                if cnt == 0 {
                    0.0
                } else {
                    vals.iter().sum::<f64>() / cnt as f64
                }
            }
            PivotAggregation::Min => vals.iter().copied().fold(f64::INFINITY, f64::min),
            PivotAggregation::Max => vals.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        };
        grand_sum += vals.iter().sum::<f64>();
        rows.push(PivotResultRow {
            group_key: key,
            aggregated_value: if agg.is_finite() { agg } else { 0.0 },
            record_count: cnt,
        });
    }

    let grand_total = match spec.aggregation {
        PivotAggregation::Count => grand_count as f64,
        PivotAggregation::Average => {
            if grand_count == 0 {
                0.0
            } else {
                grand_sum / grand_count as f64
            }
        }
        _ => grand_sum,
    };

    PivotResultGrid {
        name: spec.name.clone(),
        rows,
        grand_total,
    }
}
