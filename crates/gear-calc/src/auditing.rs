// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Formula Auditing (Trace Dependents / Circular Chains) & Spill Collision
//! Checker (`gear-calc` 2.0, §5, §6).

use crate::dependency::{CellAddr, DependencyGraph};
use crate::error::CalcError;

/// Direct audit result for a single formula cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormulaAuditReport {
    pub target: CellAddr,
    pub direct_dependents: Vec<CellAddr>,
    pub has_circular_reference: bool,
}

/// Inspects dependents and circularity for `addr` on `DependencyGraph`.
pub fn audit_formula_cell(graph: &DependencyGraph, addr: CellAddr) -> FormulaAuditReport {
    let direct_dependents = graph.immediate_dependents(addr);
    let (_order, cycles, blocked) = graph.classify_cycles(&[addr]);
    let has_circular_reference = cycles.contains(&addr) || blocked.contains(&addr);
    FormulaAuditReport {
        target: addr,
        direct_dependents,
        has_circular_reference,
    }
}

/// Checks whether a dynamic array spill from `origin` of size `(rows, cols)` collides with
/// any non-empty cell outside `origin`, returning `Err(CalcError::Spill)` (`#SPILL!`) on collision.
pub fn check_spill_collision(
    origin: CellAddr,
    rows: usize,
    cols: usize,
    mut is_occupied: impl FnMut(CellAddr) -> bool,
) -> Result<Vec<CellAddr>, CalcError> {
    let mut spill_cells = Vec::with_capacity(rows.saturating_mul(cols));
    for dr in 0..rows {
        for dc in 0..cols {
            let cell = CellAddr {
                sheet: origin.sheet,
                row: origin.row.saturating_add(dr as u32),
                col: origin.col.saturating_add(dc as u32),
            };
            if (dr > 0 || dc > 0) && is_occupied(cell) {
                return Err(CalcError::Spill);
            }
            spill_cells.push(cell);
        }
    }
    Ok(spill_cells)
}
