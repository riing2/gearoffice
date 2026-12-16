// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice contributors.
//! GearSpreadsheet 1.2 + GearCalc 1.1 Production Native Runtime (`ibis-office-shell`).
//!
//! Key P0/P1 guarantees:
//! - **P0 Unprojected-Sheet Save Protection (§6):** Tracks `projected_sheets: HashMap<usize, u64>`
//!   (`sheet_idx -> load_generation`) inside [`NativeWorkbookSession`]. A placeholder sheet whose
//!   UI projection was never populated can NEVER trigger destructive deletion on Save!
//! - **P0 Stale Workbook Guard (§17):** Unique monotonic `workbook_id: u64` ensures an async
//!   background worker from a closed workbook can NEVER mutate a newly opened workbook.
//! - **Theme Colors + Merges + Freeze Panes (§13, §15):** Resolves `ColorRef::Theme { theme, tint }`
//!   via `wb.theme()` and projects `layout.merges` + `layout.freeze_pane` into the GPUI `Sheet`.
//! - **Production `GearCalc` Runtime Bridge (§20, §21):** Evaluates supported formulas directly
//!   over `GearWorkbook` via `gear_calc::GearCalcEngine` (zero `ibis-calc`!) while preserving
//!   unsupported or `PendingDependency` formulas untouched.

#[cfg(not(target_family = "wasm"))]
use std::collections::{HashMap, HashSet};
#[cfg(not(target_family = "wasm"))]
use std::path::Path;
#[cfg(not(target_family = "wasm"))]
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(not(target_family = "wasm"))]
use std::sync::{Arc, Mutex};

#[cfg(not(target_family = "wasm"))]
use gear_calc::{
    CalcError as GearCalcError, CalcMode, CalcValue as GearCalcVal, CalculationSession, CellAddr,
    EvalDataSource, GearCalcEngine,
};
#[cfg(not(target_family = "wasm"))]
use gear_spreadsheet::{
    CellPatch, CellPatchValue, CellValue as GearCellValue, ColorRef, FormulaCache, GearWorkbook,
    LoadingState, NativeWorkbookRuntime, StreamedCell, StyleRegistry, ThemePalette,
    WorksheetLayoutMeta, WorksheetVisibility,
};
#[cfg(not(target_family = "wasm"))]
use ibis_doc_model::{
    Border, BorderLine, CellAlign, CellError as ModelCellError, CellKind, CellRange, CellStyle,
    CellUnderline, CellValue as ModelCellValue, CellVerticalAlign, EMU_PER_POINT, EmuRect,
    EmuSize, Presentation, Rgb, Shape, ShapeKind, Sheet, SheetCell, SheetState, Slide, Workbook,
    WorkbookSheet,
};

#[cfg(not(target_family = "wasm"))]
static NEXT_NATIVE_WORKBOOK_ID: AtomicU64 = AtomicU64::new(1);

/// Native workbook backend — either file-backed OOXML (`GearWorkbook`) or direct compressed
/// OpenDocument Spreadsheet (`gear_odf::OdfWorkbook`), ZERO temp `.xlsx` conversion!
#[cfg(not(target_family = "wasm"))]
pub enum NativeBackend {
    Xlsx(Arc<GearWorkbook>),
    Ods(Arc<Mutex<gear_odf::OdfWorkbook>>),
}

/// Production open routing decision shared between `editor.rs::open_read` and regression tests (§2–§4).
#[cfg(not(target_family = "wasm"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenRoutingDecision {
    LegacyJtd,
    TemplateNewDocument,
    NativeDirectPreserveIdentity,
    LegacyImportAsNewXlsxOrPptx,
    StandardLegacy,
}

/// Authoritative open-file routing contract (§2):
/// Native non-template documents (`native_backend_active && has_native_session`) ALWAYS preserve
/// original filename, path, format identity (`.ods` stays `.ods`!), and attach `NativeWorkbookSession`
/// BEFORE the legacy import-as-new-document branch is ever consulted!
#[cfg(not(target_family = "wasm"))]
pub fn resolve_open_routing(
    path: &Path,
    has_jtd_original: bool,
    is_template: bool,
    native_backend_active: bool,
    has_native_session: bool,
) -> OpenRoutingDecision {
    if has_jtd_original {
        return OpenRoutingDecision::LegacyJtd;
    }
    if is_template {
        return OpenRoutingDecision::TemplateNewDocument;
    }
    if native_backend_active && has_native_session {
        return OpenRoutingDecision::NativeDirectPreserveIdentity;
    }
    let is_legacy_import = path.extension().is_some_and(|e| {
        [
            "xls", "ods", "ppt", "pps", "pot", "odp", "otp", "odt", "ott", "doc", "dot", "rtf",
            "txt", "text", "html", "htm",
        ]
        .iter()
        .any(|x| e.eq_ignore_ascii_case(x))
    });
    if is_legacy_import {
        OpenRoutingDecision::LegacyImportAsNewXlsxOrPptx
    } else {
        OpenRoutingDecision::StandardLegacy
    }
}

/// Bounded viewport window dimensions for virtualized GPUI sheet projection (§3).
/// NEVER projects 464,700+ cells into a full `Vec<SheetCell>` mirror on open or tab switch!
#[cfg(not(target_family = "wasm"))]
pub const NATIVE_VIEWPORT_WINDOW_ROWS: u32 = 512;
#[cfg(not(target_family = "wasm"))]
pub const NATIVE_VIEWPORT_WINDOW_COLS: u32 = 64;

/// Authoritative native runtime session attached to `SlideEditor` for eligible XLSX/XLSM/ODS files.
#[cfg(not(target_family = "wasm"))]
pub struct NativeWorkbookSession {
    pub workbook_id: u64,
    pub backend: NativeBackend,
    pub calc: Arc<GearCalcEngine>,
    /// Per-workbook live cross-sheet calculation session (GearCalc 1.2).
    pub calc_session: Mutex<CalculationSession>,
    /// Tracks which `(sheet_idx -> load_generation)` have actually been projected into the UI.
    /// Sheets NOT in this map are placeholders and MUST NEVER participate in deletion sync!
    projected_sheets: Mutex<HashMap<usize, u64>>,
    /// Tracks the exact bounded viewport rectangle `(r0, r1, c0, c1)` currently projected per sheet
    /// so Save NEVER infers deletions for cells outside the visible viewport window (§5)!
    projected_windows: Mutex<HashMap<usize, (u32, u32, u32, u32)>>,
    /// Explicit accumulated ODS mutations across viewport slides (ZERO lost edits when scrolling
    /// away from an edited region before Ctrl+S, §6!).
    pending_ods_edits: Mutex<HashMap<(usize, u32, u32), gear_odf::OdfCellEdit>>,
    /// Prevents duplicate background activation tasks on rapid sheet switching (§12).
    in_flight_sheets: Mutex<HashSet<usize>>,
    /// Monotonic edit revision bumped whenever edits are flushed into this session so an
    /// in-flight background materialization snapshot can NEVER overwrite newer edits.
    edit_revision: AtomicU64,
}

#[cfg(not(target_family = "wasm"))]
impl NativeWorkbookSession {
    pub fn new(wb: Arc<GearWorkbook>) -> Self {
        Self {
            workbook_id: NEXT_NATIVE_WORKBOOK_ID.fetch_add(1, Ordering::Relaxed),
            backend: NativeBackend::Xlsx(wb),
            calc: Arc::new(GearCalcEngine::new()),
            calc_session: Mutex::new(CalculationSession::new(CalcMode::Automatic)),
            projected_sheets: Mutex::new(HashMap::new()),
            projected_windows: Mutex::new(HashMap::new()),
            pending_ods_edits: Mutex::new(HashMap::new()),
            in_flight_sheets: Mutex::new(HashSet::new()),
            edit_revision: AtomicU64::new(0),
        }
    }

    pub fn new_ods(odf: gear_odf::OdfWorkbook) -> Self {
        Self {
            workbook_id: NEXT_NATIVE_WORKBOOK_ID.fetch_add(1, Ordering::Relaxed),
            backend: NativeBackend::Ods(Arc::new(Mutex::new(odf))),
            calc: Arc::new(GearCalcEngine::new()),
            calc_session: Mutex::new(CalculationSession::new(CalcMode::Automatic)),
            projected_sheets: Mutex::new(HashMap::new()),
            projected_windows: Mutex::new(HashMap::new()),
            pending_ods_edits: Mutex::new(HashMap::new()),
            in_flight_sheets: Mutex::new(HashSet::new()),
            edit_revision: AtomicU64::new(0),
        }
    }

    pub fn edit_revision(&self) -> u64 {
        self.edit_revision.load(Ordering::Acquire)
    }

    pub fn bump_edit_revision(&self) {
        self.edit_revision.fetch_add(1, Ordering::AcqRel);
    }

    pub fn is_ods(&self) -> bool {
        matches!(self.backend, NativeBackend::Ods(_))
    }

    pub fn max_populated_row(&self, sheet_idx: usize) -> u32 {
        match &self.backend {
            NativeBackend::Xlsx(wb) => wb.max_occupied_row(sheet_idx).unwrap_or(0),
            NativeBackend::Ods(odf_mu) => odf_mu
                .lock()
                .ok()
                .and_then(|o| o.sheets.get(sheet_idx).and_then(|s| s.store.max_populated_row))
                .unwrap_or(0),
        }
    }

    pub fn max_populated_col(&self, sheet_idx: usize) -> u32 {
        match &self.backend {
            NativeBackend::Xlsx(wb) => wb
                .sheet_layout_meta(sheet_idx)
                .and_then(|l| l.max_occupied_col)
                .unwrap_or(0),
            NativeBackend::Ods(odf_mu) => odf_mu
                .lock()
                .ok()
                .and_then(|o| o.sheets.get(sheet_idx).and_then(|s| s.store.max_populated_col))
                .unwrap_or(0),
        }
    }

    pub fn pending_ods_edit_count(&self) -> usize {
        self.pending_ods_edits.lock().unwrap().len()
    }

    pub fn record_projected_window(&self, sheet_idx: usize, r0: u32, r1: u32, c0: u32, c1: u32) {
        self.projected_windows
            .lock()
            .unwrap()
            .insert(sheet_idx, (r0, r1, c0, c1));
    }

    pub fn projected_window(&self, sheet_idx: usize) -> Option<(u32, u32, u32, u32)> {
        self.projected_windows.lock().unwrap().get(&sheet_idx).copied()
    }

    pub fn xlsx_wb(&self) -> Option<&Arc<GearWorkbook>> {
        match &self.backend {
            NativeBackend::Xlsx(wb) => Some(wb),
            NativeBackend::Ods(_) => None,
        }
    }

    pub fn mark_sheet_projected(&self, sheet_idx: usize, load_generation: u64) {
        self.projected_sheets
            .lock()
            .unwrap()
            .insert(sheet_idx, load_generation);
    }

    pub fn is_sheet_projected(&self, sheet_idx: usize, current_generation: u64) -> bool {
        self.projected_sheets
            .lock()
            .unwrap()
            .get(&sheet_idx)
            .is_some_and(|&gen_id| gen_id == current_generation)
    }

    /// Atomically checks if `sheet_idx` needs materialization and claims the in-flight slot
    /// so rapid tab clicking NEVER spawns duplicate background activation tasks!
    pub fn begin_sheet_materialization(&self, sheet_idx: usize) -> bool {
        let needs = match &self.backend {
            NativeBackend::Xlsx(wb) => wb.sheet_state(sheet_idx).is_some_and(|s| {
                !matches!(s.loading, LoadingState::Ready)
                    || !self.is_sheet_projected(sheet_idx, s.load_generation)
            }),
            NativeBackend::Ods(_) => !self.is_sheet_projected(sheet_idx, 1),
        };
        if !needs {
            return false;
        }
        let mut inflight = self.in_flight_sheets.lock().unwrap();
        inflight.insert(sheet_idx)
    }

    pub fn finish_sheet_materialization(&self, sheet_idx: usize) {
        self.in_flight_sheets.lock().unwrap().remove(&sheet_idx);
    }
}

/// Zero-`ibis-calc` production bridge exposing `gear_odf::OdfWorkbook` to `gear_calc::GearCalcEngine` (§10).
#[cfg(not(target_family = "wasm"))]
pub struct OdfWorkbookCalcBridge<'a>(pub &'a gear_odf::OdfWorkbook);

#[cfg(not(target_family = "wasm"))]
impl<'a> EvalDataSource for OdfWorkbookCalcBridge<'a> {
    fn sheet_index_by_name(&self, name: &str) -> Option<usize> {
        self.0
            .sheets
            .iter()
            .position(|s| s.name.eq_ignore_ascii_case(name))
    }

    fn is_sheet_ready(&self, sheet: usize) -> bool {
        sheet < self.0.sheets.len()
    }

    fn get_cell_value(&self, sheet: usize, row: u32, col: u32) -> GearCalcVal {
        let Some(sh) = self.0.sheets.get(sheet) else {
            return GearCalcVal::Blank;
        };
        match sh.store.get_cell(row, col) {
            Some((val, _, _)) => gear_cell_to_calc_value(&val.to_gear_cell_value(None)),
            None => GearCalcVal::Blank,
        }
    }

    fn get_populated_range(
        &self,
        sheet: usize,
        r0: u32,
        c0: u32,
        r1: u32,
        c1: u32,
    ) -> Result<Vec<(u32, u32, GearCalcVal)>, usize> {
        if sheet >= self.0.sheets.len() {
            return Err(sheet);
        }
        let cells = self.0.query_sheet_viewport(sheet, r0, r1, c0, c1);
        Ok(cells
            .into_iter()
            .map(|c| (c.row, c.col, gear_cell_to_calc_value(&c.typed)))
            .collect())
    }
}

/// Zero-`ibis-calc` production bridge exposing `GearWorkbook` to `gear_calc::GearCalcEngine`.
#[cfg(not(target_family = "wasm"))]
pub struct GearWorkbookCalcBridge<'a>(pub &'a GearWorkbook);

#[cfg(not(target_family = "wasm"))]
fn gear_cell_to_calc_value(v: &GearCellValue) -> GearCalcVal {
    match v {
        GearCellValue::Blank => GearCalcVal::Blank,
        GearCellValue::EmptyString => GearCalcVal::EmptyString,
        GearCellValue::Text(s) | GearCellValue::RichText(s) => GearCalcVal::Text(Arc::clone(s)),
        GearCellValue::SharedString { resolved, .. } => GearCalcVal::Text(Arc::clone(resolved)),
        GearCellValue::Number { value, .. } => GearCalcVal::Number(*value),
        GearCellValue::DateSerial { serial, .. } => GearCalcVal::Number(*serial),
        GearCellValue::Boolean(b) => GearCalcVal::Boolean(*b),
        GearCellValue::Error(e) => {
            GearCalcVal::Error(GearCalcError::from_code(e.as_str()).unwrap_or(GearCalcError::Value))
        }
        GearCellValue::Formula { cached, .. } => gear_cell_to_calc_value(cached),
    }
}

#[cfg(not(target_family = "wasm"))]
impl<'a> EvalDataSource for GearWorkbookCalcBridge<'a> {
    fn sheet_index_by_name(&self, name: &str) -> Option<usize> {
        self.0
            .sheet_names()
            .iter()
            .position(|s| s.eq_ignore_ascii_case(name))
    }

    fn is_sheet_ready(&self, sheet: usize) -> bool {
        self.0
            .sheet_state(sheet)
            .is_some_and(|s| s.resident && matches!(s.loading, LoadingState::Ready))
    }

    fn get_cell_value(&self, sheet: usize, row: u32, col: u32) -> GearCalcVal {
        if !self.is_sheet_ready(sheet) {
            return GearCalcVal::PendingDependency(sheet);
        }
        self.0
            .get_cell(sheet, row, col)
            .map(|c| gear_cell_to_calc_value(&c.typed))
            .unwrap_or(GearCalcVal::Blank)
    }

    fn get_populated_range(
        &self,
        sheet: usize,
        r0: u32,
        c0: u32,
        r1: u32,
        c1: u32,
    ) -> Result<Vec<(u32, u32, GearCalcVal)>, usize> {
        if !self.is_sheet_ready(sheet) {
            return Err(sheet);
        }
        let rows = self.0.query_viewport(sheet, r0, r1, c0, c1);
        Ok(rows
            .into_iter()
            .map(|c| (c.row, c.col, gear_cell_to_calc_value(&c.typed)))
            .collect())
    }
}

#[cfg(not(target_family = "wasm"))]
fn calc_val_to_formula_cache(val: &GearCalcVal) -> Option<FormulaCache> {
    match val {
        GearCalcVal::Number(n) => Some(FormulaCache::Number(n.to_string())),
        GearCalcVal::Boolean(b) => Some(FormulaCache::Boolean(*b)),
        GearCalcVal::Text(s) => {
            if s.is_empty() {
                Some(FormulaCache::EmptyString)
            } else {
                Some(FormulaCache::Text(s.to_string()))
            }
        }
        GearCalcVal::EmptyString => Some(FormulaCache::EmptyString),
        GearCalcVal::Blank => Some(FormulaCache::Number("0".to_string())),
        GearCalcVal::Error(e) => Some(FormulaCache::Error(e.as_str().to_string())),
        GearCalcVal::PendingDependency(_) => None,
    }
}

#[cfg(not(target_family = "wasm"))]
fn formula_cache_matches_existing(existing: &GearCellValue, cache: &FormulaCache) -> bool {
    let inner = match existing {
        GearCellValue::Formula { cached, .. } => cached.as_ref(),
        other => other,
    };
    match (inner, cache) {
        (GearCellValue::Number { value, .. }, FormulaCache::Number(s)) => s
            .parse::<f64>()
            .map(|b| value.to_bits() == b.to_bits())
            .unwrap_or(false),
        (GearCellValue::Boolean(a), FormulaCache::Boolean(b)) => a == b,
        (GearCellValue::EmptyString, FormulaCache::EmptyString) => true,
        (GearCellValue::Text(a), FormulaCache::Text(b)) => a.as_ref() == b.as_str(),
        (GearCellValue::Error(a), FormulaCache::Error(b)) => a.as_str() == b.as_str(),
        _ => false,
    }
}

/// Evaluates supported formulas on `sheet_idx` via independent `GearCalcEngine`, updating
/// typed `FormulaCache` values in `GearWorkbook` while preserving unsupported / `PendingDependency` formulas!
#[cfg(not(target_family = "wasm"))]
pub fn recalculate_sheet_with_gear_calc(
    wb: &GearWorkbook,
    calc: &GearCalcEngine,
    sheet_idx: usize,
) -> usize {
    let Some(max_r) = wb.max_occupied_row(sheet_idx) else {
        return 0;
    };
    let bridge = GearWorkbookCalcBridge(wb);
    let cells = wb.query_viewport_rows(sheet_idx, 0, max_r);
    let mut updated = 0usize;

    for cell in cells {
        let Some(ref expr) = cell.formula else {
            continue;
        };
        let val = calc.evaluate_formula(&bridge, sheet_idx, cell.row, cell.col, expr);
        // Never overwrite valid cached value with PendingDependency or unsupported `#NAME?`!
        if matches!(
            val,
            GearCalcVal::PendingDependency(_) | GearCalcVal::Error(GearCalcError::Name)
        ) {
            continue;
        }
        let Some(cache) = calc_val_to_formula_cache(&val) else {
            continue;
        };
        if formula_cache_matches_existing(&cell.typed, &cache) {
            continue;
        }
        let _ = wb.apply_cell_patch(
            sheet_idx,
            CellPatch {
                row: cell.row,
                col: cell.col,
                value: CellPatchValue::TypedFormula {
                    formula: expr.clone(),
                    cache,
                },
                style_override: Some(cell.style_idx),
            },
        );
        updated += 1;
    }
    updated
}

#[cfg(not(target_family = "wasm"))]
fn map_color(c: &ColorRef, theme: &ThemePalette) -> Option<Rgb> {
    theme.resolve_color(c).map(Rgb)
}

#[cfg(not(target_family = "wasm"))]
fn project_styles(reg: &StyleRegistry, theme: &ThemePalette) -> Vec<CellStyle> {
    if reg.cell_xfs.is_empty() {
        return vec![CellStyle::default()];
    }
    reg.cell_xfs
        .iter()
        .enumerate()
        .map(|(idx, xf)| {
            let mut st = CellStyle::default();
            st.xf = Some(idx as u32);
            if let Some(code) = reg.num_fmt_code_for_xf(idx as u32) {
                st.number_format = code.to_string();
            }
            if let Some(f) = reg.font_for_xf(idx as u32) {
                if let Some(ref name) = f.name {
                    st.font = Some(name.clone());
                }
                if let Some(sz) = f.size_pt {
                    st.font_size = (sz * 100.0).round() as u32;
                }
                st.bold = f.bold;
                st.italic = f.italic;
                st.underline = if f.underline {
                    CellUnderline::Single
                } else {
                    CellUnderline::None
                };
                st.strike = f.strike;
                if let Some(ref col) = f.color {
                    if let Some(rgb) = map_color(col, theme) {
                        st.color = rgb;
                    }
                }
            }
            if let Some(fl) = reg.fill_for_xf(idx as u32) {
                if fl.pattern_type.as_deref() == Some("solid") {
                    if let Some(ref fg) = fl.fg_color {
                        if let Some(rgb) = map_color(fg, theme) {
                            st.fill = Some(rgb);
                        }
                    }
                }
            }
            if let Some(b) = reg.border_for_xf(idx as u32) {
                let map_side = |s: &Option<gear_spreadsheet::BorderSideSpec>| -> Option<Border> {
                    let s = s.as_ref()?;
                    let line = BorderLine::from_ooxml(&s.style).unwrap_or(BorderLine::Thin);
                    let color = s
                        .color
                        .as_ref()
                        .and_then(|c| map_color(c, theme))
                        .unwrap_or(Rgb(0x000000));
                    Some(Border { line, color })
                };
                st.left = map_side(&b.left);
                st.right = map_side(&b.right);
                st.top = map_side(&b.top);
                st.bottom = map_side(&b.bottom);
            }
            if let Some(ref al) = xf.alignment {
                st.align = match al.horizontal.as_deref() {
                    Some("left") => CellAlign::Left,
                    Some("center") => CellAlign::Center,
                    Some("right") => CellAlign::Right,
                    Some("justify") => CellAlign::Justify,
                    Some("distributed") => CellAlign::Distributed,
                    Some("fill") => CellAlign::Fill,
                    Some("centerContinuous") => CellAlign::CenterAcross,
                    _ => CellAlign::General,
                };
                if let Some(v) = al.vertical.as_deref() {
                    st.vertical = match v {
                        "top" => CellVerticalAlign::Top,
                        "center" => CellVerticalAlign::Center,
                        "justify" => CellVerticalAlign::Justify,
                        "distributed" => CellVerticalAlign::Distributed,
                        _ => CellVerticalAlign::Bottom,
                    };
                    st.vertical_set = true;
                }
                st.wrap = al.wrap_text;
                st.indent = al.indent;
            }
            st
        })
        .collect()
}

#[cfg(not(target_family = "wasm"))]
fn map_gear_value(
    wb: &GearWorkbook,
    cell: &StreamedCell,
    typed: &GearCellValue,
) -> (ModelCellValue, CellKind, String) {
    match typed {
        GearCellValue::Blank => (ModelCellValue::Empty, CellKind::Empty, String::new()),
        GearCellValue::EmptyString => (
            ModelCellValue::Text(String::new()),
            CellKind::Text,
            String::new(),
        ),
        GearCellValue::Text(s) | GearCellValue::RichText(s) => (
            ModelCellValue::Text(s.to_string()),
            CellKind::Text,
            s.to_string(),
        ),
        GearCellValue::SharedString { resolved, .. } => (
            ModelCellValue::Text(resolved.to_string()),
            CellKind::Text,
            resolved.to_string(),
        ),
        GearCellValue::Number { value, .. } => {
            let display = wb.format_cell_display(cell);
            (ModelCellValue::Number(*value), CellKind::Number, display)
        }
        GearCellValue::DateSerial { serial, .. } => {
            let display = wb.format_cell_display(cell);
            (ModelCellValue::Number(*serial), CellKind::Number, display)
        }
        GearCellValue::Boolean(b) => (
            ModelCellValue::Bool(*b),
            CellKind::Boolean,
            if *b { "TRUE" } else { "FALSE" }.to_string(),
        ),
        GearCellValue::Error(e) => {
            let err = match e.as_str() {
                "#NULL!" => ModelCellError::Null,
                "#DIV/0!" => ModelCellError::Div0,
                "#VALUE!" => ModelCellError::Value,
                "#REF!" => ModelCellError::Ref,
                "#NAME?" => ModelCellError::Name,
                "#NUM!" => ModelCellError::Num,
                "#N/A" => ModelCellError::NA,
                _ => ModelCellError::Value,
            };
            (
                ModelCellValue::Error(err),
                CellKind::Error,
                e.as_str().to_string(),
            )
        }
        GearCellValue::Formula { cached, .. } => map_gear_value(wb, cell, cached),
    }
}

#[cfg(not(target_family = "wasm"))]
fn streamed_to_sheet_cell(wb: &GearWorkbook, c: &StreamedCell, style_count: usize) -> SheetCell {
    let (value, kind, text) = map_gear_value(wb, c, &c.typed);
    let style = if (c.style_idx as usize) < style_count {
        c.style_idx
    } else {
        0
    };
    SheetCell {
        row: c.row,
        column: c.col,
        value,
        text,
        kind,
        formula: c.formula.clone(),
        style,
        phonetic: None,
        runs: None,
    }
}

#[cfg(not(target_family = "wasm"))]
pub fn build_sheet_from_native(
    wb: &GearWorkbook,
    cells: &[StreamedCell],
    layout: &WorksheetLayoutMeta,
) -> Sheet {
    let theme = wb.theme();
    let styles = project_styles(&wb.styles(), &theme);
    let style_count = styles.len();

    let default_col_emu = ((layout.default_col_width_chars * 7.5).max(16.0) as i64) * EMU_PER_POINT;
    let default_row_emu = (layout.default_row_height_pt.max(8.0).round() as i64) * EMU_PER_POINT;

    // Logical geometry: allocate explicit `rows`/`columns` ONLY up to custom-sized indices
    // (never pre-allocating 65,536 default rows or 16,384 default columns on every viewport swap).
    // Rows/columns beyond explicit arrays extrapolate via `default_row` / `default_column` in
    // `sheet_view.rs` and `sync_native_viewport_on_scroll()` up to 1,048,576 x 16,384.
    let explicit_rows = layout
        .rows
        .keys()
        .copied()
        .map(|r| r as usize + 1)
        .max()
        .unwrap_or(0)
        .clamp(100, 65_536);
    let explicit_cols = layout
        .cols
        .keys()
        .copied()
        .map(|c| c as usize + 1)
        .max()
        .unwrap_or(0)
        .clamp(26, 256);

    let mut columns = vec![default_col_emu; explicit_cols];
    for (&col_idx, cm) in &layout.cols {
        if (col_idx as usize) < columns.len() {
            if cm.hidden {
                columns[col_idx as usize] = 0;
            } else if let Some(w) = cm.width_chars {
                columns[col_idx as usize] = ((w * 7.5).max(8.0) as i64) * EMU_PER_POINT;
            }
        }
    }

    let mut rows = vec![default_row_emu; explicit_rows];
    for (&row_idx, rm) in &layout.rows {
        if (row_idx as usize) < rows.len() {
            if rm.hidden {
                rows[row_idx as usize] = 0;
            } else if let Some(h) = rm.height_pt {
                rows[row_idx as usize] = (h.max(1.0).round() as i64) * EMU_PER_POINT;
            }
        }
    }

    let merges: Vec<CellRange> = layout
        .merges
        .iter()
        .map(|m| CellRange {
            first_row: m.r0,
            first_column: m.c0,
            last_row: m.r1,
            last_column: m.c1,
        })
        .collect();

    let frozen = layout
        .freeze_pane
        .filter(|fp| fp.frozen_rows > 0 || fp.frozen_cols > 0)
        .map(|fp| (fp.frozen_rows, fp.frozen_cols));

    let mut model_cells: Vec<SheetCell> = cells
        .iter()
        .map(|c| streamed_to_sheet_cell(wb, c, style_count))
        .collect();
    // `sheet_view.rs::layout()` uses `partition_point(|c| c.row < from)` which requires sorted rows.
    if !model_cells.is_sorted_by_key(|c| (c.row, c.column)) {
        model_cells.sort_unstable_by_key(|c| (c.row, c.column));
    }

    Sheet {
        columns,
        rows,
        default_column: default_col_emu,
        default_row: default_row_emu,
        cells: model_cells.into(),
        styles,
        merges,
        frozen,
        grid_lines: layout.show_gridlines,
        headings: true,
        show_ruler: true,
        ..Sheet::default()
    }
}

#[cfg(not(target_family = "wasm"))]
fn build_sheet_from_cells_and_styles(
    styles_reg: &StyleRegistry,
    theme: &ThemePalette,
    cells: &[StreamedCell],
    layout: &WorksheetLayoutMeta,
    format_display: impl Fn(&StreamedCell) -> String,
) -> Sheet {
    let styles = project_styles(styles_reg, theme);
    let style_count = styles.len();

    let default_col_emu = ((layout.default_col_width_chars * 7.5).max(16.0) as i64) * EMU_PER_POINT;
    let default_row_emu = (layout.default_row_height_pt.max(8.0).round() as i64) * EMU_PER_POINT;

    // Logical geometry: allocate explicit `rows`/`columns` ONLY up to custom-sized indices;
    // rows/columns beyond explicit arrays extrapolate via `default_row` / `default_column` in
    // `sheet_view.rs` and `sync_native_viewport_on_scroll()` up to 1,048,576 x 16,384.
    let explicit_rows = layout
        .rows
        .keys()
        .copied()
        .map(|r| r as usize + 1)
        .max()
        .unwrap_or(0)
        .clamp(100, 65_536);
    let explicit_cols = layout
        .cols
        .keys()
        .copied()
        .map(|c| c as usize + 1)
        .max()
        .unwrap_or(0)
        .clamp(26, 256);

    let mut columns = vec![default_col_emu; explicit_cols];
    for (&col_idx, cm) in &layout.cols {
        if (col_idx as usize) < columns.len() {
            if cm.hidden {
                columns[col_idx as usize] = 0;
            } else if let Some(w) = cm.width_chars {
                columns[col_idx as usize] = ((w * 7.5).max(8.0) as i64) * EMU_PER_POINT;
            }
        }
    }

    let mut rows = vec![default_row_emu; explicit_rows];
    for (&row_idx, rm) in &layout.rows {
        if (row_idx as usize) < rows.len() {
            if rm.hidden {
                rows[row_idx as usize] = 0;
            } else if let Some(h) = rm.height_pt {
                rows[row_idx as usize] = (h.max(1.0).round() as i64) * EMU_PER_POINT;
            }
        }
    }

    let merges: Vec<CellRange> = layout
        .merges
        .iter()
        .map(|m| CellRange {
            first_row: m.r0,
            first_column: m.c0,
            last_row: m.r1,
            last_column: m.c1,
        })
        .collect();

    let frozen = layout
        .freeze_pane
        .filter(|fp| fp.frozen_rows > 0 || fp.frozen_cols > 0)
        .map(|fp| (fp.frozen_rows, fp.frozen_cols));

    let mut model_cells: Vec<SheetCell> = cells
        .iter()
        .map(|c| {
            let (value, kind, text) = map_gear_value_with(&format_display, c, &c.typed);
            let style = if (c.style_idx as usize) < style_count {
                c.style_idx
            } else {
                0
            };
            SheetCell {
                row: c.row,
                column: c.col,
                value,
                text,
                kind,
                formula: c.formula.clone(),
                style,
                phonetic: None,
                runs: None,
            }
        })
        .collect();
    if !model_cells.is_sorted_by_key(|c| (c.row, c.column)) {
        model_cells.sort_unstable_by_key(|c| (c.row, c.column));
    }

    Sheet {
        columns,
        rows,
        default_column: default_col_emu,
        default_row: default_row_emu,
        cells: model_cells.into(),
        styles,
        merges,
        frozen,
        grid_lines: layout.show_gridlines,
        headings: true,
        show_ruler: true,
        ..Sheet::default()
    }
}

#[cfg(not(target_family = "wasm"))]
fn map_gear_value_with(
    format_display: &impl Fn(&StreamedCell) -> String,
    cell: &StreamedCell,
    typed: &GearCellValue,
) -> (ModelCellValue, CellKind, String) {
    match typed {
        GearCellValue::Blank => (ModelCellValue::Empty, CellKind::Empty, String::new()),
        GearCellValue::EmptyString => (
            ModelCellValue::Text(String::new()),
            CellKind::Text,
            String::new(),
        ),
        GearCellValue::Text(s) | GearCellValue::RichText(s) => (
            ModelCellValue::Text(s.to_string()),
            CellKind::Text,
            s.to_string(),
        ),
        GearCellValue::SharedString { resolved, .. } => (
            ModelCellValue::Text(resolved.to_string()),
            CellKind::Text,
            resolved.to_string(),
        ),
        GearCellValue::Number { value, .. } => {
            let display = format_display(cell);
            (ModelCellValue::Number(*value), CellKind::Number, display)
        }
        GearCellValue::DateSerial { serial, .. } => {
            let display = format_display(cell);
            (ModelCellValue::Number(*serial), CellKind::Number, display)
        }
        GearCellValue::Boolean(b) => (
            ModelCellValue::Bool(*b),
            CellKind::Boolean,
            if *b { "TRUE" } else { "FALSE" }.to_string(),
        ),
        GearCellValue::Error(e) => {
            let err = match e.as_str() {
                "#NULL!" => ModelCellError::Null,
                "#DIV/0!" => ModelCellError::Div0,
                "#VALUE!" => ModelCellError::Value,
                "#REF!" => ModelCellError::Ref,
                "#NAME?" => ModelCellError::Name,
                "#NUM!" => ModelCellError::Num,
                "#N/A" => ModelCellError::NA,
                _ => ModelCellError::Value,
            };
            (
                ModelCellValue::Error(err),
                CellKind::Error,
                e.as_str().to_string(),
            )
        }
        GearCellValue::Formula { cached, .. } => map_gear_value_with(format_display, cell, cached),
    }
}

/// Direct Native GearODF 1.0 `.ods`/`.ots` open path (ZERO temp `.xlsx`, ZERO DOM!).
///
/// Streams `content.xml` into compressed run-length storage (`1,002,659` trailing empty rows =
/// 0 allocations), projects ONLY Sheet 0 immediately, and activates Sheet 2/3/N asynchronously
/// off the GPUI UI thread when clicked!
#[cfg(not(target_family = "wasm"))]
pub fn try_open_native_ods(path: &Path) -> Option<Result<crate::read_file::Loaded, String>> {
    let ext = path.extension().and_then(|e| e.to_str())?;
    if !(ext.eq_ignore_ascii_case("ods") || ext.eq_ignore_ascii_case("ots")) {
        return None;
    }

    let t0 = crate::clock::Instant::now();
    let odf = match gear_odf::OdfWorkbook::open(path) {
        Ok(w) => w,
        Err(gear_odf::OdfError::Encrypted(_)) => {
            // Encrypted ODS falls back safely to legacy password-decryption path (§9).
            log::info!(
                "GearODF 1.2: encrypted ODS detected for {}; routing to legacy decryption",
                path.display()
            );
            return None;
        }
        Err(
            e @ (gear_odf::OdfError::ResourceLimit(_)
            | gear_odf::OdfError::ArithmeticOverflow(_)
            | gear_odf::OdfError::OutOfBounds(_)),
        ) => {
            // P0 Safety (§9): NEVER fall back to full-DOM legacy parser on resource/memory limits!
            log::error!(
                "GearODF 1.2: refusing unsafe legacy DOM fallback for {} after resource limit: {e}",
                path.display()
            );
            return Some(Err(format!(
                "Cannot open ODS safely within resource limits: {e}"
            )));
        }
        Err(e) => {
            log::warn!(
                "GearODF 1.2 native open skipped for {}: {e}; falling back to legacy",
                path.display()
            );
            return None;
        }
    };

    if odf.sheets.is_empty() {
        return None;
    }

    let sheet_count = odf.sheets.len();
    let active_idx = odf.first_visible_sheet_index();
    let col_w = 64 * EMU_PER_POINT;
    let row_h = 15 * EMU_PER_POINT;
    let theme = ThemePalette::default();
    let mut presentation = Presentation::empty(EmuSize::new(1, 1));
    let mut wb_sheets = Vec::with_capacity(sheet_count);
    let mut initial_window = (0u32, 0u32, 0u32, 0u32);

    for idx in 0..sheet_count {
        let sh = &odf.sheets[idx];
        let sheet = if idx == active_idx {
            let max_r = sh.store.max_populated_row.unwrap_or(0);
            let max_c = sh.store.max_populated_col.unwrap_or(25).max(25);
            let win_r1 = max_r.min(NATIVE_VIEWPORT_WINDOW_ROWS - 1);
            let win_c1 = max_c.min(NATIVE_VIEWPORT_WINDOW_COLS - 1);
            initial_window = (0, win_r1, 0, win_c1);
            let cells = odf.query_sheet_viewport(idx, 0, win_r1, 0, win_c1);
            build_sheet_from_cells_and_styles(
                &odf.gear_styles,
                &theme,
                &cells,
                &sh.layout,
                |c| c.raw_value.clone(),
            )
        } else {
            // Unprojected placeholder sheet — materialized asynchronously on tab click!
            Sheet {
                columns: vec![col_w; 26],
                rows: vec![row_h; 100],
                grid_lines: true,
                headings: true,
                show_ruler: true,
                ..Sheet::default()
            }
        };

        let mut slide = Slide::new(presentation.new_slide_id());
        slide.name = Some(sh.name.clone());
        slide.size = Some(EmuSize::new(1, 1));
        let logical_rows_h = ((sh.store.max_populated_row.unwrap_or(99) as i64) + 100) * row_h;
        let logical_cols_w = ((sh.store.max_populated_col.unwrap_or(25) as i64) + 26) * col_w;
        let frame_w = sheet.columns.iter().sum::<i64>().max(logical_cols_w);
        let frame_h = sheet.rows.iter().sum::<i64>().max(logical_rows_h);
        let frame = EmuRect::new(0, 0, frame_w, frame_h);
        let slide_id = slide.id;
        let shape = Shape {
            id: presentation.new_shape_id(),
            frame,
            rotation: 0,
            flip_h: false,
            flip_v: false,
            kind: ShapeKind::Sheet(Arc::new(sheet)),
            floating: None,
        };
        slide.shapes.push(shape);
        presentation.slides.push(slide);

        let state = match sh.visibility {
            WorksheetVisibility::Visible => SheetState::Visible,
            WorksheetVisibility::Hidden => SheetState::Hidden,
            WorksheetVisibility::VeryHidden => SheetState::VeryHidden,
        };
        wb_sheets.push(WorkbookSheet {
            name: sh.name.clone(),
            state,
            slide: Some(slide_id),
            hidden: None,
            other: false,
        });
    }

    presentation.workbook = Some(Arc::new(Workbook {
        sheets: wb_sheets,
        ..Default::default()
    }));

    let metrics = odf.metrics.clone();
    let session = Arc::new(NativeWorkbookSession::new_ods(odf));
    session.mark_sheet_projected(active_idx, 1);
    session.record_projected_window(
        active_idx,
        initial_window.0,
        initial_window.1,
        initial_window.2,
        initial_window.3,
    );

    let blank = match ibis_formats::blank_file(ibis_formats::Kind::Workbook) {
        Ok(b) => b,
        Err(e) => return Some(Err(e.to_string())),
    };
    let source = match ibis_formats::open(blank) {
        Ok(o) => Arc::new(o.source),
        Err(e) => return Some(Err(e.to_string())),
    };

    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    eprintln!(
        "GearOffice timing: direct native GearODF 1.0 open (ZERO temp XLSX, ZERO DOM): {elapsed_ms:.1} ms ({} sheets, {} populated cells, {} row spans)",
        metrics.sheet_count, metrics.total_populated_cells, metrics.total_row_spans
    );

    Some(Ok(crate::read_file::Loaded {
        presentation,
        source,
        password: None,
        jtd_original: None,
        jtd_gallery: false,
        csv_stream: None,
        lazy_workbook: None,
        native_session: Some(session),
        native_backend_active: true,
    }))
}

/// Attempts to open an `.xlsx`/`.xlsm` workbook via the independent native `GearWorkbook`
/// engine WITHOUT reading the full file via `std::fs::read`.
#[cfg(not(target_family = "wasm"))]
pub fn try_open_native_xlsx(path: &Path) -> Option<Result<crate::read_file::Loaded, String>> {
    let ext = path.extension().and_then(|e| e.to_str())?;
    if !(ext.eq_ignore_ascii_case("xlsx") || ext.eq_ignore_ascii_case("xlsm")) {
        return None;
    }

    let t0 = crate::clock::Instant::now();
    let wb = match GearWorkbook::open(path, 256 * 1024 * 1024) {
        Ok(w) => w,
        Err(e) => {
            log::debug!(
                "GearSpreadsheet native open skipped for {}: {e}",
                path.display()
            );
            return None;
        }
    };

    let cap = wb.probe_native_capability();
    if !cap.eligible_for_native {
        log::info!(
            "GearSpreadsheet native path bypassed for {}: {}",
            path.display(),
            cap.reason
        );
        return None;
    }

    let mut active_idx = wb.active_sheet_index().min(cap.sheet_count.saturating_sub(1));
    if wb
        .sheet_state(active_idx)
        .is_some_and(|s| s.visibility != WorksheetVisibility::Visible)
    {
        active_idx = wb.first_visible_sheet_index();
    }
    let act_metrics = match wb.activate_sheet(active_idx) {
        Ok(m) => m,
        Err(e) => {
            log::warn!(
                "GearSpreadsheet active sheet materialization failed for {}: {e}; falling back to legacy",
                path.display()
            );
            return None;
        }
    };

    if act_metrics.trailing_meta.has_conditional_formatting
        || act_metrics.trailing_meta.has_data_validation
    {
        log::info!(
            "GearSpreadsheet native path bypassed for {}: active sheet uses Conditional Formatting / Data Validation (legacy Presentation path required for full fidelity)",
            path.display()
        );
        return None;
    }

    let wb_arc = Arc::new(wb);
    let session = Arc::new(NativeWorkbookSession::new(Arc::clone(&wb_arc)));

    let col_w = 64 * EMU_PER_POINT;
    let row_h = 15 * EMU_PER_POINT;
    let mut presentation = Presentation::empty(EmuSize::new(1, 1));
    let mut wb_sheets = Vec::with_capacity(cap.sheet_count);

    for idx in 0..cap.sheet_count {
        let snap = wb_arc.sheet_state(idx).unwrap();
        let sheet = if idx == active_idx {
            let max_r = wb_arc.max_occupied_row(idx).unwrap_or(0);
            let layout = wb_arc.sheet_layout_meta(idx).unwrap_or_default();
            let max_c = layout.max_occupied_col.unwrap_or(25).max(25);
            let win_r1 = max_r.min(NATIVE_VIEWPORT_WINDOW_ROWS - 1);
            let win_c1 = max_c.min(NATIVE_VIEWPORT_WINDOW_COLS - 1);
            let cells = wb_arc.query_viewport(idx, 0, win_r1, 0, win_c1);
            session.mark_sheet_projected(idx, snap.load_generation);
            session.record_projected_window(idx, 0, win_r1, 0, win_c1);
            build_sheet_from_native(&wb_arc, &cells, &layout)
        } else {
            // Unloaded placeholder sheet — NOT in `projected_sheets`, so Save can NEVER delete it!
            Sheet {
                columns: vec![col_w; 26],
                rows: vec![row_h; 100],
                grid_lines: true,
                headings: true,
                show_ruler: true,
                ..Sheet::default()
            }
        };

        let mut slide = Slide::new(presentation.new_slide_id());
        slide.name = Some(snap.name.clone());
        slide.size = Some(EmuSize::new(1, 1));
        let max_r_logical = wb_arc.max_occupied_row(idx).unwrap_or(99) as i64;
        let max_c_logical = wb_arc
            .sheet_layout_meta(idx)
            .and_then(|l| l.max_occupied_col)
            .unwrap_or(25) as i64;
        let frame_w = sheet
            .columns
            .iter()
            .sum::<i64>()
            .max((max_c_logical + 26) * col_w);
        let frame_h = sheet
            .rows
            .iter()
            .sum::<i64>()
            .max((max_r_logical + 100) * row_h);
        let frame = EmuRect::new(0, 0, frame_w, frame_h);
        let slide_id = slide.id;
        let shape = Shape {
            id: presentation.new_shape_id(),
            frame,
            rotation: 0,
            flip_h: false,
            flip_v: false,
            kind: ShapeKind::Sheet(Arc::new(sheet)),
            floating: None,
        };
        slide.shapes.push(shape);
        presentation.slides.push(slide);

        let state = match snap.visibility {
            WorksheetVisibility::Visible => SheetState::Visible,
            WorksheetVisibility::Hidden => SheetState::Hidden,
            WorksheetVisibility::VeryHidden => SheetState::VeryHidden,
        };
        wb_sheets.push(WorkbookSheet {
            name: snap.name,
            state,
            slide: Some(slide_id),
            hidden: None,
            other: false,
        });
    }

    presentation.workbook = Some(Arc::new(Workbook {
        sheets: wb_sheets,
        ..Default::default()
    }));

    let blank = match ibis_formats::blank_file(ibis_formats::Kind::Workbook) {
        Ok(b) => b,
        Err(e) => return Some(Err(e.to_string())),
    };
    let source = match ibis_formats::open(blank) {
        Ok(o) => Arc::new(o.source),
        Err(e) => return Some(Err(e.to_string())),
    };

    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    eprintln!(
        "GearOffice timing: native GearSpreadsheet 1.2 + GearCalc 1.1 open (ZERO eager fs::read): {elapsed_ms:.1} ms ({} sheets, active='{}' {} rows)",
        cap.sheet_count, act_metrics.sheet_name, act_metrics.row_count
    );

    Some(Ok(crate::read_file::Loaded {
        presentation,
        source,
        password: None,
        jtd_original: None,
        jtd_gallery: false,
        csv_stream: None,
        lazy_workbook: Some(wb_arc),
        native_session: Some(session),
        native_backend_active: true,
    }))
}

#[cfg(not(target_family = "wasm"))]
pub fn apply_materialized_sheet_to_slide(new_sheet: Sheet, slide: &mut Slide) {
    if let Some(shape) = slide
        .shapes
        .iter_mut()
        .find(|sh| matches!(sh.kind, ShapeKind::Sheet(_)))
    {
        let total_w: ibis_doc_model::Emu = new_sheet.columns.iter().sum();
        let total_h: ibis_doc_model::Emu = new_sheet.rows.iter().sum();
        shape.frame.width = shape.frame.width.max(total_w);
        shape.frame.height = shape.frame.height.max(total_h);
        shape.kind = ShapeKind::Sheet(Arc::new(new_sheet));
    }
}

/// Background worker: activates `sheet_idx` off the UI thread for BOTH XLSX (`GearWorkbook`)
/// and direct native ODS (`gear_odf::OdfWorkbook`) using ONLY a bounded viewport window
/// (`NATIVE_VIEWPORT_WINDOW_ROWS x NATIVE_VIEWPORT_WINDOW_COLS`), NEVER projecting 464,700+ cells!
///
/// Returns `(Sheet, load_generation, applied_window)` WITHOUT mutating `projected_windows` on
/// the background thread — the UI thread MUST call `mark_sheet_projected` and
/// `record_projected_window` together ONLY AFTER `apply_materialized_sheet_to_slide` succeeds!
#[cfg(not(target_family = "wasm"))]
pub fn materialize_native_sheet_session_background(
    session: &NativeWorkbookSession,
    sheet_idx: usize,
) -> Result<Option<(Sheet, u64, (u32, u32, u32, u32))>, String> {
    match &session.backend {
        NativeBackend::Xlsx(wb) => {
            let Some(snap) = wb.sheet_state(sheet_idx) else {
                return Ok(None);
            };
            if !matches!(snap.loading, LoadingState::Ready) {
                wb.activate_sheet(sheet_idx).map_err(|e| e.to_string())?;
            }
            let gen_id = wb
                .sheet_state(sheet_idx)
                .map(|s| s.load_generation)
                .unwrap_or(0);
            let max_r = wb.max_occupied_row(sheet_idx).unwrap_or(0);
            let layout = wb.sheet_layout_meta(sheet_idx).unwrap_or_default();
            let max_c = layout.max_occupied_col.unwrap_or(25).max(25);
            let win_r1 = max_r.min(NATIVE_VIEWPORT_WINDOW_ROWS - 1);
            let win_c1 = max_c.min(NATIVE_VIEWPORT_WINDOW_COLS - 1);
            let cells = wb.query_viewport(sheet_idx, 0, win_r1, 0, win_c1);
            Ok(Some((
                build_sheet_from_native(wb, &cells, &layout),
                gen_id,
                (0, win_r1, 0, win_c1),
            )))
        }
        NativeBackend::Ods(odf_mu) => {
            let odf = odf_mu.lock().map_err(|_| "ODS lock poisoned".to_string())?;
            let Some(sh) = odf.sheets.get(sheet_idx) else {
                return Ok(None);
            };
            let max_r = sh.store.max_populated_row.unwrap_or(0);
            let max_c = sh.store.max_populated_col.unwrap_or(25).max(25);
            let win_r1 = max_r.min(NATIVE_VIEWPORT_WINDOW_ROWS - 1);
            let win_c1 = max_c.min(NATIVE_VIEWPORT_WINDOW_COLS - 1);
            let cells = odf.query_sheet_viewport(sheet_idx, 0, win_r1, 0, win_c1);
            let theme = ThemePalette::default();
            let sheet = build_sheet_from_cells_and_styles(
                &odf.gear_styles,
                &theme,
                &cells,
                &sh.layout,
                |c| c.raw_value.clone(),
            );
            Ok(Some((sheet, 1, (0, win_r1, 0, win_c1))))
        }
    }
}

/// On-demand virtualized viewport slide for scrolling to arbitrary rows/cols (row 20,000, 45,917,
/// 1,048,576, or wide columns) in `< 1 ms` without materializing skipped rows!
///
/// Returns `(new_sheet, applied_window)` WITHOUT recording `projected_window` prematurely — the
/// caller MUST call `session.record_projected_window(...)` ONLY AFTER applying `new_sheet` (§4)!
#[cfg(not(target_family = "wasm"))]
pub fn refresh_native_viewport_window(
    session: &NativeWorkbookSession,
    sheet_idx: usize,
    r0: u32,
    r1: u32,
    c0: u32,
    c1: u32,
) -> Result<Option<(Sheet, (u32, u32, u32, u32))>, String> {
    let clamped_r1 = r1.min(r0.saturating_add(NATIVE_VIEWPORT_WINDOW_ROWS - 1));
    let clamped_c1 = c1.min(c0.saturating_add(NATIVE_VIEWPORT_WINDOW_COLS - 1));
    let win = (r0, clamped_r1, c0, clamped_c1);
    match &session.backend {
        NativeBackend::Xlsx(wb) => {
            let layout = wb.sheet_layout_meta(sheet_idx).unwrap_or_default();
            let cells = wb.query_viewport(sheet_idx, r0, clamped_r1, c0, clamped_c1);
            Ok(Some((build_sheet_from_native(wb, &cells, &layout), win)))
        }
        NativeBackend::Ods(odf_mu) => {
            let odf = odf_mu.lock().map_err(|_| "ODS lock poisoned".to_string())?;
            let Some(sh) = odf.sheets.get(sheet_idx) else {
                return Ok(None);
            };
            let cells = odf.query_sheet_viewport(sheet_idx, r0, clamped_r1, c0, clamped_c1);
            let theme = ThemePalette::default();
            let sheet = build_sheet_from_cells_and_styles(
                &odf.gear_styles,
                &theme,
                &cells,
                &sh.layout,
                |c| c.raw_value.clone(),
            );
            Ok(Some((sheet, win)))
        }
    }
}

/// Flushes any user edits inside the currently projected viewport of `sheet_idx` directly into
/// `NativeWorkbookSession` BEFORE sliding the viewport window or saving (§6 — ZERO LOST EDITS!).
#[cfg(not(target_family = "wasm"))]
pub fn flush_viewport_edits_into_native_session(
    session: &NativeWorkbookSession,
    sheet_idx: usize,
    sheet: &Sheet,
) -> Result<usize, String> {
    let Some((wr0, wr1, wc0, wc1)) = session.projected_window(sheet_idx) else {
        return Ok(0);
    };
    match &session.backend {
        NativeBackend::Ods(odf_mu) => {
            let mut odf = odf_mu.lock().map_err(|_| "ODS lock poisoned".to_string())?;
            let Some(odf_sheet) = odf.sheets.get(sheet_idx) else {
                return Ok(0);
            };
            let mut seen: HashSet<(u32, u32)> = HashSet::with_capacity(sheet.cells.len());
            let mut new_edits: Vec<gear_odf::OdfCellEdit> = Vec::new();

            for cell in sheet.cells.iter() {
                seen.insert((cell.row, cell.column));
                let prev = odf_sheet.store.get_cell(cell.row, cell.column);
                let same = match &prev {
                    Some((prev_val, prev_f, _)) => {
                        let f_same = prev_f.as_deref() == cell.formula.as_deref();
                        let v_same = match (prev_val, &cell.value) {
                            (
                                gear_odf::OdfCellValue::Number { value: a, .. }
                                | gear_odf::OdfCellValue::Percentage { value: a, .. }
                                | gear_odf::OdfCellValue::Currency { value: a, .. },
                                ModelCellValue::Number(b),
                            ) => a.to_bits() == b.to_bits(),
                            (gear_odf::OdfCellValue::Boolean(a), ModelCellValue::Bool(b)) => a == b,
                            (gear_odf::OdfCellValue::Text(a), ModelCellValue::Text(b)) => {
                                a.as_ref() == b.as_str()
                            }
                            (gear_odf::OdfCellValue::Date { iso, .. }, _) => {
                                iso.as_ref() == cell.text.as_str()
                            }
                            _ => prev_val.raw_display_string() == cell.text,
                        };
                        f_same && v_same
                    }
                    None => {
                        cell.formula.is_none()
                            && cell.text.is_empty()
                            && matches!(cell.value, ModelCellValue::Empty)
                    }
                };
                if same {
                    continue;
                }
                let new_val = match &cell.value {
                    ModelCellValue::Empty => gear_odf::OdfCellValue::Blank,
                    ModelCellValue::Number(n) => gear_odf::OdfCellValue::Number {
                        raw: Arc::from(n.to_string()),
                        value: *n,
                    },
                    ModelCellValue::Bool(b) => gear_odf::OdfCellValue::Boolean(*b),
                    ModelCellValue::Error(_) => {
                        gear_odf::OdfCellValue::Error(Arc::from(cell.text.as_str()))
                    }
                    ModelCellValue::Text(s) => gear_odf::OdfCellValue::Text(Arc::from(s.as_str())),
                };
                new_edits.push(gear_odf::OdfCellEdit {
                    sheet_index: sheet_idx,
                    row: cell.row,
                    col: cell.column,
                    value: new_val,
                    formula: cell.formula.clone(),
                });
            }

            // Deletions ONLY strictly inside the projected window `(wr0..=wr1, wc0..=wc1)`!
            for prev_cell in odf.query_sheet_viewport(sheet_idx, wr0, wr1, wc0, wc1) {
                if !seen.contains(&(prev_cell.row, prev_cell.col)) {
                    new_edits.push(gear_odf::OdfCellEdit {
                        sheet_index: sheet_idx,
                        row: prev_cell.row,
                        col: prev_cell.col,
                        value: gear_odf::OdfCellValue::Blank,
                        formula: None,
                    });
                }
            }

            let count = new_edits.len();
            if count > 0 {
                // Atomic batch transaction with full rollback on error: if ANY `set_cell` fails,
                // undo every previously applied mutation in this batch before returning `Err`!
                let mut applied_sheets: Vec<usize> = Vec::with_capacity(count);
                for e in &new_edits {
                    let apply_res = match odf.sheets.get_mut(e.sheet_index) {
                        Some(sh) => sh
                            .store
                            .set_cell(
                                e.row,
                                e.col,
                                e.value.clone(),
                                e.formula.as_deref().map(Arc::from),
                            )
                            .map_err(|err| err.to_string()),
                        None => Err(format!("ODS sheet index {} out of range", e.sheet_index)),
                    };
                    if let Err(err) = apply_res {
                        let mut rollback_failures = 0usize;
                        for &prev_sheet_idx in applied_sheets.iter().rev() {
                            let undone = odf
                                .sheets
                                .get_mut(prev_sheet_idx)
                                .is_some_and(|prev_sh| prev_sh.store.undo());
                            if !undone {
                                rollback_failures += 1;
                            }
                        }
                        if rollback_failures > 0 {
                            return Err(format!(
                                "ODS batch mutation failed ({err}) AND {rollback_failures} rollback undo step(s) failed"
                            ));
                        }
                        return Err(err);
                    }
                    applied_sheets.push(e.sheet_index);
                }
                let mut pending = session.pending_ods_edits.lock().unwrap();
                for e in new_edits {
                    pending.insert((e.sheet_index, e.row, e.col), e);
                }
                session.bump_edit_revision();
            }
            Ok(count)
        }
        NativeBackend::Xlsx(wb) => {
            let mut seen: HashSet<(u32, u32)> = HashSet::with_capacity(sheet.cells.len());
            let mut count = 0usize;
            let mut style_resolver = StyleSyncResolver::new(wb);
            for cell in sheet.cells.iter() {
                seen.insert((cell.row, cell.column));
                let resolved_style = style_resolver.resolve(wb, sheet, cell.style);
                let existing = wb.get_cell(sheet_idx, cell.row, cell.column);
                let same = match &existing {
                    Some(prev) => {
                        let val_same = match (&prev.typed, &cell.value) {
                            (GearCellValue::Number { value: a, .. }, ModelCellValue::Number(b)) => {
                                a.to_bits() == b.to_bits()
                            }
                            (
                                GearCellValue::DateSerial { serial: a, .. },
                                ModelCellValue::Number(b),
                            ) => a.to_bits() == b.to_bits(),
                            (GearCellValue::Boolean(a), ModelCellValue::Bool(b)) => a == b,
                            (GearCellValue::EmptyString, ModelCellValue::Text(b)) => b.is_empty(),
                            (GearCellValue::Blank, ModelCellValue::Empty) => true,
                            _ => {
                                prev.raw_value == cell.text
                                    || wb.format_cell_display(prev) == cell.text
                            }
                        };
                        prev.formula == cell.formula && val_same && prev.style_idx == resolved_style
                    }
                    None => {
                        cell.formula.is_none()
                            && cell.text.is_empty()
                            && matches!(cell.value, ModelCellValue::Empty)
                            && resolved_style == 0
                    }
                };
                if same {
                    continue;
                }
                let patch_val = if let Some(ref f) = cell.formula {
                    let cache = match &cell.value {
                        ModelCellValue::Number(n) => FormulaCache::Number(n.to_string()),
                        ModelCellValue::Bool(b) => FormulaCache::Boolean(*b),
                        ModelCellValue::Text(s) => {
                            if s.is_empty() {
                                FormulaCache::EmptyString
                            } else {
                                FormulaCache::Text(s.clone())
                            }
                        }
                        ModelCellValue::Error(_) => FormulaCache::Error(cell.text.clone()),
                        ModelCellValue::Empty => FormulaCache::Missing,
                    };
                    CellPatchValue::TypedFormula {
                        formula: f.clone(),
                        cache,
                    }
                } else {
                    match &cell.value {
                        ModelCellValue::Empty => CellPatchValue::Clear,
                        ModelCellValue::Number(n) => CellPatchValue::Numeric(n.to_string()),
                        ModelCellValue::Bool(b) => CellPatchValue::Boolean(*b),
                        ModelCellValue::Error(_) => CellPatchValue::Error(cell.text.clone()),
                        ModelCellValue::Text(s) => CellPatchValue::InlineString(s.clone()),
                    }
                };
                wb.apply_cell_patch(
                    sheet_idx,
                    CellPatch {
                        row: cell.row,
                        col: cell.column,
                        value: patch_val,
                        style_override: Some(resolved_style),
                    },
                )
                .map_err(|e| e.to_string())?;
                count += 1;
            }
            if sync_sheet_layout_to_workbook(wb, sheet_idx, sheet) {
                count += 1;
            }
            for prev in wb.query_viewport(sheet_idx, wr0, wr1, wc0, wc1) {
                if !seen.contains(&(prev.row, prev.col)) {
                    wb.apply_cell_patch(
                        sheet_idx,
                        CellPatch {
                            row: prev.row,
                            col: prev.col,
                            value: CellPatchValue::Clear,
                            style_override: None,
                        },
                    )
                    .map_err(|e| e.to_string())?;
                    count += 1;
                }
            }
            if count > 0 {
                session.bump_edit_revision();
            }
            Ok(count)
        }
    }
}

/// Lossless targeted ODS save for a `NativeBackend::Ods` session (§15 & §6).
/// Maps an `ibis_doc_model::Border` to `gear_spreadsheet::styles::BorderSideSpec`.
#[cfg(not(target_family = "wasm"))]
fn model_border_to_spec(b: Option<&Border>) -> Option<gear_spreadsheet::styles::BorderSideSpec> {
    let b = b?;
    let style = match b.line {
        ibis_doc_model::BorderLine::Hair => "hair",
        ibis_doc_model::BorderLine::Thin => "thin",
        ibis_doc_model::BorderLine::Medium => "medium",
        ibis_doc_model::BorderLine::Thick => "thick",
        ibis_doc_model::BorderLine::Double => "double",
        ibis_doc_model::BorderLine::Dashed => "dashed",
        ibis_doc_model::BorderLine::Dotted => "dotted",
        ibis_doc_model::BorderLine::MediumDashed => "mediumDashed",
        ibis_doc_model::BorderLine::DashDot => "dashDot",
        ibis_doc_model::BorderLine::MediumDashDot => "mediumDashDot",
        ibis_doc_model::BorderLine::DashDotDot => "dashDotDot",
        ibis_doc_model::BorderLine::MediumDashDotDot => "mediumDashDotDot",
        ibis_doc_model::BorderLine::SlantDashDot => "slantDashDot",
    };
    Some(gear_spreadsheet::styles::BorderSideSpec {
        style: style.to_string(),
        color: Some(gear_spreadsheet::styles::ColorRef::Rgb(
            0xFF00_0000 | (b.color.0 & 0x00FF_FFFF),
        )),
    })
}

/// Per-pass cached, delta-preserving UI `CellStyle` → `GearWorkbook` `cellXf` resolver.
/// - Computes `project_styles()` ONCE per flush/sync instead of once per cell.
/// - Caches `ui_style_idx -> workbook_xf_idx` in O(1).
/// - When a style derives from an original `xf`, diffs each component (numFmt, font, fill,
///   border, alignment, protection) against the original projected style and re-interns ONLY
///   the modified components, preserving original theme/tint, pattern/gradient fills, diagonal
///   borders, rotation, shrink, and protection untouched!
#[cfg(not(target_family = "wasm"))]
pub struct StyleSyncResolver {
    projected: Vec<CellStyle>,
    cache: std::collections::HashMap<u32, u32>,
}

#[cfg(not(target_family = "wasm"))]
impl StyleSyncResolver {
    pub fn new(wb: &GearWorkbook) -> Self {
        let styles_arc = wb.styles();
        let theme = wb.theme();
        let projected = project_styles(&styles_arc, &theme);
        Self {
            projected,
            cache: std::collections::HashMap::new(),
        }
    }

    pub fn resolve(&mut self, wb: &GearWorkbook, sheet: &Sheet, ui_style_idx: u32) -> u32 {
        if let Some(&cached) = self.cache.get(&ui_style_idx) {
            return cached;
        }
        let resolved = self.resolve_uncached(wb, sheet, ui_style_idx);
        self.cache.insert(ui_style_idx, resolved);
        resolved
    }

    fn resolve_uncached(&self, wb: &GearWorkbook, sheet: &Sheet, ui_style_idx: u32) -> u32 {
        let Some(st) = sheet.styles.get(ui_style_idx as usize) else {
            return 0;
        };
        let styles_arc = wb.styles();
        let orig_xf_count = styles_arc.cell_xfs.len() as u32;
        if let Some(orig_xf) = st.xf
            && orig_xf < orig_xf_count
            && self.projected.get(orig_xf as usize) == Some(st)
        {
            return orig_xf;
        }

        let orig_st = st.xf.and_then(|x| self.projected.get(x as usize));
        let base_xf = st
            .xf
            .and_then(|x| styles_arc.get_xf(x))
            .cloned()
            .unwrap_or_default();
        let base_font = st
            .xf
            .and_then(|x| styles_arc.font_for_xf(x))
            .cloned()
            .unwrap_or_default();

        let num_fmt_changed = orig_st.map_or(!st.number_format.is_empty(), |o| {
            st.number_format != o.number_format
        });
        let font_changed = orig_st.map_or(true, |o| {
            st.font != o.font
                || st.font_size != o.font_size
                || st.bold != o.bold
                || st.italic != o.italic
                || st.underline != o.underline
                || st.strike != o.strike
                || st.color != o.color
                || st.color_theme != o.color_theme
        });
        let fill_changed = orig_st.map_or(true, |o| {
            st.fill != o.fill || st.fill_theme != o.fill_theme || st.pattern != o.pattern
        });
        let border_changed = orig_st.map_or(true, |o| {
            st.left != o.left || st.right != o.right || st.top != o.top || st.bottom != o.bottom
        });
        let align_changed = orig_st.map_or(true, |o| {
            st.align != o.align
                || st.vertical != o.vertical
                || st.vertical_set != o.vertical_set
                || st.wrap != o.wrap
                || st.indent != o.indent
                || st.rotation != o.rotation
                || st.shrink != o.shrink
        });
        let prot_changed = orig_st.map_or(st.unlocked || st.formula_hidden, |o| {
            st.unlocked != o.unlocked || st.formula_hidden != o.formula_hidden
        });

        let font_spec = if font_changed {
            let font_color = if let Some(ref tc) = st.color_theme {
                Some(gear_spreadsheet::styles::ColorRef::Theme {
                    theme: tc.index as u32,
                    tint: tc.tint as f64 / 1_000_000.0,
                })
            } else if orig_st.is_some_and(|o| st.color == o.color && st.color_theme == o.color_theme) {
                base_font.color.clone()
            } else if st.color != Rgb::BLACK || base_font.color.is_some() {
                Some(gear_spreadsheet::styles::ColorRef::Rgb(
                    0xFF00_0000 | (st.color.0 & 0x00FF_FFFF),
                ))
            } else {
                None
            };
            Some(gear_spreadsheet::styles::FontSpec {
                name: st.font.clone().or(base_font.name),
                size_pt: if st.font_size > 0 {
                    Some(st.font_size as f64 / 100.0)
                } else {
                    base_font.size_pt
                },
                bold: st.bold,
                italic: st.italic,
                underline: st.underline != CellUnderline::None,
                strike: st.strike,
                color: font_color,
            })
        } else {
            None
        };

        let fill_spec = if fill_changed {
            Some(if let Some((ref pat, fg, bg)) = st.pattern {
                gear_spreadsheet::styles::FillSpec {
                    pattern_type: Some(pat.clone()),
                    fg_color: Some(gear_spreadsheet::styles::ColorRef::Rgb(
                        0xFF00_0000 | (fg.0 & 0x00FF_FFFF),
                    )),
                    bg_color: Some(gear_spreadsheet::styles::ColorRef::Rgb(
                        0xFF00_0000 | (bg.0 & 0x00FF_FFFF),
                    )),
                }
            } else if let Some(ref tc) = st.fill_theme {
                gear_spreadsheet::styles::FillSpec {
                    pattern_type: Some("solid".to_string()),
                    fg_color: Some(gear_spreadsheet::styles::ColorRef::Theme {
                        theme: tc.index as u32,
                        tint: tc.tint as f64 / 1_000_000.0,
                    }),
                    bg_color: None,
                }
            } else if let Some(rgb) = st.fill {
                gear_spreadsheet::styles::FillSpec {
                    pattern_type: Some("solid".to_string()),
                    fg_color: Some(gear_spreadsheet::styles::ColorRef::Rgb(
                        0xFF00_0000 | (rgb.0 & 0x00FF_FFFF),
                    )),
                    bg_color: None,
                }
            } else {
                gear_spreadsheet::styles::FillSpec {
                    pattern_type: Some("none".to_string()),
                    fg_color: None,
                    bg_color: None,
                }
            })
        } else {
            None
        };

        let border_spec = if border_changed {
            Some(gear_spreadsheet::styles::BorderSpec {
                left: model_border_to_spec(st.left.as_ref()),
                right: model_border_to_spec(st.right.as_ref()),
                top: model_border_to_spec(st.top.as_ref()),
                bottom: model_border_to_spec(st.bottom.as_ref()),
            })
        } else {
            None
        };

        let alignment = if align_changed {
            let horiz = match st.align {
                CellAlign::General => None,
                CellAlign::Left => Some("left".to_string()),
                CellAlign::Center => Some("center".to_string()),
                CellAlign::Right => Some("right".to_string()),
                CellAlign::Fill => Some("fill".to_string()),
                CellAlign::Justify => Some("justify".to_string()),
                CellAlign::CenterAcross => Some("centerContinuous".to_string()),
                CellAlign::Distributed => Some("distributed".to_string()),
            };
            let vert = if st.vertical_set || st.vertical != CellVerticalAlign::Bottom {
                Some(match st.vertical {
                    CellVerticalAlign::Top => "top".to_string(),
                    CellVerticalAlign::Center => "center".to_string(),
                    CellVerticalAlign::Bottom => "bottom".to_string(),
                    CellVerticalAlign::Justify => "justify".to_string(),
                    CellVerticalAlign::Distributed => "distributed".to_string(),
                })
            } else {
                None
            };
            let has_align = horiz.is_some()
                || vert.is_some()
                || st.wrap
                || st.indent > 0
                || st.rotation != 0
                || st.shrink;
            has_align.then(|| gear_spreadsheet::styles::AlignmentSpec {
                horizontal: horiz,
                vertical: vert,
                wrap_text: st.wrap,
                indent: st.indent,
                text_rotation: st.rotation as i32,
                shrink_to_fit: st.shrink,
            })
        } else {
            base_xf.alignment.clone()
        };

        let protection = if prot_changed {
            if st.unlocked || st.formula_hidden {
                Some(gear_spreadsheet::styles::ProtectionSpec {
                    locked: Some(!st.unlocked),
                    hidden: Some(st.formula_hidden),
                })
            } else {
                None
            }
        } else {
            base_xf.protection.clone()
        };

        drop(styles_arc);
        wb.with_styles_mut(|reg| {
            let num_fmt_id = if num_fmt_changed {
                reg.intern_num_fmt(&st.number_format)
            } else {
                base_xf.num_fmt_id
            };
            let font_id = if let Some(fs) = font_spec {
                reg.intern_font(fs)
            } else {
                base_xf.font_id
            };
            let fill_id = if let Some(fl) = fill_spec {
                reg.intern_fill(fl)
            } else {
                base_xf.fill_id
            };
            let border_id = if let Some(bd) = border_spec {
                reg.intern_border(bd)
            } else {
                base_xf.border_id
            };
            let xf = gear_spreadsheet::styles::CellXf {
                num_fmt_id,
                font_id,
                fill_id,
                border_id,
                xf_id: base_xf.xf_id,
                apply_number_format: base_xf.apply_number_format || num_fmt_id != 0,
                apply_font: base_xf.apply_font || font_id != 0,
                apply_fill: base_xf.apply_fill || fill_id != 0,
                apply_border: base_xf.apply_border || border_id != 0,
                apply_alignment: base_xf.apply_alignment || alignment.is_some(),
                alignment,
                protection,
            };
            reg.intern_cell_xf(xf)
        })
    }
}

/// **P0 Semantic Style Mapper (`Presentation CellStyle` → `GearWorkbook StyleRegistry`)**.
#[cfg(not(target_family = "wasm"))]
pub fn resolve_model_style_to_workbook_xf(
    wb: &GearWorkbook,
    sheet: &Sheet,
    ui_style_idx: u32,
) -> u32 {
    let mut resolver = StyleSyncResolver::new(wb);
    resolver.resolve(wb, sheet, ui_style_idx)
}

/// Syncs edited row heights, hidden rows, column widths, hidden columns, and merge ranges
/// from the UI `Sheet` into `GearWorkbook`'s versioned `WorksheetChangeSet`.
#[cfg(not(target_family = "wasm"))]
fn sync_sheet_layout_to_workbook(wb: &GearWorkbook, sheet_idx: usize, sheet: &Sheet) -> bool {
    let mut changed = false;
    let layout = wb.sheet_layout_meta(sheet_idx).unwrap_or_default();
    let default_col_emu = ((layout.default_col_width_chars * 7.5).max(16.0) as i64) * EMU_PER_POINT;
    let default_row_emu = (layout.default_row_height_pt.max(8.0).round() as i64) * EMU_PER_POINT;

    for (r_idx, &emu) in sheet.rows.iter().enumerate() {
        let r = r_idx as u32;
        let orig = layout.rows.get(&r);
        let orig_hidden = orig.is_some_and(|m| m.hidden);
        let orig_emu = if orig_hidden {
            0
        } else if let Some(h) = orig.and_then(|m| m.height_pt) {
            (h.max(1.0).round() as i64) * EMU_PER_POINT
        } else {
            default_row_emu
        };
        if (emu - orig_emu).abs() >= EMU_PER_POINT {
            let patch = if emu == 0 {
                gear_spreadsheet::changeset::RowLayoutPatch {
                    height_pt: None,
                    hidden: Some(true),
                }
            } else {
                gear_spreadsheet::changeset::RowLayoutPatch {
                    height_pt: Some((emu as f64 / EMU_PER_POINT as f64).max(1.0)),
                    hidden: if orig_hidden { Some(false) } else { None },
                }
            };
            if wb.set_row_layout_patch(sheet_idx, r, patch).is_ok() {
                changed = true;
            }
        }
    }

    for (c_idx, &emu) in sheet.columns.iter().enumerate() {
        let c = c_idx as u32;
        let orig = layout.cols.get(&c);
        let orig_hidden = orig.is_some_and(|m| m.hidden);
        let orig_emu = if orig_hidden {
            0
        } else if let Some(w) = orig.and_then(|m| m.width_chars) {
            ((w * 7.5).max(8.0) as i64) * EMU_PER_POINT
        } else {
            default_col_emu
        };
        if (emu - orig_emu).abs() >= EMU_PER_POINT {
            let patch = if emu == 0 {
                gear_spreadsheet::changeset::ColLayoutPatch {
                    width_chars: None,
                    hidden: Some(true),
                }
            } else {
                gear_spreadsheet::changeset::ColLayoutPatch {
                    width_chars: Some(((emu as f64 / EMU_PER_POINT as f64) / 7.5).max(1.0)),
                    hidden: if orig_hidden { Some(false) } else { None },
                }
            };
            if wb.set_col_layout_patch(sheet_idx, c, patch).is_ok() {
                changed = true;
            }
        }
    }

    let new_merges: Vec<gear_spreadsheet::metadata::MergeRange> = sheet
        .merges
        .iter()
        .map(|m| gear_spreadsheet::metadata::MergeRange {
            r0: m.first_row,
            c0: m.first_column,
            r1: m.last_row,
            c1: m.last_column,
        })
        .collect();
    if new_merges != layout.merges && wb.set_merges_override(sheet_idx, new_merges).is_ok() {
        changed = true;
    }

    changed
}


/// Lossless targeted ODS save for a `NativeBackend::Ods` session (§15 & §6).
/// Flushes any pending edits in currently projected viewports, merges all accumulated
/// cross-viewport `pending_ods_edits`, saves transactionally, and clears pending edits ONLY on success!
#[cfg(not(target_family = "wasm"))]
pub fn save_native_ods_session(
    session: &NativeWorkbookSession,
    presentation: &Presentation,
    dst_path: &Path,
) -> Result<(), String> {
    let NativeBackend::Ods(ref odf_mu) = session.backend else {
        return Err("Session is not a native ODS workbook".to_string());
    };
    for (sheet_idx, slide) in presentation.slides.iter().enumerate() {
        if !session.is_sheet_projected(sheet_idx, 1) {
            continue;
        }
        if let Some(sheet) = slide.shapes.iter().find_map(|sh| {
            if let ShapeKind::Sheet(s) = &sh.kind {
                Some(s)
            } else {
                None
            }
        }) {
            flush_viewport_edits_into_native_session(session, sheet_idx, sheet)?;
        }
    }

    // Immutable snapshot of pending edits for transactional save (§5):
    // NEVER clear concurrent edits that arrive while disk streaming save is in progress!
    let saved_snapshot: Vec<((usize, u32, u32), gear_odf::OdfCellEdit)> = session
        .pending_ods_edits
        .lock()
        .unwrap()
        .iter()
        .map(|(&k, v)| (k, v.clone()))
        .collect();
    let edits: Vec<gear_odf::OdfCellEdit> = saved_snapshot.iter().map(|(_, v)| v.clone()).collect();

    let src_path = {
        let odf = odf_mu.lock().map_err(|_| "ODS lock poisoned".to_string())?;
        odf.source_path.clone()
    };

    gear_odf::patch_ods_cells_transactional(&src_path, dst_path, &edits, None)
        .map_err(|e| e.to_string())?;

    // Remove ONLY the exact saved entries (retaining any newer concurrent mutation) & rebind source_path!
    {
        let mut pending = session.pending_ods_edits.lock().unwrap();
        for (key, saved_edit) in saved_snapshot {
            let matches_saved = pending.get(&key).is_some_and(|cur| {
                cur.value == saved_edit.value && cur.formula == saved_edit.formula
            });
            if matches_saved {
                pending.remove(&key);
            }
        }
    }
    if let Ok(mut odf) = odf_mu.lock() {
        odf.source_path = dst_path.to_path_buf();
    }
    Ok(())
}

/// Serializes the active native workbook session (`.xlsx`/`.xlsm` or `.ods`) into a complete,
/// non-destructive byte buffer suitable for Print (`Ctrl+P`), PDF export, PNG/HTML export,
/// or temporary copy — WITHOUT altering source binding, `saved_revision`, or dirty state.
#[cfg(not(target_family = "wasm"))]
pub fn export_native_session_bytes(
    session: &NativeWorkbookSession,
    presentation: &Presentation,
) -> Result<Vec<u8>, String> {
    static EXPORT_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let seq = EXPORT_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    match &session.backend {
        NativeBackend::Xlsx(wb) => {
            sync_and_recalc_native_session(session, presentation)?;
            let tmp_path = std::env::temp_dir().join(format!(
                "gearoffice-native-export-{}-{seq}.xlsx",
                std::process::id()
            ));
            let save_res = wb.save_lossless_with_mode(&tmp_path, gear_spreadsheet::SaveMode::ExportCopy);
            if let Err(err) = save_res {
                let _ = std::fs::remove_file(&tmp_path);
                return Err(err.to_string());
            }
            let bytes = std::fs::read(&tmp_path).map_err(|e| e.to_string());
            let _ = std::fs::remove_file(&tmp_path);
            bytes
        }
        NativeBackend::Ods(odf_mu) => {
            for (sheet_idx, slide) in presentation.slides.iter().enumerate() {
                if !session.is_sheet_projected(sheet_idx, 1) {
                    continue;
                }
                if let Some(sheet) = slide.shapes.iter().find_map(|sh| {
                    if let ShapeKind::Sheet(s) = &sh.kind {
                        Some(s)
                    } else {
                        None
                    }
                }) {
                    flush_viewport_edits_into_native_session(session, sheet_idx, sheet)?;
                }
            }
            let edits: Vec<gear_odf::OdfCellEdit> = session
                .pending_ods_edits
                .lock()
                .map_err(|_| "ODS pending edits lock poisoned".to_string())?
                .values()
                .cloned()
                .collect();
            let src_path = {
                let odf = odf_mu.lock().map_err(|_| "ODS lock poisoned".to_string())?;
                odf.source_path.clone()
            };
            let tmp_path = std::env::temp_dir().join(format!(
                "gearoffice-native-export-{}-{seq}.ods",
                std::process::id()
            ));
            if let Err(err) = gear_odf::patch_ods_cells_transactional(&src_path, &tmp_path, &edits, None) {
                let _ = std::fs::remove_file(&tmp_path);
                return Err(err.to_string());
            }
            let bytes = std::fs::read(&tmp_path).map_err(|e| e.to_string());
            let _ = std::fs::remove_file(&tmp_path);
            bytes
        }
    }
}

/// Background worker: activates `sheet_idx` off the UI thread and returns `(Sheet, load_generation)`.
#[cfg(not(target_family = "wasm"))]
pub fn materialize_native_sheet_background(
    wb: &GearWorkbook,
    sheet_idx: usize,
) -> Result<Option<(Sheet, u64)>, String> {
    let Some(snap) = wb.sheet_state(sheet_idx) else {
        return Ok(None);
    };
    if !matches!(snap.loading, LoadingState::Ready) {
        wb.activate_sheet(sheet_idx).map_err(|e| e.to_string())?;
    }
    let gen_id = wb
        .sheet_state(sheet_idx)
        .map(|s| s.load_generation)
        .unwrap_or(0);
    let max_r = wb.max_occupied_row(sheet_idx).unwrap_or(0);
    let layout = wb.sheet_layout_meta(sheet_idx).unwrap_or_default();
    let max_c = layout.max_occupied_col.unwrap_or(25).max(25);
    let win_r1 = max_r.min(NATIVE_VIEWPORT_WINDOW_ROWS - 1);
    let win_c1 = max_c.min(NATIVE_VIEWPORT_WINDOW_COLS - 1);
    let cells = wb.query_viewport(sheet_idx, 0, win_r1, 0, win_c1);
    Ok(Some((build_sheet_from_native(wb, &cells, &layout), gen_id)))
}

/// **P0 Safe Save Sync (§6 & §16):**
/// - ONLY syncs sheets explicitly recorded in `session.projected_sheets` matching the current
///   `load_generation` (an unprojected placeholder sheet can NEVER wipe Sheet 2 on Save!).
/// - Preserves raw numeric values vs formatted display text (NEVER saves `"15%"` over `0.15`).
/// - Recalculates edited sheets via independent `GearCalcEngine` before streaming save!
#[cfg(not(target_family = "wasm"))]
pub fn sync_and_recalc_native_session(
    session: &NativeWorkbookSession,
    presentation: &Presentation,
) -> Result<(), String> {
    let Some(wb) = session.xlsx_wb() else {
        return Ok(());
    };
    for (sheet_idx, slide) in presentation.slides.iter().enumerate() {
        let Some(snap) = wb.sheet_state(sheet_idx) else {
            continue;
        };
        if !matches!(snap.loading, LoadingState::Ready) {
            continue;
        }
        // P0 Safety Guard (§6): NEVER diff an unprojected placeholder sheet!
        if !session.is_sheet_projected(sheet_idx, snap.load_generation) {
            continue;
        }
        let Some(sheet) = slide.shapes.iter().find_map(|sh| {
            if let ShapeKind::Sheet(s) = &sh.kind {
                Some(s)
            } else {
                None
            }
        }) else {
            continue;
        };

        let mut seen_coords: HashSet<(u32, u32)> = HashSet::with_capacity(sheet.cells.len());
        let mut sheet_mutated = false;
        let mut changed_addrs: Vec<CellAddr> = Vec::new();

        let mut style_resolver = StyleSyncResolver::new(wb);
        for cell in sheet.cells.iter() {
            seen_coords.insert((cell.row, cell.column));
            let resolved_style = style_resolver.resolve(wb, sheet, cell.style);
            let existing = wb.get_cell(sheet_idx, cell.row, cell.column);
            let same = match &existing {
                Some(prev) => {
                    let val_same = match (&prev.typed, &cell.value) {
                        (GearCellValue::Number { value: a, .. }, ModelCellValue::Number(b)) => {
                            a.to_bits() == b.to_bits()
                        }
                        (GearCellValue::DateSerial { serial: a, .. }, ModelCellValue::Number(b)) => {
                            a.to_bits() == b.to_bits()
                        }
                        (GearCellValue::Boolean(a), ModelCellValue::Bool(b)) => a == b,
                        (GearCellValue::EmptyString, ModelCellValue::Text(b)) => b.is_empty(),
                        (GearCellValue::Blank, ModelCellValue::Empty) => true,
                        _ => {
                            prev.raw_value == cell.text
                                || wb.format_cell_display(prev) == cell.text
                        }
                    };
                    prev.formula == cell.formula && val_same && prev.style_idx == resolved_style
                }
                None => {
                    cell.formula.is_none()
                        && cell.text.is_empty()
                        && matches!(cell.value, ModelCellValue::Empty)
                        && resolved_style == 0
                }
            };
            if same {
                continue;
            }
            let patch_val = if let Some(ref f) = cell.formula {
                let cache = match &cell.value {
                    ModelCellValue::Number(n) => FormulaCache::Number(n.to_string()),
                    ModelCellValue::Bool(b) => FormulaCache::Boolean(*b),
                    ModelCellValue::Text(s) => {
                        if s.is_empty() {
                            FormulaCache::EmptyString
                        } else {
                            FormulaCache::Text(s.clone())
                        }
                    }
                    ModelCellValue::Error(_) => FormulaCache::Error(cell.text.clone()),
                    ModelCellValue::Empty => FormulaCache::Missing,
                };
                CellPatchValue::TypedFormula {
                    formula: f.clone(),
                    cache,
                }
            } else {
                match &cell.value {
                    ModelCellValue::Empty => CellPatchValue::Clear,
                    ModelCellValue::Number(n) => CellPatchValue::Numeric(n.to_string()),
                    ModelCellValue::Bool(b) => CellPatchValue::Boolean(*b),
                    ModelCellValue::Error(_) => CellPatchValue::Error(cell.text.clone()),
                    ModelCellValue::Text(s) => CellPatchValue::InlineString(s.clone()),
                }
            };
            wb.apply_cell_patch(
                sheet_idx,
                CellPatch {
                    row: cell.row,
                    col: cell.column,
                    value: patch_val,
                    style_override: Some(resolved_style),
                },
            )
            .map_err(|e| e.to_string())?;
            changed_addrs.push(CellAddr {
                sheet: sheet_idx,
                row: cell.row,
                col: cell.column,
            });
            sheet_mutated = true;
        }
        if sync_sheet_layout_to_workbook(wb, sheet_idx, sheet) {
            sheet_mutated = true;
        }

        // P0 Viewport-Bounded Deletion Guard (§5): ONLY detect deletions strictly INSIDE the
        // currently projected viewport window — NEVER delete cells outside the visible viewport!
        if let Some((wr0, wr1, wc0, wc1)) = session.projected_window(sheet_idx) {
            for prev in wb.query_viewport(sheet_idx, wr0, wr1, wc0, wc1) {
                if !seen_coords.contains(&(prev.row, prev.col)) {
                    wb.apply_cell_patch(
                        sheet_idx,
                        CellPatch {
                            row: prev.row,
                            col: prev.col,
                            value: CellPatchValue::Clear,
                            style_override: None,
                        },
                    )
                    .map_err(|e| e.to_string())?;
                    changed_addrs.push(CellAddr {
                        sheet: sheet_idx,
                        row: prev.row,
                        col: prev.col,
                    });
                    sheet_mutated = true;
                }
            }
        }

        // Production GearCalc 1.2 live cross-sheet recalculation for mutated sheets!
        if sheet_mutated {
            let recalc_count = recalculate_sheet_with_gear_calc(wb, &session.calc, sheet_idx);
            let mut cross_sheet_updated = 0usize;
            if let Ok(mut calc_sess) = session.calc_session.lock() {
                let sheet_names = wb.sheet_names();
                let sheet_count = sheet_names.len();
                for s_idx in 0..sheet_count {
                    if !wb
                        .sheet_state(s_idx)
                        .is_some_and(|st| st.resident && matches!(st.loading, LoadingState::Ready))
                    {
                        continue;
                    }
                    if let Some(s_max_r) = wb.max_occupied_row(s_idx) {
                        for c in wb.query_viewport_rows(s_idx, 0, s_max_r) {
                            let addr = CellAddr {
                                sheet: s_idx,
                                row: c.row,
                                col: c.col,
                            };
                            if let Some(ref expr) = c.formula {
                                let _ = calc_sess.register_formula(addr, expr, |opt_name| match opt_name {
                                    None => Some(s_idx),
                                    Some(name) => sheet_names
                                        .iter()
                                        .position(|n| n.eq_ignore_ascii_case(name)),
                                });
                            } else {
                                calc_sess.unregister_formula(addr);
                            }
                        }
                    }
                }
                let bridge = GearWorkbookCalcBridge(wb);
                let report = calc_sess.on_cells_changed(&changed_addrs, &bridge);
                for (dep_addr, val) in report.evaluated {
                    let Some(cache) = calc_val_to_formula_cache(&val) else {
                        continue;
                    };
                    if let Some(existing) = wb.get_cell(dep_addr.sheet, dep_addr.row, dep_addr.col) {
                        if let Some(ref expr) = existing.formula {
                            if !formula_cache_matches_existing(&existing.typed, &cache) {
                                let _ = wb.apply_cell_patch(
                                    dep_addr.sheet,
                                    CellPatch {
                                        row: dep_addr.row,
                                        col: dep_addr.col,
                                        value: CellPatchValue::TypedFormula {
                                            formula: expr.clone(),
                                            cache,
                                        },
                                        style_override: Some(existing.style_idx),
                                    },
                                );
                                cross_sheet_updated += 1;
                            }
                        }
                    }
                }
            }
            if recalc_count > 0 || cross_sheet_updated > 0 {
                log::debug!(
                    "GearCalc 1.2 recalculated {} local + {} cross-sheet formula cells from sheet {}",
                    recalc_count,
                    cross_sheet_updated,
                    sheet_idx
                );
            }
        }
    }
    Ok(())
}


/// Unified GearSpreadsheet 3.0 Fill Handle executor for both XLSX (`GearWorkbook`) and ODS
/// (`OdfWorkbook`), preserving leading-zero text, styles, and explicit changesets (§4).
#[cfg(not(target_family = "wasm"))]
pub fn execute_native_fill_handle(
    session: &NativeWorkbookSession,
    sheet_idx: usize,
    src_r0: u32,
    src_r1: u32,
    src_c0: u32,
    src_c1: u32,
    dst_r0: u32,
    dst_r1: u32,
    dst_c0: u32,
    dst_c1: u32,
) -> Result<usize, String> {
    let source_cells = match &session.backend {
        NativeBackend::Xlsx(wb) => wb.query_viewport(sheet_idx, src_r0, src_r1, src_c0, src_c1),
        NativeBackend::Ods(odf_mu) => {
            let odf = odf_mu.lock().map_err(|_| "ODS lock poisoned".to_string())?;
            odf.query_sheet_viewport(sheet_idx, src_r0, src_r1, src_c0, src_c1)
        }
    };
    let patches = gear_spreadsheet::compute_fill_handle_patches(
        &source_cells,
        src_r0,
        src_r1,
        src_c0,
        src_c1,
        dst_r0,
        dst_r1,
        dst_c0,
        dst_c1,
    );
    let count = patches.len();
    if count == 0 {
        return Ok(0);
    }
    match &session.backend {
        NativeBackend::Xlsx(wb) => {
            for p in patches {
                wb.apply_cell_patch(sheet_idx, p).map_err(|e| e.to_string())?;
            }
        }
        NativeBackend::Ods(odf_mu) => {
            let mut odf = odf_mu.lock().map_err(|_| "ODS lock poisoned".to_string())?;
            let mut pending = session.pending_ods_edits.lock().unwrap();
            for p in patches {
                let (val, formula) = match p.value {
                    CellPatchValue::Clear => (gear_odf::OdfCellValue::Blank, None),
                    CellPatchValue::Numeric(ref s) => {
                        let n = s.parse::<f64>().unwrap_or(0.0);
                        (
                            gear_odf::OdfCellValue::Number {
                                raw: Arc::from(s.as_str()),
                                value: n,
                            },
                            None,
                        )
                    }
                    CellPatchValue::Boolean(b) => (gear_odf::OdfCellValue::Boolean(b), None),
                    CellPatchValue::Error(ref e) => {
                        (gear_odf::OdfCellValue::Error(Arc::from(e.as_str())), None)
                    }
                    CellPatchValue::InlineString(ref s) => {
                        (gear_odf::OdfCellValue::Text(Arc::from(s.as_str())), None)
                    }
                    CellPatchValue::Formula {
                        formula,
                        cached_value,
                        ..
                    } => (
                        gear_odf::OdfCellValue::Text(Arc::from(
                            cached_value.as_deref().unwrap_or(""),
                        )),
                        Some(formula),
                    ),
                    CellPatchValue::TypedFormula { formula, .. } => {
                        (gear_odf::OdfCellValue::Blank, Some(formula))
                    }
                    CellPatchValue::SharedStringIndex(_) => (gear_odf::OdfCellValue::Blank, None),
                };
                if let Some(sh) = odf.sheets.get_mut(sheet_idx) {
                    sh.store
                        .set_cell(p.row, p.col, val.clone(), formula.as_deref().map(Arc::from))
                        .map_err(|e| e.to_string())?;
                }
                pending.insert(
                    (sheet_idx, p.row, p.col),
                    gear_odf::OdfCellEdit {
                        sheet_index: sheet_idx,
                        row: p.row,
                        col: p.col,
                        value: val,
                        formula,
                    },
                );
            }
        }
    }
    session.bump_edit_revision();
    Ok(count)
}

/// Unified GearSheet 1.2 native sparse search across `NativeWorkbookSession` (XLSX & ODS).
/// - Searches authoritative sparse `GearWorkbook` / `OdfWorkbook` storage (NEVER bounded 512×64 UI viewports!).
/// - Auto-materializes inactive sheets in storage when `scope == SearchScope::Workbook` without mutating UI active tab.
/// - Merges pending unsaved ODS edits so unsaved modifications are ALWAYS found.
/// - Applies full Vietnamese NFC/NFD, NBSP/whitespace, wildcard, and optional accent-insensitive matching.
#[cfg(not(target_family = "wasm"))]
pub fn search_native_session(
    session: &NativeWorkbookSession,
    req: &gear_spreadsheet::SearchRequest,
) -> gear_spreadsheet::SearchResult {
    match &session.backend {
        NativeBackend::Xlsx(wb) => wb.search(req),
        NativeBackend::Ods(odf_mu) => {
            let opts = gear_spreadsheet::MatchOptions::from(req);
            if req.query.trim().is_empty() {
                return gear_spreadsheet::SearchResult {
                    search_id: req.search_id,
                    revision: req.revision.clone(),
                    matches: Vec::new(),
                    exact_total: 0,
                    scanned_cells: 0,
                    complete: true,
                    error: None,
                };
            }
            let Ok(odf) = odf_mu.lock() else {
                return gear_spreadsheet::SearchResult {
                    search_id: req.search_id,
                    revision: req.revision.clone(),
                    matches: Vec::new(),
                    exact_total: 0,
                    scanned_cells: 0,
                    complete: false,
                    error: Some("Không thể khóa phiên ODS để tìm kiếm.".to_string()),
                };
            };
            let pending_snapshot = session
                .pending_ods_edits
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default();

            let sheet_count = odf.sheets.len();
            let sheet_names: Vec<String> = odf.sheets.iter().map(|s| s.name.clone()).collect();
            let target_sheets: Vec<usize> = match req.scope {
                gear_spreadsheet::SearchScope::Workbook => (0..sheet_count).collect(),
                gear_spreadsheet::SearchScope::Sheet | gear_spreadsheet::SearchScope::Selection => {
                    if req.sheet_index < sheet_count {
                        vec![req.sheet_index]
                    } else {
                        Vec::new()
                    }
                }
            };
            let sel_bounds = if req.scope == gear_spreadsheet::SearchScope::Selection {
                req.fixed_range
            } else {
                None
            };

            let mut matches = Vec::new();
            let mut scanned_cells = 0usize;

            for sheet_idx in target_sheets {
                let sheet_name = sheet_names
                    .get(sheet_idx)
                    .cloned()
                    .unwrap_or_else(|| format!("Sheet{}", sheet_idx + 1));
                let (r0, r1, c0, c1) = sel_bounds.unwrap_or_else(|| {
                    (
                        0,
                        session.max_populated_row(sheet_idx).max(1_048_575),
                        0,
                        session.max_populated_col(sheet_idx).max(16_383),
                    )
                });
                let base_cells = odf.query_sheet_viewport(sheet_idx, r0, r1, c0, c1);
                let mut merged: std::collections::BTreeMap<(u32, u32), (String, Option<String>)> =
                    std::collections::BTreeMap::new();
                for c in base_cells {
                    let f_opt = c.typed.formula_expr().map(|expr| {
                        if expr.starts_with('=') {
                            expr.to_string()
                        } else {
                            format!("={expr}")
                        }
                    });
                    let disp = c.typed.display_text();
                    let text = if disp.is_empty() { c.raw_value } else { disp };
                    merged.insert((c.row, c.col), (text, f_opt));
                }
                // Merge pending unsaved ODS edits on top!
                for (&(s_idx, r, c), edit) in &pending_snapshot {
                    if s_idx != sheet_idx || r < r0 || r > r1 || c < c0 || c > c1 {
                        continue;
                    }
                    let f_opt = edit.formula.as_ref().map(|f| {
                        if f.starts_with('=') {
                            f.clone()
                        } else {
                            format!("={f}")
                        }
                    });
                    let gv = edit.value.to_gear_cell_value(edit.formula.as_deref());
                    if edit.value.is_blank() && f_opt.is_none() {
                        merged.remove(&(r, c));
                    } else {
                        merged.insert((r, c), (gv.display_text(), f_opt));
                    }
                }
                scanned_cells += merged.len();
                for ((row, column), (display, f_opt)) in merged {
                    let (candidate, match_kind) = match req.look_in {
                        gear_spreadsheet::SearchLookIn::Formulas => match &f_opt {
                            Some(f) => (f.clone(), gear_spreadsheet::SearchMatchKind::Formula),
                            None => (display.clone(), gear_spreadsheet::SearchMatchKind::Value),
                        },
                        gear_spreadsheet::SearchLookIn::Values => {
                            (display.clone(), gear_spreadsheet::SearchMatchKind::Value)
                        }
                        gear_spreadsheet::SearchLookIn::Comments => continue,
                    };
                    if candidate.is_empty() {
                        continue;
                    }
                    if let Some(span) = gear_spreadsheet::match_text_span(&candidate, &req.query, opts) {
                        matches.push(gear_spreadsheet::SearchMatch {
                            sheet_index: sheet_idx,
                            sheet_name: sheet_name.clone(),
                            row,
                            column,
                            display_text: candidate,
                            formula: f_opt,
                            match_kind,
                            original_match_span: span,
                        });
                    }
                }
            }

            match req.direction {
                gear_spreadsheet::SearchDirection::Rows => {
                    matches.sort_by_key(|m| (m.sheet_index, m.row, m.column));
                }
                gear_spreadsheet::SearchDirection::Columns => {
                    matches.sort_by_key(|m| (m.sheet_index, m.column, m.row));
                }
            }
            let exact_total = matches.len();
            gear_spreadsheet::SearchResult {
                search_id: req.search_id,
                revision: req.revision.clone(),
                matches,
                exact_total,
                scanned_cells,
                complete: true,
                error: None,
            }
        }
    }
}

/// Applies a single cell text replacement directly to `NativeWorkbookSession` (XLSX or ODS)
/// so replacements outside the 512×64 UI viewport (e.g. `A700`, `A50000`, `BM100`, inactive `Sheet2`)
/// are persisted to the authoritative workbook storage!
#[cfg(not(target_family = "wasm"))]
pub fn apply_native_cell_text_patch(
    session: &NativeWorkbookSession,
    sheet_idx: usize,
    row: u32,
    col: u32,
    new_text: String,
    is_formula: bool,
) -> Result<(), String> {
    match &session.backend {
        NativeBackend::Xlsx(wb) => {
            if wb.sheet_lifecycle(sheet_idx).map(|lc| !lc.is_materialized()).unwrap_or(true) {
                wb.activate_sheet(sheet_idx)
                    .map_err(|e| format!("Không thể nạp sheet {} để ghi thay thế: {e}", sheet_idx + 1))?;
            }
            let patch_val = if is_formula {
                let expr = new_text.strip_prefix('=').unwrap_or(&new_text).to_string();
                gear_spreadsheet::CellPatchValue::Formula {
                    formula: expr,
                    cached_value: None,
                    cached_is_string: false,
                }
            } else if new_text.is_empty() {
                gear_spreadsheet::CellPatchValue::Clear
            } else {
                gear_spreadsheet::CellPatchValue::InlineString(new_text)
            };
            wb.apply_cell_patch(
                sheet_idx,
                gear_spreadsheet::CellPatch {
                    row,
                    col,
                    value: patch_val,
                    style_override: None,
                },
            )
            .map_err(|e| format!("Không thể ghi ô thay thế: {e}"))?;
        }
        NativeBackend::Ods(_) => {
            let mut pending = session.pending_ods_edits.lock().unwrap();
            let (val, formula) = if is_formula {
                let expr = new_text.strip_prefix('=').unwrap_or(&new_text).to_string();
                (gear_odf::OdfCellValue::Blank, Some(expr))
            } else if new_text.is_empty() {
                (gear_odf::OdfCellValue::Blank, None)
            } else {
                (gear_odf::OdfCellValue::Text(new_text.into()), None)
            };
            pending.insert(
                (sheet_idx, row, col),
                gear_odf::OdfCellEdit {
                    sheet_index: sheet_idx,
                    row,
                    col,
                    value: val,
                    formula,
                },
            );
        }
    }
    session.bump_edit_revision();
    Ok(())
}

/// Sparse native Find across populated cells of `sheet_idx` (works identically for XLSX & ODS, §4).
#[cfg(not(target_family = "wasm"))]
pub fn find_in_native_sheet(
    session: &NativeWorkbookSession,
    sheet_idx: usize,
    needle: &str,
    case_sensitive: bool,
) -> Vec<(u32, u32)> {
    let req = gear_spreadsheet::SearchRequest {
        sheet_index: sheet_idx,
        query: needle.to_string(),
        match_case: case_sensitive,
        scope: gear_spreadsheet::SearchScope::Sheet,
        ..Default::default()
    };
    search_native_session(session, &req)
        .matches
        .into_iter()
        .map(|m| (m.row, m.column))
        .collect()
}

#[cfg(all(test, not(target_family = "wasm")))]
mod print_export_tests {
    use super::*;

    #[test]
    fn export_native_session_bytes_preserves_cells_and_unsaved_edits() {
        // Build a real synthetic XLSX workbook on disk with known cells.
        let blank = ibis_formats::blank_file(ibis_formats::Kind::Workbook).expect("blank xlsx");
        let opened = ibis_formats::open(blank).expect("open blank");
        let mut pres = opened.presentation;
        if let Some(slide) = pres.slides.first_mut() {
            for shape in &mut slide.shapes {
                if let ShapeKind::Sheet(sheet) = &mut shape.kind {
                    let s = Arc::make_mut(sheet);
                    if s.styles.is_empty() {
                        s.styles.push(ibis_doc_model::CellStyle::default());
                    }
                    s.cells.push(SheetCell {
                        row: 0,
                        column: 0,
                        value: ibis_doc_model::CellValue::Text("Bao cao doanh thu".into()),
                        text: "Bao cao doanh thu".into(),
                        kind: ibis_doc_model::CellKind::Text,
                        style: 0,
                        formula: None,
                        runs: None,
                        phonetic: None,
                    });
                    s.cells.push(SheetCell {
                        row: 1,
                        column: 0,
                        value: ibis_doc_model::CellValue::Number(12345.0),
                        text: "12345".into(),
                        kind: ibis_doc_model::CellKind::Number,
                        style: 0,
                        formula: None,
                        runs: None,
                        phonetic: None,
                    });
                }
            }
        }
        let disk_bytes = opened
            .source
            .save(&pres, ibis_formats::SaveOptions::default())
            .expect("save synthetic xlsx");
        let tmp_src = std::env::temp_dir().join(format!(
            "gearoffice-print-test-{}.xlsx",
            std::process::id()
        ));
        std::fs::write(&tmp_src, &disk_bytes).expect("write tmp xlsx");

        let loaded = try_open_native_xlsx(&tmp_src)
            .expect("native xlsx candidate")
            .expect("native xlsx open ok");
        let session = loaded.native_session.expect("native session active");
        let mut ui_pres = loaded.presentation;

        // Simulate an unsaved edit in cell B1 (row 0, col 1) on the UI viewport.
        if let Some(slide) = ui_pres.slides.first_mut() {
            for shape in &mut slide.shapes {
                if let ShapeKind::Sheet(sheet) = &mut shape.kind {
                    let s = Arc::make_mut(sheet);
                    if s.styles.is_empty() {
                        s.styles.push(ibis_doc_model::CellStyle::default());
                    }
                    s.cells.push(SheetCell {
                        row: 0,
                        column: 1,
                        value: ibis_doc_model::CellValue::Text("Chua luu".into()),
                        text: "Chua luu".into(),
                        kind: ibis_doc_model::CellKind::Text,
                        style: 0,
                        formula: None,
                        runs: None,
                        phonetic: None,
                    });
                }
            }
        }

        let exported_bytes = export_native_session_bytes(&session, &ui_pres)
            .expect("export_native_session_bytes should succeed");
        let reopened = ibis_formats::open(exported_bytes).expect("reopen exported xlsx");
        let exported_sheet = reopened.presentation.slides[0]
            .shapes
            .iter()
            .find_map(|sh| match &sh.kind {
                ShapeKind::Sheet(s) => Some(s),
                _ => None,
            })
            .expect("sheet in exported xlsx");

        let a1 = exported_sheet.cells.iter().find(|c| c.row == 0 && c.column == 0);
        let a2 = exported_sheet.cells.iter().find(|c| c.row == 1 && c.column == 0);
        let b1 = exported_sheet.cells.iter().find(|c| c.row == 0 && c.column == 1);
        assert_eq!(a1.map(|c| c.text.as_str()), Some("Bao cao doanh thu"));
        assert_eq!(a2.map(|c| c.text.as_str()), Some("12345"));
        assert_eq!(b1.map(|c| c.text.as_str()), Some("Chua luu"));

        let _ = std::fs::remove_file(&tmp_src);
    }
}
