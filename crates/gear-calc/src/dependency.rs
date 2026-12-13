// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Range-Aware Dependency Graph, Circular Reference Detection & Incremental Recalculation.
//!
//! Avoids creating millions of individual cell edges for large ranges like `SUM(A1:A100000)`
//! by storing range subscriptions per worksheet alongside direct cell edges!

use std::collections::{HashMap, HashSet, VecDeque};

use crate::ast::{Expr, RangeRef};

/// Canonical coordinate of a cell inside a workbook.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CellAddr {
    pub sheet: usize,
    pub row: u32,
    pub col: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RangeDep {
    pub sheet: usize,
    pub r0: u32,
    pub c0: u32,
    pub r1: u32,
    pub c1: u32,
}

impl RangeDep {
    #[inline]
    pub fn contains(&self, addr: CellAddr) -> bool {
        addr.sheet == self.sheet
            && addr.row >= self.r0
            && addr.row <= self.r1
            && addr.col >= self.c0
            && addr.col <= self.c1
    }
}

/// Dependency graph supporting single-cell edges, range subscriptions, cycle detection,
/// and topological incremental recalculation ordering.
#[derive(Clone, Debug, Default)]
pub struct DependencyGraph {
    /// Direct cell -> set of formula cells that directly reference it.
    direct_dependents: HashMap<CellAddr, HashSet<CellAddr>>,
    /// Sheet -> list of `(RangeDep, subscriber_formula_cell)`.
    range_subscribers: HashMap<usize, Vec<(RangeDep, CellAddr)>>,
    /// Formula cell -> its direct cell dependencies (for fast unregister & cycle checks).
    formula_cell_deps: HashMap<CellAddr, Vec<CellAddr>>,
    /// Formula cell -> its range dependencies.
    formula_range_deps: HashMap<CellAddr, Vec<RangeDep>>,
}

impl DependencyGraph {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers (or replaces) the dependencies extracted from `expr` for `formula_cell`.
    pub fn register_formula(
        &mut self,
        formula_cell: CellAddr,
        expr: &Expr,
        resolve_sheet: impl Fn(Option<&str>) -> Option<usize>,
    ) {
        self.unregister_formula(formula_cell);
        let mut cells = Vec::new();
        let mut ranges = Vec::new();
        collect_deps(expr, &resolve_sheet, &mut cells, &mut ranges);

        for dep in &cells {
            self.direct_dependents
                .entry(*dep)
                .or_default()
                .insert(formula_cell);
        }
        for r in &ranges {
            self.range_subscribers
                .entry(r.sheet)
                .or_default()
                .push((r.clone(), formula_cell));
        }
        self.formula_cell_deps.insert(formula_cell, cells);
        self.formula_range_deps.insert(formula_cell, ranges);
    }

    pub fn unregister_formula(&mut self, formula_cell: CellAddr) {
        if let Some(old_cells) = self.formula_cell_deps.remove(&formula_cell) {
            for c in old_cells {
                if let Some(set) = self.direct_dependents.get_mut(&c) {
                    set.remove(&formula_cell);
                }
            }
        }
        if let Some(old_ranges) = self.formula_range_deps.remove(&formula_cell) {
            let sheets: HashSet<usize> = old_ranges.iter().map(|r| r.sheet).collect();
            for s in sheets {
                if let Some(list) = self.range_subscribers.get_mut(&s) {
                    list.retain(|(_, sub)| *sub != formula_cell);
                }
            }
        }
    }

    /// Returns all immediate dependents of `changed` (direct + range subscribers).
    pub fn immediate_dependents(&self, changed: CellAddr) -> Vec<CellAddr> {
        let mut out = HashSet::new();
        if let Some(direct) = self.direct_dependents.get(&changed) {
            out.extend(direct.iter().copied());
        }
        if let Some(ranges) = self.range_subscribers.get(&changed.sheet) {
            for (r, sub) in ranges {
                if r.contains(changed) {
                    out.insert(*sub);
                }
            }
        }
        out.into_iter().collect()
    }

    /// Computes the incremental recalculation plan for a set of mutated cells:
    /// returns `(topological_eval_order, circular_cells)`.
    ///
    /// ONLY dirty transitive dependents are included — untouched formulas are skipped!
    pub fn incremental_recalc_order(
        &self,
        changed_cells: &[CellAddr],
    ) -> (Vec<CellAddr>, HashSet<CellAddr>) {
        // 1. BFS to discover all transitively dirty formula cells.
        let mut dirty: HashSet<CellAddr> = HashSet::new();
        let mut queue: VecDeque<CellAddr> = VecDeque::new();
        for &c in changed_cells {
            for dep in self.immediate_dependents(c) {
                if dirty.insert(dep) {
                    queue.push_back(dep);
                }
            }
        }
        while let Some(cur) = queue.pop_front() {
            for dep in self.immediate_dependents(cur) {
                if dirty.insert(dep) {
                    queue.push_back(dep);
                }
            }
        }

        // 2. Kahn's topological sort restricted to `dirty` subgraph; remaining nodes are cycles!
        let mut in_degree: HashMap<CellAddr, usize> = dirty.iter().map(|&c| (c, 0)).collect();
        let mut adj: HashMap<CellAddr, Vec<CellAddr>> = HashMap::new();
        for &node in &dirty {
            for dep in self.immediate_dependents(node) {
                if dirty.contains(&dep) {
                    adj.entry(node).or_default().push(dep);
                    *in_degree.entry(dep).or_insert(0) += 1;
                }
            }
        }

        let mut ready: VecDeque<CellAddr> = in_degree
            .iter()
            .filter(|(_, deg)| **deg == 0)
            .map(|(&c, _)| c)
            .collect();
        let mut order = Vec::with_capacity(dirty.len());

        while let Some(n) = ready.pop_front() {
            order.push(n);
            if let Some(nexts) = adj.get(&n) {
                for &nxt in nexts {
                    if let Some(deg) = in_degree.get_mut(&nxt) {
                        *deg = deg.saturating_sub(1);
                        if *deg == 0 {
                            ready.push_back(nxt);
                        }
                    }
                }
            }
        }

        let order_set: HashSet<CellAddr> = order.iter().copied().collect();
        let circular: HashSet<CellAddr> = dirty.difference(&order_set).copied().collect();
        (order, circular)
    }
}

fn collect_deps(
    expr: &Expr,
    resolve_sheet: &impl Fn(Option<&str>) -> Option<usize>,
    cells: &mut Vec<CellAddr>,
    ranges: &mut Vec<RangeDep>,
) {
    match expr {
        Expr::Cell(c) => {
            if let Some(sheet) = resolve_sheet(c.sheet.as_deref()) {
                cells.push(CellAddr {
                    sheet,
                    row: c.row,
                    col: c.col,
                });
            }
        }
        Expr::Range(RangeRef {
            sheet,
            r0,
            c0,
            r1,
            c1,
        }) => {
            if let Some(s) = resolve_sheet(sheet.as_deref()) {
                ranges.push(RangeDep {
                    sheet: s,
                    r0: *r0,
                    c0: *c0,
                    r1: *r1,
                    c1: *c1,
                });
            }
        }
        Expr::Unary { expr, .. } => collect_deps(expr, resolve_sheet, cells, ranges),
        Expr::Binary { left, right, .. } => {
            collect_deps(left, resolve_sheet, cells, ranges);
            collect_deps(right, resolve_sheet, cells, ranges);
        }
        Expr::Call { args, .. } => {
            for a in args {
                collect_deps(a, resolve_sheet, cells, ranges);
            }
        }
        Expr::Number(_) | Expr::String(_) | Expr::Boolean(_) | Expr::Error(_) => {}
    }
}
