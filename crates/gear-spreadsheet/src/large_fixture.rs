// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Synthetic Large-Sheet Regression Fixture Specification (`gear-spreadsheet` 3.1, §13).
//!
//! Mirrors the exact technical profile of the 45,917-row / 464,700-cell Sheet 3 workload
//! using 100% synthetic placeholder data (ZERO real resident or personal data!).

use std::sync::Arc;

use crate::cell::{CellValue, StreamedCell};
use crate::storage::{IndexedCellStore, RowChunk};

pub const SHEET3_SYNTHETIC_ROWS: u32 = 45_917;
pub const SHEET3_SYNTHETIC_COLS: u32 = 10;

/// Populates a sparse [`IndexedCellStore`] with `row_count` synthetic rows x `col_count` columns
/// containing leading-zero IDs, Vietnamese Unicode labels, dates, and numeric values, grouped
/// into bounded 512-row chunks for O(log C + log K) lookup.
pub fn build_synthetic_large_sheet_store(row_count: u32, col_count: u32) -> IndexedCellStore {
    let mut store = IndexedCellStore::new();
    const CHUNK_ROWS: u32 = 512;
    let mut start_row = 0u32;
    while start_row < row_count {
        let end_row = (start_row + CHUNK_ROWS).min(row_count);
        let mut cells = Vec::with_capacity(((end_row - start_row) * col_count) as usize);
        for r in start_row..end_row {
            for c in 0..col_count {
                let (raw, typed, is_string) = match c {
                    0 => {
                        // Leading-zero identifier (MUST remain text, never stripped to integer!)
                        let id = format!("{:012}", r + 1);
                        (id.clone(), CellValue::Text(Arc::from(id.as_str())), true)
                    }
                    1 => {
                        let lbl = format!("Bản ghi mẫu số {}", r + 1);
                        (lbl.clone(), CellValue::Text(Arc::from(lbl.as_str())), true)
                    }
                    2 => {
                        let v = ((r % 100) + 1) as f64 * 1000.0;
                        let s = v.to_string();
                        (
                            s.clone(),
                            CellValue::Number {
                                value: v,
                                raw: Some(Arc::from(s.as_str())),
                            },
                            false,
                        )
                    }
                    _ => {
                        let v = (r.wrapping_add(c)) as f64;
                        let s = v.to_string();
                        (
                            s.clone(),
                            CellValue::Number {
                                value: v,
                                raw: Some(Arc::from(s.as_str())),
                            },
                            false,
                        )
                    }
                };
                cells.push(StreamedCell {
                    row: r,
                    col: c,
                    style_idx: 0,
                    is_string,
                    raw_value: raw,
                    typed,
                    formula: None,
                });
            }
        }
        store.push_source_chunk(RowChunk {
            first_row: start_row,
            last_row: end_row.saturating_sub(1),
            row_count: (end_row - start_row) as usize,
            cells,
        });
        start_row = end_row;
    }
    store
}
