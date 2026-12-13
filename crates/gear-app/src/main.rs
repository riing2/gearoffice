// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearApp 3.0 — Independent All-in-One Native GPUI Application Entry Point (`crates/gear-app/src/main.rs`).
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO `ibis-*` dependencies.
//! Launches an actual GPUI desktop window + interactive Home screen + native multi-engine
//! `NativeWorkspaceRouter` (Writer -> GearWriter, Spreadsheet -> GearSpreadsheet/GearODF,
//! Presentation -> GearPresentation, PDF -> GearPDF) with lazy on-demand engine initialization,
//! GearGuard enforcement, local-only GearRecovery discovery, and unified keyboard shortcut routing.

use std::path::PathBuf;

use gear_boost::{GearAppBootstrap, OnDemandSubsystem, StartupStage};
use gear_formats::DocumentDomain;
use gear_shell::{
    CommandRouteOutcome, ModuleAccentPalette, NativeDocumentSession, NativeSpreadsheetBackend,
    NativeWorkspaceRouter, ShellWindowState, ShortcutInputContext, ThemeMode,
};
use gpui_kit::{
    App, AppContext, Bounds, Context, FocusHandle, Focusable, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, ParentElement, Render, SharedString, Styled, Window, WindowBounds,
    WindowOptions, div, prelude::FluentBuilder, px, rgb, size,
};

struct GearAppShellView {
    bootstrap: GearAppBootstrap,
    window_state: ShellWindowState,
    workspace: NativeWorkspaceRouter,
    focus_handle: FocusHandle,
}

impl GearAppShellView {
    fn new(
        mut bootstrap: GearAppBootstrap,
        cli_paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut window_state = ShellWindowState::default();
        window_state.theme = bootstrap.services.settings.theme;
        window_state.glass_mode = bootstrap.services.settings.graphics_mode;

        // Stage 3: Mark interactive Home ready ONLY now that the actual GPUI window is created!
        bootstrap.mark_interactive_home_ready();

        // Stage 4: Local-only crash journal discovery (never uploads, never overwrites originals).
        let crash_journals = bootstrap.recovery.discover_crash_journals();
        if !crash_journals.is_empty() {
            window_state.status_bar.message = format!(
                "Recovered {} local autosave journal(s) available for review",
                crash_journals.len()
            );
        }

        let worker_count = std::thread::available_parallelism()
            .map(|n| (n.get() / 2).clamp(2, 8))
            .unwrap_or(2);
        let workspace =
            NativeWorkspaceRouter::new(bootstrap.services.paths.recovery_dir.clone(), worker_count);

        let mut view = Self {
            bootstrap,
            window_state,
            workspace,
            focus_handle: cx.focus_handle(),
        };

        // Stage 5: On-demand document engine initialization ONLY for CLI-supplied files.
        for path in cli_paths {
            view.open_path(path);
        }
        view
    }

    fn open_path(&mut self, path: PathBuf) {
        self.bootstrap
            .startup
            .advance_to(StartupStage::OnDemandDocumentEngine);
        match self.workspace.open_file(&path) {
            Ok(tab) => {
                match tab.domain {
                    DocumentDomain::Writer => {
                        self.bootstrap
                            .startup
                            .mark_subsystem_initialized(OnDemandSubsystem::WriterEngine);
                    }
                    DocumentDomain::Spreadsheet => {
                        self.bootstrap
                            .startup
                            .mark_subsystem_initialized(OnDemandSubsystem::SpreadsheetEngine);
                    }
                    DocumentDomain::Presentation => {
                        self.bootstrap
                            .startup
                            .mark_subsystem_initialized(OnDemandSubsystem::PresentationEngine);
                    }
                    DocumentDomain::Pdf => {
                        self.bootstrap
                            .startup
                            .mark_subsystem_initialized(OnDemandSubsystem::PdfEngine);
                    }
                    DocumentDomain::Unknown => {}
                }
                self.window_state.showing_home = false;
                self.window_state.status_bar.message = format!(
                    "Opened {} via native {:?} ({:?}) — {} security alert(s)",
                    path.display(),
                    tab.domain,
                    tab.format,
                    tab.security_alerts.len()
                );
            }
            Err(err) => {
                self.window_state.status_bar.message = format!("Open failed: {err}");
            }
        }
    }

    fn active_domain(&self) -> Option<DocumentDomain> {
        if self.window_state.showing_home {
            return None;
        }
        let id = self.workspace.active_doc_id()?;
        self.workspace.session(id).map(|s| s.domain())
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let ctrl_or_cmd = ev.keystroke.modifiers.control || ev.keystroke.modifiers.platform;
        let shift = ev.keystroke.modifiers.shift;
        let alt = ev.keystroke.modifiers.alt;
        let ctx = ShortcutInputContext {
            modal_dialog_open: self.window_state.active_dialog != gear_shell::ShellDialogKind::None,
            in_text_input: false,
            ime_composing: false,
        };
        if let Some(outcome) = self.workspace.dispatch_keyboard_shortcut(
            &ev.keystroke.key,
            ctrl_or_cmd,
            shift,
            alt,
            ctx,
        ) {
            match outcome {
                CommandRouteOutcome::Dispatched { command_id, .. } => {
                    if command_id == "file.save" {
                        if let Some(id) = self.workspace.active_doc_id() {
                            match self.workspace.save_document(id, None) {
                                Ok(()) => {
                                    self.window_state.status_bar.message =
                                        "Saved transactionally via native GearEngine".to_string();
                                }
                                Err(e) => {
                                    self.window_state.status_bar.message =
                                        format!("Save failed: {e}");
                                }
                            }
                        }
                    } else {
                        self.window_state.status_bar.message =
                            format!("Command dispatched: {command_id}");
                    }
                    cx.notify();
                }
                CommandRouteOutcome::Rejected { command_id, reason } => {
                    self.window_state.status_bar.message =
                        format!("Command {command_id} unavailable: {reason}");
                    cx.notify();
                }
            }
        }
    }

    fn active_session_summary(&self) -> (String, String) {
        let Some(id) = self.workspace.active_doc_id() else {
            return (
                "GearOffice Native Home".to_string(),
                "Select a document or pass a DOCX/XLSX/ODS/PPTX/PDF path to open lazily."
                    .to_string(),
            );
        };
        let Some(sess) = self.workspace.session(id) else {
            return ("No active session".to_string(), String::new());
        };
        match sess {
            NativeDocumentSession::Writer(ws) => (
                format!("GearWriter Native — {:?}", sess.source_format()),
                format!(
                    "Dirty: {} | Lossless DOCX/DOCM round-trip active",
                    ws.is_dirty()
                ),
            ),
            NativeDocumentSession::Spreadsheet {
                format, backend, ..
            } => {
                let engine_name = match backend {
                    NativeSpreadsheetBackend::Ooxml(_) => "GearSpreadsheet (OOXML)",
                    NativeSpreadsheetBackend::Odf { .. } => "GearODF (OpenDocument)",
                };
                (
                    format!("{engine_name} — Format Identity: {format:?}"),
                    format!(
                        "{} worksheet(s): {} | Dirty: {}",
                        backend.sheet_count(),
                        backend.sheet_names().join(", "),
                        backend.is_dirty()
                    ),
                )
            }
            NativeDocumentSession::Presentation(pres) => (
                format!("GearPresentation Native — {:?}", pres.format_kind),
                format!(
                    "{} slide(s) | Active slide: {} | Native save: {} | Dirty: {}",
                    pres.doc.slides.len(),
                    pres.active_slide_index + 1,
                    pres.capabilities.native_save_supported,
                    pres.is_dirty()
                ),
            ),
            NativeDocumentSession::Pdf(pdf) => (
                "GearPDF Native — Authoritative Session".to_string(),
                format!(
                    "{} page(s) | Native render: {} | Signed: {} | Dirty: {}",
                    pdf.doc.page_count(),
                    pdf.capabilities().native_render_supported,
                    pdf.capabilities().has_digital_signatures,
                    pdf.is_dirty()
                ),
            ),
        }
    }
}

impl Focusable for GearAppShellView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for GearAppShellView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let domain = self.active_domain();
        let palette = ModuleAccentPalette::for_domain(domain);
        let dark = matches!(self.window_state.theme, ThemeMode::Dark);
        let bg_color = if dark { rgb(0x0F172A) } else { rgb(0xF8FAFC) };
        let surface_color = if dark { rgb(0x1E293B) } else { rgb(0xFFFFFF) };
        let border_color = if dark { rgb(0x334155) } else { rgb(0xE2E8F0) };
        let text_primary = if dark { rgb(0xF8FAFC) } else { rgb(0x0F172A) };
        let text_muted = if dark { rgb(0x94A3B8) } else { rgb(0x475569) };

        let ribbon_tabs = ShellWindowState::ribbon_tabs_for_domain(domain);
        let (title_text, detail_text) = self.active_session_summary();
        let status_msg = self.window_state.status_bar.message.clone();
        let showing_home = self.window_state.showing_home;
        let tabs_snapshot = self.workspace.tabs.clone();
        let recent_snapshot = self.workspace.lifecycle.recent_files().to_vec();

        div()
            .id("gear-app-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .flex()
            .flex_col()
            .size_full()
            .bg(bg_color)
            .text_color(text_primary)
            // Top Brand & Document Tab Bar
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(14.0))
                    .py(px(8.0))
                    .bg(rgb(palette.primary_rgb))
                    .text_color(rgb(0xFFFFFF))
                    .child(
                        div()
                            .id("gear-home-btn")
                            .px(px(10.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(rgb(palette.accent_rgb))
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.window_state.showing_home = true;
                                    cx.notify();
                                }),
                            )
                            .child("GearOffice"),
                    )
                    .children(tabs_snapshot.into_iter().map(|tab| {
                        let doc_id = tab.doc_id;
                        let label = if tab.dirty {
                            format!("{} •", tab.title)
                        } else {
                            tab.title
                        };
                        div()
                            .id(SharedString::from(format!("tab-{}", doc_id.0)))
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .px(px(10.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(if tab.active && !showing_home {
                                rgb(0xFFFFFF)
                            } else {
                                rgb(0x1E293B)
                            })
                            .text_color(if tab.active && !showing_home {
                                rgb(0x0F172A)
                            } else {
                                rgb(0xE2E8F0)
                            })
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    this.workspace.activate_tab(doc_id);
                                    this.window_state.showing_home = false;
                                    cx.notify();
                                }),
                            )
                            .child(label)
                    }))
                    .child(
                        div()
                            .id("gear-theme-toggle")
                            .ml_auto()
                            .px(px(10.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(rgb(0x1E293B))
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.window_state.theme = match this.window_state.theme {
                                        ThemeMode::Dark => ThemeMode::Light,
                                        _ => ThemeMode::Dark,
                                    };
                                    cx.notify();
                                }),
                            )
                            .child(if dark { "Light Mode" } else { "Dark Mode" }),
                    ),
            )
            // Context-Aware Ribbon Strip
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .px(px(16.0))
                    .py(px(6.0))
                    .bg(surface_color)
                    .border_b_1()
                    .border_color(border_color)
                    .children(ribbon_tabs.into_iter().map(|rt| {
                        div()
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(4.0))
                            .text_color(text_primary)
                            .child(rt.label)
                    })),
            )
            // Main Workspace / Interactive Home Area
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .p(px(24.0))
                    .gap(px(16.0))
                    .child(
                        div()
                            .p(px(20.0))
                            .rounded(px(12.0))
                            .bg(surface_color)
                            .border_1()
                            .border_color(border_color)
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(div().text_xl().child(title_text))
                            .child(div().text_color(text_muted).child(detail_text)),
                    )
                    .when(showing_home, |parent| {
                        parent.child(
                            div()
                                .p(px(16.0))
                                .rounded(px(12.0))
                                .bg(surface_color)
                                .border_1()
                                .border_color(border_color)
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child("Recent Documents (Lazy Native Opening)")
                                .children(recent_snapshot.into_iter().take(6).map(|entry| {
                                    let p = entry.path.clone();
                                    let label = format!(
                                        "{} [{:?}]",
                                        entry.path.display(),
                                        entry.format
                                    );
                                    div()
                                        .id(SharedString::from(format!(
                                            "recent-{}",
                                            entry.path.display()
                                        )))
                                        .px(px(8.0))
                                        .py(px(4.0))
                                        .rounded(px(6.0))
                                        .cursor_pointer()
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _, _, cx| {
                                                this.open_path(p.clone());
                                                cx.notify();
                                            }),
                                        )
                                        .child(label)
                                })),
                        )
                    }),
            )
            // Status Bar
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(16.0))
                    .py(px(6.0))
                    .bg(surface_color)
                    .border_t_1()
                    .border_color(border_color)
                    .text_color(text_muted)
                    .child(status_msg)
                    .child(format!(
                        "GearApp 3.0 Native GPUI | Zoom {}%",
                        self.window_state.status_bar.zoom_percent
                    )),
            )
    }
}

fn main() {
    // Stage 1: Minimal process initialization — ZERO heavy document engines, fonts, or AI!
    let bootstrap = GearAppBootstrap::bootstrap_minimal();

    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    if raw_args.iter().any(|a| a == "--headless-smoke") {
        // Non-GUI smoke path for CI/automated verification without opening a desktop window.
        let cli_paths: Vec<PathBuf> = raw_args
            .into_iter()
            .filter(|a| a != "--headless-smoke")
            .map(PathBuf::from)
            .collect();
        let mut ws = NativeWorkspaceRouter::new(bootstrap.services.paths.recovery_dir.clone(), 2);
        for p in cli_paths {
            let _ = ws.open_file(&p);
        }
        let open_ids: Vec<_> = ws.tabs.iter().map(|t| t.doc_id).collect();
        for id in open_ids {
            ws.close_document(id);
        }
        return;
    }

    let cli_paths: Vec<PathBuf> = raw_args.into_iter().map(PathBuf::from).collect();

    // Stage 2: Launch actual native GPUI desktop event loop & window.
    gpui_kit::application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1200.0), px(780.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..WindowOptions::default()
        };
        let _ = cx.open_window(options, move |_window, cx| {
            cx.new(|cx| GearAppShellView::new(bootstrap, cli_paths, cx))
        });
        cx.activate(true);
    });
}
