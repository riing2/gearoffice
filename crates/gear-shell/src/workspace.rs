// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearShell 3.1 — Native Multi-Engine Workspace Router (`crates/gear-shell/src/workspace.rs`).
//!
//! Routes EVERY office domain directly to its independent authoritative Gear engine:
//! - Writer       -> `gear_writer::NativeWordSession`
//! - Spreadsheet  -> `NativeSpreadsheetBackend` (`gear_spreadsheet::GearWorkbook` for XLSX/XLSM,
//!                   `gear_odf::OdfWorkbook` + transactional ODS patcher for ODS/OTS)
//! - Presentation -> `gear_presentation::NativePresentationSession`
//! - PDF          -> `gear_pdf_ui::NativePdfSession`
//!
//! ZERO dependency on `ibis-doc-model::Presentation`!
//! Guarantees:
//! - Opening a file validates and opens the authoritative native engine BEFORE registering in
//!   lifecycle, worker scheduler, or tab strip (zero ghost tabs or leaked workers on failure).
//! - Saving routes through each domain's transactional lossless saver, preserving Undo/Redo
//!   after Save and NEVER clearing dirty state if saving fails.
//! - Source format identity is preserved verbatim (ODS stays ODS; never silently converted to XLSX).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gear_formats::{DocumentDomain, SourceFormat, detect_format_from_file};
use gear_odf::{
    OdfCellEdit, OdfWorkbook, SourceFileStamp, patch_ods_cells_transactional,
};
use gear_pdf_ui::NativePdfSession;
use gear_presentation::NativePresentationSession;
use gear_spreadsheet::{
    GearWorkbook, NativeSpreadsheetGridState, NativeWorkbookRuntime, SaveMode, ViewportSlice,
};
use gear_writer::NativeWordSession;

use crate::commands::{CommandRouteOutcome, CommandRouter, ShortcutInputContext};
use crate::lifecycle::{DocumentId, DocumentLifecycleManager, ExternalModificationState};
use crate::recovery::{GearGuard, GearRecoveryJournal, RecoveryEntry, SecurityAlert};
use crate::scheduler::ShellTaskCoordinator;
use crate::ui_shell::TabStripItem;

/// Default per-workbook memory budget for progressive OOXML streaming (256 MiB).
const DEFAULT_SPREADSHEET_MEMORY_BUDGET: usize = 256 * 1024 * 1024;

/// Authoritative native spreadsheet backend preserving exact source format identity.
pub enum NativeSpreadsheetBackend {
    /// OOXML `.xlsx` / `.xlsm` / `.xltx` / `.xltm` backed by `GearWorkbook`.
    Ooxml(Box<GearWorkbook>),
    /// OpenDocument `.ods` / `.ots` backed by `OdfWorkbook` + lossless streaming transactional saver.
    Odf {
        workbook: Box<OdfWorkbook>,
        source_stamp: Option<SourceFileStamp>,
        pending_edits: Vec<OdfCellEdit>,
        undo_stack: Vec<OdfCellEdit>,
        redo_stack: Vec<OdfCellEdit>,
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
            Self::Ooxml(wb) => NativeWorkbookRuntime::query_viewport(wb.as_ref(), sheet_idx, r0, r1, c0, c1),
            Self::Odf { workbook, .. } => {
                let cells = workbook
                    .sheets
                    .get(sheet_idx)
                    .map(|s| {
                        s.store
                            .query_viewport(r0, r1, c0, c1, |st| {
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

    pub fn is_dirty(&self) -> bool {
        match self {
            Self::Ooxml(wb) => wb.is_dirty(),
            Self::Odf { pending_edits, .. } => !pending_edits.is_empty(),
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

/// Authoritative native document session — NEVER wraps `ibis-doc-model::Presentation`!
pub enum NativeDocumentSession {
    Writer(Box<NativeWordSession>),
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
            Self::Writer(_) => DocumentDomain::Writer,
            Self::Spreadsheet { .. } => DocumentDomain::Spreadsheet,
            Self::Presentation(_) => DocumentDomain::Presentation,
            Self::Pdf(_) => DocumentDomain::Pdf,
        }
    }

    pub fn source_format(&self) -> SourceFormat {
        match self {
            Self::Writer(_) => SourceFormat::Docx,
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

    pub fn is_dirty(&self) -> bool {
        match self {
            Self::Writer(ws) => ws.is_dirty(),
            Self::Spreadsheet { backend, .. } => backend.is_dirty(),
            Self::Presentation(pres) => pres.is_dirty(),
            Self::Pdf(pdf) => pdf.is_dirty(),
        }
    }

    pub fn is_editable(&self) -> bool {
        match self {
            Self::Writer(_) => true,
            Self::Spreadsheet { .. } => true,
            Self::Presentation(_) => true,
            Self::Pdf(pdf) => !pdf.capabilities().has_digital_signatures,
        }
    }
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

/// Manages open native tabs, lifecycle, command routing, GearGuard checks, GearRecovery journals,
/// and per-document worker cancellation.
pub struct NativeWorkspaceRouter {
    pub lifecycle: DocumentLifecycleManager,
    sessions: HashMap<DocumentId, NativeDocumentSession>,
    pub tabs: Vec<TabStripItem>,
    tab_view_states: HashMap<DocumentId, TabViewState>,
    recovery_entries: HashMap<DocumentId, RecoveryEntry>,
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
            commands: CommandRouter::with_builtin_commands(),
            guard: GearGuard::default(),
            recovery: GearRecoveryJournal::new(recovery_dir),
            tasks: ShellTaskCoordinator::new(worker_count),
        }
    }

    /// Opens a file through content-first `gear-formats` detection, opens the authoritative
    /// native engine FIRST, and ONLY registers lifecycle/tasks/tabs on success.
    ///
    /// Guarantees ZERO ghost tabs, ZERO leaked worker groups, and preserves the existing
    /// active document if format detection, parsing, or password verification fails!
    pub fn open_file(&mut self, path: &Path) -> Result<OpenedWorkspaceTab, String> {
        let det = detect_format_from_file(path).map_err(|e| e.to_string())?;

        // Step 1: Open and validate the authoritative native engine BEFORE mutating workspace state.
        let mut has_pdf_js = false;
        let mut initial_sub_index = 0usize;
        let session = match det.domain {
            DocumentDomain::Writer => {
                let font_db = gear_typography::FontDatabase::global();
                let ws = NativeWordSession::open(path, font_db, true)
                    .map_err(|e| format!("GearWriter open failed: {e}"))?;
                NativeDocumentSession::Writer(Box::new(ws))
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
                    let mut grid = NativeSpreadsheetGridState::default();
                    grid.active_sheet_index = first_vis;
                    NativeDocumentSession::Spreadsheet {
                        path: path.to_path_buf(),
                        format: det.format,
                        backend: NativeSpreadsheetBackend::Odf {
                            workbook: Box::new(workbook),
                            source_stamp,
                            pending_edits: Vec::new(),
                            undo_stack: Vec::new(),
                            redo_stack: Vec::new(),
                        },
                        grid,
                    }
                }
                SourceFormat::Xlsx
                | SourceFormat::Xlsm
                | SourceFormat::Xltx
                | SourceFormat::Xltm => {
                    let wb = GearWorkbook::open(path, DEFAULT_SPREADSHEET_MEMORY_BUDGET)
                        .map_err(|e| format!("GearSpreadsheet open failed: {e}"))?;
                    let first_vis = wb.first_visible_sheet_index();
                    if wb.sheet_count() > 0 {
                        wb.activate_sheet(first_vis)
                            .map_err(|e| format!("GearSpreadsheet initial sheet load failed: {e}"))?;
                    }
                    initial_sub_index = first_vis;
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
                NativeDocumentSession::Presentation(Box::new(pres))
            }
            DocumentDomain::Pdf => {
                let pdf = NativePdfSession::open(path)
                    .map_err(|e| format!("GearPDF open failed: {e}"))?;
                has_pdf_js = pdf.capabilities().has_javascript_or_actions;
                NativeDocumentSession::Pdf(Box::new(pdf))
            }
            DocumentDomain::Unknown => {
                return Err(format!("Unsupported file format for {}", path.display()));
            }
        };

        // Step 2: Engine succeeded — now atomically commit lifecycle, tasks, session, and tab strip.
        let doc_id = self
            .lifecycle
            .register_opened_metadata(path, det.domain, det.format, det.protection)
            .map_err(|e| e.to_string())?;
        self.tasks.register_document(doc_id);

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

    /// Records a local-only recovery journal entry for a dirty document.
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

    /// Saves the document through its authoritative transactional writer across ALL 4 domains.
    ///
    /// - Preserves Undo/Redo history after Save.
    /// - Updates path, source stamp/identity, display title, recent files, and cleans up
    ///   recovery journal ONLY when the transactional write succeeds.
    /// - NEVER clears dirty state if saving fails!
    pub fn save_document(
        &mut self,
        doc_id: DocumentId,
        dst_path: Option<&Path>,
    ) -> Result<(), String> {
        let Some(sess) = self.sessions.get_mut(&doc_id) else {
            return Err("Document session not found".to_string());
        };
        match sess {
            NativeDocumentSession::Writer(ws) => {
                ws.save_lossless(dst_path).map_err(|e| e.to_string())?;
            }
            NativeDocumentSession::Spreadsheet {
                path, backend, ..
            } => match backend {
                NativeSpreadsheetBackend::Ooxml(wb) => {
                    let target = dst_path.unwrap_or(path.as_path());
                    let mode = if target == path.as_path() {
                        SaveMode::InPlace
                    } else {
                        SaveMode::SaveAsRebind
                    };
                    wb.save_lossless_with_mode(target, mode)
                        .map_err(|e| e.to_string())?;
                    if target != path.as_path() {
                        *path = target.to_path_buf();
                    }
                }
                NativeSpreadsheetBackend::Odf {
                    workbook,
                    source_stamp,
                    pending_edits,
                    ..
                } => {
                    let target_buf = dst_path
                        .map(Path::to_path_buf)
                        .unwrap_or_else(|| path.clone());
                    let expected_stamp = if target_buf == *path {
                        *source_stamp
                    } else {
                        None
                    };
                    patch_ods_cells_transactional(path, &target_buf, pending_edits, expected_stamp)
                        .map_err(|e| e.to_string())?;
                    *path = target_buf.clone();
                    workbook.source_path = target_buf.clone();
                    *source_stamp = SourceFileStamp::capture(&target_buf).ok();
                    pending_edits.clear();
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

    /// Closes a document tab, immediately cancelling all associated background workers and
    /// selecting a neighboring tab if the closed tab was active.
    pub fn close_document(&mut self, doc_id: DocumentId) -> bool {
        self.tasks.cancel_and_unregister_document(doc_id);
        self.sessions.remove(&doc_id);
        self.tab_view_states.remove(&doc_id);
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
