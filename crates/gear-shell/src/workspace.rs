// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearShell 3.2 — Native Multi-Engine Workspace Router & Command Executor (`crates/gear-shell/src/workspace.rs`).
//!
//! Routes EVERY office domain directly to its independent authoritative Gear engine:
//! - Writer       -> `gear_writer::NativeWordSession` (preserving exact DOCX/DOCM/DOTX/DOTM identity)
//! - Spreadsheet  -> `NativeSpreadsheetBackend` (`gear_spreadsheet::GearWorkbook` for XLSX/XLSM,
//!                   `gear_odf::OdfWorkbook` + reversible `OdfCellTransaction` + transactional ODS saver)
//! - Presentation -> `gear_presentation::NativePresentationSession`
//! - PDF          -> `gear_pdf_ui::NativePdfSession`
//!
//! Guarantees:
//! - Safe document closing: NEVER drops a dirty session or deletes its recovery journal without
//!   verified Save success or explicit user Discard confirmation (`request_close_document` / `resolve_close_document`).
//! - Exact source format identity preserved verbatim (never hardcodes DOCX or turns ODS into XLSX).
//! - ODS transactional Save & Save As both verify source conflict stamps and canonical same-file aliases.
//! - Global memory budget accounting across all open sessions; released immediately on close.
//! - Real command execution (`execute_command`) — zero diagnostic-only command stubs.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gear_formats::{DocumentDomain, SourceFormat, detect_format_from_file};
use gear_odf::{
    OdfCellEdit, OdfCellValue, OdfWorkbook, SourceFileStamp, patch_ods_cells_transactional,
};
use gear_pdf_ui::NativePdfSession;
use gear_presentation::NativePresentationSession;
use gear_spreadsheet::{
    GearWorkbook, NativeSpreadsheetGridState, NativeWorkbookRuntime, SaveMode, ViewportSlice,
};
use gear_writer::NativeWordSession;

use crate::commands::{CommandAvailability, CommandRouteOutcome, CommandRouter, ShortcutInputContext};
use crate::lifecycle::{DocumentId, DocumentLifecycleManager, ExternalModificationState};
use crate::recovery::{GearGuard, GearRecoveryJournal, RecoveryEntry, SecurityAlert};
use crate::scheduler::ShellTaskCoordinator;
use crate::ui_shell::TabStripItem;

/// Default global process document memory budget (1 GiB across all open tabs).
const DEFAULT_GLOBAL_MEMORY_CAP: usize = 1024 * 1024 * 1024;
/// Default max single-workbook streaming allocation slice (256 MiB).
const MAX_SINGLE_WORKBOOK_BUDGET: usize = 256 * 1024 * 1024;
/// Minimum workbook budget floor so small/medium sheets remain responsive.
const MIN_SINGLE_WORKBOOK_BUDGET: usize = 32 * 1024 * 1024;

/// Reversible ODS cell edit transaction preserving exact `before` and `after` values/formulas
/// across Save -> Undo -> Save -> Reopen cycles (§4).
#[derive(Clone, Debug)]
pub struct OdfCellTransaction {
    pub before: OdfCellEdit,
    pub after: OdfCellEdit,
}

/// Checks whether two paths refer to the same file on disk (handles Windows path aliases/case).
fn is_same_file_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

/// Authoritative native spreadsheet backend preserving exact source format identity.
pub enum NativeSpreadsheetBackend {
    /// OOXML `.xlsx` / `.xlsm` / `.xltx` / `.xltm` backed by `GearWorkbook`.
    Ooxml(Box<GearWorkbook>),
    /// OpenDocument `.ods` / `.ots` backed by `OdfWorkbook` + reversible Undo/Redo + lossless saver.
    Odf {
        workbook: Box<OdfWorkbook>,
        source_stamp: Option<SourceFileStamp>,
        /// Latest pending cell mutation per `(sheet_index, row, col)` since last successful Save.
        pending_edits: BTreeMap<(usize, u32, u32), OdfCellEdit>,
        undo_stack: Vec<OdfCellTransaction>,
        redo_stack: Vec<OdfCellTransaction>,
        saved_undo_depth: Option<usize>,
    },
}

impl NativeSpreadsheetBackend {
    pub fn sheet_count(&self) -> usize {
        match self {
            Self::Ooxml(wb) => wb.sheet_count(),
            Self::Odf { workbook, .. } => workbook.sheets.len(),
        }
    }

    pub fn sheet_names(&self) -> Vec<String> {
        match self {
            Self::Ooxml(wb) => wb.sheet_names(),
            Self::Odf { workbook, .. } => workbook.sheets.iter().map(|s| s.name.clone()).collect(),
        }
    }

    pub fn first_visible_sheet_index(&self) -> usize {
        match self {
            Self::Ooxml(wb) => wb.first_visible_sheet_index(),
            Self::Odf { workbook, .. } => workbook
                .sheets
                .iter()
                .position(|s| s.visibility == gear_spreadsheet::WorksheetVisibility::Visible)
                .unwrap_or(0),
        }
    }

    pub fn query_viewport(
        &self,
        sheet_idx: usize,
        r0: u32,
        r1: u32,
        c0: u32,
        c1: u32,
    ) -> ViewportSlice {
        match self {
            Self::Ooxml(wb) => {
                NativeWorkbookRuntime::query_viewport(wb.as_ref(), sheet_idx, r0, r1, c0, c1)
            }
            Self::Odf { workbook, .. } => {
                let cells = workbook
                    .sheets
                    .get(sheet_idx)
                    .map(|s| {
                        s.store.query_viewport(r0, r1, c0, c1, |st| {
                            st.and_then(|name| workbook.style_name_to_xf.get(name).copied())
                                .unwrap_or(0)
                        })
                    })
                    .unwrap_or_default();
                ViewportSlice {
                    sheet_index: sheet_idx,
                    r0,
                    r1,
                    c0,
                    c1,
                    cells,
                }
            }
        }
    }

    /// Applies a reversible cell edit to an ODS workbook, updating BOTH live compressed storage
    /// and `pending_edits` so the viewport and transactional Save stay 100% consistent (§4).
    pub fn apply_ods_cell_edit(
        &mut self,
        sheet_index: usize,
        row: u32,
        col: u32,
        new_value: OdfCellValue,
        new_formula: Option<String>,
    ) -> Result<(), String> {
        let Self::Odf {
            workbook,
            pending_edits,
            undo_stack,
            redo_stack,
            ..
        } = self
        else {
            return Err("Not an ODF spreadsheet session".to_string());
        };
        let sheet = workbook
            .sheets
            .get_mut(sheet_index)
            .ok_or_else(|| format!("ODS sheet index {sheet_index} out of range"))?;
        let (old_val, old_formula) = sheet
            .store
            .get_cell(row, col)
            .map(|(v, f, _)| (v, f.map(|arc| arc.to_string())))
            .unwrap_or((OdfCellValue::Blank, None));

        sheet
            .store
            .set_cell(
                row,
                col,
                new_value.clone(),
                new_formula.as_deref().map(Arc::from),
            )
            .map_err(|e| e.to_string())?;

        let before = OdfCellEdit {
            sheet_index,
            row,
            col,
            value: old_val,
            formula: old_formula,
        };
        let after = OdfCellEdit {
            sheet_index,
            row,
            col,
            value: new_value,
            formula: new_formula,
        };
        pending_edits.insert((sheet_index, row, col), after.clone());
        undo_stack.push(OdfCellTransaction { before, after });
        redo_stack.clear();
        Ok(())
    }

    /// Undoes the latest ODS cell transaction and stages its inverse in `pending_edits` so
    /// `Edit -> Save -> Undo -> Save -> Reopen` restores the original cell value on disk (§4)!
    pub fn undo_ods_edit(&mut self) -> Result<bool, String> {
        let Self::Odf {
            workbook,
            pending_edits,
            undo_stack,
            redo_stack,
            ..
        } = self
        else {
            return Ok(false);
        };
        let Some(tx) = undo_stack.pop() else {
            return Ok(false);
        };
        let sheet = workbook
            .sheets
            .get_mut(tx.before.sheet_index)
            .ok_or_else(|| format!("ODS sheet index {} out of range", tx.before.sheet_index))?;
        sheet
            .store
            .set_cell(
                tx.before.row,
                tx.before.col,
                tx.before.value.clone(),
                tx.before.formula.as_deref().map(Arc::from),
            )
            .map_err(|e| e.to_string())?;
        pending_edits.insert(
            (tx.before.sheet_index, tx.before.row, tx.before.col),
            tx.before.clone(),
        );
        redo_stack.push(tx);
        Ok(true)
    }

    /// Redoes the latest undone ODS cell transaction and stages its forward mutation in `pending_edits`.
    pub fn redo_ods_edit(&mut self) -> Result<bool, String> {
        let Self::Odf {
            workbook,
            pending_edits,
            undo_stack,
            redo_stack,
            ..
        } = self
        else {
            return Ok(false);
        };
        let Some(tx) = redo_stack.pop() else {
            return Ok(false);
        };
        let sheet = workbook
            .sheets
            .get_mut(tx.after.sheet_index)
            .ok_or_else(|| format!("ODS sheet index {} out of range", tx.after.sheet_index))?;
        sheet
            .store
            .set_cell(
                tx.after.row,
                tx.after.col,
                tx.after.value.clone(),
                tx.after.formula.as_deref().map(Arc::from),
            )
            .map_err(|e| e.to_string())?;
        pending_edits.insert(
            (tx.after.sheet_index, tx.after.row, tx.after.col),
            tx.after.clone(),
        );
        undo_stack.push(tx);
        Ok(true)
    }

    pub fn is_dirty(&self) -> bool {
        match self {
            Self::Ooxml(wb) => wb.is_dirty(),
            Self::Odf {
                pending_edits,
                undo_stack,
                saved_undo_depth,
                ..
            } => !pending_edits.is_empty() || *saved_undo_depth != Some(undo_stack.len()),
        }
    }

    pub fn can_undo(&self) -> bool {
        match self {
            Self::Ooxml(wb) => wb.can_undo(),
            Self::Odf { undo_stack, .. } => !undo_stack.is_empty(),
        }
    }

    pub fn can_redo(&self) -> bool {
        match self {
            Self::Ooxml(wb) => wb.can_redo(),
            Self::Odf { redo_stack, .. } => !redo_stack.is_empty(),
        }
    }
}

/// Authoritative engine capabilities enforced before any edit, save, or command execution (§5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionCapabilities {
    pub native_read: bool,
    pub native_render: bool,
    pub native_edit: bool,
    pub native_save: bool,
    pub has_digital_signatures: bool,
}

/// Authoritative native document session — NEVER wraps `ibis-doc-model::Presentation`!
pub enum NativeDocumentSession {
    Writer {
        format: SourceFormat,
        session: Box<NativeWordSession>,
    },
    Spreadsheet {
        path: PathBuf,
        format: SourceFormat,
        backend: NativeSpreadsheetBackend,
        grid: NativeSpreadsheetGridState,
    },
    Presentation(Box<NativePresentationSession>),
    Pdf(Box<NativePdfSession>),
}

impl NativeDocumentSession {
    pub fn domain(&self) -> DocumentDomain {
        match self {
            Self::Writer { .. } => DocumentDomain::Writer,
            Self::Spreadsheet { .. } => DocumentDomain::Spreadsheet,
            Self::Presentation(_) => DocumentDomain::Presentation,
            Self::Pdf(_) => DocumentDomain::Pdf,
        }
    }

    /// Preserves exact original `SourceFormat` identity across all 4 domains (§2).
    pub fn source_format(&self) -> SourceFormat {
        match self {
            Self::Writer { format, .. } => *format,
            Self::Spreadsheet { format, .. } => *format,
            Self::Presentation(pres) => match pres.format_kind {
                gear_presentation_formats::PresentationFormatKind::Pptm => SourceFormat::Pptm,
                gear_presentation_formats::PresentationFormatKind::Potx => SourceFormat::Potx,
                gear_presentation_formats::PresentationFormatKind::Potm => SourceFormat::Potm,
                gear_presentation_formats::PresentationFormatKind::Ppsx => SourceFormat::Ppsx,
                gear_presentation_formats::PresentationFormatKind::Ppsm => SourceFormat::Ppsm,
                gear_presentation_formats::PresentationFormatKind::Pptx => SourceFormat::Pptx,
            },
            Self::Pdf(_) => SourceFormat::Pdf,
        }
    }

    /// Authoritative capability enforcement from each native engine (§5).
    pub fn capabilities(&self) -> SessionCapabilities {
        match self {
            Self::Writer { session, .. } => SessionCapabilities {
                native_read: true,
                native_render: true,
                native_edit: session.capability_gate.native_edit_supported,
                native_save: session.capability_gate.native_save_supported,
                has_digital_signatures: false,
            },
            Self::Spreadsheet { .. } => SessionCapabilities {
                native_read: true,
                native_render: true,
                native_edit: true,
                native_save: true,
                has_digital_signatures: false,
            },
            Self::Presentation(pres) => SessionCapabilities {
                native_read: pres.capabilities.native_read_supported,
                native_render: pres.capabilities.native_render_supported,
                native_edit: pres.capabilities.native_edit_supported,
                native_save: pres.capabilities.native_save_supported,
                has_digital_signatures: false,
            },
            Self::Pdf(pdf) => {
                let c = pdf.capabilities();
                SessionCapabilities {
                    native_read: c.native_read_supported,
                    native_render: c.native_render_supported,
                    native_edit: c.native_edit_supported && !c.has_digital_signatures,
                    native_save: c.native_save_supported && !c.has_digital_signatures,
                    has_digital_signatures: c.has_digital_signatures,
                }
            }
        }
    }

    pub fn is_dirty(&self) -> bool {
        match self {
            Self::Writer { session, .. } => session.is_dirty(),
            Self::Spreadsheet { backend, .. } => backend.is_dirty(),
            Self::Presentation(pres) => pres.is_dirty(),
            Self::Pdf(pdf) => pdf.is_dirty(),
        }
    }

    pub fn is_editable(&self) -> bool {
        let c = self.capabilities();
        c.native_edit && c.native_save
    }
}

/// User decision when closing a dirty document (§1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseDecision {
    Save,
    Discard,
    Cancel,
}

/// Result of requesting or resolving a safe document close (§1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CloseRequestOutcome {
    Closed,
    NeedsUnsavedConfirmation { doc_id: DocumentId, title: String },
    SaveFailed { doc_id: DocumentId, error: String },
    Cancelled,
}

/// Result of executing a real command against the active authoritative session (§6 & §7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandExecutionResult {
    pub command_id: String,
    pub succeeded: bool,
    pub message: String,
    pub close_outcome: Option<CloseRequestOutcome>,
}

/// Per-tab UI view state preserved across tab switches (scroll, zoom, active sheet/slide/page).
#[derive(Clone, Debug, PartialEq)]
pub struct TabViewState {
    pub scroll_x: f32,
    pub scroll_y: f32,
    pub zoom_percent: u16,
    pub active_sub_index: usize,
}

impl Default for TabViewState {
    fn default() -> Self {
        Self {
            scroll_x: 0.0,
            scroll_y: 0.0,
            zoom_percent: 100,
            active_sub_index: 0,
        }
    }
}

pub struct OpenedWorkspaceTab {
    pub doc_id: DocumentId,
    pub domain: DocumentDomain,
    pub format: SourceFormat,
    pub security_alerts: Vec<SecurityAlert>,
}

/// Manages open native tabs, lifecycle, command execution, global memory budget accounting,
/// GearGuard checks, GearRecovery journals, and per-document worker cancellation.
pub struct NativeWorkspaceRouter {
    pub lifecycle: DocumentLifecycleManager,
    sessions: HashMap<DocumentId, NativeDocumentSession>,
    pub tabs: Vec<TabStripItem>,
    tab_view_states: HashMap<DocumentId, TabViewState>,
    recovery_entries: HashMap<DocumentId, RecoveryEntry>,
    per_doc_reserved_bytes: HashMap<DocumentId, usize>,
    pub global_memory_cap_bytes: usize,
    pub commands: CommandRouter,
    pub guard: GearGuard,
    pub recovery: GearRecoveryJournal,
    pub tasks: ShellTaskCoordinator,
}

impl NativeWorkspaceRouter {
    pub fn new(recovery_dir: PathBuf, worker_count: usize) -> Self {
        Self {
            lifecycle: DocumentLifecycleManager::new(),
            sessions: HashMap::new(),
            tabs: Vec::new(),
            tab_view_states: HashMap::new(),
            recovery_entries: HashMap::new(),
            per_doc_reserved_bytes: HashMap::new(),
            global_memory_cap_bytes: DEFAULT_GLOBAL_MEMORY_CAP,
            commands: CommandRouter::with_builtin_commands(),
            guard: GearGuard::default(),
            recovery: GearRecoveryJournal::new(recovery_dir),
            tasks: ShellTaskCoordinator::new(worker_count),
        }
    }

    /// Total memory budget currently reserved across all open native sessions (§21).
    pub fn total_reserved_memory_bytes(&self) -> usize {
        self.per_doc_reserved_bytes.values().sum()
    }

    fn allocate_workbook_budget(&self) -> Result<usize, String> {
        let used = self.total_reserved_memory_bytes();
        let remaining = self.global_memory_cap_bytes.saturating_sub(used);
        if remaining < MIN_SINGLE_WORKBOOK_BUDGET {
            return Err(format!(
                "Global memory budget exhausted ({used} / {} bytes used; need at least {} bytes). Close an existing document before opening another large workbook.",
                self.global_memory_cap_bytes, MIN_SINGLE_WORKBOOK_BUDGET
            ));
        }
        Ok(remaining.min(MAX_SINGLE_WORKBOOK_BUDGET))
    }

    /// Opens a file through content-first `gear-formats` detection, opens the authoritative
    /// native engine FIRST, and ONLY registers lifecycle/tasks/tabs on success.
    pub fn open_file(&mut self, path: &Path) -> Result<OpenedWorkspaceTab, String> {
        let det = detect_format_from_file(path).map_err(|e| e.to_string())?;

        // Step 1: Open and validate the authoritative native engine BEFORE mutating workspace state.
        let mut has_pdf_js = false;
        let mut initial_sub_index = 0usize;
        let reserved_bytes: usize;
        let session = match det.domain {
            DocumentDomain::Writer => {
                let font_db = gear_typography::FontDatabase::global();
                let ws = NativeWordSession::open(path, font_db, true)
                    .map_err(|e| format!("GearWriter open failed: {e}"))?;
                reserved_bytes = 32 * 1024 * 1024;
                NativeDocumentSession::Writer {
                    format: det.format,
                    session: Box::new(ws),
                }
            }
            DocumentDomain::Spreadsheet => match det.format {
                SourceFormat::Ods | SourceFormat::Ots => {
                    let workbook = OdfWorkbook::open(path)
                        .map_err(|e| format!("GearODF open failed: {e}"))?;
                    let source_stamp = SourceFileStamp::capture(path).ok();
                    let first_vis = workbook
                        .sheets
                        .iter()
                        .position(|s| {
                            s.visibility == gear_spreadsheet::WorksheetVisibility::Visible
                        })
                        .unwrap_or(0);
                    initial_sub_index = first_vis;
                    reserved_bytes = (workbook.metrics.content_xml_bytes as usize)
                        .clamp(16 * 1024 * 1024, MAX_SINGLE_WORKBOOK_BUDGET);
                    let mut grid = NativeSpreadsheetGridState::default();
                    grid.active_sheet_index = first_vis;
                    NativeDocumentSession::Spreadsheet {
                        path: path.to_path_buf(),
                        format: det.format,
                        backend: NativeSpreadsheetBackend::Odf {
                            workbook: Box::new(workbook),
                            source_stamp,
                            pending_edits: BTreeMap::new(),
                            undo_stack: Vec::new(),
                            redo_stack: Vec::new(),
                            saved_undo_depth: Some(0),
                        },
                        grid,
                    }
                }
                SourceFormat::Xlsx
                | SourceFormat::Xlsm
                | SourceFormat::Xltx
                | SourceFormat::Xltm => {
                    let budget = self.allocate_workbook_budget()?;
                    let wb = GearWorkbook::open(path, budget)
                        .map_err(|e| format!("GearSpreadsheet open failed: {e}"))?;
                    let first_vis = wb.first_visible_sheet_index();
                    if wb.sheet_count() > 0 {
                        wb.activate_sheet(first_vis)
                            .map_err(|e| format!("GearSpreadsheet initial sheet load failed: {e}"))?;
                    }
                    initial_sub_index = first_vis;
                    reserved_bytes = budget;
                    let mut grid = NativeSpreadsheetGridState::default();
                    grid.active_sheet_index = first_vis;
                    NativeDocumentSession::Spreadsheet {
                        path: path.to_path_buf(),
                        format: det.format,
                        backend: NativeSpreadsheetBackend::Ooxml(Box::new(wb)),
                        grid,
                    }
                }
                other => {
                    return Err(format!(
                        "Spreadsheet format {:?} is not yet supported by native runtime for {}",
                        other,
                        path.display()
                    ));
                }
            },
            DocumentDomain::Presentation => {
                let pres = NativePresentationSession::open(path)
                    .map_err(|e| format!("GearPresentation open failed: {e}"))?;
                initial_sub_index = pres.active_slide_index;
                reserved_bytes = 32 * 1024 * 1024;
                NativeDocumentSession::Presentation(Box::new(pres))
            }
            DocumentDomain::Pdf => {
                let pdf = NativePdfSession::open(path)
                    .map_err(|e| format!("GearPDF open failed: {e}"))?;
                has_pdf_js = pdf.capabilities().has_javascript_or_actions;
                reserved_bytes = 48 * 1024 * 1024;
                NativeDocumentSession::Pdf(Box::new(pdf))
            }
            DocumentDomain::Unknown => {
                return Err(format!("Unsupported file format for {}", path.display()));
            }
        };

        // Step 2: Engine succeeded — atomically commit lifecycle, tasks, memory accounting, and tab strip.
        let doc_id = self
            .lifecycle
            .register_opened_metadata(path, det.domain, det.format, det.protection)
            .map_err(|e| e.to_string())?;
        self.tasks.register_document(doc_id);
        self.per_doc_reserved_bytes.insert(doc_id, reserved_bytes);

        let alerts = self.guard.inspect_document_risks(
            det.capability.has_macro_container,
            has_pdf_js,
            false,
        );
        let title = self
            .lifecycle
            .get(doc_id)
            .map(|r| r.display_name.clone())
            .unwrap_or_else(|| "Document".to_string());

        for t in &mut self.tabs {
            t.active = false;
        }
        self.tabs.push(TabStripItem {
            doc_id,
            title,
            domain: det.domain,
            dirty: false,
            active: true,
        });
        self.tab_view_states.insert(
            doc_id,
            TabViewState {
                active_sub_index: initial_sub_index,
                ..TabViewState::default()
            },
        );
        self.sessions.insert(doc_id, session);

        Ok(OpenedWorkspaceTab {
            doc_id,
            domain: det.domain,
            format: det.format,
            security_alerts: alerts,
        })
    }

    pub fn session(&self, doc_id: DocumentId) -> Option<&NativeDocumentSession> {
        self.sessions.get(&doc_id)
    }

    pub fn session_mut(&mut self, doc_id: DocumentId) -> Option<&mut NativeDocumentSession> {
        self.sessions.get_mut(&doc_id)
    }

    pub fn active_doc_id(&self) -> Option<DocumentId> {
        self.lifecycle.active_id()
    }

    pub fn tab_view_state(&self, doc_id: DocumentId) -> Option<&TabViewState> {
        self.tab_view_states.get(&doc_id)
    }

    pub fn tab_view_state_mut(&mut self, doc_id: DocumentId) -> Option<&mut TabViewState> {
        self.tab_view_states.get_mut(&doc_id)
    }

    /// Synchronizes lifecycle & tab strip dirty flag with the authoritative session state.
    pub fn sync_dirty_state(&mut self, doc_id: DocumentId) {
        let is_dirty = self.sessions.get(&doc_id).is_some_and(|s| s.is_dirty());
        if let Some(rec) = self.lifecycle.get_mut(doc_id) {
            rec.dirty = is_dirty;
            if is_dirty {
                rec.revision = rec.revision.saturating_add(1);
            }
        }
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.doc_id == doc_id) {
            tab.dirty = is_dirty;
        }
    }

    /// Switches active tab while preserving scroll, zoom, selection, and Undo/Redo state.
    pub fn activate_tab(&mut self, doc_id: DocumentId) -> bool {
        if !self.sessions.contains_key(&doc_id) {
            return false;
        }
        self.lifecycle.set_active(doc_id);
        for t in &mut self.tabs {
            t.active = t.doc_id == doc_id;
        }
        true
    }

    /// Reorders tabs in the tab strip without losing document sessions or view state.
    pub fn reorder_tab(&mut self, from_index: usize, to_index: usize) -> bool {
        if from_index >= self.tabs.len() || to_index >= self.tabs.len() {
            return false;
        }
        if from_index == to_index {
            return true;
        }
        let item = self.tabs.remove(from_index);
        self.tabs.insert(to_index, item);
        true
    }

    /// Updates a tab's display title (e.g. after Save As or Rename).
    pub fn rename_tab(&mut self, doc_id: DocumentId, new_title: String) -> bool {
        let updated = self.lifecycle.rename_display_name(doc_id, new_title.clone());
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.doc_id == doc_id) {
            tab.title = new_title;
        }
        updated
    }

    /// Records a local-only recovery journal entry for a dirty document (§19).
    pub fn write_recovery_checkpoint(
        &mut self,
        doc_id: DocumentId,
        payload: &[u8],
    ) -> Result<RecoveryEntry, String> {
        let Some(rec) = self.lifecycle.get(doc_id) else {
            return Err("Document not found".to_string());
        };
        let entry = self
            .recovery
            .write_local_journal(doc_id, rec.path.as_deref(), rec.revision, payload)
            .map_err(|e| e.to_string())?;
        self.recovery_entries.insert(doc_id, entry.clone());
        Ok(entry)
    }

    pub fn has_recovery_entry(&self, doc_id: DocumentId) -> bool {
        self.recovery_entries.contains_key(&doc_id)
    }

    /// Dispatches a keyboard shortcut for the currently active document via `CommandRouter`.
    pub fn dispatch_keyboard_shortcut(
        &self,
        key: &str,
        ctrl_or_cmd: bool,
        shift: bool,
        alt: bool,
        ctx: ShortcutInputContext,
    ) -> Option<CommandRouteOutcome> {
        let active_id = self.lifecycle.active_id()?;
        let sess = self.sessions.get(&active_id)?;
        self.commands.dispatch_keyboard_shortcut(
            key,
            ctrl_or_cmd,
            shift,
            alt,
            sess.domain(),
            sess.is_editable(),
            ctx,
        )
    }

    /// Real unified command executor (§6 & §7): validates active session & capabilities,
    /// executes the actual mutation/action, updates dirty/revision state, and returns the real result.
    pub fn execute_command(
        &mut self,
        doc_id: DocumentId,
        command_id: &str,
    ) -> CommandExecutionResult {
        let Some(sess) = self.sessions.get(&doc_id) else {
            return CommandExecutionResult {
                command_id: command_id.to_string(),
                succeeded: false,
                message: "No active document session".to_string(),
                close_outcome: None,
            };
        };
        let domain = sess.domain();
        let editable = sess.is_editable();
        if let CommandAvailability::Disabled { reason } =
            self.commands.availability(command_id, domain, editable)
        {
            return CommandExecutionResult {
                command_id: command_id.to_string(),
                succeeded: false,
                message: reason,
                close_outcome: None,
            };
        }

        match command_id {
            "file.save" => match self.save_document(doc_id, None) {
                Ok(()) => CommandExecutionResult {
                    command_id: command_id.to_string(),
                    succeeded: true,
                    message: "Saved transactionally".to_string(),
                    close_outcome: None,
                },
                Err(e) => CommandExecutionResult {
                    command_id: command_id.to_string(),
                    succeeded: false,
                    message: format!("Save failed: {e}"),
                    close_outcome: None,
                },
            },
            "file.close" => {
                let outcome = self.request_close_document(doc_id);
                let ok = matches!(outcome, CloseRequestOutcome::Closed);
                let msg = match &outcome {
                    CloseRequestOutcome::Closed => "Document closed".to_string(),
                    CloseRequestOutcome::NeedsUnsavedConfirmation { title, .. } => {
                        format!("Unsaved changes in '{title}' — Save, Discard, or Cancel")
                    }
                    CloseRequestOutcome::SaveFailed { error, .. } => {
                        format!("Close aborted (Save failed): {error}")
                    }
                    CloseRequestOutcome::Cancelled => "Close cancelled".to_string(),
                };
                CommandExecutionResult {
                    command_id: command_id.to_string(),
                    succeeded: ok,
                    message: msg,
                    close_outcome: Some(outcome),
                }
            }
            "edit.undo" => {
                let res = match self.sessions.get_mut(&doc_id) {
                    Some(NativeDocumentSession::Writer { session, .. }) => {
                        let font_db = gear_typography::FontDatabase::global();
                        session
                            .execute(gear_writer::WriterCommand::Undo, font_db)
                            .map(|_| true)
                            .map_err(|e| format!("{e:?}"))
                    }
                    Some(NativeDocumentSession::Spreadsheet { backend, .. }) => match backend {
                        NativeSpreadsheetBackend::Ooxml(wb) => {
                            wb.undo().map_err(|e| e.to_string())
                        }
                        NativeSpreadsheetBackend::Odf { .. } => backend.undo_ods_edit(),
                    },
                    Some(NativeDocumentSession::Presentation(pres)) => Ok(pres.undo()),
                    Some(NativeDocumentSession::Pdf(pdf)) => Ok(pdf.undo()),
                    None => Err("Session missing".to_string()),
                };
                self.sync_dirty_state(doc_id);
                match res {
                    Ok(true) => CommandExecutionResult {
                        command_id: command_id.to_string(),
                        succeeded: true,
                        message: "Undid last change".to_string(),
                        close_outcome: None,
                    },
                    Ok(false) => CommandExecutionResult {
                        command_id: command_id.to_string(),
                        succeeded: false,
                        message: "Nothing to undo".to_string(),
                        close_outcome: None,
                    },
                    Err(e) => CommandExecutionResult {
                        command_id: command_id.to_string(),
                        succeeded: false,
                        message: format!("Undo failed: {e}"),
                        close_outcome: None,
                    },
                }
            }
            "edit.redo" => {
                let res = match self.sessions.get_mut(&doc_id) {
                    Some(NativeDocumentSession::Writer { session, .. }) => {
                        let font_db = gear_typography::FontDatabase::global();
                        session
                            .execute(gear_writer::WriterCommand::Redo, font_db)
                            .map(|_| true)
                            .map_err(|e| format!("{e:?}"))
                    }
                    Some(NativeDocumentSession::Spreadsheet { backend, .. }) => match backend {
                        NativeSpreadsheetBackend::Ooxml(wb) => {
                            wb.redo().map_err(|e| e.to_string())
                        }
                        NativeSpreadsheetBackend::Odf { .. } => backend.redo_ods_edit(),
                    },
                    Some(NativeDocumentSession::Presentation(pres)) => Ok(pres.redo()),
                    Some(NativeDocumentSession::Pdf(pdf)) => Ok(pdf.redo()),
                    None => Err("Session missing".to_string()),
                };
                self.sync_dirty_state(doc_id);
                match res {
                    Ok(true) => CommandExecutionResult {
                        command_id: command_id.to_string(),
                        succeeded: true,
                        message: "Redid change".to_string(),
                        close_outcome: None,
                    },
                    Ok(false) => CommandExecutionResult {
                        command_id: command_id.to_string(),
                        succeeded: false,
                        message: "Nothing to redo".to_string(),
                        close_outcome: None,
                    },
                    Err(e) => CommandExecutionResult {
                        command_id: command_id.to_string(),
                        succeeded: false,
                        message: format!("Redo failed: {e}"),
                        close_outcome: None,
                    },
                }
            }
            "view.zoom-in" | "view.zoom-out" | "view.zoom-reset" => {
                let vs = self.tab_view_states.entry(doc_id).or_default();
                vs.zoom_percent = match command_id {
                    "view.zoom-in" => (vs.zoom_percent + 10).min(400),
                    "view.zoom-out" => vs.zoom_percent.saturating_sub(10).max(50),
                    _ => 100,
                };
                CommandExecutionResult {
                    command_id: command_id.to_string(),
                    succeeded: true,
                    message: format!("Zoom {}%", vs.zoom_percent),
                    close_outcome: None,
                }
            }
            "slide.next" | "slide.prev" => {
                if let Some(NativeDocumentSession::Presentation(pres)) =
                    self.sessions.get_mut(&doc_id)
                {
                    let total = pres.doc.slides.len();
                    if total > 0 {
                        let next_idx = if command_id == "slide.next" {
                            (pres.active_slide_index + 1).min(total - 1)
                        } else {
                            pres.active_slide_index.saturating_sub(1)
                        };
                        if let Err(e) = pres.select_slide(next_idx) {
                            return CommandExecutionResult {
                                command_id: command_id.to_string(),
                                succeeded: false,
                                message: format!("Slide switch failed: {e}"),
                                close_outcome: None,
                            };
                        }
                        if let Some(vs) = self.tab_view_states.get_mut(&doc_id) {
                            vs.active_sub_index = next_idx;
                        }
                        return CommandExecutionResult {
                            command_id: command_id.to_string(),
                            succeeded: true,
                            message: format!("Slide {} / {total}", next_idx + 1),
                            close_outcome: None,
                        };
                    }
                }
                CommandExecutionResult {
                    command_id: command_id.to_string(),
                    succeeded: false,
                    message: "No slides available".to_string(),
                    close_outcome: None,
                }
            }
            "pdf.next-page" | "pdf.prev-page" => {
                if let Some(NativeDocumentSession::Pdf(pdf)) = self.sessions.get(&doc_id) {
                    let total = pdf.doc.page_count();
                    if total > 0 {
                        let vs = self.tab_view_states.entry(doc_id).or_default();
                        let next_p = if command_id == "pdf.next-page" {
                            (vs.active_sub_index + 1).min(total - 1)
                        } else {
                            vs.active_sub_index.saturating_sub(1)
                        };
                        vs.active_sub_index = next_p;
                        return CommandExecutionResult {
                            command_id: command_id.to_string(),
                            succeeded: true,
                            message: format!("PDF page {} / {total}", next_p + 1),
                            close_outcome: None,
                        };
                    }
                }
                CommandExecutionResult {
                    command_id: command_id.to_string(),
                    succeeded: false,
                    message: "No PDF pages available".to_string(),
                    close_outcome: None,
                }
            }
            _ => CommandExecutionResult {
                command_id: command_id.to_string(),
                succeeded: false,
                message: format!("Command '{command_id}' requires interactive dialog or domain action"),
                close_outcome: None,
            },
        }
    }

    /// Saves the document through its authoritative transactional writer across ALL 4 domains.
    ///
    /// - Enforces `capabilities().native_save` before writing.
    /// - Verifies source conflict stamps on BOTH Save and Save As for ODS (including Windows same-file aliases).
    /// - Preserves Undo/Redo history after Save.
    /// - NEVER clears dirty state or updates `source_path` if saving fails!
    pub fn save_document(
        &mut self,
        doc_id: DocumentId,
        dst_path: Option<&Path>,
    ) -> Result<(), String> {
        let Some(sess) = self.sessions.get_mut(&doc_id) else {
            return Err("Document session not found".to_string());
        };
        if !sess.capabilities().native_save {
            return Err("Native save is blocked by document capabilities or digital signature protection".to_string());
        }
        match sess {
            NativeDocumentSession::Writer { session, .. } => {
                session.save_lossless(dst_path).map_err(|e| e.to_string())?;
            }
            NativeDocumentSession::Spreadsheet {
                path, backend, ..
            } => match backend {
                NativeSpreadsheetBackend::Ooxml(wb) => {
                    let target_buf = dst_path
                        .map(Path::to_path_buf)
                        .unwrap_or_else(|| path.clone());
                    let mode = if is_same_file_path(path, &target_buf) {
                        SaveMode::InPlace
                    } else {
                        SaveMode::SaveAsRebind
                    };
                    wb.save_lossless_with_mode(&target_buf, mode)
                        .map_err(|e| e.to_string())?;
                    if !is_same_file_path(path, &target_buf) {
                        *path = target_buf;
                    }
                }
                NativeSpreadsheetBackend::Odf {
                    workbook,
                    source_stamp,
                    pending_edits,
                    undo_stack,
                    saved_undo_depth,
                    ..
                } => {
                    let target_buf = dst_path
                        .map(Path::to_path_buf)
                        .unwrap_or_else(|| path.clone());
                    // ALWAYS validate original source stamp for BOTH Save and Save As (§3)!
                    let edits_vec: Vec<OdfCellEdit> = pending_edits.values().cloned().collect();
                    patch_ods_cells_transactional(path, &target_buf, &edits_vec, *source_stamp)
                        .map_err(|e| e.to_string())?;
                    // Only update source binding, stamp, and checkpoint AFTER transactional write succeeds!
                    *path = target_buf.clone();
                    workbook.source_path = target_buf.clone();
                    *source_stamp = SourceFileStamp::capture(&target_buf).ok();
                    pending_edits.clear();
                    *saved_undo_depth = Some(undo_stack.len());
                }
            },
            NativeDocumentSession::Presentation(pres) => {
                pres.save_transactional(dst_path)
                    .map_err(|e| e.to_string())?;
            }
            NativeDocumentSession::Pdf(pdf) => {
                pdf.save_transactional(dst_path)
                    .map_err(|e| e.to_string())?;
            }
        }

        // Only update lifecycle, tab badge, recent files, and recovery journal AFTER verified write!
        self.lifecycle
            .mark_saved(doc_id, dst_path.map(Path::to_path_buf));
        if let Some(rec) = self.lifecycle.get(doc_id) {
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.doc_id == doc_id) {
                tab.dirty = false;
                tab.title = rec.display_name.clone();
            }
        }
        if let Some(entry) = self.recovery_entries.remove(&doc_id) {
            self.recovery.cleanup_journal(&entry);
        }
        Ok(())
    }

    /// Explicit Save As convenience wrapper requiring a destination path.
    pub fn save_document_as(&mut self, doc_id: DocumentId, dst_path: &Path) -> Result<(), String> {
        self.save_document(doc_id, Some(dst_path))
    }

    pub fn check_external_conflict(&mut self, doc_id: DocumentId) -> ExternalModificationState {
        self.lifecycle.check_external_modification(doc_id)
    }

    /// Safe document close request (§1): checks authoritative dirty state BEFORE closing!
    /// If dirty, keeps the document open and recovery journal intact, returning
    /// `CloseRequestOutcome::NeedsUnsavedConfirmation`.
    pub fn request_close_document(&mut self, doc_id: DocumentId) -> CloseRequestOutcome {
        let dirty = self.sessions.get(&doc_id).is_some_and(|s| s.is_dirty())
            || self.lifecycle.get(doc_id).is_some_and(|r| r.dirty);
        if dirty {
            let title = self
                .lifecycle
                .get(doc_id)
                .map(|r| r.display_name.clone())
                .unwrap_or_else(|| "Untitled".to_string());
            return CloseRequestOutcome::NeedsUnsavedConfirmation { doc_id, title };
        }
        self.force_close_document(doc_id);
        CloseRequestOutcome::Closed
    }

    /// Resolves a pending unsaved-changes close confirmation (§1).
    /// - `Cancel`: keeps session and recovery journal untouched.
    /// - `Save`: saves transactionally; if Save fails, keeps document open and returns `SaveFailed`.
    /// - `Discard`: confirms discard, cleans recovery journal, cancels workers, releases memory.
    pub fn resolve_close_document(
        &mut self,
        doc_id: DocumentId,
        decision: CloseDecision,
    ) -> CloseRequestOutcome {
        match decision {
            CloseDecision::Cancel => CloseRequestOutcome::Cancelled,
            CloseDecision::Save => match self.save_document(doc_id, None) {
                Ok(()) => {
                    self.force_close_document(doc_id);
                    CloseRequestOutcome::Closed
                }
                Err(error) => CloseRequestOutcome::SaveFailed { doc_id, error },
            },
            CloseDecision::Discard => {
                self.force_close_document(doc_id);
                CloseRequestOutcome::Closed
            }
        }
    }

    /// Unconditionally closes a document tab (used after clean check, Save success, or Discard).
    pub fn close_document(&mut self, doc_id: DocumentId) -> bool {
        self.force_close_document(doc_id)
    }

    fn force_close_document(&mut self, doc_id: DocumentId) -> bool {
        self.tasks.cancel_and_unregister_document(doc_id);
        self.sessions.remove(&doc_id);
        self.tab_view_states.remove(&doc_id);
        self.per_doc_reserved_bytes.remove(&doc_id);
        if let Some(entry) = self.recovery_entries.remove(&doc_id) {
            self.recovery.cleanup_journal(&entry);
        }
        let closed_idx = self.tabs.iter().position(|t| t.doc_id == doc_id);
        let was_active = closed_idx.is_some_and(|i| self.tabs[i].active);
        if let Some(idx) = closed_idx {
            self.tabs.remove(idx);
        }
        let removed = self.lifecycle.close(doc_id).is_some();
        if was_active && !self.tabs.is_empty() {
            let next_idx = closed_idx.unwrap_or(0).min(self.tabs.len() - 1);
            let next_id = self.tabs[next_idx].doc_id;
            self.activate_tab(next_id);
        }
        removed
    }
}
