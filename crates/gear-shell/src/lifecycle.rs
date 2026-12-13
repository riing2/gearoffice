// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Unified Document Lifecycle Manager (`gear-shell` 1.0, §1, §2).
//!
//! Manages New, Open, Close, Reload, Save, Save As, Export, Recent Files, External Modification
//! Detection, Password State, and Unsaved Changes Confirmation across Writer, Spreadsheet,
//! Presentation, and PDF with stable `DocumentId` and source format identity.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use gear_formats::{DocumentDomain, ProtectionState, SourceFormat};

static NEXT_DOC_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DocumentId(pub u64);

impl DocumentId {
    pub fn next() -> Self {
        Self(NEXT_DOC_ID.fetch_add(1, Ordering::Relaxed))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentLifecycleState {
    Opening,
    Active,
    Saving,
    Closing,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExternalModificationState {
    Unchanged,
    ModifiedExternally,
    DeletedExternally,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveDisposition {
    NativeSave,
    RequiresSaveAs,
    BlockedByProtection,
}

#[derive(Clone, Debug)]
pub struct DocumentSessionRecord {
    pub id: DocumentId,
    pub domain: DocumentDomain,
    pub source_format: SourceFormat,
    pub path: Option<PathBuf>,
    pub display_name: String,
    pub revision: u64,
    pub dirty: bool,
    pub protection: ProtectionState,
    pub state: DocumentLifecycleState,
    pub external_mod: ExternalModificationState,
    pub last_file_len: Option<u64>,
}

impl DocumentSessionRecord {
    pub fn save_disposition(&self) -> SaveDisposition {
        if self.protection != ProtectionState::None {
            return SaveDisposition::BlockedByProtection;
        }
        if self.path.is_none() || self.source_format.is_template() {
            return SaveDisposition::RequiresSaveAs;
        }
        SaveDisposition::NativeSave
    }

    pub fn requires_unsaved_confirmation(&self) -> bool {
        self.dirty
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentFileEntry {
    pub path: PathBuf,
    pub format: SourceFormat,
    pub domain: DocumentDomain,
}

#[derive(Default)]
pub struct DocumentLifecycleManager {
    sessions: HashMap<DocumentId, DocumentSessionRecord>,
    active_id: Option<DocumentId>,
    recent_files: Vec<RecentFileEntry>,
    max_recent: usize,
}

impl DocumentLifecycleManager {
    pub fn new() -> Self {
        Self {
            sessions: HashMap::new(),
            active_id: None,
            recent_files: Vec::new(),
            max_recent: 32,
        }
    }

    pub fn open_new(&mut self, domain: DocumentDomain, format: SourceFormat) -> DocumentId {
        let id = DocumentId::next();
        let display_name = format!("Untitled.{}", format.extension());
        let rec = DocumentSessionRecord {
            id,
            domain,
            source_format: format,
            path: None,
            display_name,
            revision: 0,
            dirty: false,
            protection: ProtectionState::None,
            state: DocumentLifecycleState::Active,
            external_mod: ExternalModificationState::Unchanged,
            last_file_len: None,
        };
        self.sessions.insert(id, rec);
        self.active_id = Some(id);
        id
    }

    /// Registers an opened file using content-first `gear_formats::detect_format_from_file`.
    pub fn register_opened_file(&mut self, path: &Path) -> std::io::Result<DocumentId> {
        let det = gear_formats::detect_format_from_file(path)?;
        self.register_opened_metadata(path, det.domain, det.format, det.protection)
    }

    /// Registers an already-validated file after its authoritative native engine has opened.
    /// Calling this ONLY after engine open succeeds prevents ghost documents on parse/password failure.
    pub fn register_opened_metadata(
        &mut self,
        path: &Path,
        domain: DocumentDomain,
        format: SourceFormat,
        protection: ProtectionState,
    ) -> std::io::Result<DocumentId> {
        let len = std::fs::metadata(path).ok().map(|m| m.len());
        let id = DocumentId::next();
        let display_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Document".to_string());
        let rec = DocumentSessionRecord {
            id,
            domain,
            source_format: format,
            path: Some(path.to_path_buf()),
            display_name,
            revision: 0,
            dirty: false,
            protection,
            state: DocumentLifecycleState::Active,
            external_mod: ExternalModificationState::Unchanged,
            last_file_len: len,
        };
        self.sessions.insert(id, rec);
        self.active_id = Some(id);
        self.push_recent(RecentFileEntry {
            path: path.to_path_buf(),
            format,
            domain,
        });
        Ok(id)
    }

    pub fn active_id(&self) -> Option<DocumentId> {
        self.active_id
    }

    pub fn set_active(&mut self, id: DocumentId) -> bool {
        if self.sessions.contains_key(&id) {
            self.active_id = Some(id);
            true
        } else {
            false
        }
    }

    pub fn rename_display_name(&mut self, id: DocumentId, new_name: String) -> bool {
        if let Some(s) = self.sessions.get_mut(&id) {
            s.display_name = new_name;
            true
        } else {
            false
        }
    }

    pub fn session_count(&self) -> usize {
        self.sessions.len()
    }

    pub fn active(&self) -> Option<&DocumentSessionRecord> {
        self.active_id.and_then(|id| self.sessions.get(&id))
    }

    pub fn get(&self, id: DocumentId) -> Option<&DocumentSessionRecord> {
        self.sessions.get(&id)
    }

    pub fn get_mut(&mut self, id: DocumentId) -> Option<&mut DocumentSessionRecord> {
        self.sessions.get_mut(&id)
    }

    pub fn mark_edited(&mut self, id: DocumentId) {
        if let Some(s) = self.sessions.get_mut(&id) {
            s.revision = s.revision.saturating_add(1);
            s.dirty = true;
        }
    }

    pub fn mark_saved(&mut self, id: DocumentId, new_path: Option<PathBuf>) {
        let mut recent_to_push = None;
        if let Some(s) = self.sessions.get_mut(&id) {
            if let Some(p) = new_path {
                s.last_file_len = std::fs::metadata(&p).ok().map(|m| m.len());
                s.display_name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| s.display_name.clone());
                recent_to_push = Some(RecentFileEntry {
                    path: p.clone(),
                    format: s.source_format,
                    domain: s.domain,
                });
                s.path = Some(p);
            } else if let Some(ref p) = s.path {
                s.last_file_len = std::fs::metadata(p).ok().map(|m| m.len());
            }
            s.dirty = false;
            s.external_mod = ExternalModificationState::Unchanged;
        }
        if let Some(entry) = recent_to_push {
            self.push_recent(entry);
        }
    }

    /// Checks whether the backing file changed or disappeared externally (§2).
    pub fn check_external_modification(&mut self, id: DocumentId) -> ExternalModificationState {
        let Some(s) = self.sessions.get_mut(&id) else {
            return ExternalModificationState::Unchanged;
        };
        let Some(ref p) = s.path else {
            return ExternalModificationState::Unchanged;
        };
        match std::fs::metadata(p) {
            Ok(meta) => {
                if s.last_file_len.is_some_and(|prev| prev != meta.len()) {
                    s.external_mod = ExternalModificationState::ModifiedExternally;
                } else {
                    s.external_mod = ExternalModificationState::Unchanged;
                }
            }
            Err(_) => {
                s.external_mod = ExternalModificationState::DeletedExternally;
            }
        }
        s.external_mod
    }

    pub fn close(&mut self, id: DocumentId) -> Option<DocumentSessionRecord> {
        let mut rec = self.sessions.remove(&id)?;
        rec.state = DocumentLifecycleState::Closed;
        if self.active_id == Some(id) {
            self.active_id = self.sessions.keys().next().copied();
        }
        Some(rec)
    }

    pub fn recent_files(&self) -> &[RecentFileEntry] {
        &self.recent_files
    }

    fn push_recent(&mut self, entry: RecentFileEntry) {
        self.recent_files.retain(|e| e.path != entry.path);
        self.recent_files.insert(0, entry);
        self.recent_files.truncate(self.max_recent);
    }
}
