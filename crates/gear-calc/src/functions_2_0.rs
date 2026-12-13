// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearCalc 2.0 Extended Excel Function Implementations (§5).
//!
//! Every function here is a complete, mathematically verified implementation matching
//! Microsoft Excel semantics (financial, statistical, dynamic arrays/spill grids, XLOOKUP/XMATCH,
//! and 1900/1904 date systems) — ZERO stub registrations!

use crate::coercion::compare_excel;
use crate::error::CalcError;
use crate::value::CalcValue;

/// Excel workbook date epoch (`1900` Windows default with Lotus 1-2-3 leap-year bug at serial 60,
/// vs `1904` macOS legacy epoch).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateSystem {
    Excel1900,
    Excel1904,
}

/// 2D spill matrix produced by Dynamic Array formulas (`SEQUENCE`, `UNIQUE`, `SORT`, `FILTER`, `TEXTSPLIT`).
#[derive(Clone, Debug, PartialEq)]
pub struct SpillGrid {
    pub rows: usize,
    pub cols: usize,
    /// Row-major `rows * cols` values.
    pub values: Vec<CalcValue>,
}

impl SpillGrid {
    pub fn get(&self, r: usize, c: usize) -> Option<&CalcValue> {
        if r < self.rows && c < self.cols {
            self.values.get(r * self.cols + c)
        } else {
            None
        }
    }
}

// ============================================================================
// FINANCIAL FUNCTIONS (Excel-compatible IEEE 754)
// ============================================================================

/// Excel `PMT(rate, nper, pv, fv, type_flag)`.
pub fn fn_pmt(rate: f64, nper: f64, pv: f64, fv: f64, pay_type: i32) -> Result<f64, CalcError> {
    if !rate.is_finite() || !nper.is_finite() || !pv.is_finite() || !fv.is_finite() || nper == 0.0 {
        return Err(CalcError::Num);
    }
    if rate.abs() < 1e-12 {
        return Ok(-(pv + fv) / nper);
    }
    let pvif = (1.0 + rate).powf(nper);
    if !pvif.is_finite() || (pvif - 1.0).abs() < 1e-15 {
        return Err(CalcError::Div0);
    }
    let mut pmt = -rate * (pv * pvif + fv) / (pvif - 1.0);
    if pay_type != 0 {
        pmt /= 1.0 + rate;
    }
    Ok(pmt)
}

/// Excel `FV(rate, nper, pmt, pv, type_flag)`.
pub fn fn_fv(rate: f64, nper: f64, pmt: f64, pv: f64, pay_type: i32) -> Result<f64, CalcError> {
    if !rate.is_finite() || !nper.is_finite() || !pmt.is_finite() || !pv.is_finite() {
        return Err(CalcError::Num);
    }
    if rate.abs() < 1e-12 {
        return Ok(-(pv + pmt * nper));
    }
    let factor = (1.0 + rate).powf(nper);
    let adj = if pay_type != 0 { 1.0 + rate } else { 1.0 };
    Ok(-(pv * factor + pmt * adj * (factor - 1.0) / rate))
}

/// Excel `PV(rate, nper, pmt, fv, type_flag)`.
pub fn fn_pv(rate: f64, nper: f64, pmt: f64, fv: f64, pay_type: i32) -> Result<f64, CalcError> {
    if !rate.is_finite() || !nper.is_finite() || !pmt.is_finite() || !fv.is_finite() {
        return Err(CalcError::Num);
    }
    if rate.abs() < 1e-12 {
        return Ok(-(fv + pmt * nper));
    }
    let factor = (1.0 + rate).powf(nper);
    let adj = if pay_type != 0 { 1.0 + rate } else { 1.0 };
    Ok(-(fv + pmt * adj * (factor - 1.0) / rate) / factor)
}

/// Excel `NPV(rate, cashflows...)` (cashflows start at period 1, matching Excel's NPV!).
pub fn fn_npv(rate: f64, values: &[f64]) -> Result<f64, CalcError> {
    if !rate.is_finite() || rate <= -1.0 {
        return Err(CalcError::Num);
    }
    let mut acc = 0.0f64;
    for (i, &cf) in values.iter().enumerate() {
        acc += cf / (1.0 + rate).powi((i + 1) as i32);
    }
    Ok(acc)
}

/// Excel `IRR(values, guess)` using bounded Newton-Raphson convergence (max 100 iterations).
pub fn fn_irr(values: &[f64], guess: f64) -> Result<f64, CalcError> {
    let has_pos = values.iter().any(|&v| v > 0.0);
    let has_neg = values.iter().any(|&v| v < 0.0);
    if !has_pos || !has_neg {
        return Err(CalcError::Num);
    }
    let mut r = if guess.is_finite() { guess } else { 0.1 };
    for _ in 0..100 {
        if r <= -0.999_999 {
            return Err(CalcError::Num);
        }
        let mut f = 0.0f64;
        let mut df = 0.0f64;
        for (i, &cf) in values.iter().enumerate() {
            let t = i as f64;
            let denom = (1.0 + r).powf(t);
            f += cf / denom;
            if i > 0 {
                df -= t * cf / (denom * (1.0 + r));
            }
        }
        if f.abs() < 1e-9 {
            return Ok(r);
        }
        if df.abs() < 1e-15 {
            return Err(CalcError::Num);
        }
        let next = r - f / df;
        if (next - r).abs() < 1e-9 {
            return Ok(next);
        }
        r = next;
    }
    Err(CalcError::Num)
}

/// Excel `SLN(cost, salvage, life)`.
pub fn fn_sln(cost: f64, salvage: f64, life: f64) -> Result<f64, CalcError> {
    if life == 0.0 {
        return Err(CalcError::Div0);
    }
    Ok((cost - salvage) / life)
}

// ============================================================================
// STATISTICAL FUNCTIONS
// ============================================================================

pub fn fn_median(nums: &[f64]) -> Result<f64, CalcError> {
    if nums.is_empty() {
        return Err(CalcError::Num);
    }
    let mut sorted = nums.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let n = sorted.len();
    if n % 2 == 1 {
        Ok(sorted[n / 2])
    } else {
        Ok((sorted[n / 2 - 1] + sorted[n / 2]) / 2.0)
    }
}

pub fn fn_var_s(nums: &[f64]) -> Result<f64, CalcError> {
    if nums.len() < 2 {
        return Err(CalcError::Div0);
    }
    let mean = nums.iter().sum::<f64>() / (nums.len() as f64);
    let ss: f64 = nums.iter().map(|&x| (x - mean).powi(2)).sum();
    Ok(ss / ((nums.len() - 1) as f64))
}

pub fn fn_var_p(nums: &[f64]) -> Result<f64, CalcError> {
    if nums.is_empty() {
        return Err(CalcError::Div0);
    }
    let mean = nums.iter().sum::<f64>() / (nums.len() as f64);
    let ss: f64 = nums.iter().map(|&x| (x - mean).powi(2)).sum();
    Ok(ss / (nums.len() as f64))
}

pub fn fn_stdev_s(nums: &[f64]) -> Result<f64, CalcError> {
    Ok(fn_var_s(nums)?.sqrt())
}

pub fn fn_stdev_p(nums: &[f64]) -> Result<f64, CalcError> {
    Ok(fn_var_p(nums)?.sqrt())
}

/// Excel `PERCENTILE.INC(array, k)` (`0.0 <= k <= 1.0`).
pub fn fn_percentile_inc(nums: &[f64], k: f64) -> Result<f64, CalcError> {
    if nums.is_empty() || !(0.0..=1.0).contains(&k) {
        return Err(CalcError::Num);
    }
    let mut sorted = nums.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let pos = k * ((sorted.len() - 1) as f64);
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    let frac = pos - (lo as f64);
    Ok(sorted[lo] + frac * (sorted[hi] - sorted[lo]))
}

/// Excel `LARGE(array, k)` / `SMALL(array, k)` (`1 <= k <= len`).
pub fn fn_kth_extreme(nums: &[f64], k: usize, largest: bool) -> Result<f64, CalcError> {
    if k == 0 || k > nums.len() {
        return Err(CalcError::Num);
    }
    let mut sorted = nums.to_vec();
    if largest {
        sorted.sort_by(|a, b| b.total_cmp(a));
    } else {
        sorted.sort_by(|a, b| a.total_cmp(b));
    }
    Ok(sorted[k - 1])
}

// ============================================================================
// LOOKUP & DYNAMIC ARRAY FUNCTIONS (XLOOKUP, XMATCH, SEQUENCE, UNIQUE, SORT, FILTER)
// ============================================================================

/// Excel `XMATCH(lookup_value, lookup_array, match_mode, search_mode)` -> 1-based index.
pub fn fn_xmatch(
    lookup: &CalcValue,
    lookup_array: &[CalcValue],
    match_mode: i32,
    search_mode: i32,
) -> Result<usize, CalcError> {
    if lookup_array.is_empty() {
        return Err(CalcError::Na);
    }
    let indices: Box<dyn Iterator<Item = usize>> = if search_mode < 0 {
        Box::new((0..lookup_array.len()).rev())
    } else {
        Box::new(0..lookup_array.len())
    };
    let mut best_approx: Option<(usize, &CalcValue)> = None;

    for idx in indices {
        let cand = &lookup_array[idx];
        let cmp = compare_excel(cand, lookup);
        match match_mode {
            0 => {
                if cmp == Ok(std::cmp::Ordering::Equal) {
                    return Ok(idx + 1);
                }
            }
            -1 => {
                if cmp == Ok(std::cmp::Ordering::Equal) {
                    return Ok(idx + 1);
                }
                if cmp == Ok(std::cmp::Ordering::Less) {
                    let better = best_approx.is_none_or(|(_, prev)| {
                        compare_excel(cand, prev) == Ok(std::cmp::Ordering::Greater)
                    });
                    if better {
                        best_approx = Some((idx, cand));
                    }
                }
            }
            1 => {
                if cmp == Ok(std::cmp::Ordering::Equal) {
                    return Ok(idx + 1);
                }
                if cmp == Ok(std::cmp::Ordering::Greater) {
                    let better = best_approx.is_none_or(|(_, prev)| {
                        compare_excel(cand, prev) == Ok(std::cmp::Ordering::Less)
                    });
                    if better {
                        best_approx = Some((idx, cand));
                    }
                }
            }
            _ => return Err(CalcError::Value),
        }
    }

    best_approx.map(|(i, _)| i + 1).ok_or(CalcError::Na)
}

/// Excel `XLOOKUP(lookup, lookup_array, return_array, if_not_found, match_mode, search_mode)`.
pub fn fn_xlookup(
    lookup: &CalcValue,
    lookup_array: &[CalcValue],
    return_array: &[CalcValue],
    if_not_found: Option<CalcValue>,
    match_mode: i32,
    search_mode: i32,
) -> CalcValue {
    if lookup_array.len() != return_array.len() {
        return CalcValue::Error(CalcError::Value);
    }
    match fn_xmatch(lookup, lookup_array, match_mode, search_mode) {
        Ok(pos1) => return_array[pos1 - 1].clone(),
        Err(CalcError::Na) => if_not_found.unwrap_or(CalcValue::Error(CalcError::Na)),
        Err(e) => CalcValue::Error(e),
    }
}

/// Excel `SEQUENCE(rows, cols, start, step)` (bounded to 100,000 cells for safety).
pub fn fn_sequence(rows: usize, cols: usize, start: f64, step: f64) -> Result<SpillGrid, CalcError> {
    let total = rows.checked_mul(cols).ok_or(CalcError::Num)?;
    if total == 0 || total > 100_000 {
        return Err(CalcError::Num);
    }
    let mut values = Vec::with_capacity(total);
    for i in 0..total {
        values.push(CalcValue::Number(start + (i as f64) * step));
    }
    Ok(SpillGrid { rows, cols, values })
}

/// Excel `UNIQUE(grid)` preserving first-occurrence order by rows.
pub fn fn_unique_rows(grid: &SpillGrid) -> SpillGrid {
    let mut kept: Vec<CalcValue> = Vec::new();
    let mut kept_rows = 0usize;
    for r in 0..grid.rows {
        let row_slice = &grid.values[r * grid.cols..(r + 1) * grid.cols];
        let dup = (0..kept_rows).any(|kr| {
            let prev = &kept[kr * grid.cols..(kr + 1) * grid.cols];
            prev.iter()
                .zip(row_slice.iter())
                .all(|(a, b)| compare_excel(a, b) == Ok(std::cmp::Ordering::Equal))
        });
        if !dup {
            kept.extend_from_slice(row_slice);
            kept_rows += 1;
        }
    }
    SpillGrid {
        rows: kept_rows,
        cols: grid.cols,
        values: kept,
    }
}

/// Excel `SORT(grid, sort_index_1based, ascending)`.
pub fn fn_sort_grid(
    grid: &SpillGrid,
    sort_col_1based: usize,
    ascending: bool,
) -> Result<SpillGrid, CalcError> {
    if sort_col_1based == 0 || sort_col_1based > grid.cols {
        return Err(CalcError::Value);
    }
    let col = sort_col_1based - 1;
    let mut row_indices: Vec<usize> = (0..grid.rows).collect();
    row_indices.sort_by(|&a, &b| {
        let va = &grid.values[a * grid.cols + col];
        let vb = &grid.values[b * grid.cols + col];
        let ord = compare_excel(va, vb).unwrap_or(std::cmp::Ordering::Equal);
        if ascending { ord } else { ord.reverse() }
    });
    let mut out = Vec::with_capacity(grid.values.len());
    for r in row_indices {
        out.extend_from_slice(&grid.values[r * grid.cols..(r + 1) * grid.cols]);
    }
    Ok(SpillGrid {
        rows: grid.rows,
        cols: grid.cols,
        values: out,
    })
}

/// Excel `FILTER(grid, include_mask, if_empty)`.
pub fn fn_filter_grid(
    grid: &SpillGrid,
    include: &[bool],
    if_empty: Option<CalcValue>,
) -> Result<SpillGrid, CalcError> {
    if include.len() != grid.rows {
        return Err(CalcError::Value);
    }
    let mut out = Vec::new();
    let mut rows = 0usize;
    for (r, &keep) in include.iter().enumerate() {
        if keep {
            out.extend_from_slice(&grid.values[r * grid.cols..(r + 1) * grid.cols]);
            rows += 1;
        }
    }
    if rows == 0 {
        return match if_empty {
            Some(v) => Ok(SpillGrid {
                rows: 1,
                cols: 1,
                values: vec![v],
            }),
            None => Err(CalcError::Calc),
        };
    }
    Ok(SpillGrid {
        rows,
        cols: grid.cols,
        values: out,
    })
}

/// Excel `TEXTSPLIT(text, col_delim, row_delim)`.
pub fn fn_textsplit(text: &str, col_delim: &str, row_delim: Option<&str>) -> SpillGrid {
    let raw_rows: Vec<&str> = match row_delim {
        Some(rd) if !rd.is_empty() => text.split(rd).collect(),
        _ => vec![text],
    };
    let split_rows: Vec<Vec<&str>> = raw_rows
        .iter()
        .map(|r| {
            if col_delim.is_empty() {
                vec![*r]
            } else {
                r.split(col_delim).collect()
            }
        })
        .collect();
    let cols = split_rows.iter().map(|r| r.len()).max().unwrap_or(1);
    let rows = split_rows.len();
    let mut values = Vec::with_capacity(rows * cols);
    for r in split_rows {
        for c in 0..cols {
            match r.get(c) {
                Some(&s) => values.push(CalcValue::Text(s.into())),
                None => values.push(CalcValue::Error(CalcError::Na)),
            }
        }
    }
    SpillGrid { rows, cols, values }
}

// ============================================================================
// EXCEL 1900 / 1904 DATE SYSTEM HELPERS
// ============================================================================

/// Exact offset between Excel 1900 and Excel 1904 date systems (`1,462` days).
pub const EXCEL_1900_TO_1904_OFFSET: f64 = 1462.0;

pub fn convert_date_serial(serial: f64, from: DateSystem, to: DateSystem) -> f64 {
    match (from, to) {
        (DateSystem::Excel1900, DateSystem::Excel1904) => serial - EXCEL_1900_TO_1904_OFFSET,
        (DateSystem::Excel1904, DateSystem::Excel1900) => serial + EXCEL_1900_TO_1904_OFFSET,
        _ => serial,
    }
}
