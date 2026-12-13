// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Per-Workbook Live Calculation Session (`gear-calc` 1.2, §§6, 7, 38, 40, 41).
//!
//! Features:
//! - AST cache (`HashMap<CellAddr, (String, Expr)>`) — never re-parses unchanged formulas!
//! - Live range-aware [`DependencyGraph`] across ALL worksheets (Sheet1 -> Sheet2 -> Sheet3).
//! - Tarjan SCC cycle classification separating true `cycle_nodes` from `downstream_blocked`.
//! - Revision-stamped result cache (`CacheEntryState::Valid | Stale | Pending | Unsupported`)
//!   so stale background results NEVER overwrite newer revisions!
//! - Respects `CalcMode::Automatic` vs `CalcMode::Manual`.

use std::collections::{HashMap, HashSet};

use crate::ast::Expr;
use crate::dependency::{CellAddr, DependencyGraph};
use crate::error::CalcError;
use crate::evaluator::{EvalDataSource, GearCalcEngine};
use crate::parser::parse_formula;
use crate::value::CalcValue;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalcMode {
    Automatic,
    Manual,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CacheEntryState {
    Valid { revision: u64, value: CalcValue },
    Stale,
    Pending { waiting_sheet: usize },
    Unsupported,
}

#[derive(Clone, Debug, Default)]
pub struct RecalcReport {
    pub evaluated: Vec<(CellAddr, CalcValue)>,
    pub cycle_nodes: HashSet<CellAddr>,
    pub downstream_blocked: HashSet<CellAddr>,
    pub pending_sheets: HashSet<usize>,
}

/// Overlay data source that serves freshly evaluated results from the current recalculation wave
/// BEFORE falling back to `base`, so multi-hop chains (`Sheet1!A1 -> Sheet2!A1 -> Sheet3!A1`)
/// see fresh upstream values immediately in a single topological pass!
struct WaveDataSource<'a> {
    base: &'a dyn EvalDataSource,
    wave_values: &'a HashMap<CellAddr, CalcValue>,
}

impl<'a> EvalDataSource for WaveDataSource<'a> {
    fn sheet_index_by_name(&self, name: &str) -> Option<usize> {
        self.base.sheet_index_by_name(name)
    }

    fn is_sheet_ready(&self, sheet: usize) -> bool {
        self.base.is_sheet_ready(sheet)
    }

    fn get_cell_value(&self, sheet: usize, row: u32, col: u32) -> CalcValue {
        if let Some(v) = self.wave_values.get(&CellAddr { sheet, row, col }) {
            return v.clone();
        }
        self.base.get_cell_value(sheet, row, col)
    }

    fn get_populated_range(
        &self,
        sheet: usize,
        r0: u32,
        c0: u32,
        r1: u32,
        c1: u32,
    ) -> Result<Vec<(u32, u32, CalcValue)>, usize> {
        let mut cells = self.base.get_populated_range(sheet, r0, c0, r1, c1)?;
        let mut seen: HashMap<(u32, u32), usize> = cells
            .iter()
            .enumerate()
            .map(|(i, &(r, c, _))| ((r, c), i))
            .collect();
        for (&addr, val) in self.wave_values {
            if addr.sheet == sheet
                && addr.row >= r0
                && addr.row <= r1
                && addr.col >= c0
                && addr.col <= c1
            {
                if let Some(&idx) = seen.get(&(addr.row, addr.col)) {
                    cells[idx].2 = val.clone();
                } else {
                    seen.insert((addr.row, addr.col), cells.len());
                    cells.push((addr.row, addr.col, val.clone()));
                }
            }
        }
        Ok(cells)
    }
}

/// Per-workbook stateful calculation session (ZERO global mutable state!).
pub struct CalculationSession {
    pub engine: GearCalcEngine,
    pub mode: CalcMode,
    revision: u64,
    ast_cache: HashMap<CellAddr, (String, Expr)>,
    graph: DependencyGraph,
    cache: HashMap<CellAddr, CacheEntryState>,
}

impl Default for CalculationSession {
    fn default() -> Self {
        Self::new(CalcMode::Automatic)
    }
}

impl CalculationSession {
    pub fn new(mode: CalcMode) -> Self {
        Self {
            engine: GearCalcEngine::new(),
            mode,
            revision: 1,
            ast_cache: HashMap::new(),
            graph: DependencyGraph::new(),
            cache: HashMap::new(),
        }
    }

    pub fn current_revision(&self) -> u64 {
        self.revision
    }

    /// Registers or updates a formula cell in the session AST cache and dependency graph.
    pub fn register_formula(
        &mut self,
        addr: CellAddr,
        formula: &str,
        resolve_sheet: impl Fn(Option<&str>) -> Option<usize>,
    ) -> Result<(), CalcError> {
        if let Some((existing_src, _)) = self.ast_cache.get(&addr) {
            if existing_src == formula {
                return Ok(());
            }
        }
        let ast = parse_formula(formula)?;
        self.graph.register_formula(addr, &ast, resolve_sheet);
        self.ast_cache.insert(addr, (formula.to_string(), ast));
        self.cache.insert(addr, CacheEntryState::Stale);
        Ok(())
    }

    pub fn unregister_formula(&mut self, addr: CellAddr) {
        self.ast_cache.remove(&addr);
        self.graph.unregister_formula(addr);
        self.cache.remove(&addr);
    }

    pub fn cached_state(&self, addr: CellAddr) -> Option<&CacheEntryState> {
        self.cache.get(&addr)
    }

    /// Handles upstream cell mutations: invalidates transitive dependents across ALL sheets,
    /// and when `CalcMode::Automatic`, evaluates them in exact topological order!
    pub fn on_cells_changed(
        &mut self,
        changed: &[CellAddr],
        source: &dyn EvalDataSource,
    ) -> RecalcReport {
        self.revision = self.revision.saturating_add(1);
        let rev = self.revision;
        let (order, cycle_nodes, downstream_blocked) = self.graph.classify_cycles(changed);

        // Invalidate every dirty dependent cache entry first!
        for &a in &order {
            self.cache.insert(a, CacheEntryState::Stale);
        }
        for &a in &cycle_nodes {
            self.cache.insert(a, CacheEntryState::Stale);
        }
        for &a in &downstream_blocked {
            self.cache.insert(a, CacheEntryState::Stale);
        }

        if self.mode == CalcMode::Manual {
            return RecalcReport {
                evaluated: Vec::new(),
                cycle_nodes,
                downstream_blocked,
                pending_sheets: HashSet::new(),
            };
        }

        let mut wave_values: HashMap<CellAddr, CalcValue> = HashMap::new();
        let mut evaluated = Vec::with_capacity(order.len());
        let mut pending_sheets = HashSet::new();

        for addr in order {
            let Some((_, ast)) = self.ast_cache.get(&addr) else {
                continue;
            };
            let wave_src = WaveDataSource {
                base: source,
                wave_values: &wave_values,
            };
            let mut visiting = HashSet::new();
            visiting.insert(addr);
            let val = self.engine.eval_expr(
                &wave_src,
                addr.sheet,
                addr.row,
                addr.col,
                ast,
                &mut visiting,
            );
            match &val {
                CalcValue::PendingDependency(sh) => {
                    pending_sheets.insert(*sh);
                    self.cache
                        .insert(addr, CacheEntryState::Pending { waiting_sheet: *sh });
                }
                CalcValue::Error(CalcError::Name) => {
                    self.cache.insert(addr, CacheEntryState::Unsupported);
                }
                _ => {
                    self.cache.insert(
                        addr,
                        CacheEntryState::Valid {
                            revision: rev,
                            value: val.clone(),
                        },
                    );
                    wave_values.insert(addr, val.clone());
                    evaluated.push((addr, val));
                }
            }
        }

        RecalcReport {
            evaluated,
            cycle_nodes,
            downstream_blocked,
            pending_sheets,
        }
    }
}
