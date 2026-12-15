// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc. and masanork (contributed under the ibisOffice CLA, https://github.com/ibisjp/ibis-office/issues/235)
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! [`FormatEditor`] implementation for `Kind::Pdf`.

use std::sync::{Arc, Mutex};

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::scroll::{ScrollableElement as _, ScrollbarAxis};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, AppContext as _, Bounds, ClipboardItem, Focusable as _, Context, Entity, InteractiveElement as _, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Point,
    SharedString, Size, StatefulInteractiveElement as _, Styled, Subscription, Window, canvas,
    div, ease_in_out, fill, hsla, point, px, rgb, size,
};
use ibis_doc_model::Presentation;
use ibis_office_shell::chrome::MenuId;
use ibis_office_shell::commands::KindMask;
use ibis_office_shell::editor::{SlideEditor, WorkspaceContent};
use ibis_office_shell::format::{
    FormatEditor, FormatInfo, OfficeApp, ShapeRules, impl_format_state,
};
use ibis_office_shell::menu_context::{ContextMenu, ContextState, ContextTone};

use crate::PdfViewerState;

/// PDF document format driver.
pub struct PdfDocument;

/// Monotonic unique document identity for `PdfNativeTextureCache` (NEVER uses `file_size`!).
static NEXT_PDF_NATIVE_DOC_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Shared bounded PDF render worker pool (GearBoost 4.0 §22 — replaces unbounded `std::thread::spawn`).
#[cfg(not(target_family = "wasm"))]
fn pdf_native_render_scheduler() -> &'static gear_core::GearScheduler {
    static SCHED: std::sync::OnceLock<gear_core::GearScheduler> = std::sync::OnceLock::new();
    SCHED.get_or_init(|| {
        let workers = std::thread::available_parallelism()
            .map(|n| (n.get() / 2).clamp(2, 4))
            .unwrap_or(2);
        gear_core::GearScheduler::new(workers)
    })
}

/// Per-window PDF viewer & interactive editing state held in `SlideEditor::format`.
pub struct State {
    pub viewer: Arc<Mutex<PdfViewerState>>,
    /// Interactive page classifier, floating stamp layers, text edits & Undo/Redo history.
    pub session: Arc<Mutex<crate::engine::PdfEditSession>>,
    /// Where the pages were drawn last (for the pointer), and the drag in progress.
    pub ui: Arc<Mutex<Ui>>,
    /// The search bar's field, page jump field, and inline editable text block field.
    pub find_input: Entity<InputState>,
    pub page_input: Entity<InputState>,
    pub text_edit_input: Entity<InputState>,
    pub find_open: bool,
    pub page_open: bool,
    pub text_edit_open: bool,
    /// Explicit open error if the PDF could not be parsed, so we never silently render a blank white page.
    pub open_error: Option<String>,
    /// Unique per-session document identity (prevents texture collisions across same-size PDFs).
    pub native_doc_id: u64,
    /// Revision-aware, byte-budgeted GPU texture cache for GearPDF 3.3 native canvas painting (§2 & §5).
    pub native_tex_cache: Arc<Mutex<crate::native_canvas::PdfNativeTextureCache>>,
    /// Deduplication set `(page_index, revision)` for background native display-list builds.
    pub native_inflight: Arc<Mutex<std::collections::HashSet<(usize, u64)>>>,
    /// Per-document cancellation token cancelled on `Drop` so closed PDFs never publish stale renders (§22).
    pub native_render_cancel: gear_core::CancellationToken,
    /// Event-driven worker completion channel (zero `on_next_frame` polling!).
    pub worker_tx: futures::channel::mpsc::UnboundedSender<PdfWorkerEvent>,
    _subscriptions: Vec<Subscription>,
}

/// Notifications pushed from background PDF render / edit-analysis workers to the UI thread.
#[derive(Clone, Debug)]
pub enum PdfWorkerEvent {
    PageBitmapReady,
    EditLayerReady { doc_id: u64, page: usize },
    EditLayerError { page: usize, message: String },
}

/// Deferred click intent captured when the user clicks a PDF page while its edit layer is `Loading`.
///
/// Resumes automatically on `EditLayerReady` for `EditText` (no second click needed!), and only
/// executes destructive/drag intents (`EraseText` / `MoveImage`) if the mouse is still held down
/// with matching `(document_id, revision, tool)`. Cleared on tool switch, `Esc`, or tab switch.
#[derive(Clone, Copy, Debug)]
pub struct PendingEditIntent {
    pub interaction_id: u64,
    pub document_id: u64,
    pub revision: u64,
    pub page: usize,
    pub tool: crate::engine::PdfEditTool,
    pub x_pt: f32,
    pub y_pt: f32,
    pub additive: bool,
    pub click_count: usize,
    pub mouse_still_down: bool,
}

static NEXT_PDF_INTERACTION_ID: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(1);

fn record_pending_edit_intent(
    editor: &SlideEditor,
    page: usize,
    tool: crate::engine::PdfEditTool,
    x_pt: f32,
    y_pt: f32,
    additive: bool,
    click_count: usize,
) {
    let Some(state) = editor.format_state::<State>() else { return };
    let (doc_id, rev) = {
        let sess = lock_recover(&state.session, "pdf session");
        (sess.document_id, sess.revision)
    };
    let mut ui = lock_recover(&state.ui, "pdf ui");
    ui.pending_intent = Some(PendingEditIntent {
        interaction_id: NEXT_PDF_INTERACTION_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        document_id: doc_id,
        revision: rev,
        page,
        tool,
        x_pt,
        y_pt,
        additive,
        click_count,
        mouse_still_down: true,
    });
}

/// Shared hit-test & inline text editor / erase handler on a page whose edit layer is `Ready`.
fn execute_text_edit_on_ready_page(
    editor: &mut SlideEditor,
    page: usize,
    x: f32,
    y: f32,
    active_tool: crate::engine::PdfEditTool,
    window: &mut Window,
    cx: &mut Context<SlideEditor>,
) -> bool {
    use crate::engine::PdfEditTool;
    let lookup = {
        let Some(state) = editor.format_state::<State>() else { return false };
        let sess = lock_recover(&state.session, "pdf session");
        let page_kind = sess.pages.get(&page).map(|p| p.kind);
        if let Some(kind) = page_kind
            && !kind.is_native_editable()
        {
            Err(kind.label_vi())
        } else {
            let found = sess.hit_test_text_block(page, x, y).or_else(|| {
                // Nearest line fallback within 14pt vertically & 24pt horizontally.
                sess.pages.get(&page).and_then(|p| {
                    p.text_blocks
                        .iter()
                        .filter(|b| !b.deleted)
                        .filter_map(|b| {
                            let r = b.bounds_pt;
                            let (x0, x1) = (r.x0.min(r.x1), r.x0.max(r.x1));
                            let (y0, y1) = (r.y0.min(r.y1), r.y0.max(r.y1));
                            let dx = if x < x0 { x0 - x } else if x > x1 { x - x1 } else { 0.0 };
                            let dy = if y < y0 { y0 - y } else if y > y1 { y - y1 } else { 0.0 };
                            (dx <= 24.0 && dy <= 14.0).then_some((b.id, dx + dy * 2.0))
                        })
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|(id, _)| id)
                })
            });
            let result = found.and_then(|bid| {
                sess.pages
                    .get(&page)
                    .and_then(|p| p.text_blocks.iter().find(|b| b.id == bid))
                    .map(|b| (b.id, b.edited_text.clone()))
            });
            Ok(result)
        }
    };

    match lookup {
        Err(kind_label) => {
            editor.set_status(
                format!("{kind_label}: không có lớp văn bản gốc để sửa trực tiếp. Dùng 'Thêm chữ' để chèn mới.").into(),
                cx,
            );
            true
        }
        Ok(Some((block_id, text))) => {
            if active_tool == PdfEditTool::EraseText {
                let deleted = editor
                    .format_state::<State>()
                    .is_some_and(|s| lock_recover(&s.session, "pdf session").delete_text_block(page, block_id));
                if deleted {
                    sync_live_pdf_from_session(editor, cx);
                }
                return true;
            }
            let Some(state) = editor.format_state_mut::<State>() else { return false };
            lock_recover(&state.session, "pdf session").selected_text_block = Some((page, block_id));
            state.text_edit_open = true;
            lock_recover(&state.ui, "pdf ui").dragging = false;
            let input = state.text_edit_input.clone();
            input.update(cx, |field, cx| {
                field.set_value(text, window, cx);
                field.focus(window, cx);
                field.select_all(window, cx);
            });
            cx.notify();
            true
        }
        Ok(None) => false,
    }
}

/// Resumes a validated [`PendingEditIntent`] once the async edit-layer worker reports `Ready`.
fn resume_pending_edit_intent(
    editor: &mut SlideEditor,
    intent: PendingEditIntent,
    window: &mut Window,
    cx: &mut Context<SlideEditor>,
) {
    use crate::engine::PdfEditTool;
    match intent.tool {
        PdfEditTool::EditText | PdfEditTool::EraseText => {
            if !execute_text_edit_on_ready_page(
                editor,
                intent.page,
                intent.x_pt,
                intent.y_pt,
                intent.tool,
                window,
                cx,
            ) {
                editor.set_status(format!("Trang {} đã sẵn sàng chỉnh sửa", intent.page + 1).into(), cx);
            }
        }
        PdfEditTool::Select if intent.click_count >= 2 => {
            let _ = execute_text_edit_on_ready_page(
                editor,
                intent.page,
                intent.x_pt,
                intent.y_pt,
                PdfEditTool::EditText,
                window,
                cx,
            );
        }
        PdfEditTool::MoveImage => {
            let hit_obj = {
                let Some(state) = editor.format_state::<State>() else { return };
                let mut sess = lock_recover(&state.session, "pdf session");
                let found = sess.hit_test_stamp(intent.page, intent.x_pt, intent.y_pt).and_then(|sid| {
                    sess.pages
                        .get(&intent.page)
                        .and_then(|p| p.stamps.iter().find(|s| s.id == sid))
                        .map(|s| (s.id, s.offset_x_pt, s.offset_y_pt, s.kind.clone(), s.label.clone()))
                });
                if let Some((stamp_id, ox, oy, kind, label)) = found {
                    sess.select_object(intent.page, stamp_id, intent.additive);
                    if !intent.additive && kind.is_removable_image() {
                        sess.push_undo_snapshot();
                    }
                    Some((stamp_id, ox, oy, kind, label))
                } else {
                    None
                }
            };
            if let Some((stamp_id, ox, oy, kind, label)) = hit_obj {
                if kind.is_signature_field() {
                    editor.set_status(
                        format!("{label}: chữ ký số có giá trị xác thực — không thể xóa như dấu thông thường.").into(),
                        cx,
                    );
                } else {
                    if !intent.additive && kind.is_removable_image() && intent.mouse_still_down {
                        if let Some(state) = editor.format_state::<State>() {
                            let mut ui = lock_recover(&state.ui, "pdf ui");
                            ui.stamp_drag = Some((intent.page, stamp_id, intent.x_pt, intent.y_pt, ox, oy));
                            ui.dragging = false;
                        }
                    }
                    editor.set_status(format!("Đã chọn: {label} ({})", kind.label_vi()).into(), cx);
                }
            } else {
                editor.set_status(format!("Trang {} đã sẵn sàng chọn đối tượng", intent.page + 1).into(), cx);
            }
        }
        _ => {}
    }
}

/// Poison-safe mutex lock helper: logs lock poisoning and recovers instead of crashing the app.
fn lock_recover<'a, T>(mutex: &'a Mutex<T>, name: &str) -> std::sync::MutexGuard<'a, T> {
    mutex.lock().unwrap_or_else(|e| {
        log::error!("PDF mutex poisoned ({name}); recovering state cleanly");
        e.into_inner()
    })
}

/// Unified command for switching PDF tools (`Select` / `EditText` / `AddText` / `EraseText` / `MoveImage`).
///
/// Updates tool state & UI focus immediately (NEVER parses PDF on the UI thread), cancels any
/// stale `pending_intent`, and pre-warms the currently visible page's edit layer asynchronously
/// on a `P1ActiveDocument` worker when switching to `EditText` / `EraseText` / `MoveImage`.
pub(crate) fn set_active_pdf_tool(
    editor: &mut SlideEditor,
    tool: crate::engine::PdfEditTool,
    cx: &mut Context<SlideEditor>,
) {
    if let Some(state) = editor.format_state::<State>() {
        // Consistent lock order: session -> ui (never reverse).
        {
            let mut sess = lock_recover(&state.session, "pdf session");
            sess.active_tool = tool;
        }
        {
            let mut ui = lock_recover(&state.ui, "pdf ui");
            ui.stamp_drag = None;
            ui.dragging = false;
            ui.pending_intent = None;
        }
    }
    if matches!(
        tool,
        crate::engine::PdfEditTool::EditText
            | crate::engine::PdfEditTool::EraseText
            | crate::engine::PdfEditTool::MoveImage
    ) {
        if let Some(active_page) = page_at_top(editor) {
            let _ = ensure_page_edit_layer_async(editor, active_page, false, cx);
        }
    }
    cx.notify();
}

/// Non-blocking on-demand edit-layer preparation for a single clicked/active PDF page.
///
/// Reuses the already-open `ViewerSource::Pdf(container)` + `PageInfo` on a panic-safe
/// `GearScheduler` `P1ActiveDocument` worker — ZERO full-PDF byte copy, ZERO UI thread freeze!
fn ensure_page_edit_layer_async(
    editor: &mut SlideEditor,
    page: usize,
    show_status: bool,
    cx: &mut Context<SlideEditor>,
) -> crate::engine::PageAnalysisState {
    let Some(state) = editor.format_state::<State>() else {
        return crate::engine::PageAnalysisState::Idle;
    };
    // Lock order: viewer -> session
    let (source_handle, page_info, viewer_doc_id, viewer_rev) = {
        let vg = lock_recover(&state.viewer, "pdf viewer");
        let Some(info) = vg.pages.get(page).cloned() else {
            return crate::engine::PageAnalysisState::Error(format!("Trang {} không hợp lệ", page + 1));
        };
        (vg.source_handle(), info, vg.document_id, vg.revision)
    };
    let begin_token = {
        let mut sess = lock_recover(&state.session, "pdf session");
        match sess.page_analysis_state(page) {
            crate::engine::PageAnalysisState::Ready => return crate::engine::PageAnalysisState::Ready,
            st @ crate::engine::PageAnalysisState::Loading { .. } => return st,
            crate::engine::PageAnalysisState::Idle | crate::engine::PageAnalysisState::Error(_) => {
                sess.begin_page_analysis(page)
            }
        }
    };
    let Some((doc_id, rev, req_id)) = begin_token else {
        return crate::engine::PageAnalysisState::Idle;
    };

    let viewer_bg = Arc::clone(&state.viewer);
    let session_bg = Arc::clone(&state.session);
    let cancel_tok = state.native_render_cancel.clone();
    let cancel_check = cancel_tok.clone();
    let tx_bg = state.worker_tx.clone();
    let dedup_key = format!("pdf-edit-layer:{doc_id}:{rev}:{req_id}:{page}");

    pdf_native_render_scheduler().submit(
        gear_core::TaskPriority::P1ActiveDocument,
        Some(dedup_key),
        cancel_tok,
        None,
        move || {
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if cancel_check.is_cancelled() {
                    return Ok(None);
                }
                let scene = crate::PdfViewerState::interpret_scene_from_source(
                    &source_handle,
                    page,
                    Some(page_info.clone()),
                )?;
                if cancel_check.is_cancelled() {
                    return Ok(None);
                }
                let stream_info = crate::PdfViewerState::extract_stream_info_from_source(
                    &source_handle,
                    &page_info,
                )
                .unwrap_or_else(|err| {
                    log::warn!("PDF stream metadata extraction failed on page {page}: {err}");
                    Default::default()
                });
                if cancel_check.is_cancelled() {
                    return Ok(None);
                }
                let layer = crate::engine::PdfEditSession::build_page_edit_layer(
                    page,
                    &scene,
                    &stream_info,
                );
                Ok::<Option<(Arc<ibis_pdf::PageScene>, crate::engine::PageEditLayer)>, ibis_pdf::Error>(
                    Some((scene, layer)),
                )
            }));
            match outcome {
                Ok(Ok(Some((scene, layer)))) => {
                    // Lock order: viewer -> session
                    {
                        let mut vg = lock_recover(&viewer_bg, "pdf viewer");
                        vg.insert_cached_scene_checked(viewer_doc_id, viewer_rev, page, scene);
                    }
                    let committed = {
                        let mut sg = lock_recover(&session_bg, "pdf session");
                        sg.commit_page_analysis(doc_id, rev, req_id, layer)
                    };
                    if committed {
                        let _ = tx_bg.unbounded_send(PdfWorkerEvent::EditLayerReady { doc_id, page });
                    }
                }
                Ok(Ok(None)) => {
                    // Cancelled cleanly: clear Loading so page can retry if needed.
                    let mut sg = lock_recover(&session_bg, "pdf session");
                    sg.clear_loading_if_matching(doc_id, req_id, page);
                }
                Ok(Err(err)) => {
                    log::error!("PDF edit-layer worker error on page {page}: {err}");
                    let mut sg = lock_recover(&session_bg, "pdf session");
                    sg.fail_page_analysis(doc_id, req_id, page, err.to_string());
                    let _ = tx_bg.unbounded_send(PdfWorkerEvent::EditLayerError {
                        page,
                        message: err.to_string(),
                    });
                }
                Err(_) => {
                    log::error!("PDF edit-layer worker panicked on page {page}; recovered cleanly");
                    let mut sg = lock_recover(&session_bg, "pdf session");
                    sg.fail_page_analysis(
                        doc_id,
                        req_id,
                        page,
                        "Lỗi nội bộ khi phân tích trang PDF".to_string(),
                    );
                    let _ = tx_bg.unbounded_send(PdfWorkerEvent::EditLayerError {
                        page,
                        message: "Lỗi nội bộ khi phân tích trang PDF".to_string(),
                    });
                }
            }
        },
    );

    if show_status {
        editor.set_status(format!("Đang chuẩn bị trang {}…", page + 1).into(), cx);
    }
    crate::engine::PageAnalysisState::Loading {
        revision: rev,
        request_id: req_id,
    }
}

impl Drop for State {
    fn drop(&mut self) {
        self.native_render_cancel.cancel();
    }
}

/// What the drawing of the pages tells the pointer: the canvas's place in the window (its left, top and width),
/// active text selection drag, and active independent FloatingStamp drag.
#[derive(Default)]
pub struct Ui {
    pub canvas: Option<(f32, f32, f32)>,
    pub dragging: bool,
    /// `(page, stamp_id, press_x_pt, press_y_pt, init_offset_x_pt, init_offset_y_pt)`
    pub stamp_drag: Option<(usize, usize, f32, f32, f32, f32)>,
    /// Active GearAI PDF Intelligence citation highlight: `(page_0based, [x0, y0, x1, y1] in PDF pt)`.
    pub citation_highlight: Option<(usize, [f32; 4])>,
    /// Deferred click intent while an edit layer is asynchronously analyzing on a worker.
    pub pending_intent: Option<PendingEditIntent>,
}

/// A PDF is only looked at: no touch gesture changes anything of the state the viewer keeps (the scroll is the workspace's).
impl ibis_office_shell::format::GestureView for State {
    type Snapshot = ();

    fn gesture_snapshot(&self) {
        let State {
            viewer: _,
            session: _,
            ui: _,
            find_input: _,
            page_input: _,
            text_edit_input: _,
            find_open: _,
            page_open: _,
            text_edit_open: _,
            open_error: _,
            native_doc_id: _,
            native_tex_cache: _,
            native_inflight: _,
            native_render_cancel: _,
            worker_tx: _,
            _subscriptions: _,
        } = self;
    }

    fn gesture_restore(&mut self, _: ()) {}
}

impl_format_state!(State, ibis_formats::Kind::Pdf);

const PAGE_GAP_PX: f32 = 24.0;
const PAGE_PAD_PX: f32 = 32.0;

fn viewer_of(editor: &SlideEditor) -> Option<Arc<Mutex<PdfViewerState>>> {
    editor.format_state::<State>().map(|s| s.viewer.clone())
}

/// Pixels per point of the pages at the screen's zoom.
fn page_scale(editor: &SlideEditor) -> f32 {
    editor.zoom.unwrap_or(1.0).max(0.1) * (96.0 / 72.0)
}

/// The top of each page in the content of the workspace (from the top of the content) and its height, in pixels.
fn page_tops(viewer: &PdfViewerState, scale: f32) -> Vec<(f32, f32)> {
    let mut y = PAGE_PAD_PX;
    viewer
        .pages
        .iter()
        .map(|p| {
            let (_, rh) = p.render_dimensions();
            let h = rh * scale;
            let top = y;
            y += h + PAGE_GAP_PX;
            (top, h)
        })
        .collect()
}

/// The page a point of the window is over (the nearest, above the first or below the last), and the point in page points.
fn pdf_point(editor: &SlideEditor, at: Point<Pixels>) -> Option<(usize, f32, f32)> {
    let state = editor.format_state::<State>()?;
    let (left, top, width) = state.ui.lock().expect("pdf ui lock").canvas?;
    let scale = page_scale(editor);
    let guard = state.viewer.lock().expect("pdf viewer lock");
    let tops = page_tops(&guard, scale);
    let (y, x) = (f32::from(at.y), f32::from(at.x));
    let page = tops.iter().position(|(t, h)| y < top + t + h + PAGE_GAP_PX / 2.0).unwrap_or(tops.len().checked_sub(1)?);
    let (rw, _) = guard.pages[page].render_dimensions();
    let pw = rw * scale;
    let page_left = left + ((width - pw) * 0.5).max(PAGE_PAD_PX);
    Some((page, (x - page_left) / scale, (y - top - tops[page].0) / scale))
}

/// The page at the top of what is shown (the one the status bar says).
fn page_at_top(editor: &SlideEditor) -> Option<usize> {
    let viewer = viewer_of(editor)?;
    let guard = viewer.lock().expect("pdf viewer lock");
    let tops = page_tops(&guard, page_scale(editor));
    let seen = -f32::from(editor.workspace_scroll.offset().y) + PAGE_GAP_PX;
    tops.iter().position(|(t, h)| seen < t + h + PAGE_GAP_PX / 2.0).or(tops.len().checked_sub(1))
}

/// Scroll smoothly so that `page` (and the point `y_pt` down from its top) is at the top of the view.
fn scroll_to(editor: &mut SlideEditor, page: usize, y_pt: f32, cx: &mut Context<SlideEditor>) {
    let Some(viewer) = viewer_of(editor) else { return };
    let scale = page_scale(editor);
    let top = {
        let guard = viewer.lock().expect("pdf viewer lock");
        let tops = page_tops(&guard, scale);
        let Some((t, _)) = tops.get(page) else { return };
        t + y_pt * scale
    };
    let offset = editor.workspace_scroll.offset();
    editor.smooth_scroll_to_offset(point(offset.x, px(-(top - PAGE_PAD_PX).max(0.0))), cx);
}

/// Show page `page` (0-based) at the top, and make it the page of the screen.
fn go_to_page(editor: &mut SlideEditor, page: usize, cx: &mut Context<SlideEditor>) {
    let last = editor.presentation().slides.len().saturating_sub(1);
    let page = page.min(last);
    scroll_to(editor, page, 0.0, cx);
    editor.current_slide = editor.presentation().slides[page].id;
    cx.notify();
}

/// The next (or previous) place the search found, shown.
fn find_step(editor: &mut SlideEditor, forward: bool, cx: &mut Context<SlideEditor>) {
    let Some(viewer) = viewer_of(editor) else { return };
    let target = {
        let mut guard = viewer.lock().expect("pdf viewer lock");
        let Some(i) = guard.step_find(forward) else { return };
        let m = guard.find_matches[i];
        let y = guard.char_rect(m.page, m.start).map_or(0.0, |r| r.y0.min(r.y1));
        (m.page, y)
    };
    // A little above the place, so that the line before it shows too.
    scroll_to(editor, target.0, (target.1 - 40.0).max(0.0), cx);
    cx.notify();
}

fn open_find(editor: &mut SlideEditor, window: &mut Window, cx: &mut Context<SlideEditor>) {
    // The text picked goes into the field, as in the other screens' ⌘F.
    let picked = viewer_of(editor).map(|v| v.lock().expect("pdf viewer lock").selected_text()).filter(|t| !t.is_empty() && !t.contains('\n'));
    let Some(state) = editor.format_state_mut::<State>() else { return };
    state.find_open = true;
    state.page_open = false;
    let input = state.find_input.clone();
    input.update(cx, |field, cx| {
        if let Some(text) = picked {
            field.set_value(text, window, cx);
        }
        field.focus(window, cx);
        field.select_all(window, cx);
    });
    cx.notify();
}

fn open_go_to(editor: &mut SlideEditor, window: &mut Window, cx: &mut Context<SlideEditor>) {
    let page = page_at_top(editor).map_or(1, |p| p + 1);
    let Some(state) = editor.format_state_mut::<State>() else { return };
    state.page_open = true;
    state.find_open = false;
    let input = state.page_input.clone();
    input.update(cx, |field, cx| {
        field.set_value(page.to_string(), window, cx);
        field.focus(window, cx);
        field.select_all(window, cx);
    });
    cx.notify();
}

fn copy_selection(editor: &mut SlideEditor, cx: &mut Context<SlideEditor>) {
    let Some(viewer) = viewer_of(editor) else { return };
    let text = viewer.lock().expect("pdf viewer lock").selected_text();
    if !text.is_empty() {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }
}

fn select_all(editor: &mut SlideEditor, cx: &mut Context<SlideEditor>) {
    if let Some(viewer) = viewer_of(editor) {
        viewer.lock().expect("pdf viewer lock").select_all();
    }
    cx.notify();
}

/// The place of the character `index` of `page`, in the window (the middle of its box), for the scenarios that press the pointer on text.
pub fn char_position(editor: &SlideEditor, page: usize, index: usize) -> Option<(f32, f32)> {
    let state = editor.format_state::<State>()?;
    let (left, top, width) = state.ui.lock().expect("pdf ui lock").canvas?;
    let scale = page_scale(editor);
    let mut guard = state.viewer.lock().expect("pdf viewer lock");
    let tops = page_tops(&guard, scale);
    let r = guard.char_rect(page, index)?;
    let (rw, _) = guard.pages[page].render_dimensions();
    let pw = rw * scale;
    let page_left = left + ((width - pw) * 0.5).max(PAGE_PAD_PX);
    Some((page_left + (r.x0 + r.x1) * 0.5 * scale, top + tops[page].0 + (r.y0 + r.y1) * 0.5 * scale))
}

/// The text picked (for the scenarios that press the pointer on text).
pub fn selected_text(editor: &SlideEditor) -> String {
    viewer_of(editor).map(|v| v.lock().expect("pdf viewer lock").selected_text()).unwrap_or_default()
}

/// What the search shows: the number of places found and the one shown (0-based), when the bar is open.
pub fn find_status(editor: &SlideEditor) -> Option<(usize, Option<usize>)> {
    let state = editor.format_state::<State>()?;
    if !state.find_open {
        return None;
    }
    let guard = state.viewer.lock().expect("pdf viewer lock");
    Some((guard.find_matches.len(), guard.find_current))
}

fn outer_contexts(_state: &ContextState) -> Vec<ContextMenu> {
    Vec::new()
}

const fn empty_menus() -> &'static [ibis_office_shell::sidebars::SidebarDef] {
    &[]
}

impl FormatEditor for PdfDocument {
    const INFO: &'static FormatInfo = &FormatInfo {
        order: 3,
        extension: "pdf",
        new_file_name: || "Document.pdf".into(),
        untitled_key: "_shell.document-1-docx",
        office: OfficeApp {
            name: "PDF",
            setting_key: "office_path.pdf",
            #[cfg(target_os = "macos")]
            bundle: "Preview.app",
            #[cfg(target_os = "windows")]
            exe: "msedge.exe",
            #[cfg(target_os = "macos")]
            open_key: "window.open-pdf-in-preview",
            #[cfg(target_os = "windows")]
            open_key: "window.open-pdf-in-edge",
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            logo_svg: b"<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16'/>",
        },
        new_command: "file.new.document",
        // Dedicated PDF Studio menu bar (zero Word-only placeholders).
        command_menus: &[MenuId::File, MenuId::Edit, MenuId::View, MenuId::Tools, MenuId::Window, MenuId::Help],
        icon: "picture_as_pdf",
        color: 0xd83650,
        context_tones: [
            ContextTone {
                fg: 0xb6243d,
                bg: 0xd83650,
                bg_alpha: 0.12,
            },
            ContextTone {
                fg: 0xfb5b75,
                bg: 0xfb5b75,
                bg_alpha: 0.18,
            },
        ],
        menus: &ibis_office_shell::menu_layout::PDF_MENUS,
        fold_order: &[],
        sidebars: empty_menus(),
        mask: KindMask::PDF,
        several_windows: None,
        shapes: ShapeRules {
            in_shell: false,
            several: false,
            try_first: false,
            cmyk: false,
            break_is_typed: false,
        },
        outer_contexts,
        font_substitutes: false,
        drawing_canvas: false,
        new_badge_color: 0xc93b32,
        search_history_key: "menu-search.history.pdf",
        px_per_inch_at_100: 96.0,
        #[cfg(not(target_family = "wasm"))]
        save_formats: &[("PDF (*.pdf)", "pdf")],
    };

    const PAGE_NOUN: &'static str = "docx.mod.page";
    const FIT_TOOLTIP: &'static str = "docx.mod.zoom-page-width";
    const SHAPES: bool = false;

    fn new_state(
        presentation: &Presentation,
        window: &mut Window,
        cx: &mut Context<SlideEditor>,
    ) -> Box<dyn ibis_office_shell::format::FormatState> {
        let (viewer, open_error) = match presentation.pdf_bytes.as_ref().filter(|bytes| !bytes.is_empty()) {
            Some(bytes) => match PdfViewerState::open(bytes.clone()) {
                Ok(v) => (v, None),
                Err(err) => {
                    eprintln!("GearOffice PDF viewer failed to open bytes: {err}");
                    (PdfViewerState::empty(), Some(err.to_string()))
                }
            },
            None => (PdfViewerState::empty(), None),
        };
        let find_input = cx.new(|cx| InputState::new(window, cx).placeholder(ibis_office_shell::i18n::text("_shell.find-what")));
        let page_input = cx.new(|cx| InputState::new(window, cx).placeholder(ibis_office_shell::i18n::text("shell.pdf.page-number")));
        let text_edit_input = cx.new(|cx| InputState::new(window, cx).placeholder("Edit PDF text block (Enter to apply)…"));
        let subscriptions = vec![
            cx.subscribe_in(&find_input, window, |editor: &mut SlideEditor, input, event: &InputEvent, window, cx| match event {
                // The text typed is looked for at once, on all the pages.
                InputEvent::Change => {
                    let query = input.read(cx).value().to_string();
                    if let Some(viewer) = viewer_of(editor) {
                        let mut guard = viewer.lock().expect("pdf viewer lock");
                        if guard.find_query != query {
                            guard.find_query = query.clone();
                            guard.run_find(&query);
                        }
                    }
                    cx.notify();
                }
                // Enter is the next place, Shift+Enter the previous one; the field keeps the keys.
                InputEvent::PressEnter { shift, .. } => {
                    find_step(editor, !*shift, cx);
                    input.update(cx, |field, cx| field.focus(window, cx));
                }
                _ => {}
            }),
            cx.subscribe_in(&page_input, window, |editor: &mut SlideEditor, input, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let typed = input.read(cx).value().to_string();
                    if let Ok(number) = typed.trim().parse::<usize>() {
                        go_to_page(editor, number.saturating_sub(1), cx);
                        if let Some(state) = editor.format_state_mut::<State>() {
                            state.page_open = false;
                        }
                        window.focus(&editor.focus_handle, cx);
                    }
                    cx.notify();
                }
            }),
            cx.subscribe_in(&text_edit_input, window, |editor: &mut SlideEditor, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    apply_text_edit(editor, window, cx);
                }
            }),
        ];
        let mut session = crate::engine::PdfEditSession::new();
        session.protection = viewer.protection_status();
        Box::new(State {
            viewer: Arc::new(Mutex::new(viewer)),
            session: Arc::new(Mutex::new(session)),
            ui: Arc::new(Mutex::new(Ui::default())),
            find_input,
            page_input,
            text_edit_input,
            find_open: false,
            page_open: false,
            text_edit_open: false,
            open_error,
            native_doc_id: NEXT_PDF_NATIVE_DOC_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            native_tex_cache: Arc::new(Mutex::new(crate::native_canvas::PdfNativeTextureCache::default())),
            native_inflight: Arc::new(Mutex::new(std::collections::HashSet::new())),
            native_render_cancel: gear_core::CancellationToken::new(),
            worker_tx: {
                use futures::StreamExt as _;
                let (tx, mut rx) = futures::channel::mpsc::unbounded::<PdfWorkerEvent>();
                cx.spawn_in(window, async move |this, cx| {
                    while let Some(ev) = rx.next().await {
                        let _ = this.update_in(cx, |editor, window, cx| {
                            match ev {
                                PdfWorkerEvent::PageBitmapReady => {}
                                PdfWorkerEvent::EditLayerReady { doc_id, page } => {
                                    // Resume any valid PendingEditIntent on this page (no second click needed!).
                                    let intent_opt = editor.format_state::<State>().and_then(|s| {
                                        let (cur_doc, cur_rev, cur_tool) = {
                                            let sess = lock_recover(&s.session, "pdf session");
                                            (sess.document_id, sess.revision, sess.active_tool)
                                        };
                                        let mut ui = lock_recover(&s.ui, "pdf ui");
                                        let matches = ui.pending_intent.is_some_and(|i| {
                                            i.document_id == doc_id
                                                && cur_doc == doc_id
                                                && i.page == page
                                                && i.tool == cur_tool
                                        });
                                        if matches {
                                            let intent = ui.pending_intent.take().unwrap();
                                            // Destructive/drag intents only execute if mouse is still down & revision matches!
                                            let safe = match intent.tool {
                                                crate::engine::PdfEditTool::EraseText
                                                | crate::engine::PdfEditTool::MoveImage => {
                                                    intent.mouse_still_down && intent.revision == cur_rev
                                                }
                                                _ => true,
                                            };
                                            safe.then_some(intent)
                                        } else {
                                            None
                                        }
                                    });
                                    if let Some(intent) = intent_opt {
                                        resume_pending_edit_intent(editor, intent, window, cx);
                                    } else {
                                        editor.set_status(format!("Trang {} đã sẵn sàng chỉnh sửa", page + 1).into(), cx);
                                    }
                                }
                                PdfWorkerEvent::EditLayerError { page, message } => {
                                    if let Some(s) = editor.format_state::<State>() {
                                        let mut ui = lock_recover(&s.ui, "pdf ui");
                                        if ui.pending_intent.is_some_and(|i| i.page == page) {
                                            ui.pending_intent = None;
                                        }
                                    }
                                    editor.set_status(
                                        format!("Không thể phân tích trang {}: {message}", page + 1).into(),
                                        cx,
                                    );
                                }
                            }
                            cx.notify();
                        });
                    }
                })
                .detach();
                tx
            },
            _subscriptions: subscriptions,
        })
    }

    /// Reopen password-protected PDF bytes once `SlideEditor::protection_password` has been attached.
    fn file_opened(editor: &mut SlideEditor) {
        #[cfg(not(target_family = "wasm"))]
        let password = editor.protection_password.clone();
        #[cfg(target_family = "wasm")]
        let password: Option<String> = None;
        let Some(pw) = password.as_deref() else { return };
        let Some(bytes) = editor.presentation().pdf_bytes.clone().filter(|b| !b.is_empty()) else { return };
        if let Some(state) = editor.format_state_mut::<State>() {
            match PdfViewerState::open_with_password(bytes, Some(pw)) {
                Ok(opened) => {
                    let protection = opened.protection_status();
                    *state.viewer.lock().expect("pdf viewer lock") = opened;
                    state.session.lock().expect("pdf session lock").protection = protection;
                    state.open_error = None;
                }
                Err(err) => {
                    eprintln!("GearOffice PDF viewer failed to open encrypted PDF with password: {err}");
                    state.open_error = Some(err.to_string());
                }
            }
        }
    }

    /// Saves the PDF including all native content-stream edits (text edits/additions/deletions,
    /// image moves/deletions/insertions, stamp annotation deletions, vector shapes).
    /// Respects digital signatures and encryption permissions:
    /// - `copy == false` (Save over original) uses [`PdfSavePolicy::Strict`] and refuses to
    ///   silently strip signatures or bypass `/Encrypt /P` locks.
    /// - `copy == true` (Save Copy / Save As to a different path) allows explicitly saving an
    ///   unsigned copy while keeping the original signed file untouched.
    #[cfg(not(target_family = "wasm"))]
    fn bytes_for_path(
        editor: &SlideEditor,
        _path: &std::path::Path,
        _source: &ibis_formats::Source,
        copy: bool,
    ) -> Option<Result<ibis_office_shell::format::FileBytes, String>> {
        let policy = if copy {
            crate::stream_edit::PdfSavePolicy::SaveUnsignedCopy
        } else {
            crate::stream_edit::PdfSavePolicy::Strict
        };
        let res = edited_pdf_bytes_with_policy(editor, policy)?;
        Some(res.map(|applied| {
            let note = applied.diagnostics.summary_vi().map(|s| Some(SharedString::from(s)));
            ibis_office_shell::format::FileBytes {
                bytes: applied.bytes,
                protect: false,
                note,
            }
        }))
    }

    fn own_edit_open(editor: &SlideEditor) -> bool {
        editor
            .format_state::<State>()
            .is_some_and(|s| s.text_edit_open)
    }

    /// Reports both open inline text edits and unsaved PDF session mutations relative to the
    /// last saved checkpoint so `SlideEditor::is_dirty()` tracks Save/Undo/Redo accurately (§2).
    fn has_pending_edit(editor: &SlideEditor) -> bool {
        editor.format_state::<State>().is_some_and(|s| {
            s.text_edit_open || s.session.lock().expect("pdf session lock").is_dirty_since_save()
        })
    }

    /// Commits any active inline PDF text edit right before Save / Save As / Export / Print (§4).
    fn enter_pending_edit(editor: &mut SlideEditor, cx: &mut Context<SlideEditor>) {
        commit_open_text_edit_for_save(editor, cx);
    }

    /// Updates saved checkpoint after atomic Save (§2) while PRESERVING Undo/Redo history!
    /// Only resets base bytes when converting a signed PDF to an unsigned copy (`was_signed -> !is_signed`).
    /// Explicitly distinguishes disk save success from viewer reload failure without dropping `Result`.
    #[cfg(not(target_family = "wasm"))]
    fn after_save_bytes(
        editor: &mut SlideEditor,
        _path: &std::path::Path,
        bytes: &[u8],
    ) -> Result<(), String> {
        let was_signed = editor
            .format_state::<State>()
            .is_some_and(|s| s.session.lock().expect("pdf session lock").protection.is_signed);
        let reload_res = {
            let Some(state) = editor.format_state::<State>() else {
                return Ok(());
            };
            let mut viewer = state.viewer.lock().expect("pdf viewer lock");
            viewer
                .reload_pdf_bytes_dirty_pages(bytes.to_vec(), None)
                .map(|()| viewer.protection_status())
        };
        match reload_res {
            Ok(new_protection) => {
                if was_signed && !new_protection.is_signed {
                    // Transitioned from signed original -> unsigned copy: rebind base bytes cleanly.
                    editor.rebind_pdf_bytes(bytes.to_vec());
                    if let Some(state) = editor.format_state_mut::<State>() {
                        state.open_error = None;
                        state
                            .session
                            .lock()
                            .expect("pdf session lock")
                            .rebind_after_save(new_protection);
                    }
                } else if let Some(state) = editor.format_state_mut::<State>() {
                    // Normal PDF save: keep original base bytes so Undo/Redo works seamlessly after Save!
                    state.open_error = None;
                    state
                        .session
                        .lock()
                        .expect("pdf session lock")
                        .mark_saved_preserving_history(new_protection);
                }
                Ok(())
            }
            Err(err) => {
                // Disk save SUCCEEDED — still advance saved checkpoint so already-saved edits are
                // not reported dirty, while surfacing the viewer reload error clearly!
                if let Some(state) = editor.format_state_mut::<State>() {
                    let mut sess = state.session.lock().expect("pdf session lock");
                    let existing_protection = sess.protection.clone();
                    sess.mark_saved_preserving_history(existing_protection);
                    drop(sess);
                    let msg = format!(
                        "Đã lưu tệp PDF lên đĩa thành công, nhưng tải lại khung xem thất bại: {err}"
                    );
                    state.open_error = Some(msg.clone());
                    return Err(msg);
                }
                Ok(())
            }
        }
    }

    /// Prompts the user to save a separate unsigned copy when pressing `Ctrl+S` on a signed or
    /// modification-locked PDF, preserving the original signed document on disk.
    fn signed_save_copy_prompt(editor: &SlideEditor) -> Option<(String, String)> {
        let state = editor.format_state::<State>()?;
        let sess = state.session.lock().expect("pdf session lock");
        if !sess.has_modifications() || !sess.protection.requires_save_copy_for_edit() {
            return None;
        }
        if sess.protection.is_signed || sess.protection.doc_mdp_level.is_some() {
            let signers = if sess.protection.signer_names.is_empty() {
                format!("{} chữ ký số", sess.protection.signature_count.max(1))
            } else {
                format!(
                    "{} chữ ký số ({})",
                    sess.protection.signature_count.max(1),
                    sess.protection.signer_names.join(", ")
                )
            };
            Some((
                "Lưu bản sao PDF không chữ ký".to_string(),
                format!(
                    "Tài liệu PDF gốc có {signers} nên không thể ghi đè trực tiếp.\n\n\
                     Nhấn OK để mở hộp thoại Lưu bản sao riêng (tệp gốc đã ký số được giữ nguyên).\n\
                     Lưu ý: bản sao đã chỉnh sửa sẽ KHÔNG còn giá trị xác thực của chữ ký số gốc."
                ),
            ))
        } else {
            Some((
                "Lưu bản sao PDF".to_string(),
                "Tài liệu PDF gốc bị khóa quyền chỉnh sửa (/Encrypt /P) nên không thể ghi đè trực tiếp.\n\n\
                 Nhấn OK để lưu thành bản sao riêng và giữ nguyên tệp gốc."
                    .to_string(),
            ))
        }
    }

    fn pdf_intelligence_status(editor: &SlideEditor) -> Option<(usize, usize, usize, String)> {
        let state = editor.format_state::<State>()?;
        let pdf_bytes = editor.presentation().pdf_bytes.as_deref()?;
        let mut guard = state.viewer.lock().expect("pdf viewer lock");
        let idx = crate::intelligence::build_or_get_index(&mut guard, pdf_bytes);
        let status = if idx.scanned_pages > 0 {
            format!(
                "{} trang ({} trang văn bản, {} trang ảnh scan — chưa OCR)",
                idx.total_pages, idx.text_pages, idx.scanned_pages
            )
        } else {
            format!("{} trang văn bản đã lập chỉ mục", idx.total_pages)
        };
        Some((idx.total_pages, idx.text_pages, idx.scanned_pages, status))
    }

    fn pdf_intelligence_query(
        editor: &SlideEditor,
        query: &str,
        mode: &str,
        scope: &str,
        province: &str,
        commune: &str,
        aliases: &str,
        former_names: &str,
    ) -> Result<ibis_office_shell::format::PdfIntelligenceAnswer, String> {
        let state = editor
            .format_state::<State>()
            .ok_or_else(|| "Không tìm thấy trạng thái trình đọc PDF.".to_string())?;
        let pdf_bytes = editor
            .presentation()
            .pdf_bytes
            .as_deref()
            .ok_or_else(|| "Tài liệu PDF chưa có dữ liệu nguồn.".to_string())?;
        let current_page_0based = page_at_top(editor).unwrap_or(0);
        let mut guard = state.viewer.lock().expect("pdf viewer lock");
        let selected_text = {
            let s = guard.selected_text();
            if s.trim().is_empty() { None } else { Some(s) }
        };
        let index = crate::intelligence::build_or_get_index(&mut guard, pdf_bytes);

        let mut profile = crate::intelligence::AdminJurisdictionProfile::new(
            province.trim(),
            commune.trim(),
        );
        profile.aliases = crate::intelligence::AdminJurisdictionProfile::parse_csv(aliases);
        profile.former_names = crate::intelligence::AdminJurisdictionProfile::parse_csv(former_names);

        let query_scope = crate::intelligence::PdfQueryScope::from_key(scope, current_page_0based + 1);
        let query_mode = crate::intelligence::PdfQueryMode::from_key(mode);

        let result = crate::intelligence::query_pdf_intelligence(
            &index,
            query,
            query_mode,
            query_scope,
            selected_text.as_deref(),
            &profile,
        );
        Ok(ibis_office_shell::format::PdfIntelligenceAnswer {
            markdown: result.markdown,
            citations: result
                .citations
                .into_iter()
                .map(|c| ibis_office_shell::format::PdfCitationLink {
                    page_1based: c.page_1based,
                    section_hint: None,
                    excerpt: c.excerpt,
                    bbox: c.bbox,
                })
                .collect(),
            export_table_tsv: result.export_table_tsv,
            grounded_rag_context: result.grounded_rag_context,
            total_pages: index.total_pages,
            text_pages: index.text_pages,
            scanned_pages: index.scanned_pages,
            direct_hit_count: result.direct_hit_count,
            general_hit_count: result.general_hit_count,
            ambiguous_hit_count: result.ambiguous_hit_count,
        })
    }

    fn pdf_jump_to_citation(
        editor: &mut SlideEditor,
        page_1based: usize,
        bbox: Option<[f32; 4]>,
        cx: &mut Context<SlideEditor>,
    ) {
        let page_0based = page_1based.saturating_sub(1);
        let last = editor.presentation().slides.len().saturating_sub(1);
        let page = page_0based.min(last);
        if let Some(state) = editor.format_state::<State>() {
            let mut ui = state.ui.lock().expect("pdf ui lock");
            ui.citation_highlight = bbox.map(|b| (page, b));
        }
        let y_pt = bbox.map(|b| (b[1] - 48.0).max(0.0)).unwrap_or(0.0);
        scroll_to(editor, page, y_pt, cx);
        if let Some(slide) = editor.presentation().slides.get(page) {
            editor.current_slide = slide.id;
        }
        cx.notify();
    }

    fn pdf_clear_intelligence_cache(editor: &mut SlideEditor, cx: &mut Context<SlideEditor>) {
        crate::intelligence::clear_index_cache();
        if let Some(state) = editor.format_state::<State>() {
            state.ui.lock().expect("pdf ui lock").citation_highlight = None;
        }
        cx.notify();
    }
    /// document or draw its pages again (save, protect, the pictures of the pages: a PDF has the pages of its file only).
    fn menus(_editor: &SlideEditor, menus: &mut ibis_office_shell::chrome::Menus) {
        fn grey(entries: &mut [ibis_office_shell::chrome::MenuEntry]) {
            use ibis_office_shell::chrome::MenuEntry;
            for entry in entries {
                match entry {
                    MenuEntry::Item(item) if item.id.starts_with("docx.") || matches!(item.id, "file.protect" | "file.export.png" | "file.export.gif" | "file.export.svg") => item.disabled = true,
                    MenuEntry::Submenu(sub) => grey(&mut sub.items),
                    _ => {}
                }
            }
        }
        for (_, entries) in &mut menus.menus {
            grey(entries);
        }
        // What a PDF can do: edit text/stamps (undo/redo), pick/copy/search text, go to a page.
        let has_text = _editor.format_state::<State>().is_some_and(|s| s.viewer.lock().expect("pdf viewer lock").has_text());
        let selected = _editor.format_state::<State>().is_some_and(|s| s.viewer.lock().expect("pdf viewer lock").selection.is_some());
        let (can_undo, can_redo) = _editor
            .format_state::<State>()
            .map(|s| {
                let sess = s.session.lock().expect("pdf session lock");
                (sess.can_undo(), sess.can_redo())
            })
            .unwrap_or((false, false));
        menus.connect("edit.undo", |this, _, cx| perform_pdf_undo(this, cx));
        menus.connect("edit.redo", |this, _, cx| perform_pdf_redo(this, cx));
        menus.connect("edit.copy", |this, _, cx| copy_selection(this, cx));
        menus.connect("edit.select-all", |this, _, cx| select_all(this, cx));
        menus.connect("edit.find-replace", |this, window, cx| open_find(this, window, cx));
        // ジャンプ… (the number of a page) is not in the document's Edit menu: it is put after 検索.
        {
            use ibis_office_shell::chrome::{MenuEntry, MenuId, MenuItem};
            let entries = menus.items_mut(MenuId::Edit);
            if !entries.iter().any(|e| matches!(e, MenuEntry::Item(i) if i.id == "edit.go-to")) {
                let at = entries.iter().position(|e| matches!(e, MenuEntry::Item(i) if i.id == "edit.find-replace")).map_or(entries.len(), |i| i + 1);
                entries.insert(at, MenuItem::tr("edit.go-to").icon("arrow_forward").on(|this, window, cx| open_go_to(this, window, cx)).into());
            }
        }
        // Explicit PDF edit tool & object deletion menu actions synced to the single authoritative PdfEditSession.
        let (active_tool, sel_stamps, sel_images, _sel_sigs) = _editor
            .format_state::<State>()
            .map(|s| {
                let sess = s.session.lock().expect("pdf session lock");
                let (st, im, sg) = sess.selected_object_counts();
                (sess.active_tool, st, im, sg)
            })
            .unwrap_or((crate::engine::PdfEditTool::Select, 0, 0, 0));
        {
            use crate::engine::PdfEditTool;
            use ibis_office_shell::chrome::{MenuEntry, MenuId, MenuItem};
            let entries = menus.items_mut(MenuId::Edit);
            if !entries.iter().any(|e| matches!(e, MenuEntry::Item(i) if i.id == "pdf.tool.select")) {
                entries.push(MenuEntry::Separator);
                for (id, label, icon_name, tool) in [
                    ("pdf.tool.select", "Công cụ Chọn", "near_me", PdfEditTool::Select),
                    ("pdf.tool.edit-text", "Sửa chữ PDF", "edit_note", PdfEditTool::EditText),
                    ("pdf.tool.add-text", "Thêm chữ mới", "text_fields", PdfEditTool::AddText),
                    ("pdf.tool.erase-text", "Xóa chữ PDF", "ink_eraser", PdfEditTool::EraseText),
                    ("pdf.tool.move-obj", "Chọn & di chuyển đối tượng", "open_with", PdfEditTool::MoveImage),
                ] {
                    entries.push(
                        MenuItem::new(id, label)
                            .icon(icon_name)
                            .checked(active_tool == tool)
                            .on(move |this, _, cx| {
                                set_active_pdf_tool(this, tool, cx);
                            })
                            .into(),
                    );
                }
            }
            if !entries.iter().any(|e| matches!(e, MenuEntry::Item(i) if i.id == "pdf.delete-selected-stamps")) {
                entries.push(MenuEntry::Separator);
                entries.push(
                    MenuItem::new("pdf.delete-selected-stamps", "Xóa dấu được chọn")
                        .icon("approval")
                        .on(|this, _, cx| {
                            delete_selected_objects_with_filter(
                                this,
                                crate::engine::PdfObjectDeletionFilter::StampsOnly,
                                cx,
                            );
                        })
                        .into(),
                );
                entries.push(
                    MenuItem::new("pdf.delete-selected-images", "Xóa hình ảnh được chọn")
                        .icon("hide_image")
                        .on(|this, _, cx| {
                            delete_selected_objects_with_filter(
                                this,
                                crate::engine::PdfObjectDeletionFilter::ImagesOnly,
                                cx,
                            );
                        })
                        .into(),
                );
                entries.push(
                    MenuItem::new("pdf.delete-selected-both", "Xóa cả hai đối tượng đã chọn")
                        .icon("delete_sweep")
                        .on(|this, _, cx| {
                            delete_selected_objects_with_filter(
                                this,
                                crate::engine::PdfObjectDeletionFilter::StampsAndImages,
                                cx,
                            );
                        })
                        .into(),
                );
            }
        }
        if let Some(item) = menus.find_mut("pdf.delete-selected-stamps") {
            item.disabled = sel_stamps == 0;
        }
        if let Some(item) = menus.find_mut("pdf.delete-selected-images") {
            item.disabled = sel_images == 0;
        }
        if let Some(item) = menus.find_mut("pdf.delete-selected-both") {
            item.disabled = sel_stamps == 0 && sel_images == 0;
        }
        // Add VGCA & VNPT-CA digital signature items to the Tools menu.
        {
            use ibis_office_shell::chrome::{MenuEntry, MenuId, MenuItem};
            let tools = menus.items_mut(MenuId::Tools);
            if !tools.iter().any(|e| matches!(e, MenuEntry::Item(i) if i.id == "pdf.sign.vgca-approved")) {
                tools.push(MenuEntry::Separator);
                tools.push(
                    MenuItem::new("pdf.sign.vgca-approved", "Ký số VGCA (Ký phê duyệt)…")
                        .icon("verified_user")
                        .on(|this, _, cx| start_pdf_sign(this, crate::sign::SignProvider::VgcaApproved, cx))
                        .into(),
                );
                tools.push(
                    MenuItem::new("pdf.sign.vgca-issued", "Ký số VGCA (Ký ban hành)…")
                        .icon("workspace_premium")
                        .on(|this, _, cx| start_pdf_sign(this, crate::sign::SignProvider::VgcaIssued, cx))
                        .into(),
                );
                tools.push(
                    MenuItem::new("pdf.sign.vnpt-ca", "Ký số VNPT-CA…")
                        .icon("draw")
                        .on(|this, _, cx| start_pdf_sign(this, crate::sign::SignProvider::VnptCa, cx))
                        .into(),
                );
            }
        }
        if let Some(item) = menus.find_mut("edit.undo") {
            item.disabled = !can_undo;
        }
        if let Some(item) = menus.find_mut("edit.redo") {
            item.disabled = !can_redo;
        }
        if let Some(item) = menus.find_mut("edit.copy") {
            item.disabled = !selected;
        }
        // Select all and Find need text somewhere in the file (a scanned document of pictures has none); Go to a page needs only pages.
        let has_pages = _editor.format_state::<State>().is_some_and(|s| !s.viewer.lock().expect("pdf viewer lock").pages.is_empty());
        for (id, enabled) in [("edit.select-all", has_text), ("edit.find-replace", has_text), ("edit.go-to", has_pages)] {
            if let Some(item) = menus.find_mut(id) {
                item.disabled = !enabled;
            }
        }
    }

    fn menu_items(_editor: &SlideEditor, part: ibis_office_shell::chrome::MenuPart) -> Vec<ibis_office_shell::chrome::MenuEntry> {
        use ibis_office_shell::chrome::{MenuItem, MenuPart};
        if part == MenuPart::FileExport {
            return vec![
                MenuItem::new("file.export.docx", "Word (.docx)")
                    .icon("description")
                    .on(|this, _, cx| convert_open_docx(this, cx))
                    .into(),
                MenuItem::new("file.export.xlsx", "Excel (.xlsx)")
                    .icon("table_chart")
                    .on(|this, _, cx| convert_open_xlsx(this, cx))
                    .into(),
            ];
        }
        Vec::new()
    }

    /// Dedicated PDF Studio floating toolbar (left groups):
    /// FILE (Open, Save, Save As, Print, Export) | EDIT TOOLS (Select, Edit Text, Add Text, Erase Text, Object) | HISTORY (Undo, Redo).
    /// Zero disabled Word placeholders — every button invokes an actual native PDF handler.
    fn toolbar_left(editor: &SlideEditor) -> Vec<ibis_office_shell::chrome::ToolItem> {
        use crate::engine::PdfEditTool;
        use ibis_office_shell::chrome::{MenuItem, ToolButton, ToolItem};

        let (active_tool, can_undo, can_redo) = editor
            .format_state::<State>()
            .map(|s| {
                let sess = s.session.lock().expect("pdf session lock");
                (sess.active_tool, sess.can_undo(), sess.can_redo())
            })
            .unwrap_or((PdfEditTool::Select, false, false));

        let set_tool = |tool: PdfEditTool| {
            move |this: &mut SlideEditor, _window: &mut Window, cx: &mut Context<SlideEditor>| {
                set_active_pdf_tool(this, tool, cx);
            }
        };

        let export_menu = vec![
            MenuItem::new("file.export.docx", "Xuất sang Word (.docx)")
                .icon("description")
                .on(|this, _, cx| convert_open_docx(this, cx))
                .into(),
            MenuItem::new("file.export.xlsx", "Xuất sang Excel (.xlsx)")
                .icon("table_chart")
                .on(|this, _, cx| convert_open_xlsx(this, cx))
                .into(),
        ];

        vec![
            // FILE group
            ToolButton::new("pdf.open", "folder_open", "Mở tệp PDF (Ctrl+O)")
                .click(|this, window, cx| this.open_file(&ibis_office_shell::actions::Open, window, cx))
                .into(),
            ToolButton::new("pdf.save", "save", "Lưu PDF (Ctrl+S)")
                .disabled(editor.loading || editor.is_read_only())
                .click(|this, window, cx| this.save(&ibis_office_shell::actions::Save, window, cx))
                .into(),
            ToolButton::new("pdf.save-as", "save_as", "Lưu bản sao (Ctrl+Shift+S)")
                .disabled(editor.loading)
                .click(|this, window, cx| this.save_as(&ibis_office_shell::actions::SaveAs, window, cx))
                .into(),
            ToolButton::new("pdf.print", "print", "In tài liệu (Ctrl+P)")
                .click(|this, window, cx| this.print(window, cx))
                .into(),
            ToolButton::new("pdf.export", "ios_share", "Chuyển đổi & xuất PDF")
                .menu(export_menu)
                .into(),
            ToolItem::Separator,
            // EDIT TOOLS group (single authoritative PdfEditTool state)
            ToolButton::new("pdf.tool.select", "near_me", "Chọn văn bản & đối tượng")
                .on(active_tool == PdfEditTool::Select)
                .click(set_tool(PdfEditTool::Select))
                .into(),
            ToolButton::new("pdf.tool.edit-text", "edit_note", "Sửa chữ trực tiếp trên PDF")
                .on(active_tool == PdfEditTool::EditText)
                .click(set_tool(PdfEditTool::EditText))
                .into(),
            ToolButton::new("pdf.tool.add-text", "text_fields", "Thêm đoạn chữ mới")
                .on(active_tool == PdfEditTool::AddText)
                .click(set_tool(PdfEditTool::AddText))
                .into(),
            ToolButton::new("pdf.tool.erase-text", "ink_eraser", "Xóa đoạn chữ")
                .on(active_tool == PdfEditTool::EraseText)
                .click(set_tool(PdfEditTool::EraseText))
                .into(),
            ToolButton::new("pdf.tool.move-obj", "open_with", "Chọn / di chuyển / xóa dấu & ảnh")
                .on(active_tool == PdfEditTool::MoveImage)
                .click(set_tool(PdfEditTool::MoveImage))
                .into(),
            ToolItem::Separator,
            // HISTORY group
            ToolButton::new("pdf.undo", "undo", "Hoàn tác (Ctrl+Z)")
                .disabled(!can_undo)
                .click(|this, _, cx| perform_pdf_undo(this, cx))
                .into(),
            ToolButton::new("pdf.redo", "redo", "Làm lại (Ctrl+Y)")
                .disabled(!can_redo)
                .click(|this, _, cx| perform_pdf_redo(this, cx))
                .into(),
        ]
    }

    /// Dedicated PDF Studio floating toolbar (right groups):
    /// SEARCH & NAVIGATE (Find, Go to Page) | VIEW & ZOOM (Zoom Out, Zoom In, Fit Page) | SIGN (VGCA / VNPT-CA).
    fn toolbar_right(editor: &SlideEditor) -> Vec<ibis_office_shell::chrome::ToolItem> {
        use ibis_office_shell::chrome::{MenuItem, ToolButton, ToolItem};

        let (has_text, has_pages) = editor
            .format_state::<State>()
            .map(|s| {
                let mut v = s.viewer.lock().expect("pdf viewer lock");
                (v.has_text(), !v.pages.is_empty())
            })
            .unwrap_or((false, false));

        let sign_menu = vec![
            MenuItem::new("pdf.sign.vgca-approved", "Ký số VGCA (Ký phê duyệt)…")
                .icon("verified_user")
                .on(|this, _, cx| start_pdf_sign(this, crate::sign::SignProvider::VgcaApproved, cx))
                .into(),
            MenuItem::new("pdf.sign.vgca-issued", "Ký số VGCA (Ký ban hành)…")
                .icon("workspace_premium")
                .on(|this, _, cx| start_pdf_sign(this, crate::sign::SignProvider::VgcaIssued, cx))
                .into(),
            MenuItem::new("pdf.sign.vnpt-ca", "Ký số VNPT-CA…")
                .icon("draw")
                .on(|this, _, cx| start_pdf_sign(this, crate::sign::SignProvider::VnptCa, cx))
                .into(),
        ];

        vec![
            // SEARCH & PAGE NAVIGATION
            ToolButton::new("find-search", "search", "Tìm kiếm trong PDF (Ctrl+F)")
                .disabled(!has_text)
                .click(|this, window, cx| open_find(this, window, cx))
                .into(),
            ToolButton::new("pdf.go-to", "find_in_page", "Đi tới trang…")
                .disabled(!has_pages)
                .click(|this, window, cx| open_go_to(this, window, cx))
                .into(),
            ToolItem::Separator,
            // ZOOM & FIT CONTROLS
            ToolButton::new("pdf.zoom-out", "zoom_out", "Thu nhỏ")
                .click(|this, window, cx| this.step_zoom(false, window, cx))
                .into(),
            ToolButton::new("pdf.zoom-in", "zoom_in", "Phóng to")
                .click(|this, window, cx| this.step_zoom(true, window, cx))
                .into(),
            ToolButton::new("pdf.zoom-fit", "fit_screen", "Vừa khung trang")
                .on(editor.zoom.is_none())
                .click(|this, window, cx| this.set_zoom(None, window, cx))
                .into(),
            ToolItem::Separator,
            // DIGITAL SIGNATURE
            ToolButton::new("pdf.sign", "verified_user", "Ký số PDF (VGCA / VNPT-CA)")
                .menu(sign_menu)
                .into(),
        ]
    }

    /// The keys the menus name as their shortcuts do what the menu item does (⌘C, ⌘A, ⌘F, ⌘Z...);
    /// when a text field (`find`, `page`, or inline `text_edit`) is focused, normal typing goes to it.
    fn format_key(editor: &mut SlideEditor, keystroke: &gpui_kit::Keystroke, window: &mut Window, cx: &mut Context<SlideEditor>) -> bool {
        let (in_field, text_edit_open) = editor
            .format_state::<State>()
            .map(|s| {
                (
                    s.find_input.read(cx).focus_handle(cx).is_focused(window)
                        || s.page_input.read(cx).focus_handle(cx).is_focused(window)
                        || s.text_edit_input.read(cx).focus_handle(cx).is_focused(window),
                    s.text_edit_open,
                )
            })
            .unwrap_or((false, false));
        if keystroke.key == "escape" {
            if let Some(state) = editor.format_state::<State>() {
                lock_recover(&state.ui, "pdf ui").pending_intent = None;
            }
        }
        if text_edit_open && keystroke.key == "escape" {
            if let Some(state) = editor.format_state_mut::<State>() {
                state.text_edit_open = false;
                state.session.lock().expect("pdf session lock").selected_text_block = None;
            }
            window.focus(&editor.focus_handle, cx);
            cx.notify();
            return true;
        }
        let m = &keystroke.modifiers;
        // P0 Fix (§1): Handle Ctrl+S (Save) and Ctrl+Shift+S (Save As) BEFORE `if in_field`
        // so saving works whether the PDF canvas OR inline text editor has focus!
        // Respects Vietnamese IME (never uses Ctrl+S), commits pending inline text via `enter_pending_edit`,
        // and preserves signature protection / signed-PDF copy confirmation dialogs.
        if (m.control || m.platform) && !m.alt && keystroke.key.eq_ignore_ascii_case("s") {
            if m.shift {
                editor.save_as(&ibis_office_shell::actions::SaveAs, window, cx);
            } else {
                editor.save(&ibis_office_shell::actions::Save, window, cx);
            }
            return true;
        }
        if in_field && !((m.control || m.platform) && keystroke.key.eq_ignore_ascii_case("f")) {
            return false;
        }
        // Explicit PDF keyboard Undo / Redo (Ctrl+Z, Ctrl+Y, Ctrl+Shift+Z) routed through the
        // exact same unified command as Menu & Toolbar Undo/Redo (§2)!
        if !in_field && (m.control || m.platform) && !m.alt {
            if !m.shift && keystroke.key.eq_ignore_ascii_case("z") {
                perform_pdf_undo(editor, cx);
                return true;
            }
            if (!m.shift && keystroke.key.eq_ignore_ascii_case("y"))
                || (m.shift && keystroke.key.eq_ignore_ascii_case("z"))
            {
                perform_pdf_redo(editor, cx);
                return true;
            }
        }
        // Ctrl+P / Cmd+P always opens Print directly with the edited PDF bytes.
        if !in_field && (m.control || m.platform) && !m.alt && !m.shift && keystroke.key == "p" {
            editor.print(window, cx);
            return true;
        }
        let no_mods = !(m.platform || m.control || m.alt || m.shift);
        if !in_field && no_mods {
            if matches!(keystroke.key.as_str(), "backspace" | "delete") {
                if delete_active_selection_or_stamp(editor, cx) {
                    return true;
                }
            }
            if keystroke.key == "enter" && begin_edit_from_selection(editor, window, cx) {
                return true;
            }
            // PageDown and PageUp: the next and the previous page.
            if matches!(keystroke.key.as_str(), "pagedown" | "pageup") {
                return Self::step_page(editor, keystroke.key == "pagedown", window, cx);
            }
        }
        editor.run_menu_shortcut(keystroke, window, cx)
    }

    /// The page of the screen follows what is shown (the status bar says it).
    fn before_render(editor: &mut SlideEditor, _window: &mut Window, _cx: &mut Context<SlideEditor>) {
        if let Some(page) = page_at_top(editor)
            && let Some(slide) = editor.presentation().slides.get(page)
            && slide.id != editor.current_slide
        {
            editor.current_slide = slide.id;
        }
    }

    /// A page chosen elsewhere (the page's number, the next page) is shown at the top.
    fn show_page(editor: &mut SlideEditor, slide: ibis_doc_model::SlideId, _window: &mut Window, cx: &mut Context<SlideEditor>) -> bool {
        match editor.presentation().slide_index(slide) {
            Some(index) => {
                go_to_page(editor, index, cx);
                true
            }
            None => false,
        }
    }

    /// PageDown / PageUp: the next / the previous page.
    fn step_page(editor: &mut SlideEditor, forward: bool, _window: &mut Window, cx: &mut Context<SlideEditor>) -> bool {
        let Some(page) = page_at_top(editor) else { return false };
        go_to_page(editor, if forward { page + 1 } else { page.saturating_sub(1) }, cx);
        true
    }

    fn initial_zoom(_: &SlideEditor) -> Option<f32> {
        Some(1.35)
    }

    fn workspace_content(editor: &SlideEditor, workspace: Size<Pixels>) -> WorkspaceContent {
        let zoom = editor.zoom.unwrap_or(1.0).max(0.1);
        let scale = zoom * (96.0 / 72.0);
        let Some(state) = editor.format_state::<State>() else {
            return WorkspaceContent {
                size: workspace,
                slide_origin: point(px(0.0), px(0.0)),
                scale: 1.0,
            };
        };
        let guard = state.viewer.lock().expect("pdf viewer lock");
        let mut max_w = 0.0f32;
        let mut total_h = PAGE_PAD_PX;
        for page in &guard.pages {
            let (rw, rh) = page.render_dimensions();
            max_w = max_w.max(rw * scale);
            total_h += rh * scale + PAGE_GAP_PX;
        }
        total_h += PAGE_PAD_PX;
        let content_w = (max_w + PAGE_PAD_PX * 2.0).max(f32::from(workspace.width));
        let content_h = total_h.max(f32::from(workspace.height));
        let origin_x = ((content_w - max_w) * 0.5).max(PAGE_PAD_PX);
        WorkspaceContent {
            size: size(px(content_w), px(content_h)),
            slide_origin: point(px(origin_x), px(PAGE_PAD_PX)),
            scale,
        }
    }

    /// The bar that says the file is signed (a viewer changes nothing, so its words differ from the document's: no "editing removes them").
    fn infobar_kind(editor: &SlideEditor) -> Option<ibis_office_shell::infobar::InfoBarKind> {
        let state = editor.format_state::<State>()?;
        let guard = state.viewer.lock().expect("pdf viewer lock");
        guard.signature_status_text().map(|_| ibis_office_shell::infobar::InfoBarKind::DigitalSignature)
    }

    fn infobar_spec(kind: ibis_office_shell::infobar::InfoBarKind) -> Option<ibis_office_shell::infobar::InfoBarSpec> {
        match kind {
            ibis_office_shell::infobar::InfoBarKind::DigitalSignature => Some(("infobar-signature", "infobar-btn-signature-inspect", "shell.infobar.signature.title", "shell.infobar.signature.message-viewer", "shell.infobar.signature.inspect")),
            _ => None,
        }
    }

    fn signature_report(editor: &SlideEditor) -> Option<String> {
        let state = editor.format_state::<State>()?;
        let guard = state.viewer.lock().expect("pdf viewer lock");
        guard.signature_report_text()
    }

    fn status_items(editor: &SlideEditor) -> Vec<SharedString> {
        let Some(state) = editor.format_state::<State>() else {
            return Vec::new();
        };
        let guard = state.viewer.lock().expect("pdf viewer lock");
        if guard.is_xdw() {
            return vec![ibis_office_shell::i18n::text("xdw.preview")];
        }
        guard
            .signature_status_text()
            .map(SharedString::from)
            .into_iter()
            .collect()
    }

    /// DocuWorks files are shown only: they are not written back (the page scenes are read from the original bytes).
    #[cfg(not(target_family = "wasm"))]
    fn save_refused(editor: &SlideEditor) -> Option<String> {
        #[cfg(feature = "legacy-xdw")]
        {
            editor.presentation().pdf_bytes.as_deref().filter(|bytes| ibis_xdw::is_xdw(bytes)).map(|_| ibis_office_shell::i18n::text("xdw.read-only").to_string())
        }
        #[cfg(not(feature = "legacy-xdw"))]
        {
            let _ = editor;
            None
        }
    }

    fn render_body(
        editor: &mut SlideEditor,
        _window: &mut Window,
        cx: &mut Context<SlideEditor>,
    ) -> AnyElement {
        let Some(state) = editor.format_state::<State>() else {
            return div().size_full().into_any_element();
        };
        let viewer = state.viewer.clone();
        let session = state.session.clone();
        let ui = state.ui.clone();
        let (find_open, page_open, text_edit_open) = (state.find_open, state.page_open, state.text_edit_open);
        let (find_input, page_input, text_edit_input) = (state.find_input.clone(), state.page_input.clone(), state.text_edit_input.clone());
        let scale = page_scale(editor);
        let workspace = editor
            .workspace_bounds
            .map(|b| b.size)
            .unwrap_or(size(px(1200.0), px(800.0)));
        let content = Self::workspace_content(editor, workspace);
        let find_bar = find_open.then(|| find_bar(editor, &find_input, cx));
        let page_bar = page_open.then(|| page_bar(editor, &page_input, cx));
        let active_style = {
            let sess = session.lock().expect("pdf session lock");
            sess.selected_text_block
                .and_then(|(pg, bid)| {
                    sess.pages
                        .get(&pg)
                        .and_then(|p| p.text_blocks.iter().find(|b| b.id == bid))
                        .map(|b| (
                            b.display_font_label(),
                            b.font_size_pt,
                            b.bold,
                            b.italic,
                            b.text_color,
                            b.align,
                            b.char_space_pt,
                            b.is_new,
                        ))
                })
                .unwrap_or_else(|| (
                    "Không xác định".to_string(),
                    12.0,
                    false,
                    false,
                    [0, 0, 0, 255],
                    crate::engine::PdfTextAlign::Left,
                    0.0,
                    false,
                ))
        };
        let protection_warning = session
            .lock()
            .expect("pdf session lock")
            .protection
            .warning_banner_vi();
        let text_edit_bar = text_edit_open.then(|| {
            pdf_text_edit_bar(
                &text_edit_input,
                &active_style.0,
                active_style.1,
                active_style.2,
                active_style.3,
                active_style.4,
                active_style.5,
                active_style.6,
                active_style.7,
                cx,
            )
        });
        let has_text_sel = !text_edit_open && viewer.lock().expect("pdf viewer lock").selection.is_some();
        let (sel_stamps, sel_images, sel_sigs) = if text_edit_open {
            (0, 0, 0)
        } else {
            session.lock().expect("pdf session lock").selected_object_counts()
        };
        let has_obj_sel = sel_stamps > 0 || sel_images > 0 || sel_sigs > 0;
        let selection_bar = (has_text_sel || has_obj_sel)
            .then(|| pdf_selection_bar(has_text_sel, sel_stamps, sel_images, sel_sigs, cx));
        // PDF edit tools now live directly in the main Floating Liquid Glass Toolbar (`toolbar_left`/`toolbar_right`);
        // no duplicate floating tool pill over the canvas.
        let signed_banner = protection_warning.map(|msg| pdf_protection_banner(msg, true, cx));
        let open_error_banner = state.open_error.clone().map(|err| {
            pdf_protection_banner(format!("Không thể mở tài liệu PDF: {err}"), false, cx)
        });
        let session_paint = session.clone();
        #[cfg(not(target_family = "wasm"))]
        let native_pdf_for_paint = editor.native_pdf_session.clone();
        let native_doc_id_paint = state.native_doc_id;
        let native_tex_cache_paint = state.native_tex_cache.clone();
        let native_inflight_paint = state.native_inflight.clone();
        let native_cancel_paint = state.native_render_cancel.clone();
        let worker_tx_paint = state.worker_tx.clone();
        let ws_editor = cx.entity().downgrade();
        let scroll_dir_y = editor.scroll_direction_y();
        let prev_ws_bounds = editor.workspace_bounds;

        div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .bg(ibis_office_shell::design_system::GearTheme::current().surfaces.canvas_bg)
            // Keep `editor.workspace_bounds` synced so SlideEditor's 120fps spring smooth_scroll & smooth_zoom run identically to Word/Excel.
            .child(
                canvas(
                    |_bounds, _window, _cx| {},
                    move |bounds: Bounds<Pixels>, _, _window, cx| {
                        if prev_ws_bounds != Some(bounds) {
                            let ws_editor = ws_editor.clone();
                            cx.defer(move |cx| {
                                let _ = ws_editor.update(cx, |e, _| {
                                    e.workspace_bounds = Some(bounds);
                                });
                            });
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .child(
                div()
                    .id("pdf-workspace-scroll")
                    .size_full()
                    .overflow_scroll()
                    .no_bounce()
                    .track_scroll(&editor.workspace_scroll)
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .w(content.size.width)
                            .h(content.size.height)
                            .on_scroll_wheel(cx.listener(SlideEditor::on_workspace_scroll))
                            .on_mouse_down(MouseButton::Left, cx.listener(|editor, event: &MouseDownEvent, window, cx| press(editor, event, window, cx)))
                            .on_mouse_move(cx.listener(|editor, event: &MouseMoveEvent, _, cx| drag(editor, event, cx)))
                            .on_mouse_up(MouseButton::Left, cx.listener(|editor, _: &MouseUpEvent, _, cx| release(editor, cx)))
                            .child(
                                canvas(
                                    |_bounds, _window, _cx| {},
                                    move |bounds: Bounds<Pixels>, _, window: &mut Window, cx| {
                                        // Consistent lock order: viewer -> session -> ui
                                        let mut guard = lock_recover(&viewer, "pdf viewer");
                                        let sess = lock_recover(&session_paint, "pdf session");
                                        let (drag_active, citation_hl) = {
                                            let mut ui_guard = lock_recover(&ui, "pdf ui");
                                            ui_guard.canvas = Some((f32::from(bounds.origin.x), f32::from(bounds.origin.y), f32::from(bounds.size.width)));
                                            (ui_guard.stamp_drag.is_some(), ui_guard.citation_highlight)
                                        };
                                        let page_count = guard.pages.len();
                                        let origin_y = f32::from(bounds.origin.y) + PAGE_PAD_PX;
                                        let view_h = f32::from(window.viewport_size().height);
                                        let dpi_scale = window.scale_factor().clamp(1.0, 2.5);
                                        let viewer_doc_id = guard.document_id;
                                        let viewer_rev = guard.revision;
                                        let viewport_gen = guard.sync_viewport_target(scale, dpi_scale);
                                        let now_inst = std::time::Instant::now();

                                        let empty_offsets = std::collections::HashMap::new();
                                        // Cached prefix-sum + binary search (`O(log N)`) — ZERO per-frame Vec allocation!
                                        let (first_idx, last_excl, visible_tops) = {
                                            let rel_tops = guard.ensure_page_tops(scale, PAGE_GAP_PX);
                                            let vis_top = -420.0f32 - origin_y;
                                            let vis_bot = view_h + 420.0f32 - origin_y;
                                            let first = rel_tops[1..]
                                                .partition_point(|&bottom_plus_gap| bottom_plus_gap - PAGE_GAP_PX < vis_top);
                                            let last = rel_tops[..page_count]
                                                .partition_point(|&top| top <= vis_bot)
                                                .min(page_count);
                                            let slice: Vec<f32> = rel_tops[first..last].iter().map(|&t| origin_y + t).collect();
                                            (first, last, slice)
                                        };

                                        let mut bg_queue: Vec<(usize, bool)> = Vec::new();
                                        for (rel_i, idx) in (first_idx..last_excl).enumerate() {
                                            let y = visible_tops[rel_i];
                                            let (pw, ph) = {
                                                let (rw, rh) = guard.pages[idx].render_dimensions();
                                                (rw * scale, rh * scale)
                                            };
                                            let x = f32::from(bounds.origin.x)
                                                + ((f32::from(bounds.size.width) - pw) * 0.5)
                                                    .max(PAGE_PAD_PX);
                                            let page_bounds = Bounds {
                                                origin: point(px(x), px(y)),
                                                size: size(px(pw), px(ph)),
                                            };
                                            // Soft 2-layer macOS-style elevation shadow under each PDF page card.
                                            window.paint_quad(
                                                fill(
                                                    Bounds {
                                                        origin: point(px(x - 2.0), px(y + 4.0)),
                                                        size: size(px(pw + 4.0), px(ph + 4.0)),
                                                    },
                                                    hsla(0.0, 0.0, 0.0, 0.06),
                                                )
                                                .corner_radii(px(6.0)),
                                            );
                                            window.paint_quad(
                                                fill(
                                                    Bounds {
                                                        origin: point(px(x - 0.5), px(y + 1.5)),
                                                        size: size(px(pw + 1.0), px(ph + 1.5)),
                                                    },
                                                    hsla(0.0, 0.0, 0.0, 0.08),
                                                )
                                                .corner_radii(px(3.0)),
                                            );
                                            window.paint_quad(
                                                fill(page_bounds, rgb(0xffffff))
                                                    .border_widths(px(1.0))
                                                    .border_color(hsla(0.0, 0.0, 0.0, 0.12)),
                                            );

                                            // P0: NEVER parse PDF streams or run edit-layer analysis inside UI paint!
                                            // Viewer Render Layer: 1 GPU textured quad per page when not actively dragging stamps.
                                            let mut painted = false;
                                            if drag_active {
                                                let owned_offsets = sess.stamp_offset_map(idx);
                                                painted = guard.paint_cached_page_with_offsets(
                                                    idx,
                                                    point(px(x), px(y)),
                                                    scale,
                                                    &owned_offsets,
                                                    window,
                                                    cx,
                                                );
                                            } else {
                                                #[cfg(not(target_family = "wasm"))]
                                                if std::env::var_os("GEAROFFICE_NATIVE_PDF_CANVAS")
                                                    .is_some_and(|v| v == "1")
                                                    && !sess.has_modifications()
                                                    && let Some(ref rt_arc) = native_pdf_for_paint
                                                    && let Ok(mut rt) = rt_arc.try_lock()
                                                    && rt.session.capabilities().native_render_supported
                                                {
                                                    let rev = rt.session.revision;
                                                    if let Some(dl) = rt.viewer.render_cache.get(idx, rev) {
                                                        let mut tex_cache = lock_recover(&native_tex_cache_paint, "pdf native tex cache");
                                                        if crate::native_canvas::paint_gear_pdf_display_list(
                                                            native_doc_id_paint,
                                                            rev,
                                                            &dl,
                                                            point(px(x), px(y)),
                                                            scale,
                                                            &mut tex_cache,
                                                            window,
                                                        )
                                                        .is_ok()
                                                        {
                                                            painted = true;
                                                        }
                                                    }
                                                }
                                                if !painted {
                                                    match guard.paint_cached_bitmap_fast(
                                                        idx,
                                                        page_bounds,
                                                        scale,
                                                        dpi_scale,
                                                        window,
                                                        cx,
                                                    ) {
                                                        crate::BitmapPaintResult::Exact => {
                                                            painted = true;
                                                        }
                                                        crate::BitmapPaintResult::StaleScaleNeedsRender => {
                                                            // Previous-scale bitmap painted (zero white flash!),
                                                            // queue high-res re-rasterization ONLY if not already Pending/Unsupported/backoff.
                                                            if guard.should_enqueue_page_render(idx, scale, dpi_scale, now_inst) {
                                                                let is_in_viewport = y + ph >= 0.0 && y <= view_h;
                                                                bg_queue.push((idx, is_in_viewport));
                                                            }
                                                            painted = true;
                                                        }
                                                        crate::BitmapPaintResult::Miss => {
                                                            // Exact vector fallback when scene is cached (also handles Unsupported pages with 0 extra tasks!).
                                                            let _ = guard.paint_cached_page_with_offsets(
                                                                idx,
                                                                point(px(x), px(y)),
                                                                scale,
                                                                &empty_offsets,
                                                                window,
                                                                cx,
                                                            );
                                                            if guard.should_enqueue_page_render(idx, scale, dpi_scale, now_inst) {
                                                                let is_in_viewport = y + ph >= 0.0 && y <= view_h;
                                                                bg_queue.push((idx, is_in_viewport));
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                            let _ = painted;

                                            // Editor Interaction Layer (highlights, selection, handles, citations)
                                            paint_marks(&mut guard, idx, x, y, scale, window);
                                            paint_selection_and_handles(&sess, idx, x, y, scale, window);
                                            if let Some((hl_page, [bx0, by0, bx1, by1])) = citation_hl
                                                && hl_page == idx
                                            {
                                                let hx = x + bx0.min(bx1) * scale - 3.0;
                                                let hy = y + by0.min(by1) * scale - 2.0;
                                                let hw = ((bx1 - bx0).abs() * scale).max(28.0) + 6.0;
                                                let hh = ((by1 - by0).abs() * scale).max(14.0) + 4.0;
                                                window.paint_quad(
                                                    fill(
                                                        Bounds {
                                                            origin: point(px(hx), px(hy)),
                                                            size: size(px(hw), px(hh)),
                                                        },
                                                        hsla(0.11, 0.95, 0.54, 0.24),
                                                    )
                                                    .border_widths(px(1.5))
                                                    .border_color(hsla(0.08, 0.92, 0.48, 0.90))
                                                    .corner_radii(px(3.0)),
                                                );
                                            }
                                        }
                                        // Directional prefetch (2 pages ahead in scroll direction) on P3 background priority!
                                        if scroll_dir_y >= 0 {
                                            for ahead in 0..2 {
                                                let p = last_excl + ahead;
                                                if p < page_count && guard.should_enqueue_page_render(p, scale, dpi_scale, now_inst) {
                                                    bg_queue.push((p, false));
                                                }
                                            }
                                        } else {
                                            for back in 1..=2 {
                                                if let Some(p) = first_idx.checked_sub(back)
                                                    && guard.should_enqueue_page_render(p, scale, dpi_scale, now_inst)
                                                {
                                                    bg_queue.push((p, false));
                                                }
                                            }
                                        }
                                        // Dispatch off-thread `PageScene` decode + `tiny-skia` bitmap rasterization via `GearScheduler`.
                                        // Event-driven notification via `worker_tx_paint` (ZERO `on_next_frame` polling!).
                                        if !bg_queue.is_empty() {
                                            let source_handle = guard.source_handle();
                                            let key_tag = (viewer_rev << 32) ^ viewport_gen;
                                            for (p_idx, high_prio) in bg_queue {
                                                let should_spawn = lock_recover(&native_inflight_paint, "pdf inflight")
                                                    .insert((p_idx, key_tag));
                                                if !should_spawn {
                                                    continue;
                                                }
                                                let is_unsupported_scene_only = matches!(
                                                    guard.page_render_status(p_idx),
                                                    Some(crate::PageRenderStatus::Unsupported { revision }) if *revision == viewer_rev
                                                );
                                                guard.mark_page_render_pending(p_idx, viewport_gen);
                                                let src_bg = source_handle.clone();
                                                let viewer_bg = Arc::clone(&viewer);
                                                let inflight_bg = Arc::clone(&native_inflight_paint);
                                                let cancel_tok = native_cancel_paint.clone();
                                                let cancel_check = cancel_tok.clone();
                                                let tx_bg = worker_tx_paint.clone();
                                                let fallback_info = guard.pages.get(p_idx).cloned();
                                                let prio = if high_prio {
                                                    gear_core::TaskPriority::P1ActiveDocument
                                                } else {
                                                    gear_core::TaskPriority::P3Predictive
                                                };
                                                let dedup_key = format!("pdf-bitmap:{native_doc_id_paint}:{p_idx}:{key_tag}");
                                                pdf_native_render_scheduler().submit(
                                                    prio,
                                                    Some(dedup_key),
                                                    cancel_tok,
                                                    None,
                                                    move || {
                                                        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                                            if cancel_check.is_cancelled() {
                                                                return;
                                                            }
                                                            // Abort early before heavy work if viewport generation or document/revision already moved on!
                                                            {
                                                                let vg = lock_recover(&viewer_bg, "pdf viewer");
                                                                if vg.document_id != viewer_doc_id
                                                                    || vg.revision != viewer_rev
                                                                    || (!is_unsupported_scene_only && vg.viewport_generation != viewport_gen)
                                                                {
                                                                    return;
                                                                }
                                                            }
                                                            let scene_res = crate::PdfViewerState::interpret_scene_from_source(
                                                                &src_bg,
                                                                p_idx,
                                                                fallback_info,
                                                            );
                                                            match scene_res {
                                                                Ok(scene) => {
                                                                    if cancel_check.is_cancelled() {
                                                                        return;
                                                                    }
                                                                    let bitmap = if is_unsupported_scene_only {
                                                                        None
                                                                    } else {
                                                                        crate::render::rasterize_page_scene_to_image(
                                                                            &scene,
                                                                            viewer_doc_id,
                                                                            viewport_gen,
                                                                            scale,
                                                                            dpi_scale,
                                                                            viewer_rev,
                                                                        )
                                                                    };
                                                                    if !cancel_check.is_cancelled() {
                                                                        let mut vg = lock_recover(&viewer_bg, "pdf viewer");
                                                                        let scene_was_cached = vg.has_cached_scene(p_idx);
                                                                        let scene_ok = vg.insert_cached_scene_checked(
                                                                            viewer_doc_id,
                                                                            viewer_rev,
                                                                            p_idx,
                                                                            scene,
                                                                        );
                                                                        let mut state_changed = scene_ok && !scene_was_cached;
                                                                        if let Some(bm) = bitmap {
                                                                            if vg.insert_cached_bitmap_checked(
                                                                                viewer_doc_id,
                                                                                viewer_rev,
                                                                                viewport_gen,
                                                                                p_idx,
                                                                                bm,
                                                                            ) {
                                                                                state_changed = true;
                                                                            }
                                                                        } else if !is_unsupported_scene_only {
                                                                            // Rasterizer returned None -> mark Unsupported so paint uses exact vector fallback with 0 future raster loops!
                                                                            if vg.mark_page_render_unsupported(
                                                                                viewer_doc_id,
                                                                                viewer_rev,
                                                                                p_idx,
                                                                            ) {
                                                                                state_changed = true;
                                                                            }
                                                                        }
                                                                        if state_changed {
                                                                            let _ = tx_bg.unbounded_send(PdfWorkerEvent::PageBitmapReady);
                                                                        }
                                                                    }
                                                                }
                                                                Err(err) => {
                                                                    log::warn!("PDF background render failed on page {p_idx}: {err}");
                                                                    let mut vg = lock_recover(&viewer_bg, "pdf viewer");
                                                                    vg.mark_page_render_failed(
                                                                        viewer_doc_id,
                                                                        viewer_rev,
                                                                        p_idx,
                                                                        std::time::Instant::now(),
                                                                    );
                                                                }
                                                            }
                                                        }));
                                                        lock_recover(&inflight_bg, "pdf inflight").remove(&(p_idx, key_tag));
                                                    },
                                                );
                                            }
                                        }
                                    },
                                )
                                .size_full(),
                            ),
                    ),
            )
            .scrollbar(&editor.workspace_scroll, {
                let needs_h = content.size.width > workspace.width + px(2.0);
                if needs_h { ScrollbarAxis::Both } else { ScrollbarAxis::Vertical }
            })
            .children(signed_banner)
            .children(open_error_banner)
            .children(selection_bar)
            .children(text_edit_bar)
            .children(find_bar)
            .children(page_bar)
            .into_any_element()
    }
}

/// The marks over a page: the text picked, the places the search found (the one shown stronger).
fn paint_marks(viewer: &mut PdfViewerState, page: usize, left: f32, top: f32, scale: f32, window: &mut Window) {
    let mark = |viewer: &mut PdfViewerState, from: usize, to: usize, color: gpui_kit::Hsla, window: &mut Window| {
        for i in from..=to {
            if let Some(r) = viewer.char_rect(page, i) {
                let bounds = Bounds { origin: point(px(left + r.x0.min(r.x1) * scale), px(top + r.y0.min(r.y1) * scale)), size: size(px(r.width() * scale), px(r.height() * scale)) };
                window.paint_quad(fill(bounds, color));
            }
        }
    };
    let found: Vec<(usize, crate::FindMatch)> = viewer.find_matches.iter().copied().enumerate().filter(|(_, m)| m.page == page).collect();
    for (k, m) in found {
        let color = if viewer.find_current == Some(k) { hsla(0.07, 1.0, 0.5, 0.55) } else { hsla(0.15, 1.0, 0.5, 0.4) };
        mark(viewer, m.start, m.end.saturating_sub(1), color, window);
    }
    if let Some((first, last)) = viewer.selected_range(page) {
        mark(viewer, first, last, hsla(0.6, 0.9, 0.5, 0.35), window);
    }
}

/// Paints ONLY selection outlines and Liquid Glass resize/drag handles on top of the
/// real re-rendered PDF page — ZERO white-box cover-up overlays!
fn paint_selection_and_handles(
    session: &crate::engine::PdfEditSession,
    page: usize,
    left: f32,
    top: f32,
    scale: f32,
    window: &mut Window,
) {
    let Some(analyzed) = session.pages.get(&page) else { return };

    // 1. Highlight the currently selected EditableTextBlock with a clean PDF accent frame.
    if let Some((sel_page, sel_id)) = session.selected_text_block
        && sel_page == page
        && let Some(block) = analyzed.text_blocks.iter().find(|b| b.id == sel_id && !b.deleted)
    {
        let r = block.bounds_pt;
        let x0 = left + r.x0.min(r.x1) * scale;
        let y0 = top + r.y0.min(r.y1) * scale;
        let w = (r.width() * scale).max(24.0);
        let h = (r.height() * scale).max(12.0);
        window.paint_quad(
            fill(
                Bounds::new(point(px(x0 - 3.0), px(y0 - 2.0)), size(px(w + 6.0), px(h + 4.0))),
                hsla(0.0, 0.84, 0.54, 0.10),
            )
            .border_widths(px(1.5))
            .border_color(hsla(0.0, 0.82, 0.50, 0.85))
            .corner_radii(px(3.0)),
        );
    }

    // 2. Paint Liquid Glass selection boxes around ALL selected objects (single or Shift+Click multi-select),
    //    visually distinguishing Stamp Annotations, Raster Images, and protected Digital Signature Fields.
    let selected_set = session.active_selected_objects();
    for stamp in &analyzed.stamps {
        if stamp.deleted || !selected_set.contains(&(page, stamp.id)) {
            continue;
        }
        let r = stamp.current_bounds();
        let x0 = left + r.x0.min(r.x1) * scale;
        let y0 = top + r.y0.min(r.y1) * scale;
        let w = r.width() * scale;
        let h = r.height() * scale;
        let (fill_col, border_col, show_handles) = if stamp.kind.is_signature_field() {
            (hsla(0.38, 0.72, 0.42, 0.10), hsla(0.38, 0.75, 0.36, 0.90), false)
        } else if stamp.kind.is_stamp_annotation() {
            (hsla(0.08, 0.85, 0.52, 0.10), hsla(0.06, 0.86, 0.48, 0.92), true)
        } else {
            (hsla(0.60, 0.80, 0.55, 0.08), hsla(0.60, 0.82, 0.50, 0.88), true)
        };
        let box_bounds = Bounds::new(point(px(x0 - 3.0), px(y0 - 3.0)), size(px(w + 6.0), px(h + 6.0)));
        window.paint_quad(
            fill(box_bounds, fill_col)
                .border_widths(px(1.5))
                .border_color(border_col)
                .corner_radii(px(6.0)),
        );
        if show_handles {
            let handle = 7.0;
            for (hx, hy) in [
                (x0 - 3.0 - handle * 0.5, y0 - 3.0 - handle * 0.5),
                (x0 + w + 3.0 - handle * 0.5, y0 - 3.0 - handle * 0.5),
                (x0 - 3.0 - handle * 0.5, y0 + h + 3.0 - handle * 0.5),
                (x0 + w + 3.0 - handle * 0.5, y0 + h + 3.0 - handle * 0.5),
            ] {
                window.paint_quad(
                    fill(Bounds::new(point(px(hx), px(hy)), size(px(handle), px(handle))), gpui_kit::white())
                        .border_widths(px(1.5))
                        .border_color(border_col)
                        .corner_radii(px(3.5)),
                );
            }
        }
    }
}

/// Compact Liquid Glass PDF tool selector pill (Select / Edit Text / Add Text / Erase / Object / Undo / Redo).
#[allow(dead_code)]
fn pdf_edit_tool_bar(
    active_tool: crate::engine::PdfEditTool,
    can_undo: bool,
    can_redo: bool,
    cx: &mut Context<SlideEditor>,
) -> AnyElement {
    use crate::engine::PdfEditTool;
    use ibis_office_shell::design_system::GearTheme;

    let tokens = GearTheme::current();
    let float_mat = GearTheme::material(
        ibis_office_shell::design_system::MaterialRole::FloatingGlass,
        tokens.scheme,
        Some(ibis_formats::Kind::Pdf),
    );
    let border_style = GearTheme::glass_border_style();
    let pdf_accent_grad = GearTheme::format_accent_gradient(tokens.scheme, ibis_formats::Kind::Pdf);

    let tools: &[(PdfEditTool, &str, &str)] = &[
        (PdfEditTool::Select, "pdf-tool-select", "Chọn"),
        (PdfEditTool::EditText, "pdf-tool-edit-text", "Sửa chữ"),
        (PdfEditTool::AddText, "pdf-tool-add-text", "Thêm chữ"),
        (PdfEditTool::EraseText, "pdf-tool-erase-text", "Xóa chữ"),
        (PdfEditTool::MoveImage, "pdf-tool-move-obj", "Đối tượng"),
    ];

    bar_style()
        .id("pdf-edit-tool-bar")
        .absolute()
        .top(px(14.))
        .left(px(16.))
        .occlude()
        .bg(float_mat.bg)
        .border_style(border_style)
        .border_color(float_mat.border)
        .rounded_full()
        .px(px(8.))
        .py(px(5.))
        .shadow(float_mat.shadows)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .children(tools.iter().map(|&(tool, id, label)| {
            let active = active_tool == tool;
            div()
                .id(SharedString::new_static(id))
                .px(px(10.))
                .py(px(3.))
                .rounded_full()
                .text_xs()
                .cursor_pointer()
                .when(active, |d| d.bg(pdf_accent_grad.clone()).text_color(gpui_kit::white()).font_weight(gpui_kit::FontWeight::SEMIBOLD))
                .when(!active, |d| {
                    d.text_color(tokens.text.primary)
                        .hover(move |s| s.bg(tokens.surfaces.pill_hover))
                })
                .child(SharedString::new_static(label))
                .on_mouse_down(MouseButton::Left, cx.listener(move |editor, _, _, cx| {
                    cx.stop_propagation();
                    set_active_pdf_tool(editor, tool, cx);
                }))
        }))
        .child(div().w(px(1.)).h(px(14.)).bg(tokens.borders.hairline))
        .child(
            div()
                .id("pdf-tool-undo")
                .px(px(8.))
                .py(px(3.))
                .rounded_full()
                .text_xs()
                .when(can_undo, |d| {
                    d.cursor_pointer()
                        .text_color(tokens.text.primary)
                        .hover(move |s| s.bg(tokens.surfaces.pill_hover))
                })
                .when(!can_undo, |d| d.text_color(tokens.text.tertiary))
                .child("↶")
                .on_mouse_down(MouseButton::Left, cx.listener(|editor, _, _, cx| {
                    cx.stop_propagation();
                    perform_pdf_undo(editor, cx);
                })),
        )
        .child(
            div()
                .id("pdf-tool-redo")
                .px(px(8.))
                .py(px(3.))
                .rounded_full()
                .text_xs()
                .when(can_redo, |d| {
                    d.cursor_pointer()
                        .text_color(tokens.text.primary)
                        .hover(move |s| s.bg(tokens.surfaces.pill_hover))
                })
                .when(!can_redo, |d| d.text_color(tokens.text.tertiary))
                .child("↷")
                .on_mouse_down(MouseButton::Left, cx.listener(|editor, _, _, cx| {
                    cx.stop_propagation();
                    perform_pdf_redo(editor, cx);
                })),
        )
        .into_any_element()
}

/// Warning banner displayed when viewing/editing a digitally signed or protected PDF (spec §12),
/// with a direct one-click "Lưu bản sao…" button so users can immediately save an editable unsigned copy.
fn pdf_protection_banner(message: String, show_save_copy: bool, cx: &mut Context<SlideEditor>) -> AnyElement {
    bar_style()
        .id("pdf-protection-banner")
        .absolute()
        .bottom(px(14.))
        .right(px(20.))
        .occlude()
        .bg(rgb(0xfef2f2))
        .border_color(rgb(0xfca5a5))
        .rounded(px(10.))
        .px(px(12.))
        .py(px(6.))
        .gap(px(10.))
        .child(div().text_xs().text_color(rgb(0x991b1b)).child(SharedString::from(message)))
        .when(show_save_copy, |d| {
            d.child(
                div()
                    .id("pdf-signed-save-copy-btn")
                    .px(px(10.))
                    .py(px(3.))
                    .rounded_full()
                    .bg(rgb(0xdc2626))
                    .text_xs()
                    .text_color(gpui_kit::white())
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(0xb91c1c)))
                    .child("Lưu bản sao…")
                    .on_mouse_down(MouseButton::Left, cx.listener(|editor, _, window, cx| {
                        cx.stop_propagation();
                        editor.save_as(&ibis_office_shell::actions::SaveAs, window, cx);
                    })),
            )
        })
        .into_any_element()
}

/// Floating Liquid Glass PDF inline text editor (displays real detected PDF font, size, color,
/// alignment, bold/italic, and character spacing).

const PDF_EDIT_FONTS: &[&str] = &[
    "Times New Roman",
    "Arial",
    "Calibri",
    "Cambria",
    "Tahoma",
    "Verdana",
    "Courier New",
    "Segoe UI",
];

const PDF_COLOR_SWATCHES: &[(&str, [u8; 4], u32)] = &[
    ("black", [0, 0, 0, 255], 0x111827),
    ("navy", [30, 58, 138, 255], 0x1e3a8a),
    ("red", [220, 38, 38, 255], 0xdc2626),
    ("green", [21, 128, 61, 255], 0x15803d),
    ("slate", [71, 85, 105, 255], 0x475569),
];

#[allow(clippy::too_many_arguments)]
fn pdf_text_edit_bar(
    input: &Entity<InputState>,
    font_family: &str,
    font_size: f32,
    bold: bool,
    italic: bool,
    text_color: [u8; 4],
    align: crate::engine::PdfTextAlign,
    char_space_pt: f32,
    is_new_block: bool,
    cx: &mut Context<SlideEditor>,
) -> AnyElement {
    use crate::engine::PdfTextAlign;
    use gpui_kit::component::input::Input;
    use gpui_kit::component::{h_flex, v_flex};
    use ibis_office_shell::design_system::GearTheme;

    let tokens = GearTheme::current();
    let glass = GearTheme::liquid_glass(tokens.scheme);
    let pdf_accent = rgb(0xdc2626);
    let current_font = font_family.to_string();
    let size_label: SharedString = format!("{:.0} pt", font_size).into();
    let tc_label: SharedString = format!("Tc {:.1}", char_space_pt).into();
    let mode_tag = if is_new_block { "Thêm chữ" } else { "Sửa văn bản gốc" };

    let bar = v_flex()
        .id("pdf-text-edit-bar")
        .absolute()
        .top(px(14.))
        .left(px(16.))
        .occlude()
        .gap(px(6.))
        .px(px(10.))
        .py(px(8.))
        .bg(GearTheme::liquid_glass_gradient(tokens.scheme))
        .border_1()
        .border_color(glass.rim_soft)
        .rounded(px(14.))
        .shadow(GearTheme::liquid_glass_shadow(tokens.scheme))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            h_flex()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .px(px(7.))
                        .py(px(2.))
                        .rounded_full()
                        .bg(hsla(0.0, 0.80, 0.52, 0.14))
                        .text_xs()
                        .text_color(pdf_accent)
                        .child(SharedString::new_static(mode_tag)),
                )
                .child(div().w(px(320.)).child(Input::new(input).small()))
                .child(
                    div()
                        .id("pdf-text-apply")
                        .px(px(12.))
                        .py(px(5.))
                        .rounded_full()
                        .bg(pdf_accent)
                        .text_xs()
                        .text_color(gpui_kit::white())
                        .cursor_pointer()
                        .child("Áp dụng")
                        .on_mouse_down(MouseButton::Left, cx.listener(|editor, _, window, cx| {
                            cx.stop_propagation();
                            apply_text_edit(editor, window, cx);
                        })),
                )
                .child(
                    div()
                        .id("pdf-text-delete")
                        .px(px(10.))
                        .py(px(5.))
                        .rounded_full()
                        .bg(hsla(0.0, 0.80, 0.55, 0.14))
                        .text_xs()
                        .text_color(rgb(0xdc2626))
                        .cursor_pointer()
                        .hover(|s| s.bg(hsla(0.0, 0.80, 0.55, 0.24)))
                        .child("Xóa")
                        .on_mouse_down(MouseButton::Left, cx.listener(|editor, _, window, cx| {
                            cx.stop_propagation();
                            delete_current_text_block(editor, window, cx);
                        })),
                )
                .child(
                    div()
                        .id("pdf-text-cancel")
                        .px(px(10.))
                        .py(px(5.))
                        .rounded_full()
                        .text_xs()
                        .text_color(tokens.text.secondary)
                        .cursor_pointer()
                        .hover(move |s| s.bg(tokens.surfaces.pill_hover))
                        .child("Hủy")
                        .on_mouse_down(MouseButton::Left, cx.listener(|editor, _, window, cx| {
                            cx.stop_propagation();
                            if let Some(state) = editor.format_state_mut::<State>() {
                                state.text_edit_open = false;
                                state.session.lock().expect("pdf session lock").selected_text_block = None;
                            }
                            window.focus(&editor.focus_handle, cx);
                            cx.notify();
                        })),
                ),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(5.))
                .child(
                    div()
                        .text_xs()
                        .text_color(tokens.text.secondary)
                        .child(SharedString::from(format!("Font: {current_font}"))),
                )
                .children(PDF_EDIT_FONTS.iter().map(|&f| {
                    let active = current_font.eq_ignore_ascii_case(f);
                    let font_name = f.to_string();
                    div()
                        .id(SharedString::from(format!("pdf-font-{f}")))
                        .px(px(7.))
                        .py(px(2.))
                        .rounded_full()
                        .text_xs()
                        .cursor_pointer()
                        .when(active, |d| d.bg(pdf_accent).text_color(gpui_kit::white()))
                        .when(!active, |d| {
                            d.bg(tokens.surfaces.pill_bg)
                                .text_color(tokens.text.primary)
                                .hover(move |s| s.bg(tokens.surfaces.pill_hover))
                        })
                        .child(SharedString::new_static(f))
                        .on_mouse_down(MouseButton::Left, cx.listener(move |editor, _, _, cx| {
                            cx.stop_propagation();
                            update_selected_block_style(editor, |b| {
                                b.font_family = font_name.clone();
                                b.font_detected = true;
                            }, cx);
                        }))
                })),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(5.))
                .child(
                    div()
                        .id("pdf-size-dec")
                        .px(px(7.))
                        .py(px(2.))
                        .rounded_full()
                        .bg(tokens.surfaces.pill_bg)
                        .text_xs()
                        .text_color(tokens.text.primary)
                        .cursor_pointer()
                        .hover(move |s| s.bg(tokens.surfaces.pill_hover))
                        .child("−")
                        .on_mouse_down(MouseButton::Left, cx.listener(|editor, _, _, cx| {
                            cx.stop_propagation();
                            update_selected_block_style(editor, |b| b.font_size_pt = (b.font_size_pt - 1.0).max(5.0), cx);
                        })),
                )
                .child(div().text_xs().text_color(tokens.text.secondary).child(size_label))
                .child(
                    div()
                        .id("pdf-size-inc")
                        .px(px(7.))
                        .py(px(2.))
                        .rounded_full()
                        .bg(tokens.surfaces.pill_bg)
                        .text_xs()
                        .text_color(tokens.text.primary)
                        .cursor_pointer()
                        .hover(move |s| s.bg(tokens.surfaces.pill_hover))
                        .child("+")
                        .on_mouse_down(MouseButton::Left, cx.listener(|editor, _, _, cx| {
                            cx.stop_propagation();
                            update_selected_block_style(editor, |b| b.font_size_pt = (b.font_size_pt + 1.0).min(96.0), cx);
                        })),
                )
                .child(div().w(px(1.)).h(px(14.)).bg(tokens.borders.hairline))
                .child(
                    div()
                        .id("pdf-style-bold")
                        .px(px(8.))
                        .py(px(2.))
                        .rounded_full()
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::BOLD)
                        .cursor_pointer()
                        .when(bold, |d| d.bg(pdf_accent).text_color(gpui_kit::white()))
                        .when(!bold, |d| d.bg(tokens.surfaces.pill_bg).text_color(tokens.text.primary).hover(move |s| s.bg(tokens.surfaces.pill_hover)))
                        .child("B")
                        .on_mouse_down(MouseButton::Left, cx.listener(|editor, _, _, cx| {
                            cx.stop_propagation();
                            update_selected_block_style(editor, |b| b.bold = !b.bold, cx);
                        })),
                )
                .child(
                    div()
                        .id("pdf-style-italic")
                        .px(px(8.))
                        .py(px(2.))
                        .rounded_full()
                        .text_xs()
                        .italic()
                        .cursor_pointer()
                        .when(italic, |d| d.bg(pdf_accent).text_color(gpui_kit::white()))
                        .when(!italic, |d| d.bg(tokens.surfaces.pill_bg).text_color(tokens.text.primary).hover(move |s| s.bg(tokens.surfaces.pill_hover)))
                        .child("I")
                        .on_mouse_down(MouseButton::Left, cx.listener(|editor, _, _, cx| {
                            cx.stop_propagation();
                            update_selected_block_style(editor, |b| b.italic = !b.italic, cx);
                        })),
                )
                .child(div().w(px(1.)).h(px(14.)).bg(tokens.borders.hairline))
                .children([
                    (PdfTextAlign::Left, "pdf-align-l", "L"),
                    (PdfTextAlign::Center, "pdf-align-c", "C"),
                    (PdfTextAlign::Right, "pdf-align-r", "R"),
                ].iter().map(|&(a, id, lbl)| {
                    let active = align == a;
                    div()
                        .id(SharedString::new_static(id))
                        .px(px(7.))
                        .py(px(2.))
                        .rounded_full()
                        .text_xs()
                        .cursor_pointer()
                        .when(active, |d| d.bg(pdf_accent).text_color(gpui_kit::white()))
                        .when(!active, |d| d.bg(tokens.surfaces.pill_bg).text_color(tokens.text.primary).hover(move |s| s.bg(tokens.surfaces.pill_hover)))
                        .child(SharedString::new_static(lbl))
                        .on_mouse_down(MouseButton::Left, cx.listener(move |editor, _, _, cx| {
                            cx.stop_propagation();
                            update_selected_block_style(editor, |b| b.align = a, cx);
                        }))
                }))
                .child(div().w(px(1.)).h(px(14.)).bg(tokens.borders.hairline))
                .children(PDF_COLOR_SWATCHES.iter().map(|&(name, rgba, hex)| {
                    let active = text_color[0] == rgba[0] && text_color[1] == rgba[1] && text_color[2] == rgba[2];
                    div()
                        .id(SharedString::from(format!("pdf-color-{name}")))
                        .w(px(16.))
                        .h(px(16.))
                        .rounded_full()
                        .bg(rgb(hex))
                        .border_2()
                        .border_color(if active { pdf_accent.into() } else { hsla(0.0, 0.0, 0.5, 0.35) })
                        .cursor_pointer()
                        .on_mouse_down(MouseButton::Left, cx.listener(move |editor, _, _, cx| {
                            cx.stop_propagation();
                            update_selected_block_style(editor, |b| b.text_color = rgba, cx);
                        }))
                }))
                .child(div().w(px(1.)).h(px(14.)).bg(tokens.borders.hairline))
                .child(
                    div()
                        .id("pdf-tc-dec")
                        .px(px(6.))
                        .py(px(2.))
                        .rounded_full()
                        .bg(tokens.surfaces.pill_bg)
                        .text_xs()
                        .text_color(tokens.text.primary)
                        .cursor_pointer()
                        .child("Tc−")
                        .on_mouse_down(MouseButton::Left, cx.listener(|editor, _, _, cx| {
                            cx.stop_propagation();
                            update_selected_block_style(editor, |b| b.char_space_pt = (b.char_space_pt - 0.5).max(-2.0), cx);
                        })),
                )
                .child(div().text_xs().text_color(tokens.text.secondary).child(tc_label))
                .child(
                    div()
                        .id("pdf-tc-inc")
                        .px(px(6.))
                        .py(px(2.))
                        .rounded_full()
                        .bg(tokens.surfaces.pill_bg)
                        .text_xs()
                        .text_color(tokens.text.primary)
                        .cursor_pointer()
                        .child("Tc+")
                        .on_mouse_down(MouseButton::Left, cx.listener(|editor, _, _, cx| {
                            cx.stop_propagation();
                            update_selected_block_style(editor, |b| b.char_space_pt = (b.char_space_pt + 0.5).min(10.0), cx);
                        })),
                ),
        );
    if cx.reduce_motion() {
        bar.into_any_element()
    } else {
        bar.with_animation(
            "pdf-text-edit-bar-entrance",
            Animation::new(std::time::Duration::from_millis(150)).with_easing(ease_in_out),
            |el, phase| el.opacity(phase).mt(px((1.0 - phase) * 6.0)),
        )
        .into_any_element()
    }
}

/// Unified PDF Undo command shared by Menu Undo, Toolbar Undo, and Ctrl+Z (§2 & §3).
fn perform_pdf_undo(editor: &mut SlideEditor, cx: &mut Context<SlideEditor>) {
    let changed = editor
        .format_state::<State>()
        .is_some_and(|s| s.session.lock().expect("pdf session lock").undo());
    if changed {
        sync_live_pdf_from_session(editor, cx);
    }
}

/// Unified PDF Redo command shared by Menu Redo, Toolbar Redo, and Ctrl+Y / Ctrl+Shift+Z (§2 & §3).
fn perform_pdf_redo(editor: &mut SlideEditor, cx: &mut Context<SlideEditor>) {
    let changed = editor
        .format_state::<State>()
        .is_some_and(|s| s.session.lock().expect("pdf session lock").redo());
    if changed {
        sync_live_pdf_from_session(editor, cx);
    }
}

/// Immediately rewrites the real PDF bytes in-memory from `session`, reloads `PdfViewerState`
/// (invalidating the UNION of previously and currently modified pages so Undo back to clean
/// ALWAYS refreshes GPU/scene/text caches!), and reports diagnostics.
fn sync_live_pdf_from_session(editor: &mut SlideEditor, cx: &mut Context<SlideEditor>) {
    let Some(original) = editor.presentation().pdf_bytes.clone() else {
        cx.notify();
        return;
    };
    let Some(state) = editor.format_state::<State>() else {
        cx.notify();
        return;
    };
    let applied = {
        let sess = state.session.lock().expect("pdf session lock");
        if !sess.has_modifications() {
            Ok(crate::stream_edit::PdfApplyResult {
                bytes: original.to_vec(),
                diagnostics: crate::engine::PdfEditDiagnostics::default(),
            })
        } else {
            crate::stream_edit::apply_session_to_pdf_bytes_with_policy(
                &original,
                &sess,
                crate::stream_edit::PdfSavePolicy::LivePreviewOnly,
            )
        }
    };

    match applied {
        Ok(res) => {
            let note = res.diagnostics.summary_vi();
            let reload_res = {
                let mut sess = state.session.lock().expect("pdf session lock");
                sess.last_diagnostics = res.diagnostics;
                let dirty_pages = sess.take_pages_needing_invalidation();
                drop(sess);
                state
                    .viewer
                    .lock()
                    .expect("pdf viewer lock")
                    .reload_pdf_bytes_dirty_pages(res.bytes, Some(&dirty_pages))
            };
            if let Err(err) = reload_res {
                editor.set_status(format!("Lỗi đồng bộ hiển thị PDF: {err}").into(), cx);
            } else if let Some(msg) = note {
                editor.set_status(msg.into(), cx);
            }
        }
        Err(err) => {
            editor.set_status(format!("Lỗi cập nhật nội dung PDF: {err}").into(), cx);
        }
    }
    cx.notify();
}

fn update_selected_block_style(
    editor: &mut SlideEditor,
    mut f: impl FnMut(&mut crate::engine::EditableTextBlock),
    cx: &mut Context<SlideEditor>,
) {
    let changed = {
        let Some(state) = editor.format_state::<State>() else { return };
        let mut sess = state.session.lock().expect("pdf session lock");
        if let Some((page, block_id)) = sess.selected_text_block {
            sess.push_undo_snapshot();
            if let Some(p) = sess.pages.get_mut(&page)
                && let Some(b) = p.text_blocks.iter_mut().find(|b| b.id == block_id)
            {
                f(b);
                true
            } else {
                false
            }
        } else {
            false
        }
    };
    if changed {
        sync_live_pdf_from_session(editor, cx);
    } else {
        cx.notify();
    }
}

/// Returns the current PDF bytes with all native edits applied under `policy`.
fn edited_pdf_bytes_with_policy(
    editor: &SlideEditor,
    policy: crate::stream_edit::PdfSavePolicy,
) -> Option<Result<crate::stream_edit::PdfApplyResult, String>> {
    let original = editor.presentation().pdf_bytes.as_ref()?;
    let Some(state) = editor.format_state::<State>() else {
        return Some(Ok(crate::stream_edit::PdfApplyResult {
            bytes: original.to_vec(),
            diagnostics: crate::engine::PdfEditDiagnostics::default(),
        }));
    };
    let sess = state.session.lock().expect("pdf session lock");
    Some(
        crate::stream_edit::apply_session_to_pdf_bytes_with_policy(original, &sess, policy)
            .map_err(|e| e.to_string()),
    )
}

/// Returns the current PDF bytes with all native edits applied (for signing/printing).
fn edited_pdf_bytes(editor: &SlideEditor) -> Option<Result<Vec<u8>, String>> {
    edited_pdf_bytes_with_policy(editor, crate::stream_edit::PdfSavePolicy::SaveUnsignedCopy)
        .map(|r| r.map(|applied| applied.bytes))
}

/// Invokes local VGCA or VNPT-CA signing service on a background thread and opens the signed PDF in GearOffice.
fn start_pdf_sign(editor: &mut SlideEditor, provider: crate::sign::SignProvider, cx: &mut Context<SlideEditor>) {
    let pdf_bytes = match edited_pdf_bytes(editor) {
        Some(Ok(b)) => b,
        Some(Err(err)) => {
            editor.set_status(err.into(), cx);
            return;
        }
        None => {
            editor.set_status("Không tìm thấy dữ liệu PDF để ký số.".into(), cx);
            return;
        }
    };
    let label = provider.label();
    let base_name = editor
        .file_name
        .as_deref()
        .unwrap_or("Document.pdf")
        .trim_end_matches(".pdf")
        .to_string();
    editor.set_status(format!("Đang kết nối {label} để ký số…").into(), cx);

    cx.spawn(async move |this, cx| {
        let res = cx
            .background_executor()
            .spawn(async move { crate::sign::sign_pdf_bytes(provider, pdf_bytes) })
            .await;
        let _ = this.update(cx, |editor, cx| match res {
            Ok(signed_bytes) => {
                let signed_name = format!("{base_name}_signed.pdf");
                let out_path = std::env::temp_dir().join(&signed_name);
                let _ = std::fs::write(&out_path, &signed_bytes);
                match ibis_formats::open(signed_bytes) {
                    Ok(opened) => {
                        #[cfg(not(target_family = "wasm"))]
                        ibis_office_shell::app::open_editor(Some((opened.presentation, SharedString::from(signed_name))), None, cx);
                        editor.set_status(format!("Đã ký số thành công bằng {label}!").into(), cx);
                    }
                    Err(e) => editor.set_status(format!("Đã ký số nhưng không mở được tệp PDF: {e}").into(), cx),
                }
            }
            Err(err) => editor.set_status(err.into(), cx),
        });
    })
    .detach();
}

fn apply_text_edit(editor: &mut SlideEditor, window: &mut Window, cx: &mut Context<SlideEditor>) {
    let mut changed = false;
    {
        let Some(state) = editor.format_state_mut::<State>() else { return };
        let new_text = state.text_edit_input.read(cx).value().to_string();
        {
            let mut sess = state.session.lock().expect("pdf session lock");
            if let Some((page, block_id)) = sess.selected_text_block.take() {
                sess.push_undo_snapshot();
                if let Some(p) = sess.pages.get_mut(&page)
                    && let Some(b) = p.text_blocks.iter_mut().find(|b| b.id == block_id)
                {
                    if new_text.is_empty() {
                        b.deleted = true;
                        b.edited_text.clear();
                    } else {
                        b.deleted = false;
                        b.edited_text = new_text;
                    }
                    changed = true;
                }
            }
        }
        state.text_edit_open = false;
    }
    window.focus(&editor.focus_handle, cx);
    if changed {
        sync_live_pdf_from_session(editor, cx);
    } else {
        cx.notify();
    }
}

/// Commits an open inline PDF text edit directly into `state.session` without requiring a Window
/// reference (called by `FormatEditor::enter_pending_edit` immediately before Ctrl+S / Save As).
fn commit_open_text_edit_for_save(editor: &mut SlideEditor, cx: &mut Context<SlideEditor>) {
    let mut changed = false;
    {
        let Some(state) = editor.format_state_mut::<State>() else { return };
        if !state.text_edit_open {
            return;
        }
        let new_text = state.text_edit_input.read(cx).value().to_string();
        {
            let mut sess = state.session.lock().expect("pdf session lock");
            if let Some((page, block_id)) = sess.selected_text_block.take() {
                sess.push_undo_snapshot();
                if let Some(p) = sess.pages.get_mut(&page)
                    && let Some(b) = p.text_blocks.iter_mut().find(|b| b.id == block_id)
                {
                    if new_text.is_empty() {
                        b.deleted = true;
                        b.edited_text.clear();
                    } else {
                        b.deleted = false;
                        b.edited_text = new_text;
                    }
                    changed = true;
                }
            }
        }
        state.text_edit_open = false;
    }
    if changed {
        sync_live_pdf_from_session(editor, cx);
    }
}

/// Executes explicit object deletion (StampsOnly / ImagesOnly / StampsAndImages) with
/// authenticity and flattened-scan protection (§7–§10).
fn delete_selected_objects_with_filter(
    editor: &mut SlideEditor,
    filter: crate::engine::PdfObjectDeletionFilter,
    cx: &mut Context<SlideEditor>,
) -> bool {
    let report = {
        let Some(state) = editor.format_state::<State>() else { return false };
        let mut sess = state.session.lock().expect("pdf session lock");
        sess.delete_selected_objects(filter)
    };
    if report.total_deleted() > 0 {
        sync_live_pdf_from_session(editor, cx);
        if let Some(msg) = report.notice {
            editor.set_status(msg.into(), cx);
        }
        true
    } else {
        if let Some(msg) = report.notice {
            editor.set_status(msg.into(), cx);
        }
        cx.notify();
        false
    }
}

/// Compact Liquid Glass action pill when the user selects text or PDF objects (stamps, images, signatures).
fn pdf_selection_bar(
    has_text: bool,
    sel_stamps: usize,
    sel_images: usize,
    sel_sigs: usize,
    cx: &mut Context<SlideEditor>,
) -> AnyElement {
    use crate::engine::PdfObjectDeletionFilter;
    use ibis_office_shell::design_system::GearTheme;

    let tokens = GearTheme::current();
    let glass = GearTheme::liquid_glass(tokens.scheme);
    let has_both = sel_stamps > 0 && sel_images > 0;
    let bar = bar_style()
        .id("pdf-selection-bar")
        .absolute()
        .top(px(14.))
        .left(px(16.))
        .occlude()
        .bg(GearTheme::liquid_glass_gradient(tokens.scheme))
        .border_color(glass.rim_soft)
        .rounded_full()
        .px(px(10.))
        .py(px(5.))
        .shadow(GearTheme::liquid_glass_shadow(tokens.scheme))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .when(has_text, |d| {
            d.child(
                div()
                    .id("pdf-sel-edit")
                    .px(px(12.))
                    .py(px(4.))
                    .rounded_full()
                    .bg(tokens.accents.primary)
                    .text_xs()
                    .text_color(tokens.text.on_accent)
                    .cursor_pointer()
                    .child("Sửa văn bản")
                    .on_mouse_down(MouseButton::Left, cx.listener(|editor, _, window, cx| {
                        cx.stop_propagation();
                        begin_edit_from_selection(editor, window, cx);
                    })),
            )
            .child(
                div()
                    .id("pdf-sel-delete")
                    .px(px(10.))
                    .py(px(4.))
                    .rounded_full()
                    .bg(hsla(0.0, 0.80, 0.55, 0.14))
                    .text_xs()
                    .text_color(rgb(0xdc2626))
                    .cursor_pointer()
                    .hover(|s| s.bg(hsla(0.0, 0.80, 0.55, 0.24)))
                    .child("Xóa chữ")
                    .on_mouse_down(MouseButton::Left, cx.listener(|editor, _, _, cx| {
                        cx.stop_propagation();
                        delete_active_selection_or_stamp(editor, cx);
                    })),
            )
            .child(
                div()
                    .id("pdf-sel-copy")
                    .px(px(10.))
                    .py(px(4.))
                    .rounded_full()
                    .text_xs()
                    .text_color(tokens.text.primary)
                    .cursor_pointer()
                    .hover(move |s| s.bg(tokens.surfaces.pill_hover))
                    .child("Sao chép")
                    .on_mouse_down(MouseButton::Left, cx.listener(|editor, _, _, cx| {
                        cx.stop_propagation();
                        copy_selection(editor, cx);
                    })),
            )
        })
        .when(!has_text && sel_stamps > 0, |d| {
            d.child(
                div()
                    .id("pdf-obj-delete-stamps")
                    .px(px(12.))
                    .py(px(4.))
                    .rounded_full()
                    .bg(hsla(0.06, 0.85, 0.52, 0.16))
                    .text_xs()
                    .text_color(rgb(0xc2410c))
                    .cursor_pointer()
                    .hover(|s| s.bg(hsla(0.06, 0.85, 0.52, 0.26)))
                    .child(SharedString::from(format!("Xóa dấu được chọn ({sel_stamps})")))
                    .on_mouse_down(MouseButton::Left, cx.listener(|editor, _, _, cx| {
                        cx.stop_propagation();
                        delete_selected_objects_with_filter(editor, PdfObjectDeletionFilter::StampsOnly, cx);
                    })),
            )
        })
        .when(!has_text && sel_images > 0, |d| {
            d.child(
                div()
                    .id("pdf-obj-delete-images")
                    .px(px(12.))
                    .py(px(4.))
                    .rounded_full()
                    .bg(hsla(0.60, 0.80, 0.55, 0.16))
                    .text_xs()
                    .text_color(rgb(0x1d4ed8))
                    .cursor_pointer()
                    .hover(|s| s.bg(hsla(0.60, 0.80, 0.55, 0.26)))
                    .child(SharedString::from(format!("Xóa hình ảnh được chọn ({sel_images})")))
                    .on_mouse_down(MouseButton::Left, cx.listener(|editor, _, _, cx| {
                        cx.stop_propagation();
                        delete_selected_objects_with_filter(editor, PdfObjectDeletionFilter::ImagesOnly, cx);
                    })),
            )
        })
        .when(!has_text && has_both, |d| {
            d.child(
                div()
                    .id("pdf-obj-delete-both")
                    .px(px(12.))
                    .py(px(4.))
                    .rounded_full()
                    .bg(hsla(0.0, 0.80, 0.55, 0.16))
                    .text_xs()
                    .text_color(rgb(0xdc2626))
                    .cursor_pointer()
                    .hover(|s| s.bg(hsla(0.0, 0.80, 0.55, 0.26)))
                    .child("Xóa cả hai")
                    .on_mouse_down(MouseButton::Left, cx.listener(|editor, _, _, cx| {
                        cx.stop_propagation();
                        delete_selected_objects_with_filter(editor, PdfObjectDeletionFilter::StampsAndImages, cx);
                    })),
            )
        })
        .when(!has_text && sel_sigs > 0, |d| {
            d.child(
                div()
                    .id("pdf-obj-signature-guard")
                    .px(px(10.))
                    .py(px(4.))
                    .rounded_full()
                    .bg(hsla(0.38, 0.72, 0.42, 0.14))
                    .text_xs()
                    .text_color(rgb(0x15803d))
                    .child("Chữ ký số (được bảo vệ)"),
            )
        });
    if cx.reduce_motion() {
        bar.into_any_element()
    } else {
        bar.with_animation(
            "pdf-selection-bar-entrance",
            Animation::new(std::time::Duration::from_millis(140)).with_easing(ease_in_out),
            |el, phase| el.opacity(phase).mt(px((1.0 - phase) * 5.0)),
        )
        .into_any_element()
    }
}

/// Computes `(page, first_char, last_char, selected_text)` for the current dragged text selection.
fn selection_char_range(viewer: &mut PdfViewerState) -> Option<(usize, usize, usize, String)> {
    let sel = viewer.selection?;
    let (a, _b) = sel.ordered();
    let page = a.page;
    let (first, last) = viewer.selected_range(page)?;
    let text = viewer.selected_text();
    if text.trim().is_empty() {
        return None;
    }
    Some((page, first, last, text))
}

/// Opens the inline Liquid Glass editor for the currently dragged text selection (supports single char, word, or line).
fn begin_edit_from_selection(editor: &mut SlideEditor, window: &mut Window, cx: &mut Context<SlideEditor>) -> bool {
    let _ = &editor;
    let Some(state) = editor.format_state_mut::<State>() else { return false };
    let picked = {
        let mut v = state.viewer.lock().expect("pdf viewer lock");
        let range = selection_char_range(&mut v);
        if let Some((page, first, last, text)) = range {
            v.selection = None;
            let scene = v.page_scene(page).ok();
            let stream_info = v.page_stream_info(page).unwrap_or_default();
            Some((page, first, last, text, scene, stream_info))
        } else {
            None
        }
    };
    let Some((page, first, last, text, Some(scene), stream_info)) = picked else {
        return false;
    };
    let block_id = {
        let mut sess = state.session.lock().expect("pdf session lock");
        sess.analyze_page_with_stream_info(page, &scene, &stream_info);
        if let Some(layer) = sess.pages.get(&page)
            && !layer.kind.is_native_editable()
        {
            let label = layer.kind.label_vi();
            drop(sess);
            editor.set_status(
                format!("{label}: không thể sửa trực tiếp lớp văn bản gốc. Dùng công cụ 'Thêm chữ' để chèn nội dung mới.").into(),
                cx,
            );
            return false;
        }
        let Some(bid) = sess.select_or_create_block_from_range_with_stream(page, &scene, &stream_info, first, last) else {
            return false;
        };
        sess.selected_text_block = Some((page, bid));
        bid
    };
    let _ = block_id;
    let Some(state) = editor.format_state_mut::<State>() else { return false };
    state.text_edit_open = true;
    let input = state.text_edit_input.clone();
    input.update(cx, |field, cx| {
        field.set_value(text, window, cx);
        field.focus(window, cx);
        field.select_all(window, cx);
    });
    cx.notify();
    true
}

/// Erases the currently selected text range OR deletes the currently selected FloatingStamp
/// directly in the native PDF content stream (NO white-box cover-up!) with full Undo/Redo.
fn delete_active_selection_or_stamp(editor: &mut SlideEditor, cx: &mut Context<SlideEditor>) -> bool {
    let _ = &editor;
    let Some(state) = editor.format_state::<State>() else { return false };
    // 1. Delete selected non-signature objects (stamps/images) if any are active.
    let has_selected_objects = {
        let sess = state.session.lock().expect("pdf session lock");
        !sess.active_selected_objects().is_empty()
    };
    if has_selected_objects {
        return delete_selected_objects_with_filter(
            editor,
            crate::engine::PdfObjectDeletionFilter::AnnotationsAndImages,
            cx,
        );
    }

    // 2. Delete dragged text selection natively from the PDF content stream.
    let picked = {
        let mut v = state.viewer.lock().expect("pdf viewer lock");
        let range = selection_char_range(&mut v);
        if let Some((page, first, last, _)) = range {
            v.selection = None;
            let scene = v.page_scene(page).ok();
            let stream_info = v.page_stream_info(page).unwrap_or_default();
            Some((page, first, last, scene, stream_info))
        } else {
            None
        }
    };
    let Some((page, first, last, Some(scene), stream_info)) = picked else {
        return false;
    };
    let deleted_text = {
        let mut sess = state.session.lock().expect("pdf session lock");
        sess.analyze_page_with_stream_info(page, &scene, &stream_info);
        if let Some(bid) = sess.select_or_create_block_from_range_with_stream(page, &scene, &stream_info, first, last) {
            sess.delete_text_block(page, bid)
        } else {
            false
        }
    };
    if deleted_text {
        sync_live_pdf_from_session(editor, cx);
        true
    } else {
        false
    }
}

/// Deletes the currently open `EditableTextBlock` natively from the PDF content stream.
fn delete_current_text_block(editor: &mut SlideEditor, window: &mut Window, cx: &mut Context<SlideEditor>) {
    let mut deleted = false;
    {
        let Some(state) = editor.format_state_mut::<State>() else { return };
        {
            let mut sess = state.session.lock().expect("pdf session lock");
            if let Some((page, block_id)) = sess.selected_text_block {
                deleted = sess.delete_text_block(page, block_id);
            }
        }
        state.text_edit_open = false;
    }
    window.focus(&editor.focus_handle, cx);
    if deleted {
        sync_live_pdf_from_session(editor, cx);
    } else {
        cx.notify();
    }
}

fn convert_open_docx(editor: &mut SlideEditor, cx: &mut Context<SlideEditor>) {
    <PdfDocument as FormatEditor>::enter_pending_edit(editor, cx);
    let Some(state) = editor.format_state::<State>() else { return };
    let bytes = {
        let mut v = state.viewer.lock().expect("pdf viewer lock");
        let mut s = state.session.lock().expect("pdf session lock");
        crate::engine::convert_pdf_to_docx(&mut v, &mut s)
    };
    match bytes {
        Ok(data) => {
            let path = std::env::temp_dir().join("GearOffice-converted.docx");
            if let Err(e) = std::fs::write(&path, &data) {
                editor.set_status(format!("Failed to write DOCX: {e}").into(), cx);
                return;
            }
            match ibis_formats::open(data) {
                Ok(opened) => {
                    #[cfg(not(target_family = "wasm"))]
                    ibis_office_shell::app::open_editor(Some((opened.presentation, SharedString::from("Converted.docx"))), None, cx);
                    editor.set_status("Exported PDF to Word (.docx) and opened in GearOffice.".into(), cx);
                }
                Err(e) => editor.set_status(format!("Failed to open exported DOCX: {e}").into(), cx),
            }
        }
        Err(err) => editor.set_status(err.into(), cx),
    }
}

fn convert_open_xlsx(editor: &mut SlideEditor, cx: &mut Context<SlideEditor>) {
    <PdfDocument as FormatEditor>::enter_pending_edit(editor, cx);
    let Some(state) = editor.format_state::<State>() else { return };
    let bytes = {
        let mut v = state.viewer.lock().expect("pdf viewer lock");
        let mut s = state.session.lock().expect("pdf session lock");
        crate::engine::convert_pdf_to_xlsx(&mut v, &mut s)
    };
    match bytes {
        Ok(data) => {
            let path = std::env::temp_dir().join("GearOffice-tables.xlsx");
            if let Err(e) = std::fs::write(&path, &data) {
                editor.set_status(format!("Failed to write XLSX: {e}").into(), cx);
                return;
            }
            match ibis_formats::open(data) {
                Ok(opened) => {
                    #[cfg(not(target_family = "wasm"))]
                    ibis_office_shell::app::open_editor(Some((opened.presentation, SharedString::from("PDF-Tables.xlsx"))), None, cx);
                    editor.set_status("Exported PDF tables to Excel (.xlsx) and opened in GearOffice.".into(), cx);
                }
                Err(e) => editor.set_status(format!("Failed to open exported XLSX: {e}").into(), cx),
            }
        }
        Err(err) => editor.set_status(err.into(), cx),
    }
}

/// The press: routes according to active `PdfEditTool` (AddText, EraseText, EditText, MoveImage, Select).
fn press(editor: &mut SlideEditor, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<SlideEditor>) {
    use crate::engine::PdfEditTool;

    window.focus(&editor.focus_handle, cx);
    let Some((page, x, y)) = pdf_point(editor, event.position) else { return };
    let _ = &editor;
    let active_tool = editor
        .format_state::<State>()
        .map(|s| s.session.lock().expect("pdf session lock").active_tool)
        .unwrap_or(PdfEditTool::Select);

    // 0. Explicit `AddText` mode: click anywhere on the page to place a brand-new text object!
    if active_tool == PdfEditTool::AddText {
        let input = {
            let Some(state) = editor.format_state_mut::<State>() else { return };
            {
                let mut sess = state.session.lock().expect("pdf session lock");
                sess.add_text_block(
                    page,
                    x,
                    y,
                    "Văn bản mới".to_string(),
                    "Times New Roman".to_string(),
                    12.0,
                    false,
                    false,
                    [0, 0, 0, 255],
                );
                sess.active_tool = PdfEditTool::Select;
            }
            state.text_edit_open = true;
            state.ui.lock().expect("pdf ui lock").dragging = false;
            state.text_edit_input.clone()
        };
        input.update(cx, |field, cx| {
            field.set_value("Văn bản mới", window, cx);
            field.focus(window, cx);
            field.select_all(window, cx);
        });
        sync_live_pdf_from_session(editor, cx);
        return;
    }

    // 1. Selectable PDF object hit-test (Stamp annotations, Raster images, Signature fields).
    //    If MoveImage is active and this page's edit layer isn't analyzed yet, trigger async worker & record intent.
    if active_tool == PdfEditTool::MoveImage {
        match ensure_page_edit_layer_async(editor, page, true, cx) {
            crate::engine::PageAnalysisState::Ready => {}
            crate::engine::PageAnalysisState::Loading { .. } | crate::engine::PageAnalysisState::Idle => {
                record_pending_edit_intent(editor, page, active_tool, x, y, event.modifiers.shift, event.click_count);
                cx.notify();
                return;
            }
            crate::engine::PageAnalysisState::Error(err) => {
                editor.set_status(format!("Không thể phân tích trang {}: {err}", page + 1).into(), cx);
                cx.notify();
                return;
            }
        }
    }
    //    Supports Shift+Click multi-selection and refuses to drag/modify digital signature widgets!
    let additive = event.modifiers.shift;
    let hit_obj = {
        let Some(state) = editor.format_state::<State>() else { return };
        let mut sess = state.session.lock().expect("pdf session lock");
        let found = sess.hit_test_stamp(page, x, y).and_then(|sid| {
            sess.pages
                .get(&page)
                .and_then(|p| p.stamps.iter().find(|s| s.id == sid))
                .map(|s| (s.id, s.offset_x_pt, s.offset_y_pt, s.kind.clone(), s.label.clone()))
        });
        if let Some((stamp_id, ox, oy, kind, label)) = found {
            sess.select_object(page, stamp_id, additive);
            if !additive && kind.is_removable_image() {
                sess.push_undo_snapshot();
            }
            Some((stamp_id, ox, oy, kind, label))
        } else {
            if !additive {
                sess.clear_object_selection();
            }
            None
        }
    };
    if let Some((stamp_id, ox, oy, kind, label)) = hit_obj {
        if kind.is_signature_field() {
            editor.set_status(
                format!("{label}: chữ ký số có giá trị xác thực — không thể xóa như dấu thông thường.").into(),
                cx,
            );
            cx.notify();
            return;
        }
        if !additive && kind.is_removable_image() {
            if let Some(state) = editor.format_state::<State>() {
                let mut ui = state.ui.lock().expect("pdf ui lock");
                ui.stamp_drag = Some((page, stamp_id, x, y, ox, oy));
                ui.dragging = false;
            }
        }
        editor.set_status(format!("Đã chọn: {label} ({})", kind.label_vi()).into(), cx);
        cx.notify();
        return;
    }
    // Flattened scanned document notice (§9): never pretend there is an independent editable layer.
    if active_tool == PdfEditTool::MoveImage {
        let is_flattened = editor.format_state::<State>().is_some_and(|s| {
            s.session
                .lock()
                .expect("pdf session lock")
                .pages
                .get(&page)
                .is_some_and(|p| p.kind == crate::engine::PageContentKind::ScannedImageOnly)
        });
        if is_flattened {
            editor.set_status(
                "Trang này là ảnh scan đã gộp lớp (flattened), không có lớp đối tượng độc lập để chọn hoặc xóa. Tài liệu gốc được giữ nguyên.".into(),
                cx,
            );
            cx.notify();
            return;
        }
    }

    // 2. EraseText mode or EditText single-click / Select double-click on EditableTextBlock.
    let wants_text_edit = active_tool == PdfEditTool::EditText
        || active_tool == PdfEditTool::EraseText
        || event.click_count >= 2;
    if wants_text_edit {
        // P0: Prepare edit layer asynchronously on worker if not yet Ready (never block or copy PDF on UI click!).
        match ensure_page_edit_layer_async(editor, page, true, cx) {
            crate::engine::PageAnalysisState::Ready => {}
            crate::engine::PageAnalysisState::Loading { .. } | crate::engine::PageAnalysisState::Idle => {
                record_pending_edit_intent(editor, page, active_tool, x, y, event.modifiers.shift, event.click_count);
                cx.notify();
                return;
            }
            crate::engine::PageAnalysisState::Error(err) => {
                editor.set_status(format!("Không thể phân tích trang {}: {err}", page + 1).into(), cx);
                cx.notify();
                return;
            }
        }
        if execute_text_edit_on_ready_page(editor, page, x, y, active_tool, window, cx) {
            return;
        }
    }

    // 3. Standard text selection.
    let Some(state) = editor.format_state_mut::<State>() else { return };
    {
        let mut guard = state.viewer.lock().expect("pdf viewer lock");
        let pos = guard.hit(page, x, y);
        guard.selection = match (pos, event.modifiers.shift, guard.selection) {
            (Some(p), true, Some(sel)) => Some(crate::Selection { anchor: sel.anchor, focus: p }),
            (Some(p), _, _) => Some(crate::Selection { anchor: p, focus: p }),
            (None, ..) => None,
        };
    }
    state.ui.lock().expect("pdf ui lock").dragging = true;
    cx.notify();
}

/// The drag: moves the active FloatingStamp freely, or extends text selection.
fn drag(editor: &mut SlideEditor, event: &MouseMoveEvent, cx: &mut Context<SlideEditor>) {
    if event.pressed_button != Some(MouseButton::Left) {
        return;
    }
    let Some(state) = editor.format_state::<State>() else { return };
    let stamp_drag = state.ui.lock().expect("pdf ui lock").stamp_drag;
    if let Some((page, stamp_id, sx, sy, ox, oy)) = stamp_drag {
        let Some((cur_page, x, y)) = pdf_point(editor, event.position) else { return };
        if cur_page == page {
            let Some(state) = editor.format_state::<State>() else { return };
            let mut sess = state.session.lock().expect("pdf session lock");
            if let Some(p) = sess.pages.get_mut(&page) {
                if let Some(s) = p.stamps.iter_mut().find(|s| s.id == stamp_id) {
                    s.offset_x_pt = ox + (x - sx);
                    s.offset_y_pt = oy + (y - sy);
                }
            }
            drop(sess);
            cx.notify();
        }
        return;
    }

    if !state.ui.lock().expect("pdf ui lock").dragging {
        return;
    }
    let Some((page, x, y)) = pdf_point(editor, event.position) else { return };
    let Some(state) = editor.format_state::<State>() else { return };
    let mut guard = state.viewer.lock().expect("pdf viewer lock");
    if let (Some(pos), Some(sel)) = (guard.hit(page, x, y), guard.selection)
        && sel.focus != pos
    {
        guard.selection = Some(crate::Selection { anchor: sel.anchor, focus: pos });
        drop(guard);
        cx.notify();
    }
}

/// The release ends stamp drag (persisting the moved object into the real PDF content stream) or ends text selection.
fn release(editor: &mut SlideEditor, cx: &mut Context<SlideEditor>) {
    let completed_stamp = {
        let Some(state) = editor.format_state::<State>() else { return };
        let mut ui = lock_recover(&state.ui, "pdf ui");
        ui.dragging = false;
        if let Some(intent) = ui.pending_intent.as_mut() {
            intent.mouse_still_down = false;
            // Cancel destructive/drag intents immediately on mouse release so we never delete/drag accidentally!
            if matches!(
                intent.tool,
                crate::engine::PdfEditTool::MoveImage | crate::engine::PdfEditTool::EraseText
            ) {
                ui.pending_intent = None;
            }
        }
        ui.stamp_drag.take()
    };
    if let Some((page, stamp_id, _, _, ox, oy)) = completed_stamp {
        let moved = {
            let Some(state) = editor.format_state::<State>() else { return };
            let sess = state.session.lock().expect("pdf session lock");
            sess.pages
                .get(&page)
                .and_then(|p| p.stamps.iter().find(|s| s.id == stamp_id))
                .is_some_and(|s| (s.offset_x_pt - ox).abs() > 0.5 || (s.offset_y_pt - oy).abs() > 0.5)
        };
        if moved {
            sync_live_pdf_from_session(editor, cx);
        } else {
            cx.notify();
        }
        return;
    }
    if let Some(state) = editor.format_state::<State>() {
        let mut guard = state.viewer.lock().expect("pdf viewer lock");
        if guard.selection.is_some_and(|s| s.anchor == s.focus) {
            guard.selection = None;
        }
    }
    cx.notify();
}

fn bar_style() -> gpui_kit::Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .px(px(8.0))
        .py(px(6.0))
        .rounded(px(6.0))
        .bg(rgb(0xffffff))
        .border_1()
        .border_color(hsla(0.0, 0.0, 0.0, 0.18))
        .shadow_md()
}

/// The search bar over the top right of the pages: the field, the previous and the next place, how many were found, close.
fn find_bar(editor: &SlideEditor, input: &Entity<InputState>, cx: &mut Context<SlideEditor>) -> AnyElement {
    use ibis_office_shell::chrome::{FindNav, action_button, find_nav_button, text_field};
    use ibis_office_shell::i18n::{format, text};
    let (n, current) = find_status(editor).unwrap_or((0, None));
    let status: SharedString = match current {
        Some(i) => format("_pptx.n-of-total", &[("n", &(i + 1)), ("total", &n)]).into(),
        None => format("docx.find.n-results", &[("n", &n)]).into(),
    };
    bar_style()
        .id("pdf-find-bar")
        .absolute()
        .top(px(12.0))
        .right(px(24.0))
        .child(text_field(input).width(px(220.0)).select_on_focus())
        .child(find_nav_button("pdf-find-previous", FindNav::Previous).on_click(cx.listener(|e, _, _, cx| find_step(e, false, cx))))
        .child(find_nav_button("pdf-find-next", FindNav::Next).on_click(cx.listener(|e, _, _, cx| find_step(e, true, cx))))
        .child(div().text_size(px(12.0)).child(status))
        .child(action_button("pdf-find-close").small().label(text("_shell.close")).on_click(cx.listener(|e, _, window, cx| {
            if let Some(state) = e.format_state_mut::<State>() {
                state.find_open = false;
                let mut guard = state.viewer.lock().expect("pdf viewer lock");
                guard.find_matches.clear();
                guard.find_current = None;
                guard.find_query.clear();
            }
            window.focus(&e.focus_handle, cx);
            cx.notify();
        })))
        .into_any_element()
}

/// The bar at the bottom of the pages where the number of a page is typed: the field, the number of pages, and the button.
fn page_bar(editor: &SlideEditor, input: &Entity<InputState>, cx: &mut Context<SlideEditor>) -> AnyElement {
    use ibis_office_shell::chrome::{action_button, text_field};
    use ibis_office_shell::i18n::{format, text};
    let total = editor.presentation().slides.len();
    bar_style()
        .id("pdf-page-bar")
        .absolute()
        .bottom(px(16.0))
        .left(px(24.0))
        .child(text_field(input).width(px(72.0)).select_on_focus())
        .child(div().text_size(px(12.0)).child(SharedString::from(format("shell.pdf.page-of", &[("total", &total)]))))
        .child(action_button("pdf-page-go").small().label(text("shell.pdf.go")).on_click(cx.listener(|e, _, window, cx| {
            let typed = e.format_state::<State>().map(|s| s.page_input.read(cx).value().to_string()).unwrap_or_default();
            if let Ok(number) = typed.trim().parse::<usize>() {
                go_to_page(e, number.saturating_sub(1), cx);
                if let Some(state) = e.format_state_mut::<State>() {
                    state.page_open = false;
                }
                window.focus(&e.focus_handle, cx);
            }
            cx.notify();
        })))
        .into_any_element()
}
