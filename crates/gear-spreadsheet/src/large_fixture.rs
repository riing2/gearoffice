// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Synthetic Large-Sheet Regression Fixture Specification (`gear-spreadsheet` 3.0, §8).
//!
//! Mirrors the exact technical profile of the 45,917-row / 464,700-cell Sheet 3 workload
//! using 100% synthetic placeholder data (ZERO real resident or personal data!).

use std::sync::Arc;

use crate::cell::{CellValue, StreamedCell};
use crate::storage::IndexedCellStore;

pub const SHEET3_SYNTHETIC_ROWS: u32 = 45_917;
pub const SHEET3_SYNTHETIC_COLS: u32 = 10;

/// Populates a sparse [`IndexedCellStore`] with `row_count` synthetic rows x `col_count` columns
/// containing leading-zero IDs, Vietnamese Unicode labels, dates, and numeric values.
pub fn build_synthetic_large_sheet_store(row_count: u32, col_count: u32) -> IndexedCellStore {
    let mut store = IndexedCellStore::new();
    for r in 0..row_count {
        for c in 0..col_count {
            let (raw, typed) = match c {
                0 => {
                    // Leading-zero identifier (MUST remain text, never stripped to integer!)
                    let id = format!("{:012}", r + 1);
                    (id.clone(), CellValue::Text(Arc::from(id.as_str())))
                }
                1 => {
                    let lbl = format!("Bản ghi mẫu số {}", r + 1);
                    (lbl.clone(), CellValue::Text(Arc::from(lbl.as_str())))
                }
                2 => {
                    let v = ((r % 100) + 1) as f64 * 1000.0;
                    (v.to_string(), CellValue::Number { value: v, is_date: false })
                }
                _ => {
                    let v = (r.wrapping_add(c)) as f64;
                    (v.to_string(), CellValue::Number { value: v, is_date: false })
                }
            };
            store.push_streamed_cell(StreamedCell {
                row: r,
                col: c,
                style_idx: 0,
                raw_value: raw,
                typed,
                formula: None,
            });
        }
    }
    store.finalize();
    store
}
