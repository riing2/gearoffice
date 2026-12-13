// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearRecovery & GearGuard Internal Subsystems (`gear-shell` 1.0, §5).
//!
//! - `GearRecoveryJournal`: local-only autosave journals, crash recovery, safe temporary files,
//!   and unsaved changes restoration.
//! - NEVER uploads recovery files!
//! - NEVER overwrites original documents during recovery!
//! - `GearGuard`: untrusted macro/external-resource policy & security alert registry.

use std::path::{Path, PathBuf};

use crate::lifecycle::DocumentId;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryEntry {
    pub doc_id: DocumentId,
    pub original_path: Option<PathBuf>,
    pub journal_path: PathBuf,
    pub revision: u64,
    pub local_only: bool,
}

pub struct GearRecoveryJournal {
    recovery_dir: PathBuf,
}

impl GearRecoveryJournal {
    pub fn new(recovery_dir: PathBuf) -> Self {
        Self { recovery_dir }
    }

    pub fn recovery_dir(&self) -> &Path {
        &self.recovery_dir
    }

    /// Writes an isolated local autosave journal using atomic temp staging (§5).
    /// NEVER touches or overwrites `original_path`!
    pub fn write_local_journal(
        &self,
        doc_id: DocumentId,
        original_path: Option<&Path>,
        revision: u64,
        payload: &[u8],
    ) -> std::io::Result<RecoveryEntry> {
        std::fs::create_dir_all(&self.recovery_dir)?;
        let file_name = format!("gear_recovery_{}_r{revision}.journal", doc_id.0);
        let journal_path = self.recovery_dir.join(file_name);
        let staging = journal_path.with_extension("staging");
        std::fs::write(&staging, payload)?;
        gear_core::atomic_write::replace_file(&staging, &journal_path)?;
        Ok(RecoveryEntry {
            doc_id,
            original_path: original_path.map(Path::to_path_buf),
            journal_path,
            revision,
            local_only: true,
        })
    }

    /// Removes recovery journal after a confirmed clean save or user discard.
    pub fn cleanup_journal(&self, entry: &RecoveryEntry) {
        let _ = std::fs::remove_file(&entry.journal_path);
    }

    /// Scans local recovery directory for crash-recovery journals on startup.
    pub fn discover_crash_journals(&self) -> Vec<PathBuf> {
        let Ok(rd) = std::fs::read_dir(&self.recovery_dir) else {
            return Vec::new();
        };
        rd.filter_map(|e| e.ok().map(|x| x.path()))
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("journal"))
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecurityAlert {
    pub code: &'static str,
    pub message: String,
    pub blocked_by_default: bool,
}

/// Internal security guard (`GearGuard`, §5): blocks auto-execution of macros, PDF JS, and
/// external remote links.
#[derive(Clone, Debug)]
pub struct GearGuard {
    pub allow_macro_auto_exec: bool,
    pub allow_pdf_js_auto_exec: bool,
    pub allow_remote_external_links: bool,
    pub allow_recovery_cloud_upload: bool,
}

impl Default for GearGuard {
    fn default() -> Self {
        Self {
            allow_macro_auto_exec: false,
            allow_pdf_js_auto_exec: false,
            allow_remote_external_links: false,
            allow_recovery_cloud_upload: false,
        }
    }
}

impl GearGuard {
    pub fn inspect_document_risks(
        &self,
        has_macros: bool,
        has_pdf_js: bool,
        has_external_links: bool,
    ) -> Vec<SecurityAlert> {
        let mut alerts = Vec::new();
        if has_macros && !self.allow_macro_auto_exec {
            alerts.push(SecurityAlert {
                code: "MACRO_DISABLED",
                message: "VBA macros detected and disabled by GearGuard security policy.".to_string(),
                blocked_by_default: true,
            });
        }
        if has_pdf_js && !self.allow_pdf_js_auto_exec {
            alerts.push(SecurityAlert {
                code: "PDF_JS_DISABLED",
                message: "PDF JavaScript/OpenAction detected and blocked by GearGuard.".to_string(),
                blocked_by_default: true,
            });
        }
        if has_external_links && !self.allow_remote_external_links {
            alerts.push(SecurityAlert {
                code: "EXTERNAL_LINKS_BLOCKED",
                message: "External remote relationships will not be fetched automatically.".to_string(),
                blocked_by_default: true,
            });
        }
        alerts
    }
}
