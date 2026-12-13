// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearOffice — Zero-ibis Native All-in-One Office Suite (`crates/gear-app/src/main.rs`).
//!
//! Sole production application root (`GearOffice.exe`). ZERO direct or transitive `ibis-*` dependencies.
//! Hosts four real interactive native workspaces directly over authoritative Gear engines:
//! - Writer       -> `NativeWordSession` (A4 canvas, ruler, margins, inline edit, Bold/Italic, Undo/Redo, lossless DOCX/DOCM save)
//! - Spreadsheet  -> `GearWorkbook` (XLSX/XLSM) & `OdfWorkbook` (ODS/OTS) virtualized grid, A-Z headers, Name Box, Formula Bar, Sheet Tabs, Undo/Redo
//! - Presentation -> `NativePresentationSession` thumbnails, 16:9 `SlideDisplayList` canvas, shape edit, slide reorder & Fullscreen `SlideshowSession` (F5)
//! - PDF          -> `NativePdfSession` page thumbnails, virtualized page view, extracted text objects, signature guard, Undo/Redo & transactional save

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod ai_panel;
mod canvas;
mod templates;
mod theme;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use ai_panel::GearAiPanelState;
use canvas::{PdfRenderCache, SlideImageCache, StyledRunSpan};
use gear_boost::{GearAppBootstrap, OnDemandSubsystem, StartupStage};
use gear_core::{CancellationToken, GearScheduler, TaskPriority};
use gear_formats::DocumentDomain;
use gear_odf::OdfCellValue;
use gear_pdf::GearPdfPageDisplayList;
use gear_presentation::{
    PresentationCommand, SlideCanvasCommand, SlideshowSession,
    apply_slideshow_animation_to_display_list, render_slide_to_display_list,
};
use gear_shell::{
    CloseDecision, CloseRequestOutcome, CommandRouteOutcome, DocumentId, LiquidGlassAdaptiveMode,
    ModuleAccentPalette, NativeDocumentSession, NativeSpreadsheetBackend, NativeWorkspaceRouter,
    ShellDialogKind, ShellWindowState, ShortcutInputContext, ThemeMode,
};
use gear_spreadsheet::{CellPatch, CellPatchValue, CellValue, format_a1_ref};
use gear_writer::WriterCommand;
use gear_writer_model::{Block, InlineContent};
use gpui_kit::{
    App, AppContext, Bounds, ClipboardItem, Context, FocusHandle, Focusable, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, ParentElement, PathPromptOptions, Render, RenderImage,
    ScrollDelta, ScrollWheelEvent, SharedString, Styled, Window, WindowBounds, WindowOptions,
    canvas as gpui_canvas, div, prelude::FluentBuilder, px, rgb, size,
};
use theme::DesignTokens;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UiLang {
    Vi,
    En,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HomeSection {
    Start,
    Settings,
    About,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum InlineEditTarget {
    WordParagraph {
        doc_id: DocumentId,
        para_idx: usize,
        run_idx: usize,
    },
    SpreadsheetCell {
        doc_id: DocumentId,
        sheet_idx: usize,
        row: u32,
        col: u32,
    },
    PresentationShape {
        doc_id: DocumentId,
        slide_idx: usize,
        shape_id: u32,
    },
    AiPrompt,
}

fn col_index_to_letters(mut col: u32) -> String {
    let mut chars = Vec::new();
    loop {
        chars.push((b'A' + (col % 26) as u8) as char);
        if col < 26 {
            break;
        }
        col = col / 26 - 1;
    }
    chars.into_iter().rev().collect()
}

struct GearAppShellView {
    launch_instant: Instant,
    first_paint_recorded: bool,
    first_home_paint_ms: Option<f64>,
    bootstrap: GearAppBootstrap,
    window_state: ShellWindowState,
    workspace: NativeWorkspaceRouter,
    focus_handle: FocusHandle,
    lang: UiLang,
    home_section: HomeSection,
    pinned_paths: Vec<PathBuf>,
    crash_journals: Vec<PathBuf>,
    /// Actual active inline editor target & live text buffer (tracks real `in_text_input` context).
    inline_target: Option<InlineEditTarget>,
    inline_buffer: String,
    ime_composing: bool,
    /// Selected paragraph index for Word formatting actions.
    word_selected_para: HashMap<DocumentId, usize>,
    /// Selected cell per spreadsheet document `(row, col)` + top-left virtualized viewport `(r0, c0)`.
    sheet_selection: HashMap<DocumentId, (u32, u32)>,
    sheet_viewport_origin: HashMap<DocumentId, (u32, u32)>,
    /// Active PowerPoint fullscreen slideshow session (`F5` / `Shift+F5`).
    slideshow: Option<(DocumentId, SlideshowSession)>,
    /// Selected shape ID in PowerPoint canvas.
    ppt_selected_shape: HashMap<DocumentId, u32>,
    /// Byte-budgeted LRU cache for decoded PowerPoint embedded images (§15).
    slide_image_cache: SlideImageCache,
    /// Byte-budgeted LRU cache for PDF display lists AND pre-built GPU textures (§22).
    pdf_cache: PdfRenderCache,
    /// Bounded background worker pool for heavy PDF page interpretation (§21).
    pdf_scheduler: GearScheduler,
    /// In-flight `(doc_id, page_idx, rev)` deduplication set for background PDF renders.
    pdf_inflight: Arc<Mutex<HashSet<(DocumentId, usize, u64)>>>,
    /// Completed background PDF renders waiting to be drained into `pdf_cache` on next frame.
    pdf_ready_inbox: Arc<Mutex<Vec<(DocumentId, usize, u64, Result<Arc<GearPdfPageDisplayList>, String>)>>>,
    /// Last render error per `(doc_id, page_idx, rev)` (never silently skipped, §20).
    pdf_page_errors: HashMap<(DocumentId, usize, u64), String>,
    /// Per-document PDF background cancellation tokens.
    pdf_cancels: HashMap<DocumentId, CancellationToken>,
    /// Real DeepSeek / GearAI panel state (§24).
    ai_panel: GearAiPanelState,
    /// Pending unsaved-close confirmation `(doc_id, title)`.
    pending_close: Option<(DocumentId, String)>,
}

impl GearAppShellView {
    fn new(
        launch_instant: Instant,
        bootstrap: GearAppBootstrap,
        cli_paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut window_state = ShellWindowState::default();
        window_state.theme = bootstrap.services.settings.theme;
        window_state.glass_mode = bootstrap.services.settings.graphics_mode;

        let crash_journals = bootstrap.recovery.discover_crash_journals();
        if !crash_journals.is_empty() {
            window_state.status_bar.message = format!(
                "Phát hiện {} bản khôi phục cục bộ (GearRecovery)",
                crash_journals.len()
            );
        }

        let worker_count = std::thread::available_parallelism()
            .map(|n| (n.get() / 2).clamp(2, 8))
            .unwrap_or(2);
        let workspace =
            NativeWorkspaceRouter::new(bootstrap.services.paths.recovery_dir.clone(), worker_count);

        let mut view = Self {
            launch_instant,
            first_paint_recorded: false,
            first_home_paint_ms: None,
            bootstrap,
            window_state,
            workspace,
            focus_handle: cx.focus_handle(),
            lang: UiLang::Vi,
            home_section: HomeSection::Start,
            pinned_paths: Vec::new(),
            crash_journals,
            inline_target: None,
            inline_buffer: String::new(),
            ime_composing: false,
            word_selected_para: HashMap::new(),
            sheet_selection: HashMap::new(),
            sheet_viewport_origin: HashMap::new(),
            slideshow: None,
            ppt_selected_shape: HashMap::new(),
            slide_image_cache: SlideImageCache::default(),
            pdf_cache: PdfRenderCache::default(),
            pdf_scheduler: GearScheduler::new(worker_count.clamp(2, 4)),
            pdf_inflight: Arc::new(Mutex::new(HashSet::new())),
            pdf_ready_inbox: Arc::new(Mutex::new(Vec::new())),
            pdf_page_errors: HashMap::new(),
            pdf_cancels: HashMap::new(),
            ai_panel: GearAiPanelState::default(),
            pending_close: None,
        };

        for path in cli_paths {
            view.open_path(path);
        }
        view
    }

    fn t(&self, vi: &'static str, en: &'static str) -> &'static str {
        match self.lang {
            UiLang::Vi => vi,
            UiLang::En => en,
        }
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
                        self.word_selected_para.insert(tab.doc_id, 0);
                    }
                    DocumentDomain::Spreadsheet => {
                        self.bootstrap
                            .startup
                            .mark_subsystem_initialized(OnDemandSubsystem::SpreadsheetEngine);
                        self.sheet_selection.insert(tab.doc_id, (0, 0));
                        self.sheet_viewport_origin.insert(tab.doc_id, (0, 0));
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
                self.window_state.active_ribbon_tab = "home".to_string();
                self.window_state.status_bar.message = format!(
                    "Opened {} [{:?}] ({} security alert(s))",
                    path.display(),
                    tab.format,
                    tab.security_alerts.len()
                );
            }
            Err(err) => {
                self.window_state.status_bar.message = format!("Open failed: {err}");
            }
        }
    }

    fn prompt_open_file_dialog(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                self.t("Mở tài liệu GearOffice", "Open GearOffice Document")
                    .into(),
            ),
            extensions: vec![
                "docx".into(),
                "docm".into(),
                "dotx".into(),
                "dotm".into(),
                "xlsx".into(),
                "xlsm".into(),
                "xltx".into(),
                "xltm".into(),
                "ods".into(),
                "ots".into(),
                "pptx".into(),
                "pptm".into(),
                "ppsx".into(),
                "ppsm".into(),
                "potx".into(),
                "potm".into(),
                "pdf".into(),
            ],
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(first) = paths.into_iter().next() {
                    let _ = this.update(cx, |view, cx| {
                        view.open_path(first);
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    fn prompt_save_as_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(doc_id) = self.workspace.active_doc_id() else {
            return;
        };
        if let Err(e) = self.commit_inline_edit() {
            self.window_state.status_bar.message = format!("Commit failed: {e}");
            return;
        }
        let Some(rec) = self.workspace.lifecycle.get(doc_id) else {
            return;
        };
        let expected_revision = rec.revision;
        let dir = rec
            .path
            .as_ref()
            .and_then(|p| p.parent())
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        let suggested = rec.display_name.clone();

        let rx = cx.prompt_for_new_path(&dir, Some(&suggested));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(dst_path))) = rx.await {
                let _ = this.update(cx, |view, cx| {
                    let current_rev = view
                        .workspace
                        .lifecycle
                        .get(doc_id)
                        .map(|r| r.revision)
                        .unwrap_or(u64::MAX);
                    if current_rev != expected_revision {
                        view.window_state.status_bar.message =
                            "Save As aborted: document changed while dialog was open".to_string();
                    } else {
                        match view.workspace.save_document_as(doc_id, &dst_path) {
                            Ok(()) => {
                                view.window_state.status_bar.message =
                                    format!("Saved As {}", dst_path.display());
                            }
                            Err(e) => {
                                view.window_state.status_bar.message =
                                    format!("Save As failed: {e}");
                            }
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn create_new_document(&mut self, domain: DocumentDomain, template: bool) {
        let res = match domain {
            DocumentDomain::Writer => templates::create_new_word_docx(template),
            DocumentDomain::Spreadsheet => templates::create_new_spreadsheet_xlsx(template),
            DocumentDomain::Presentation => templates::create_new_presentation_pptx(),
            _ => return,
        };
        match res {
            Ok(path) => self.open_path(path),
            Err(e) => {
                self.window_state.status_bar.message = format!("New document failed: {e}");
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

    /// Commits any active inline edit into its authoritative native session (§3).
    /// GUARANTEED SAFE ON ERROR: NEVER clears `inline_target` or `inline_buffer` unless
    /// the authoritative mutation actually succeeds!
    fn commit_inline_edit(&mut self) -> Result<bool, String> {
        let Some(target) = self.inline_target.clone() else {
            return Ok(false);
        };
        let value = self.inline_buffer.clone();
        match target {
            InlineEditTarget::AiPrompt => {
                let prompt = value.trim().to_string();
                self.inline_target = None;
                self.inline_buffer.clear();
                if prompt.is_empty() {
                    return Ok(false);
                }
                self.ai_panel
                    .submit_prompt(prompt, self.active_domain(), None);
                return Ok(true);
            }
            InlineEditTarget::WordParagraph {
                doc_id,
                para_idx,
                run_idx,
            } => {
                let font_db = gear_typography::FontDatabase::global();
                let Some(NativeDocumentSession::Writer { session, .. }) =
                    self.workspace.session_mut(doc_id)
                else {
                    return Err("Word session no longer active".to_string());
                };
                let old_len = session
                    .document
                    .body
                    .get(para_idx)
                    .and_then(|b| match b {
                        Block::Paragraph(p) => p.runs.get(run_idx).map(|r| {
                            r.content
                                .iter()
                                .map(|ic| match ic {
                                    InlineContent::Text { text, .. } => text.len(),
                                    _ => 0,
                                })
                                .sum::<usize>()
                        }),
                        _ => None,
                    })
                    .unwrap_or(0);
                session
                    .execute(
                        WriterCommand::ReplaceRunRange {
                            body_paragraph_index: para_idx,
                            run_index: run_idx,
                            start_byte: 0,
                            end_byte: old_len,
                            replacement: value.clone(),
                        },
                        font_db,
                    )
                    .map_err(|e| format!("Word edit failed: {e:?}"))?;
                self.workspace.sync_dirty_state(doc_id);
                let _ = self
                    .workspace
                    .write_recovery_checkpoint(doc_id, value.as_bytes());
                self.window_state.status_bar.message =
                    format!("Updated paragraph {}", para_idx + 1);
            }
            InlineEditTarget::SpreadsheetCell {
                doc_id,
                sheet_idx,
                row,
                col,
            } => {
                let Some(NativeDocumentSession::Spreadsheet { backend, .. }) =
                    self.workspace.session_mut(doc_id)
                else {
                    return Err("Spreadsheet session no longer active".to_string());
                };
                match backend {
                    NativeSpreadsheetBackend::Ooxml(wb) => {
                        let patch_val = if let Some(formula) = value.strip_prefix('=') {
                            CellPatchValue::Formula {
                                formula: formula.to_string(),
                                cached_value: None,
                                cached_is_string: false,
                            }
                        } else if value.is_empty() {
                            CellPatchValue::Clear
                        } else if (!value.starts_with('0')
                            || value == "0"
                            || value.starts_with("0."))
                            && value.trim().parse::<f64>().is_ok()
                        {
                            CellPatchValue::Numeric(value.trim().to_string())
                        } else {
                            CellPatchValue::InlineString(value.clone())
                        };
                        wb.apply_cell_patch(
                            sheet_idx,
                            CellPatch {
                                row,
                                col,
                                value: patch_val,
                                style_override: None,
                            },
                        )
                        .map_err(|e| e.to_string())?;
                    }
                    NativeSpreadsheetBackend::Odf { .. } => {
                        let (odf_val, odf_formula) = if let Some(formula) = value.strip_prefix('=')
                        {
                            (OdfCellValue::Blank, Some(formula.to_string()))
                        } else if value.is_empty() {
                            (OdfCellValue::Blank, None)
                        } else if (!value.starts_with('0')
                            || value == "0"
                            || value.starts_with("0."))
                            && value.trim().parse::<f64>().is_ok()
                        {
                            let n = value.trim().parse::<f64>().unwrap_or(0.0);
                            (
                                OdfCellValue::Number {
                                    raw: Arc::from(value.as_str()),
                                    value: n,
                                },
                                None,
                            )
                        } else {
                            (OdfCellValue::Text(Arc::from(value.as_str())), None)
                        };
                        backend.apply_ods_cell_edit(sheet_idx, row, col, odf_val, odf_formula)?;
                    }
                }
                self.workspace.sync_dirty_state(doc_id);
                let _ = self
                    .workspace
                    .write_recovery_checkpoint(doc_id, value.as_bytes());
                self.window_state.status_bar.message =
                    format!("Updated cell {}", format_a1_ref(row, col));
            }
            InlineEditTarget::PresentationShape {
                doc_id,
                slide_idx,
                shape_id,
            } => {
                let Some(NativeDocumentSession::Presentation(pres)) =
                    self.workspace.session_mut(doc_id)
                else {
                    return Err("Presentation session no longer active".to_string());
                };
                pres.execute(PresentationCommand::EditRunText {
                    slide_index: slide_idx,
                    xml_shape_id: shape_id,
                    paragraph_index: 0,
                    run_index: 0,
                    new_text: value.clone(),
                })
                .map_err(|e| e.to_string())?;
                self.workspace.sync_dirty_state(doc_id);
                let _ = self
                    .workspace
                    .write_recovery_checkpoint(doc_id, value.as_bytes());
                self.window_state.status_bar.message =
                    format!("Updated shape #{shape_id} on slide {}", slide_idx + 1);
            }
        }
        // Only clear inline editor state AFTER the authoritative mutation succeeded (§3)!
        self.inline_target = None;
        self.inline_buffer.clear();
        Ok(true)
    }

    fn run_command(&mut self, command_id: &str, cx: &mut Context<Self>) {
        match command_id {
            "file.open" => {
                self.prompt_open_file_dialog(cx);
                return;
            }
            "file.new" => {
                let domain = self.active_domain().unwrap_or(DocumentDomain::Writer);
                self.create_new_document(domain, false);
                return;
            }
            "file.save-as" => {
                self.prompt_save_as_dialog(cx);
                return;
            }
            _ => {}
        }
        let Some(doc_id) = self.workspace.active_doc_id() else {
            self.window_state.status_bar.message = "No active document".to_string();
            return;
        };
        if command_id == "file.save" {
            if let Err(e) = self.commit_inline_edit() {
                self.window_state.status_bar.message = format!("Commit failed: {e}");
                return;
            }
        }
        let res = self.workspace.execute_command(doc_id, command_id);
        self.window_state.status_bar.message = res.message;
        if let Some(vs) = self.workspace.tab_view_state(doc_id) {
            self.window_state.status_bar.zoom_percent = vs.zoom_percent;
        }
        if let Some(CloseRequestOutcome::NeedsUnsavedConfirmation { doc_id, title }) =
            res.close_outcome
        {
            self.pending_close = Some((doc_id, title));
            self.window_state.active_dialog = ShellDialogKind::UnsavedChangesConfirm { doc_id };
        } else if matches!(res.close_outcome, Some(CloseRequestOutcome::Closed)) {
            if self.workspace.tabs.is_empty() {
                self.window_state.showing_home = true;
            }
        }
    }

    fn start_slideshow(&mut self, from_current: bool) {
        let Some(doc_id) = self.workspace.active_doc_id() else {
            return;
        };
        let Some(NativeDocumentSession::Presentation(pres)) = self.workspace.session_mut(doc_id)
        else {
            return;
        };
        let start_idx = if from_current {
            pres.active_slide_index
        } else {
            0
        };
        let _ = pres.select_slide(start_idx);
        let mut ss = SlideshowSession::new(pres.doc.slides.len());
        ss.start_from_slide(start_idx);
        self.slideshow = Some((doc_id, ss));
        self.window_state.status_bar.message =
            format!("Slideshow active — Slide {} (Esc to exit)", start_idx + 1);
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        let ctrl_or_cmd = ev.keystroke.modifiers.control || ev.keystroke.modifiers.platform;
        let shift = ev.keystroke.modifiers.shift;
        let alt = ev.keystroke.modifiers.alt;

        // 1. Fullscreen Slideshow controls
        if let Some((doc_id, mut ss)) = self.slideshow.take() {
            match key {
                "escape" => {
                    self.window_state.status_bar.message = "Exited slideshow".to_string();
                    cx.notify();
                    return;
                }
                "right" | "space" | "pagedown" | "enter" => {
                    ss.next();
                    if let Some(NativeDocumentSession::Presentation(pres)) =
                        self.workspace.session_mut(doc_id)
                    {
                        let _ = pres.select_slide(ss.current_slide);
                    }
                }
                "left" | "pageup" | "backspace" => {
                    ss.prev();
                    if let Some(NativeDocumentSession::Presentation(pres)) =
                        self.workspace.session_mut(doc_id)
                    {
                        let _ = pres.select_slide(ss.current_slide);
                    }
                }
                _ => {}
            }
            self.slideshow = Some((doc_id, ss));
            cx.notify();
            return;
        }

        // 2. Global Ctrl+O / Ctrl+N / Ctrl+C / Ctrl+V
        if ctrl_or_cmd && !alt && !self.ime_composing && self.pending_close.is_none() {
            match key.to_ascii_lowercase().as_str() {
                "o" => {
                    self.prompt_open_file_dialog(cx);
                    return;
                }
                "n" => {
                    self.run_command("file.new", cx);
                    cx.notify();
                    return;
                }
                "c" if self.inline_target.is_some() => {
                    cx.write_to_clipboard(ClipboardItem::new_string(self.inline_buffer.clone()));
                    return;
                }
                "v" if self.inline_target.is_some() => {
                    if let Some(item) = cx.read_from_clipboard() {
                        if let Some(text) = item.text() {
                            self.inline_buffer.push_str(&text);
                            cx.notify();
                        }
                    }
                    return;
                }
                _ => {}
            }
        }

        // 3. F5 / Shift+F5 for Presentation Slideshow
        if key.eq_ignore_ascii_case("f5")
            && !ctrl_or_cmd
            && !alt
            && self.active_domain() == Some(DocumentDomain::Presentation)
        {
            self.start_slideshow(shift);
            cx.notify();
            return;
        }

        // 4. Inline text editor input
        let in_text_input = self.inline_target.is_some();
        if in_text_input && !ctrl_or_cmd && !alt {
            match key {
                "enter" => {
                    if let Err(e) = self.commit_inline_edit() {
                        self.window_state.status_bar.message = e;
                    }
                    cx.notify();
                    return;
                }
                "escape" => {
                    self.inline_target = None;
                    self.inline_buffer.clear();
                    self.window_state.status_bar.message = "Edit cancelled".to_string();
                    cx.notify();
                    return;
                }
                "backspace" => {
                    // Grapheme-cluster-safe deletion (preserves Vietnamese combining marks, §25!)
                    let end = self.inline_buffer.len();
                    let range = gear_typography::backspace_range(&self.inline_buffer, end);
                    if range.start < range.end && range.end <= self.inline_buffer.len() {
                        self.inline_buffer.drain(range);
                    }
                    cx.notify();
                    return;
                }
                _ => {
                    if let Some(ch) = ev.keystroke.key_char.as_deref() {
                        if !ch.is_empty() && !ch.chars().all(|c| c.is_control()) {
                            self.inline_buffer.push_str(ch);
                            cx.notify();
                            return;
                        }
                    }
                }
            }
        }

        // 5. Unified command router dispatch
        let ctx = ShortcutInputContext {
            modal_dialog_open: self.pending_close.is_some()
                || self.window_state.active_dialog != ShellDialogKind::None,
            in_text_input,
            ime_composing: self.ime_composing,
        };
        if let Some(outcome) = self.workspace.dispatch_keyboard_shortcut(
            key,
            ctrl_or_cmd,
            shift,
            alt,
            ctx,
        ) {
            match outcome {
                CommandRouteOutcome::Dispatched { command_id, .. } => {
                    self.run_command(&command_id, cx);
                    cx.notify();
                }
                CommandRouteOutcome::Rejected { command_id, reason } => {
                    self.window_state.status_bar.message =
                        format!("Command {command_id} disabled: {reason}");
                    cx.notify();
                }
            }
        }
    }

    fn format_cell_display(val: &CellValue) -> String {
        match val {
            CellValue::Blank | CellValue::EmptyString => String::new(),
            CellValue::Text(s) | CellValue::RichText(s) => s.to_string(),
            CellValue::SharedString { resolved, .. } => resolved.to_string(),
            CellValue::Number { raw: Some(r), .. } => r.to_string(),
            CellValue::Number { value, raw: None } => format!("{value}"),
            CellValue::DateSerial { serial, .. } => format!("{serial}"),
            CellValue::Boolean(b) => if *b { "TRUE" } else { "FALSE" }.to_string(),
            CellValue::Error(e) => format!("{e:?}"),
            CellValue::Formula { expr, cached, .. } => {
                let c = Self::format_cell_display(cached);
                if c.is_empty() {
                    format!("={expr}")
                } else {
                    c
                }
            }
        }
    }
}

impl Focusable for GearAppShellView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for GearAppShellView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // First-paint startup instrumentation
        if !self.first_paint_recorded {
            self.first_paint_recorded = true;
            let elapsed_ms = self.launch_instant.elapsed().as_secs_f64() * 1000.0;
            self.first_home_paint_ms = Some(elapsed_ms);
            self.bootstrap.mark_interactive_home_ready();
        }

        // Drain completed background PDF renders into byte-budgeted LRU cache (§21 & §22),
        // discarding any stale results for documents that have already been closed!
        if let Ok(mut inbox) = self.pdf_ready_inbox.lock() {
            for (d_id, p_idx, rev, res) in inbox.drain(..) {
                if self.workspace.session(d_id).is_none() {
                    continue;
                }
                match res {
                    Ok(dl) => {
                        self.pdf_page_errors.remove(&(d_id, p_idx, rev));
                        self.pdf_cache.insert_page(d_id, p_idx, rev, dl);
                    }
                    Err(e) => {
                        self.pdf_page_errors.insert((d_id, p_idx, rev), e);
                    }
                }
            }
        }

        // Fullscreen Slideshow overlay (F5 / Shift+F5) using REAL `paint_slide_display_list` + decoded images (§8 & §15)
        if let Some((doc_id, ref ss)) = self.slideshow {
            let slide_idx = ss.current_slide;
            let mut slide_count = 0usize;
            let mut display_list = None;
            let mut resolved_images: HashMap<u32, Result<Arc<RenderImage>, String>> =
                HashMap::new();
            if let Some(NativeDocumentSession::Presentation(pres)) = self.workspace.session(doc_id)
            {
                slide_count = pres.doc.slides.len();
                let pkg_path = pres.path.clone();
                if let Some(slide) = pres.doc.slides.get(slide_idx) {
                    let mut dl = render_slide_to_display_list(
                        slide,
                        pres.doc.slide_size,
                        &pres.doc.theme,
                    );
                    let active_duration = ss
                        .animations
                        .get(ss.completed_click_steps.saturating_sub(1))
                        .map(|a| a.duration_ms.max(1))
                        .unwrap_or(1);
                    let progress = if ss.animating {
                        (ss.active_elapsed_ms as f32 / active_duration as f32).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    apply_slideshow_animation_to_display_list(&mut dl, ss, progress);
                    for cmd in &dl.commands {
                        if let SlideCanvasCommand::DrawPicture {
                            xml_shape_id,
                            media_part: Some(part),
                            ..
                        } = cmd
                        {
                            let r = self
                                .slide_image_cache
                                .get_or_load(doc_id, &pkg_path, part);
                            resolved_images.insert(*xml_shape_id, r);
                        }
                    }
                    display_list = Some(Arc::new(dl));
                }
            }
            let resolved_images_arc = Arc::new(resolved_images);
            return div()
                .id("gear-slideshow-root")
                .track_focus(&self.focus_handle)
                .on_key_down(cx.listener(Self::handle_key_down))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .size_full()
                .bg(rgb(0x0B1120))
                .text_color(rgb(0xF8FAFC))
                .gap(px(12.0))
                .p(px(24.0))
                .child(
                    div().flex_1().w_full().child(gpui_canvas(
                        |_, _, _| {},
                        move |bounds, _, window, cx| {
                            if let Some(ref dl) = display_list {
                                canvas::paint_slide_display_list(
                                    dl,
                                    &resolved_images_arc,
                                    None,
                                    bounds,
                                    window,
                                    cx,
                                );
                            }
                        },
                    )),
                )
                .child(div().text_color(rgb(0x94A3B8)).child(format!(
                    "GearOffice Slideshow — Slide {} / {} | → / Space: Next | ←: Prev | Esc: Exit",
                    slide_idx + 1,
                    slide_count
                )));
        }

        let domain = self.active_domain();
        let palette = ModuleAccentPalette::for_domain(domain);
        let tokens = DesignTokens::resolve(
            self.window_state.theme,
            self.window_state.glass_mode,
            domain,
        );
        let bg_color = tokens.chrome_bg;
        let surface_color = tokens.surface;
        let glass_card = tokens.surface_elevated;
        let border_color = tokens.border;
        let text_primary = tokens.text_primary;
        let text_muted = tokens.text_muted;

        let active_doc_id = self.workspace.active_doc_id();
        let caps = active_doc_id
            .and_then(|id| self.workspace.session(id))
            .map(|s| s.capabilities());
        let can_edit = caps.is_some_and(|c| c.native_edit);
        let can_save = caps.is_some_and(|c| c.native_save);
        let status_msg = self.window_state.status_bar.message.clone();
        let showing_home = self.window_state.showing_home;
        let tabs_snapshot = self.workspace.tabs.clone();
        let recent_snapshot = self.workspace.lifecycle.recent_files().to_vec();
        let pinned_snapshot = self.pinned_paths.clone();
        let crash_count = self.crash_journals.len();
        let pending_close = self.pending_close.clone();
        let inline_active = self.inline_target.is_some();
        let inline_buf_display = self.inline_buffer.clone();
        let ai_open = self.window_state.ai_panel_open;
        let mem_mb = self.workspace.total_reserved_memory_bytes() as f64 / (1024.0 * 1024.0);
        let first_paint_str = self
            .first_home_paint_ms
            .map(|ms| format!("{ms:.1} ms"))
            .unwrap_or_else(|| "pending".to_string());

        // Dynamic Ribbon tab names per module (§7)
        let ribbon_tab_labels: Vec<&'static str> = match domain {
            Some(DocumentDomain::Writer) => vec![
                "File", "Home", "Insert", "Design", "Layout", "References", "Mailings", "Review",
                "View",
            ],
            Some(DocumentDomain::Spreadsheet) => vec![
                "File", "Home", "Insert", "Page Layout", "Formulas", "Data", "Review", "View",
            ],
            Some(DocumentDomain::Presentation) => vec![
                "File", "Home", "Insert", "Design", "Transitions", "Animations", "Slide Show",
                "Review", "View",
            ],
            Some(DocumentDomain::Pdf) => vec![
                "File", "Home", "Edit", "Organize", "Annotate", "View", "Protect", "Export",
            ],
            _ => vec!["Home", "Templates", "Settings", "About"],
        };

        // Main Workspace or Complete Home Screen (§6–§11)
        let workspace_body = if showing_home || active_doc_id.is_none() {
            match self.home_section {
                HomeSection::Settings => div()
                    .p(px(24.0))
                    .rounded(px(14.0))
                    .bg(surface_color)
                    .border_1()
                    .border_color(border_color)
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(div().text_xl().child(self.t("Cài đặt GearOffice", "GearOffice Settings")))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(self.t("Giao diện:", "Theme:"))
                            .child(
                                div()
                                    .id("set-theme-btn")
                                    .px(px(12.0))
                                    .py(px(6.0))
                                    .rounded(px(8.0))
                                    .bg(rgb(0x3B82F6))
                                    .text_color(rgb(0xFFFFFF))
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            this.window_state.theme = match this.window_state.theme {
                                                ThemeMode::Light => ThemeMode::Dark,
                                                ThemeMode::Dark => ThemeMode::System,
                                                ThemeMode::System => ThemeMode::Light,
                                            };
                                            cx.notify();
                                        }),
                                    )
                                    .child(format!("{:?}", self.window_state.theme)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(self.t("Chế độ Liquid Glass:", "Liquid Glass Mode:"))
                            .child(
                                div()
                                    .id("set-glass-btn")
                                    .px(px(12.0))
                                    .py(px(6.0))
                                    .rounded(px(8.0))
                                    .bg(glass_card)
                                    .border_1()
                                    .border_color(border_color)
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            this.window_state.glass_mode =
                                                match this.window_state.glass_mode {
                                                    LiquidGlassAdaptiveMode::AdaptivePerformance => {
                                                        LiquidGlassAdaptiveMode::FullVisualQuality
                                                    }
                                                    LiquidGlassAdaptiveMode::FullVisualQuality => {
                                                        LiquidGlassAdaptiveMode::MaximumPerformance
                                                    }
                                                    _ => {
                                                        LiquidGlassAdaptiveMode::AdaptivePerformance
                                                    }
                                                };
                                            cx.notify();
                                        }),
                                    )
                                    .child(format!("{:?}", self.window_state.glass_mode)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(self.t("Ngôn ngữ:", "Language:"))
                            .child(
                                div()
                                    .id("set-lang-btn")
                                    .px(px(12.0))
                                    .py(px(6.0))
                                    .rounded(px(8.0))
                                    .bg(glass_card)
                                    .border_1()
                                    .border_color(border_color)
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            this.lang = match this.lang {
                                                UiLang::Vi => UiLang::En,
                                                UiLang::En => UiLang::Vi,
                                            };
                                            cx.notify();
                                        }),
                                    )
                                    .child(match self.lang {
                                        UiLang::Vi => "Tiếng Việt",
                                        UiLang::En => "English",
                                    }),
                            ),
                    )
                    // Developer / Performance Diagnostics (§4: moved OUT of normal workspace status bar!)
                    .child(
                        div()
                            .mt(px(8.0))
                            .p(px(12.0))
                            .rounded(px(8.0))
                            .bg(glass_card)
                            .border_1()
                            .border_color(border_color)
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(self.t(
                                "Chẩn đoán hiệu năng (Developer)",
                                "Developer & Performance Diagnostics",
                            ))
                            .child(div().text_color(text_muted).child(format!(
                                "First Home Paint: {first_paint_str} | Global Budget Reserved: {mem_mb:.1} MiB / {} MiB | Runtime: Zero-ibis Native GearEngine",
                                self.workspace.global_memory_cap_bytes / (1024 * 1024)
                            ))),
                    ),

                HomeSection::About => div()
                    .p(px(24.0))
                    .rounded(px(14.0))
                    .bg(surface_color)
                    .border_1()
                    .border_color(border_color)
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(div().text_xl().child("GearOffice — All-in-One Native Rust + GPUI Suite"))
                    .child(div().text_color(text_muted).child(
                        "Architecture: Unified GearOffice.exe | Engines: GearWriter, GearSpreadsheet, GearCalc, GearPresentation, GearPDF, GearOOXML, GearODF, GearTypography, GearLayout, GearRender, GearAI, GearBoost.",
                    ))
                    .child(div().text_color(text_muted).child(
                        "Zero ibis-* production dependencies. Native GPU-accelerated Liquid Glass interface.",
                    )),

                HomeSection::Start => div()
                    .flex()
                    .flex_col()
                    .gap(px(16.0))
                    // Quick-Create & Open Action Cards (§6)
                    .child(
                        div()
                            .flex()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .id("home-new-word")
                                    .flex_1()
                                    .p(px(16.0))
                                    .rounded(px(12.0))
                                    .bg(rgb(0x2563EB))
                                    .text_color(rgb(0xFFFFFF))
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            this.create_new_document(DocumentDomain::Writer, false);
                                            cx.notify();
                                        }),
                                    )
                                    .child(self.t("+ Word mới (DOCX)", "+ New Word (DOCX)")),
                            )
                            .child(
                                div()
                                    .id("home-new-excel")
                                    .flex_1()
                                    .p(px(16.0))
                                    .rounded(px(12.0))
                                    .bg(rgb(0x16834A))
                                    .text_color(rgb(0xFFFFFF))
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            this.create_new_document(
                                                DocumentDomain::Spreadsheet,
                                                false,
                                            );
                                            cx.notify();
                                        }),
                                    )
                                    .child(self.t("+ Excel mới (XLSX)", "+ New Excel (XLSX)")),
                            )
                            .child(
                                div()
                                    .id("home-new-ppt")
                                    .flex_1()
                                    .p(px(16.0))
                                    .rounded(px(12.0))
                                    .bg(rgb(0xEA580C))
                                    .text_color(rgb(0xFFFFFF))
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            this.create_new_document(
                                                DocumentDomain::Presentation,
                                                false,
                                            );
                                            cx.notify();
                                        }),
                                    )
                                    .child(self.t(
                                        "+ PowerPoint mới (PPTX)",
                                        "+ New PowerPoint (PPTX)",
                                    )),
                            )
                            .child(
                                div()
                                    .id("home-open-pdf")
                                    .flex_1()
                                    .p(px(16.0))
                                    .rounded(px(12.0))
                                    .bg(rgb(0xDC2626))
                                    .text_color(rgb(0xFFFFFF))
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            this.prompt_open_file_dialog(cx);
                                        }),
                                    )
                                    .child(self.t("Mở PDF / Tài liệu…", "Open PDF / File…")),
                            ),
                    )
                    // Templates Row (§6)
                    .child(
                        div()
                            .p(px(16.0))
                            .rounded(px(12.0))
                            .bg(surface_color)
                            .border_1()
                            .border_color(border_color)
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
                            .child(self.t("Mẫu tài liệu chuẩn", "Document Templates"))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .id("tpl-vn-admin")
                                            .px(px(12.0))
                                            .py(px(8.0))
                                            .rounded(px(8.0))
                                            .bg(glass_card)
                                            .border_1()
                                            .border_color(border_color)
                                            .cursor_pointer()
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(|this, _, _, cx| {
                                                    this.create_new_document(
                                                        DocumentDomain::Writer,
                                                        true,
                                                    );
                                                    cx.notify();
                                                }),
                                            )
                                            .child("Văn bản hành chính A4 (Times New Roman)"),
                                    )
                                    .child(
                                        div()
                                            .id("tpl-budget")
                                            .px(px(12.0))
                                            .py(px(8.0))
                                            .rounded(px(8.0))
                                            .bg(glass_card)
                                            .border_1()
                                            .border_color(border_color)
                                            .cursor_pointer()
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(|this, _, _, cx| {
                                                    this.create_new_document(
                                                        DocumentDomain::Spreadsheet,
                                                        true,
                                                    );
                                                    cx.notify();
                                                }),
                                            )
                                            .child("Bảng dự toán tháng (XLSX + SUM)"),
                                    ),
                            ),
                    )
                    // Pinned + Recent Documents + Recovery
                    .child(
                        div()
                            .flex()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex_1()
                                    .p(px(16.0))
                                    .rounded(px(12.0))
                                    .bg(surface_color)
                                    .border_1()
                                    .border_color(border_color)
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.0))
                                    .child(self.t("Tài liệu gần đây", "Recent Documents"))
                                    .children(recent_snapshot.into_iter().take(6).map(|entry| {
                                        let p = entry.path.clone();
                                        let p_pin = entry.path.clone();
                                        let label = format!(
                                            "{} [{:?}]",
                                            entry.path.display(),
                                            entry.format
                                        );
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "recent-{}",
                                                        entry.path.display()
                                                    )))
                                                    .flex_1()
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
                                                    .child(label),
                                            )
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "pin-{}",
                                                        entry.path.display()
                                                    )))
                                                    .px(px(6.0))
                                                    .py(px(2.0))
                                                    .rounded(px(4.0))
                                                    .bg(glass_card)
                                                    .cursor_pointer()
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(move |this, _, _, cx| {
                                                            if !this.pinned_paths.contains(&p_pin) {
                                                                this.pinned_paths.push(p_pin.clone());
                                                            }
                                                            cx.notify();
                                                        }),
                                                    )
                                                    .child("Pin"),
                                            )
                                    })),
                            )
                            .child(
                                div()
                                    .w(px(320.0))
                                    .p(px(16.0))
                                    .rounded(px(12.0))
                                    .bg(surface_color)
                                    .border_1()
                                    .border_color(border_color)
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.0))
                                    .child(self.t("Đã ghim & Khôi phục", "Pinned & Recovery"))
                                    .children(pinned_snapshot.into_iter().map(|p| {
                                        let label = p.display().to_string();
                                        div()
                                            .id(SharedString::from(format!("pinned-{label}")))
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
                                            .child(format!("★ {label}"))
                                    }))
                                    .child(div().text_color(text_muted).child(format!(
                                        "GearRecovery local journals: {crash_count}"
                                    ))),
                            ),
                    ),
            }
        } else {
            let doc_id = active_doc_id.unwrap();
            match self.workspace.session(doc_id) {
                // GEARWRITER PAGINATED A4 GPUI CANVAS (§5 — ZERO hardcoded `take(60)`!)
                Some(NativeDocumentSession::Writer { format, session }) => {
                    let page_idx = self
                        .workspace
                        .tab_view_state(doc_id)
                        .map(|v| v.active_sub_index)
                        .unwrap_or(0);
                    let total_pages = session.layout.pages.len().max(1);
                    let clamped_page = page_idx.min(total_pages - 1);
                    let page_snap = session.layout.pages.get(clamped_page).cloned();
                    let page_dl = gear_render::build_page_display_list(&session.layout, clamped_page)
                        .map(Arc::new);
                    let mut para_texts: HashMap<usize, String> = HashMap::new();
                    let mut para_runs: HashMap<usize, Vec<StyledRunSpan>> = HashMap::new();
                    let mut editable_runs_on_page: Vec<(usize, usize, String)> = Vec::new();
                    if let Some(ref ps) = page_snap {
                        for frag in &ps.paragraphs {
                            if let Some(Block::Paragraph(p)) =
                                session.document.body.get(frag.source_index)
                            {
                                let mut full = String::new();
                                let mut spans = Vec::new();
                                for (ri, run) in p.runs.iter().enumerate() {
                                    let run_start = full.len();
                                    let mut run_txt = String::new();
                                    for ic in &run.content {
                                        if let InlineContent::Text { text, .. } = ic {
                                            run_txt.push_str(text);
                                        }
                                    }
                                    full.push_str(&run_txt);
                                    let run_end = full.len();
                                    let color_rgb = match run.props.color {
                                        Some(gear_model_primitives::ColorSpec::Rgb(c)) => c.0,
                                        _ => 0x0F172A,
                                    };
                                    spans.push(StyledRunSpan {
                                        byte_start: run_start,
                                        byte_end: run_end,
                                        font_family: run
                                            .props
                                            .font_ascii
                                            .clone()
                                            .unwrap_or_else(|| "Calibri".to_string()),
                                        font_size_half_pt: run
                                            .props
                                            .font_size
                                            .map(|hp| hp.0)
                                            .unwrap_or(22), // 11pt OOXML default
                                        bold: run.props.bold.unwrap_or(false),
                                        italic: run.props.italic.unwrap_or(false),
                                        underline: run
                                            .props
                                            .underline
                                            .as_deref()
                                            .is_some_and(|u| u != "none"),
                                        strikethrough: run.props.strike.unwrap_or(false),
                                        color_rgb,
                                    });
                                    // Preserve exact run boundaries when selecting for inline edit (§8)!
                                    if !run_txt.is_empty()
                                        && !editable_runs_on_page
                                            .iter()
                                            .any(|(pi, rj, _)| *pi == frag.source_index && *rj == ri)
                                    {
                                        editable_runs_on_page.push((frag.source_index, ri, run_txt));
                                    }
                                }
                                para_texts.insert(frag.source_index, full);
                                para_runs.insert(frag.source_index, spans);
                            }
                        }
                    }
                    let para_texts_arc = Arc::new(para_texts);
                    let para_runs_arc = Arc::new(para_runs);
                    let fmt_tag = format!("{format:?}");

                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .gap(px(8.0))
                        // Page Navigation + Ruler Bar
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .px(px(12.0))
                                .py(px(6.0))
                                .rounded(px(8.0))
                                .bg(surface_color)
                                .border_1()
                                .border_color(border_color)
                                .child(format!(
                                    "A4 Layout [{fmt_tag}] — Page {} / {}",
                                    clamped_page + 1,
                                    total_pages
                                ))
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .id("word-prev-page")
                                                .px(px(8.0))
                                                .py(px(3.0))
                                                .rounded(px(4.0))
                                                .bg(glass_card)
                                                .cursor_pointer()
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _, _, cx| {
                                                        if let Some(vs) = this
                                                            .workspace
                                                            .tab_view_state_mut(doc_id)
                                                        {
                                                            vs.active_sub_index =
                                                                vs.active_sub_index.saturating_sub(1);
                                                        }
                                                        cx.notify();
                                                    }),
                                                )
                                                .child("◀ Prev Page"),
                                        )
                                        .child(
                                            div()
                                                .id("word-next-page")
                                                .px(px(8.0))
                                                .py(px(3.0))
                                                .rounded(px(4.0))
                                                .bg(glass_card)
                                                .cursor_pointer()
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _, _, cx| {
                                                        let font_db =
                                                            gear_typography::FontDatabase::global();
                                                        let new_total = if let Some(
                                                            NativeDocumentSession::Writer {
                                                                session,
                                                                ..
                                                            },
                                                        ) = this.workspace.session_mut(doc_id)
                                                        {
                                                            session.resume_pagination(font_db, None);
                                                            session.layout.pages.len().max(1)
                                                        } else {
                                                            1
                                                        };
                                                        if let Some(vs) = this
                                                            .workspace
                                                            .tab_view_state_mut(doc_id)
                                                        {
                                                            vs.active_sub_index =
                                                                (vs.active_sub_index + 1)
                                                                    .min(new_total - 1);
                                                        }
                                                        cx.notify();
                                                    }),
                                                )
                                                .child("Next Page ▶"),
                                        ),
                                ),
                        )
                        // Real Paginated GPUI Canvas + Click-to-Edit Paragraph Strip
                        .child(
                            div()
                                .flex()
                                .flex_1()
                                .gap(px(12.0))
                                .child(div().flex_1().min_h(px(480.0)).child(gpui_canvas(
                                    |_, _, _| {},
                                    move |bounds, _, window, cx| {
                                        if let (Some(dl), Some(ps)) = (&page_dl, &page_snap) {
                                            canvas::paint_word_page(
                                                dl,
                                                ps,
                                                &para_texts_arc,
                                                &para_runs_arc,
                                                bounds,
                                                window,
                                                cx,
                                            );
                                        }
                                    },
                                )))
                                .child(
                                    div()
                                        .w(px(230.0))
                                        .p(px(8.0))
                                        .rounded(px(8.0))
                                        .bg(surface_color)
                                        .border_1()
                                        .border_color(border_color)
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(div().text_color(text_muted).child("Edit Run (Preserves Sibling Runs)"))
                                        .children(editable_runs_on_page.into_iter().take(24).map(
                                            |(pi, ri, run_text)| {
                                                let existing = run_text.clone();
                                                let preview: String =
                                                    run_text.chars().take(22).collect();
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "w-edit-{pi}-{ri}"
                                                    )))
                                                    .px(px(8.0))
                                                    .py(px(4.0))
                                                    .rounded(px(4.0))
                                                    .bg(glass_card)
                                                    .cursor_pointer()
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(move |this, _, _, cx| {
                                                            this.word_selected_para
                                                                .insert(doc_id, pi);
                                                            this.inline_target = Some(
                                                                InlineEditTarget::WordParagraph {
                                                                    doc_id,
                                                                    para_idx: pi,
                                                                    run_idx: ri,
                                                                },
                                                            );
                                                            this.inline_buffer = existing.clone();
                                                            cx.notify();
                                                        }),
                                                    )
                                                    .child(format!("¶{}.r{}: {}", pi + 1, ri + 1, preview))
                                            },
                                        )),
                                ),
                        )
                }

                // GEARSPREADSHEET VIRTUALIZED GRID WORKSPACE (§9)
                Some(NativeDocumentSession::Spreadsheet {
                    format,
                    backend,
                    grid,
                    ..
                }) => {
                    let active_sheet = grid.active_sheet_index;
                    let sheet_names = backend.sheet_names();
                    let (r0, c0) = self
                        .sheet_viewport_origin
                        .get(&doc_id)
                        .copied()
                        .unwrap_or((0, 0));
                    let (sel_r, sel_c) = self
                        .sheet_selection
                        .get(&doc_id)
                        .copied()
                        .unwrap_or((0, 0));
                    // Compute visible rows & columns dynamically from actual GPUI window viewport size (§6)!
                    let vp = window.viewport_size();
                    let zoom_factor =
                        (self.window_state.status_bar.zoom_percent as f32 / 100.0).max(0.5);
                    let row_h_px = (26.0 * zoom_factor).max(18.0);
                    let col_w_px = (128.0 * zoom_factor).max(80.0);
                    let avail_h = (f32::from(vp.height) - 270.0).max(200.0);
                    let avail_w = (f32::from(vp.width) - 100.0).max(400.0);
                    let vis_rows = ((avail_h / row_h_px).floor() as u32).clamp(8, 48);
                    let vis_cols = ((avail_w / col_w_px).floor() as u32).clamp(4, 16);
                    let slice = backend.query_viewport(
                        active_sheet,
                        r0,
                        r0 + vis_rows - 1,
                        c0,
                        c0 + vis_cols - 1,
                    );
                    let mut cell_map: HashMap<(u32, u32), String> = HashMap::new();
                    for c in slice.cells {
                        cell_map.insert((c.row, c.col), Self::format_cell_display(&c.typed));
                    }
                    let sel_val = cell_map
                        .get(&(sel_r, sel_c))
                        .cloned()
                        .unwrap_or_default();

                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        // Name Box + Formula Bar + Virtualized Scroll Controls
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .p(px(8.0))
                                .rounded(px(8.0))
                                .bg(surface_color)
                                .border_1()
                                .border_color(border_color)
                                .child(
                                    div()
                                        .px(px(10.0))
                                        .py(px(3.0))
                                        .rounded(px(4.0))
                                        .bg(glass_card)
                                        .child(format_a1_ref(sel_r, sel_c)),
                                )
                                .child(div().flex_1().child(format!("fx  {sel_val}")))
                                .child(
                                    div()
                                        .id("sheet-top")
                                        .px(px(8.0))
                                        .py(px(3.0))
                                        .rounded(px(4.0))
                                        .bg(glass_card)
                                        .cursor_pointer()
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _, _, cx| {
                                                this.sheet_viewport_origin.insert(doc_id, (0, 0));
                                                cx.notify();
                                            }),
                                        )
                                        .child("⤒ Top"),
                                )
                                .child(
                                    div()
                                        .id("sheet-up")
                                        .px(px(8.0))
                                        .py(px(3.0))
                                        .rounded(px(4.0))
                                        .bg(glass_card)
                                        .cursor_pointer()
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _, _, cx| {
                                                let e = this
                                                    .sheet_viewport_origin
                                                    .entry(doc_id)
                                                    .or_insert((0, 0));
                                                e.0 = e.0.saturating_sub(15);
                                                cx.notify();
                                            }),
                                        )
                                        .child("▲ Up"),
                                )
                                .child(
                                    div()
                                        .id("sheet-down")
                                        .px(px(8.0))
                                        .py(px(3.0))
                                        .rounded(px(4.0))
                                        .bg(glass_card)
                                        .cursor_pointer()
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _, _, cx| {
                                                let e = this
                                                    .sheet_viewport_origin
                                                    .entry(doc_id)
                                                    .or_insert((0, 0));
                                                e.0 = e.0.saturating_add(15);
                                                cx.notify();
                                            }),
                                        )
                                        .child("▼ Down"),
                                ),
                        )
                        // Virtualized Grid with Smooth Mouse-Wheel Scrolling + Column Headers + Row Numbers (§6)
                        .child(
                            div()
                                .id("sheet-grid-viewport")
                                .flex()
                                .flex_col()
                                .flex_1()
                                .border_1()
                                .border_color(border_color)
                                .bg(surface_color)
                                .on_scroll_wheel(cx.listener(
                                    move |this, ev: &ScrollWheelEvent, _, cx| {
                                        let (dx, dy) = match ev.delta {
                                            ScrollDelta::Lines(pt) => (pt.x * 3.0, pt.y * 3.0),
                                            ScrollDelta::Pixels(pt) => {
                                                (f32::from(pt.x) / 36.0, f32::from(pt.y) / 24.0)
                                            }
                                        };
                                        let e = this
                                            .sheet_viewport_origin
                                            .entry(doc_id)
                                            .or_insert((0, 0));
                                        if ev.modifiers.shift {
                                            let step = (-dy).round() as i32;
                                            e.1 = (e.1 as i32 + step).clamp(0, 16_370) as u32;
                                        } else {
                                            let vstep = (-dy).round() as i32;
                                            let hstep = (-dx).round() as i32;
                                            e.0 = (e.0 as i32 + vstep).clamp(0, 1_048_500) as u32;
                                            e.1 = (e.1 as i32 + hstep).clamp(0, 16_370) as u32;
                                        }
                                        cx.notify();
                                    },
                                ))
                                .child(
                                    div()
                                        .flex()
                                        .bg(glass_card)
                                        .border_b_1()
                                        .border_color(border_color)
                                        .child(
                                            div()
                                                .w(px(56.0))
                                                .px(px(6.0))
                                                .py(px(4.0))
                                                .text_color(text_muted)
                                                .child(format!("{format:?}")),
                                        )
                                        .children((c0..(c0 + vis_cols)).map(|c| {
                                            div()
                                                .flex_1()
                                                .px(px(6.0))
                                                .py(px(4.0))
                                                .border_l_1()
                                                .border_color(border_color)
                                                .text_color(text_muted)
                                                .child(col_index_to_letters(c))
                                        })),
                                )
                                .children((r0..(r0 + vis_rows)).map(|r| {
                                    div()
                                        .flex()
                                        .border_b_1()
                                        .border_color(border_color)
                                        .child(
                                            div()
                                                .w(px(56.0))
                                                .px(px(6.0))
                                                .py(px(3.0))
                                                .bg(glass_card)
                                                .text_color(text_muted)
                                                .child(format!("{}", r + 1)),
                                        )
                                        .children((c0..(c0 + vis_cols)).map(|c| {
                                            let val = cell_map
                                                .get(&(r, c))
                                                .cloned()
                                                .unwrap_or_default();
                                            let selected = r == sel_r && c == sel_c;
                                            let edit_val = val.clone();
                                            div()
                                                .id(SharedString::from(format!("cell-{r}-{c}")))
                                                .flex_1()
                                                .px(px(6.0))
                                                .py(px(3.0))
                                                .border_l_1()
                                                .border_color(if selected {
                                                    rgb(palette.primary_rgb)
                                                } else {
                                                    border_color
                                                })
                                                .cursor_pointer()
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _, _, cx| {
                                                        this.sheet_selection
                                                            .insert(doc_id, (r, c));
                                                        this.inline_target = Some(
                                                            InlineEditTarget::SpreadsheetCell {
                                                                doc_id,
                                                                sheet_idx: active_sheet,
                                                                row: r,
                                                                col: c,
                                                            },
                                                        );
                                                        this.inline_buffer = edit_val.clone();
                                                        cx.notify();
                                                    }),
                                                )
                                                .child(val)
                                        }))
                                })),
                        )
                        // Sheet Tabs
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .children(sheet_names.into_iter().enumerate().map(|(idx, name)| {
                                    let is_cur = idx == active_sheet;
                                    div()
                                        .id(SharedString::from(format!("sheet-tab-{idx}")))
                                        .px(px(12.0))
                                        .py(px(4.0))
                                        .rounded(px(6.0))
                                        .bg(if is_cur {
                                            rgb(palette.primary_rgb)
                                        } else {
                                            surface_color
                                        })
                                        .text_color(if is_cur {
                                            rgb(0xFFFFFF)
                                        } else {
                                            text_primary
                                        })
                                        .cursor_pointer()
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _, _, cx| {
                                                if let Some(NativeDocumentSession::Spreadsheet {
                                                    backend,
                                                    grid,
                                                    ..
                                                }) = this.workspace.session_mut(doc_id)
                                                {
                                                    if let NativeSpreadsheetBackend::Ooxml(wb) =
                                                        backend
                                                    {
                                                        let _ = wb.activate_sheet(idx);
                                                    }
                                                    grid.active_sheet_index = idx;
                                                    this.sheet_viewport_origin
                                                        .insert(doc_id, (0, 0));
                                                }
                                                cx.notify();
                                            }),
                                        )
                                        .child(name)
                                })),
                        )
                }

                // GEARPRESENTATION REAL GPUI CANVAS WORKSPACE WITH REAL DECODED IMAGES (§15 & §16)
                Some(NativeDocumentSession::Presentation(pres)) => {
                    let active_idx = pres.active_slide_index;
                    let total_slides = pres.doc.slides.len();
                    let pkg_path = pres.path.clone();
                    let selected_shape = self.ppt_selected_shape.get(&doc_id).copied();
                    let mut shape_runs: Vec<(u32, String)> = Vec::new();
                    let mut resolved_images: HashMap<u32, Result<Arc<RenderImage>, String>> =
                        HashMap::new();
                    let slide_dl = pres.doc.slides.get(active_idx).map(|slide| {
                        let dl = render_slide_to_display_list(
                            slide,
                            pres.doc.slide_size,
                            &pres.doc.theme,
                        );
                        for cmd in &dl.commands {
                            match cmd {
                                SlideCanvasCommand::DrawTextRun {
                                    xml_shape_id, text, ..
                                } => {
                                    if !shape_runs.iter().any(|(id, _)| *id == *xml_shape_id) {
                                        shape_runs.push((*xml_shape_id, text.clone()));
                                    }
                                }
                                SlideCanvasCommand::DrawPicture {
                                    xml_shape_id,
                                    media_part: Some(part),
                                    ..
                                } => {
                                    let r = self
                                        .slide_image_cache
                                        .get_or_load(doc_id, &pkg_path, part);
                                    resolved_images.insert(*xml_shape_id, r);
                                }
                                _ => {}
                            }
                        }
                        Arc::new(dl)
                    });
                    let resolved_images_arc = Arc::new(resolved_images);
                    div()
                        .flex()
                        .gap(px(12.0))
                        .flex_1()
                        // Thumbnails + Reorder Controls
                        .child(
                            div()
                                .w(px(196.0))
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .p(px(8.0))
                                .rounded(px(8.0))
                                .bg(surface_color)
                                .border_1()
                                .border_color(border_color)
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .id("ppt-move-up")
                                                .flex_1()
                                                .px(px(6.0))
                                                .py(px(3.0))
                                                .rounded(px(4.0))
                                                .bg(glass_card)
                                                .cursor_pointer()
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _, _, cx| {
                                                        if active_idx > 0 {
                                                            if let Some(
                                                                NativeDocumentSession::Presentation(
                                                                    p,
                                                                ),
                                                            ) = this.workspace.session_mut(doc_id)
                                                            {
                                                                let _ = p.execute(
                                                                    PresentationCommand::ReorderSlides {
                                                                        from_index: active_idx,
                                                                        to_index: active_idx - 1,
                                                                    },
                                                                );
                                                            }
                                                            this.workspace.sync_dirty_state(doc_id);
                                                            cx.notify();
                                                        }
                                                    }),
                                                )
                                                .child("▲ Up"),
                                        )
                                        .child(
                                            div()
                                                .id("ppt-move-down")
                                                .flex_1()
                                                .px(px(6.0))
                                                .py(px(3.0))
                                                .rounded(px(4.0))
                                                .bg(glass_card)
                                                .cursor_pointer()
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _, _, cx| {
                                                        if active_idx + 1 < total_slides {
                                                            if let Some(
                                                                NativeDocumentSession::Presentation(
                                                                    p,
                                                                ),
                                                            ) = this.workspace.session_mut(doc_id)
                                                            {
                                                                let _ = p.execute(
                                                                    PresentationCommand::ReorderSlides {
                                                                        from_index: active_idx,
                                                                        to_index: active_idx + 1,
                                                                    },
                                                                );
                                                            }
                                                            this.workspace.sync_dirty_state(doc_id);
                                                            cx.notify();
                                                        }
                                                    }),
                                                )
                                                .child("▼ Down"),
                                        ),
                                )
                                .children((0..total_slides.min(30)).map(|si| {
                                    let is_cur = si == active_idx;
                                    div()
                                        .id(SharedString::from(format!("slide-thumb-{si}")))
                                        .px(px(10.0))
                                        .py(px(8.0))
                                        .rounded(px(6.0))
                                        .bg(if is_cur {
                                            rgb(palette.primary_rgb)
                                        } else {
                                            glass_card
                                        })
                                        .text_color(if is_cur {
                                            rgb(0xFFFFFF)
                                        } else {
                                            text_primary
                                        })
                                        .cursor_pointer()
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _, _, cx| {
                                                if let Some(NativeDocumentSession::Presentation(
                                                    pres,
                                                )) = this.workspace.session_mut(doc_id)
                                                {
                                                    let _ = pres.select_slide(si);
                                                }
                                                cx.notify();
                                            }),
                                        )
                                        .child(format!("Slide {}", si + 1))
                                })),
                        )
                        // Real EMU-Scaled 16:9 GPUI Slide Canvas + Shape Selector Bar
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .child(div().flex_1().min_h(px(420.0)).child(gpui_canvas(
                                    |_, _, _| {},
                                    move |bounds, _, window, cx| {
                                        if let Some(ref dl) = slide_dl {
                                            canvas::paint_slide_display_list(
                                                dl,
                                                &resolved_images_arc,
                                                selected_shape,
                                                bounds,
                                                window,
                                                cx,
                                            );
                                        }
                                    },
                                )))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .p(px(8.0))
                                        .rounded(px(8.0))
                                        .bg(surface_color)
                                        .border_1()
                                        .border_color(border_color)
                                        .child(div().text_color(text_muted).child("Shapes:"))
                                        .children(shape_runs.into_iter().map(|(sid, text)| {
                                            let existing = text.clone();
                                            let preview: String = text.chars().take(18).collect();
                                            div()
                                                .id(SharedString::from(format!("ppt-shape-{sid}")))
                                                .px(px(8.0))
                                                .py(px(4.0))
                                                .rounded(px(4.0))
                                                .bg(if selected_shape == Some(sid) {
                                                    rgb(palette.primary_rgb)
                                                } else {
                                                    glass_card
                                                })
                                                .text_color(if selected_shape == Some(sid) {
                                                    rgb(0xFFFFFF)
                                                } else {
                                                    text_primary
                                                })
                                                .cursor_pointer()
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _, _, cx| {
                                                        this.ppt_selected_shape.insert(doc_id, sid);
                                                        this.inline_target = Some(
                                                            InlineEditTarget::PresentationShape {
                                                                doc_id,
                                                                slide_idx: active_idx,
                                                                shape_id: sid,
                                                            },
                                                        );
                                                        this.inline_buffer = existing.clone();
                                                        cx.notify();
                                                    }),
                                                )
                                                .child(format!("#{sid}: {preview}"))
                                        })),
                                ),
                        )
                }

                // GEARPDF BACKGROUND-SCHEDULED + BYTE-BUDGETED LRU GPU CANVAS (§20, §21, §22)
                Some(NativeDocumentSession::Pdf(pdf)) => {
                    let page_idx = self
                        .workspace
                        .tab_view_state(doc_id)
                        .map(|v| v.active_sub_index)
                        .unwrap_or(0);
                    let total_pages = pdf.doc.page_count().max(1);
                    let clamped_p = page_idx.min(total_pages - 1);
                    let signed = pdf.capabilities().has_digital_signatures;
                    let rev = pdf.revision;
                    let pdf_path = pdf.path.clone();

                    enum PdfPageViewState {
                        Ready(Arc<GearPdfPageDisplayList>, Arc<HashMap<usize, Arc<RenderImage>>>),
                        Loading,
                        Error(String),
                    }

                    let page_state = if let Some(err) =
                        self.pdf_page_errors.get(&(doc_id, clamped_p, rev))
                    {
                        PdfPageViewState::Error(err.clone())
                    } else if let Some(dl) = self.pdf_cache.get_page(doc_id, clamped_p, rev) {
                        match canvas::check_pdf_display_list_fidelity(&dl) {
                            Err(fidelity_err) => PdfPageViewState::Error(fidelity_err),
                            Ok(()) => {
                                let mut tex_map = HashMap::new();
                                let mut tex_err = None;
                                for (op_idx, op) in dl.ops.iter().enumerate() {
                                    if let gear_pdf::GearPdfDrawOp::Image {
                                        width,
                                        height,
                                        rgba,
                                        ..
                                    } = op
                                    {
                                        match self.pdf_cache.get_or_build_image(
                                            doc_id, clamped_p, rev, op_idx, *width, *height, rgba,
                                        ) {
                                            Ok(rimg) => {
                                                tex_map.insert(op_idx, rimg);
                                            }
                                            Err(e) => {
                                                tex_err = Some(e);
                                                break;
                                            }
                                        }
                                    }
                                }
                                if let Some(e) = tex_err {
                                    PdfPageViewState::Error(e)
                                } else {
                                    PdfPageViewState::Ready(dl, Arc::new(tex_map))
                                }
                            }
                        }
                    } else {
                        // NEVER block GPUI render thread: schedule on bounded `GearScheduler` (§21)!
                        let key = (doc_id, clamped_p, rev);
                        let should_submit = self
                            .pdf_inflight
                            .lock()
                            .map(|mut s| s.insert(key))
                            .unwrap_or(false);
                        if should_submit {
                            let cancel = self
                                .pdf_cancels
                                .entry(doc_id)
                                .or_insert_with(CancellationToken::new)
                                .clone();
                            let cancel_check = cancel.clone();
                            let inbox = Arc::clone(&self.pdf_ready_inbox);
                            let inflight = Arc::clone(&self.pdf_inflight);
                            let dedup = format!("gearapp-pdf:{}:{clamped_p}:{rev}", doc_id.0);
                            self.pdf_scheduler.submit(
                                TaskPriority::P1ActiveDocument,
                                Some(dedup),
                                cancel,
                                None,
                                move || {
                                    if !cancel_check.is_cancelled() {
                                        let res = gear_pdf::PdfDocument::open(&pdf_path)
                                            .and_then(|doc| doc.render_page_native(clamped_p, None))
                                            .map(Arc::new)
                                            .map_err(|e| e.to_string());
                                        if !cancel_check.is_cancelled() {
                                            if let Ok(mut q) = inbox.lock() {
                                                q.push((doc_id, clamped_p, rev, res));
                                            }
                                        }
                                    }
                                    if let Ok(mut s) = inflight.lock() {
                                        s.remove(&key);
                                    }
                                },
                            );
                        }
                        PdfPageViewState::Loading
                    };

                    div()
                        .flex()
                        .gap(px(12.0))
                        .flex_1()
                        // Page Thumbnails Sidebar
                        .child(
                            div()
                                .w(px(160.0))
                                .p(px(8.0))
                                .rounded(px(8.0))
                                .bg(surface_color)
                                .border_1()
                                .border_color(border_color)
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .children((0..total_pages.min(25)).map(|pi| {
                                    let is_cur = pi == clamped_p;
                                    div()
                                        .id(SharedString::from(format!("pdf-thumb-{pi}")))
                                        .px(px(10.0))
                                        .py(px(6.0))
                                        .rounded(px(6.0))
                                        .bg(if is_cur {
                                            rgb(palette.primary_rgb)
                                        } else {
                                            glass_card
                                        })
                                        .text_color(if is_cur {
                                            rgb(0xFFFFFF)
                                        } else {
                                            text_primary
                                        })
                                        .cursor_pointer()
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _, _, cx| {
                                                if let Some(vs) =
                                                    this.workspace.tab_view_state_mut(doc_id)
                                                {
                                                    vs.active_sub_index = pi;
                                                }
                                                cx.notify();
                                            }),
                                        )
                                        .child(format!("Page {}", pi + 1))
                                })),
                        )
                        // Real Native PDF GPU Canvas (vector paths, glyph outlines, cached images, clipping)
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .px(px(12.0))
                                        .py(px(6.0))
                                        .rounded(px(8.0))
                                        .bg(surface_color)
                                        .border_1()
                                        .border_color(border_color)
                                        .child(format!(
                                            "Page {} / {} {}",
                                            clamped_p + 1,
                                            total_pages,
                                            if signed {
                                                "— Digitally Signed (Original Protected)"
                                            } else {
                                                ""
                                            }
                                        )),
                                )
                                .child(match page_state {
                                    PdfPageViewState::Ready(dl_arc, tex_arc) => div()
                                        .flex_1()
                                        .min_h(px(480.0))
                                        .child(gpui_canvas(
                                            |_, _, _| {},
                                            move |bounds, _, window, _| {
                                                let _ = canvas::paint_gear_pdf_display_list(
                                                    &dl_arc, &tex_arc, bounds, window,
                                                );
                                            },
                                        )),
                                    PdfPageViewState::Loading => div()
                                        .p(px(20.0))
                                        .rounded(px(8.0))
                                        .bg(surface_color)
                                        .border_1()
                                        .border_color(border_color)
                                        .text_color(text_muted)
                                        .child(format!(
                                            "Rendering PDF page {} on background worker…",
                                            clamped_p + 1
                                        )),
                                    PdfPageViewState::Error(err) => div()
                                        .p(px(20.0))
                                        .rounded(px(8.0))
                                        .bg(rgb(0xFEE2E2))
                                        .text_color(rgb(0x991B1B))
                                        .child(format!(
                                            "PDF native fidelity gate / render error (page {}): {err}",
                                            clamped_p + 1
                                        )),
                                }),
                        )
                }

                None => div().child("Session unavailable"),
            }
        };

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
                            .px(px(12.0))
                            .py(px(4.0))
                            .rounded(px(8.0))
                            .bg(rgb(palette.accent_rgb))
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.window_state.showing_home = true;
                                    this.home_section = HomeSection::Start;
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
                            .id("gear-ai-btn")
                            .ml_auto()
                            .px(px(10.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(rgb(ModuleAccentPalette::GEAR_AI.primary_rgb))
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.window_state.ai_panel_open =
                                        !this.window_state.ai_panel_open;
                                    cx.notify();
                                }),
                            )
                            .child("GearAI"),
                    ),
            )
            // Dynamic Ribbon Tab Strip (§7)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .px(px(16.0))
                    .py(px(4.0))
                    .bg(surface_color)
                    .border_b_1()
                    .border_color(border_color)
                    .children(ribbon_tab_labels.into_iter().map(|lbl| {
                        div()
                            .id(SharedString::from(format!("rtab-{lbl}")))
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    if lbl == "Settings" {
                                        this.window_state.showing_home = true;
                                        this.home_section = HomeSection::Settings;
                                    } else if lbl == "About" {
                                        this.window_state.showing_home = true;
                                        this.home_section = HomeSection::About;
                                    } else if lbl == "Home" || lbl == "Templates" {
                                        if this.window_state.showing_home {
                                            this.home_section = HomeSection::Start;
                                        }
                                    }
                                    this.window_state.active_ribbon_tab = lbl.to_lowercase();
                                    cx.notify();
                                }),
                            )
                            .child(lbl)
                    })),
            )
            // Unified Actionable Ribbon Command Bar (§7 & §12)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(16.0))
                    .py(px(6.0))
                    .bg(glass_card)
                    .border_b_1()
                    .border_color(border_color)
                    .child(
                        div()
                            .id("rib-open")
                            .px(px(10.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(surface_color)
                            .border_1()
                            .border_color(border_color)
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.run_command("file.open", cx);
                                }),
                            )
                            .child(self.t("Mở (Ctrl+O)", "Open (Ctrl+O)")),
                    )
                    .child(
                        div()
                            .id("rib-save")
                            .px(px(10.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(if can_save {
                                rgb(palette.primary_rgb)
                            } else {
                                surface_color
                            })
                            .text_color(if can_save { rgb(0xFFFFFF) } else { text_muted })
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.run_command("file.save", cx);
                                    cx.notify();
                                }),
                            )
                            .child(self.t("Lưu (Ctrl+S)", "Save (Ctrl+S)")),
                    )
                    .child(
                        div()
                            .id("rib-save-as")
                            .px(px(10.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(surface_color)
                            .border_1()
                            .border_color(border_color)
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.run_command("file.save-as", cx);
                                }),
                            )
                            .child(self.t("Lưu thành…", "Save As…")),
                    )
                    .child(
                        div()
                            .id("rib-undo")
                            .px(px(10.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(surface_color)
                            .border_1()
                            .border_color(border_color)
                            .text_color(if can_edit { text_primary } else { text_muted })
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.run_command("edit.undo", cx);
                                    cx.notify();
                                }),
                            )
                            .child("Undo"),
                    )
                    .child(
                        div()
                            .id("rib-redo")
                            .px(px(10.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(surface_color)
                            .border_1()
                            .border_color(border_color)
                            .text_color(if can_edit { text_primary } else { text_muted })
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.run_command("edit.redo", cx);
                                    cx.notify();
                                }),
                            )
                            .child("Redo"),
                    )
                    .when(domain == Some(DocumentDomain::Presentation), |bar| {
                        bar.child(
                            div()
                                .id("rib-f5")
                                .px(px(10.0))
                                .py(px(4.0))
                                .rounded(px(6.0))
                                .bg(rgb(0xEA580C))
                                .text_color(rgb(0xFFFFFF))
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        this.start_slideshow(false);
                                        cx.notify();
                                    }),
                                )
                                .child("Slideshow (F5)"),
                        )
                    })
                    .child(
                        div()
                            .id("rib-close")
                            .ml_auto()
                            .px(px(10.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(surface_color)
                            .border_1()
                            .border_color(border_color)
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.run_command("file.close", cx);
                                    cx.notify();
                                }),
                            )
                            .child(self.t("Đóng tab", "Close Tab")),
                    ),
            )
            // Safe Unsaved-Close Confirmation Bar (§13)
            .when_some(pending_close, |root, (cid, title)| {
                root.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .px(px(16.0))
                        .py(px(8.0))
                        .bg(rgb(0xFEF3C7))
                        .text_color(rgb(0x92400E))
                        .child(format!("Unsaved changes in '{title}':"))
                        .child(
                            div()
                                .id("close-save-btn")
                                .px(px(10.0))
                                .py(px(4.0))
                                .rounded(px(4.0))
                                .bg(rgb(0x16834A))
                                .text_color(rgb(0xFFFFFF))
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        let out = this
                                            .workspace
                                            .resolve_close_document(cid, CloseDecision::Save);
                                        match out {
                                            CloseRequestOutcome::Closed => {
                                                this.pending_close = None;
                                                this.window_state.active_dialog =
                                                    ShellDialogKind::None;
                                                if this.workspace.tabs.is_empty() {
                                                    this.window_state.showing_home = true;
                                                }
                                                this.window_state.status_bar.message =
                                                    "Saved and closed".to_string();
                                            }
                                            CloseRequestOutcome::SaveFailed { error, .. } => {
                                                this.window_state.status_bar.message = format!(
                                                    "Save failed (tab kept open): {error}"
                                                );
                                            }
                                            _ => {}
                                        }
                                        cx.notify();
                                    }),
                                )
                                .child("Save & Close"),
                        )
                        .child(
                            div()
                                .id("close-discard-btn")
                                .px(px(10.0))
                                .py(px(4.0))
                                .rounded(px(4.0))
                                .bg(rgb(0xDC2626))
                                .text_color(rgb(0xFFFFFF))
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        this.workspace
                                            .resolve_close_document(cid, CloseDecision::Discard);
                                        this.pending_close = None;
                                        this.window_state.active_dialog = ShellDialogKind::None;
                                        if this.workspace.tabs.is_empty() {
                                            this.window_state.showing_home = true;
                                        }
                                        this.window_state.status_bar.message =
                                            "Discarded unsaved changes and closed".to_string();
                                        cx.notify();
                                    }),
                                )
                                .child("Discard"),
                        )
                        .child(
                            div()
                                .id("close-cancel-btn")
                                .px(px(10.0))
                                .py(px(4.0))
                                .rounded(px(4.0))
                                .bg(rgb(0xFFFFFF))
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        this.workspace
                                            .resolve_close_document(cid, CloseDecision::Cancel);
                                        this.pending_close = None;
                                        this.window_state.active_dialog = ShellDialogKind::None;
                                        this.window_state.status_bar.message =
                                            "Close cancelled".to_string();
                                        cx.notify();
                                    }),
                                )
                                .child("Cancel"),
                        ),
                )
            })
            // Live Inline Editor Input Bar
            .when(inline_active, |root| {
                root.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .px(px(16.0))
                        .py(px(8.0))
                        .bg(rgb(0xDBEAFE))
                        .text_color(rgb(0x1E3A8A))
                        .child(format!("Editing: {inline_buf_display}▎"))
                        .child(div().ml_auto().child("Enter: Commit | Esc: Cancel")),
                )
            })
            // Main Workspace + Optional GearAI Side Panel (§14)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .p(px(16.0))
                    .gap(px(12.0))
                    .child(div().flex().flex_col().flex_1().child(workspace_body))
                    .when(ai_open, |row| {
                        let msgs = self.ai_panel.snapshot_messages();
                        let cur_model = self.ai_panel.model;
                        let busy = self.ai_panel.is_busy();
                        row.child(
                            div()
                                .w(px(320.0))
                                .p(px(14.0))
                                .rounded(px(12.0))
                                .bg(surface_color)
                                .border_1()
                                .border_color(rgb(ModuleAccentPalette::GEAR_AI.primary_rgb))
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_color(rgb(
                                                    ModuleAccentPalette::GEAR_AI.primary_rgb,
                                                ))
                                                .child("GearOffice AI (DeepSeek)"),
                                        )
                                        .child(
                                            div()
                                                .id("ai-model-toggle")
                                                .px(px(8.0))
                                                .py(px(2.0))
                                                .rounded(px(4.0))
                                                .bg(glass_card)
                                                .cursor_pointer()
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(|this, _, _, cx| {
                                                        this.ai_panel.toggle_model();
                                                        cx.notify();
                                                    }),
                                                )
                                                .child(cur_model),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap(px(6.0))
                                        .children(msgs.into_iter().rev().take(10).rev().map(
                                            |(role, body)| {
                                                div()
                                                    .p(px(8.0))
                                                    .rounded(px(6.0))
                                                    .bg(glass_card)
                                                    .child(format!("{role}: {body}"))
                                            },
                                        )),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .id("ai-ask-btn")
                                                .flex_1()
                                                .px(px(10.0))
                                                .py(px(6.0))
                                                .rounded(px(6.0))
                                                .bg(rgb(ModuleAccentPalette::GEAR_AI.primary_rgb))
                                                .text_color(rgb(0xFFFFFF))
                                                .cursor_pointer()
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(|this, _, _, cx| {
                                                        this.inline_target =
                                                            Some(InlineEditTarget::AiPrompt);
                                                        this.inline_buffer.clear();
                                                        cx.notify();
                                                    }),
                                                )
                                                .child(if busy { "Streaming…" } else { "Ask GearAI…" }),
                                        )
                                        .when(busy, |bar| {
                                            bar.child(
                                                div()
                                                    .id("ai-cancel-btn")
                                                    .px(px(8.0))
                                                    .py(px(6.0))
                                                    .rounded(px(6.0))
                                                    .bg(rgb(0xDC2626))
                                                    .text_color(rgb(0xFFFFFF))
                                                    .cursor_pointer()
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(|this, _, _, cx| {
                                                            this.ai_panel.cancel_active();
                                                            cx.notify();
                                                        }),
                                                    )
                                                    .child("Stop"),
                                            )
                                        })
                                        .child(
                                            div()
                                                .id("ai-clear-btn")
                                                .px(px(10.0))
                                                .py(px(6.0))
                                                .rounded(px(6.0))
                                                .bg(glass_card)
                                                .cursor_pointer()
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(|this, _, _, cx| {
                                                        this.ai_panel.clear();
                                                        cx.notify();
                                                    }),
                                                )
                                                .child("Clear"),
                                        ),
                                ),
                        )
                    }),
            )
            // Clean Professional Status Bar (§4 — diagnostics moved to Settings!)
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
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .id("zoom-out-btn")
                                    .px(px(6.0))
                                    .rounded(px(4.0))
                                    .bg(glass_card)
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            this.run_command("view.zoom-out", cx);
                                            cx.notify();
                                        }),
                                    )
                                    .child("−"),
                            )
                            .child(format!("{}%", self.window_state.status_bar.zoom_percent))
                            .child(
                                div()
                                    .id("zoom-in-btn")
                                    .px(px(6.0))
                                    .rounded(px(4.0))
                                    .bg(glass_card)
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            this.run_command("view.zoom-in", cx);
                                            cx.notify();
                                        }),
                                    )
                                    .child("+"),
                            ),
                    ),
            )
    }
}

fn main() {
    let launch_instant = Instant::now();
    // Stage 1: Minimal process initialization — ZERO heavy document engines, fonts, or AI!
    let bootstrap = GearAppBootstrap::bootstrap_minimal();

    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    if raw_args.iter().any(|a| a == "--headless-smoke") {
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
            let _ = ws.request_close_document(id);
        }
        return;
    }

    let cli_paths: Vec<PathBuf> = raw_args.into_iter().map(PathBuf::from).collect();

    // Stage 2: Launch actual native GPUI desktop event loop & window.
    gpui_kit::application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1320.0), px(840.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..WindowOptions::default()
        };
        let _ = cx.open_window(options, move |_window, cx| {
            cx.new(|cx| GearAppShellView::new(launch_instant, bootstrap, cli_paths, cx))
        });
        cx.activate(true);
    });
}
