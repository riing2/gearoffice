// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! GearTest — Core Foundation Spreadsheet Scale, Sparse Storage & Incremental Dependency Verification.
//!
//! Validates:
//! - Sparse storage & calculation across 100,000 rows (`SUM`, `AVERAGE`, `COUNTIF`, `SUMIF`, cross-sheet deps)
//! - True incremental dependency-graph recalculation (only affected dependents recompute on single-cell edit)
//! - Formulas remain intact (never flattened to static values)

use std::collections::BTreeMap;
use std::time::Instant;

use ibis_calc::eval::Book;
use ibis_calc::recalc::recalculate;
use ibis_calc::CellValue;

struct SparseBook {
    sheets: Vec<String>,
    values: BTreeMap<(usize, u32, u32), CellValue>,
    formulas: BTreeMap<(usize, u32, u32), String>,
    row_limit: u32,
}

impl SparseBook {
    fn new(row_limit: u32) -> Self {
        Self {
            sheets: vec!["Data".to_string(), "Summary".to_string()],
            values: BTreeMap::new(),
            formulas: BTreeMap::new(),
            row_limit,
        }
    }

    fn set_num(&mut self, sheet: usize, row: u32, col: u32, v: f64) {
        self.values.insert((sheet, row, col), CellValue::Number(v));
    }

    fn set_str(&mut self, sheet: usize, row: u32, col: u32, s: &str) {
        self.values.insert((sheet, row, col), CellValue::Text(s.to_string()));
    }

    fn set_formula(&mut self, sheet: usize, row: u32, col: u32, f: &str) {
        self.formulas.insert((sheet, row, col), f.to_string());
    }

    fn apply_recalc(&mut self, changed: &[(usize, u32, u32)]) -> usize {
        let all_formulas: Vec<(usize, u32, u32)> = self.formulas.keys().copied().collect();
        let results = recalculate(self, changed, &all_formulas);
        let count = results.len();
        for r in results {
            self.values.insert(r.cell, r.value);
        }
        count
    }

    fn get_num(&self, sheet: usize, row: u32, col: u32) -> f64 {
        match self.values.get(&(sheet, row, col)) {
            Some(CellValue::Number(n)) => *n,
            other => panic!("expected Number at ({sheet},{row},{col}), got {other:?}"),
        }
    }
}

impl Book for SparseBook {
    fn sheet_count(&self) -> usize {
        self.sheets.len()
    }
    fn sheet_name(&self, sheet: usize) -> &str {
        &self.sheets[sheet]
    }
    fn value(&self, sheet: usize, row: u32, column: u32) -> CellValue {
        self.values.get(&(sheet, row, column)).cloned().unwrap_or(CellValue::Empty)
    }
    fn formula(&self, sheet: usize, row: u32, column: u32) -> Option<&str> {
        self.formulas.get(&(sheet, row, column)).map(String::as_str)
    }
    fn for_each_cell(&self, sheet: usize, area: (u32, u32, u32, u32), f: &mut dyn FnMut(u32, u32, &CellValue)) {
        for (&(s, r, c), v) in self.values.range((sheet, area.0, area.1)..=(sheet, area.2, area.3)) {
            if s == sheet && r >= area.0 && r <= area.2 && c >= area.1 && c <= area.3 {
                f(r, c, v);
            }
        }
    }
    fn extent(&self, sheet: usize) -> (u32, u32) {
        if sheet == 0 { (self.row_limit, 4) } else { (16, 4) }
    }
    fn defined_name(&self, _name: &str, _sheet: Option<usize>) -> Option<String> {
        None
    }
    fn date1904(&self) -> bool {
        false
    }
    fn iterate(&self) -> bool {
        false
    }
    fn max_iterations(&self) -> u32 {
        100
    }
    fn max_change(&self) -> f64 {
        0.001
    }
    fn now(&self) -> Option<f64> {
        Some(46023.5)
    }
    fn dynamic(&self, _sheet: usize, _row: u32, _column: u32) -> bool {
        true
    }
}

#[test]
fn sparse_100k_row_workbook_calculates_accurately_and_recalculates_incrementally() {
    let rows: u32 = 100_000;
    let mut book = SparseBook::new(rows);
    let mut expected_sum = 0.0f64;
    let mut expected_north_sum = 0.0f64;
    let mut expected_north_count = 0.0f64;

    // Populate 100,000 rows in sparse storage (Col A = Region, Col B = Amount).
    // Empty cells/columns consume zero allocations.
    for r in 0..rows {
        let region = if r % 4 == 0 { "North" } else { "South" };
        let val = ((r % 100) + 1) as f64;
        book.set_str(0, r, 0, region);
        book.set_num(0, r, 1, val);
        expected_sum += val;
        if region == "North" {
            expected_north_sum += val;
            expected_north_count += 1.0;
        }
    }

    // Cross-sheet summary formulas on Sheet "Summary" (sheet index 1).
    book.set_formula(1, 0, 0, "SUM(Data!B1:B100000)");
    book.set_formula(1, 1, 0, "AVERAGE(Data!B1:B100000)");
    book.set_formula(1, 2, 0, "COUNTIF(Data!A1:A100000,\"North\")");
    book.set_formula(1, 3, 0, "SUMIF(Data!A1:A100000,\"North\",Data!B1:B100000)");
    book.set_formula(1, 4, 0, "A1+A4");
    book.set_formula(1, 0, 1, "42*2"); // Unrelated independent formula

    let all_formulas: Vec<(usize, u32, u32)> = book.formulas.keys().copied().collect();
    let t0 = Instant::now();
    let initial_count = book.apply_recalc(&all_formulas);
    let initial_ms = t0.elapsed().as_secs_f64() * 1000.0;

    assert_eq!(initial_count, 6);
    assert!((book.get_num(1, 0, 0) - expected_sum).abs() < 1e-6);
    assert!((book.get_num(1, 1, 0) - (expected_sum / rows as f64)).abs() < 1e-6);
    assert!((book.get_num(1, 2, 0) - expected_north_count).abs() < 1e-6);
    assert!((book.get_num(1, 3, 0) - expected_north_sum).abs() < 1e-6);
    assert!((book.get_num(1, 4, 0) - (expected_sum + expected_north_sum)).abs() < 1e-6);
    assert!((book.get_num(1, 0, 1) - 84.0).abs() < 1e-6);

    // Mutate ONE cell (`Data!B1` from 1.0 to 1001.0): dependency graph must recompute ONLY the 4
    // dependent formulas (`A1`, `A2`, `A4`, `A5`), skipping unrelated `A3` (`COUNTIF(A1:A100000)`) and `B1`.
    book.set_num(0, 0, 1, 1001.0);
    let t1 = Instant::now();
    let incremental_count = book.apply_recalc(&[(0, 0, 1)]);
    let edit_ms = t1.elapsed().as_secs_f64() * 1000.0;

    assert_eq!(incremental_count, 4, "only dependent formulas should recalculate");
    assert!((book.get_num(1, 0, 0) - (expected_sum + 1000.0)).abs() < 1e-6);
    assert!((book.get_num(1, 3, 0) - (expected_north_sum + 1000.0)).abs() < 1e-6);
    assert!((book.get_num(1, 4, 0) - (expected_sum + expected_north_sum + 2000.0)).abs() < 1e-6);
    assert_eq!(book.formulas.get(&(1, 0, 0)).map(String::as_str), Some("SUM(Data!B1:B100000)"));

    eprintln!(
        "GearTest 100k-row sparse workbook (Release): initial_6_formulas={initial_ms:.2}ms, incremental_4_dependents={edit_ms:.2}ms"
    );
}
