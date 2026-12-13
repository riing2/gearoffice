// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice contributors.
//! Shared Office Services, GearGuard Runtime Enforcement & GearRecovery Journal Bridge
//! (`GearAI Native 2.1 + Shared Office Services`, §§9–12).
//!
//! Actively enforces `gear_shell::GearGuard` on document open, writes local-only atomic
//! `gear_shell::GearRecoveryJournal` snapshots for dirty documents, and exposes the shared
//! `ShellTaskCoordinator`, `CommandRouter`, and `ShellServices` singleton to `SlideEditor`.

#[cfg(not(target_family = "wasm"))]
use std::path::Path;
#[cfg(not(target_family = "wasm"))]
use std::sync::{Mutex, OnceLock};

#[cfg(not(target_family = "wasm"))]
use gear_boost::GearAppBootstrap;
#[cfg(not(target_family = "wasm"))]
use gear_shell::{
    CommandRouteOutcome, DocumentId, NotificationSeverity, RecoveryEntry, SecurityAlert,
};

#[cfg(not(target_family = "wasm"))]
static SHARED_APP_RUNTIME: OnceLock<Mutex<GearAppBootstrap>> = OnceLock::new();

#[cfg(not(target_family = "wasm"))]
pub fn shared_app_runtime() -> &'static Mutex<GearAppBootstrap> {
    SHARED_APP_RUNTIME.get_or_init(|| Mutex::new(GearAppBootstrap::bootstrap_minimal()))
}

/// Actively enforces `GearGuard` on every opened file (§11):
/// Inspects content-first format detection (`gear-formats`), macro containers (DOCM/XLSM/PPTM),
/// PDF JS/OpenAction flags, and records any security alerts into `ShellServices::notifications`.
#[cfg(not(target_family = "wasm"))]
pub fn enforce_gearguard_on_document_open(path: &Path) -> Vec<SecurityAlert> {
    let det = match gear_formats::detect_format_from_file(path) {
        Ok(d) => d,
        Err(_) => return Vec::new(),
    };
    let has_macros = det.capability.has_macro_container;
    let has_pdf_js = det.format == gear_formats::SourceFormat::Pdf
        && gear_pdf::PdfDocument::open(path)
            .ok()
            .is_some_and(|d| d.capabilities.has_javascript_or_actions);

    let Ok(mut rt) = shared_app_runtime().lock() else {
        return Vec::new();
    };
    let alerts = rt.guard.inspect_document_risks(has_macros, has_pdf_js, false);
    for a in &alerts {
        rt.services
            .notify(NotificationSeverity::Warning, a.message.clone());
    }
    alerts
}

/// Writes a local-only atomic `GearRecoveryJournal` snapshot for an actual dirty document (§10).
/// NEVER uploads recovery data and NEVER overwrites `original_path`!
#[cfg(not(target_family = "wasm"))]
pub fn write_dirty_document_recovery_journal(
    doc_id: u64,
    original_path: Option<&Path>,
    revision: u64,
    payload: &[u8],
) -> std::io::Result<RecoveryEntry> {
    let rt = shared_app_runtime()
        .lock()
        .map_err(|_| std::io::Error::other("shared_app_runtime poisoned"))?;
    rt.recovery
        .write_local_journal(DocumentId(doc_id), original_path, revision, payload)
}

/// Routes a command through `gear_shell::CommandRouter` with domain capability enforcement (§9).
#[cfg(not(target_family = "wasm"))]
pub fn route_shared_command(
    command_id: &str,
    domain: gear_formats::DocumentDomain,
    editable: bool,
) -> CommandRouteOutcome {
    match shared_app_runtime().lock() {
        Ok(rt) => rt.commands.route(command_id, domain, editable),
        Err(_) => CommandRouteOutcome::Rejected {
            command_id: command_id.to_string(),
            reason: "shared_app_runtime lock poisoned".to_string(),
        },
    }
}

/// Cancels all per-document background tasks immediately when a document closes (§12).
#[cfg(not(target_family = "wasm"))]
pub fn cancel_shared_tasks_for_document(doc_id: u64) {
    if let Ok(rt) = shared_app_runtime().lock() {
        rt.tasks.cancel_and_unregister_document(DocumentId(doc_id));
    }
}
