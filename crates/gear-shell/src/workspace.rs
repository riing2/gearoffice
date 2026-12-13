// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearShell 2.0 — Native Multi-Engine Workspace Router (`crates/gear-shell/src/workspace.rs`).
//!
//! Routes EVERY office domain directly to its independent authoritative Gear engine:
//! - Writer       -> `gear_writer::NativeWordSession`
//! - Spreadsheet  -> `gear_spreadsheet::NativeSpreadsheetGridState` + `gear_odf` / `gear_spreadsheet`
//! - Presentation -> `gear_presentation_model::PresentationDocument`
//! - PDF          -> `gear_pdf_ui::NativePdfSession`
//!
//! ZERO dependency on `ibis-doc-model::Presentation`!

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gear_formats::{DocumentDomain, SourceFormat, detect_format_from_file};
use gear_pdf_ui::NativePdfSession;
use gear_presentation_model::PresentationDocument;
use gear_spreadsheet::NativeSpreadsheetGridState;
use gear_writer::NativeWordSession;

use crate::lifecycle::{DocumentId, DocumentLifecycleManager, ExternalModificationState};
use crate::recovery::{GearGuard, GearRecoveryJournal, SecurityAlert};
use crate::scheduler::ShellTaskCoordinator;

/// Authoritative native document session — NEVER wraps `ibis-doc-model::Presentation`!
pub enum NativeDocumentSession {
    Writer(Box<NativeWordSession>),
    Spreadsheet {
        path: Option<PathBuf>,
        format: SourceFormat,
        grid: NativeSpreadsheetGridState,
    },
    Presentation {
        path: Option<PathBuf>,
        format: SourceFormat,
        doc: Box<PresentationDocument>,
    },
    Pdf(Box<NativePdfSession>),
}

impl NativeDocumentSession {
    pub fn domain(&self) -> DocumentDomain {
        match self {
            Self::Writer(_) => DocumentDomain::Writer,
            Self::Spreadsheet { .. } => DocumentDomain::Spreadsheet,
            Self::Presentation { .. } => DocumentDomain::Presentation,
            Self::Pdf(_) => DocumentDomain::Pdf,
        }
    }
}

pub struct OpenedWorkspaceTab {
    pub doc_id: DocumentId,
    pub domain: DocumentDomain,
    pub format: SourceFormat,
    pub security_alerts: Vec<SecurityAlert>,
}

/// Manages open native tabs, lifecycle, GearGuard checks, GearRecovery journals, and worker cancellation.
pub struct NativeWorkspaceRouter {
    pub lifecycle: DocumentLifecycleManager,
    sessions: HashMap<DocumentId, NativeDocumentSession>,
    pub guard: GearGuard,
    pub recovery: GearRecoveryJournal,
    pub tasks: ShellTaskCoordinator,
}

impl NativeWorkspaceRouter {
    pub fn new(recovery_dir: PathBuf, worker_count: usize) -> Self {
        Self {
            lifecycle: DocumentLifecycleManager::new(),
            sessions: HashMap::new(),
            guard: GearGuard::default(),
            recovery: GearRecoveryJournal::new(recovery_dir),
            tasks: ShellTaskCoordinator::new(worker_count),
        }
    }

    /// Opens a file through content-first `gear-formats` detection, enforces `GearGuard`,
    /// registers per-document task cancellation, and attaches the authoritative native engine.
    pub fn open_file(&mut self, path: &Path) -> Result<OpenedWorkspaceTab, String> {
        let det = detect_format_from_file(path).map_err(|e| e.to_string())?;
        let doc_id = self
            .lifecycle
            .register_opened_file(path)
            .map_err(|e| e.to_string())?;
        self.tasks.register_document(doc_id);

        let mut has_pdf_js = false;
        let session = match det.domain {
            DocumentDomain::Writer => {
                let font_db = gear_typography::FontDatabase::global();
                let ws = NativeWordSession::open(path, font_db, true)
                    .map_err(|e| format!("GearWriter open failed: {e}"))?;
                NativeDocumentSession::Writer(Box::new(ws))
            }
            DocumentDomain::Spreadsheet => NativeDocumentSession::Spreadsheet {
                path: Some(path.to_path_buf()),
                format: det.format,
                grid: NativeSpreadsheetGridState::default(),
            },
            DocumentDomain::Presentation => {
                let (_idx, doc) = gear_presentation_formats::open_presentation_metadata(path)
                    .map_err(|e| format!("GearPresentation open failed: {e}"))?;
                NativeDocumentSession::Presentation {
                    path: Some(path.to_path_buf()),
                    format: det.format,
                    doc: Box::new(doc),
                }
            }
            DocumentDomain::Pdf => {
                let pdf = NativePdfSession::open(path)
                    .map_err(|e| format!("GearPDF open failed: {e}"))?;
                has_pdf_js = pdf.capabilities().has_javascript_or_actions;
                NativeDocumentSession::Pdf(Box::new(pdf))
            }
            DocumentDomain::Unknown => {
                self.lifecycle.close(doc_id);
                self.tasks.cancel_and_unregister_document(doc_id);
                return Err(format!("Unsupported file format for {}", path.display()));
            }
        };

        let alerts = self.guard.inspect_document_risks(
            det.capability.has_macro_container,
            has_pdf_js,
            false,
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

    /// Saves the active native document through its authoritative transactional writer (§4).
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
            NativeDocumentSession::Pdf(pdf) => {
                pdf.save_transactional(dst_path)
                    .map_err(|e| e.to_string())?;
            }
            NativeDocumentSession::Spreadsheet { .. }
            | NativeDocumentSession::Presentation { .. } => {
                return Err("Use format-specific transactional changeset saver for Spreadsheet/Presentation".to_string());
            }
        }
        self.lifecycle
            .mark_saved(doc_id, dst_path.map(Path::to_path_buf));
        Ok(())
    }

    pub fn check_external_conflict(&mut self, doc_id: DocumentId) -> ExternalModificationState {
        self.lifecycle.check_external_modification(doc_id)
    }

    /// Closes a document tab, immediately cancelling all associated background workers (§4).
    pub fn close_document(&mut self, doc_id: DocumentId) -> bool {
        self.tasks.cancel_and_unregister_document(doc_id);
        self.sessions.remove(&doc_id);
        self.lifecycle.close(doc_id).is_some()
    }
}
