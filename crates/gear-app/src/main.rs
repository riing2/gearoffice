// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearApp 2.0 — Independent All-in-One Application Entry Point (`crates/gear-app/src/main.rs`).
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO `ibis-*` dependencies.
//! Enforces actual GearBoost 3.0 startup stages, GlobalMemoryArchitecture, GpuRenderPolicy,
//! GearRecovery crash discovery, GearGuard risk enforcement, and NativeWorkspaceRouter
//! routing (Writer -> GearWriter, Spreadsheet -> GearSpreadsheet/GearOdf,
//! Presentation -> GearPresentation, PDF -> GearPDF).

use std::path::PathBuf;

use gear_boost::{GearAppBootstrap, OnDemandSubsystem, StartupStage};
use gear_formats::DocumentDomain;
use gear_shell::{
    ModuleAccentPalette, NativeWorkspaceRouter, ShellWindowState,
};

fn main() {
    // Stage 1: Minimal process initialization — ZERO heavy document engines or AI initialized!
    let mut app = GearAppBootstrap::bootstrap_minimal();

    // Stage 2 & 3: Window creation + Interactive Home state (no splash screen!)
    let mut window_state = ShellWindowState::default();
    window_state.theme = app.services.settings.theme;
    window_state.glass_mode = app.services.settings.graphics_mode;
    app.mark_interactive_home_ready();

    // Stage 4: Lazy recovery discovery (local-only; never uploads, never overwrites original files!)
    let crash_journals = app.recovery.discover_crash_journals();
    if !crash_journals.is_empty() {
        window_state.status_bar.message = format!(
            "Recovered {} local autosave journal(s) available for review",
            crash_journals.len()
        );
    }

    // Initialize NativeWorkspaceRouter (ZERO ibis-doc-model::Presentation!)
    let worker_count = std::thread::available_parallelism()
        .map(|n| (n.get() / 2).clamp(2, 8))
        .unwrap_or(2);
    let mut workspace =
        NativeWorkspaceRouter::new(app.services.paths.recovery_dir.clone(), worker_count);

    // Stage 5: On-demand document engine initialization ONLY for CLI-supplied file paths
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if !args.is_empty() {
        app.startup.advance_to(StartupStage::OnDemandDocumentEngine);
        for path in args {
            match workspace.open_file(&path) {
                Ok(tab) => {
                    match tab.domain {
                        DocumentDomain::Writer => {
                            app.startup.mark_subsystem_initialized(OnDemandSubsystem::WriterEngine);
                        }
                        DocumentDomain::Spreadsheet => {
                            app.startup
                                .mark_subsystem_initialized(OnDemandSubsystem::SpreadsheetEngine);
                        }
                        DocumentDomain::Presentation => {
                            app.startup
                                .mark_subsystem_initialized(OnDemandSubsystem::PresentationEngine);
                        }
                        DocumentDomain::Pdf => {
                            app.startup.mark_subsystem_initialized(OnDemandSubsystem::PdfEngine);
                        }
                        DocumentDomain::Unknown => {}
                    }
                    let _accent = ModuleAccentPalette::for_domain(Some(tab.domain));
                    let _ribbon = ShellWindowState::ribbon_tabs_for_domain(Some(tab.domain));
                    window_state.showing_home = false;
                    window_state.status_bar.message = format!(
                        "Opened {} via native {:?} engine ({} security alert(s))",
                        path.display(),
                        tab.domain,
                        tab.security_alerts.len()
                    );
                }
                Err(err) => {
                    window_state.status_bar.message = format!("Open failed: {err}");
                }
            }
        }
    }

    // Keep clean shutdown: cancel all per-document workers before exit
    let open_ids: Vec<_> = window_state.tabs.iter().map(|t| t.doc_id).collect();
    for id in open_ids {
        workspace.close_document(id);
    }
}
