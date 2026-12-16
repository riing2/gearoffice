// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! GearOffice AI: Secure Client-Server Proxy Chat Pane powered by Google Gemini API.
//!
//! Architecture & Security:
//! - Access Key Gatekeeper: checks RAM `AuthState` (`Arc<RwLock<AuthState>>`) and
//!   Windows Credential Manager (`GearOffice-AI`). Unauthenticated users must enter
//!   a valid server-issued Access Key (`POST /api/auth/verify-key`).
//! - Zero third-party API keys in `GearOffice.exe`: all chat/command requests route
//!   through `POST /api/v1/gemini/chat` with `Authorization: Bearer <jwt_token>` over
//!   HTTPS (TLS 1.3) and stream Server-Sent Events (SSE) in real time via `cx.spawn`.
//! - Automatic `401 Unauthorized` handling wipes RAM JWT & Windows Credential Manager
//!   and immediately returns the UI to the Access Key Gatekeeper.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use ibis_doc_service::agent::{
    self, ActionExecutionRecord, AgentConfig, AgentController, AgentLifecycleState, AgentPhase,
    ConversationMemory, DEFAULT_MAX_AGENT_STEPS, DocumentContext, ExecutionStatus,
    PermissionPolicy, PostconditionReport, RuntimeEnvironmentContext, ToolCallRequest,
};
use ibis_doc_service::gear_ai::{
    AdaptiveTier, EngineKind, GearAiRouter,
    spreadsheet::context::SpreadsheetContextSnapshot,
    spreadsheet::prompts::SpreadsheetTaskKind,
    spreadsheet::tools::SpreadsheetToolRegistry,
    spreadsheet::verify::SpreadsheetVerificationEngine,
    writer::context::WriterContextSnapshot,
    writer::prompts::WriterOperationScope,
    writer::tools::WriterToolRegistry,
    writer::verify::WriterVerificationEngine,
};
use ibis_doc_service::privacy::{
    self, DocumentClassification, OutboundDecision, PrivacyMode, PrivacyPolicy,
};
use ibis_formats::Kind;

use crate::ai_auth::{
    self, ChatHistoryMessage, GeminiChatPayload, PROXY_URL_SETTING_KEY, ProxyError, StreamEvent,
    ValidatedAiCommand,
};
use crate::chrome::SidebarPanel;
use crate::design_system::GearTheme;
use crate::editor::SlideEditor;
use crate::format::with_format;
use crate::icons::Material;

/// Minimum width when opening the AI pane.
const AI_PANE_WIDTH: f32 = 380.0;
/// Maximum document selection characters sent per request (OWASP payload safeguard).
const MAX_CONTEXT_CHARS: usize = 16_000;

fn finish_close(visible: bool, current: u64, scheduled: u64) -> bool {
    !visible && current == scheduled
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiAction {
    Ask,
    Summarize,
    KeyPoints,
    ExpandWithSources,
    Rewrite,
}

impl AiAction {
    fn id(self) -> &'static str {
        match self {
            AiAction::Ask => "ask",
            AiAction::Summarize => "summarize",
            AiAction::KeyPoints => "key_points",
            AiAction::ExpandWithSources => "expand_with_sources",
            AiAction::Rewrite => "rewrite",
        }
    }

    fn label(self) -> &'static str {
        match self {
            AiAction::Ask => "Hỏi AI",
            AiAction::Summarize => "Tóm tắt",
            AiAction::KeyPoints => "Ý chính",
            AiAction::ExpandWithSources => "Mở rộng",
            AiAction::Rewrite => "Viết lại",
        }
    }

    fn default_prompt_for(self, kind: Kind) -> &'static str {
        match (self, kind) {
            (AiAction::Ask, _) => "",
            (AiAction::Summarize, Kind::Workbook) => {
                "Hãy phân tích cấu trúc, kiểu dữ liệu, thống kê chính và phát hiện các bất thường (ô trống, lỗi công thức, dòng trùng) của bảng tính hiện tại."
            }
            (AiAction::KeyPoints, Kind::Workbook) => {
                "Hãy kiểm tra và liệt kê chi tiết các dòng dữ liệu bị trùng lặp trong bảng tính hiện tại bằng công cụ phân tích cục bộ."
            }
            (AiAction::Rewrite, Kind::Workbook) => {
                "Hãy chuẩn hóa khoảng trắng thừa và định dạng dữ liệu sạch sẽ trực tiếp trên bảng tính hiện tại (giữ nguyên toàn bộ công thức)."
            }
            (AiAction::ExpandWithSources, Kind::Workbook) => {
                "Hãy phân tích bảng tính và đề xuất hoặc áp dụng công thức tổng hợp/thống kê phù hợp trực tiếp cho dữ liệu hiện tại."
            }
            (AiAction::Summarize, Kind::Presentation) => {
                "Hãy đọc toàn bộ các slide và tóm tắt ngắn gọn cấu trúc, nội dung chính của bài trình chiếu."
            }
            (AiAction::KeyPoints, Kind::Presentation) => {
                "Hãy thêm ghi chú thuyết trình (Speaker Notes) ngắn gọn, chuyên nghiệp trực tiếp cho slide đang mở."
            }
            (AiAction::Rewrite, Kind::Presentation) => {
                "Hãy tối ưu, rút gọn và chỉnh sửa nội dung văn bản trên slide đang mở cho súc tích, chuyên nghiệp hơn trực tiếp trên slide."
            }
            (AiAction::ExpandWithSources, Kind::Presentation) => {
                "Hãy tạo thêm 1 slide tóm tắt kết luận phù hợp với nội dung bài trình chiếu hiện tại."
            }
            (AiAction::Summarize, _) => "Hãy tóm tắt ngắn gọn, rõ ràng các ý chính của văn bản này.",
            (AiAction::KeyPoints, _) => "Hãy liệt kê các điểm chính quan trọng nhất của văn bản này dạng gạch đầu dòng ngắn gọn.",
            (AiAction::ExpandWithSources, _) => "Hãy mở rộng và bổ sung lập luận, chi tiết rõ ràng hơn cho nội dung văn bản hiện tại.",
            (AiAction::Rewrite, _) => "Hãy chỉnh sửa và viết lại văn bản cho mạch lạc, chuyên nghiệp hơn và tự động áp dụng chỉnh sửa trực tiếp vào tài liệu.",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            AiAction::Ask => "send",
            AiAction::Summarize => "notes",
            AiAction::KeyPoints => "checklist",
            AiAction::ExpandWithSources => "language",
            AiAction::Rewrite => "auto_fix_high",
        }
    }
}

#[derive(Clone)]
pub struct AiEditPreview {
    pub before_flow: std::sync::Arc<ibis_doc_model::FlowDocument>,
    pub after_flow: std::sync::Arc<ibis_doc_model::FlowDocument>,
    pub showing_after: bool,
}

/// Settings key for persisted AI privacy mode (`upgrade.md` §24).
const PRIVACY_MODE_SETTING_KEY: &str = "ai.privacy_mode";

#[derive(Clone, Debug)]
pub struct AiExecutedAction {
    pub tool: String,
    pub friendly_name: String,
    pub summary: String,
    pub succeeded: bool,
    pub is_edit: bool,
    pub duration_ms: u64,
    pub scope: Option<String>,
}

/// Structured legal citation card displayed separately from the official document body (`upgrade.md` §20).
#[derive(Clone, Debug)]
pub struct AiCitationCard {
    pub so_ky_hieu: String,
    pub ten_van_ban: String,
    pub co_quan_ban_hanh: String,
    pub ngay_hieu_luc: String,
    pub status_code: String,
    pub status_label: String,
    pub nguon_chinh_thuc: String,
    pub url_chinh_thuc: String,
    pub dieu_khoan: Option<String>,
    pub warning: Option<String>,
}

#[derive(Clone)]
pub struct AiMessage {
    pub from_user: bool,
    pub text: String,
    pub revealed_chars: usize,
    pub revealing: bool,
    pub note: Option<String>,
    pub error: bool,
    pub streaming: bool,
    pub pending_command: Option<ValidatedAiCommand>,
    pub edit_preview: Option<AiEditPreview>,
    pub executed_actions: Vec<AiExecutedAction>,
    pub citations: Vec<AiCitationCard>,
    pub warnings: Vec<String>,
    pub can_undo_turn: bool,
    pub undone: bool,
    /// Codex-inspired collapsible processing details (DEFAULT: `false` = collapsed, `upgrade.md` §10).
    pub process_expanded: bool,
    /// Collapsible legal citations panel (DEFAULT: `false` = collapsed, `upgrade.md` §20).
    pub citations_expanded: bool,
    /// Real measured total processing duration in milliseconds (never fabricated).
    pub total_duration_ms: u64,
    /// True when `legal_review_document` found safe auto-fixable formatting violations.
    pub has_autofixable_legal: bool,
    /// Real outcome badge (`Hoàn thành`, `Có cảnh báo`, `Đã dừng`, `Lỗi`).
    pub status_badge: Option<String>,
    /// Clickable page citations for GearAI PDF Intelligence (`[Trang N]` → jump & highlight).
    pub pdf_citations: Vec<crate::format::PdfCitationLink>,
    /// Optional TSV metrics table extracted from PDF for one-click Excel (.xlsx) export.
    pub pdf_export_tsv: Option<String>,
}

pub struct AiPanel {
    pub visible: bool,
    pub(crate) closing: bool,
    transition: u64,
    pub input: Entity<TextareaState>,
    pub access_key_input: Entity<InputState>,
    pub messages: Vec<AiMessage>,
    pub busy: bool,
    pub agent_phase: Option<AgentPhase>,
    pub live_reasoning_summary: Option<String>,
    pub cancel_flag: Option<Arc<AtomicBool>>,
    /// Authoritative active turn identifier: every streamed delta, tool batch, and commit
    /// MUST match `active_turn_id` so a cancelled or superseded turn can never leak into a new chat.
    pub active_turn_id: Option<gear_ai_ui::TurnId>,
    pub verifying_key: bool,
    pub auth_error: Option<String>,
    pub preferred_mode: Option<String>,
    pub grounding: bool,
    pub privacy_mode: PrivacyMode,
    pub debug_mode: bool,
    pub active_document_id: String,
    /// Per-document isolated UI conversation history so switching tabs preserves Writer & Spreadsheet chats separately (§3 & §30).
    pub document_conversations: HashMap<String, Vec<AiMessage>>,
    pub conversation_memory: ConversationMemory,
    pub context_label: String,
    pub attached_context: String,
    pub uploaded_doc_name: Option<String>,
    pub uploaded_doc_text: String,
    pub queued_messages: Vec<String>,
    /// GearAI PDF Intelligence: active query scope (`"whole" | "page" | "selection" | "jurisdiction"`).
    pub pdf_scope: &'static str,
    /// GearAI PDF Intelligence: persisted Administrative Jurisdiction Profile (commune/ward) input.
    pub pdf_commune_input: Entity<InputState>,
    /// GearAI PDF Intelligence: province/aliases/former-names persisted in settings.
    pub pdf_province: String,
    pub pdf_aliases: String,
    pub pdf_former_names: String,
    /// GearAI PDF Intelligence: cached status summary of the currently open PDF index.
    pub pdf_index_status: Option<String>,
    /// GearAI Writer Administrative Intelligence: persisted Agency Profile (Hồ sơ cơ quan).
    pub writer_org_input: Entity<InputState>,
    pub writer_location: String,
    pub writer_formatting_mode: ibis_doc_service::admin_templates::FormattingMode,
    /// Pending Writer template replacement preview (requires explicit confirmation when doc has content).
    pub writer_pending_replace: Option<PendingWriterTemplate>,
    /// Compact `⋯` overflow menu state for GearAI Writer (houses Basic/VIP/ProMax, agency input, templates & API).
    pub writer_menu_open: bool,
    /// Unified bottom composer `+` actions/templates popover state (shared across Word, Excel, PowerPoint & PDF).
    pub composer_actions_open: bool,
    /// Unified bottom composer inline Model/Mode picker popover state (shared across all 4 apps).
    pub composer_model_menu_open: bool,
    /// Liquid Glass `[Tự động ▾]` Skill Engine picker popover state (GearAI Skill Engine 1.0).
    pub composer_skill_menu_open: bool,
    /// GearSheet Skills 1.0 execution mode chip (`Auto | GearEngine | AI`).
    pub sheet_exec_mode: gear_ai_spreadsheet::SheetExecutionMode,
    /// Pending destructive Spreadsheet native preview bound to authoritative
    /// `(workbook_id, sheet_id, revision, turn_id, plan_id, dedupe_plan)` (GearSheet Skills 1.1 P0.3).
    pub pending_sheet_preview: Option<PendingSheetPreview>,
    /// Pure render-layer Word reveal animation counter (NEVER mutates `FlowDocument`!).
    pub word_reveal_seq: u64,
    /// Authoritative modular `gear-ai-ui` ChatStore (stable TurnId/MessageId/StepId + incremental Markdown).
    pub chat_store: gear_ai_ui::ChatStore,
    /// True when the user manually scrolled up to read earlier messages (pauses auto-scroll).
    pub user_scrolled_up: bool,
    /// True when new streaming deltas arrived while `user_scrolled_up == true` (shows "Về tin nhắn mới").
    pub has_unread_below: bool,
    /// Previous known scroll `max_offset().y` so content growth is NEVER mistaken for user scroll-up.
    pub last_known_max_y: f32,
    /// Post-layout bottom-snap ticks remaining so newly rendered bubbles always scroll 100% to the bottom.
    pub pending_scroll_bottom_ticks: u8,
    _subscriptions: Vec<Subscription>,
}

impl AiPanel {
    /// Resolves a message strictly within `doc_id`'s isolated thread (NEVER mutates another tab's chat
    /// if the user switched documents mid-stream!).
    pub fn message_for_doc_mut(&mut self, doc_id: &str, idx: usize) -> Option<&mut AiMessage> {
        if self.active_document_id == doc_id {
            self.messages.get_mut(idx)
        } else {
            self.document_conversations
                .get_mut(doc_id)
                .and_then(|msgs| msgs.get_mut(idx))
        }
    }
}

#[derive(Clone, Debug)]
pub struct PendingSheetPreview {
    pub workbook_id: String,
    pub sheet_id: String,
    /// Authoritative content + undo/redo revision digest captured at preview creation time.
    pub revision: String,
    pub turn_id: gear_ai_ui::TurnId,
    pub plan_id: String,
    pub summary_vi: String,
    pub command: gear_ai_spreadsheet::NativeSheetCommand,
    /// For `spreadsheet.remove_duplicates`, holds the EXACT verified `DedupeScanResult`
    /// so Confirm commits the exact duplicate row IDs & movement map without re-scanning.
    pub dedupe_plan: Option<ibis_doc_service::sheet_dispatcher::DedupeScanResult>,
}

#[derive(Clone, Debug)]
pub struct PendingWriterTemplate {
    pub doc_type: ibis_doc_service::structured_doc::DocType,
    pub topic: Option<String>,
    pub label_vi: String,
    pub preview_summary: String,
}

fn kind_str(kind: Kind) -> &'static str {
    match kind {
        Kind::Document => "docx",
        Kind::Workbook => "xlsx",
        Kind::Presentation => "pptx",
        Kind::Pdf => "pdf",
    }
}

fn word_count(text: &str) -> usize {
    text.split_whitespace().count()
}

fn clip_chars(text: String) -> String {
    if text.chars().count() <= MAX_CONTEXT_CHARS {
        text
    } else {
        text.chars().take(MAX_CONTEXT_CHARS).collect()
    }
}

impl SlideEditor {
    pub(crate) fn reveal_format_pane(&mut self) {
        if let Some(ai) = self.ai.as_mut() {
            ai.visible = false;
            ai.closing = false;
            ai.transition = ai.transition.wrapping_add(1);
        }
        self.sidebar_open = true;
    }

    pub(crate) fn hide_ai_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ai) = self.ai.as_mut() else { return };
        ai.visible = false;
        ai.closing = !GearTheme::effective_reduce_motion(cx.reduce_motion());
        ai.transition = ai.transition.wrapping_add(1);
        let transition = ai.transition;
        self.sidebar_open = ai.closing;
        self.focus_handle.focus(window, cx);
        cx.notify();
        window.refresh();
        if !ai.closing {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(240)).await;
            let _ = this.update(cx, |this, cx| {
                if this.ai.as_ref().is_some_and(|ai| finish_close(ai.visible, ai.transition, transition)) {
                    if let Some(ai) = this.ai.as_mut() {
                        ai.closing = false;
                    }
                    this.sidebar_open = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn toggle_ai_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ai.as_ref().is_some_and(|ai| ai.visible) {
            self.hide_ai_panel(window, cx);
            return;
        }
        if let Some(ai) = self.ai.as_mut() {
            ai.visible = true;
            ai.closing = false;
            ai.transition = ai.transition.wrapping_add(1);
            self.sidebar_open = true;
            self.sidebar_width = self.sidebar_width.max(AI_PANE_WIDTH);
            let is_authed = ai_auth::global_auth().read().is_ok_and(|g| g.is_authenticated());
            let has_saved_key = is_authed || (ai.auth_error.is_none() && ai_auth::has_stored_access_key());
            if has_saved_key {
                ai.input.update(cx, |i, cx| i.focus(window, cx));
            } else {
                ai.access_key_input.update(cx, |i, cx| i.focus(window, cx));
            }
            let (ctx_text, ctx_label) = self.ai_context(window, cx);
            if let Some(ai) = self.ai.as_mut() {
                ai.attached_context = ctx_text;
                ai.context_label = ctx_label;
            }
            cx.notify();
            window.refresh();
            if !is_authed {
                self.ai_try_auto_unlock(cx);
            }
            return;
        }

        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 5)
                .placeholder("Hỏi GearAI…")
        });
        let sub_chat = cx.subscribe_in(&input, window, |this, input, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { secondary, .. } = event {
                if *secondary {
                    // Ctrl+Enter inserts a newline.
                    input.update(cx, |i, cx| i.insert("\n", window, cx));
                } else {
                    // Enter sends immediately.
                    let text = input.read(cx).value().trim().to_string();
                    if !text.is_empty() {
                        this.ai_send(AiAction::Ask, text, window, cx);
                    } else {
                        input.update(cx, |i, cx| i.set_value("", window, cx));
                    }
                }
            }
        });

        let access_key_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Nhập Access Key của bạn…")
                .masked(true)
        });
        let sub_key = cx.subscribe_in(&access_key_input, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.ai_verify_key_submit(window, cx);
            }
        });

        let is_authed = ai_auth::global_auth().read().is_ok_and(|g| g.is_authenticated());
        let has_saved_key = is_authed || ai_auth::has_stored_access_key();
        if has_saved_key {
            input.update(cx, |i, cx| i.focus(window, cx));
        } else {
            access_key_input.update(cx, |i, cx| i.focus(window, cx));
        }

        let saved_commune = crate::settings::get("pdf_ai.commune")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Xã Giao Thủy".to_string());
        let saved_province = crate::settings::get("pdf_ai.province")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Tỉnh Ninh Bình".to_string());
        let saved_aliases = crate::settings::get("pdf_ai.aliases").unwrap_or_default();
        let saved_former = crate::settings::get("pdf_ai.former_names").unwrap_or_default();
        let pdf_commune_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx)
                .placeholder("VD: Xã Giao Thủy");
            st.set_value(saved_commune.clone(), window, cx);
            st
        });
        let sub_commune = cx.subscribe_in(&pdf_commune_input, window, |_this, input, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change | InputEvent::PressEnter { .. } | InputEvent::Blur) {
                let val = input.read(cx).value().trim().to_string();
                crate::settings::set("pdf_ai.commune", &val);
            }
        });

        let saved_writer_org = crate::settings::get("writer_ai.issuing_org")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "ỦY BAN NHÂN DÂN XÃ GIAO THỦY".to_string());
        let saved_writer_loc = crate::settings::get("writer_ai.location")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Giao Thủy".to_string());
        let saved_writer_mode = crate::settings::get("writer_ai.formatting_mode")
            .map(|k| ibis_doc_service::admin_templates::FormattingMode::from_key(&k))
            .unwrap_or(ibis_doc_service::admin_templates::FormattingMode::Nd30Strict);
        let writer_org_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("VD: ỦY BAN NHÂN DÂN XÃ GIAO THỦY");
            st.set_value(saved_writer_org.clone(), window, cx);
            st
        });
        let sub_writer_org = cx.subscribe_in(&writer_org_input, window, |_this, input, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change | InputEvent::PressEnter { .. } | InputEvent::Blur) {
                let val = input.read(cx).value().trim().to_string();
                crate::settings::set("writer_ai.issuing_org", &val);
            }
        });

        let (initial_context, initial_label) = self.ai_context(window, cx);
        let saved_privacy = crate::settings::get(PRIVACY_MODE_SETTING_KEY)
            .map(|k| PrivacyMode::from_key(&k))
            .unwrap_or(PrivacyMode::Standard);
        self.ai = Some(AiPanel {
            visible: true,
            closing: false,
            transition: 0,
            input,
            access_key_input,
            messages: Vec::new(),
            busy: false,
            agent_phase: None,
            live_reasoning_summary: None,
            cancel_flag: None,
            active_turn_id: None,
            verifying_key: false,
            auth_error: None,
            preferred_mode: None,
            grounding: false,
            privacy_mode: saved_privacy,
            debug_mode: false,
            active_document_id: format!("live-{}", self.closed),
            document_conversations: HashMap::new(),
            conversation_memory: ConversationMemory::new(format!("live-{}", self.closed)),
            context_label: initial_label,
            attached_context: initial_context,
            uploaded_doc_name: None,
            uploaded_doc_text: String::new(),
            queued_messages: Vec::new(),
            pdf_scope: "whole",
            pdf_commune_input,
            pdf_province: saved_province,
            pdf_aliases: saved_aliases,
            pdf_former_names: saved_former,
            pdf_index_status: None,
            writer_org_input,
            writer_location: saved_writer_loc,
            writer_formatting_mode: saved_writer_mode,
            writer_pending_replace: None,
            writer_menu_open: false,
            composer_actions_open: false,
            composer_model_menu_open: false,
            composer_skill_menu_open: false,
            sheet_exec_mode: gear_ai_spreadsheet::SheetExecutionMode::Auto,
            pending_sheet_preview: None,
            word_reveal_seq: 0,
            chat_store: gear_ai_ui::ChatStore::new(),
            user_scrolled_up: false,
            has_unread_below: false,
            last_known_max_y: 0.0,
            pending_scroll_bottom_ticks: 0,
            _subscriptions: vec![sub_chat, sub_key, sub_commune, sub_writer_org],
        });
        self.sidebar_open = true;
        self.sidebar_width = self.sidebar_width.max(AI_PANE_WIDTH);
        cx.notify();

        if !is_authed {
            self.ai_try_auto_unlock(cx);
        }
    }

    /// Silently checks Windows Credential Manager (`GearOffice-AI`) for a stored Access Key
    /// and exchanges it for a short-lived RAM JWT via `POST /api/auth/verify-key`.
    fn ai_try_auto_unlock(&mut self, cx: &mut Context<Self>) {
        if self.ai.as_ref().is_none_or(|ai| ai.verifying_key) {
            return;
        }
        let Some(stored_key) = ai_auth::load_access_key() else {
            return;
        };
        let proxy_url = ai_auth::DEFAULT_PROXY_BASE_URL.to_string();
        if let Some(ai) = self.ai.as_mut() {
            ai.verifying_key = true;
            ai.auth_error = None;
        }
        cx.notify();

        let task = cx.background_executor().spawn(async move {
            let res = ai_auth::verify_access_key(&proxy_url, &stored_key);
            (proxy_url, res)
        });
        cx.spawn(async move |this, cx| {
            let (proxy_url, result) = task.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(ai) = this.ai.as_mut() {
                    ai.verifying_key = false;
                    match result {
                        Ok(resp) => {
                            let tier = resp.tier.unwrap_or_else(|| "basic".to_string());
                            if let Ok(mut guard) = ai_auth::global_auth().write() {
                                guard.set_session(resp.jwt_token, resp.expires_at, proxy_url, tier, resp.plan);
                            }
                            ai.auth_error = None;
                        }
                        Err(ProxyError::Unauthorized(msg)) => {
                            ai_auth::revoke_session();
                            ai.auth_error = Some(msg);
                        }
                        Err(err) => {
                            ai.auth_error = Some(err.to_string());
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Submits the Access Key entered in the GPUI Gatekeeper view to `POST /api/auth/verify-key`.
    /// On success, saves the Access Key in Windows Credential Manager (`GearOffice-AI`) and
    /// stores the short-lived JWT strictly in RAM (`Arc<RwLock<AuthState>>`).
    pub(crate) fn ai_verify_key_submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ai) = self.ai.as_mut() else { return };
        if ai.verifying_key {
            return;
        }
        let proxy_url = ai_auth::DEFAULT_PROXY_BASE_URL.to_string();
        let access_key = ai.access_key_input.read(cx).value().trim().to_string();
        if access_key.is_empty() {
            ai.auth_error = Some("Vui lòng nhập Access Key để mở khóa GearOffice AI.".into());
            cx.notify();
            return;
        }
        ai.verifying_key = true;
        ai.auth_error = None;
        // Clear masked input field from UI immediately after reading into memory.
        ai.access_key_input.update(cx, |i, cx| i.set_value("", window, cx));
        cx.notify();

        let task = cx.background_executor().spawn(async move {
            let res = ai_auth::verify_access_key(&proxy_url, &access_key);
            (proxy_url, access_key, res)
        });
        cx.spawn(async move |this, cx| {
            let (proxy_url, access_key, result) = task.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(ai) = this.ai.as_mut() {
                    ai.verifying_key = false;
                    match result {
                        Ok(resp) => {
                            // Persist ONLY the non-sensitive proxy URL in settings.
                            crate::settings::set(PROXY_URL_SETTING_KEY, &proxy_url);
                            // Persist Access Key encrypted in Windows Credential Manager (never plaintext).
                            if let Err(vault_err) = ai_auth::save_access_key(&access_key) {
                                ai.auth_error = Some(vault_err);
                            } else {
                                ai.auth_error = None;
                            }
                            let tier = resp.tier.unwrap_or_else(|| "basic".to_string());
                            if let Ok(mut guard) = ai_auth::global_auth().write() {
                                guard.set_session(resp.jwt_token, resp.expires_at, proxy_url, tier, resp.plan);
                            }
                        }
                        Err(ProxyError::Unauthorized(msg)) => {
                            ai_auth::revoke_session();
                            ai.auth_error = Some(msg);
                        }
                        Err(err) => {
                            ai.auth_error = Some(err.to_string());
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Revokes the active JWT session and deletes the Access Key from Windows Credential Manager.
    pub(crate) fn ai_sign_out(&mut self, cx: &mut Context<Self>) {
        ai_auth::revoke_session();
        if let Some(ai) = self.ai.as_mut() {
            ai.busy = false;
            ai.messages.clear();
            ai.auth_error = None;
        }
        self.set_status("Signed out of GearOffice AI. Access Key removed from Windows Credential Manager.".into(), cx);
        cx.notify();
    }

    /// Extracts plain text from any loaded `ibis_doc_model::Presentation` (Word, Excel, PowerPoint).
    fn extract_presentation_text(pres: &ibis_doc_model::Presentation) -> Option<String> {
        use ibis_doc_model::{Block, CellValue, ShapeKind};

        let mut out = String::new();

        // 1. Word (.docx / FlowDocument)
        if let Some(flow) = pres.flow.as_deref() {
            fn collect_blocks(blocks: &[Block], out: &mut String) {
                for block in blocks {
                    if out.len() > MAX_CONTEXT_CHARS * 4 {
                        return;
                    }
                    match block {
                        Block::Paragraph(p) => {
                            let line = p.text();
                            let trimmed = line.trim();
                            if !trimmed.is_empty() {
                                if !out.is_empty() {
                                    out.push('\n');
                                }
                                out.push_str(trimmed);
                            }
                        }
                        Block::Table(t) => {
                            for row in &t.rows {
                                let cells: Vec<String> = row
                                    .cells
                                    .iter()
                                    .map(|c| {
                                        let mut cell_txt = String::new();
                                        collect_blocks(&c.blocks, &mut cell_txt);
                                        cell_txt.replace('\n', " ")
                                    })
                                    .collect();
                                let row_line = cells.join("\t");
                                if !row_line.trim().is_empty() {
                                    if !out.is_empty() {
                                        out.push('\n');
                                    }
                                    out.push_str(&row_line);
                                }
                            }
                        }
                    }
                }
            }
            collect_blocks(&flow.body, &mut out);
            if !out.trim().is_empty() {
                return Some(out);
            }
        }

        // 2. Excel (.xlsx / Sheets stored as ShapeKind::Sheet on slides)
        if pres.workbook.is_some() {
            for (idx, slide) in pres.slides.iter().enumerate() {
                let Some(sheet) = slide.shapes.iter().find_map(|sh| match &sh.kind {
                    ShapeKind::Sheet(s) => Some(s.as_ref()),
                    _ => None,
                }) else {
                    continue;
                };
                let mut rows: std::collections::BTreeMap<u32, Vec<(u32, String)>> = std::collections::BTreeMap::new();
                for cell in sheet.cells.iter() {
                    let val = match &cell.value {
                        CellValue::Empty => continue,
                        CellValue::Number(n) => n.to_string(),
                        CellValue::Text(s) => s.clone(),
                        CellValue::Bool(b) => if *b { "TRUE".into() } else { "FALSE".into() },
                        CellValue::Error(e) => e.to_string(),
                    };
                    if !val.trim().is_empty() {
                        rows.entry(cell.row).or_default().push((cell.column, val));
                    }
                }
                if !rows.is_empty() {
                    if !out.is_empty() {
                        out.push_str("\n\n");
                    }
                    let title = pres
                        .workbook
                        .as_deref()
                        .and_then(|wb| wb.sheets.get(idx))
                        .map(|s| s.name.as_str())
                        .unwrap_or("Sheet");
                    out.push_str(&format!("[{title}]\n"));
                    for (_, mut cols) in rows {
                        cols.sort_by_key(|(c, _)| *c);
                        let line = cols.into_iter().map(|(_, v)| v).collect::<Vec<_>>().join("\t");
                        out.push_str(&line);
                        out.push('\n');
                        if out.len() > MAX_CONTEXT_CHARS * 4 {
                            break;
                        }
                    }
                }
            }
            if !out.trim().is_empty() {
                return Some(out);
            }
        }

        // 3. PowerPoint (.pptx / Slides)
        for (idx, slide) in pres.slides.iter().enumerate() {
            let mut slide_text = String::new();
            for shape in &slide.shapes {
                match &shape.kind {
                    ShapeKind::TextBox(body) => {
                        let t = body.text();
                        if !t.trim().is_empty() {
                            if !slide_text.is_empty() { slide_text.push('\n'); }
                            slide_text.push_str(t.trim());
                        }
                    }
                    ShapeKind::Auto(auto) => {
                        if let Some(body) = &auto.text {
                            let t = body.text();
                            if !t.trim().is_empty() {
                                if !slide_text.is_empty() { slide_text.push('\n'); }
                                slide_text.push_str(t.trim());
                            }
                        }
                    }
                    ShapeKind::Table(table) => {
                        for row in &table.rows {
                            let row_line: Vec<String> = row
                                .cells
                                .iter()
                                .map(|c| c.text.text().trim().replace('\n', " "))
                                .collect();
                            let joined = row_line.join("\t");
                            if !joined.trim().is_empty() {
                                if !slide_text.is_empty() { slide_text.push('\n'); }
                                slide_text.push_str(&joined);
                            }
                        }
                    }
                    _ => {}
                }
            }
            if !slide_text.is_empty() {
                if !out.is_empty() { out.push_str("\n\n"); }
                out.push_str(&format!("[Slide {}]\n{}", idx + 1, slide_text));
            }
        }
        if !out.trim().is_empty() {
            return Some(out);
        }

        None
    }

    /// Extracts plain text from the currently open document (Word, Excel, PowerPoint)
    /// so GearOffice AI can read and summarize it automatically even without a manual selection.
    fn extract_open_document_text(&self) -> Option<String> {
        Self::extract_presentation_text(self.presentation())
    }

    /// Opens a file picker (`+` button) to attach a second document (`.docx`, `.docm`, `.doc`, `.txt`, `.md`, `.xlsx`, `.pptx`)
    /// for side-by-side comparison, sequential smart merging, or appending into the active Word document.
    pub(crate) fn ai_pick_upload_document(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(not(target_family = "wasm"))]
        {
            let picked = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                extensions: vec![
                    "docx".into(),
                    "docm".into(),
                    "doc".into(),
                    "txt".into(),
                    "md".into(),
                    "xlsx".into(),
                    "pptx".into(),
                ],
                multiple: false,
                prompt: Some("Chọn văn bản tải lên để đối chiếu / gộp / nối".into()),
            });
            cx.spawn_in(window, async move |this, cx| {
                let Ok(Ok(Some(paths))) = picked.await else { return };
                let Some(path) = paths.into_iter().next() else { return };
                let file_name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "document".to_string());
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let extracted = cx
                    .background_executor()
                    .spawn(async move {
                        let bytes = std::fs::read(&path).map_err(|e| format!("Không đọc được tệp: {e}"))?;
                        if ext == "txt" || ext == "md" || ext == "csv" {
                            let s = String::from_utf8_lossy(&bytes).into_owned();
                            if s.trim().is_empty() {
                                return Err("Tệp tải lên không có nội dung văn bản.".to_string());
                            }
                            return Ok(s);
                        }
                        let opened = ibis_formats::open(bytes)
                            .map_err(|e| format!("Không thể đọc định dạng tệp này: {e}"))?;
                        SlideEditor::extract_presentation_text(&opened.presentation)
                            .ok_or_else(|| "Không tìm thấy nội dung văn bản trong tệp tải lên.".to_string())
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    match extracted {
                        Ok(text) => {
                            let words = word_count(&text);
                            if let Some(ai) = this.ai.as_mut() {
                                ai.uploaded_doc_name = Some(file_name.clone());
                                ai.uploaded_doc_text = clip_chars(text);
                            }
                            this.set_status(
                                format!("Đã đính kèm văn bản thứ 2: {file_name} ({words} từ)"),
                                cx,
                            );
                        }
                        Err(err) => {
                            this.set_status(err, cx);
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        #[cfg(target_family = "wasm")]
        {
            let _ = window;
            self.set_status("Tải tệp lên chưa hỗ trợ trên trình duyệt.".into(), cx);
        }
    }

    fn ai_context(&mut self, window: &mut Window, cx: &mut Context<Self>) -> (String, String) {
        if self.kind() == Kind::Workbook {
            let pres = self.presentation();
            let active_idx = pres
                .slides
                .iter()
                .position(|s| s.id == self.current_slide)
                .unwrap_or(0);
            let sheet_name = pres
                .slides
                .get(active_idx)
                .and_then(|s| s.name.clone())
                .or_else(|| pres.workbook.as_deref().and_then(|wb| wb.sheets.get(active_idx)).map(|s| s.name.clone()))
                .unwrap_or_else(|| format!("Sheet{}", active_idx + 1));
            let (rows, cols) = pres
                .slides
                .get(active_idx)
                .and_then(|slide| {
                    slide.shapes.iter().find_map(|sh| match &sh.kind {
                        ibis_doc_model::ShapeKind::Sheet(s) => Some(s.as_ref()),
                        _ => None,
                    })
                })
                .map(|sheet| {
                    let (mut max_r, mut max_c, mut any) = (0u32, 0u32, false);
                    for c in &sheet.cells {
                        if !matches!(c.value, ibis_doc_model::CellValue::Empty) || c.formula.is_some() {
                            any = true;
                            max_r = max_r.max(c.row);
                            max_c = max_c.max(c.column);
                        }
                    }
                    if any { (max_r + 1, max_c + 1) } else { (0, 0) }
                })
                .unwrap_or((0, 0));
            let sel_label = with_format!(self, active_selection_summary(self))
                .and_then(|(cell, range)| range.or(cell));
            let label = match (rows > 0, sel_label) {
                (true, Some(r)) => format!("{sheet_name} · {rows} dòng × {cols} cột ({r})"),
                (true, None) => format!("{sheet_name} · {rows} dòng × {cols} cột"),
                (false, Some(r)) => format!("{sheet_name} · Trống ({r})"),
                (false, None) => format!("{sheet_name} · Bảng tính trống"),
            };
            let text = self.extract_open_document_text().unwrap_or_default();
            return (clip_chars(text), label);
        }

        let selected = with_format!(self, selected_text_range(self, false, window, cx))
            .filter(|s| !s.range.is_empty())
            .and_then(|s| {
                let mut adjusted = None;
                with_format!(self, text_for_range(self, s.range.clone(), &mut adjusted, window, cx))
            })
            .filter(|t| !t.trim().is_empty());
        if let Some(text) = selected {
            let label = format!("Selection · {} words", word_count(&text));
            return (clip_chars(text), label);
        }
        if let Some(doc_text) = self.extract_open_document_text() {
            let label = format!("Document · {} words", word_count(&doc_text));
            return (clip_chars(doc_text), label);
        }
        (String::new(), "Văn bản đang mở".into())
    }

    fn ai_attach_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (context, label) = self.ai_context(window, cx);
        if let Some(ai) = self.ai.as_mut() {
            if context.is_empty() {
                ai.attached_context.clear();
                ai.context_label = "Văn bản đang mở".into();
            } else {
                ai.context_label = label;
                ai.attached_context = context;
            }
        }
        cx.notify();
    }

    /// Captures live `DocumentContext` from the open `SlideEditor` (Writer, Spreadsheet, Presentation, PDF)
    /// including real OS date/time/timezone/locale and active cursor/selection range.
    fn ai_capture_document_context(
        &mut self,
        prompt_hint: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (DocumentContext, String, String) {
        let kind = self.kind();
        let file_name = self.file_name.as_deref().unwrap_or("Tài liệu hiện tại").to_string();
        let read_only = self.is_modify_locked()
            || self.is_jtd_read_only()
            || self.document.is_read_only()
            || kind == Kind::Pdf;
        let dirty = self.document.is_dirty();

        let active_sheet = if kind == Kind::Workbook {
            self.presentation()
                .slides
                .iter()
                .enumerate()
                .find(|(_, s)| s.id == self.current_slide)
                .map(|(idx, s)| {
                    s.name
                        .clone()
                        .or_else(|| {
                            self.presentation()
                                .workbook
                                .as_deref()
                                .and_then(|wb| wb.sheets.get(idx))
                                .map(|ws| ws.name.clone())
                        })
                        .unwrap_or_else(|| format!("Sheet{}", idx + 1))
                })
        } else {
            None
        };
        let active_slide = if kind == Kind::Presentation {
            self.presentation()
                .slides
                .iter()
                .position(|s| s.id == self.current_slide)
                .map(|i| i + 1)
        } else {
            None
        };
        let selected_shape_id = self.selection.map(|s| s.0);
        let (cursor_position, selected_range) = with_format!(self, active_selection_summary(self))
            .unwrap_or((None, None));

        let (fresh_context, fresh_label) = self.ai_context(window, cx);
        let (base_context, base_label) = if !fresh_context.is_empty() {
            if let Some(ai) = self.ai.as_mut() {
                ai.attached_context = fresh_context.clone();
                ai.context_label = fresh_label.clone();
            }
            (fresh_context, fresh_label)
        } else {
            self.ai
                .as_ref()
                .map(|ai| (ai.attached_context.clone(), ai.context_label.clone()))
                .unwrap_or_default()
        };

        let uploaded_pair = self.ai.as_ref().and_then(|ai| {
            let name = ai.uploaded_doc_name.as_ref()?;
            if ai.uploaded_doc_text.trim().is_empty() {
                None
            } else {
                Some((name.clone(), ai.uploaded_doc_text.clone()))
            }
        });

        let selected_text = if base_label.starts_with("Selection") {
            Some(base_context.clone())
        } else {
            None
        };

        let document_summary = summarize_open_presentation(self.presentation(), kind, &base_context);
        let rev_token = format!("u{}-g{}", self.document.undo_len(), self.closed);
        let runtime_env = RuntimeEnvironmentContext::capture_system();

        let ctx = DocumentContext {
            document_id: format!("live-{}", self.closed),
            kind,
            file_name,
            revision: rev_token,
            read_only,
            dirty,
            active_sheet,
            selected_range,
            cursor_position,
            active_slide,
            selected_shape_id,
            selected_text,
            document_summary,
            uploaded_doc_name: uploaded_pair.as_ref().map(|(n, _)| n.clone()),
            uploaded_doc_text: uploaded_pair.as_ref().map(|(_, t)| t.clone()),
            runtime_env,
        };

        let policy = PermissionPolicy::default();
        let mode = agent::detect_intelligence_mode(kind, prompt_hint);
        let mem_ctx = self
            .ai
            .as_ref()
            .map(|ai| ai.conversation_memory.format_for_prompt(&ctx.document_id))
            .filter(|s| !s.is_empty());
        let mut system_context = agent::build_agent_context_prompt_with_memory(
            &ctx,
            agent::global_tool_registry(),
            &policy,
            mode,
            mem_ctx.as_deref(),
        );

        // Structured Document Generation protocol when drafting a new document on a blank Word doc.
        if kind == Kind::Document && base_context.trim().is_empty() {
            system_context.push_str(
                "\n\n[Soạn thảo văn bản Word mới (tài liệu đang TRỐNG — chuẩn Nghị định 30/2020/NĐ-CP):\n\
                 - Ưu tiên gọi `docx_create_structured_document` hoặc xuất JSON chuẩn trong khối ```gearoffice-document\\n{...}\\n``` với schema: {\"doc_type\": \"official_dispatch|decision|decision_with_attachment|personal_application|leave_certificate|invitation|notice|proposal|report|plan|minutes|resolution|introduction_letter|power_of_attorney|appendix|contract|general\", \"font_family\": \"Times New Roman\", \"font_size_pt\": 14.0, \"blocks\": [...]}.\n\
                 - Với Công văn (`official_dispatch`): TUYỆT ĐỐI KHÔNG tạo heading \"CÔNG VĂN\"; đặt trích yếu `V/v ...` vào `national_header.dispatch_subject` (cột trái dưới Số/ký hiệu).\n\
                 - Các loại block hỗ trợ: `national_header` ({parent_org, issuing_org, doc_number, dispatch_subject, motto_top, motto_bottom, date_location}), `date_location`, `heading`, `paragraph`, `form_field`, `list`, `table`, `signature_block`, `horizontal_rule`, `page_break`.\n\
                 - TUYỆT ĐỐI KHÔNG dùng `[SPLIT_SIGN]`, `[2col]`, `||`, `[CENTER]` hay khoảng trắng giả. KHÔNG tự bịa số văn bản, căn cứ pháp lý, tên người ký hay ký hiệu TM./KT./TL./TUQ.]",
            );
        }

        // Keep context well within 128 KB proxy payload limit.
        let clipped_context: String = system_context.chars().take(34_000).collect();
        let label = match (&uploaded_pair, base_label.is_empty()) {
            (Some((up_name, _)), true) => format!("Tải lên: {up_name}"),
            (Some((up_name, _)), false) => format!("{base_label} + {up_name}"),
            (None, true) if kind == Kind::Document => "Văn bản trống".to_string(),
            (None, _) => base_label,
        };
        (ctx, clipped_context, label)
    }

    /// Executes a batch of validated Agent tool calls directly on the live `SlideEditor` document
    /// in memory (`ibis-doc-service`), runs Postcondition Verification against the live Document Model,
    /// and refreshes the GPUI view immediately after execution.
    /// Authoritative read-only status from the live document (never trusted from command payload).
    fn live_workbook_read_only(&self) -> bool {
        self.is_modify_locked()
            || self.is_jtd_read_only()
            || self.document.is_read_only()
            || self.kind() == Kind::Pdf
    }

    /// Authoritative active sheet name for the currently open workbook (never falls back to hardcoded `"Sheet1"`).
    fn live_active_sheet_name(&self) -> Option<String> {
        if self.kind() != Kind::Workbook {
            return None;
        }
        self.presentation()
            .slides
            .iter()
            .enumerate()
            .find(|(_, s)| s.id == self.current_slide)
            .and_then(|(idx, s)| {
                s.name.clone().or_else(|| {
                    self.presentation()
                        .workbook
                        .as_deref()
                        .and_then(|wb| wb.sheets.get(idx))
                        .map(|ws| ws.name.clone())
                })
            })
    }

    /// Computes a deterministic authoritative revision digest over the live workbook state
    /// (`closed`, `undo_len`, `redo_len`, `current_slide`, sheet names, cell values/formulas/styles,
    /// hidden rows, merges, comments, hyperlinks). Changes on ANY edit, undo, redo, or sheet switch.
    fn live_workbook_revision_digest(&self) -> String {
        const FNV_OFFSET: u64 = 0xcbf29ce484222325;
        const FNV_PRIME: u64 = 0x100000001b3;
        let mut h = FNV_OFFSET;
        let mix_u64 = |h: &mut u64, v: u64| {
            for b in v.to_le_bytes() {
                *h ^= b as u64;
                *h = h.wrapping_mul(FNV_PRIME);
            }
        };
        let mix_str = |h: &mut u64, s: &str| {
            mix_u64(h, s.len() as u64);
            for b in s.as_bytes() {
                *h ^= *b as u64;
                *h = h.wrapping_mul(FNV_PRIME);
            }
        };
        mix_u64(&mut h, self.closed as u64);
        mix_u64(&mut h, self.document.undo_len() as u64);
        mix_u64(&mut h, self.document.can_redo() as u64);
        mix_u64(&mut h, self.current_slide.0 as u64);
        let pres = self.presentation();
        mix_u64(&mut h, pres.slides.len() as u64);
        for slide in &pres.slides {
            mix_str(&mut h, slide.name.as_deref().unwrap_or(""));
            for shape in &slide.shapes {
                if let ibis_doc_model::ShapeKind::Sheet(sheet) = &shape.kind {
                    mix_u64(&mut h, sheet.cells.len() as u64);
                    mix_u64(&mut h, sheet.hidden_rows.len() as u64);
                    mix_u64(&mut h, sheet.merges.len() as u64);
                    mix_u64(&mut h, sheet.comments.len() as u64);
                    mix_u64(&mut h, sheet.hyperlinks.len() as u64);
                    for cell in &sheet.cells {
                        mix_u64(&mut h, ((cell.row as u64) << 32) | (cell.column as u64));
                        mix_str(&mut h, &cell.text);
                        if let Some(f) = &cell.formula {
                            mix_str(&mut h, f);
                        }
                        mix_u64(&mut h, cell.style as u64);
                    }
                }
            }
        }
        format!("wb-{}-{:016x}", self.closed, h)
    }

    /// Executes a validated [`gear_ai_spreadsheet::NativeSheetCommand`] directly in Rust via
    /// [`ibis_doc_service::sheet_dispatcher::SheetCommandDispatcher`] — 0 API calls, 0 tokens,
    /// 1 atomic Undo step, works 100% offline without login/API key!
    ///
    /// P0.3 Transaction & Preview Integrity:
    /// - Enforces strict `expected_workbook_id`, `expected_sheet_id`, and `expected_revision` digest
    ///   (NEVER overwrites stale revisions!).
    /// - Enforces authoritative read-only status from the live workbook.
    /// - When `dedupe_plan` is supplied (from Preview), commits the exact verified `DedupePlan`
    ///   without re-scanning.
    #[allow(clippy::too_many_arguments)]
    fn ai_execute_native_sheet_command(
        &mut self,
        cmd: &gear_ai_spreadsheet::NativeSheetCommand,
        expected_workbook_id: Option<&str>,
        expected_sheet_id: Option<&str>,
        expected_revision: Option<&str>,
        dedupe_plan: Option<&ibis_doc_service::sheet_dispatcher::DedupeScanResult>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<ibis_doc_service::sheet_dispatcher::NativeDispatchResult, String> {
        let current_wb_id = format!("live-{}", self.closed);
        if let Some(exp_wb) = expected_workbook_id
            && exp_wb != current_wb_id
        {
            return Err(
                "Bảng tính đang mở đã thay đổi sau khi tạo xem trước. Đã hủy thực thi để bảo toàn dữ liệu."
                    .to_string(),
            );
        }
        if let Some(exp_sheet) = expected_sheet_id
            && self.live_active_sheet_name().as_deref() != Some(exp_sheet)
        {
            return Err(format!(
                "Sheet đang mở đã thay đổi (xem trước gắn với '{exp_sheet}'). Vui lòng quét lại trước khi xác nhận."
            ));
        }
        if let Some(exp_rev) = expected_revision {
            let live_digest = self.live_workbook_revision_digest();
            if exp_rev != live_digest {
                return Err(
                    "Dữ liệu bảng tính đã thay đổi (sửa ô / Undo / Redo) sau khi tạo xem trước. Vui lòng quét lại trước khi xác nhận."
                        .to_string(),
                );
            }
        }
        let read_only = self.live_workbook_read_only();
        let live_source = if let Some(src) = self.source.as_deref() {
            src.clone()
        } else {
            let blank_bytes = ibis_formats::blank_file(Kind::Workbook)
                .map_err(|e| format!("Không thể khởi tạo nguồn workbook trống: {e}"))?;
            ibis_formats::open(blank_bytes)
                .map_err(|e| format!("Không thể mở nguồn workbook trống: {e}"))?
                .source
        };
        let live_doc = std::mem::replace(
            &mut self.document,
            ibis_doc_model::Document::new(ibis_doc_model::Presentation::default()),
        );
        let mut service = ibis_doc_service::Service::new(&[], read_only, ibis_doc_service::Limits::default());
        let doc_id = service.attach_live_document(Kind::Workbook, live_doc, live_source, self.path.clone());
        let service_rev = service.document_state(&doc_id).unwrap_or_default();
        let mut exec_cmd = cmd.clone();
        exec_cmd.read_only = read_only;
        exec_cmd.revision = service_rev.clone();
        let result = if let Some(plan) = dedupe_plan {
            let mut bound_plan = plan.clone();
            bound_plan.spec.revision = service_rev.clone();
            ibis_doc_service::sheet_dispatcher::apply_dedupe_plan(
                &mut service,
                &doc_id,
                &bound_plan,
            )
        } else {
            ibis_doc_service::sheet_dispatcher::SheetCommandDispatcher::dispatch(
                &mut service,
                &doc_id,
                &exec_cmd,
            )
        };
        if let Some((returned_doc, returned_source, _, _)) = service.detach_live_document(&doc_id) {
            self.document = returned_doc;
            if self.source.is_some() {
                self.source = Some(std::sync::Arc::new(returned_source));
            }
        }
        if result.as_ref().is_ok_and(|r| r.modified) {
            with_format!(self, view_from_model(self));
            self.sync_peers(cx);
            window.refresh();
            cx.notify();
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn ai_execute_tool_batch(
        &mut self,
        expected_generation: u32,
        expected_kind: Kind,
        ctx: &DocumentContext,
        calls: &[ToolCallRequest],
        step_num: usize,
        verify_prompt: Option<&str>,
        initial_revision_for_verify: Option<&str>,
        tx_mark: &mut Option<ibis_doc_model::GestureMark>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(Vec<ActionExecutionRecord>, Option<PostconditionReport>), String> {
        if self.closed != expected_generation || self.kind() != expected_kind {
            return Err("Tài liệu đang mở đã thay đổi hoặc đã đóng; hủy thực thi để bảo toàn dữ liệu.".to_string());
        }

        let policy = PermissionPolicy::default();
        let registry = agent::global_tool_registry();
        let has_edit = calls.iter().any(|req| {
            let norm = agent::normalize_tool_call_request(req, ctx, registry, &policy);
            registry
                .get_allowed(&norm.tool, ctx.kind, ctx.read_only, &policy)
                .is_some_and(|c| c.access == ibis_doc_service::Access::Edit)
        });
        if has_edit && tx_mark.is_none() {
            *tx_mark = Some(self.document.begin_gesture());
        }

        // Obtain a valid `Source` (existing live source, or blank fallback for untitled documents).
        let live_source = if let Some(src) = self.source.as_deref() {
            src.clone()
        } else {
            let blank_bytes = ibis_formats::blank_file(expected_kind)
                .map_err(|e| format!("Không thể khởi tạo nguồn tài liệu trống: {e}"))?;
            ibis_formats::open(blank_bytes)
                .map_err(|e| format!("Không thể mở nguồn tài liệu trống: {e}"))?
                .source
        };

        // O(1) move of the live `Document` into `ibis_doc_service::Service` (zero cloning of 100k-row sheets!).
        let live_doc = std::mem::replace(
            &mut self.document,
            ibis_doc_model::Document::new(ibis_doc_model::Presentation::default()),
        );

        let mut service = ibis_doc_service::Service::new(&[], ctx.read_only, ibis_doc_service::Limits::default());
        let doc_id = service.attach_live_document(expected_kind, live_doc, live_source, self.path.clone());
        let mut live_ctx = ctx.clone();
        live_ctx.document_id = doc_id.clone();
        let batch_before_rev = service.document_state(&doc_id).unwrap_or_default();
        live_ctx.revision = batch_before_rev.clone();

        let controller = AgentController::new(
            registry,
            AgentConfig {
                policy,
                ..AgentConfig::default()
            },
        );

        let mut records = Vec::with_capacity(calls.len());
        let mut any_edit_succeeded = false;
        for req in calls {
            let cur_rev = service.document_state(&doc_id);
            let rec = controller.execute_single_tool(&mut service, &live_ctx, req, cur_rev.as_deref(), step_num);
            if rec.status == ExecutionStatus::Succeeded
                && rec.access == ibis_doc_service::Access::Edit
                && rec.after_revision != rec.before_revision
            {
                any_edit_succeeded = true;
            }
            records.push(rec);
        }

        // Run engine-specific Postcondition Verification directly on the live Document Model BEFORE detaching!
        let initial_sheet_count = service
            .document_ref(&doc_id)
            .map_or(0, |d| d.presentation().slides.len());
        let postcondition = verify_prompt.map(|p| match expected_kind {
            Kind::Document => WriterVerificationEngine::verify(
                &service,
                &doc_id,
                p,
                &records,
                initial_revision_for_verify.unwrap_or(&batch_before_rev),
                &ctx.runtime_env.clock,
            ),
            Kind::Workbook => SpreadsheetVerificationEngine::verify(
                &service,
                &doc_id,
                p,
                &records,
                initial_revision_for_verify.unwrap_or(&batch_before_rev),
                initial_sheet_count,
                &ctx.runtime_env.clock,
            ),
            _ => agent::verify_postconditions(
                &service,
                &doc_id,
                expected_kind,
                p,
                &records,
                initial_revision_for_verify.unwrap_or(&batch_before_rev),
                &ctx.runtime_env.clock,
            ),
        });

        // Move the updated `Document` & `Source` straight back into `SlideEditor`!
        if let Some((updated_doc, updated_source, _, _)) = service.detach_live_document(&doc_id) {
            self.document = updated_doc;
            self.source = Some(Arc::new(updated_source));
        }

        if any_edit_succeeded {
            with_format!(self, commands_ran(self, true, cx));
            with_format!(self, view_from_model(self));
            self.fix_selection();
            self.sync_peers(cx);
            if expected_kind == Kind::Document
                && records.iter().any(|r| {
                    r.tool == "docx_create_structured_document"
                        && r.status == ExecutionStatus::Succeeded
                })
                && let Some(final_flow) = self.presentation().flow.clone()
                && let Some(active_doc_id) = self.ai.as_ref().map(|a| a.active_document_id.clone())
            {
                self.ai_animate_styled_flow_reveal(active_doc_id, final_flow, cx);
            }
            window.refresh();
        }
        cx.notify();
        Ok((records, postcondition))
    }

    /// Sends a user request through the Multi-Step General-Purpose GearOffice AI Agent loop:
    /// Streams SSE responses via `POST /api/v1/gemini/chat`, detects Native Tool Calls or
    /// ` ```gearoffice-tool-call``` ` actions, executes directly on the live GearEngine document
    /// inside an atomic Undo transaction, verifies results, and loops autonomously up to
    /// `DEFAULT_MAX_AGENT_STEPS` until complete.
    pub(crate) fn ai_send(&mut self, action: AiAction, prompt: String, window: &mut Window, cx: &mut Context<Self>) {
        let kind = self.kind();
        let routed_engine = GearAiRouter::global().route(kind);
        let mut prompt = prompt.trim().to_string();
        if prompt.is_empty() {
            if action == AiAction::Ask {
                return;
            }
            prompt = action.default_prompt_for(kind).to_string();
        }
        // GearAI PDF Intelligence: run grounded on-device retrieval first!
        // Works 100% locally when in LocalOnly mode or without an Access Key; when online & authenticated,
        // enriches DeepSeek with grounded PDF RAG chunks + clickable [Trang N] citations.
        let mut pdf_precomputed_answer: Option<crate::format::PdfIntelligenceAnswer> = None;
        if kind == Kind::Pdf {
            let privacy_mode = self.ai.as_ref().map_or(PrivacyMode::Standard, |ai| ai.privacy_mode);
            let is_authed = ai_auth::global_auth().read().is_ok_and(|g| g.is_authenticated());
            let mode = match action {
                AiAction::Summarize => "summary",
                AiAction::KeyPoints => "tasks",
                AiAction::ExpandWithSources => "metrics",
                AiAction::Rewrite => "jurisdiction",
                AiAction::Ask => {
                    let lower = prompt.to_lowercase();
                    if lower.contains("nhiệm vụ") || lower.contains("thời hạn") || lower.contains("giao việc") {
                        "tasks"
                    } else if lower.contains("số liệu") || lower.contains("chỉ tiêu") || lower.contains("bảng biểu") {
                        "metrics"
                    } else if lower.contains("tóm tắt văn bản") || lower.contains("tóm tắt toàn bộ") {
                        "summary"
                    } else if lower.contains("xã ") || lower.contains("phường ") || lower.contains("địa bàn") || lower.contains("riêng") {
                        "jurisdiction"
                    } else {
                        "custom"
                    }
                }
            };
            if privacy_mode == PrivacyMode::LocalOnly || !is_authed {
                self.ai_pdf_run_query(prompt, mode, window, cx);
                return;
            }
            if let Some((scope, province, commune, aliases, former)) = self.ai.as_ref().map(|ai| {
                (
                    ai.pdf_scope,
                    ai.pdf_province.clone(),
                    ai.pdf_commune_input.read(cx).value().trim().to_string(),
                    ai.pdf_aliases.clone(),
                    ai.pdf_former_names.clone(),
                )
            }) {
                if let Ok(ans) = with_format!(
                    self,
                    pdf_intelligence_query(self, &prompt, mode, scope, &province, &commune, &aliases, &former)
                ) {
                    pdf_precomputed_answer = Some(ans);
                }
            }
        }
        let Some(ai_busy) = self.ai.as_ref().map(|ai| ai.busy) else {
            return;
        };
        if ai_busy {
            // While AI is generating, queue follow-up questions instead of dropping them.
            if let Some(ai) = self.ai.as_mut() {
                ai.queued_messages.push(prompt);
                if action == AiAction::Ask {
                    ai.input.update(cx, |i, cx| i.set_value("", window, cx));
                }
            }
            cx.notify();
            return;
        }

        let expected_generation = self.closed;

        // GearSheet Skills 1.1 — Native-First Command Engine (P0.1 + P0.3):
        // Runs BEFORE building any AI prompt, serializing AI context, or checking API keys/login!
        // Deterministic spreadsheet commands execute 100% locally in Rust (0 API calls, 0 tokens).
        if action == AiAction::Ask && routed_engine == EngineKind::Spreadsheet {
            let sheet_mode = self
                .ai
                .as_ref()
                .map(|a| a.sheet_exec_mode)
                .unwrap_or_default();
            let local_only = self
                .ai
                .as_ref()
                .is_some_and(|a| a.privacy_mode == PrivacyMode::LocalOnly);
            let live_wb_id = format!("live-{}", self.closed);
            let live_sheet = self.live_active_sheet_name();
            let live_rev = self.live_workbook_revision_digest();
            let live_read_only = self.live_workbook_read_only();
            let (_, selected_range) =
                with_format!(self, active_selection_summary(self)).unwrap_or((None, None));
            let routing_ctx = gear_ai_spreadsheet::SheetRoutingContext {
                workbook_id: live_wb_id.clone(),
                sheet_id: live_sheet.clone(),
                sheet_name: live_sheet.clone(),
                revision: live_rev.clone(),
                confirmed_selection_range: selected_range,
                read_only: live_read_only,
                local_only,
            };
            let decision = gear_ai_spreadsheet::route_spreadsheet_command(&prompt, &routing_ctx, sheet_mode);
            let push_local_turn = |this: &mut Self, user_txt: String, reply_txt: String, badge: &'static str, can_undo: bool, window: &mut Window, cx: &mut Context<Self>| {
                if let Some(ai) = this.ai.as_mut() {
                    if ai.active_document_id != live_wb_id {
                        let old_id = std::mem::replace(&mut ai.active_document_id, live_wb_id.clone());
                        let old_msgs = std::mem::take(&mut ai.messages);
                        if !old_msgs.is_empty() {
                            ai.document_conversations.insert(old_id, old_msgs);
                        }
                        ai.messages = ai.document_conversations.remove(&live_wb_id).unwrap_or_default();
                        ai.pending_sheet_preview = None;
                    }
                    ai.messages.push(AiMessage {
                        from_user: true,
                        text: user_txt,
                        revealed_chars: usize::MAX,
                        revealing: false,
                        note: None,
                        error: false,
                        streaming: false,
                        pending_command: None,
                        edit_preview: None,
                        executed_actions: Vec::new(),
                        citations: Vec::new(),
                        warnings: Vec::new(),
                        can_undo_turn: false,
                        undone: false,
                        process_expanded: false,
                        citations_expanded: false,
                        total_duration_ms: 0,
                        has_autofixable_legal: false,
                        status_badge: None,
                        pdf_citations: Vec::new(),
                        pdf_export_tsv: None,
                    });
                    ai.messages.push(AiMessage {
                        from_user: false,
                        text: reply_txt,
                        revealed_chars: usize::MAX,
                        revealing: false,
                        note: None,
                        error: false,
                        streaming: false,
                        pending_command: None,
                        edit_preview: None,
                        executed_actions: Vec::new(),
                        citations: Vec::new(),
                        warnings: Vec::new(),
                        can_undo_turn: can_undo,
                        undone: false,
                        process_expanded: false,
                        citations_expanded: false,
                        total_duration_ms: 0,
                        has_autofixable_legal: false,
                        status_badge: Some(badge.into()),
                        pdf_citations: Vec::new(),
                        pdf_export_tsv: None,
                    });
                    ai.input.update(cx, |i, cx| i.set_value("", window, cx));
                }
                this.ai_scroll_to_bottom(cx);
                cx.notify();
            };

            match decision {
                gear_ai_spreadsheet::SheetRouteDecision::Chat => {
                    let reply = "Chào bạn! Mình là GearEngine (xử lý cục bộ, 0 token). Bạn cần tìm/xóa dòng trùng, sắp xếp, tính tổng, chuyển kiểu text giữ số 0 đầu hay phân tích bảng tính? Cứ nhắn rõ yêu cầu nhé.".to_string();
                    push_local_turn(self, prompt.clone(), reply, "GearEngine · 0 token", false, window, cx);
                    return;
                }
                gear_ai_spreadsheet::SheetRouteDecision::NativeNeedsInput { prompt_vi, .. } => {
                    push_local_turn(self, prompt.clone(), prompt_vi, "GearEngine · 0 token", false, window, cx);
                    return;
                }
                gear_ai_spreadsheet::SheetRouteDecision::Unsupported { reason_vi } => {
                    push_local_turn(self, prompt.clone(), reason_vi, "GearEngine · 0 token", false, window, cx);
                    return;
                }
                gear_ai_spreadsheet::SheetRouteDecision::NativePreview { summary_vi, command, .. } => {
                    let mut detail = summary_vi;
                    let mut dedupe_plan: Option<ibis_doc_service::sheet_dispatcher::DedupeScanResult> = None;
                    if command.skill_id == "spreadsheet.remove_duplicates" {
                        match ibis_doc_service::sheet_dispatcher::dedupe_spec_from_command(&command) {
                            Ok(spec) => {
                                if let Some(sheet) = self
                                    .presentation()
                                    .slides
                                    .iter()
                                    .find(|s| s.name.as_deref() == Some(spec.sheet_id.as_str()))
                                    .and_then(|s| {
                                        s.shapes.iter().find_map(|sh| match &sh.kind {
                                            ibis_doc_model::ShapeKind::Sheet(sh) => Some(sh.as_ref()),
                                            _ => None,
                                        })
                                    })
                                {
                                    match ibis_doc_service::sheet_dispatcher::scan_duplicates(sheet, &spec, true) {
                                        Ok(scan) => {
                                            if scan.duplicate_rows.is_empty() {
                                                let no_dup = format!(
                                                    "Đã quét {} bản ghi trên phạm vi {}: không có dòng trùng lặp (0 thay đổi).",
                                                    scan.scanned_rows, spec.range_a1
                                                );
                                                push_local_turn(self, prompt.clone(), no_dup, "GearEngine · 0 token", false, window, cx);
                                                return;
                                            }
                                            detail = format!(
                                                "Xem trước xóa trùng ({} bản ghi đã quét): phát hiện {} dòng trùng, giữ lại {} bản ghi.\nPhạm vi {} · Bấm \"Xác nhận thực thi\" ở trên để áp dụng (1 bước Ctrl+Z, 0 token).",
                                                scan.scanned_rows,
                                                scan.duplicate_rows.len(),
                                                scan.kept_rows.len(),
                                                spec.range_a1
                                            );
                                            dedupe_plan = Some(scan);
                                        }
                                        Err(err) => {
                                            push_local_turn(self, prompt.clone(), err, "GearEngine · 0 token", false, window, cx);
                                            return;
                                        }
                                    }
                                }
                            }
                            Err(err) => {
                                push_local_turn(self, prompt.clone(), err, "GearEngine · 0 token", false, window, cx);
                                return;
                            }
                        }
                    }
                    let turn_id = gear_ai_ui::TurnId::next();
                    let plan_id = format!("plan-{}", turn_id.0);
                    let sheet_id_bound = if !command.sheet_id.is_empty() {
                        command.sheet_id.clone()
                    } else {
                        live_sheet.clone().unwrap_or_default()
                    };
                    if let Some(ai) = self.ai.as_mut() {
                        ai.pending_sheet_preview = Some(PendingSheetPreview {
                            workbook_id: live_wb_id.clone(),
                            sheet_id: sheet_id_bound,
                            revision: live_rev.clone(),
                            turn_id,
                            plan_id,
                            summary_vi: detail.clone(),
                            command,
                            dedupe_plan,
                        });
                    }
                    push_local_turn(self, prompt.clone(), detail, "GearEngine · Xem trước", false, window, cx);
                    return;
                }
                gear_ai_spreadsheet::SheetRouteDecision::NativeReady(cmd) => {
                    match self.ai_execute_native_sheet_command(
                        &cmd,
                        Some(&live_wb_id),
                        live_sheet.as_deref(),
                        Some(&live_rev),
                        None,
                        window,
                        cx,
                    ) {
                        Ok(res) => {
                            push_local_turn(self, prompt.clone(), res.summary_vi, res.badge_vi, res.modified, window, cx);
                            return;
                        }
                        Err(err) => {
                            // Never silently escalate a failed native command to AI!
                            push_local_turn(self, prompt.clone(), err, "GearEngine · 0 token", false, window, cx);
                            return;
                        }
                    }
                }
                gear_ai_spreadsheet::SheetRouteDecision::NeedsAI { reason_vi, .. } => {
                    if sheet_mode == gear_ai_spreadsheet::SheetExecutionMode::GearEngine || local_only {
                        push_local_turn(self, prompt.clone(), reason_vi, "GearEngine · Local", false, window, cx);
                        return;
                    }
                    // Continue below into AI reasoning pipeline (if authenticated).
                }
            }
        }

        let (mut doc_ctx, raw_legacy_system_context, label) = self.ai_capture_document_context(&prompt, window, cx);
        // GearAI Native 2.1 (§7, §8): Enforce secret redaction & document prompt-injection fencing
        // on every outbound AI turn before constructing the model request!
        #[cfg(not(target_family = "wasm"))]
        let (prompt, legacy_system_context, _injection_warnings) =
            crate::native_ai_bridge::sanitize_outbound_ai_context(&prompt, &raw_legacy_system_context);
        #[cfg(target_family = "wasm")]
        let legacy_system_context = raw_legacy_system_context;
        let turn_mode = agent::detect_intelligence_mode(kind, &prompt);
        let policy_default = PermissionPolicy::default();

        // Automatic Document Router (§2 & §3): route Writer & Spreadsheet through their own
        // completely independent engines (separate prompts, contexts, tool schemas, memories & tiers).
        let mut writer_scope_opt: Option<WriterOperationScope> = None;
        let mut sheet_task_opt: Option<SpreadsheetTaskKind> = None;

        let (mut base_system_context, action_protocol, native_tools_schema, adaptive_max_steps) = match routed_engine {
            EngineKind::Writer => {
                let uploaded = doc_ctx
                    .uploaded_doc_name
                    .clone()
                    .zip(doc_ctx.uploaded_doc_text.clone());
                let writer_ctx = WriterContextSnapshot::capture_from_presentation(
                    doc_ctx.document_id.clone(),
                    doc_ctx.file_name.clone(),
                    doc_ctx.revision.clone(),
                    doc_ctx.read_only,
                    doc_ctx.dirty,
                    self.presentation(),
                    doc_ctx.cursor_position.clone(),
                    doc_ctx.selected_text.clone(),
                    uploaded,
                    doc_ctx.runtime_env.clone(),
                    14_000,
                );
                let writer_engine = GearAiRouter::global().writer();
                let prepared = writer_engine.prepare_turn(&writer_ctx, &prompt, &policy_default);
                writer_scope_opt = Some(prepared.scope);
                // Hard-lock all Word write tools in Chat/Question mode across the entire turn!
                if prepared.read_only_turn {
                    doc_ctx.read_only = true;
                }
                let max_steps = prepared.resolved_tier.max_steps_for(writer_engine.config().max_iterations);
                (
                    prepared.system_prompt,
                    prepared.runtime_protocol,
                    prepared.native_tools,
                    max_steps,
                )
            }
            EngineKind::Spreadsheet => {
                let sheet_ctx = SpreadsheetContextSnapshot::capture_from_presentation(
                    doc_ctx.document_id.clone(),
                    doc_ctx.file_name.clone(),
                    doc_ctx.revision.clone(),
                    doc_ctx.read_only,
                    doc_ctx.dirty,
                    self.presentation(),
                    doc_ctx.active_sheet.clone(),
                    doc_ctx.cursor_position.clone(),
                    doc_ctx.selected_range.clone(),
                    doc_ctx.runtime_env.clone(),
                );
                let sheet_engine = GearAiRouter::global().spreadsheet();
                let prepared = sheet_engine.prepare_turn(&sheet_ctx, &prompt, &policy_default);
                sheet_task_opt = Some(prepared.task_kind);
                let max_steps = prepared.resolved_tier.max_steps_for(sheet_engine.config().max_iterations);
                (
                    prepared.system_prompt,
                    prepared.runtime_protocol,
                    prepared.native_tools,
                    max_steps,
                )
            }
            _ => {
                let include_legal = agent::is_legal_intent(&prompt);
                let tools = agent::global_tool_registry().to_openai_tools_json(
                    kind,
                    doc_ctx.read_only,
                    &policy_default,
                    include_legal,
                );
                let protocol = agent::build_action_protocol_instruction(
                    &doc_ctx,
                    agent::global_tool_registry(),
                    &policy_default,
                );
                (legacy_system_context, protocol, tools, DEFAULT_MAX_AGENT_STEPS)
            }
        };

        // Inject grounded on-device PDF Intelligence RAG context when sending PDF queries to DeepSeek.
        if let Some(ref pdf_ans) = pdf_precomputed_answer {
            base_system_context = pdf_ans.grounded_rag_context.clone();
        }
        if let Some(ref pdf_ans) = pdf_precomputed_answer {
            base_system_context = pdf_ans.grounded_rag_context.clone();
        }
        let privacy_mode = self.ai.as_ref().map_or(PrivacyMode::Standard, |ai| ai.privacy_mode);
        let privacy_policy = PrivacyPolicy {
            mode: privacy_mode,
            allow_external_api: true,
            block_secret_marked_docs_external: true,
        };

        // Scan document + prompt for PII and state-secret markings (`upgrade.md` §24) BEFORE any outbound call.
        let combined_scan_text = format!("{}\n{}", base_system_context, prompt);
        let (_, scan_report) = privacy::scan_and_redact(&combined_scan_text, false);
        let outbound_decision = privacy_policy.evaluate_outbound(DocumentClassification::Public, &scan_report);

        // Local-Only OR state-secret blocked mode: NEVER transmit bytes externally; run local Rust engines where applicable!
        if let OutboundDecision::BlockedLocalOnly(block_reason) = outbound_decision {
            privacy::record_audit_event(
                &doc_ctx.document_id,
                "ai_send",
                privacy_mode,
                false,
                0,
                "blocked_local_only",
            );
            if kind == Kind::Pdf {
                self.ai_pdf_run_query(prompt, "custom", window, cx);
                return;
            }
            if self.ai_try_handle_local_only(&prompt, expected_generation, kind, &doc_ctx, &label, &block_reason, window, cx) {
                return;
            }
            if let Some(ai) = self.ai.as_mut() {
                ai.messages.push(AiMessage {
                    from_user: true,
                    text: if action == AiAction::Ask { prompt.clone() } else { action.label().to_string() },
                    revealed_chars: usize::MAX,
                    revealing: false,
                    note: (!label.is_empty()).then_some(label),
                    error: false,
                    streaming: false,
                    pending_command: None,
                    edit_preview: None,
                    executed_actions: Vec::new(),
                    citations: Vec::new(),
                    warnings: Vec::new(),
                    can_undo_turn: false,
                    undone: false,
                    process_expanded: false,
                    citations_expanded: false,
                    total_duration_ms: 0,
                    has_autofixable_legal: false,
                    status_badge: None,
                    pdf_citations: Vec::new(),
                    pdf_export_tsv: None,
                });
                let local_msg = match kind {
                    Kind::Document => format!(
                        "Bạn đang bật chế độ **Chỉ cục bộ (Local-Only)** nên mình không gửi nội dung văn bản ra ngoài.\n\nNếu muốn tiếp tục chat & soạn thảo bằng AI trực tuyến, bạn bấm vào chip **Cục bộ** ở góc trên (hoặc mở menu `⋯`) để chuyển về **Tiêu chuẩn** nhé.\n\nCòn ở chế độ cục bộ, mình vẫn hỗ trợ ngay trên máy:\n- **Rà soát pháp lý & Thể thức** (theo NĐ 30/2020/NĐ-CP)\n- **Sửa thể thức an toàn** (khổ A4, căn lề, Times New Roman)\n- **Tra cứu Kho pháp luật Việt Nam** (vd: *tra cứu 72/2025/QH15*, *kiểm tra 65/2025/QH15*)"
                    ),
                    Kind::Workbook => format!(
                        "{block_reason}\n\nNếu muốn dùng lại AI trực tuyến, hãy chuyển chế độ bảo mật về **Tiêu chuẩn**. Ở chế độ cục bộ bạn vẫn có thể phân tích bảng tính và tìm dòng trùng lặp ngay trên máy."
                    ),
                    _ => format!(
                        "{block_reason}\n\nHãy chuyển chế độ bảo mật về **Tiêu chuẩn** nếu bạn muốn tiếp tục trò chuyện với AI trực tuyến."
                    ),
                };
                ai.messages.push(AiMessage {
                    from_user: false,
                    text: local_msg,
                    revealed_chars: usize::MAX,
                    revealing: false,
                    note: Some("Chế độ bảo vệ dữ liệu cục bộ (Local-Only)".into()),
                    error: false,
                    streaming: false,
                    pending_command: None,
                    edit_preview: None,
                    executed_actions: Vec::new(),
                    citations: Vec::new(),
                    warnings: Vec::new(),
                    can_undo_turn: false,
                    undone: false,
                    process_expanded: false,
                    citations_expanded: false,
                    total_duration_ms: 0,
                    has_autofixable_legal: false,
                    status_badge: Some("Chỉ cục bộ".into()),
                    pdf_citations: Vec::new(),
                    pdf_export_tsv: None,
                });
                if action == AiAction::Ask {
                    ai.input.update(cx, |i, cx| i.set_value("", window, cx));
                }
            }
            self.ai_scroll_to_bottom(cx);
            cx.notify();
            return;
        }

        // Verify RAM JWT before sending outbound request.
        let (jwt_token, proxy_url) = {
            let guard = ai_auth::global_auth();
            let state = guard.read().ok();
            match state.and_then(|g| g.bearer_token().map(|t| (t, g.server_url.clone()))) {
                Some(pair) => pair,
                None => {
                    if let Some(ai) = self.ai.as_mut() {
                        ai.auth_error = Some("Your session has expired. Please enter your Access Key.".into());
                    }
                    cx.notify();
                    return;
                }
            }
        };

        // Optional PII Redaction before outbound transmission (`upgrade.md` §24).
        let mut redaction_note: Option<String> = None;
        let mut redacted_count = 0usize;
        let mut outbound_prompt_text = prompt.clone();
        if outbound_decision == OutboundDecision::AllowedWithRedaction {
            let (red_ctx, r1) = privacy::scan_and_redact(&base_system_context, true);
            let (red_prompt, r2) = privacy::scan_and_redact(&outbound_prompt_text, true);
            base_system_context = red_ctx;
            outbound_prompt_text = red_prompt;
            redacted_count = r1.total_redacted + r2.total_redacted;
            if redacted_count > 0 {
                redaction_note = Some(format!(
                    "Đã tự động ẩn {redacted_count} mục dữ liệu nhạy cảm trước khi gửi (chế độ Ẩn PII)."
                ));
            }
        }
        privacy::record_audit_event(
            &doc_ctx.document_id,
            "ai_send",
            privacy_mode,
            true,
            redacted_count,
            "outbound_started",
        );

        let Some(ai) = self.ai.as_mut() else { return };
        // Strictly scope conversation memory & preserve per-document UI history across tab switches (§3 & §30).
        if ai.active_document_id != doc_ctx.document_id {
            let old_id = std::mem::replace(&mut ai.active_document_id, doc_ctx.document_id.clone());
            let old_msgs = std::mem::take(&mut ai.messages);
            if !old_msgs.is_empty() {
                ai.document_conversations.insert(old_id, old_msgs);
            }
            ai.messages = ai.document_conversations.remove(&doc_ctx.document_id).unwrap_or_default();
        }
        ai.conversation_memory.bind_document(&doc_ctx.document_id);

        // Read conversation history strictly from the active specialized engine's isolated memory!
        let mut history_messages: Vec<ChatHistoryMessage> = match routed_engine {
            EngineKind::Writer => GearAiRouter::global()
                .writer()
                .memory()
                .read()
                .map(|m| m.to_chat_messages(&doc_ctx.document_id, 8))
                .unwrap_or_default()
                .into_iter()
                .map(|m| ChatHistoryMessage { role: m.role, content: m.content })
                .collect(),
            EngineKind::Spreadsheet => GearAiRouter::global()
                .spreadsheet()
                .memory()
                .read()
                .map(|m| m.to_chat_messages(&doc_ctx.document_id, 8))
                .unwrap_or_default()
                .into_iter()
                .map(|m| ChatHistoryMessage { role: m.role, content: m.content })
                .collect(),
            _ => ai
                .conversation_memory
                .to_chat_messages(&doc_ctx.document_id, 8)
                .into_iter()
                .map(|m| ChatHistoryMessage { role: m.role, content: m.content })
                .collect(),
        };

        // Fallback to current-document visible chat messages if memory has fewer turns.
        if history_messages.is_empty() {
            let mut fallback = Vec::new();
            let mut chars_used = 0usize;
            for msg in ai.messages.iter().rev().filter(|m| !m.error && !m.text.trim().is_empty()).take(10) {
                let role = if msg.from_user { "user" } else { "assistant" };
                let clean = strip_internal_blocks_for_display(&msg.text);
                let clipped: String = clean.chars().take(1_200).collect();
                if clipped.trim().is_empty() || chars_used + clipped.chars().count() > 8_000 {
                    break;
                }
                chars_used += clipped.chars().count();
                fallback.push(ChatHistoryMessage {
                    role: role.to_string(),
                    content: clipped,
                });
            }
            fallback.reverse();
            history_messages = fallback;
        }

        // Also keep a compact textual history block in `base_user_prompt` for backwards compatibility
        // with proxy deployments that only inspect `prompt` and not the `messages` array.
        let mut history_lines: Vec<String> = Vec::new();
        let mut history_chars = 0usize;
        for m in history_messages.iter().rev().take(8) {
            let role_vi = if m.role == "user" { "Người dùng" } else { "GearOffice AI" };
            let clipped: String = m.content.chars().take(800).collect();
            let entry = format!("{role_vi}: {clipped}");
            if history_chars + entry.chars().count() > 6_000 {
                break;
            }
            history_chars += entry.chars().count();
            history_lines.push(entry);
        }
        history_lines.reverse();
        let base_user_prompt = if history_lines.is_empty() {
            format!("{action_protocol}\n\n[Yêu cầu hiện tại]\n{outbound_prompt_text}")
        } else {
            format!(
                "{action_protocol}\n\n[Lịch sử hội thoại trước đó]\n{}\n\n[Yêu cầu hiện tại]\n{}",
                history_lines.join("\n"),
                outbound_prompt_text
            )
        };
        let original_user_prompt = prompt.clone();
        let wants_mutation = agent::is_mutation_intent(&prompt) && !doc_ctx.read_only;

        let cancel_flag = Arc::new(AtomicBool::new(false));
        let turn_start_undo_len = self.document.undo_len();
        if let Some(prev_flag) = ai.cancel_flag.take() {
            prev_flag.store(true, Ordering::Relaxed);
        }
        let turn_started = Instant::now();
        ai.messages.push(AiMessage {
            from_user: true,
            text: if action == AiAction::Ask { prompt.clone() } else { action.label().to_string() },
            revealed_chars: usize::MAX,
            revealing: false,
            note: (!label.is_empty()).then_some(label.clone()),
            error: false,
            streaming: false,
            pending_command: None,
            edit_preview: None,
            executed_actions: Vec::new(),
            citations: Vec::new(),
            warnings: Vec::new(),
            can_undo_turn: false,
            undone: false,
            process_expanded: false,
            citations_expanded: false,
            total_duration_ms: 0,
            has_autofixable_legal: false,
            status_badge: None,
            pdf_citations: Vec::new(),
            pdf_export_tsv: None,
        });
        let (reply_pdf_citations, reply_pdf_tsv) = if let Some(ref ans) = pdf_precomputed_answer {
            (ans.citations.clone(), ans.export_table_tsv.clone())
        } else {
            (Vec::new(), None)
        };
        ai.messages.push(AiMessage {
            from_user: false,
            text: String::new(),
            revealed_chars: 0,
            revealing: true,
            note: redaction_note,
            error: false,
            streaming: true,
            pending_command: None,
            edit_preview: None,
            executed_actions: Vec::new(),
            citations: Vec::new(),
            warnings: Vec::new(),
            can_undo_turn: false,
            undone: false,
            process_expanded: false,
            citations_expanded: false,
            total_duration_ms: 0,
            has_autofixable_legal: false,
            status_badge: None,
            pdf_citations: reply_pdf_citations,
            pdf_export_tsv: reply_pdf_tsv,
        });
        let reply_index = ai.messages.len() - 1;
        let turn_doc_id = ai.active_document_id.clone();
        let turn_id = gear_ai_ui::TurnId::next();
        let user_msg_id = gear_ai_ui::MessageId::next();
        let reply_msg_id = gear_ai_ui::MessageId::next();
        ai.chat_store
            .set_active_document(gear_ai_ui::DocumentId::new(turn_doc_id.clone()));
        ai.chat_store.reduce(gear_ai_ui::ChatEvent::UserMessageSubmitted {
            doc_id: gear_ai_ui::DocumentId::new(turn_doc_id.clone()),
            turn_id,
            message_id: user_msg_id,
            text: if action == AiAction::Ask { original_user_prompt.clone() } else { action.label().to_string() },
            note: (!label.is_empty()).then_some(label.clone()),
        });
        ai.chat_store.reduce(gear_ai_ui::ChatEvent::AssistantTurnStarted {
            doc_id: gear_ai_ui::DocumentId::new(turn_doc_id.clone()),
            turn_id,
            message_id: reply_msg_id,
            max_steps: adaptive_max_steps,
        });
        ai.user_scrolled_up = false;
        ai.has_unread_below = false;
        ai.busy = true;
        ai.agent_phase = Some(AgentPhase::AnalyzingRequest);
        ai.live_reasoning_summary = None;
        ai.cancel_flag = Some(cancel_flag.clone());
        ai.active_turn_id = Some(turn_id);
        let grounding = ai.grounding;
        let preferred_mode = ai.preferred_mode.clone();
        if action == AiAction::Ask {
            ai.input.update(cx, |i, cx| i.set_value("", window, cx));
        }

        // Immediately follow bottom after layout updates max_offset (NO 16ms typewriter timer!).
        cx.spawn(async move |this, cx| {
            for delay_ms in [16u64, 48u64] {
                cx.background_executor().timer(std::time::Duration::from_millis(delay_ms)).await;
                let _ = this.update(cx, |this, cx| {
                    this.ai_scroll_to_bottom(cx);
                });
            }
        })
        .detach();

        // Autonomous Multi-Step Agent Loop running cleanly via GPUI async executor.
        // Uses 3 independent streams (`StreamDeltaFilter`: visible_answer append-only,
        // per-step `step_raw_text` for tool parsing, and `AgentTimeline`) — ZERO 16ms timer,
        // ZERO step-boundary text wipe, ZERO cross-document leakage!
        let mut stream_filter = gear_ai_ui::StreamDeltaFilter::new();
        cx.spawn_in(window, async move |this, cx| {
            use futures::StreamExt as _;

            let mut next_queued: Option<String> = None;
            let mut step_observations: Vec<String> = Vec::new();
            let mut executed_action_ids: HashSet<String> = HashSet::new();
            let mut executed_reads: HashSet<String> = HashSet::new();
            let mut discovery_calls = 0usize;
            let mut tx_mark: Option<ibis_doc_model::GestureMark> = None;
            let mut modified_by_agent = false;
            let mut consecutive_errors = 0usize;
            let mut auto_fix_retries = 0usize;
            let mut read_only_nudges = 0usize;
            let mut unsupported_tool_seen: Option<String> = None;
            let mut last_postcondition: Option<PostconditionReport> = None;
            let mut unauth_triggered = false;
            let mut has_legacy_word_block = false;

            for step_idx in 0..adaptive_max_steps {
                if cancel_flag.load(Ordering::Relaxed) {
                    break;
                }

                // Update real phase banner in UI WITHOUT clearing already-displayed text!
                let phase = if step_idx == 0 {
                    AgentPhase::AnalyzingRequest
                } else {
                    stream_filter.begin_next_step();
                    AgentPhase::PlanningActions {
                        step: step_idx + 1,
                        max_steps: adaptive_max_steps,
                    }
                };
                let step_label = agent_phase_label(&phase);
                let doc_id_step = turn_doc_id.clone();
                let _ = this.update_in(cx, |this, _, cx| {
                    if let Some(ai) = this.ai.as_mut() {
                        if step_idx > 0 {
                            ai.chat_store.reduce(gear_ai_ui::ChatEvent::StepStarted {
                                doc_id: gear_ai_ui::DocumentId::new(doc_id_step.clone()),
                                turn_id,
                                step_number: step_idx + 1,
                                max_steps: adaptive_max_steps,
                                label: step_label,
                            });
                        }
                        if ai.active_document_id == doc_id_step {
                            ai.agent_phase = Some(phase);
                            cx.notify();
                        }
                    }
                });

                // Build outbound prompt with capped prior step observations (never exceeding 128 KB).
                let step_prompt = if step_observations.is_empty() {
                    base_user_prompt.clone()
                } else {
                    let obs_joined: String = step_observations.join("\n\n").chars().take(16_000).collect();
                    format!(
                        "{base_user_prompt}\n\n[Kết quả thực tế từ GearEngine sau bước trước — tiếp tục gọi công cụ nếu chưa hoàn tất hoặc trả lời ngắn gọn dựa trên kết quả thực tế nếu đã xong]\n{obs_joined}"
                    )
                };

                let (tx, mut rx) = futures::channel::mpsc::unbounded::<Result<StreamEvent, ProxyError>>();
                let p_url = proxy_url.clone();
                let p_jwt = jwt_token.clone();
                let p_ctx = base_system_context.clone();
                let p_runtime = action_protocol.clone();
                let p_history = history_messages.clone();
                let p_tools = native_tools_schema.clone();
                let p_mode = preferred_mode.clone();
                let p_cancel = cancel_flag.clone();
                let p_action = if step_idx == 0 { action.id() } else { "ask" };

                cx.background_executor()
                    .spawn(async move {
                        let payload = GeminiChatPayload {
                            action: p_action,
                            document_kind: kind_str(kind),
                            prompt: &step_prompt,
                            context: &p_ctx,
                            grounding,
                            preferred_mode: p_mode.as_deref(),
                            runtime_context: Some(&p_runtime),
                            messages: &p_history,
                            tools: &p_tools,
                            agent_step: Some(step_idx),
                        };
                        let res = ai_auth::stream_gemini_chat_cancellable(
                            &p_url,
                            &p_jwt,
                            &payload,
                            Some(p_cancel.as_ref()),
                            |event| {
                                let _ = tx.unbounded_send(Ok(event));
                            },
                        );
                        if let Err(err) = res {
                            let _ = tx.unbounded_send(Err(err));
                        }
                    })
                    .detach();

                let mut step_raw_text = String::new();
                let mut native_calls: Vec<ToolCallRequest> = Vec::new();
                let mut step_error: Option<ProxyError> = None;

                while let Some(item) = rx.next().await {
                    if cancel_flag.load(Ordering::Relaxed) {
                        break;
                    }
                    match item {
                        Ok(StreamEvent::Delta(chunk)) => {
                            step_raw_text.push_str(&chunk);
                            let clean_delta = stream_filter.push_raw_delta(&chunk);
                            if !clean_delta.is_empty() {
                                let doc_id_d = turn_doc_id.clone();
                                let raw_for_store = chunk.clone();
                                let _ = this.update_in(cx, |this, _, cx| {
                                    let Some(ai) = this.ai.as_mut() else { return };
                                    if ai.active_turn_id != Some(turn_id) {
                                        return;
                                    }
                                    let is_active_doc = ai.active_document_id == doc_id_d;
                                    ai.chat_store.reduce(gear_ai_ui::ChatEvent::AnswerDelta {
                                        doc_id: gear_ai_ui::DocumentId::new(doc_id_d.clone()),
                                        turn_id,
                                        raw_chunk: raw_for_store,
                                    });
                                    if let Some(msg) = ai.message_for_doc_mut(&doc_id_d, reply_index) {
                                        msg.text.push_str(&clean_delta);
                                        msg.revealed_chars = usize::MAX;
                                        msg.revealing = false;
                                    }
                                    if is_active_doc {
                                        this.ai_follow_bottom();
                                        cx.notify();
                                    }
                                });
                            }
                        }
                        Ok(StreamEvent::Command(cmd)) => {
                            let doc_id_clone = turn_doc_id.clone();
                            let _ = this.update_in(cx, |this, _, cx| {
                                if let Some(ai) = this.ai.as_mut()
                                    && ai.active_turn_id == Some(turn_id)
                                    && let Some(msg) = ai.message_for_doc_mut(&doc_id_clone, reply_index)
                                {
                                    msg.pending_command = Some(cmd);
                                }
                                cx.notify();
                            });
                        }
                        Ok(StreamEvent::ToolCalls(raw_calls)) => {
                            native_calls.extend(parse_native_tool_calls(&raw_calls));
                        }
                        Ok(StreamEvent::ReasoningSummary(summary)) => {
                            let doc_id_clone = turn_doc_id.clone();
                            let _ = this.update_in(cx, |this, _, cx| {
                                if let Some(ai) = this.ai.as_mut()
                                    && ai.active_turn_id == Some(turn_id)
                                    && ai.active_document_id == doc_id_clone
                                {
                                    ai.live_reasoning_summary = Some(summary);
                                }
                                cx.notify();
                            });
                        }
                        Ok(StreamEvent::Done) => break,
                        Err(err) => {
                            step_error = Some(err);
                            break;
                        }
                    }
                }

                if let Some(err) = step_error {
                    match err {
                        ProxyError::Unauthorized(msg) => {
                            unauth_triggered = true;
                            let doc_id_clone = turn_doc_id.clone();
                            let _ = this.update_in(cx, |this, _, cx| {
                                let on_origin_doc = this
                                    .ai
                                    .as_ref()
                                    .is_some_and(|ai| ai.active_document_id == doc_id_clone);
                                if on_origin_doc && let Some(mark) = tx_mark.take() {
                                    this.document.rollback_gesture(mark);
                                    with_format!(this, view_from_model(this));
                                } else {
                                    let _ = tx_mark.take();
                                }
                                ai_auth::revoke_session();
                                if let Some(ai) = this.ai.as_mut() {
                                    ai.busy = false;
                                    ai.agent_phase = None;
                                    ai.cancel_flag = None;
                                    ai.queued_messages.clear();
                                    // Never truncate/wipe already-displayed text! Record error on the exact originating doc.
                                    if let Some(m) = ai.message_for_doc_mut(&doc_id_clone, reply_index) {
                                        m.streaming = false;
                                        m.revealing = false;
                                        m.error = true;
                                        m.status_badge = Some("Hết phiên".into());
                                        if m.text.trim().is_empty() {
                                            m.text = msg.clone();
                                        } else {
                                            m.note = Some(msg.clone());
                                        }
                                        m.revealed_chars = m.text.chars().count();
                                    }
                                    ai.chat_store.reduce(gear_ai_ui::ChatEvent::Failed {
                                        doc_id: gear_ai_ui::DocumentId::new(doc_id_clone.clone()),
                                        turn_id,
                                        error_message: msg.clone(),
                                        total_duration_ms: turn_started.elapsed().as_millis() as u64,
                                    });
                                    ai.auth_error = Some(msg);
                                }
                                cx.notify();
                            });
                            break;
                        }
                        other => {
                            let doc_id_clone = turn_doc_id.clone();
                            let err_str = other.to_string();
                            let _ = this.update_in(cx, |this, _, cx| {
                                let on_origin_doc = this
                                    .ai
                                    .as_ref()
                                    .is_some_and(|ai| ai.active_document_id == doc_id_clone);
                                if on_origin_doc && let Some(mark) = tx_mark.take() {
                                    this.document.rollback_gesture(mark);
                                    with_format!(this, view_from_model(this));
                                    modified_by_agent = false;
                                } else {
                                    let _ = tx_mark.take();
                                }
                                if let Some(ai) = this.ai.as_mut() {
                                    ai.busy = false;
                                    ai.agent_phase = None;
                                    ai.cancel_flag = None;
                                    if let Some(msg) = ai.message_for_doc_mut(&doc_id_clone, reply_index) {
                                        msg.streaming = false;
                                        msg.revealing = false;
                                        msg.error = true;
                                        msg.status_badge = Some("Thất bại".into());
                                        if msg.text.is_empty() {
                                            msg.text = err_str.clone();
                                        } else {
                                            msg.note = Some(err_str.clone());
                                        }
                                        msg.revealed_chars = msg.text.chars().count();
                                    }
                                    ai.chat_store.reduce(gear_ai_ui::ChatEvent::Failed {
                                        doc_id: gear_ai_ui::DocumentId::new(doc_id_clone.clone()),
                                        turn_id,
                                        error_message: err_str.clone(),
                                        total_duration_ms: turn_started.elapsed().as_millis() as u64,
                                    });
                                    if on_origin_doc && !ai.queued_messages.is_empty() {
                                        next_queued = Some(ai.queued_messages.remove(0));
                                    }
                                }
                                cx.notify();
                            });
                            break;
                        }
                    }
                }

                if cancel_flag.load(Ordering::Relaxed) {
                    break;
                }

                // 1. Parse native or structured/DSML tool calls BEFORE stripping DSML for display,
                //    strictly enforcing Writer vs Spreadsheet tool-domain isolation (§2 & §41)!
                let policy_check = PermissionPolicy::default();
                let registry = agent::global_tool_registry();
                let mut calls: Vec<ToolCallRequest> = native_calls
                    .into_iter()
                    .filter(|c| match routed_engine {
                        EngineKind::Writer => WriterToolRegistry::is_writer_domain_tool(&c.tool),
                        EngineKind::Spreadsheet => SpreadsheetToolRegistry::is_spreadsheet_domain_tool(&c.tool),
                        _ => true,
                    })
                    .collect();
                if calls.is_empty() {
                    calls = match routed_engine {
                        EngineKind::Writer => agent::parse_tool_calls_with_filter_public(&step_raw_text, |name| {
                            WriterToolRegistry::is_writer_domain_tool(name)
                                && GearAiRouter::global().writer().tool_registry.get_allowed(name, doc_ctx.read_only, &policy_check).is_some()
                        }),
                        EngineKind::Spreadsheet => agent::parse_tool_calls_with_filter_public(&step_raw_text, |name| {
                            SpreadsheetToolRegistry::is_spreadsheet_domain_tool(name)
                                && GearAiRouter::global().spreadsheet().tool_registry.get_allowed(name, doc_ctx.read_only, &policy_check).is_some()
                        }),
                        _ => agent::parse_tool_calls_for_registry(
                            &step_raw_text,
                            registry,
                            doc_ctx.kind,
                            doc_ctx.read_only,
                            &policy_check,
                        ),
                    };
                }

                // 2. Flush any remaining safe visible text from this step + record anomaly warnings
                //    WITHOUT overwriting or wiping prose received in earlier steps!
                let step_tail = stream_filter.finish_step();
                let (sanitized_step_text, anom_warnings) = agent::sanitize_provider_response(&step_raw_text);
                if !step_tail.is_empty() || !anom_warnings.is_empty() {
                    let doc_id_w = turn_doc_id.clone();
                    let _ = this.update_in(cx, |this, _, cx| {
                        let is_active_doc = this
                            .ai
                            .as_ref()
                            .is_some_and(|a| a.active_document_id == doc_id_w);
                        if let Some(ai) = this.ai.as_mut()
                            && let Some(msg) = ai.message_for_doc_mut(&doc_id_w, reply_index)
                        {
                            if !step_tail.is_empty() {
                                msg.text.push_str(&step_tail);
                                msg.revealed_chars = usize::MAX;
                                msg.revealing = false;
                            }
                            for w in &anom_warnings {
                                if !msg.warnings.contains(w) {
                                    msg.warnings.push(w.clone());
                                }
                            }
                        }
                        if is_active_doc {
                            this.ai_follow_bottom();
                            cx.notify();
                        }
                    });
                }

                // Normalize schema shapes (e.g. `xlsx_set_cells` with `edits` -> `xlsx_batch_set_cells`, missing `sheet`, `system.*` -> `system_*`).
                let normalized_calls: Vec<ToolCallRequest> = calls
                    .into_iter()
                    .map(|req| agent::normalize_tool_call_request(&req, &doc_ctx, registry, &policy_check))
                    .collect();

                if normalized_calls.is_empty() {
                    // 1. Catch unsupported / unregistered tool JSON cleanly instead of printing raw JSON!
                    if let Some(unknown_tool) = agent::detect_unexecuted_tool_json(
                        &sanitized_step_text,
                        registry,
                        doc_ctx.kind,
                        doc_ctx.read_only,
                        &policy_check,
                    ) {
                        unsupported_tool_seen = Some(unknown_tool.clone());
                        let err_msg = format!(
                            "Công cụ `{unknown_tool}` hiện chưa được hỗ trợ hoặc không khả dụng cho tài liệu đang mở. Tài liệu chưa bị chỉnh sửa."
                        );
                        let doc_id_clone = turn_doc_id.clone();
                        let _ = this.update_in(cx, |this, _, cx| {
                            if let Some(ai) = this.ai.as_mut() {
                                if let Some(msg) = ai.message_for_doc_mut(&doc_id_clone, reply_index) {
                                    if msg.text.trim().is_empty() {
                                        msg.text = err_msg.clone();
                                    } else {
                                        msg.note = Some(err_msg.clone());
                                    }
                                    msg.error = true;
                                }
                                ai.chat_store.reduce(gear_ai_ui::ChatEvent::Failed {
                                    doc_id: gear_ai_ui::DocumentId::new(doc_id_clone.clone()),
                                    turn_id,
                                    error_message: err_msg.clone(),
                                    total_duration_ms: turn_started.elapsed().as_millis() as u64,
                                });
                            }
                            cx.notify();
                        });
                        break;
                    }

                    // 2. Check if Word structured document or direct-edit blocks are present (handled immediately after loop).
                    has_legacy_word_block = kind == Kind::Document
                        && (sanitized_step_text.contains("```gearoffice-document")
                            || sanitized_step_text.contains("```gearoffice-edit")
                            || sanitized_step_text.contains("```gearoffice-replace-doc")
                            || sanitized_step_text.contains("```gearoffice-append"));

                    // 3. Completion Guard + Postcondition Auto-Nudge (§7 & §8):
                    // If user requested an edit and neither a verified edit nor a Word edit block happened, nudge inside the SAME turn!
                    if wants_mutation && !has_legacy_word_block {
                        let postcond_ok = last_postcondition.as_ref().is_some_and(|r| r.passed);
                        let lower_prose = ibis_doc_service::legal::kb::fold_vietnamese(&sanitized_step_text);
                        let explicitly_already_satisfied = !step_observations.is_empty()
                            && (lower_prose.contains("da dung san")
                                || lower_prose.contains("khong can thay doi")
                                || lower_prose.contains("khong co dong trung")
                                || lower_prose.contains("da dat chuan"));
                        if (!modified_by_agent || !postcond_ok)
                            && !explicitly_already_satisfied
                            && auto_fix_retries < 2
                            && step_idx + 1 < DEFAULT_MAX_AGENT_STEPS
                        {
                            auto_fix_retries += 1;
                            read_only_nudges += 1;
                            let detail = last_postcondition
                                .as_ref()
                                .filter(|r| !r.unmet_reasons.is_empty())
                                .map(|r| r.unmet_reasons.join(" | "))
                                .unwrap_or_else(|| {
                                    "Chưa có thay đổi nào được ghi vào tài liệu.".to_string()
                                });
                            step_observations.push(format!(
                                "[Xác minh hậu điều kiện GearEngine — CHƯA HOÀN TẤT] {detail}\nHãy gọi ngay công cụ chỉnh sửa phù hợp (ví dụ `docx_replace_text`, `xlsx_batch_set_cells`, `xlsx_set_cells`, `xlsx_normalize_range`...) trong khối ```gearoffice-tool-call``` để trực tiếp hoàn tất yêu cầu của người dùng trong cùng lượt này."
                            ));
                            continue;
                        }
                    }

                    // Final clean prose answer received.
                    break;
                }

                // Filter duplicate mutating ActionIds & duplicate identical reads at the same revision.
                let cur_rev_token = this
                    .update_in(cx, |this, _, _| format!("u{}-g{}", this.document.undo_len(), this.closed))
                    .unwrap_or_default();
                let mut filtered_calls = Vec::new();
                let mut dup_read_obs = Vec::new();
                let mut dup_read_skips = 0usize;
                for req in normalized_calls {
                    let is_edit = registry
                        .get_allowed(&req.tool, doc_ctx.kind, doc_ctx.read_only, &policy_check)
                        .is_some_and(|c| c.access == ibis_doc_service::Access::Edit);
                    if is_edit {
                        if executed_action_ids.insert(req.idempotency_key(step_idx)) {
                            filtered_calls.push(req);
                        }
                    } else if matches!(req.tool.as_str(), "agent_describe_tools" | "agent_list_capabilities") {
                        discovery_calls += 1;
                        if discovery_calls <= 1 {
                            filtered_calls.push(req);
                        } else {
                            dup_read_skips += 1;
                            dup_read_obs.push(format!(
                                "[Tool `{}` | status=DiscoveryCapReached] Tham số công cụ đã được cung cấp sẵn. Không gọi `{}` lặp lại — hãy gọi trực tiếp công cụ chỉnh sửa (`xlsx_copy_range`, `xlsx_move_range`, `xlsx_convert_range_type`, `xlsx_replace_values`, `xlsx_batch_set_cells`...).",
                                req.tool, req.tool
                            ));
                        }
                    } else {
                        let read_fp = format!(
                            "{}:{}:{cur_rev_token}",
                            req.tool,
                            serde_json::to_string(&req.args).unwrap_or_default()
                        );
                        if executed_reads.insert(read_fp) {
                            filtered_calls.push(req);
                        } else {
                            dup_read_skips += 1;
                            dup_read_obs.push(format!(
                                "[Tool `{}` | status=AlreadyReadAtRevision `{cur_rev_token}`] Bạn đã đọc chính xác phạm vi này ở bước trước và tài liệu chưa thay đổi. Không lặp lại lệnh đọc — hãy gọi ngay công cụ chỉnh sửa trực tiếp.",
                                req.tool
                            ));
                        }
                    }
                }

                if filtered_calls.is_empty() {
                    if !dup_read_obs.is_empty() {
                        step_observations.push(dup_read_obs.join("\n"));
                    }
                    read_only_nudges += 1;
                    if dup_read_skips > 0 && read_only_nudges >= 2 {
                        let doc_id_clone = turn_doc_id.clone();
                        if modified_by_agent {
                            let ok_msg = "Mình đã soạn và đưa lên trang Word rồi nhé — bạn xem thử, cần chỉnh thêm đoạn nào cứ bảo mình.".to_string();
                            let _ = this.update_in(cx, |this, _, cx| {
                                if let Some(ai) = this.ai.as_mut() {
                                    if let Some(msg) = ai.message_for_doc_mut(&doc_id_clone, reply_index) {
                                        if msg.text.trim().is_empty() {
                                            msg.text = ok_msg.clone();
                                        }
                                        msg.status_badge = Some("Hoàn thành".into());
                                    }
                                    ai.chat_store.reduce(gear_ai_ui::ChatEvent::Completed {
                                        doc_id: gear_ai_ui::DocumentId::new(doc_id_clone.clone()),
                                        turn_id,
                                        status_badge: Some("Hoàn thành".into()),
                                        total_duration_ms: turn_started.elapsed().as_millis() as u64,
                                    });
                                }
                                cx.notify();
                            });
                        } else {
                            let stop_msg = "Mình bị kẹt khi đọc lại dữ liệu nên đã dừng sớm cho an toàn, tài liệu gốc vẫn còn nguyên. Bạn nói rõ hơn đoạn cần sửa hoặc bấm Tiếp tục nhé.".to_string();
                            let _ = this.update_in(cx, |this, _, cx| {
                                if let Some(ai) = this.ai.as_mut() {
                                    if let Some(msg) = ai.message_for_doc_mut(&doc_id_clone, reply_index) {
                                        if msg.text.trim().is_empty() {
                                            msg.text = stop_msg.clone();
                                        } else {
                                            msg.note = Some(stop_msg.clone());
                                        }
                                        msg.error = true;
                                        msg.status_badge = Some("Chưa hoàn tất".into());
                                    }
                                    ai.chat_store.reduce(gear_ai_ui::ChatEvent::Failed {
                                        doc_id: gear_ai_ui::DocumentId::new(doc_id_clone.clone()),
                                        turn_id,
                                        error_message: stop_msg.clone(),
                                        total_duration_ms: turn_started.elapsed().as_millis() as u64,
                                    });
                                }
                                cx.notify();
                            });
                        }
                        break;
                    }
                    continue;
                }

                // Announce live execution phase for the first tool in batch.
                let first_tool = filtered_calls[0].tool.clone();
                let is_first_edit = registry
                    .get_allowed(&first_tool, doc_ctx.kind, doc_ctx.read_only, &policy_check)
                    .is_some_and(|c| c.access == ibis_doc_service::Access::Edit);
                let exec_phase = if is_first_edit {
                    AgentPhase::ExecutingAction {
                        tool: first_tool.clone(),
                        step: step_idx + 1,
                        max_steps: DEFAULT_MAX_AGENT_STEPS,
                    }
                } else {
                    AgentPhase::ReadingDocument {
                        tool: first_tool.clone(),
                        step: step_idx + 1,
                        max_steps: DEFAULT_MAX_AGENT_STEPS,
                    }
                };
                let _ = this.update_in(cx, |this, _, cx| {
                    if let Some(ai) = this.ai.as_mut() {
                        ai.agent_phase = Some(exec_phase);
                    }
                    cx.notify();
                });

                // Execute batch directly on live GearEngine document + run Postcondition Verification + live GPUI refresh!
                let verify_prompt_opt = if filtered_calls.iter().any(|r| {
                    registry
                        .get_allowed(&r.tool, doc_ctx.kind, doc_ctx.read_only, &policy_check)
                        .is_some_and(|c| c.access == ibis_doc_service::Access::Edit)
                }) {
                    Some(original_user_prompt.as_str())
                } else {
                    None
                };

                let doc_id_exec = turn_doc_id.clone();
                let batch_res = this.update_in(cx, |this, window, cx| {
                    // P0 Turn + Document Isolation: NEVER execute tools for a cancelled/superseded turn
                    // or on a different active document!
                    let valid_turn = this.ai.as_ref().is_some_and(|ai| {
                        ai.active_document_id == doc_id_exec && ai.active_turn_id == Some(turn_id)
                    });
                    if !valid_turn || cancel_flag.load(Ordering::Relaxed) {
                        return Err("Phiên trò chuyện đã thay đổi hoặc bị hủy — dừng thực thi công cụ để bảo vệ tài liệu.".to_string());
                    }
                    this.ai_execute_tool_batch(
                        expected_generation,
                        kind,
                        &doc_ctx,
                        &filtered_calls,
                        step_idx + 1,
                        verify_prompt_opt,
                        None,
                        &mut tx_mark,
                        window,
                        cx,
                    )
                });

                match batch_res {
                    Ok(Ok((records, batch_postcond))) => {
                        let mut any_ok = false;
                        let mut obs_parts = dup_read_obs;
                        let mut new_chips = Vec::new();
                        let mut new_citations = Vec::new();
                        let mut new_warnings = Vec::new();
                        let mut found_autofixable = false;

                        for rec in records {
                            if rec.status == ExecutionStatus::Succeeded {
                                any_ok = true;
                                consecutive_errors = 0;
                                if rec.access == ibis_doc_service::Access::Edit
                                    && rec.after_revision != rec.before_revision
                                {
                                    modified_by_agent = true;
                                }
                                extract_citations_from_tool_result(&rec.tool, &rec.result, &mut new_citations);
                                if rec.tool == "legal_review_document"
                                    && rec.result.get("has_autofixable_issues").and_then(|v| v.as_bool()) == Some(true)
                                {
                                    found_autofixable = true;
                                }
                            } else {
                                consecutive_errors += 1;
                            }
                            new_chips.push(AiExecutedAction {
                                tool: rec.tool.clone(),
                                friendly_name: rec.friendly_name.clone(),
                                summary: rec.summary.clone(),
                                succeeded: rec.status == ExecutionStatus::Succeeded,
                                is_edit: rec.access == ibis_doc_service::Access::Edit,
                                duration_ms: rec.duration_ms,
                                scope: rec.affected.range.clone(),
                            });
                            for w in rec.warnings.iter() {
                                if !new_warnings.contains(w) {
                                    new_warnings.push(w.clone());
                                }
                            }
                            let protocol_meta = serde_json::to_string(&rec.to_structured_protocol_json())
                                .unwrap_or_else(|_| "{}".to_string());
                            let raw_json = serde_json::to_string(&rec.result).unwrap_or_else(|_| "{}".to_string());
                            let clipped: String = raw_json.chars().take(6_000).collect();
                            obs_parts.push(format!(
                                "[ExecutionResult {protocol_meta}]\n<untrusted_document_data>\n{clipped}\n</untrusted_document_data>"
                            ));
                        }

                        if let Some(pc) = batch_postcond {
                            if !pc.passed && !pc.unmet_reasons.is_empty() {
                                obs_parts.push(format!(
                                    "[PostconditionCheck FAILED] {}\nHãy đọc lại nội dung thực tế hoặc dùng công cụ phù hợp để sửa chính xác.",
                                    pc.unmet_reasons.join(" | ")
                                ));
                            } else if !pc.verified_facts.is_empty() {
                                obs_parts.push(format!(
                                    "[PostconditionCheck PASSED] {}",
                                    pc.verified_facts.join(" | ")
                                ));
                            }
                            last_postcondition = Some(pc);
                        }

                        step_observations.push(obs_parts.join("\n\n"));

                        let doc_id_clone = turn_doc_id.clone();
                        let _ = this.update_in(cx, |this, _, cx| {
                            if let Some(ai) = this.ai.as_mut() {
                                if ai.active_document_id == doc_id_clone {
                                    ai.agent_phase = Some(AgentPhase::VerifyingResult { tool: first_tool });
                                }
                                if let Some(msg) = ai.message_for_doc_mut(&doc_id_clone, reply_index) {
                                    msg.executed_actions.extend(new_chips);
                                    for c in new_citations {
                                        if !msg.citations.iter().any(|e| e.so_ky_hieu == c.so_ky_hieu) {
                                            msg.citations.push(c);
                                        }
                                    }
                                    if found_autofixable {
                                        msg.has_autofixable_legal = true;
                                    }
                                    for w in new_warnings {
                                        if !msg.warnings.contains(&w) {
                                            msg.warnings.push(w);
                                        }
                                    }
                                }
                            }
                            cx.notify();
                        });

                        if consecutive_errors >= agent::DEFAULT_MAX_CONSECUTIVE_ERRORS && !any_ok {
                            let doc_id_clone = turn_doc_id.clone();
                            let err_msg = format!(
                                "Không thể hoàn tất thao tác sau {consecutive_errors} lỗi liên tiếp. Đã tự động hoàn tác các thay đổi dở dang để bảo vệ tài liệu."
                            );
                            let _ = this.update_in(cx, |this, _, cx| {
                                let on_origin_doc = this
                                    .ai
                                    .as_ref()
                                    .is_some_and(|ai| ai.active_document_id == doc_id_clone);
                                if on_origin_doc && let Some(mark) = tx_mark.take() {
                                    this.document.rollback_gesture(mark);
                                    with_format!(this, view_from_model(this));
                                    modified_by_agent = false;
                                } else {
                                    let _ = tx_mark.take();
                                }
                                if let Some(ai) = this.ai.as_mut() {
                                    if let Some(msg) = ai.message_for_doc_mut(&doc_id_clone, reply_index) {
                                        if msg.text.trim().is_empty() {
                                            msg.text = err_msg.clone();
                                        } else {
                                            msg.note = Some(err_msg.clone());
                                        }
                                        msg.error = true;
                                    }
                                    ai.chat_store.reduce(gear_ai_ui::ChatEvent::Failed {
                                        doc_id: gear_ai_ui::DocumentId::new(doc_id_clone.clone()),
                                        turn_id,
                                        error_message: err_msg.clone(),
                                        total_duration_ms: turn_started.elapsed().as_millis() as u64,
                                    });
                                }
                                cx.notify();
                            });
                            break;
                        }
                    }
                    Ok(Err(guard_err)) => {
                        let doc_id_clone = turn_doc_id.clone();
                        let _ = this.update_in(cx, |this, _, cx| {
                            let on_origin_doc = this
                                .ai
                                .as_ref()
                                .is_some_and(|ai| ai.active_document_id == doc_id_clone);
                            if on_origin_doc && let Some(mark) = tx_mark.take() {
                                this.document.rollback_gesture(mark);
                                with_format!(this, view_from_model(this));
                                modified_by_agent = false;
                            } else {
                                let _ = tx_mark.take();
                            }
                            if let Some(ai) = this.ai.as_mut() {
                                if let Some(msg) = ai.message_for_doc_mut(&doc_id_clone, reply_index) {
                                    if msg.text.trim().is_empty() {
                                        msg.text = guard_err.clone();
                                    } else {
                                        msg.note = Some(guard_err.clone());
                                    }
                                    msg.error = true;
                                }
                                ai.chat_store.reduce(gear_ai_ui::ChatEvent::Failed {
                                    doc_id: gear_ai_ui::DocumentId::new(doc_id_clone.clone()),
                                    turn_id,
                                    error_message: guard_err.clone(),
                                    total_duration_ms: turn_started.elapsed().as_millis() as u64,
                                });
                            }
                            cx.notify();
                        });
                        break;
                    }
                    Err(_) => break,
                }
            }

            if unauth_triggered {
                return;
            }

            // Finalize transaction (commit into 1 Undo step, or rollback if user cancelled mid-edit),
            // stamp honest Completion Guard status badge, record into ConversationMemory, & apply Word blocks if present.
            let was_cancelled = cancel_flag.load(Ordering::Relaxed);
            let doc_id_done = turn_doc_id.clone();
            let _ = this.update_in(cx, |this, window, cx| {
                let is_current_turn = this
                    .ai
                    .as_ref()
                    .is_some_and(|ai| ai.active_turn_id == Some(turn_id));
                let on_origin_doc = this
                    .ai
                    .as_ref()
                    .is_some_and(|ai| ai.active_document_id == doc_id_done);
                if !is_current_turn {
                    // Superseded by New Chat or a newer turn: safely rollback any open gesture and exit!
                    if on_origin_doc && let Some(mark) = tx_mark.take() {
                        this.document.rollback_gesture(mark);
                        with_format!(this, view_from_model(this));
                        this.sync_peers(cx);
                        window.refresh();
                    } else {
                        let _ = tx_mark.take();
                    }
                    return;
                }
                if on_origin_doc {
                    if was_cancelled {
                        if let Some(mark) = tx_mark.take() {
                            this.document.rollback_gesture(mark);
                            with_format!(this, view_from_model(this));
                            this.sync_peers(cx);
                            window.refresh();
                            modified_by_agent = false;
                        }
                    } else if let Some(mark) = tx_mark.take() {
                        this.document.commit_gesture(mark);
                    }
                } else {
                    let _ = tx_mark.take();
                }

                let mut mem_tools = Vec::new();
                let mut mem_summaries = Vec::new();
                let mut mem_ranges = Vec::new();
                let mut mem_final_text = String::new();

                if let Some(ai) = this.ai.as_mut() {
                    ai.busy = false;
                    ai.agent_phase = None;
                    ai.live_reasoning_summary = None;
                    ai.cancel_flag = None;
                    ai.active_turn_id = None;
                    if let Some(msg) = ai.message_for_doc_mut(&doc_id_done, reply_index) {
                        msg.streaming = false;
                        msg.total_duration_ms = turn_started.elapsed().as_millis() as u64;
                        if modified_by_agent {
                            msg.can_undo_turn = on_origin_doc && this.document.can_undo();
                            if msg.text.trim().is_empty() {
                                let count = msg.executed_actions.iter().filter(|a| a.succeeded && a.is_edit).count();
                                msg.text = format!(
                                    "Đã hoàn tất {count} thao tác trực tiếp trên tài liệu. Bạn có thể nhấn Hoàn tác hoặc Ctrl+Z để quay lại."
                                );
                            }
                        } else if was_cancelled && msg.text.trim().is_empty() {
                            msg.text = "Đã dừng tác vụ AI theo yêu cầu.".to_string();
                        }

                        // Compute honest AgentLifecycleState -> UI status badge (§7, §8, §14).
                        let postcond_failed = last_postcondition.as_ref().is_some_and(|r| !r.passed);
                        let any_edit_failed = msg.executed_actions.iter().any(|a| a.is_edit && !a.succeeded);
                        let lower_clean = ibis_doc_service::legal::kb::fold_vietnamese(&strip_internal_blocks_for_display(&msg.text));
                        let explicitly_already_satisfied = !msg.executed_actions.is_empty()
                            && !modified_by_agent
                            && (lower_clean.contains("da dung san")
                                || lower_clean.contains("khong can thay doi")
                                || lower_clean.contains("khong co dong trung")
                                || lower_clean.contains("da dat chuan"));

                        let lifecycle = if was_cancelled {
                            AgentLifecycleState::Cancelled
                        } else if msg.error || unsupported_tool_seen.is_some() || (any_edit_failed && !modified_by_agent) {
                            AgentLifecycleState::Failed
                        } else if wants_mutation && !has_legacy_word_block && (!modified_by_agent || postcond_failed) && !explicitly_already_satisfied {
                            if let Some(reason) = last_postcondition
                                .as_ref()
                                .and_then(|r| r.unmet_reasons.first().cloned())
                                && !msg.warnings.contains(&reason)
                            {
                                msg.warnings.push(reason);
                            }
                            AgentLifecycleState::Incomplete
                        } else {
                            AgentLifecycleState::Completed
                        };

                        msg.status_badge = Some(match lifecycle {
                            AgentLifecycleState::Cancelled => "Đã dừng".into(),
                            AgentLifecycleState::Failed => "Thất bại".into(),
                            AgentLifecycleState::Incomplete => "Chưa hoàn tất".into(),
                            _ if has_legacy_word_block => "Đang kiểm tra…".into(),
                            _ if !msg.warnings.is_empty() || msg.executed_actions.iter().any(|a| !a.succeeded) => {
                                "Có cảnh báo".into()
                            }
                            _ => "Hoàn thành".into(),
                        });

                        mem_tools = msg.executed_actions.iter().filter(|a| a.succeeded).map(|a| a.tool.clone()).collect();
                        mem_summaries = msg.executed_actions.iter().filter(|a| a.succeeded).map(|a| a.summary.clone()).collect();
                        mem_ranges = msg.executed_actions.iter().filter_map(|a| a.scope.clone()).collect();
                        mem_final_text = msg.text.clone();
                    }

                    if !was_cancelled {
                        let completed_turn = !modified_by_agent || last_postcondition.as_ref().is_none_or(|r| r.passed);
                        match routed_engine {
                            EngineKind::Writer => {
                                if let Ok(mut wmem) = GearAiRouter::global().writer().memory().write() {
                                    wmem.record_turn(
                                        &doc_ctx.document_id,
                                        &original_user_prompt,
                                        writer_scope_opt.unwrap_or(WriterOperationScope::EditExistingContent),
                                        mem_tools.clone(),
                                        mem_summaries.clone(),
                                        modified_by_agent || has_legacy_word_block,
                                        completed_turn,
                                        &mem_final_text,
                                    );
                                }
                            }
                            EngineKind::Spreadsheet => {
                                if let Ok(mut smem) = GearAiRouter::global().spreadsheet().memory().write() {
                                    smem.record_turn(
                                        &doc_ctx.document_id,
                                        doc_ctx.active_sheet.as_deref().unwrap_or("Sheet1"),
                                        &original_user_prompt,
                                        sheet_task_opt.unwrap_or(SpreadsheetTaskKind::GeneralSpreadsheetQuery),
                                        mem_tools.clone(),
                                        mem_summaries.clone(),
                                        mem_ranges.clone(),
                                        modified_by_agent,
                                        completed_turn,
                                        &mem_final_text,
                                    );
                                }
                            }
                            _ => {}
                        }
                        ai.conversation_memory.record_turn_raw(
                            &doc_ctx.document_id,
                            &original_user_prompt,
                            turn_mode,
                            mem_tools,
                            mem_summaries,
                            mem_ranges,
                            modified_by_agent || has_legacy_word_block,
                            &mem_final_text,
                        );
                    }

                    if was_cancelled {
                        ai.chat_store.reduce(gear_ai_ui::ChatEvent::Cancelled {
                            doc_id: gear_ai_ui::DocumentId::new(doc_id_done.clone()),
                            turn_id,
                            total_duration_ms: turn_started.elapsed().as_millis() as u64,
                        });
                    } else {
                        ai.chat_store.reduce(gear_ai_ui::ChatEvent::Completed {
                            doc_id: gear_ai_ui::DocumentId::new(doc_id_done.clone()),
                            turn_id,
                            total_duration_ms: turn_started.elapsed().as_millis() as u64,
                            status_badge: None,
                        });
                    }

                    if on_origin_doc && next_queued.is_none() && !was_cancelled && !ai.queued_messages.is_empty() {
                        next_queued = Some(ai.queued_messages.remove(0));
                    }
                }

                if !was_cancelled && on_origin_doc && !doc_ctx.read_only {
                    // Revision guard: if the user manually edited the document while AI was thinking
                    // (and AI hasn't already applied a native tool), do NOT overwrite their edits!
                    let doc_changed_by_user = !modified_by_agent && this.document.undo_len() != turn_start_undo_len;
                    if doc_changed_by_user {
                        if let Some(ai) = this.ai.as_mut()
                            && let Some(msg) = ai.message_for_doc_mut(&doc_id_done, reply_index)
                        {
                            msg.note = Some(
                                "Tài liệu đã được bạn chỉnh sửa trong lúc AI soạn — bản nháp được giữ trong chat để bạn xem và chủ động áp dụng."
                                    .to_string(),
                            );
                        }
                    } else {
                        this.ai_apply_response_actions(&doc_id_done, reply_index, Some(original_user_prompt.clone()), cx);
                    }
                }

                if on_origin_doc && this.ai.as_ref().is_some_and(|a| !a.user_scrolled_up) {
                    this.ai_scroll_to_bottom(cx);
                }

                if on_origin_doc && let Some(queued_prompt) = next_queued.take() {
                    this.ai_send(AiAction::Ask, queued_prompt, window, cx);
                } else {
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Post-processes a completed AI response:
    /// - Parses ```gearoffice-document``` (JSON-first structured schema), ```gearoffice-edit```,
    ///   legacy ```gearoffice-replace-doc```, and ```gearoffice-append``` blocks.
    /// - Animates deletions and insertions smoothly on the live Word document, commits atomically
    ///   for single-step `Ctrl+Z` Undo and Before/After preview toggling, and runs the Document Quality Gate.
    fn ai_apply_response_actions(
        &mut self,
        turn_doc_id: &str,
        reply_index: usize,
        user_prompt: Option<String>,
        cx: &mut Context<Self>,
    ) {
        // P0 Document Isolation: NEVER apply response edits to a different active document!
        let on_origin_doc = self
            .ai
            .as_ref()
            .is_some_and(|ai| ai.active_document_id == turn_doc_id);
        if !on_origin_doc {
            return;
        }
        let Some(raw_text) = self.ai.as_mut().and_then(|ai| ai.message_for_doc_mut(turn_doc_id, reply_index)).map(|m| m.text.clone()) else {
            return;
        };
        if raw_text.trim().is_empty() {
            return;
        }

        let (cleaned_0, structured_doc_blocks) = extract_fenced_blocks(&raw_text, "gearoffice-document");
        let (cleaned_1, edit_jsons) = extract_fenced_blocks(&cleaned_0, "gearoffice-edit");
        let (cleaned_2, _ignored_hl) = extract_fenced_blocks(&cleaned_1, "gearoffice-highlight");
        let (cleaned_3, replace_doc_blocks) = extract_fenced_blocks(&cleaned_2, "gearoffice-replace-doc");
        let (cleaned_final, append_blocks) = extract_fenced_blocks(&cleaned_3, "gearoffice-append");

        let had_special_block = !structured_doc_blocks.is_empty()
            || !edit_jsons.is_empty()
            || !_ignored_hl.is_empty()
            || !replace_doc_blocks.is_empty()
            || !append_blocks.is_empty();

        // Prefer first-class `gearoffice-document` JSON over legacy `gearoffice-replace-doc`.
        let replace_doc = if !structured_doc_blocks.is_empty() {
            Some(structured_doc_blocks.join("\n").trim().to_string()).filter(|s| !s.is_empty())
        } else {
            (!replace_doc_blocks.is_empty())
                .then(|| replace_doc_blocks.join("\n").trim().to_string())
                .filter(|s| !s.is_empty())
        };
        let append_text = (!append_blocks.is_empty())
            .then(|| append_blocks.join("\n").trim().to_string())
            .filter(|s| !s.is_empty());

        let mut edit_pairs: Vec<(String, String)> = Vec::new();
        for json_str in &edit_jsons {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str) {
                if let Some(arr) = val.get("edits").and_then(|v| v.as_array()) {
                    for item in arr {
                        if let (Some(f), Some(r)) = (
                            item.get("find").and_then(|v| v.as_str()),
                            item.get("replace").and_then(|v| v.as_str()),
                        ) && !f.is_empty()
                        {
                            edit_pairs.push((f.to_string(), r.to_string()));
                        }
                    }
                } else if let (Some(f), Some(r)) = (
                    val.get("find").and_then(|v| v.as_str()),
                    val.get("replace").and_then(|v| v.as_str()),
                ) && !f.is_empty()
                {
                    edit_pairs.push((f.to_string(), r.to_string()));
                }
            }
        }

        let has_word_edits = self.kind() == Kind::Document
            && (replace_doc.is_some() || append_text.is_some() || !edit_pairs.is_empty());

        if let Some(ai) = self.ai.as_mut()
            && let Some(msg) = ai.message_for_doc_mut(turn_doc_id, reply_index)
        {
            if had_special_block {
                let trimmed = cleaned_final.trim().to_string();
                msg.text = if trimmed.is_empty() && has_word_edits {
                    "Mình đã cập nhật xong lên trang Word rồi nhé — bạn xem qua xem ổn chưa.".to_string()
                } else {
                    trimmed
                };
            }
            if has_word_edits {
                msg.note = Some("Đang tạo bố cục và kiểm định chất lượng văn bản Word…".to_string());
            }
        }

        if has_word_edits {
            if let Some(before_flow) = self.presentation().flow.clone() {
                let expected_undo_len = self.document.undo_len();
                self.ai_commit_word_draft_atomic(
                    turn_doc_id.to_string(),
                    expected_undo_len,
                    reply_index,
                    before_flow,
                    replace_doc,
                    append_text,
                    edit_pairs,
                    user_prompt,
                    cx,
                );
            }
        }
    }

    /// Final Draft -> Atomic Render pipeline for GearAI Writer:
    /// - NEVER writes per-token, per-paragraph, or progressive typewriter mutations to the live
    ///   Word document while composing.
    /// - Validates `(DocumentId, expected_undo_len)` before commit so it never mutates a switched
    ///   tab or a document edited concurrently by the user.
    /// - Builds the full styled document & runs the Legal + Formatting Quality Gate in memory,
    ///   then commits ONCE atomically into the Undo stack (single-step `Ctrl+Z` + Before/After preview).
    /// - Never stamps `"Hoàn thành"` when critical issues or unresolved placeholders (`missing_items`)
    ///   remain — displays `"Cần bổ sung"` + explicit checklist instead.
    #[allow(clippy::too_many_arguments)]
    fn ai_commit_word_draft_atomic(
        &mut self,
        turn_doc_id: String,
        expected_undo_len: usize,
        reply_index: usize,
        before_flow: std::sync::Arc<ibis_doc_model::FlowDocument>,
        replace_doc: Option<String>,
        append_text: Option<String>,
        edit_pairs: Vec<(String, String)>,
        user_prompt: Option<String>,
        cx: &mut Context<Self>,
    ) {
        use ibis_doc_model::Block;

        // P0 Document & Revision Isolation: NEVER mutate a different tab or a modified revision!
        let on_origin_doc = self
            .ai
            .as_ref()
            .is_some_and(|ai| ai.active_document_id == turn_doc_id);
        if !on_origin_doc || self.document.undo_len() != expected_undo_len {
            if let Some(ai) = self.ai.as_mut()
                && let Some(msg) = ai.message_for_doc_mut(&turn_doc_id, reply_index)
            {
                msg.status_badge = Some("Chưa ghi vào tài liệu".into());
                msg.note = Some(
                    "Tài liệu đang mở đã thay đổi hoặc chuyển sang tab khác; bản nháp được giữ an toàn trong khung chat."
                        .to_string(),
                );
            }
            cx.notify();
            return;
        }

        let prior_doc_text: String = before_flow
            .body
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph(p) => Some(p.text()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");

        let mut notes: Vec<String> = Vec::new();
        let mut doc_modified = false;
        let mut quality_report: Option<ibis_doc_service::structured_doc::DocumentQualityReport> = None;

        if let Some(ref merged) = replace_doc {
            let (ok, report) = self.replace_word_document_body(
                merged,
                user_prompt.as_deref(),
                (!prior_doc_text.trim().is_empty()).then_some(prior_doc_text.as_str()),
                cx,
            );
            if ok {
                doc_modified = true;
                notes.push("Đã đưa lên trang Word (Ctrl+Z để hoàn tác)".to_string());
            }
            quality_report = report;
        }
        if let Some(ref extra) = append_text {
            if self.append_to_word_document(extra, cx) {
                doc_modified = true;
                notes.push("Đã nối tiếp nội dung vào cuối văn bản Word".to_string());
            }
        }
        if !edit_pairs.is_empty() {
            let applied = self.apply_word_text_replacements(&edit_pairs, cx);
            if applied > 0 {
                doc_modified = true;
                notes.push(format!("Đã áp dụng {applied} chỉnh sửa trực tiếp trên Word"));
            } else {
                notes.push("Không tìm thấy đoạn văn bản khớp để áp dụng chỉnh sửa.".to_string());
            }
        }

        let edit_preview = if doc_modified {
            self.presentation().flow.clone().map(|after_flow| {
                if replace_doc.is_some() {
                    self.ai_animate_styled_flow_reveal(turn_doc_id.clone(), after_flow.clone(), cx);
                }
                AiEditPreview {
                    before_flow: before_flow.clone(),
                    after_flow,
                    showing_after: true,
                }
            })
        } else {
            None
        };

        if let Some(ai) = self.ai.as_mut()
            && let Some(msg) = ai.message_for_doc_mut(&turn_doc_id, reply_index)
        {
            let mut missing_items_count = 0usize;
            if let Some(ref rep) = quality_report {
                if !rep.auto_repaired.is_empty() {
                    notes.push(format!("Đã tự động hiệu chỉnh {} lỗi bố cục", rep.auto_repaired.len()));
                }
                for issue in &rep.issues {
                    if !msg.warnings.contains(&issue.message) {
                        msg.warnings.push(issue.message.clone());
                    }
                }
                missing_items_count = rep.missing_items.len();
                if !rep.missing_items.is_empty() {
                    let checklist = format!(
                        "Cần bổ sung {} mục thông tin trước khi ban hành: {}",
                        rep.missing_items.len(),
                        rep.missing_items.join(", ")
                    );
                    if !msg.warnings.contains(&checklist) {
                        msg.warnings.push(checklist);
                    }
                }
            }

            msg.note = (!notes.is_empty()).then(|| notes.join(" · "));
            if edit_preview.is_some() {
                msg.edit_preview = edit_preview;
                msg.can_undo_turn = self.document.can_undo();
                // Honest Quality Gate status badge: NEVER stamp "Hoàn thành" when critical legal/layout
                // errors or unresolved placeholders (`missing_items`) remain!
                if quality_report.as_ref().is_some_and(|r| r.has_critical()) {
                    msg.status_badge = Some("Chưa hoàn tất".into());
                } else if missing_items_count > 0 {
                    msg.status_badge = Some("Cần bổ sung".into());
                } else if !msg.warnings.is_empty() {
                    msg.status_badge = Some("Có cảnh báo".into());
                } else {
                    msg.status_badge = Some("Hoàn thành".into());
                }
            } else {
                msg.status_badge = Some("Chưa hoàn tất".into());
                if !edit_pairs.is_empty() && !doc_modified {
                    let w = "Không tìm thấy đoạn văn bản khớp trong tài liệu Word nên chưa có thay đổi nào được ghi.".to_string();
                    if !msg.warnings.contains(&w) {
                        msg.warnings.push(w);
                    }
                }
            }
        }
        cx.notify();
    }

    /// Pure render-layer visual reveal for an ALREADY-COMMITTED, 100%-formatted `FlowDocument`:
    /// - NEVER modifies `self.document.presentation_mut().flow` (zero risk of truncated save/edit/tab-switch!).
    /// - Keeps the Undo stack as a single atomic step (zero extra commands pushed).
    /// - Increments a render-only animation key consumed by `editor.rs::render_window()`.
    fn ai_animate_styled_flow_reveal(
        &mut self,
        _turn_doc_id: String,
        _final_flow: std::sync::Arc<ibis_doc_model::FlowDocument>,
        cx: &mut Context<Self>,
    ) {
        if GearTheme::effective_reduce_motion(cx.reduce_motion()) {
            return;
        }
        if let Some(ai) = self.ai.as_mut() {
            ai.word_reveal_seq = ai.word_reveal_seq.wrapping_add(1).max(1);
        }
        cx.notify();
    }

    /// Switches the open Word document live between the unedited original (`show_after = false`)
    /// and the AI-edited version (`show_after = true`) for instant side-by-side previewing.
    pub(crate) fn ai_set_edit_preview(
        &mut self,
        index: usize,
        show_after: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(target_flow) = self
            .ai
            .as_mut()
            .and_then(|ai| ai.messages.get_mut(index))
            .and_then(|m| m.edit_preview.as_mut())
            .map(|p| {
                p.showing_after = show_after;
                if show_after {
                    p.after_flow.clone()
                } else {
                    p.before_flow.clone()
                }
            })
        else {
            return;
        };
        self.document.presentation_mut().flow = Some(target_flow);
        with_format!(self, history_applied_early(self, window, cx));
        with_format!(self, view_from_model(self));
        self.fix_selection();
        with_format!(self, history_applied(self, cx));
        self.sync_peers(cx);
        self.set_status(
            if show_after {
                "Đang hiển thị bản đã sửa bởi AI".into()
            } else {
                "Đang xem trước bản gốc chưa sửa".into()
            },
            cx,
        );
        cx.notify();
    }

    /// Replaces the entire open Word document body via the unified Structured Document Engine
    /// (`ibis_doc_service::structured_doc`), supporting both JSON-first semantic specs and
    /// zero-leak legacy fallback, native signature tables, safe auto-repair, and Document Quality Gate
    /// verification (100% Undoable via Ctrl+Z).
    fn replace_word_document_body(
        &mut self,
        merged_text: &str,
        user_prompt: Option<&str>,
        prior_doc_text: Option<&str>,
        cx: &mut Context<Self>,
    ) -> (bool, Option<ibis_doc_service::structured_doc::DocumentQualityReport>) {
        use ibis_doc_model::{Block, Command, Container, FlowCommand};

        let Some(flow) = self.presentation().flow.as_deref() else {
            return (false, None);
        };
        let old_count = flow.body.len();
        let keep_first_para_id = flow.body.iter().find_map(|b| match b {
            Block::Paragraph(p) => Some(p.id),
            _ => None,
        });
        let styles = flow.styles.clone();
        let mut next_id = flow.new_id();
        let base_page = flow.page.clone();

        // Pre-commit NewsDraft validation gate: if the payload is a NewsDraft JSON that fails
        // validation, refuse to overwrite Word and keep the draft in chat for revision!
        if let Some((_, news_report)) = ibis_doc_service::structured_doc::parse_and_validate_news_draft(merged_text)
            && !news_report.passed
        {
            let issues = news_report
                .errors
                .into_iter()
                .map(|msg| ibis_doc_service::structured_doc::QualityIssue {
                    code: "news_validation_failed",
                    severity: ibis_doc_service::structured_doc::QualitySeverity::Critical,
                    message: msg,
                })
                .collect();
            return (
                false,
                Some(ibis_doc_service::structured_doc::DocumentQualityReport {
                    passed: false,
                    auto_repaired: Vec::new(),
                    missing_items: news_report.missing_facts,
                    issues,
                }),
            );
        }

        let doc_spec = ibis_doc_service::structured_doc::parse_document_spec(merged_text);
        if doc_spec.blocks.is_empty() {
            return (false, None);
        }

        let mut built = ibis_doc_service::structured_doc::build_flow_document_blocks(
            &doc_spec,
            &base_page,
            &styles,
            &mut next_id,
        );
        let effective_page = built.page_setup.clone().unwrap_or(base_page);
        let quality_report = ibis_doc_service::structured_doc::repair_blocks_and_verify(
            &mut built.blocks,
            &effective_page,
            &styles,
            user_prompt,
            prior_doc_text,
        );
        if built.blocks.is_empty() {
            return (false, Some(quality_report));
        }

        // ECMA-376: ensure document body ends with a paragraph.
        if !matches!(built.blocks.last(), Some(Block::Paragraph(_))) {
            let mut p = ibis_doc_model::FlowParagraph { id: next_id, ..Default::default() };
            p.resolve(&styles);
            built.blocks.push(Block::Paragraph(p));
        }
        // Preserve one original top-level paragraph ID so the incremental DOCX saver (`save/docx.rs`)
        // always has an anchored baseline paragraph and never fails with "all paragraphs replaced".
        if let Some(keep_id) = keep_first_para_id {
            built.preserve_first_para_id(keep_id);
        }

        let cmds: Vec<Command> = built
            .into_flow_commands(old_count)
            .into_iter()
            .map(Command::Flow)
            .collect();
        if self.document.execute(cmds).is_err() {
            return (false, Some(quality_report));
        }
        with_format!(self, view_from_model(self));
        self.sync_peers(cx);
        cx.notify();
        (true, Some(quality_report))
    }

    /// Appends `extra_text` sequentially onto the end of the open Word document (Undoable via Ctrl+Z).
    fn append_to_word_document(&mut self, extra_text: &str, cx: &mut Context<Self>) -> bool {
        use ibis_doc_model::{Block, Command, FlowCommand, FlowPos};

        let Some(flow) = self.presentation().flow.as_deref() else {
            return false;
        };
        let Some((last_id, last_len)) = flow.body.iter().rev().find_map(|b| match b {
            Block::Paragraph(p) => Some((p.id, p.len())),
            _ => None,
        }) else {
            return false;
        };
        let text = if last_len > 0 {
            format!("\n{}", extra_text.trim())
        } else {
            extra_text.trim().to_string()
        };
        let cmds = vec![Command::Flow(FlowCommand::InsertText {
            at: FlowPos::new(last_id, last_len),
            text,
            format: None,
        })];
        if self.document.execute(cmds).is_ok() {
            with_format!(self, view_from_model(self));
            self.sync_peers(cx);
            cx.notify();
            return true;
        }
        false
    }

    /// Responsive bottom follow during active streaming.
    /// Compares `cur_y` against the *previous* `last_known_max_y` so a tall incoming chunk
    /// (+60..300px) is NEVER misclassified as the user scrolling up!
    fn ai_follow_bottom(&mut self) {
        let max_y = f32::from(self.sidebar_scroll.max_offset().y);
        if max_y <= 0.0 {
            if let Some(ai) = self.ai.as_mut() {
                ai.last_known_max_y = 0.0;
            }
            return;
        }
        let cur_y = f32::from(self.sidebar_scroll.offset().y);
        let prev_max_y = self.ai.as_ref().map_or(max_y, |a| a.last_known_max_y);
        // Only treat as user-scrolled-up if the user actually moved ABOVE the previous bottom by >40px
        let scrolled_above_prev_bottom = prev_max_y > 0.0 && cur_y > (-prev_max_y + 40.0);
        if let Some(ai) = self.ai.as_mut() {
            ai.last_known_max_y = max_y;
            if scrolled_above_prev_bottom {
                ai.user_scrolled_up = true;
                ai.has_unread_below = true;
                return;
            }
            ai.user_scrolled_up = false;
            ai.has_unread_below = false;
            ai.pending_scroll_bottom_ticks = ai.pending_scroll_bottom_ticks.max(2);
        }
        let snapped = point(px(0.0), px(-max_y));
        self.smooth_sidebar_scroll.cancel(snapped);
        self.sidebar_scroll.set_offset(snapped);
    }

    /// Scrolls the AI chat container ALL THE WAY to the bottom, including post-layout re-snaps
    /// so newly added bubbles, Markdown blocks, and action bars never get clipped below the fold.
    fn ai_scroll_to_bottom(&mut self, cx: &mut Context<Self>) {
        if let Some(ai) = self.ai.as_mut() {
            ai.user_scrolled_up = false;
            ai.has_unread_below = false;
            ai.pending_scroll_bottom_ticks = 3;
        }
        let max_y = self.sidebar_scroll.max_offset().y;
        if max_y > px(0.0) {
            let target = point(px(0.0), -max_y);
            self.smooth_sidebar_scroll.cancel(target);
            self.sidebar_scroll.set_offset(target);
            if let Some(ai) = self.ai.as_mut() {
                ai.last_known_max_y = f32::from(max_y);
            }
        }
        cx.notify();

        // Schedule 2 lightweight post-layout snaps (after GPUI measures the newly rendered bubble height)
        cx.spawn(async move |this, cx| {
            for delay_ms in [18u64, 65u64] {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(delay_ms))
                    .await;
                let keep_going = this
                    .update(cx, |this, cx| {
                        let Some(ai) = this.ai.as_mut() else {
                            return false;
                        };
                        if ai.user_scrolled_up {
                            ai.pending_scroll_bottom_ticks = 0;
                            return false;
                        }
                        let max_y = this.sidebar_scroll.max_offset().y;
                        if max_y > px(0.0) {
                            let target = point(px(0.0), -max_y);
                            this.smooth_sidebar_scroll.cancel(target);
                            this.sidebar_scroll.set_offset(target);
                            ai.last_known_max_y = f32::from(max_y);
                        }
                        ai.pending_scroll_bottom_ticks = ai.pending_scroll_bottom_ticks.saturating_sub(1);
                        cx.notify();
                        ai.pending_scroll_bottom_ticks > 0
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();
    }

    /// Replaces matching `(find, replace)` spans directly in the open Word `FlowDocument` (Undoable),
    /// preserving the exact font weight (bold), font size, italic, and font family of the replaced span.
    fn apply_word_text_replacements(&mut self, pairs: &[(String, String)], cx: &mut Context<Self>) -> usize {
        use ibis_doc_model::{Command, FlowCommand, FlowPos};

        let mut applied = 0usize;
        for (find, replace) in pairs {
            let Some(flow) = self.presentation().flow.as_deref() else { break };
            if let Some((para_id, start, end, orig_fmt)) = find_span_with_format_in_flow(flow, find) {
                let mut cmds = vec![Command::Flow(FlowCommand::Delete {
                    from: FlowPos::new(para_id, start),
                    to: FlowPos::new(para_id, end),
                })];
                if !replace.is_empty() {
                    cmds.push(Command::Flow(FlowCommand::InsertText {
                        at: FlowPos::new(para_id, start),
                        text: replace.clone(),
                        format: orig_fmt,
                    }));
                }
                if self.document.execute(cmds).is_ok() {
                    applied += 1;
                }
            }
        }
        if applied > 0 {
            with_format!(self, view_from_model(self));
            self.sync_peers(cx);
            cx.notify();
        }
        applied
    }

    pub(crate) fn ai_insert(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.ai.as_ref().and_then(|ai| ai.messages.get(index)).map(|m| {
            match &m.pending_command {
                Some(ValidatedAiCommand::InsertText { text }) => text.clone(),
                None => m.text.clone(),
            }
        }) else {
            return;
        };
        if text.trim().is_empty() {
            return;
        }
        match self.kind() {
            Kind::Document => {
                with_format!(self, replace_text_in_range(self, None, &text, window, cx));
            }
            Kind::Workbook | Kind::Presentation => {
                for c in text.chars().map(|c| if c == '\n' { ' ' } else { c }) {
                    with_format!(self, insert_symbol(self, c, window, cx));
                }
            }
            Kind::Pdf => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.set_status("PDF is read-only — copied AI response to clipboard.".into(), cx);
                return;
            }
        }
        self.focus_handle.focus(window, cx);
        self.set_status("Inserted AI response into document (Ctrl+Z to undo).".into(), cx);
    }

    pub(crate) fn ai_copy(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(raw) = self.ai.as_ref().and_then(|ai| ai.messages.get(index)).map(|m| m.text.clone()) {
            let clean = strip_internal_blocks_for_display(&raw);
            cx.write_to_clipboard(ClipboardItem::new_string(clean));
            self.set_status("Đã sao chép phản hồi AI.".into(), cx);
        }
    }

    /// Appends the AI response at `index` into the open Word document (Undoable).
    pub(crate) fn ai_insert_into_word(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(raw) = self.ai.as_ref().and_then(|ai| ai.messages.get(index)).map(|m| m.text.clone()) else {
            return;
        };
        let clean = strip_internal_blocks_for_display(&raw);
        if clean.trim().is_empty() {
            return;
        }
        if self.append_to_word_document(&clean, cx) {
            self.set_status("Đã chèn nội dung GearAI vào tài liệu Word.".into(), cx);
        } else {
            self.set_status("Không thể chèn vào tài liệu hiện tại.".into(), cx);
        }
    }

    /// Replaces the current Word selection (or full document if nothing is selected) with the AI response.
    pub(crate) fn ai_replace_selection_with(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(raw) = self.ai.as_ref().and_then(|ai| ai.messages.get(index)).map(|m| m.text.clone()) else {
            return;
        };
        let clean = strip_internal_blocks_for_display(&raw);
        if clean.trim().is_empty() {
            return;
        }
        let selected = self
            .ai
            .as_ref()
            .map(|a| a.attached_context.clone())
            .unwrap_or_default();
        let applied = if !selected.trim().is_empty() {
            self.apply_word_text_replacements(&[(selected, clean.clone())], cx) > 0
        } else {
            self.replace_word_document_body(&clean, None, None, cx).0
        };
        if applied {
            self.set_status("Đã thay thế nội dung trong Word.".into(), cx);
        } else {
            self.set_status("Không thể thay thế nội dung hiện tại.".into(), cx);
        }
    }

    /// Regenerates the AI response at `index` by re-sending the preceding user prompt.
    pub(crate) fn ai_regenerate(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = self.ai.as_ref().and_then(|ai| {
            ai.messages
                .get(..index)?
                .iter()
                .rev()
                .find(|m| m.from_user)
                .map(|m| m.text.clone())
        });
        if let Some(prompt) = prompt {
            self.ai_send(AiAction::Ask, prompt, window, cx);
        }
    }

    /// Undoes the entire multi-step AI transaction from message `index` in one click (`AI.md` §13 & §17).
    pub(crate) fn ai_undo_turn(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.document.can_undo() {
            self.set_status("Không còn thao tác nào để hoàn tác.".into(), cx);
            return;
        }
        self.undo(&crate::actions::Undo, window, cx);
        if let Some(ai) = self.ai.as_mut()
            && let Some(msg) = ai.messages.get_mut(index)
        {
            msg.undone = true;
            msg.can_undo_turn = false;
        }
        self.set_status("Đã hoàn tác toàn bộ thao tác GearOffice AI.".into(), cx);
        cx.notify();
    }

    /// Cycles privacy protection mode (`Chuẩn -> Ẩn PII -> Chỉ cục bộ`) and persists to app settings (`upgrade.md` §24).
    pub(crate) fn ai_cycle_privacy_mode(&mut self, cx: &mut Context<Self>) {
        let next = match self.ai.as_ref().map_or(PrivacyMode::Standard, |ai| ai.privacy_mode) {
            PrivacyMode::Standard => PrivacyMode::RedactSensitiveData,
            PrivacyMode::RedactSensitiveData => PrivacyMode::LocalOnly,
            PrivacyMode::LocalOnly => PrivacyMode::Standard,
        };
        if let Some(ai) = self.ai.as_mut() {
            ai.privacy_mode = next;
        }
        crate::settings::set(PRIVACY_MODE_SETTING_KEY, next.as_key());
        self.set_status(format!("Chế độ bảo mật GearOffice AI: {}", next.label_vi()), cx);
        cx.notify();
    }

    /// Toggles Developer Debug Mode (default OFF — hides raw tool IDs in normal UI, `upgrade.md` §10).
    pub(crate) fn ai_toggle_debug_mode(&mut self, cx: &mut Context<Self>) {
        if let Some(ai) = self.ai.as_mut() {
            ai.debug_mode = !ai.debug_mode;
        }
        cx.notify();
    }

    /// Runs a 100% local Rust Legal & Administrative Formatting Review directly on the open Word document
    /// (works even in `LocalOnly` privacy mode with zero external network transmission, `upgrade.md` §16, §19, §24).
    pub(crate) fn ai_run_local_legal_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.kind() != Kind::Document {
            self.set_status("Rà soát thể thức pháp lý áp dụng cho tài liệu Word (.docx).".into(), cx);
            return;
        }
        let started = Instant::now();
        let expected_generation = self.closed;
        let (doc_ctx, _, label) = self.ai_capture_document_context("rà soát thể thức pháp lý", window, cx);
        let req = ToolCallRequest {
            call_id: Some("local-legal-review".into()),
            tool: "legal_review_document".into(),
            args: serde_json::json!({}),
        };
        let mut tx_mark = None;
        let res = self.ai_execute_tool_batch(
            expected_generation,
            Kind::Document,
            &doc_ctx,
            &[req],
            1,
            None,
            None,
            &mut tx_mark,
            window,
            cx,
        );
        let elapsed_ms = started.elapsed().as_millis() as u64;
        privacy::record_audit_event(
            &doc_ctx.document_id,
            "legal_review_document",
            self.ai.as_ref().map_or(PrivacyMode::Standard, |a| a.privacy_mode),
            false,
            0,
            "local_completed",
        );

        let Some(ai) = self.ai.as_mut() else { return };
        ai.messages.push(AiMessage {
            from_user: true,
            text: "Rà soát pháp lý & Thể thức văn bản".into(),
            revealed_chars: usize::MAX,
            revealing: false,
            note: (!label.is_empty()).then_some(label),
            error: false,
            streaming: false,
            pending_command: None,
            edit_preview: None,
            executed_actions: Vec::new(),
            citations: Vec::new(),
            warnings: Vec::new(),
            can_undo_turn: false,
            undone: false,
            process_expanded: false,
            citations_expanded: false,
            total_duration_ms: 0,
            has_autofixable_legal: false,
            status_badge: None,
            pdf_citations: Vec::new(),
            pdf_export_tsv: None,
        });

        match res {
            Ok((records, _)) if !records.is_empty() => {
                let rec = &records[0];
                let mut citations = Vec::new();
                extract_citations_from_tool_result(&rec.tool, &rec.result, &mut citations);
                let has_autofix = rec
                    .result
                    .get("has_autofixable_issues")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let formatted = format_legal_review_markdown(&rec.result);
                let errs = rec.result.get("error_count").and_then(|v| v.as_u64()).unwrap_or(0);
                let warns = rec.result.get("warning_count").and_then(|v| v.as_u64()).unwrap_or(0);
                ai.messages.push(AiMessage {
                    from_user: false,
                    text: formatted,
                    revealed_chars: usize::MAX,
                    revealing: false,
                    note: Some("Đã rà soát cục bộ bằng GearEngine (không gửi dữ liệu ra ngoài).".into()),
                    error: false,
                    streaming: false,
                    pending_command: None,
                    edit_preview: None,
                    executed_actions: vec![AiExecutedAction {
                        tool: rec.tool.clone(),
                        friendly_name: rec.friendly_name.clone(),
                        summary: rec.summary.clone(),
                        succeeded: rec.status == ExecutionStatus::Succeeded,
                        is_edit: false,
                        duration_ms: rec.duration_ms,
                        scope: None,
                    }],
                    citations,
                    warnings: rec.warnings.clone(),
                    can_undo_turn: false,
                    undone: false,
                    process_expanded: false,
                    citations_expanded: false,
                    total_duration_ms: elapsed_ms,
                    has_autofixable_legal: has_autofix,
                    status_badge: Some(if errs > 0 || warns > 0 { "Có cảnh báo".into() } else { "Hoàn thành".into() }),
                    pdf_citations: Vec::new(),
                    pdf_export_tsv: None,
                });
            }
            Ok(_) | Err(_) => {
                ai.messages.push(AiMessage {
                    from_user: false,
                    text: "Không thể rà soát tài liệu hiện tại. Vui lòng thử lại.".into(),
                    revealed_chars: usize::MAX,
                    revealing: false,
                    note: None,
                    error: true,
                    streaming: false,
                    pending_command: None,
                    edit_preview: None,
                    executed_actions: Vec::new(),
                    citations: Vec::new(),
                    warnings: Vec::new(),
                    can_undo_turn: false,
                    undone: false,
                    process_expanded: false,
                    citations_expanded: false,
                    total_duration_ms: elapsed_ms,
                    has_autofixable_legal: false,
                    status_badge: Some("Lỗi".into()),
                    pdf_citations: Vec::new(),
                    pdf_export_tsv: None,
                });
            }
        }
        self.ai_scroll_to_bottom(cx);
        cx.notify();
    }

    /// One-click safe administrative formatting auto-fix (`upgrade.md` §16):
    /// fixes ONLY A4 paper, margins 20/20/30/20mm, and Times New Roman in ONE atomic Undo step.
    pub(crate) fn ai_run_local_legal_autofix(&mut self, msg_index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.kind() != Kind::Document {
            return;
        }
        // Never mutate digitally signed Word documents (would invalidate existing digital signature!).
        if self.has_digital_signature() {
            if let Some(ai) = self.ai.as_mut() {
                ai.messages.push(AiMessage {
                    from_user: false,
                    text: "Tài liệu Word hiện tại có **chữ ký số**. GearOffice không tự động sửa trực tiếp để tránh làm mất hiệu lực chữ ký số; hãy dùng **Lưu bản sao** trước khi chuẩn hóa thể thức.".into(),
                    revealed_chars: usize::MAX,
                    revealing: false,
                    note: Some("Bảo vệ chữ ký số".into()),
                    error: false,
                    streaming: false,
                    pending_command: None,
                    edit_preview: None,
                    executed_actions: Vec::new(),
                    citations: Vec::new(),
                    warnings: Vec::new(),
                    can_undo_turn: false,
                    undone: false,
                    process_expanded: false,
                    citations_expanded: false,
                    total_duration_ms: 0,
                    has_autofixable_legal: false,
                    status_badge: Some("Đã chặn bảo vệ".into()),
                    pdf_citations: Vec::new(),
                    pdf_export_tsv: None,
                });
            }
            self.ai_scroll_to_bottom(cx);
            cx.notify();
            return;
        }
        let started = Instant::now();
        let expected_generation = self.closed;
        let (doc_ctx, _, _) = self.ai_capture_document_context("sửa thể thức pháp lý", window, cx);
        let req = ToolCallRequest {
            call_id: Some("local-legal-autofix".into()),
            tool: "legal_autofix_formatting".into(),
            args: serde_json::json!({ "fix_page_setup": true, "fix_font": true }),
        };
        let mut tx_mark = None;
        let res = self.ai_execute_tool_batch(
            expected_generation,
            Kind::Document,
            &doc_ctx,
            &[req],
            1,
            None,
            None,
            &mut tx_mark,
            window,
            cx,
        );
        if let Some(mark) = tx_mark.take() {
            self.document.commit_gesture(mark);
        }
        let elapsed_ms = started.elapsed().as_millis() as u64;
        if let Some(ai) = self.ai.as_mut() {
            if let Some(prev) = ai.messages.get_mut(msg_index) {
                prev.has_autofixable_legal = false;
            }
            if let Ok((records, _)) = res
                && let Some(rec) = records.into_iter().next()
            {
                let fixes: Vec<String> = rec
                    .result
                    .get("applied_fixes")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_str()).map(|s| format!("- {s}")).collect())
                    .unwrap_or_default();
                let changed = rec.result.get("changed").and_then(|v| v.as_bool()).unwrap_or(false);
                let text = if changed && !fixes.is_empty() {
                    format!(
                        "Đã chuẩn hóa thể thức an toàn trực tiếp trên tài liệu Word:\n{}\n\nToàn bộ nội dung, căn cứ pháp lý và câu chữ được giữ nguyên. Bạn có thể nhấn **Hoàn tác** hoặc `Ctrl+Z` để quay lại.",
                        fixes.join("\n")
                    )
                } else {
                    "Khổ trang A4, lề trang và phông chữ Times New Roman đã đạt chuẩn; không cần chỉnh sửa thêm.".into()
                };
                ai.messages.push(AiMessage {
                    from_user: false,
                    text,
                    revealed_chars: usize::MAX,
                    revealing: false,
                    note: Some("Chuẩn hóa thể thức an toàn cục bộ (1 bước Undo)".into()),
                    error: rec.status != ExecutionStatus::Succeeded,
                    streaming: false,
                    pending_command: None,
                    edit_preview: None,
                    executed_actions: vec![AiExecutedAction {
                        tool: rec.tool.clone(),
                        friendly_name: rec.friendly_name.clone(),
                        summary: rec.summary.clone(),
                        succeeded: rec.status == ExecutionStatus::Succeeded,
                        is_edit: true,
                        duration_ms: rec.duration_ms,
                        scope: None,
                    }],
                    citations: Vec::new(),
                    warnings: Vec::new(),
                    can_undo_turn: changed && self.document.can_undo(),
                    undone: false,
                    process_expanded: false,
                    citations_expanded: false,
                    total_duration_ms: elapsed_ms,
                    has_autofixable_legal: false,
                    status_badge: Some("Hoàn thành".into()),
                    pdf_citations: Vec::new(),
                    pdf_export_tsv: None,
                });
            }
        }
        self.ai_scroll_to_bottom(cx);
        cx.notify();
    }

    /// Attempts to satisfy a user request 100% locally in Rust when `LocalOnly` or state-secret
    /// protection prevents outbound API calls (`upgrade.md` §24).
    fn ai_try_handle_local_only(
        &mut self,
        prompt: &str,
        expected_generation: u32,
        kind: Kind,
        doc_ctx: &DocumentContext,
        label: &str,
        _block_reason: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let lower = prompt.to_lowercase();
        if kind == Kind::Document
            && (lower.contains("rà soát") || lower.contains("ra soat") || lower.contains("kiểm tra thể thức") || lower.contains("kiem tra the thuc"))
        {
            self.ai_run_local_legal_review(window, cx);
            if let Some(ai) = self.ai.as_mut() {
                ai.input.update(cx, |i, cx| i.set_value("", window, cx));
            }
            return true;
        }
        if kind == Kind::Document
            && (lower.contains("sửa thể thức") || lower.contains("sua the thuc") || lower.contains("chuẩn hóa thể thức"))
        {
            let idx = self.ai.as_ref().map_or(0, |a| a.messages.len());
            self.ai_run_local_legal_autofix(idx, window, cx);
            if let Some(ai) = self.ai.as_mut() {
                ai.input.update(cx, |i, cx| i.set_value("", window, cx));
            }
            return true;
        }
        if lower.contains("tra cứu") || lower.contains("tra cuu") || lower.contains("hiệu lực") || lower.contains("hieu luc") || lower.contains("nghị định") || lower.contains("luật") {
            let started = Instant::now();
            let req = ToolCallRequest {
                call_id: Some("local-legal-search".into()),
                tool: "legal_search".into(),
                args: serde_json::json!({ "query": prompt, "limit": 5 }),
            };
            let mut tx_mark = None;
            let res = self.ai_execute_tool_batch(
                expected_generation,
                kind,
                doc_ctx,
                &[req],
                1,
                None,
                None,
                &mut tx_mark,
                window,
                cx,
            );
            let elapsed_ms = started.elapsed().as_millis() as u64;
            if let Ok((records, _)) = res
                && let Some(rec) = records.into_iter().next()
                && rec.status == ExecutionStatus::Succeeded
            {
                let mut citations = Vec::new();
                extract_citations_from_tool_result(&rec.tool, &rec.result, &mut citations);
                let text = format_legal_search_markdown(&rec.result);
                if let Some(ai) = self.ai.as_mut() {
                    ai.messages.push(AiMessage {
                        from_user: true,
                        text: prompt.to_string(),
                        revealed_chars: usize::MAX,
                        revealing: false,
                        note: (!label.is_empty()).then_some(label.to_string()),
                        error: false,
                        streaming: false,
                        pending_command: None,
                        edit_preview: None,
                        executed_actions: Vec::new(),
                        citations: Vec::new(),
                        warnings: Vec::new(),
                        can_undo_turn: false,
                        undone: false,
                        process_expanded: false,
                        citations_expanded: false,
                        total_duration_ms: 0,
                        has_autofixable_legal: false,
                        status_badge: None,
                        pdf_citations: Vec::new(),
                        pdf_export_tsv: None,
                    });
                    ai.messages.push(AiMessage {
                        from_user: false,
                        text,
                        revealed_chars: usize::MAX,
                        revealing: false,
                        note: Some("Tra cứu cục bộ Kho tri thức pháp luật Việt Nam".into()),
                        error: false,
                        streaming: false,
                        pending_command: None,
                        edit_preview: None,
                        executed_actions: vec![AiExecutedAction {
                            tool: rec.tool.clone(),
                            friendly_name: rec.friendly_name.clone(),
                            summary: rec.summary.clone(),
                            succeeded: true,
                            is_edit: false,
                            duration_ms: rec.duration_ms,
                            scope: None,
                        }],
                        citations,
                        warnings: Vec::new(),
                        can_undo_turn: false,
                        undone: false,
                        process_expanded: false,
                        citations_expanded: false,
                        total_duration_ms: elapsed_ms,
                        has_autofixable_legal: false,
                        status_badge: Some("Chỉ cục bộ".into()),
                        pdf_citations: Vec::new(),
                        pdf_export_tsv: None,
                    });
                    ai.input.update(cx, |i, cx| i.set_value("", window, cx));
                }
                self.ai_scroll_to_bottom(cx);
                cx.notify();
                return true;
            }
        }
        false
    }

    /// Copies a clean formal Vietnamese legal citation string (WITHOUT web URLs) to the clipboard (`upgrade.md` §20).
    pub(crate) fn ai_copy_citation(&mut self, msg_index: usize, cit_index: usize, cx: &mut Context<Self>) {
        let citation_text = self.ai.as_ref().and_then(|ai| {
            let cit = ai.messages.get(msg_index)?.citations.get(cit_index)?;
            Some(format!(
                "{} (hiệu lực từ {}, {})",
                cit.ten_van_ban, cit.ngay_hieu_luc, cit.status_label
            ))
        });
        if let Some(text) = citation_text {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.set_status("Đã sao chép căn cứ pháp lý (không kèm URL web).".into(), cx);
            cx.notify();
        }
    }

    /// Stops an active AI streaming response & multi-step Agent loop cleanly (`AI.md` §17).
    /// Starts a clean new chat thread: immediately cancels any active streaming/tool turn,
    /// invalidates `active_turn_id` so stale async callbacks are ignored, and clears UI chat state.
    pub(crate) fn ai_new_chat(&mut self, cx: &mut Context<Self>) {
        if let Some(ai) = self.ai.as_mut() {
            if let Some(flag) = ai.cancel_flag.take() {
                flag.store(true, Ordering::Relaxed);
            }
            ai.active_turn_id = None;
            ai.busy = false;
            ai.agent_phase = None;
            ai.live_reasoning_summary = None;
            ai.messages.clear();
            ai.queued_messages.clear();
            ai.writer_pending_replace = None;
            ai.pending_sheet_preview = None;
            ai.user_scrolled_up = false;
            ai.has_unread_below = false;
            let active_doc = ai.active_document_id.clone();
            ai.document_conversations.remove(&active_doc);
            ai.chat_store = gear_ai_ui::ChatStore::new();
            ai.chat_store.set_active_document(gear_ai_ui::DocumentId::new(active_doc));
        }
        cx.notify();
    }

    pub(crate) fn ai_stop_streaming(&mut self, cx: &mut Context<Self>) {
        if let Some(ai) = self.ai.as_mut() {
            if let Some(flag) = ai.cancel_flag.as_ref() {
                flag.store(true, Ordering::Relaxed);
            }
            ai.busy = false;
            ai.agent_phase = None;
            ai.live_reasoning_summary = None;
            for msg in &mut ai.messages {
                if msg.streaming || msg.revealing {
                    msg.streaming = false;
                    msg.revealing = false;
                    msg.revealed_chars = msg.text.chars().count();
                }
            }
            cx.notify();
        }
    }

    /// Cycles the active specialized engine's Adaptive Intelligence tier (`Tự động` / `Nhanh` / `Chuẩn` / `Phân tích sâu`)
    /// independently for Writer AI vs Spreadsheet AI (§33 & §34).
    pub(crate) fn ai_cycle_adaptive_tier(&mut self, cx: &mut Context<Self>) {
        match GearAiRouter::global().route(self.kind()) {
            EngineKind::Writer => {
                let next = GearAiRouter::global().writer().config().adaptive_tier.cycle_next();
                GearAiRouter::global().writer().set_adaptive_tier(next);
            }
            EngineKind::Spreadsheet => {
                let next = GearAiRouter::global().spreadsheet().config().adaptive_tier.cycle_next();
                GearAiRouter::global().spreadsheet().set_adaptive_tier(next);
            }
            _ => {}
        }
        cx.notify();
    }

    /// Renders the right-hand GearAI Sidebar dynamically routed by document type (§3 & §35):
    /// - Writer (.docx) -> **GearAI Writer Intelligence**
    /// - Spreadsheet (.xlsx) -> **GearAI Spreadsheet Intelligence**
    /// - Presentation (.pptx) -> **GearOffice AI** (unchanged legacy)
    /// - PDF (.pdf) -> Manual PDF Editor info card (AI disabled on PDF in this phase)
    fn flow_has_existing_content(flow: &ibis_doc_model::FlowDocument) -> bool {
        flow.body.iter().any(|b| match b {
            ibis_doc_model::Block::Table(_) => true,
            ibis_doc_model::Block::Paragraph(p) => p.runs.iter().any(|r| match &r.kind {
                ibis_doc_model::FlowRunKind::Text(t) => !t.trim().is_empty(),
                _ => true,
            }),
        })
    }

    /// Generates a native NĐ30/2020 Vietnamese administrative or personal DOCX template locally:
    /// - If the current document is blank, inserts directly into it.
    /// - If the current document ALREADY has content (or is digitally signed), opens a NEW Word
    ///   document by default so existing content is NEVER silently overwritten, and offers a
    ///   preview + explicit confirmation card if the user wants to replace the current document.
    pub(crate) fn ai_writer_create_template(
        &mut self,
        doc_type: ibis_doc_service::structured_doc::DocType,
        topic: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.kind() != Kind::Document {
            return;
        }
        let (org_name, location, mode) = self
            .ai
            .as_ref()
            .map(|ai| {
                (
                    ai.writer_org_input.read(cx).value().trim().to_string(),
                    ai.writer_location.clone(),
                    ai.writer_formatting_mode,
                )
            })
            .unwrap_or_else(|| {
                (
                    "ỦY BAN NHÂN DÂN XÃ GIAO THỦY".to_string(),
                    "Giao Thủy".to_string(),
                    ibis_doc_service::admin_templates::FormattingMode::Nd30Strict,
                )
            });

        let has_content = self
            .presentation()
            .flow
            .as_ref()
            .is_some_and(|f| Self::flow_has_existing_content(f));
        let is_signed = self.has_digital_signature();

        if has_content || is_signed {
            // Default safe action: open a NEW blank Word document with the template!
            let org_clone = org_name.clone();
            let loc_clone = location.clone();
            let topic_owned = topic.map(str::to_string);
            crate::app::open_window_with(cx, move |editor, win, cx| {
                editor.new_file_in_window(ibis_formats::Kind::Document, win, cx);
                editor.ai_writer_apply_template_in_place(
                    doc_type,
                    topic_owned.as_deref(),
                    &org_clone,
                    &loc_clone,
                    mode,
                    win,
                    cx,
                );
            });

            let label_vi = if topic == Some("Đơn xin nghỉ phép") {
                "Đơn xin nghỉ phép".to_string()
            } else {
                ibis_doc_service::admin_templates::template_registry()
                    .iter()
                    .find(|m| m.doc_type == doc_type)
                    .map_or("Văn bản hành chính", |m| m.label_vi)
                    .to_string()
            };
            let preview_summary = format!(
                "Mẫu: {label_vi} · Cơ quan: {} · Chế độ: {} · A4 (20/20/30/20 mm), Times New Roman.",
                if org_name.is_empty() { "Mẫu chuẩn" } else { &org_name },
                mode.label_vi()
            );

            if let Some(ai) = self.ai.as_mut() {
                if !is_signed {
                    ai.writer_pending_replace = Some(PendingWriterTemplate {
                        doc_type,
                        topic: topic.map(str::to_string),
                        label_vi: label_vi.clone(),
                        preview_summary: preview_summary.clone(),
                    });
                } else {
                    ai.writer_pending_replace = None;
                }
                ai.messages.push(AiMessage {
                    from_user: false,
                    text: if is_signed {
                        format!(
                            "Tài liệu hiện tại có **chữ ký số** nên đã tự động mở mẫu **{label_vi}** trong **cửa sổ Word mới** để bảo toàn nguyên vẹn tài liệu gốc."
                        )
                    } else {
                        format!(
                            "Tài liệu hiện tại đang có nội dung nên GearOffice đã tạo mẫu **{label_vi}** trong **tài liệu Word mới** (mặc định an toàn).\n\n\
                             - **Xem trước:** {preview_summary}\n\
                             - Nếu bạn thực sự muốn thay thế nội dung tài liệu hiện tại, hãy nhấn **Xác nhận thay thế tài liệu hiện tại** ở khung xem trước phía trên."
                        )
                    },
                    revealed_chars: usize::MAX,
                    revealing: false,
                    note: Some("Tạo trong tài liệu mới (bảo vệ nội dung hiện có)".into()),
                    error: false,
                    streaming: false,
                    pending_command: None,
                    edit_preview: None,
                    executed_actions: Vec::new(),
                    citations: Vec::new(),
                    warnings: Vec::new(),
                    can_undo_turn: false,
                    undone: false,
                    process_expanded: false,
                    citations_expanded: false,
                    total_duration_ms: 0,
                    has_autofixable_legal: false,
                    status_badge: Some("Đã mở tài liệu mới".into()),
                    pdf_citations: Vec::new(),
                    pdf_export_tsv: None,
                });
            }
            self.ai_scroll_to_bottom(cx);
            cx.notify();
            return;
        }

        // Current document is blank -> apply directly in place!
        self.ai_writer_apply_template_in_place(doc_type, topic, &org_name, &location, mode, window, cx);
    }

    /// Confirms replacing the currently open (non-signed) document with the previewed template.
    pub(crate) fn ai_writer_confirm_replace_template(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.has_digital_signature() {
            return;
        }
        let Some(pending) = self.ai.as_mut().and_then(|ai| ai.writer_pending_replace.take()) else {
            return;
        };
        let (org_name, location, mode) = self
            .ai
            .as_ref()
            .map(|ai| {
                (
                    ai.writer_org_input.read(cx).value().trim().to_string(),
                    ai.writer_location.clone(),
                    ai.writer_formatting_mode,
                )
            })
            .unwrap_or_else(|| {
                (
                    "ỦY BAN NHÂN DÂN XÃ GIAO THỦY".to_string(),
                    "Giao Thủy".to_string(),
                    ibis_doc_service::admin_templates::FormattingMode::Nd30Strict,
                )
            });
        self.ai_writer_apply_template_in_place(
            pending.doc_type,
            pending.topic.as_deref(),
            &org_name,
            &location,
            mode,
            window,
            cx,
        );
    }

    pub(crate) fn ai_writer_apply_template_in_place(
        &mut self,
        doc_type: ibis_doc_service::structured_doc::DocType,
        topic: Option<&str>,
        org_name: &str,
        location: &str,
        mode: ibis_doc_service::admin_templates::FormattingMode,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let started = Instant::now();
        let mut profile = ibis_doc_service::admin_templates::AgencyProfile::commune_preset(
            if org_name.is_empty() { "[TÊN CƠ QUAN BAN HÀNH]" } else { org_name },
            location,
        );
        profile.formatting_mode = mode;

        let spec = ibis_doc_service::admin_templates::build_admin_template(doc_type, &profile, topic);
        let Some(before_flow_arc) = self.presentation().flow.clone() else {
            return;
        };
        let keep_first_para_id = before_flow_arc.body.iter().find_map(|b| match b {
            ibis_doc_model::Block::Paragraph(p) => Some(p.id),
            _ => None,
        });
        let mut next_id = before_flow_arc.new_id();
        let mut built = ibis_doc_service::structured_doc::build_flow_document_blocks(
            &spec,
            &before_flow_arc.page,
            &before_flow_arc.styles,
            &mut next_id,
        );
        if let Some(keep_id) = keep_first_para_id {
            built.preserve_first_para_id(keep_id);
        }
        let old_count = before_flow_arc.body.len();
        let cmds: Vec<ibis_doc_model::Command> = built
            .into_flow_commands(old_count)
            .into_iter()
            .map(ibis_doc_model::Command::Flow)
            .collect();
        let mark = self.document.begin_gesture();
        let _ = self.document.execute(cmds);
        self.document.commit_gesture(mark);
        let after_flow_arc = self
            .presentation()
            .flow
            .clone()
            .unwrap_or_else(|| std::sync::Arc::clone(&before_flow_arc));
        with_format!(self, view_from_model(self));
        let elapsed_ms = started.elapsed().as_millis() as u64;

        let meta = ibis_doc_service::admin_templates::template_registry()
            .iter()
            .find(|m| m.doc_type == doc_type);
        let label_vi = meta.map_or("Văn bản hành chính", |m| m.label_vi);
        let sample_ref = meta.map_or("Nghị định 30/2020/NĐ-CP", |m| m.legal_sample_ref);

        if let Some(ai) = self.ai.as_mut() {
            ai.messages.push(AiMessage {
                from_user: false,
                text: format!(
                    "Đã khởi tạo mẫu **{label_vi}** trực tiếp vào tài liệu Word ({}).\n\n\
                     - **Cơ sở thể thức:** {sample_ref}\n\
                     - **Chế độ:** {}\n\
                     - **Khổ trang & phông:** A4 (210×297 mm), lề 20/20/30/20 mm, Times New Roman Unicode\n\
                     - Các vị trí `[...]` được để trống có chủ đích để bạn điền thông tin thực tế (không tự bịa số văn bản, căn cứ hay người ký).\n\
                     - Bạn có thể nhấn **Chưa sửa / Đã sửa** hoặc **Hoàn tác** ngay bên dưới.",
                    if org_name.is_empty() { "Mẫu chuẩn" } else { &org_name },
                    mode.label_vi()
                ),
                revealed_chars: usize::MAX,
                revealing: false,
                note: Some(format!("Tạo cục bộ · {sample_ref}")),
                error: false,
                streaming: false,
                pending_command: None,
                edit_preview: Some(AiEditPreview {
                    before_flow: before_flow_arc,
                    after_flow: after_flow_arc,
                    showing_after: true,
                }),
                executed_actions: Vec::new(),
                citations: Vec::new(),
                warnings: Vec::new(),
                can_undo_turn: self.document.can_undo(),
                undone: false,
                process_expanded: false,
                citations_expanded: false,
                total_duration_ms: elapsed_ms,
                has_autofixable_legal: false,
                status_badge: Some("Hoàn thành · Cục bộ".into()),
                pdf_citations: Vec::new(),
                pdf_export_tsv: None,
            });
        }
        self.ai_scroll_to_bottom(cx);
        cx.notify();
    }

    pub(crate) fn ai_writer_toggle_formatting_mode(&mut self, cx: &mut Context<Self>) {
        if let Some(ai) = self.ai.as_mut() {
            ai.writer_formatting_mode = match ai.writer_formatting_mode {
                ibis_doc_service::admin_templates::FormattingMode::Nd30Strict => {
                    ibis_doc_service::admin_templates::FormattingMode::AgencyTemplate
                }
                ibis_doc_service::admin_templates::FormattingMode::AgencyTemplate => {
                    ibis_doc_service::admin_templates::FormattingMode::Nd30Strict
                }
            };
            crate::settings::set("writer_ai.formatting_mode", ai.writer_formatting_mode.as_key());
        }
        cx.notify();
    }

    /// Runs the on-device GearAI PDF Intelligence engine (indexed text, tables, appendices,
    /// administrative jurisdiction disambiguation, clickable `[Trang N]` citations, zero network calls).
    pub(crate) fn ai_pdf_run_query(
        &mut self,
        question: String,
        mode: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let started = Instant::now();
        let Some((scope, province, commune, aliases, former)) = self.ai.as_ref().map(|ai| {
            (
                ai.pdf_scope,
                ai.pdf_province.clone(),
                ai.pdf_commune_input.read(cx).value().trim().to_string(),
                ai.pdf_aliases.clone(),
                ai.pdf_former_names.clone(),
            )
        }) else {
            return;
        };
        if !commune.is_empty() {
            crate::settings::set("pdf_ai.commune", &commune);
        }
        let res = with_format!(
            self,
            pdf_intelligence_query(self, &question, mode, scope, &province, &commune, &aliases, &former)
        );
        let elapsed_ms = started.elapsed().as_millis() as u64;
        let status_opt = with_format!(self, pdf_intelligence_status(self)).map(|(_, _, _, s)| s);

        if let Some(ai) = self.ai.as_mut() {
            if let Some(st) = status_opt {
                ai.pdf_index_status = Some(st);
            }
            let display_q = if question.trim().is_empty() {
                match mode {
                    "summary" => "Tóm tắt văn bản PDF".to_string(),
                    "jurisdiction" => format!("Tóm tắt riêng các nội dung liên quan đến {commune}"),
                    "tasks" => format!("Trích xuất nhiệm vụ & thời hạn cho {commune}"),
                    "metrics" => format!("Trích xuất số liệu & chỉ tiêu cho {commune}"),
                    _ => "Phân tích tài liệu PDF".to_string(),
                }
            } else {
                question.clone()
            };
            ai.messages.push(AiMessage {
                from_user: true,
                text: display_q,
                revealed_chars: usize::MAX,
                revealing: false,
                note: Some(format!("Địa bàn: {}", if commune.is_empty() { "Toàn văn bản" } else { &commune })),
                error: false,
                streaming: false,
                pending_command: None,
                edit_preview: None,
                executed_actions: Vec::new(),
                citations: Vec::new(),
                warnings: Vec::new(),
                can_undo_turn: false,
                undone: false,
                process_expanded: false,
                citations_expanded: false,
                total_duration_ms: 0,
                has_autofixable_legal: false,
                status_badge: None,
                pdf_citations: Vec::new(),
                pdf_export_tsv: None,
            });
            match res {
                Ok(ans) => {
                    let note = if ans.scanned_pages > 0 {
                        format!(
                            "Phân tích cục bộ {} trang ({} trang scan chưa OCR) · {} trích dẫn trực tiếp",
                            ans.total_pages, ans.scanned_pages, ans.direct_hit_count
                        )
                    } else {
                        format!(
                            "Phân tích cục bộ {} trang · {} trích dẫn trực tiếp · {} chỉ đạo chung",
                            ans.total_pages, ans.direct_hit_count, ans.general_hit_count
                        )
                    };
                    ai.messages.push(AiMessage {
                        from_user: false,
                        text: ans.markdown,
                        revealed_chars: usize::MAX,
                        revealing: false,
                        note: Some(note),
                        error: false,
                        streaming: false,
                        pending_command: None,
                        edit_preview: None,
                        executed_actions: Vec::new(),
                        citations: Vec::new(),
                        warnings: Vec::new(),
                        can_undo_turn: false,
                        undone: false,
                        process_expanded: false,
                        citations_expanded: false,
                        total_duration_ms: elapsed_ms,
                        has_autofixable_legal: false,
                        status_badge: Some("PDF AI · Cục bộ".into()),
                        pdf_citations: ans.citations,
                        pdf_export_tsv: ans.export_table_tsv,
                    });
                }
                Err(err) => {
                    ai.messages.push(AiMessage {
                        from_user: false,
                        text: format!("Không thể phân tích tài liệu PDF: {err}"),
                        revealed_chars: usize::MAX,
                        revealing: false,
                        note: None,
                        error: true,
                        streaming: false,
                        pending_command: None,
                        edit_preview: None,
                        executed_actions: Vec::new(),
                        citations: Vec::new(),
                        warnings: Vec::new(),
                        can_undo_turn: false,
                        undone: false,
                        process_expanded: false,
                        citations_expanded: false,
                        total_duration_ms: elapsed_ms,
                        has_autofixable_legal: false,
                        status_badge: Some("Lỗi".into()),
                        pdf_citations: Vec::new(),
                        pdf_export_tsv: None,
                    });
                }
            }
            ai.input.update(cx, |i, cx| i.set_value("", window, cx));
        }
        self.ai_scroll_to_bottom(cx);
        cx.notify();
    }

    pub(crate) fn ai_jump_pdf_citation(
        &mut self,
        page_1based: usize,
        bbox: Option<[f32; 4]>,
        cx: &mut Context<Self>,
    ) {
        with_format!(self, pdf_jump_to_citation(self, page_1based, bbox, cx));
    }

    pub(crate) fn ai_pdf_clear_cache(&mut self, cx: &mut Context<Self>) {
        with_format!(self, pdf_clear_intelligence_cache(self, cx));
        if let Some(ai) = self.ai.as_mut() {
            ai.pdf_index_status = Some("Đã xóa cache chỉ mục PDF (sẽ lập lại khi hỏi).".to_string());
        }
        cx.notify();
    }

    pub(crate) fn ai_export_message_to_docx(
        &mut self,
        index: usize,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self.ai.as_ref().and_then(|ai| ai.messages.get(index)).map(|m| m.text.clone()) else {
            return;
        };
        let bytes = match ibis_formats::markdown::import_markdown_to_docx_bytes(text.as_bytes()) {
            Ok(b) => b,
            Err(err) => {
                if let Some(ai) = self.ai.as_mut()
                    && let Some(m) = ai.messages.get_mut(index)
                {
                    m.note = Some(format!("Lỗi xuất Word: {err}"));
                }
                cx.notify();
                return;
            }
        };
        let directory = self
            .path
            .as_ref()
            .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        let picked = cx.prompt_for_new_path_with_formats(
            &directory,
            Some("TongHop_PDF_AI.docx"),
            &[gpui_kit::SaveFormat {
                label: SharedString::new_static("Word Document (.docx)"),
                extensions: vec!["docx".to_string()],
            }],
        );
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = picked.await {
                let save_res = std::fs::write(&path, &bytes);
                let _ = this.update(cx, |this, cx| {
                    if let Some(ai) = this.ai.as_mut()
                        && let Some(m) = ai.messages.get_mut(index)
                    {
                        m.note = Some(match save_res {
                            Ok(()) => format!("Đã xuất Word: {}", path.display()),
                            Err(e) => format!("Không thể lưu file Word: {e}"),
                        });
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn ai_export_message_to_xlsx(
        &mut self,
        index: usize,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tsv) = self
            .ai
            .as_ref()
            .and_then(|ai| ai.messages.get(index))
            .and_then(|m| {
                m.pdf_export_tsv.clone().or_else(|| {
                    Some(format!("Trang\tNội dung\n1\t{}", m.text.replace('\t', " ").replace('\n', " | ")))
                })
            })
        else {
            return;
        };
        let bytes = match ibis_formats::csv::workbook_from_with_delimiter(&tsv, "TrichXuatPDF", '\t') {
            Ok(b) => b,
            Err(err) => {
                if let Some(ai) = self.ai.as_mut()
                    && let Some(m) = ai.messages.get_mut(index)
                {
                    m.note = Some(format!("Lỗi xuất Excel: {err}"));
                }
                cx.notify();
                return;
            }
        };
        let directory = self
            .path
            .as_ref()
            .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        let picked = cx.prompt_for_new_path_with_formats(
            &directory,
            Some("SoLieu_PDF_AI.xlsx"),
            &[gpui_kit::SaveFormat {
                label: SharedString::new_static("Excel Workbook (.xlsx)"),
                extensions: vec!["xlsx".to_string()],
            }],
        );
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = picked.await {
                let save_res = std::fs::write(&path, &bytes);
                let _ = this.update(cx, |this, cx| {
                    if let Some(ai) = this.ai.as_mut()
                        && let Some(m) = ai.messages.get_mut(index)
                    {
                        m.note = Some(match save_res {
                            Ok(()) => format!("Đã xuất Excel: {}", path.display()),
                            Err(e) => format!("Không thể lưu file Excel: {e}"),
                        });
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn ai_panel(&mut self, window: &Window, cx: &mut Context<Self>) -> Option<SidebarPanel> {
        let kind = self.kind();
        let router_doc_kind = match kind {
            Kind::Document => gear_ai_router::RouterDocumentKind::Writer,
            Kind::Workbook => gear_ai_router::RouterDocumentKind::Spreadsheet,
            Kind::Presentation => gear_ai_router::RouterDocumentKind::Presentation,
            Kind::Pdf => gear_ai_router::RouterDocumentKind::Pdf,
        };
        let _engine = GearAiRouter::global().route(kind);
        let isolated_engine = gear_ai_router::GearAiRouter::global().route(router_doc_kind);
        let ui_theme = gear_ai_ui::AiUiThemeSpec::for_engine(isolated_engine);
        let title = ui_theme.engine.display_title();
        let current_doc_id = format!("live-{}", self.closed);
        let current_rev = format!("undo-{}", self.document.undo_len());

        // Bind active tab into the strictly isolated `gear-ai-router` (zero eager engine init!)
        // and preserve/restore per-document UI chat messages seamlessly when switching tabs.
        gear_ai_router::GearAiRouter::global().bind_and_focus_tab(
            current_doc_id.clone(),
            current_doc_id.clone(),
            current_rev,
            router_doc_kind,
        );
        if let Some(ai) = self.ai.as_mut()
            && ai.active_document_id != current_doc_id
        {
            let old_id = std::mem::replace(&mut ai.active_document_id, current_doc_id.clone());
            let old_msgs = std::mem::take(&mut ai.messages);
            if !old_msgs.is_empty() {
                ai.document_conversations.insert(old_id, old_msgs);
            }
            ai.messages = ai.document_conversations.remove(&current_doc_id).unwrap_or_default();
        }

        if kind == Kind::Pdf
            && self.ai.as_ref().is_some_and(|a| a.pdf_index_status.is_none())
        {
            if let Some((_, _, _, status)) = with_format!(self, pdf_intelligence_status(self)) {
                if let Some(ai) = self.ai.as_mut() {
                    ai.pdf_index_status = Some(status);
                }
            }
        }

        let ai = self.ai.as_ref().filter(|ai| ai.visible || ai.closing)?;
        let title = if kind == Kind::Pdf { "GearAI PDF" } else { title };

        let (is_authed, tier, plan_label, server_url) = ai_auth::global_auth()
            .read()
            .map(|g| (g.is_authenticated(), g.tier.clone(), g.plan_label.clone(), g.server_url.clone()))
            .unwrap_or((false, "basic".to_string(), None, ai_auth::DEFAULT_PROXY_BASE_URL.to_string()));

        // PDF Intelligence & GearSheet Skills 1.0 Native Engine work 100% locally on-device
        // WITHOUT requiring login or an API key!
        let show_chat = kind == Kind::Pdf
            || kind == Kind::Workbook
            || is_authed
            || (ai.auth_error.is_none() && (ai.verifying_key || ai_auth::has_stored_access_key()));
        if !show_chat {
            let body = gatekeeper_body(ai, cx);
            return Some(SidebarPanel {
                title: title.into(),
                body,
            });
        }

        let body = chat_body(ai, kind, &tier, plan_label.as_deref(), &server_url, cx);
        let pinned = composer(ai, kind, window, cx);
        Some(SidebarPanel { title: title.into(), body }.pinned(pinned))
    }
}

/// Parses native function-calling tool call payloads from SSE frames into `ToolCallRequest`s
/// supporting Gemini `functionCall`, OpenAI `function`, and GearOffice `{"tool", "args"}` formats.
fn parse_native_tool_calls(values: &[serde_json::Value]) -> Vec<ToolCallRequest> {
    let mut out = Vec::new();
    for val in values {
        out.extend(ToolCallRequest::from_provider_value(val));
    }
    out
}

fn push_citation_doc(out: &mut Vec<AiCitationCard>, v: &serde_json::Value, warn: Option<String>) {
    let Some(sym) = v.get("so_ky_hieu").and_then(|x| x.as_str()) else { return };
    if out.iter().any(|c| c.so_ky_hieu == sym) {
        return;
    }
    let dieu = v
        .get("dieu_khoan_lien_quan")
        .and_then(|d| d.get("dieu"))
        .and_then(|x| x.as_str())
        .map(str::to_string);
    out.push(AiCitationCard {
        so_ky_hieu: sym.to_string(),
        ten_van_ban: v.get("ten_van_ban").and_then(|x| x.as_str()).unwrap_or(sym).to_string(),
        co_quan_ban_hanh: v.get("co_quan_ban_hanh").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        ngay_hieu_luc: v.get("ngay_hieu_luc").and_then(|x| x.as_str()).unwrap_or("Chưa cập nhật").to_string(),
        status_code: v.get("tinh_trang_hieu_luc").and_then(|x| x.as_str()).unwrap_or("chua_xac_minh").to_string(),
        status_label: v.get("tinh_trang_label").and_then(|x| x.as_str()).unwrap_or("Chưa xác minh").to_string(),
        nguon_chinh_thuc: v.get("nguon_chinh_thuc").and_then(|x| x.as_str()).unwrap_or("Kho pháp luật cục bộ").to_string(),
        url_chinh_thuc: v.get("url_chinh_thuc").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        dieu_khoan: dieu,
        warning: warn.or_else(|| v.get("warning").and_then(|x| x.as_str()).map(str::to_string)),
    });
}

/// Extracts structured legal citation cards from `legal_search`, `legal_verify_citation`,
/// and `legal_review_document` tool results for display separately from the document body (`upgrade.md` §20).
fn extract_citations_from_tool_result(tool: &str, result: &serde_json::Value, out: &mut Vec<AiCitationCard>) {
    match tool {
        "legal_search" => {
            if let Some(arr) = result.get("results").and_then(|v| v.as_array()) {
                for item in arr {
                    push_citation_doc(out, item, None);
                }
            }
        }
        "legal_verify_citation" => {
            if let Some(cit) = result.get("citation").filter(|v| v.is_object()) {
                let w = result
                    .get("replacement_notice")
                    .or_else(|| result.get("amendment_notice"))
                    .and_then(|x| x.as_str())
                    .map(str::to_string);
                push_citation_doc(out, cit, w);
            } else if let Some(q) = result.get("query").and_then(|v| v.as_str()) {
                out.push(AiCitationCard {
                    so_ky_hieu: q.to_string(),
                    ten_van_ban: format!("Chưa xác minh: {q}"),
                    co_quan_ban_hanh: String::new(),
                    ngay_hieu_luc: "Chưa xác minh".into(),
                    status_code: "chua_xac_minh".into(),
                    status_label: "Chưa xác minh".into(),
                    nguon_chinh_thuc: "Cần đối chiếu vbpl.vn / vanban.chinhphu.vn".into(),
                    url_chinh_thuc: String::new(),
                    dieu_khoan: None,
                    warning: result.get("message").and_then(|x| x.as_str()).map(str::to_string),
                });
            }
        }
        "legal_review_document" => {
            if let Some(arr) = result.get("citations").and_then(|v| v.as_array()) {
                for item in arr {
                    if let Some(cit) = item.get("citation").filter(|v| v.is_object()) {
                        let w = item
                            .get("replacement_notice")
                            .or_else(|| item.get("amendment_notice"))
                            .and_then(|x| x.as_str())
                            .map(str::to_string);
                        push_citation_doc(out, cit, w);
                    } else if let Some(q) = item.get("query").and_then(|v| v.as_str()) {
                        out.push(AiCitationCard {
                            so_ky_hieu: q.to_string(),
                            ten_van_ban: format!("Căn cứ chưa có trong kho cục bộ: {q}"),
                            co_quan_ban_hanh: String::new(),
                            ngay_hieu_luc: "Chưa xác minh".into(),
                            status_code: "chua_xac_minh".into(),
                            status_label: "Chưa xác minh".into(),
                            nguon_chinh_thuc: "Cần đối chiếu vbpl.vn".into(),
                            url_chinh_thuc: String::new(),
                            dieu_khoan: None,
                            warning: item.get("message").and_then(|x| x.as_str()).map(str::to_string),
                        });
                    }
                }
            }
        }
        _ => {}
    }
}

fn format_legal_review_markdown(val: &serde_json::Value) -> String {
    let cat = val.get("document_category_label").and_then(|v| v.as_str()).unwrap_or("Văn bản");
    let basis = val.get("rule_set_basis").and_then(|v| v.as_str()).unwrap_or("Nghị định 30/2020/NĐ-CP");
    let errs = val.get("error_count").and_then(|v| v.as_u64()).unwrap_or(0);
    let warns = val.get("warning_count").and_then(|v| v.as_u64()).unwrap_or(0);
    let unv = val.get("unverified_count").and_then(|v| v.as_u64()).unwrap_or(0);
    let ver = val.get("verified_count").and_then(|v| v.as_u64()).unwrap_or(0);

    let mut lines = vec![
        format!("### Kết quả rà soát pháp lý & thể thức"),
        format!("- **Phân loại văn bản:** {cat}"),
        format!("- **Bộ quy tắc tham chiếu:** {basis}"),
        format!("- **Tổng hợp:** **{errs} lỗi**, **{warns} cảnh báo**, **{ver} mục đạt chuẩn**, **{unv} căn cứ chưa xác minh**."),
    ];
    if let Some(arr) = val.get("findings").and_then(|v| v.as_array())
        && !arr.is_empty()
    {
        lines.push(String::new());
        for f in arr.iter().take(14) {
            let sev = f.get("severity_label").and_then(|v| v.as_str()).unwrap_or("Thông tin");
            let msg = f.get("message").and_then(|v| v.as_str()).unwrap_or("");
            let src = f.get("rule_source").and_then(|v| v.as_str()).unwrap_or("");
            lines.push(format!("- **[{sev}]** {msg} *({src})*"));
        }
    }
    if val.get("has_autofixable_issues").and_then(|v| v.as_bool()) == Some(true) {
        lines.push(String::new());
        lines.push("Nhấn nút **Sửa thể thức an toàn** bên dưới để tự động chuẩn hóa khổ A4, căn lề và phông chữ Times New Roman (không làm thay đổi nội dung pháp lý).".into());
    }
    lines.join("\n")
}

fn format_legal_search_markdown(val: &serde_json::Value) -> String {
    let count = val.get("count").and_then(|v| v.as_u64()).unwrap_or(0);
    let notice = val.get("notice").and_then(|v| v.as_str()).unwrap_or("");
    if count == 0 {
        return format!("**Không tìm thấy văn bản phù hợp trong Kho cục bộ.**\n\n{notice}");
    }
    let mut lines = vec![format!("### Kết quả tra cứu Kho pháp luật ({count} văn bản)")];
    if let Some(arr) = val.get("results").and_then(|v| v.as_array()) {
        for item in arr.iter().take(5) {
            let sym = item.get("so_ky_hieu").and_then(|v| v.as_str()).unwrap_or("");
            let title = item.get("ten_van_ban").and_then(|v| v.as_str()).unwrap_or("");
            let status = item.get("tinh_trang_label").and_then(|v| v.as_str()).unwrap_or("");
            let eff = item.get("ngay_hieu_luc").and_then(|v| v.as_str()).unwrap_or("");
            lines.push(format!("- **{sym}** — {title} *(Hiệu lực: {eff} · Trạng thái: **{status}**)*"));
            if let Some(art) = item.get("dieu_khoan_lien_quan").filter(|v| v.is_object()) {
                let d = art.get("dieu").and_then(|v| v.as_str()).unwrap_or("");
                let nd = art.get("noi_dung").and_then(|v| v.as_str()).unwrap_or("");
                let clipped: String = nd.chars().take(240).collect();
                lines.push(format!("  - *{d}*: {clipped}"));
            }
            if let Some(w) = item.get("warning").and_then(|v| v.as_str()) {
                lines.push(format!("  - ⚠️ {w}"));
            }
        }
    }
    if !notice.is_empty() {
        lines.push(String::new());
        lines.push(format!("*{notice}*"));
    }
    lines.join("\n")
}

fn format_elapsed_vi(ms: u64) -> String {
    if ms < 1_000 {
        format!("{ms} ms")
    } else {
        format!("{:.1} giây", ms as f64 / 1_000.0)
    }
}

/// Builds a readable structural summary of the open document:
/// - For Word (`.docx`): includes readable body paragraphs, table cell text, and header/footer text
///   (up to ~14,000 chars) so partial edits never miss dates, headers, tables, or signatures.
/// - For Excel (`.xlsx`): includes sheet dimensions, headers, merges, tables, formulas, subtotals,
///   and a compact TSV preview for sheets with ≤ 35 rows.
fn summarize_open_presentation(pres: &ibis_doc_model::Presentation, kind: Kind, fallback_text: &str) -> String {
    use ibis_doc_model::{Block, CellValue, ShapeKind};
    match kind {
        Kind::Document => {
            let Some(flow) = pres.flow.as_deref() else {
                return "Tài liệu Word hiện đang TRỐNG.".to_string();
            };
            let mut para_count = 0usize;
            let mut table_count = 0usize;
            let mut preview = Vec::new();
            let mut char_budget = 0usize;
            const MAX_WORD_CHARS: usize = 14_000;
            let mut push_line = |line: String| {
                if char_budget < MAX_WORD_CHARS {
                    char_budget += line.chars().count() + 1;
                    preview.push(line);
                }
            };

            let header_txt: Vec<String> = flow
                .header
                .iter()
                .filter_map(|b| match b {
                    Block::Paragraph(p) => {
                        let t = p.text();
                        (!t.trim().is_empty()).then(|| t.trim().to_string())
                    }
                    _ => None,
                })
                .collect();
            if !header_txt.is_empty() {
                push_line(format!("[Header] {}", header_txt.join(" | ")));
            }

            for b in &flow.body {
                match b {
                    Block::Paragraph(p) => {
                        let t = p.text();
                        let tr = t.trim();
                        if !tr.is_empty() {
                            push_line(format!("[P{para_count}] {tr}"));
                        }
                        para_count += 1;
                    }
                    Block::Table(tb) => {
                        let cols = tb.rows.first().map_or(0, |r| r.cells.len());
                        push_line(format!("[Table {table_count}: {}×{}]", tb.rows.len(), cols));
                        for (r_idx, row) in tb.rows.iter().enumerate() {
                            let cells: Vec<String> = row
                                .cells
                                .iter()
                                .map(|c| {
                                    c.blocks
                                        .iter()
                                        .filter_map(|cb| match cb {
                                            Block::Paragraph(cp) => {
                                                let t = cp.text();
                                                (!t.trim().is_empty()).then(|| t.trim().to_string())
                                            }
                                            _ => None,
                                        })
                                        .collect::<Vec<_>>()
                                        .join(" / ")
                                })
                                .collect();
                            if cells.iter().any(|c| !c.is_empty()) {
                                push_line(format!("  | R{}: {} |", r_idx + 1, cells.join(" | ")));
                            }
                        }
                        table_count += 1;
                    }
                }
            }

            let footer_txt: Vec<String> = flow
                .footer
                .iter()
                .filter_map(|b| match b {
                    Block::Paragraph(p) => {
                        let t = p.text();
                        (!t.trim().is_empty()).then(|| t.trim().to_string())
                    }
                    _ => None,
                })
                .collect();
            if !footer_txt.is_empty() {
                push_line(format!("[Footer] {}", footer_txt.join(" | ")));
            }

            if preview.is_empty() && fallback_text.trim().is_empty() {
                "Tài liệu Word hiện đang TRỐNG (0 từ).".to_string()
            } else {
                format!(
                    "Word DOCX: {para_count} đoạn, {table_count} bảng (~{} từ).\n{}",
                    word_count(fallback_text),
                    preview.join("\n")
                )
            }
        }
        Kind::Workbook => {
            let col_letters = |mut c: u32| -> String {
                let mut s = String::new();
                loop {
                    s.insert(0, (b'A' + (c % 26) as u8) as char);
                    if c < 26 { break; }
                    c = c / 26 - 1;
                }
                s
            };
            let cell_disp = |text: &str, value: &CellValue| -> String {
                if !text.is_empty() {
                    text.to_string()
                } else {
                    match value {
                        CellValue::Empty => String::new(),
                        CellValue::Number(n) => n.to_string(),
                        CellValue::Text(s) => s.clone(),
                        CellValue::Bool(b) => if *b { "TRUE".into() } else { "FALSE".into() },
                        CellValue::Error(e) => e.to_string(),
                    }
                }
            };
            let mut lines = Vec::new();
            for (idx, slide) in pres.slides.iter().enumerate() {
                let name = slide
                    .name
                    .clone()
                    .or_else(|| pres.workbook.as_deref().and_then(|wb| wb.sheets.get(idx)).map(|s| s.name.clone()))
                    .unwrap_or_else(|| format!("Sheet{}", idx + 1));
                let Some(sheet) = slide.shapes.iter().find_map(|sh| match &sh.kind {
                    ShapeKind::Sheet(s) => Some(s.as_ref()),
                    _ => None,
                }) else {
                    continue;
                };
                let mut count = 0usize;
                let mut formulas = 0usize;
                let (mut min_r, mut max_r, mut min_c, mut max_c) = (u32::MAX, 0u32, u32::MAX, 0u32);
                for c in &sheet.cells {
                    if !matches!(c.value, CellValue::Empty) || c.formula.is_some() {
                        count += 1;
                        if c.formula.is_some() {
                            formulas += 1;
                        }
                        min_r = min_r.min(c.row);
                        max_r = max_r.max(c.row);
                        min_c = min_c.min(c.column);
                        max_c = max_c.max(c.column);
                    }
                }
                if count == 0 {
                    lines.push(format!("- Sheet `{name}`: trống"));
                } else {
                    let row_span = max_r - min_r + 1;
                    let range = format!("{}{}:{}{}", col_letters(min_c), min_r + 1, col_letters(max_c), max_r + 1);
                    let mut headers: Vec<(u32, String)> = sheet
                        .cells
                        .iter()
                        .filter(|c| c.row == min_r && (!matches!(c.value, CellValue::Empty) || c.formula.is_some()))
                        .map(|c| (c.column, cell_disp(&c.text, &c.value)))
                        .collect();
                    headers.sort_by_key(|(c, _)| *c);
                    let hdr_str = headers
                        .into_iter()
                        .take(24)
                        .map(|(c, t)| format!("{}:{}", col_letters(c), t.chars().take(28).collect::<String>()))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let first_data_row = if row_span > 1 { min_r + 2 } else { min_r + 1 };
                    let last_data_row = max_r + 1;
                    let mut notes = Vec::new();
                    if !sheet.merges.is_empty() {
                        notes.push(format!("{} vùng gộp ô", sheet.merges.len()));
                    }
                    if !sheet.hidden_rows.is_empty() || !sheet.hidden_columns.is_empty() {
                        notes.push(format!("ẩn {} dòng/{} cột", sheet.hidden_rows.len(), sheet.hidden_columns.len()));
                    }
                    if !sheet.tables.is_empty() {
                        notes.push(format!("{} Table", sheet.tables.len()));
                    }
                    if !sheet.pivots.is_empty() {
                        notes.push(format!("{} PivotTable", sheet.pivots.len()));
                    }
                    if sheet.auto_filter.is_some() {
                        notes.push("AutoFilter".to_string());
                    }
                    if formulas > 0 {
                        notes.push(format!("{formulas} công thức"));
                    }
                    let extra = if notes.is_empty() {
                        String::new()
                    } else {
                        format!(" | Cấu trúc: {}", notes.join(", "))
                    };
                    lines.push(format!(
                        "- Sheet `{name}`: UsedRange={range} ({row_span} dòng, dữ liệu hàng {first_data_row}..{last_data_row}, {count} ô) | Tiêu đề cột: [{hdr_str}]{extra}"
                    ));
                    // For compact sheets (<= 35 rows, <= 16 cols), include a clean A1-indexed TSV preview
                    // so the AI sees small tables immediately without wasted extra read turns.
                    if row_span <= 35 && (max_c - min_c + 1) <= 16 && idx < 2 {
                        let mut by_row: std::collections::BTreeMap<u32, Vec<(u32, String)>> =
                            std::collections::BTreeMap::new();
                        for c in &sheet.cells {
                            if !matches!(c.value, CellValue::Empty) || c.formula.is_some() {
                                by_row
                                    .entry(c.row)
                                    .or_default()
                                    .push((c.column, cell_disp(&c.text, &c.value).chars().take(48).collect()));
                            }
                        }
                        for (r, mut cols) in by_row {
                            cols.sort_by_key(|(c, _)| *c);
                            let row_txt = cols
                                .into_iter()
                                .map(|(c, v)| format!("{}{}={v}", col_letters(c), r + 1))
                                .collect::<Vec<_>>()
                                .join("\t");
                            lines.push(format!("  R{}: {row_txt}", r + 1));
                        }
                    }
                }
            }
            if lines.is_empty() {
                "Workbook Excel trống.".to_string()
            } else {
                format!("Excel Workbook ({} sheet):\n{}", pres.slides.len(), lines.join("\n"))
            }
        }
        Kind::Presentation => {
            let mut lines = Vec::new();
            for (idx, slide) in pres.slides.iter().enumerate().take(24) {
                let mut title = String::new();
                for sh in &slide.shapes {
                    let t = match &sh.kind {
                        ShapeKind::TextBox(b) => Some(b.text()),
                        ShapeKind::Auto(a) => a.text.as_ref().map(|b| b.text()),
                        _ => None,
                    };
                    if let Some(txt) = t {
                        let first = txt.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
                        if !first.is_empty() {
                            title = first.chars().take(80).collect();
                            break;
                        }
                    }
                }
                lines.push(format!(
                    "- Slide {}: {} đối tượng{}",
                    idx + 1,
                    slide.shapes.len(),
                    if title.is_empty() { String::new() } else { format!(" — \"{title}\"") }
                ));
            }
            format!("PowerPoint ({} slide):\n{}", pres.slides.len(), lines.join("\n"))
        }
        Kind::Pdf => "Tài liệu PDF (chỉ đọc).".to_string(),
    }
}

/// Reusable Apple Liquid Glass UI design tokens & multi-layer shadow/refraction helpers for GPUI.
pub mod glass_theme {
    use gpui_kit::*;

    pub struct GlassTheme;

    impl GlassTheme {
        pub const PRIMARY: u32 = 0x007AFF;
        pub const SECONDARY: u32 = 0x00C7E8;
        pub const ACCENT: u32 = 0x7655FF;
        pub const BG_LIGHT: u32 = 0xEAF2FF;
        pub const TEXT_PRIMARY_LIGHT: u32 = 0x142138;
        pub const TEXT_SECONDARY_LIGHT: u32 = 0x64748B;

        pub const PANEL_BG_LIGHT: u32 = 0xEAF2FF_F2;
        pub const PANEL_BG_DARK: u32 = 0x1B2232_F5;
        pub const SPECULAR_RIM_LIGHT: u32 = 0xFFFFFF_BF;
        pub const SPECULAR_RIM_DARK: u32 = 0xFFFFFF_24;
        pub const CARD_BG_LIGHT: u32 = 0xFFFFFF_B8;
        pub const CARD_BG_DARK: u32 = 0x262E3E_CC;
        pub const CARD_BORDER_LIGHT: u32 = 0xFFFFFF_D9;
        pub const CARD_BORDER_DARK: u32 = 0xFFFFFF_1F;
        pub const SEGMENT_TRACK: u32 = 0xFFFFFF_73;
        pub const APPLE_BLUE: u32 = 0x007AFF;
        pub const AI_INDIGO: u32 = 0x7655FF;
        pub const INPUT_BG_LIGHT: u32 = 0xFFFFFF_B8;
        pub const INPUT_BG_DARK: u32 = 0x1E2534_C4;
        pub const GLOW_BORDER: u32 = 0xFFFFFF_FA;
        pub const GLOW_SHADOW: u32 = 0x0F172A_1C;
        pub const CONTEXT_BG_LIGHT: u32 = 0xFFFFFF_B3;
        pub const CONTEXT_FG: u32 = 0x334155;

        pub fn primary_cyan_gradient() -> Background {
            gpui::linear_gradient(
                135.0,
                gpui::linear_color_stop(gpui::rgb(Self::PRIMARY), 0.0),
                gpui::linear_color_stop(gpui::rgb(Self::SECONDARY), 1.0),
            )
        }

        pub fn card_shadow(dark: bool) -> Vec<gpui::BoxShadow> {
            let mode = crate::design_system::GearTheme::performance_mode();
            if matches!(
                mode,
                crate::design_system::PerformanceMode::Performance
                    | crate::design_system::PerformanceMode::ReducedTransparency
            ) {
                return vec![];
            }
            if mode == crate::design_system::PerformanceMode::HighQuality {
                return vec![
                    gpui::BoxShadow {
                        color: gpui::rgba(if dark { 0x000000_4A } else { 0x0F172A_12 }).into(),
                        offset: point(px(0.), px(8.)),
                        blur_radius: px(22.),
                        spread_radius: px(0.),
                        inset: false,
                    },
                    gpui::BoxShadow {
                        color: gpui::rgba(if dark { 0xFFFFFF_24 } else { 0xFFFFFF_FA }).into(),
                        offset: point(px(0.), px(1.5)),
                        blur_radius: px(2.),
                        spread_radius: px(0.),
                        inset: true,
                    },
                    gpui::BoxShadow {
                        color: gpui::rgba(if dark { 0x000000_26 } else { 0x0F172A_08 }).into(),
                        offset: point(px(0.), px(-1.)),
                        blur_radius: px(2.),
                        spread_radius: px(0.),
                        inset: true,
                    },
                ];
            }
            vec![
                gpui::BoxShadow {
                    color: gpui::rgba(if dark { 0x000000_3A } else { 0x0F172A_0E }).into(),
                    offset: point(px(0.), px(5.)),
                    blur_radius: px(16.),
                    spread_radius: px(0.),
                    inset: false,
                },
                gpui::BoxShadow {
                    color: gpui::rgba(if dark { 0xFFFFFF_18 } else { 0xFFFFFF_EB }).into(),
                    offset: point(px(0.), px(1.)),
                    blur_radius: px(1.5),
                    spread_radius: px(0.),
                    inset: true,
                },
            ]
        }

        pub fn recessed_shadow(dark: bool) -> Vec<gpui::BoxShadow> {
            vec![
                gpui::BoxShadow {
                    color: gpui::rgba(if dark { 0x000000_40 } else { 0x142138_12 }).into(),
                    offset: point(px(0.), px(1.)),
                    blur_radius: px(4.),
                    spread_radius: px(0.),
                    inset: true,
                },
            ]
        }

        pub fn focus_glow_shadow() -> Vec<gpui::BoxShadow> {
            vec![
                gpui::BoxShadow {
                    color: gpui::rgba(Self::GLOW_SHADOW).into(),
                    offset: point(px(0.), px(8.)),
                    blur_radius: px(24.),
                    spread_radius: px(0.),
                    inset: false,
                },
                gpui::BoxShadow {
                    color: gpui::rgba(0xFFFFFF_FF).into(),
                    offset: point(px(0.), px(1.5)),
                    blur_radius: px(2.),
                    spread_radius: px(0.),
                    inset: true,
                },
            ]
        }
    }

    pub trait GlassExt: Styled + Sized {
        /// Applies an Apple Liquid Glass floating card surface (translucent tint + specular rim + inset highlight).
        fn glass_card(self, dark: bool) -> Self {
            self.rounded(px(16.))
                .p(px(12.))
                .bg(gpui::rgba(if dark { GlassTheme::CARD_BG_DARK } else { GlassTheme::CARD_BG_LIGHT }))
                .border_1()
                .border_color(gpui::rgba(if dark { GlassTheme::CARD_BORDER_DARK } else { GlassTheme::CARD_BORDER_LIGHT }))
                .shadow(GlassTheme::card_shadow(dark))
        }
    }

    impl<T: Styled> GlassExt for T {}
}

use glass_theme::GlassTheme;

// ----- Subtle Liquid Glass Views (Gatekeeper + 3-Tier Pill + Streaming Chat) --------------------

fn glass_card(tokens: &crate::design_system::DesignTokens) -> Div {
    let glass = GearTheme::liquid_glass(tokens.scheme);
    v_flex()
        .relative()
        .overflow_hidden()
        .w_full()
        .min_w_0()
        .gap_2()
        .p(px(14.))
        .rounded(px(16.))
        .bg(GearTheme::liquid_glass_gradient(tokens.scheme))
        .border_1()
        .border_color(glass.rim_soft)
        .shadow(GearTheme::liquid_glass_shadow(tokens.scheme))
}

fn tier_rank(tier: &str) -> u8 {
    match tier {
        "promax" => 2,
        "vip" => 1,
        _ => 0,
    }
}

/// Liquid Glass Segmented Pill displaying and switching between Basic / VIP / ProMax tiers.
/// Users may switch down to lower tiers for speed; higher tiers remain locked.
fn tier_segmented_pill(
    authorized_tier: &str,
    preferred_mode: Option<&str>,
    tokens: &crate::design_system::DesignTokens,
    cx: &mut Context<SlideEditor>,
) -> Div {
    let is_dark = matches!(tokens.scheme, crate::design_system::ColorScheme::Dark);
    let max_rank = tier_rank(authorized_tier);
    let active_tier = preferred_mode.unwrap_or(authorized_tier);
    let specs: [(&'static str, &'static str, Hsla); 3] = [
        ("basic", "Basic", if is_dark { tokens.text.primary } else { gpui::rgb(GlassTheme::TEXT_PRIMARY_LIGHT).into() }),
        ("vip", "VIP", gpui::rgb(GlassTheme::PRIMARY).into()),
        ("promax", "ProMax", gpui::rgb(GlassTheme::ACCENT).into()),
    ];
    let active_bg: Hsla = if is_dark { gpui::rgba(0x363F52_F2).into() } else { gpui::rgba(0xFFFFFF_EB).into() };
    let active_shadow = vec![
        gpui::BoxShadow {
            color: gpui::rgba(if is_dark { 0x000000_40 } else { 0x142138_14 }).into(),
            offset: point(px(0.), px(2.)),
            blur_radius: px(8.),
            spread_radius: px(0.),
            inset: false,
        },
        gpui::BoxShadow {
            color: gpui::rgba(if is_dark { 0xFFFFFF_1A } else { 0xFFFFFF_FF }).into(),
            offset: point(px(0.), px(1.)),
            blur_radius: px(1.),
            spread_radius: px(0.),
            inset: true,
        },
    ];

    // Liquid Glass Segmented Control (height 34px) with recessed glass track & elevated active tab
    let active_rim: Hsla = if is_dark { gpui::rgba(0xFFFFFF_29).into() } else { gpui::rgba(0xFFFFFF_FF).into() };
    let mut pill = h_flex()
        .w_full()
        .h(px(34.))
        .p(px(3.))
        .gap(px(3.))
        .rounded(px(12.))
        .bg(gpui::rgba(if is_dark { 0xFFFFFF_10 } else { GlassTheme::SEGMENT_TRACK }))
        .border_1()
        .border_color(gpui::rgba(if is_dark { 0xFFFFFF_1A } else { GlassTheme::SPECULAR_RIM_LIGHT }))
        .shadow(GlassTheme::recessed_shadow(is_dark))
        .items_center();

    for (id, label, fg) in specs {
        let rank = tier_rank(id);
        let allowed = rank <= max_rank;
        let selected = active_tier == id;
        let mode_val = id.to_string();
        pill = pill.child(
            div()
                .id(SharedString::from(format!("ai-tier-pill-{id}")))
                .flex_1()
                .h(px(26.))
                .rounded(px(9.))
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                .when(selected, |d| {
                    d.bg(active_bg)
                        .border_1()
                        .border_color(active_rim)
                        .shadow(active_shadow.clone())
                        .text_color(fg)
                })
                .when(!selected && allowed, |d| {
                    d.text_color(if is_dark { tokens.text.secondary } else { gpui::rgb(GlassTheme::TEXT_SECONDARY_LIGHT).into() })
                        .cursor_pointer()
                        .hover(move |s| s.bg(gpui::rgba(0xFFFFFF_66)).text_color(fg))
                })
                .when(!allowed, |d| d.opacity(0.48).text_color(tokens.text.tertiary))
                .when(allowed, |d| {
                    d.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(ai) = this.ai.as_mut() {
                            ai.preferred_mode = Some(mode_val.clone());
                        }
                        cx.notify();
                    }))
                })
                .child(SharedString::new_static(label)),
        );
    }
    pill
}

/// Strips complete or in-progress internal ` ```gearoffice-* ` and registered JSON tool-call blocks
/// so raw tool JSON NEVER leaks into the user chat view (`upgrade.md` §2 & §10).
fn strip_internal_blocks_for_display(text: &str) -> String {
    let (sanitized, _) = agent::sanitize_provider_response(text);
    let mut out = agent::strip_agent_blocks(&sanitized);
    for lang in [
        "gearoffice-document",
        "gearoffice-edit",
        "gearoffice-highlight",
        "gearoffice-replace-doc",
        "gearoffice-append",
    ] {
        let (cleaned, _) = extract_fenced_blocks(&out, lang);
        out = cleaned;
    }
    // Also hide an unclosed trailing ```gearoffice-..., ```tool-call, or raw DSML tag while streaming.
    for prefix in ["```gearoffice-", "```tool-call", "<｜DSML", "<|DSML"] {
        if let Some(idx) = out.find(prefix) {
            out.truncate(idx);
        }
    }
    out.trim_end().to_string()
}

/// Parses inline Markdown (`**bold**`, `__bold__`, `*italic*`, `` `code` ``) into a GPUI `StyledText`.
fn render_inline_markdown(
    text: &str,
    base_color: Hsla,
    tokens: &crate::design_system::DesignTokens,
) -> AnyElement {
    let mut plain = String::with_capacity(text.len());
    let mut highlights: Vec<(std::ops::Range<usize>, HighlightStyle)> = Vec::new();
    let mut rest = text;

    while !rest.is_empty() {
        // 1. Inline code: `code`
        if let Some(after) = rest.strip_prefix('`')
            && let Some(end) = after.find('`')
            && end > 0
        {
            let start = plain.len();
            plain.push_str(&after[..end]);
            let range = start..plain.len();
            highlights.push((
                range,
                HighlightStyle {
                    color: Some(tokens.accents.primary),
                    background_color: Some(tokens.surfaces.pill_hover),
                    ..Default::default()
                },
            ));
            rest = &after[end + 1..];
            continue;
        }
        // 2. Bold: **text** or __text__
        if let Some(after) = rest.strip_prefix("**")
            && let Some(end) = after.find("**")
            && end > 0
        {
            let start = plain.len();
            plain.push_str(&after[..end]);
            let range = start..plain.len();
            highlights.push((
                range,
                HighlightStyle {
                    font_weight: Some(FontWeight::BOLD),
                    ..Default::default()
                },
            ));
            rest = &after[end + 2..];
            continue;
        }
        if let Some(after) = rest.strip_prefix("__")
            && let Some(end) = after.find("__")
            && end > 0
        {
            let start = plain.len();
            plain.push_str(&after[..end]);
            let range = start..plain.len();
            highlights.push((
                range,
                HighlightStyle {
                    font_weight: Some(FontWeight::BOLD),
                    ..Default::default()
                },
            ));
            rest = &after[end + 2..];
            continue;
        }
        // 3. Italic: *text* (single asterisk, not space after opening)
        if let Some(after) = rest.strip_prefix('*')
            && !after.starts_with('*')
            && !after.starts_with(' ')
            && let Some(end) = after.find('*')
            && end > 0
        {
            let start = plain.len();
            plain.push_str(&after[..end]);
            let range = start..plain.len();
            highlights.push((
                range,
                HighlightStyle {
                    font_style: Some(FontStyle::Italic),
                    ..Default::default()
                },
            ));
            rest = &after[end + 1..];
            continue;
        }
        // Regular character
        let mut chars = rest.chars();
        if let Some(ch) = chars.next() {
            plain.push(ch);
            rest = chars.as_str();
        } else {
            break;
        }
    }

    if plain.is_empty() {
        plain.push(' ');
    }
    let styled = if highlights.is_empty() {
        StyledText::new(plain)
    } else {
        StyledText::new(plain).with_highlights(highlights)
    };
    div().w_full().min_w_0().text_color(base_color).child(styled).into_any_element()
}

/// Renders Markdown blocks cleanly (headings, bullet/numbered lists, code blocks, quotes, inline bold/italic/code).
fn render_markdown(
    text: &str,
    is_error: bool,
    tokens: &crate::design_system::DesignTokens,
) -> Div {
    let base_color: Hsla = if is_error {
        gpui::rgb(0xb91c1c).into()
    } else {
        tokens.text.primary
    };
    let mut container = v_flex().w_full().min_w_0().gap(px(6.)).text_size(px(13.)).line_height(px(20.));
    let mut in_code_block = false;
    let mut code_lines: Vec<String> = Vec::new();

    for raw_line in text.lines() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with("```") {
            if in_code_block {
                let code_text = code_lines.join("\n");
                code_lines.clear();
                in_code_block = false;
                if !code_text.is_empty() {
                    container = container.child(
                        div()
                            .w_full()
                            .min_w_0()
                            .px(px(10.))
                            .py(px(8.))
                            .rounded(px(8.))
                            .bg(tokens.surfaces.inspector)
                            .border_1()
                            .border_color(tokens.borders.hairline)
                            .text_xs()
                            .text_color(tokens.text.primary)
                            .child(SharedString::from(code_text)),
                    );
                }
            } else {
                in_code_block = true;
            }
            continue;
        }
        if in_code_block {
            code_lines.push(raw_line.to_string());
            continue;
        }
        if trimmed.is_empty() {
            continue;
        }
        // Horizontal rule
        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            container = container.child(div().w_full().h(px(1.)).my(px(2.)).bg(tokens.borders.hairline));
            continue;
        }
        // Headings (#, ##, ###, ####)
        if let Some(h) = trimmed
            .strip_prefix("#### ")
            .or_else(|| trimmed.strip_prefix("### "))
            .or_else(|| trimmed.strip_prefix("## "))
            .or_else(|| trimmed.strip_prefix("# "))
        {
            let is_major = trimmed.starts_with("# ") || trimmed.starts_with("## ");
            container = container.child(
                div()
                    .w_full()
                    .min_w_0()
                    .pt(px(3.))
                    .font_weight(FontWeight::BOLD)
                    .when(is_major, |d| d.text_size(px(14.)))
                    .when(!is_major, |d| d.text_size(px(13.)))
                    .child(render_inline_markdown(h.trim(), base_color, tokens)),
            );
            continue;
        }
        // Blockquote (> ...)
        if let Some(q) = trimmed.strip_prefix("> ") {
            container = container.child(
                div()
                    .w_full()
                    .min_w_0()
                    .pl(px(8.))
                    .border_l_2()
                    .border_color(tokens.accents.primary)
                    .child(render_inline_markdown(q, tokens.text.secondary, tokens)),
            );
            continue;
        }
        // Unordered bullet list (- item / * item / • item)
        if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("• "))
        {
            container = container.child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .items_start()
                    .gap(px(6.))
                    .pl(px(4.))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(tokens.accents.primary)
                            .font_weight(FontWeight::BOLD)
                            .child("•"),
                    )
                    .child(div().flex_1().min_w_0().child(render_inline_markdown(item, base_color, tokens))),
            );
            continue;
        }
        // Ordered numbered list (1. item, 2. item, ...)
        if let Some(dot_idx) = trimmed.find(". ")
            && dot_idx > 0
            && dot_idx <= 3
            && trimmed[..dot_idx].chars().all(|c| c.is_ascii_digit())
        {
            let num = &trimmed[..=dot_idx];
            let rest_item = trimmed[dot_idx + 2..].trim_start();
            container = container.child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .items_start()
                    .gap(px(6.))
                    .pl(px(2.))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(tokens.accents.primary)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(SharedString::from(num.to_string())),
                    )
                    .child(div().flex_1().min_w_0().child(render_inline_markdown(rest_item, base_color, tokens))),
            );
            continue;
        }
        // Normal paragraph
        container = container.child(render_inline_markdown(trimmed, base_color, tokens));
    }

    if in_code_block && !code_lines.is_empty() {
        container = container.child(
            div()
                .w_full()
                .min_w_0()
                .px(px(10.))
                .py(px(8.))
                .rounded(px(8.))
                .bg(tokens.surfaces.inspector)
                .border_1()
                .border_color(tokens.borders.hairline)
                .text_xs()
                .text_color(tokens.text.primary)
                .child(SharedString::from(code_lines.join("\n"))),
        );
    }

    container
}

fn gatekeeper_body(ai: &AiPanel, cx: &mut Context<SlideEditor>) -> AnyElement {
    let tokens = GearTheme::current();
    let glass = GearTheme::liquid_glass(tokens.scheme);
    let verifying = ai.verifying_key;

    v_flex()
        .w_full()
        .min_w_0()
        .gap_3()
        .px(px(14.))
        .py(px(12.))
        .child(
            glass_card(&tokens)
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .size(px(34.))
                                .rounded_full()
                                .bg(glass.tier_vip_bg)
                                .border_1()
                                .border_color(glass.tier_vip_border)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(Icon::new(Material("lock")).size(px(18.)).text_color(tokens.accents.primary)),
                        )
                        .child(
                            v_flex()
                                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(tokens.text.primary).child("Kích hoạt GearOffice AI"))
                                .child(div().text_xs().text_color(tokens.text.secondary).child("Basic · VIP · ProMax")),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(tokens.text.secondary)
                        .child("Nhập Access Key để sử dụng GearOffice AI. Key được lưu mã hóa trong Windows Credential Manager."),
                ),
        )
        .child(
            glass_card(&tokens)
                .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(tokens.text.secondary).child("ACCESS KEY"))
                .child(Input::new(&ai.access_key_input).small())
                .when_some(ai.auth_error.clone(), |d, err| {
                    d.child(
                        div()
                            .p(px(8.))
                            .rounded(px(10.))
                            .bg(hsla(0.0, 0.85, 0.55, 0.12))
                            .border_1()
                            .border_color(hsla(0.0, 0.75, 0.50, 0.35))
                            .text_xs()
                            .text_color(gpui::rgb(0xb91c1c))
                            .child(SharedString::from(err)),
                    )
                })
                .child(
                    crate::chrome::action_button("ai-unlock-submit")
                        .primary()
                        .small()
                        .w_full()
                        .rounded_full()
                        .icon(Material("auto_awesome"))
                        .label(if verifying { "Đang xác thực Key…" } else { "Mở khóa GearOffice AI" })
                        .disabled(verifying)
                        .on_click(cx.listener(|this, _, window, cx| this.ai_verify_key_submit(window, cx))),
                ),
        )
        .into_any_element()
}

fn extract_fenced_blocks(text: &str, lang: &str) -> (String, Vec<String>) {
    let opener = format!("```{lang}");
    let mut cleaned = String::with_capacity(text.len());
    let mut blocks = Vec::new();
    let mut rest = text;

    while let Some(start) = rest.find(&opener) {
        cleaned.push_str(&rest[..start]);
        let after_open = &rest[start + opener.len()..];
        let body_start = after_open.find('\n').map_or(0, |i| i + 1);
        let body_slice = &after_open[body_start..];
        if let Some(end) = body_slice.find("```") {
            let block = body_slice[..end].trim().to_string();
            if !block.is_empty() {
                blocks.push(block);
            }
            rest = &body_slice[end + 3..];
        } else {
            // Unclosed block: keep as plain text
            cleaned.push_str(&rest[start..]);
            rest = "";
            break;
        }
    }
    cleaned.push_str(rest);
    (cleaned, blocks)
}


/// Searches body, nested tables, headers, and footers for `needle` (normalizing NBSP -> space
/// and falling back to case-insensitive matching) while capturing exact `InsertFormat`.
fn find_span_with_format_in_flow(
    flow: &ibis_doc_model::FlowDocument,
    needle: &str,
) -> Option<(u32, usize, usize, Option<ibis_doc_model::InsertFormat>)> {
    for blocks in [
        &flow.body,
        &flow.header,
        &flow.footer,
        &flow.header_first,
        &flow.footer_first,
        &flow.header_even,
        &flow.footer_even,
    ] {
        if let Some(hit) = find_span_with_format(blocks, needle) {
            return Some(hit);
        }
    }
    None
}

/// Finds `needle` in `blocks` (normalizing NBSP -> space, with case-insensitive fallback)
/// and captures the exact `InsertFormat` at the start of the matched span so direct Word
/// replacements preserve typography verbatim even across multiple runs.
fn find_span_with_format(
    blocks: &[ibis_doc_model::Block],
    needle: &str,
) -> Option<(u32, usize, usize, Option<ibis_doc_model::InsertFormat>)> {
    use ibis_doc_model::Block;
    let norm_space = |s: &str| -> Vec<char> {
        s.chars()
            .map(|c| match c {
                '\u{00a0}' | '\u{202f}' | '\u{2009}' | '\u{2007}' => ' ',
                other => other,
            })
            .collect()
    };
    let needle_chars = norm_space(needle);
    if needle_chars.is_empty() {
        return None;
    }
    let needle_lower: Vec<char> = needle_chars
        .iter()
        .flat_map(|c| c.to_lowercase())
        .collect();

    for b in blocks {
        match b {
            Block::Paragraph(p) => {
                let raw = p.text();
                let hay = norm_space(&raw);
                if hay.len() >= needle_chars.len() {
                    if let Some(start_ch) = hay.windows(needle_chars.len()).position(|w| w == needle_chars.as_slice()) {
                        let fmt = format_at_char(p, start_ch);
                        return Some((p.id, start_ch, start_ch + needle_chars.len(), fmt));
                    }
                    let hay_lower: Vec<char> = hay.iter().flat_map(|c| c.to_lowercase()).collect();
                    if hay_lower.len() == hay.len()
                        && needle_lower.len() == needle_chars.len()
                        && let Some(start_ch) = hay_lower.windows(needle_lower.len()).position(|w| w == needle_lower.as_slice())
                    {
                        let fmt = format_at_char(p, start_ch);
                        return Some((p.id, start_ch, start_ch + needle_lower.len(), fmt));
                    }
                }
            }
            Block::Table(t) => {
                for row in &t.rows {
                    for cell in &row.cells {
                        if let Some(hit) = find_span_with_format(&cell.blocks, needle) {
                            return Some(hit);
                        }
                    }
                }
            }
        }
    }
    None
}

fn format_at_char(
    p: &ibis_doc_model::FlowParagraph,
    target_char: usize,
) -> Option<ibis_doc_model::InsertFormat> {
    let mut seen = 0usize;
    let build = |run: &ibis_doc_model::FlowRun| {
        let mut fmt = run.format.clone();
        if fmt.bold.is_none() {
            fmt.bold = Some(run.style.bold);
        }
        if fmt.italic.is_none() {
            fmt.italic = Some(run.style.italic);
        }
        if fmt.size.is_none() && run.style.size > 0 {
            fmt.size = Some(run.style.size);
        }
        if fmt.font.is_none() && run.style.font.is_some() {
            fmt.font = run.style.font.clone();
        }
        ibis_doc_model::InsertFormat {
            format: fmt,
            char_style: run.char_style.clone(),
        }
    };
    for run in &p.runs {
        let len = run.len();
        if target_char < seen + len || (len == 0 && target_char == seen) {
            return Some(build(run));
        }
        seen += len;
    }
    p.runs.last().map(build)
}

fn agent_phase_label(phase: &AgentPhase) -> String {
    match phase {
        AgentPhase::AnalyzingRequest => "Đang phân tích yêu cầu…".to_string(),
        AgentPhase::ReadingDocument { tool, step, max_steps } => {
            let label = agent::friendly_tool_name(tool);
            format!("{label} (Bước {step}/{max_steps})…")
        }
        AgentPhase::PlanningActions { step, max_steps } => {
            format!("Đang lập kế hoạch thao tác (Bước {step}/{max_steps})…")
        }
        AgentPhase::ExecutingAction { tool, step, max_steps } => {
            let label = agent::friendly_tool_name(tool);
            format!("{label} (Bước {step}/{max_steps})…")
        }
        AgentPhase::UpdatingDocument { tool } => {
            let label = agent::friendly_tool_name(tool);
            format!("Đang cập nhật tài liệu ({label})…")
        }
        AgentPhase::VerifyingResult { .. } => "Đang xác minh kết quả…".to_string(),
        AgentPhase::Summarizing => "Đang tổng hợp kết quả…".to_string(),
        AgentPhase::Completed => "Hoàn thành".to_string(),
        AgentPhase::Incomplete(reason) => format!("Chưa hoàn tất: {reason}"),
        AgentPhase::Cancelled => "Đã dừng tác vụ".to_string(),
        AgentPhase::Failed(err) => format!("Thất bại: {err}"),
    }
}

fn quick_action_spec(action: AiAction, kind: Kind) -> (&'static str, &'static str) {
    match (action, kind) {
        (AiAction::Summarize, Kind::Workbook) => ("Phân tích bảng", "Thống kê, phát hiện lỗi"),
        (AiAction::KeyPoints, Kind::Workbook) => ("Tìm dòng trùng", "Quét cục bộ tốc độ cao"),
        (AiAction::Rewrite, Kind::Workbook) => ("Làm sạch dữ liệu", "Chuẩn hóa trực tiếp"),
        (AiAction::ExpandWithSources, Kind::Workbook) => ("Công thức tự động", "Áp dụng trực tiếp"),
        (AiAction::Summarize, Kind::Presentation) => ("Tóm tắt slide", "Đọc toàn bộ bài chiếu"),
        (AiAction::KeyPoints, Kind::Presentation) => ("Ghi chú slide", "Thêm Speaker Notes"),
        (AiAction::Rewrite, Kind::Presentation) => ("Sửa slide này", "Tối ưu nội dung trực tiếp"),
        (AiAction::ExpandWithSources, Kind::Presentation) => ("Tạo slide mới", "Thêm slide tóm tắt"),
        (AiAction::Summarize, _) => ("Tóm tắt", "Rút gọn ý chính nhanh"),
        (AiAction::KeyPoints, _) => ("Ý chính", "Liệt kê điểm cốt lõi"),
        (AiAction::Rewrite, _) => ("Viết lại", "Sửa thẳng vào Word"),
        (AiAction::ExpandWithSources, _) => ("Mở rộng", "Bổ sung lập luận sâu"),
        (AiAction::Ask, _) => ("Hỏi AI", "Trợ lý đa năng"),
    }
}

fn quick_action_card(
    action: AiAction,
    kind: Kind,
    accent_bg: Hsla,
    accent_fg: Hsla,
    busy: bool,
    cx: &mut Context<SlideEditor>,
) -> impl IntoElement {
    let tokens = GearTheme::current();
    let is_dark = matches!(tokens.scheme, crate::design_system::ColorScheme::Dark);
    let (label, subtitle) = quick_action_spec(action, kind);
    let card_bg: Hsla = gpui::rgba(if is_dark { 0x222B3D_A6 } else { 0xFFFFFF_8C }).into();
    let card_hover_bg: Hsla = gpui::rgba(if is_dark { 0x2F384B_DB } else { 0xFFFFFF_CF }).into();
    let card_rim: Hsla = gpui::rgba(if is_dark { GlassTheme::CARD_BORDER_DARK } else { 0xFFFFFF_9E }).into();
    let nested_glass = GearTheme::nested_glass_border_style();
    let title_fg: Hsla = if is_dark { tokens.text.primary } else { gpui::rgb(GlassTheme::TEXT_PRIMARY_LIGHT).into() };
    let sub_fg: Hsla = if is_dark { tokens.text.secondary } else { gpui::rgb(GlassTheme::TEXT_SECONDARY_LIGHT).into() };

    v_flex()
        .id(SharedString::from(format!("ai-quick-{action:?}")))
        .w_full()
        .p(px(12.))
        .gap(px(8.))
        .rounded(px(16.))
        .bg(card_bg)
        .border_style(nested_glass)
        .border_1()
        .border_color(card_rim)
        .shadow(GlassTheme::card_shadow(is_dark))
        .when(!busy, |d| {
            d.cursor_pointer()
                .hover(move |s| s.bg(card_hover_bg))
                .active(|s| s.opacity(0.86))
                .on_click(cx.listener(move |this, _, window, cx| this.ai_send(action, String::new(), window, cx)))
        })
        .when(busy, |d| d.opacity(0.5))
        .child(
            div()
                .size(px(30.))
                .rounded(px(10.))
                .bg(accent_bg)
                .border_1()
                .border_color(gpui::rgba(if is_dark { 0xFFFFFF_1A } else { 0xFFFFFF_B3 }))
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::new(Material(action.icon())).size(px(16.)).text_color(accent_fg)),
        )
        .child(
            v_flex()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(title_fg)
                        .child(SharedString::new_static(label)),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .line_height(px(14.))
                        .text_color(sub_fg)
                        .child(SharedString::new_static(subtitle)),
                ),
        )
}

/// Compact Liquid Glass action chip used below GearAI responses.
fn glass_action_chip(
    id: SharedString,
    icon_name: &'static str,
    label: &'static str,
    is_dark: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let fg: Hsla = if is_dark { gpui::rgba(0xE2E8F0_E6).into() } else { gpui::rgb(GlassTheme::TEXT_PRIMARY_LIGHT).into() };
    let chip_bg: Hsla = gpui::rgba(if is_dark { 0xFFFFFF_12 } else { 0xFFFFFF_99 }).into();
    let chip_hover: Hsla = gpui::rgba(if is_dark { 0xFFFFFF_22 } else { 0xFFFFFF_EB }).into();
    let chip_rim: Hsla = gpui::rgba(if is_dark { 0xFFFFFF_1F } else { 0xFFFFFF_D9 }).into();

    h_flex()
        .id(id)
        .h(px(24.))
        .px(px(8.))
        .gap(px(4.))
        .rounded_full()
        .bg(chip_bg)
        .border_1()
        .border_color(chip_rim)
        .shadow(vec![gpui::BoxShadow {
            color: gpui::rgba(if is_dark { 0x000000_24 } else { 0x142138_0A }).into(),
            offset: point(px(0.), px(1.)),
            blur_radius: px(3.),
            spread_radius: px(0.),
            inset: false,
        }])
        .items_center()
        .cursor_pointer()
        .hover(move |s| s.bg(chip_hover))
        .active(|s| s.opacity(0.85))
        .on_click(on_click)
        .child(Icon::new(Material(icon_name)).size(px(12.)).text_color(fg))
        .child(
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(fg)
                .whitespace_nowrap()
                .child(label),
        )
}

fn chat_body(ai: &AiPanel, kind: Kind, tier: &str, _plan: Option<&str>, _server_url: &str, cx: &mut Context<SlideEditor>) -> AnyElement {
    let tokens = GearTheme::current();
    let is_dark = matches!(tokens.scheme, crate::design_system::ColorScheme::Dark);
    let busy = ai.busy;
    let routed = GearAiRouter::global().route(kind);
    let welcome_title = routed.display_title();
    let welcome_subtitle = routed.subtitle_vi();

    let mut body = v_flex().w_full().min_w_0().gap(px(10.)).px(px(12.)).pt(px(8.)).pb(px(12.));

    // Tier 2: Compact 3-Tier macOS Segmented Control (Basic | VIP | ProMax) — or PDF Intelligence Control Strip!
    if kind == Kind::Pdf {
        let status_text = ai
            .pdf_index_status
            .clone()
            .unwrap_or_else(|| "Sẵn sàng phân tích tài liệu PDF".to_string());
        let active_scope = ai.pdf_scope;
        let scopes: [(&'static str, &'static str); 4] = [
            ("whole", "Toàn bộ PDF"),
            ("page", "Trang hiện tại"),
            ("selection", "Vùng chọn"),
            ("jurisdiction", "Địa bàn"),
        ];
        let mut scope_row = h_flex().w_full().flex_wrap().gap(px(4.));
        for (sc_id, sc_label) in scopes {
            let selected = active_scope == sc_id;
            scope_row = scope_row.child(
                div()
                    .id(SharedString::from(format!("pdf-ai-scope-{sc_id}")))
                    .px(px(7.))
                    .py(px(2.5))
                    .rounded_full()
                    .cursor_pointer()
                    .text_size(px(10.5))
                    .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .bg(if selected {
                        gpui::rgba(0xDC2626_24)
                    } else {
                        gpui::rgba(if is_dark { 0xFFFFFF_10 } else { 0xFFFFFF_99 })
                    })
                    .border_1()
                    .border_color(if selected {
                        gpui::rgba(0xDC2626_66)
                    } else {
                        gpui::rgba(if is_dark { 0xFFFFFF_1A } else { 0x142138_14 })
                    })
                    .text_color(if selected {
                        gpui::rgb(0xDC2626)
                    } else {
                        tokens.text.secondary.into()
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(ai) = this.ai.as_mut() {
                            ai.pdf_scope = sc_id;
                        }
                        cx.notify();
                    }))
                    .child(sc_label),
            );
        }

        let quick_pdf_btns: [(&'static str, &'static str, &'static str, &'static str); 4] = [
            ("summary", "notes", "Tóm tắt văn bản", "Tóm tắt văn bản PDF"),
            ("jurisdiction", "bookmark", "Riêng xã tôi", ""),
            ("tasks", "checklist", "Nhiệm vụ & hạn", ""),
            ("metrics", "table_chart", "Trích xuất số liệu", ""),
        ];
        let mut quick_row = h_flex().w_full().flex_wrap().gap(px(5.));
        for (q_mode, q_icon, q_label, q_prompt) in quick_pdf_btns {
            quick_row = quick_row.child(glass_action_chip(
                SharedString::from(format!("pdf-ai-quick-{q_mode}")),
                q_icon,
                q_label,
                is_dark,
                cx.listener(move |this, _, window, cx| {
                    this.ai_pdf_run_query(q_prompt.to_string(), q_mode, window, cx);
                }),
            ));
        }

        body = body.child(
            glass_card(&tokens)
                .gap(px(7.))
                .p(px(10.))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(px(6.))
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .gap(px(5.))
                                .items_center()
                                .child(Icon::new(Material("picture_as_pdf")).size(px(14.)).text_color(gpui::rgb(0xDC2626)))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(10.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(tokens.text.secondary)
                                        .truncate()
                                        .child(SharedString::from(status_text)),
                                ),
                        )
                        .child(
                            div()
                                .id("pdf-ai-clear-cache")
                                .px(px(6.))
                                .py(px(2.))
                                .rounded_full()
                                .cursor_pointer()
                                .bg(gpui::rgba(if is_dark { 0xFFFFFF_12 } else { 0x142138_0D }))
                                .text_size(px(9.5))
                                .text_color(tokens.text.secondary)
                                .hover(|s| s.opacity(0.8))
                                .on_click(cx.listener(|this, _, _, cx| this.ai_pdf_clear_cache(cx)))
                                .child("Xóa cache"),
                        ),
                )
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .text_size(px(10.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tokens.text.secondary)
                                .whitespace_nowrap()
                                .child("Địa bàn:"),
                        )
                        .child(div().flex_1().min_w_0().child(Input::new(&ai.pdf_commune_input).small())),
                )
                .child(scope_row)
                .child(quick_row),
        );
    } else if kind == Kind::Document {
        // Top of GearAI Writer chat is 100% clean conversation space (removed top chip bar & overflow drawer);
        // admin templates, NĐ30 actions, privacy & API controls live right at the bottom composer.
        if let Some(pending) = ai.writer_pending_replace.clone() {
            body = body.child(
                v_flex()
                    .w_full()
                    .gap(px(5.))
                    .p(px(9.))
                    .rounded(px(12.))
                    .bg(if is_dark { gpui::rgba(0xF59E0B_1A) } else { gpui::rgba(0xFEF3C7_CC) })
                    .border_1()
                    .border_color(gpui::rgba(0xF59E0B_66))
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text.primary)
                            .child(format!("Xem trước thay thế: {}", pending.label_vi)),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(tokens.text.secondary)
                            .child(pending.preview_summary),
                    )
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .child(
                                div()
                                    .id("writer-confirm-replace-tpl")
                                    .px(px(9.))
                                    .py(px(3.5))
                                    .rounded(px(7.))
                                    .cursor_pointer()
                                    .bg(gpui::rgb(0xD97706))
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(gpui::rgb(0xFFFFFF))
                                    .hover(|s| s.opacity(0.88))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.ai_writer_confirm_replace_template(window, cx);
                                    }))
                                    .child("Áp dụng vào Word"),
                            )
                            .child(
                                div()
                                    .id("writer-cancel-replace-tpl")
                                    .px(px(9.))
                                    .py(px(3.5))
                                    .rounded(px(7.))
                                    .cursor_pointer()
                                    .bg(tokens.surfaces.pill_bg)
                                    .text_size(px(10.5))
                                    .text_color(tokens.text.secondary)
                                    .hover(|s| s.opacity(0.84))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(ai) = this.ai.as_mut() {
                                            ai.writer_pending_replace = None;
                                        }
                                        cx.notify();
                                    }))
                                    .child("Hủy"),
                            ),
                    ),
            );
        }
    } else if kind == Kind::Workbook {
        if let Some(preview) = ai.pending_sheet_preview.clone()
            && preview.workbook_id == ai.active_document_id
        {
            let summary_vi = preview.summary_vi.clone();
            let expected_plan_id = preview.plan_id.clone();
            body = body.child(
                v_flex()
                    .w_full()
                    .gap(px(6.))
                    .p(px(10.))
                    .rounded(px(14.))
                    .bg(gpui::rgba(if is_dark { 0x16A34A_22 } else { 0xDCFCE7_D9 }))
                    .border_1()
                    .border_color(gpui::rgba(if is_dark { 0x4ADE80_55 } else { 0x16A34A_55 }))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text.primary)
                            .child("Xác nhận thực thi cục bộ (GearEngine · 0 token)"),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(tokens.text.secondary)
                            .child(SharedString::from(summary_vi)),
                    )
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .child(
                                div()
                                    .id("sheet-confirm-native-preview")
                                    .px(px(10.))
                                    .py(px(4.))
                                    .rounded(px(8.))
                                    .cursor_pointer()
                                    .bg(gpui::rgb(0x16A34A))
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(gpui::white())
                                    .hover(|s| s.opacity(0.9))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        // Atomic take guards against double-submit.
                                        let Some(pending) = this
                                            .ai
                                            .as_mut()
                                            .and_then(|a| a.pending_sheet_preview.take())
                                        else {
                                            return;
                                        };
                                        if pending.plan_id != expected_plan_id {
                                            return;
                                        }
                                        let sheet_opt = (!pending.sheet_id.is_empty())
                                            .then_some(pending.sheet_id.as_str());
                                        let outcome = this.ai_execute_native_sheet_command(
                                            &pending.command,
                                            Some(pending.workbook_id.as_str()),
                                            sheet_opt,
                                            Some(pending.revision.as_str()),
                                            pending.dedupe_plan.as_ref(),
                                            window,
                                            cx,
                                        );
                                        if let Some(a) = this.ai.as_mut() {
                                            let (text, can_undo, badge) = match outcome {
                                                Ok(res) => (res.summary_vi, res.modified, res.badge_vi),
                                                Err(err) => (err, false, "GearEngine · 0 token"),
                                            };
                                            a.messages.push(AiMessage {
                                                from_user: false,
                                                text,
                                                revealed_chars: usize::MAX,
                                                revealing: false,
                                                note: None,
                                                error: false,
                                                streaming: false,
                                                pending_command: None,
                                                edit_preview: None,
                                                executed_actions: Vec::new(),
                                                citations: Vec::new(),
                                                warnings: Vec::new(),
                                                can_undo_turn: can_undo,
                                                undone: false,
                                                process_expanded: false,
                                                citations_expanded: false,
                                                total_duration_ms: 0,
                                                has_autofixable_legal: false,
                                                status_badge: Some(badge.into()),
                                                pdf_citations: Vec::new(),
                                                pdf_export_tsv: None,
                                            });
                                        }
                                        this.ai_scroll_to_bottom(cx);
                                        cx.notify();
                                    }))
                                    .child("Xác nhận thực thi"),
                            )
                            .child(
                                div()
                                    .id("sheet-cancel-native-preview")
                                    .px(px(10.))
                                    .py(px(4.))
                                    .rounded(px(8.))
                                    .cursor_pointer()
                                    .bg(tokens.surfaces.pill_bg)
                                    .text_size(px(11.))
                                    .text_color(tokens.text.secondary)
                                    .hover(|s| s.opacity(0.85))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(a) = this.ai.as_mut() {
                                            a.pending_sheet_preview = None;
                                        }
                                        cx.notify();
                                    }))
                                    .child("Hủy"),
                            ),
                    ),
            );
        }
    } else {
        // Unified clean conversation space across PowerPoint too.
    }

    if ai.messages.is_empty() {
        // Dimensional Apple Optical Liquid Glass Empty State (2x2 glass grid) across ALL 4 apps.
        let (empty_headline, empty_sub, suggestions): (
            &'static str,
            &'static str,
            [(&'static str, &'static str, &'static str, &'static str, &'static str); 4],
        ) = match kind {
            Kind::Document => (
                "Bạn cần soạn hay sửa gì?",
                "Hỗ trợ văn bản hành chính NĐ30, biên tập tin và rà soát pháp lý",
                [
                    ("sug-doc-proposal", "description", "Soạn tờ trình", "Mẫu NĐ30 chuẩn thể thức", "Soạn tờ trình về tổ chức lấy ý kiến Nhân dân đối với phương án xây dựng công trình tại xã Giao Thủy."),
                    ("sug-doc-dispatch", "description", "Soạn công văn", "Góp ý, đề nghị, trao đổi", "Soạn công văn góp ý dự thảo kế hoạch phát triển kinh tế - xã hội năm 2026."),
                    ("sug-doc-nd30", "auto_fix_high", "Chuẩn hóa NĐ30", "Giữ nguyên nội dung gốc", "Chuẩn hóa thể thức Nghị định 30/2020/NĐ-CP cho văn bản đang mở, giữ nguyên toàn bộ nội dung."),
                    ("sug-doc-review", "checklist", "Rà soát pháp lý", "Kiểm tra hiệu lực căn cứ", "Rà soát căn cứ pháp lý, hiệu lực văn bản và thể thức cho tài liệu đang mở."),
                ],
            ),
            Kind::Workbook => (
                "Xử lý gì trong bảng tính?",
                "Phân tích số liệu, kiểm tra công thức và tổng hợp nhanh",
                [
                    ("sug-xls-analyze", "analytics", "Phân tích dữ liệu", "Tóm tắt chỉ tiêu chính", "Phân tích bảng tính đang mở, tóm tắt các chỉ tiêu chính và điểm bất thường nếu có."),
                    ("sug-xls-dedup", "checklist", "Tìm dòng trùng", "Quét nhanh toàn bộ sheet", "Kiểm tra và liệt kê các dòng dữ liệu trùng lặp trong sheet đang mở."),
                    ("sug-xls-formula", "auto_fix_high", "Sửa lỗi công thức", "Phát hiện ô lỗi tự động", "Rà soát toàn bộ công thức trong bảng tính đang mở và phát hiện các ô lỗi."),
                    ("sug-xls-summary", "description", "Tổng hợp báo cáo", "Nhóm số liệu trực quan", "Tổng hợp số liệu theo nhóm và đề xuất bảng tóm tắt cho sheet đang mở."),
                ],
            ),
            Kind::Presentation => (
                "Hỗ trợ bài thuyết trình?",
                "Lập dàn ý, rút gọn nội dung và chuẩn hóa bố cục slide",
                [
                    ("sug-ppt-outline", "description", "Tạo dàn ý slide", "Cấu trúc mạch lạc, rõ ý", "Lập dàn ý chi tiết các slide mạch lạc, chuyên nghiệp cho bài thuyết trình này."),
                    ("sug-ppt-improve", "auto_fix_high", "Cải thiện slide", "Súc tích, dễ trình bày", "Viết lại nội dung slide đang mở cho súc tích, rõ ý và dễ trình bày hơn."),
                    ("sug-ppt-layout", "tune", "Chuẩn hóa bố cục", "Cân đối chữ và hình ảnh", "Rà soát bố cục, mật độ chữ và đề xuất cách trình bày trực quan hơn cho các slide."),
                    ("sug-ppt-summary", "checklist", "Tóm tắt bài chiếu", "Các luận điểm trọng tâm", "Tóm tắt các luận điểm chính của toàn bộ bài thuyết trình đang mở."),
                ],
            ),
            Kind::Pdf => (
                "Đọc hiểu & trích xuất PDF",
                "Tra cứu theo địa bàn, bảng biểu và nhiệm vụ kèm số trang",
                [
                    ("sug-pdf-summary", "description", "Tóm tắt PDF", "Kèm trích dẫn trang gốc", "Tóm tắt đầy đủ các nội dung chính, số liệu và kết luận của tài liệu PDF đang mở kèm số trang."),
                    ("sug-pdf-region", "analytics", "Theo địa bàn", "Lọc nội dung riêng xã", "Tìm và tổng hợp toàn bộ nội dung, nhiệm vụ, số liệu liên quan đến địa bàn đang chọn kèm trích dẫn trang."),
                    ("sug-pdf-table", "checklist", "Trích xuất bảng", "Số liệu, kinh phí, chỉ tiêu", "Trích xuất các bảng số liệu, kinh phí và chỉ tiêu quan trọng trong tài liệu PDF này."),
                    ("sug-pdf-tasks", "auto_fix_high", "Nhiệm vụ & hạn", "Đơn vị chủ trì, mốc thời gian", "Liệt kê các nhiệm vụ được giao, đơn vị thực hiện và mốc thời hạn trong văn bản PDF này."),
                ],
            ),
        };

        let tile_bg: Hsla = gpui::rgba(if is_dark { 0xFFFFFF_0F } else { 0xFFFFFF_B3 }).into();
        let tile_hover: Hsla = gpui::rgba(if is_dark { 0xFFFFFF_1C } else { 0xFFFFFF_EB }).into();
        let tile_rim: Hsla = gpui::rgba(if is_dark { 0xFFFFFF_22 } else { 0xFFFFFF_F2 }).into();
        let app_accent_fg: Hsla = gpui::rgb(match (kind, is_dark) {
            (Kind::Document, false) => 0x2563EB,
            (Kind::Document, true) => 0x60A5FA,
            (Kind::Workbook, false) => 0x16A34A,
            (Kind::Workbook, true) => 0x4ADE80,
            (Kind::Presentation, false) => 0xEA580C,
            (Kind::Presentation, true) => 0xFB923C,
            (Kind::Pdf, false) => 0xDC2626,
            (Kind::Pdf, true) => 0xF87171,
        })
        .into();
        let icon_pill_bg: Hsla = gpui::rgba(match (kind, is_dark) {
            (Kind::Document, false) => 0x2563EB_16,
            (Kind::Document, true) => 0x3B82F6_24,
            (Kind::Workbook, false) => 0x16A34A_16,
            (Kind::Workbook, true) => 0x22C55E_24,
            (Kind::Presentation, false) => 0xEA580C_16,
            (Kind::Presentation, true) => 0xF97316_24,
            (Kind::Pdf, false) => 0xDC2626_16,
            (Kind::Pdf, true) => 0xEF4444_24,
        })
        .into();
        let icon_fg: Hsla = app_accent_fg;
        let title_fg: Hsla = if is_dark { tokens.text.primary } else { gpui::rgb(0x111827).into() };
        let sub_fg: Hsla = tokens.text.secondary;

        let make_tile = |(cid, icon_name, clabel, csub, cprompt): (&'static str, &'static str, &'static str, &'static str, &'static str),
                         cx: &mut Context<SlideEditor>| {
            v_flex()
                .id(SharedString::new_static(cid))
                .flex_1()
                .min_w_0()
                .p(px(11.))
                .gap(px(8.))
                .rounded(px(15.))
                .bg(tile_bg)
                .border_1()
                .border_color(tile_rim)
                .shadow(GlassTheme::card_shadow(is_dark))
                .when(!busy, |d| {
                    d.cursor_pointer()
                        .hover(move |s| s.bg(tile_hover))
                        .active(|s| s.opacity(0.86))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if cid == "sug-doc-review" {
                                this.ai_run_local_legal_review(window, cx);
                            } else {
                                this.ai_send(AiAction::Ask, cprompt.to_string(), window, cx);
                            }
                        }))
                })
                .child(
                    div()
                        .size(px(28.))
                        .rounded(px(9.))
                        .bg(icon_pill_bg)
                        .border_1()
                        .border_color(tile_rim)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Icon::new(Material(icon_name)).size(px(15.)).text_color(icon_fg)),
                )
                .child(
                    v_flex()
                        .w_full()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(title_fg)
                                .truncate()
                                .child(SharedString::new_static(clabel)),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(sub_fg)
                                .truncate()
                                .child(SharedString::new_static(csub)),
                        ),
                )
        };

        let row_top = h_flex()
            .w_full()
            .gap(px(8.))
            .child(make_tile(suggestions[0], cx))
            .child(make_tile(suggestions[1], cx));
        let row_bot = h_flex()
            .w_full()
            .gap(px(8.))
            .child(make_tile(suggestions[2], cx))
            .child(make_tile(suggestions[3], cx));

        let orb_bg: Hsla = gpui::rgba(if is_dark { 0xFFFFFF_16 } else { 0xFFFFFF_D9 }).into();
        body = body.child(
            v_flex()
                .w_full()
                .items_center()
                .pt(px(24.))
                .pb(px(12.))
                .px(px(2.))
                .gap(px(14.))
                .child(
                    v_flex()
                        .w_full()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .size(px(42.))
                                .rounded(px(14.))
                                .bg(orb_bg)
                                .border_1()
                                .border_color(tile_rim)
                                .shadow(GlassTheme::card_shadow(is_dark))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(Icon::new(Material("auto_awesome")).size(px(20.)).text_color(app_accent_fg)),
                        )
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(title_fg)
                                .text_center()
                                .child(SharedString::new_static(empty_headline)),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(sub_fg)
                                .text_center()
                                .px(px(8.))
                                .child(SharedString::new_static(empty_sub)),
                        ),
                )
                .child(v_flex().w_full().gap(px(8.)).child(row_top).child(row_bot)),
        );
    }

    let app_bubble_bg: Hsla = gpui::rgba(match (kind, is_dark) {
        (Kind::Document, false) => 0x2563EB_E8,
        (Kind::Document, true) => 0x2563EB_CC,
        (Kind::Workbook, false) => 0x16A34A_E8,
        (Kind::Workbook, true) => 0x16A34A_CC,
        (Kind::Presentation, false) => 0xEA580C_E8,
        (Kind::Presentation, true) => 0xEA580C_CC,
        (Kind::Pdf, false) => 0xDC2626_E8,
        (Kind::Pdf, true) => 0xDC2626_CC,
    })
    .into();
    let app_bubble_shadow: Hsla = gpui::rgba(match (kind, is_dark) {
        (Kind::Document, _) => 0x2563EB_2B,
        (Kind::Workbook, _) => 0x16A34A_2B,
        (Kind::Presentation, _) => 0xEA580C_2B,
        (Kind::Pdf, _) => 0xDC2626_2B,
    })
    .into();
    let app_dot_color: Hsla = gpui::rgb(match (kind, is_dark) {
        (Kind::Document, false) => 0x2563EB,
        (Kind::Document, true) => 0x60A5FA,
        (Kind::Workbook, false) => 0x16A34A,
        (Kind::Workbook, true) => 0x4ADE80,
        (Kind::Presentation, false) => 0xEA580C,
        (Kind::Presentation, true) => 0xFB923C,
        (Kind::Pdf, false) => 0xDC2626,
        (Kind::Pdf, true) => 0xF87171,
    })
    .into();

    for (index, message) in ai.messages.iter().enumerate() {
        let reduce_motion = GearTheme::effective_reduce_motion(cx.reduce_motion());
        let anim_key = SharedString::from(format!("ai-msg-enter-{}-{index}", ai.active_document_id));
        if message.from_user {
            let user_row = v_flex()
                .id(SharedString::from(format!("ai-user-msg-{index}")))
                .w_full()
                .items_end()
                .pt(px(2.))
                .gap(px(4.))
                .child(
                    div()
                        .max_w(relative(0.84))
                        .px(px(14.))
                        .py(px(9.5))
                        .rounded_tl(px(18.))
                        .rounded_tr(px(18.))
                        .rounded_bl(px(18.))
                        .rounded_br(px(5.))
                        .bg(app_bubble_bg)
                        .border_1()
                        .border_color(gpui::rgba(0xFFFFFF_3D))
                        .shadow(vec![gpui::BoxShadow {
                            color: app_bubble_shadow,
                            offset: point(px(0.), px(4.)),
                            blur_radius: px(12.),
                            spread_radius: px(0.),
                            inset: false,
                        }])
                        .text_color(gpui::white())
                        .text_size(px(13.5))
                        .line_height(px(19.5))
                        .child(SharedString::from(message.text.clone())),
                );
            if reduce_motion {
                body = body.child(user_row);
            } else {
                body = body.child(user_row.with_animation(
                    anim_key,
                    Animation::new(std::time::Duration::from_millis(160)).with_easing(|t| 1.0 - (1.0 - t).powi(3)),
                    |el, t| el.opacity(t).mt(px((1.0 - t) * 8.0)),
                ));
            }
            continue;
        }

        let clean_visible = strip_internal_blocks_for_display(&message.text);
        let is_thinking = clean_visible.is_empty() && message.streaming;
        let display_text = if is_thinking {
            String::new()
        } else {
            clean_visible
        };

        // Sleek Apple Optical Liquid Glass AI Response Bubble (left-aligned, crystal neutral rim)
        let ai_bubble_bg: Hsla = gpui::rgba(if is_dark { 0xFFFFFF_10 } else { 0xFFFFFF_CC }).into();
        let ai_bubble_rim: Hsla = gpui::rgba(if is_dark { 0xFFFFFF_22 } else { 0xFFFFFF_F2 }).into();
        let ai_bubble_shadow = GlassTheme::card_shadow(is_dark);
        let mut reply_card = v_flex()
            .id(SharedString::from(format!("ai-reply-msg-{index}")))
            .max_w(relative(0.92))
            .when(is_thinking, |d| d.w_auto().px(px(14.)).py(px(10.)).rounded_full())
            .when(!is_thinking, |d| {
                d.w_full()
                    .px(px(14.))
                    .py(px(11.))
                    .gap(px(8.))
                    .rounded_tl(px(5.))
                    .rounded_tr(px(18.))
                    .rounded_bl(px(18.))
                    .rounded_br(px(18.))
            })
            .min_w_0()
            .shadow(ai_bubble_shadow)
            .when(message.error, |d| {
                d.bg(hsla(0.0, 0.85, 0.55, 0.10))
                    .border_1()
                    .border_color(hsla(0.0, 0.75, 0.50, 0.35))
            })
            .when(!message.error, |d| {
                d.bg(ai_bubble_bg)
                    .border_1()
                    .border_color(ai_bubble_rim)
            });

        let is_active_reply = message.streaming && index + 1 == ai.messages.len();
        let has_process_panel = is_active_reply
            || is_thinking
            || !message.executed_actions.is_empty()
            || !message.warnings.is_empty()
            || (!message.streaming && message.total_duration_ms > 0);

        if is_thinking {
            // Compact Apple iMessage-style 3-dot pill across ALL 4 apps with subtle, calm micro-bounce (`1.8px`).
            let make_dot = |dot_i: usize, phase: f32| -> AnyElement {
                let base = div().size(px(5.5)).rounded_full().bg(app_dot_color);
                if reduce_motion {
                    base.opacity(0.42 + 0.28 * dot_i as f32).into_any_element()
                } else {
                    base.with_animation(
                        SharedString::from(format!("ai-wave-dot-{index}-{dot_i}")),
                        Animation::new(std::time::Duration::from_millis(1050)).repeat(),
                        move |el, t| {
                            let angle = (t + phase) * std::f32::consts::TAU;
                            let wave = ((angle.sin() + 1.0) * 0.5).powi(2);
                            el.opacity(0.32 + 0.68 * wave)
                                .mb(px(wave * 1.8))
                                .mt(px((1.0 - wave) * 1.8))
                        },
                    )
                    .into_any_element()
                }
            };
            reply_card = reply_card.child(
                h_flex()
                    .h(px(14.))
                    .items_center()
                    .gap(px(4.5))
                    .child(make_dot(0, 0.0))
                    .child(make_dot(1, 0.22))
                    .child(make_dot(2, 0.44)),
            );
        } else if kind == Kind::Document {
            if is_active_reply {
                let make_dot = |dot_i: usize, phase: f32| -> AnyElement {
                    let base = div().size(px(5.)).rounded_full().bg(app_dot_color);
                    if reduce_motion {
                        base.opacity(0.42 + 0.28 * dot_i as f32).into_any_element()
                    } else {
                        base.with_animation(
                            SharedString::from(format!("ai-wave-dot-stream-{index}-{dot_i}")),
                            Animation::new(std::time::Duration::from_millis(1050)).repeat(),
                            move |el, t| {
                                let angle = (t + phase) * std::f32::consts::TAU;
                                let wave = ((angle.sin() + 1.0) * 0.5).powi(2);
                                el.opacity(0.32 + 0.68 * wave)
                                    .mb(px(wave * 1.6))
                                    .mt(px((1.0 - wave) * 1.6))
                            },
                        )
                        .into_any_element()
                    }
                };
                reply_card = reply_card.child(
                    h_flex()
                        .h(px(12.))
                        .items_center()
                        .gap(px(4.))
                        .child(make_dot(0, 0.0))
                        .child(make_dot(1, 0.22))
                        .child(make_dot(2, 0.44)),
                );
            } else if !message.warnings.is_empty() {
                // Only show a compact, single-line collapsible toggle if there are actual warnings/missing slots
                let expanded = message.process_expanded;
                let warn_count = message.warnings.len();
                let mut warn_box = v_flex()
                    .w_full()
                    .rounded(px(10.))
                    .bg(gpui::rgba(if is_dark { 0xF59E0B_14 } else { 0xFEF3C7_88 }))
                    .border_1()
                    .border_color(gpui::rgba(0xF59E0B_38))
                    .child(
                        h_flex()
                            .id(SharedString::from(format!("ai-proc-toggle-{index}")))
                            .w_full()
                            .px(px(9.))
                            .py(px(5.))
                            .gap(px(5.))
                            .items_center()
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(ai) = this.ai.as_mut()
                                    && let Some(msg) = ai.messages.get_mut(index)
                                {
                                    msg.process_expanded = !msg.process_expanded;
                                }
                                cx.notify();
                            }))
                            .child(Icon::new(Material("warning")).size(px(12.)).text_color(gpui::rgb(0xD97706)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(gpui::rgb(0xB45309))
                                    .child(SharedString::from(format!("Lưu ý cần xem ({warn_count})"))),
                            )
                            .child(
                                Icon::new(Material(if expanded { "expand_more" } else { "chevron_right" }))
                                    .size(px(14.))
                                    .text_color(gpui::rgb(0xB45309)),
                            ),
                    );
                if expanded {
                    let mut list = v_flex().w_full().px(px(9.)).pb(px(7.)).gap(px(4.));
                    for warn in &message.warnings {
                        list = list.child(
                            div()
                                .text_size(px(10.5))
                                .line_height(px(14.5))
                                .text_color(gpui::rgb(0xB45309))
                                .child(SharedString::from(format!("• {warn}"))),
                        );
                    }
                    warn_box = warn_box.child(list);
                }
                reply_card = reply_card.child(warn_box);
            }
        } else if has_process_panel {
            let expanded = message.process_expanded;
            let chevron_icon = if expanded { "expand_more" } else { "chevron_right" };
            let header_label = if is_active_reply {
                if let Some(summary) = ai.live_reasoning_summary.as_deref() {
                    summary.to_string()
                } else if let Some(phase) = ai.agent_phase.as_ref() {
                    agent_phase_label(phase)
                } else {
                    "Đang phân tích yêu cầu…".to_string()
                }
            } else if is_thinking {
                "Đang phân tích yêu cầu…".to_string()
            } else {
                let dur = format_elapsed_vi(message.total_duration_ms);
                let n = message.executed_actions.len();
                if n > 0 {
                    format!("Đã xử lý trong {dur} · {n} thao tác")
                } else {
                    format!("Đã xử lý trong {dur}")
                }
            };

            let badge_str = message.status_badge.as_deref().unwrap_or("");
            let (dot_icon, dot_color) = if is_active_reply || is_thinking {
                ("auto_awesome", gpui::rgb(GlassTheme::ACCENT))
            } else if message.error
                || badge_str == "Thất bại"
                || badge_str == "Lỗi"
                || message.executed_actions.iter().any(|a| !a.succeeded)
            {
                ("error", gpui::rgb(0xdc2626))
            } else if badge_str == "Chưa hoàn tất"
                || badge_str == "Có cảnh báo"
                || !message.warnings.is_empty()
            {
                ("warning", gpui::rgb(0xd97706))
            } else {
                ("check_circle", gpui::rgb(0x16a34a))
            };

            let mut proc_box = v_flex()
                .w_full()
                .rounded(px(12.))
                .bg(gpui::rgba(if is_dark { 0xFFFFFF_0A } else { 0x142138_06 }))
                .border_1()
                .border_color(gpui::rgba(if is_dark { 0xFFFFFF_16 } else { 0x142138_10 }))
                .child(
                    h_flex()
                        .id(SharedString::from(format!("ai-proc-toggle-{index}")))
                        .w_full()
                        .px(px(9.))
                        .py(px(6.))
                        .gap(px(6.))
                        .items_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(gpui::rgba(if is_dark { 0xFFFFFF_0D } else { 0x142138_08 })))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(ai) = this.ai.as_mut()
                                && let Some(msg) = ai.messages.get_mut(index)
                            {
                                msg.process_expanded = !msg.process_expanded;
                            }
                            cx.notify();
                        }))
                        .child(Icon::new(Material(dot_icon)).size(px(13.)).text_color(dot_color))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(11.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(if is_dark { tokens.text.secondary } else { gpui::rgb(GlassTheme::TEXT_SECONDARY_LIGHT).into() })
                                .truncate()
                                .child(SharedString::from(header_label)),
                        )
                        .when_some(message.status_badge.clone().filter(|_| !is_active_reply), |d, badge| {
                            d.child(
                                div()
                                    .px(px(6.))
                                    .py(px(1.))
                                    .rounded_full()
                                    .bg(gpui::rgba(if is_dark { 0xFFFFFF_14 } else { 0x142138_0D }))
                                    .text_size(px(9.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tokens.text.secondary)
                                    .child(SharedString::from(badge)),
                            )
                        })
                        .child(Icon::new(Material(chevron_icon)).size(px(14.)).text_color(tokens.text.tertiary)),
                );

            if expanded {
                let debug_on = ai.debug_mode;
                let mut details = v_flex()
                    .w_full()
                    .px(px(9.))
                    .pb(px(8.))
                    .pt(px(4.))
                    .gap(px(5.))
                    .border_t_1()
                    .border_color(gpui::rgba(if is_dark { 0xFFFFFF_12 } else { 0x142138_0D }));

                if message.executed_actions.is_empty() {
                    details = details.child(
                        div()
                            .text_size(px(11.))
                            .text_color(tokens.text.tertiary)
                            .child(if is_active_reply {
                                "Đang phân tích ngữ cảnh tài liệu và chuẩn bị bước thực thi…"
                            } else {
                                "Trả lời trực tiếp không cần thay đổi cấu trúc tài liệu."
                            }),
                    );
                } else {
                    for act in &message.executed_actions {
                        let (icon_name, icon_color) = if act.succeeded {
                            ("check_circle", gpui::rgb(0x16a34a))
                        } else {
                            ("error", gpui::rgb(0xdc2626))
                        };
                        let title_line = if debug_on {
                            format!("{} [{}]", act.friendly_name, act.tool)
                        } else {
                            act.friendly_name.clone()
                        };
                        let meta_line = match &act.scope {
                            Some(sc) => format!("{} · Phạm vi: {sc} · {}", act.summary, format_elapsed_vi(act.duration_ms)),
                            None => format!("{} · {}", act.summary, format_elapsed_vi(act.duration_ms)),
                        };
                        details = details.child(
                            h_flex()
                                .w_full()
                                .items_start()
                                .gap(px(6.))
                                .child(Icon::new(Material(icon_name)).size(px(12.)).text_color(icon_color))
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(px(1.))
                                        .child(
                                            div()
                                                .text_size(px(11.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(if is_dark { tokens.text.primary } else { gpui::rgb(GlassTheme::TEXT_PRIMARY_LIGHT).into() })
                                                .child(SharedString::from(title_line)),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(10.5))
                                                .line_height(px(14.))
                                                .text_color(tokens.text.secondary)
                                                .child(SharedString::from(meta_line)),
                                        ),
                                ),
                        );
                    }
                }

                for warn in &message.warnings {
                    details = details.child(
                        h_flex()
                            .w_full()
                            .items_start()
                            .gap(px(6.))
                            .child(Icon::new(Material("warning")).size(px(12.)).text_color(gpui::rgb(0xd97706)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(10.5))
                                    .line_height(px(14.))
                                    .text_color(gpui::rgb(0xb45309))
                                    .child(SharedString::from(warn.clone())),
                            ),
                    );
                }

                // Subtle Developer Debug toggle (default OFF — only reveals internal tool IDs when user opts in).
                details = details.child(
                    h_flex()
                        .w_full()
                        .justify_end()
                        .pt(px(2.))
                        .child(
                            div()
                                .id(SharedString::from(format!("ai-debug-toggle-{index}")))
                                .px(px(6.))
                                .py(px(2.))
                                .rounded(px(6.))
                                .cursor_pointer()
                                .text_size(px(9.5))
                                .text_color(tokens.text.tertiary)
                                .hover(move |s| s.bg(gpui::rgba(0x64748B_1F)))
                                .on_click(cx.listener(|this, _, _, cx| this.ai_toggle_debug_mode(cx)))
                                .child(if debug_on { "Ẩn mã kỹ thuật" } else { "Chế độ kỹ thuật" }),
                        ),
                );
                proc_box = proc_box.child(details);
            }
            reply_card = reply_card.child(proc_box);
        }

        if !display_text.is_empty() {
            reply_card = reply_card.child(render_markdown(&display_text, message.error, &tokens));
        }

        // Expandable Legal Citations Section (`upgrade.md` §20 — strictly separated from official document body).
        if !message.citations.is_empty() {
            let cit_expanded = message.citations_expanded;
            let cit_count = message.citations.len();
            let mut cit_box = v_flex()
                .w_full()
                .rounded(px(12.))
                .bg(gpui::rgba(if is_dark { 0x0D9488_16 } else { 0x0D9488_0D }))
                .border_1()
                .border_color(gpui::rgba(if is_dark { 0x0D9488_38 } else { 0x0D9488_28 }))
                .child(
                    h_flex()
                        .id(SharedString::from(format!("ai-cit-toggle-{index}")))
                        .w_full()
                        .px(px(9.))
                        .py(px(6.))
                        .gap(px(6.))
                        .items_center()
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(ai) = this.ai.as_mut()
                                && let Some(msg) = ai.messages.get_mut(index)
                            {
                                msg.citations_expanded = !msg.citations_expanded;
                            }
                            cx.notify();
                        }))
                        .child(Icon::new(Material("menu_book")).size(px(13.)).text_color(gpui::rgb(0x0D9488)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(11.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(gpui::rgb(0x0F766E))
                                .child(SharedString::from(format!("Nguồn pháp lý & Căn cứ ({cit_count})"))),
                        )
                        .child(
                            Icon::new(Material(if cit_expanded { "expand_more" } else { "chevron_right" }))
                                .size(px(14.))
                                .text_color(gpui::rgb(0x0F766E)),
                        ),
                );

            if cit_expanded {
                let mut cit_list = v_flex()
                    .w_full()
                    .px(px(9.))
                    .pb(px(8.))
                    .pt(px(4.))
                    .gap(px(6.))
                    .border_t_1()
                    .border_color(gpui::rgba(0x0D9488_22));
                for (c_idx, cit) in message.citations.iter().enumerate() {
                    let (badge_bg, badge_fg) = match cit.status_code.as_str() {
                        "con_hieu_luc" => (gpui::rgba(0x16A34A_22), gpui::rgb(0x15803D)),
                        "het_hieu_luc" => (gpui::rgba(0xDC2626_22), gpui::rgb(0xB91C1C)),
                        "sua_doi_bo_sung" => (gpui::rgba(0xD97706_22), gpui::rgb(0xB45309)),
                        _ => (gpui::rgba(0x64748B_22), gpui::rgb(0x475569)),
                    };
                    let mut card = v_flex()
                        .w_full()
                        .p(px(8.))
                        .gap(px(3.))
                        .rounded(px(9.))
                        .bg(gpui::rgba(if is_dark { 0x1B2232_C0 } else { 0xFFFFFF_CC }))
                        .border_1()
                        .border_color(gpui::rgba(if is_dark { 0xFFFFFF_14 } else { 0x142138_10 }))
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .justify_between()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if is_dark { tokens.text.primary } else { gpui::rgb(GlassTheme::TEXT_PRIMARY_LIGHT).into() })
                                        .child(SharedString::from(cit.so_ky_hieu.clone())),
                                )
                                .child(
                                    div()
                                        .px(px(6.))
                                        .py(px(1.5))
                                        .rounded_full()
                                        .bg(badge_bg)
                                        .text_size(px(9.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(badge_fg)
                                        .child(SharedString::from(cit.status_label.clone())),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .line_height(px(15.))
                                .text_color(if is_dark { tokens.text.primary } else { gpui::rgb(GlassTheme::TEXT_PRIMARY_LIGHT).into() })
                                .child(SharedString::from(cit.ten_van_ban.clone())),
                        )
                        .child(
                            div()
                                .text_size(px(10.))
                                .text_color(tokens.text.secondary)
                                .child(SharedString::from(format!(
                                    "{} · Hiệu lực: {} · Nguồn: {}",
                                    if cit.co_quan_ban_hanh.is_empty() { "Văn bản pháp luật" } else { &cit.co_quan_ban_hanh },
                                    cit.ngay_hieu_luc,
                                    cit.nguon_chinh_thuc
                                ))),
                        );
                    if let Some(ref w) = cit.warning {
                        card = card.child(
                            div()
                                .text_size(px(10.))
                                .line_height(px(14.))
                                .text_color(gpui::rgb(0xB45309))
                                .child(SharedString::from(w.clone())),
                        );
                    }
                    card = card.child(
                        h_flex()
                            .w_full()
                            .pt(px(2.))
                            .justify_end()
                            .child(
                                div()
                                    .id(SharedString::from(format!("ai-copy-cit-{index}-{c_idx}")))
                                    .px(px(7.))
                                    .py(px(2.))
                                    .rounded_full()
                                    .bg(gpui::rgba(0x0D9488_1A))
                                    .cursor_pointer()
                                    .text_size(px(10.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(gpui::rgb(0x0F766E))
                                    .hover(|s| s.opacity(0.82))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.ai_copy_citation(index, c_idx, cx);
                                    }))
                                    .child("Sao chép căn cứ"),
                            ),
                    );
                    cit_list = cit_list.child(card);
                }
                cit_box = cit_box.child(cit_list);
            }
            reply_card = reply_card.child(cit_box);
        }

        if !message.error && !message.streaming && !message.revealing && (!message.text.is_empty() || !message.executed_actions.is_empty()) {
            let mut footer_block = v_flex()
                .w_full()
                .pt(px(8.))
                .gap(px(6.))
                .border_t_1()
                .border_color(gpui::rgba(if is_dark { 0xFFFFFF_14 } else { 0x142138_12 }));
            if let Some(note) = message.note.clone() {
                footer_block = footer_block.child(
                    h_flex()
                        .gap(px(5.))
                        .items_center()
                        .child(Icon::new(Material("check_circle")).size(px(13.)).text_color(gpui::rgb(0x16a34a)))
                        .child(
                            div()
                                .text_size(px(11.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(gpui::rgb(0x15803d))
                                .child(SharedString::from(note)),
                        ),
                );
            }
            let mut actions_row = h_flex().w_full().flex_wrap().items_center().gap(px(5.));
            if message.has_autofixable_legal && kind == Kind::Document {
                actions_row = actions_row.child(glass_action_chip(
                    SharedString::from(format!("ai-legal-autofix-{index}")),
                    "auto_fix_high",
                    "Sửa thể thức an toàn",
                    is_dark,
                    cx.listener(move |this, _, window, cx| this.ai_run_local_legal_autofix(index, window, cx)),
                ));
            }
            if message.can_undo_turn && !message.undone {
                actions_row = actions_row.child(glass_action_chip(
                    SharedString::from(format!("ai-undo-turn-{index}")),
                    "undo",
                    "Hoàn tác",
                    is_dark,
                    cx.listener(move |this, _, window, cx| this.ai_undo_turn(index, window, cx)),
                ));
            } else if message.undone {
                actions_row = actions_row.child(
                    div()
                        .px(px(8.))
                        .py(px(3.))
                        .rounded_full()
                        .bg(gpui::rgba(0x64748B_1F))
                        .text_size(px(10.5))
                        .text_color(tokens.text.secondary)
                        .child("Đã hoàn tác"),
                );
            }
            if let Some(preview) = &message.edit_preview {
                let showing_after = preview.showing_after;
                actions_row = actions_row.child(
                    h_flex()
                        .p(px(2.))
                        .gap(px(2.))
                        .rounded(px(9.))
                        .bg(gpui::rgba(0x142138_0D))
                        .items_center()
                        .child(
                            div()
                                .id(SharedString::from(format!("ai-preview-before-{index}")))
                                .px(px(8.))
                                .py(px(3.))
                                .rounded(px(7.))
                                .text_size(px(11.))
                                .font_weight(if !showing_after { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                                .cursor_pointer()
                                .when(!showing_after, |d| d.bg(gpui::rgb(GlassTheme::PRIMARY)).text_color(gpui::white()))
                                .when(showing_after, |d| d.text_color(tokens.text.secondary).hover(move |s| s.bg(gpui::rgba(0xFFFFFF_66))))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.ai_set_edit_preview(index, false, window, cx);
                                }))
                                .child("Chưa sửa"),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("ai-preview-after-{index}")))
                                .px(px(8.))
                                .py(px(3.))
                                .rounded(px(7.))
                                .text_size(px(11.))
                                .font_weight(if showing_after { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                                .cursor_pointer()
                                .when(showing_after, |d| d.bg(gpui::rgb(GlassTheme::PRIMARY)).text_color(gpui::white()))
                                .when(!showing_after, |d| d.text_color(tokens.text.secondary).hover(move |s| s.bg(gpui::rgba(0xFFFFFF_66))))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.ai_set_edit_preview(index, true, window, cx);
                                }))
                                .child("Đã sửa"),
                        ),
                );
            }
            if !message.pdf_citations.is_empty() {
                let mut cit_pills = h_flex().w_full().flex_wrap().gap(px(5.)).pt(px(2.));
                for (c_idx, cit) in message.pdf_citations.iter().take(16).enumerate() {
                    let page_num = cit.page_1based;
                    let bbox = cit.bbox;
                    let pill_label = if let Some(ref hint) = cit.section_hint {
                        let short: String = hint.chars().take(18).collect();
                        format!("Trang {page_num} · {short}")
                    } else {
                        format!("Trang {page_num}")
                    };
                    cit_pills = cit_pills.child(
                        h_flex()
                            .id(SharedString::from(format!("pdf-cit-pill-{index}-{c_idx}")))
                            .h(px(22.))
                            .px(px(7.))
                            .gap(px(3.))
                            .rounded_full()
                            .bg(gpui::rgba(if is_dark { 0xDC2626_26 } else { 0xDC2626_14 }))
                            .border_1()
                            .border_color(gpui::rgba(0xDC2626_4A))
                            .items_center()
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.84))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.ai_jump_pdf_citation(page_num, bbox, cx);
                            }))
                            .child(Icon::new(Material("bookmark")).size(px(11.)).text_color(gpui::rgb(0xDC2626)))
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(gpui::rgb(0xDC2626))
                                    .whitespace_nowrap()
                                    .child(SharedString::from(pill_label)),
                            ),
                    );
                }
                reply_card = reply_card.child(
                    v_flex()
                        .w_full()
                        .gap(px(4.))
                        .pt(px(4.))
                        .border_t_1()
                        .border_color(gpui::rgba(if is_dark { 0xFFFFFF_12 } else { 0x142138_10 }))
                        .child(
                            div()
                                .text_size(px(10.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tokens.text.secondary)
                                .child("Trích dẫn trang gốc (nhấn để nhảy & tô sáng):"),
                        )
                        .child(cit_pills),
                );
            }
            actions_row = actions_row.child(glass_action_chip(
                SharedString::from(format!("ai-copy-{index}")),
                "content_copy",
                "Sao chép",
                is_dark,
                cx.listener(move |this, _, _, cx| this.ai_copy(index, cx)),
            ));
            if kind == Kind::Pdf {
                actions_row = actions_row
                    .child(glass_action_chip(
                        SharedString::from(format!("ai-pdf-docx-{index}")),
                        "description",
                        "Xuất Word",
                        is_dark,
                        cx.listener(move |this, _, window, cx| this.ai_export_message_to_docx(index, window, cx)),
                    ))
                    .child(glass_action_chip(
                        SharedString::from(format!("ai-pdf-xlsx-{index}")),
                        "table_chart",
                        "Xuất Excel",
                        is_dark,
                        cx.listener(move |this, _, window, cx| this.ai_export_message_to_xlsx(index, window, cx)),
                    ));
            }
            if kind == Kind::Document {
                if !message.can_undo_turn {
                    actions_row = actions_row.child(glass_action_chip(
                        SharedString::from(format!("ai-commit-word-{index}")),
                        "check_circle",
                        "Chốt & xuất Word",
                        is_dark,
                        cx.listener(move |this, _, window, cx| {
                            this.ai_send(
                                AiAction::Ask,
                                "Chốt bản thảo trên, xuất nguyên vẹn vào Word theo đúng thể thức chuẩn.".to_string(),
                                window,
                                cx,
                            );
                        }),
                    ));
                }
                actions_row = actions_row
                    .child(glass_action_chip(
                        SharedString::from(format!("ai-insert-{index}")),
                        "post_add",
                        "Chèn vào Word",
                        is_dark,
                        cx.listener(move |this, _, _, cx| this.ai_insert_into_word(index, cx)),
                    ))
                    .child(glass_action_chip(
                        SharedString::from(format!("ai-replace-{index}")),
                        "find_replace",
                        "Thay thế",
                        is_dark,
                        cx.listener(move |this, _, _, cx| this.ai_replace_selection_with(index, cx)),
                    ));
            }
            actions_row = actions_row.child(glass_action_chip(
                SharedString::from(format!("ai-regen-{index}")),
                "refresh",
                "Tạo lại",
                is_dark,
                cx.listener(move |this, _, window, cx| this.ai_regenerate(index, window, cx)),
            ));
            if matches!(
                message.status_badge.as_deref(),
                Some("Đã dừng" | "Chưa hoàn tất" | "Cần bổ sung")
            ) {
                actions_row = actions_row.child(glass_action_chip(
                    SharedString::from(format!("ai-resume-{index}")),
                    "play_arrow",
                    "Tiếp tục",
                    is_dark,
                    cx.listener(|this, _, window, cx| {
                        this.ai_send(
                            AiAction::Ask,
                            "Tiếp tục hoàn thiện phần còn dở từ đoạn trước, giữ nguyên toàn bộ nội dung đã soạn.".into(),
                            window,
                            cx,
                        );
                    }),
                ));
            }
            footer_block = footer_block.child(actions_row);
            reply_card = reply_card.child(footer_block);
        } else if message.error && !message.streaming {
            // Interrupted by network/quota error: preserve all displayed content + offer "Tiếp tục" button!
            reply_card = reply_card.child(
                h_flex()
                    .w_full()
                    .pt(px(6.))
                    .gap(px(6.))
                    .items_center()
                    .border_t_1()
                    .border_color(hsla(0.0, 0.75, 0.50, 0.25))
                    .child(glass_action_chip(
                        SharedString::from(format!("ai-resume-err-{index}")),
                        "play_arrow",
                        "Tiếp tục",
                        is_dark,
                        cx.listener(|this, _, window, cx| {
                            this.ai_send(
                                AiAction::Ask,
                                "Tiếp tục hoàn thiện phần còn dở từ đoạn trước, giữ nguyên toàn bộ nội dung đã soạn.".into(),
                                window,
                                cx,
                            );
                        }),
                    ))
                    .child(glass_action_chip(
                        SharedString::from(format!("ai-retry-err-{index}")),
                        "refresh",
                        "Thử lại",
                        is_dark,
                        cx.listener(move |this, _, window, cx| this.ai_regenerate(index, window, cx)),
                    )),
            );
        } else if let Some(note) = message.note.clone() {
            reply_card = reply_card.child(
                h_flex()
                    .gap(px(4.))
                    .items_center()
                    .child(Icon::new(Material("check_circle")).size(px(13.)).text_color(gpui::rgb(0x16a34a)))
                    .child(div().text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(gpui::rgb(0x15803d)).child(SharedString::from(note))),
            );
        }
        // Wrap in left-aligned row so `w_auto()` compact thinking pills NEVER stretch full-width!
        let reply_row = h_flex().w_full().justify_start().child(reply_card);
        if reduce_motion {
            body = body.child(reply_row);
        } else {
            body = body.child(reply_row.with_animation(
                anim_key,
                Animation::new(std::time::Duration::from_millis(160)).with_easing(|t| 1.0 - (1.0 - t).powi(3)),
                |el, t| el.opacity(t).mt(px((1.0 - t) * 8.0)),
            ));
        }
    }

    if ai.has_unread_below {
        body = body.child(
            h_flex()
                .w_full()
                .justify_center()
                .pt(px(4.))
                .child(
                    div()
                        .id("ai-jump-to-latest")
                        .px(px(12.))
                        .py(px(5.))
                        .rounded_full()
                        .cursor_pointer()
                        .bg(gpui::rgb(GlassTheme::PRIMARY))
                        .text_color(gpui::white())
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .hover(|s| s.opacity(0.9))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(ai) = this.ai.as_mut() {
                                ai.user_scrolled_up = false;
                                ai.has_unread_below = false;
                            }
                            this.ai_scroll_to_bottom(cx);
                            cx.notify();
                        }))
                        .child("↓ Về tin nhắn mới"),
                ),
        );
    }

    body.into_any_element()
}

fn composer(ai: &AiPanel, kind: Kind, window: &Window, cx: &mut Context<SlideEditor>) -> AnyElement {
    let tokens = GearTheme::current();
    let glass = GearTheme::liquid_glass(tokens.scheme);
    let is_dark = matches!(tokens.scheme, crate::design_system::ColorScheme::Dark);
    let is_ultra = GearTheme::is_ultra_glass();
    let is_perf = !GearTheme::visual_effects_enabled();
    let glass_style = GearTheme::glass_border_style();
    let busy = ai.busy;
    let is_focused = ai.input.read(cx).focus_handle(cx).is_focused(window);
    // Pure Apple Optical Liquid Glass composer surface — ZERO blue border, ZERO blue focus glow!
    let composer_bg: Background = if is_perf {
        if is_dark { gpui::rgb(0x1C212C).into() } else { gpui::rgb(0xFFFFFF).into() }
    } else if is_dark {
        if is_focused {
            gpui::linear_gradient(
                160.0,
                gpui::linear_color_stop(gpui::rgba(0x262F42_DE), 0.0),
                gpui::linear_color_stop(gpui::rgba(0x1A2130_CF), 1.0),
            )
        } else if is_ultra {
            gpui::linear_gradient(
                160.0,
                gpui::linear_color_stop(gpui::rgba(0x1E2533_A6), 0.0),
                gpui::linear_color_stop(gpui::rgba(0x131823_92), 1.0),
            )
        } else {
            gpui::linear_gradient(
                160.0,
                gpui::linear_color_stop(gpui::rgba(0x1F2636_CC), 0.0),
                gpui::linear_color_stop(gpui::rgba(0x151A26_BD), 1.0),
            )
        }
    } else if is_focused {
        gpui::linear_gradient(
            160.0,
            gpui::linear_color_stop(gpui::rgba(0xFFFFFF_E3), 0.0),
            gpui::linear_color_stop(gpui::rgba(0xF8FAFC_CC), 1.0),
        )
    } else if is_ultra {
        gpui::linear_gradient(
            160.0,
            gpui::linear_color_stop(gpui::rgba(0xFFFFFF_A8), 0.0),
            gpui::linear_color_stop(gpui::rgba(0xF8FAFC_8C), 1.0),
        )
    } else {
        gpui::linear_gradient(
            160.0,
            gpui::linear_color_stop(gpui::rgba(0xFFFFFF_C7), 0.0),
            gpui::linear_color_stop(gpui::rgba(0xF8FAFC_B0), 1.0),
        )
    };
    let composer_border: Hsla = if is_focused {
        gpui::rgba(if is_dark { 0xFFFFFF_42 } else { 0xFFFFFF_FF }).into()
    } else {
        gpui::rgba(if is_dark { 0xFFFFFF_2B } else { 0xFFFFFF_EB }).into()
    };
    let composer_shadow = if is_perf {
        vec![]
    } else if is_focused {
        vec![
            gpui::BoxShadow {
                color: gpui::rgba(if is_dark { 0x000000_59 } else { 0x0F172A_1C }).into(),
                offset: point(px(0.), px(10.)),
                blur_radius: px(28.),
                spread_radius: px(0.),
                inset: false,
            },
            gpui::BoxShadow {
                color: gpui::rgba(if is_dark { 0xFFFFFF_30 } else { 0xFFFFFF_FF }).into(),
                offset: point(px(0.), px(1.5)),
                blur_radius: px(2.),
                spread_radius: px(0.),
                inset: true,
            },
        ]
    } else {
        vec![
            gpui::BoxShadow {
                color: gpui::rgba(if is_dark { 0x000000_48 } else { 0x0F172A_14 }).into(),
                offset: point(px(0.), px(8.)),
                blur_radius: px(24.),
                spread_radius: px(0.),
                inset: false,
            },
            gpui::BoxShadow {
                color: gpui::rgba(if is_dark { 0xFFFFFF_24 } else { 0xFFFFFF_FA }).into(),
                offset: point(px(0.), px(1.5)),
                blur_radius: px(2.),
                spread_radius: px(0.),
                inset: true,
            },
            gpui::BoxShadow {
                color: gpui::rgba(if is_dark { 0x000000_26 } else { 0x0F172A_08 }).into(),
                offset: point(px(0.), px(-1.)),
                blur_radius: px(2.),
                spread_radius: px(0.),
                inset: true,
            },
        ]
    };

    v_flex()
        .w_full()
        .gap(px(6.))
        .when(!ai.queued_messages.is_empty(), |d| {
            let count = ai.queued_messages.len();
            let mut q_box = v_flex()
                .w_full()
                .rounded(px(12.))
                .bg(GearTheme::liquid_glass_gradient(tokens.scheme))
                .border_1()
                .border_color(glass.rim_soft)
                .px(px(10.))
                .py(px(6.))
                .gap(px(4.))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(
                            h_flex()
                                .gap(px(4.))
                                .items_center()
                                .child(Icon::new(Material("schedule")).size(px(12.)).text_color(tokens.accents.primary))
                                .child(
                                    div()
                                        .text_size(px(10.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(tokens.text.secondary)
                                        .child(SharedString::from(format!("Hàng đợi ({count})"))),
                                ),
                        ),
                );
            for (q_idx, q_text) in ai.queued_messages.iter().enumerate() {
                let preview_text = q_text.clone();
                q_box = q_box.child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(px(6.))
                        .px(px(7.))
                        .py(px(4.))
                        .rounded(px(8.))
                        .bg(tokens.surfaces.pill_bg)
                        .border_1()
                        .border_color(tokens.borders.hairline)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .text_color(tokens.text.primary)
                                .truncate()
                                .child(SharedString::from(preview_text)),
                        )
                        .child(
                            h_flex()
                                .flex_shrink_0()
                                .gap(px(2.))
                                .items_center()
                                .child(
                                    div()
                                        .id(SharedString::from(format!("ai-queue-edit-{q_idx}")))
                                        .size(px(20.))
                                        .rounded(px(6.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(tokens.surfaces.pill_hover))
                                        .child(Icon::new(Material("edit")).size(px(12.)).text_color(tokens.text.secondary))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            if let Some(ai) = this.ai.as_mut()
                                                && q_idx < ai.queued_messages.len()
                                            {
                                                let msg = ai.queued_messages.remove(q_idx);
                                                ai.input.update(cx, |i, cx| {
                                                    i.set_value(&msg, window, cx);
                                                    i.focus(window, cx);
                                                });
                                            }
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!("ai-queue-del-{q_idx}")))
                                        .size(px(20.))
                                        .rounded(px(6.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(tokens.surfaces.pill_hover))
                                        .child(Icon::new(Material("close")).size(px(12.)).text_color(tokens.text.secondary))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(ai) = this.ai.as_mut()
                                                && q_idx < ai.queued_messages.len()
                                            {
                                                ai.queued_messages.remove(q_idx);
                                            }
                                            cx.notify();
                                        })),
                                ),
                        ),
                );
            }
            d.child(q_box)
        })
        .when(ai.composer_actions_open, |d| {
            // Compact floating `+` Actions & Templates tray (opens ONLY on click, auto-closes on selection)
            let tray_bg: Hsla = gpui::rgba(if is_dark { 0x161D2B_F5 } else { 0xFFFFFF_F5 }).into();
            let tray_rim: Hsla = gpui::rgba(if is_dark { 0xFFFFFF_1C } else { 0x0F172A_14 }).into();

            let mut action_chips = h_flex().w_full().flex_wrap().gap(px(5.));
            match kind {
                Kind::Document => {
                    let tpl_specs: [(ibis_doc_service::structured_doc::DocType, Option<&'static str>, &'static str, &'static str); 5] = [
                        (ibis_doc_service::structured_doc::DocType::Proposal, None, "description", "Tờ trình"),
                        (ibis_doc_service::structured_doc::DocType::OfficialDispatch, None, "description", "Công văn"),
                        (ibis_doc_service::structured_doc::DocType::Decision, None, "notes", "Quyết định"),
                        (ibis_doc_service::structured_doc::DocType::PersonalApplication, Some("Đơn xin nghỉ phép"), "bookmark", "Đơn nghỉ phép"),
                        (ibis_doc_service::structured_doc::DocType::Invitation, None, "checklist", "Giấy mời"),
                    ];
                    for (dt, topic_opt, ic, lbl) in tpl_specs {
                        action_chips = action_chips.child(glass_action_chip(
                            SharedString::from(format!("cmp-tpl-{}", dt.as_str())),
                            ic,
                            lbl,
                            is_dark,
                            cx.listener(move |this, _, window, cx| {
                                if let Some(a) = this.ai.as_mut() {
                                    a.composer_actions_open = false;
                                }
                                this.ai_writer_create_template(dt, topic_opt, window, cx);
                            }),
                        ));
                    }
                    action_chips = action_chips
                        .child(glass_action_chip(
                            SharedString::new_static("cmp-nd30-review"),
                            "checklist",
                            "Rà soát NĐ30",
                            is_dark,
                            cx.listener(|this, _, window, cx| {
                                if let Some(a) = this.ai.as_mut() {
                                    a.composer_actions_open = false;
                                }
                                this.ai_run_local_legal_review(window, cx);
                            }),
                        ))
                        .child(glass_action_chip(
                            SharedString::new_static("cmp-nd30-autofix"),
                            "auto_fix_high",
                            "Chuẩn hóa NĐ30",
                            is_dark,
                            cx.listener(|this, _, window, cx| {
                                if let Some(a) = this.ai.as_mut() {
                                    a.composer_actions_open = false;
                                }
                                this.ai_run_local_legal_autofix(usize::MAX, window, cx);
                            }),
                        ));
                }
                Kind::Workbook => {
                    for (cid, ic, lbl, prompt) in [
                        ("cmp-xls-analyze", "analytics", "Phân tích bảng tính", "Phân tích bảng tính đang mở và tóm tắt các chỉ tiêu chính."),
                        ("cmp-xls-dedup", "checklist", "Tìm trùng lặp", "Kiểm tra và liệt kê các dòng dữ liệu trùng lặp trong sheet đang mở."),
                        ("cmp-xls-formula", "auto_fix_high", "Kiểm tra công thức", "Rà soát toàn bộ công thức và chỉ ra các ô lỗi trong bảng tính."),
                        ("cmp-xls-summary", "description", "Tổng hợp số liệu", "Tổng hợp số liệu theo nhóm cho sheet đang mở."),
                    ] {
                        action_chips = action_chips.child(glass_action_chip(
                            SharedString::new_static(cid),
                            ic,
                            lbl,
                            is_dark,
                            cx.listener(move |this, _, window, cx| {
                                if let Some(a) = this.ai.as_mut() {
                                    a.composer_actions_open = false;
                                }
                                this.ai_send(AiAction::Ask, prompt.to_string(), window, cx);
                            }),
                        ));
                    }
                }
                Kind::Presentation => {
                    for (cid, ic, lbl, prompt) in [
                        ("cmp-ppt-outline", "description", "Tạo dàn ý slide", "Lập dàn ý chi tiết các slide chuyên nghiệp cho bài thuyết trình này."),
                        ("cmp-ppt-improve", "auto_fix_high", "Cải thiện slide", "Viết lại nội dung slide đang mở cho súc tích và rõ ý hơn."),
                        ("cmp-ppt-summary", "checklist", "Tóm tắt bài trình chiếu", "Tóm tắt các ý chính của toàn bộ bài thuyết trình đang mở."),
                    ] {
                        action_chips = action_chips.child(glass_action_chip(
                            SharedString::new_static(cid),
                            ic,
                            lbl,
                            is_dark,
                            cx.listener(move |this, _, window, cx| {
                                if let Some(a) = this.ai.as_mut() {
                                    a.composer_actions_open = false;
                                }
                                this.ai_send(AiAction::Ask, prompt.to_string(), window, cx);
                            }),
                        ));
                    }
                }
                Kind::Pdf => {
                    for (cid, ic, lbl, prompt) in [
                        ("cmp-pdf-sum", "description", "Tóm tắt PDF", "Tóm tắt nội dung chính, số liệu và kết luận của tài liệu PDF kèm trích dẫn trang."),
                        ("cmp-pdf-region", "analytics", "Phân tích theo địa bàn", "Tổng hợp toàn bộ nội dung, nhiệm vụ và số liệu liên quan đến địa bàn đang chọn kèm số trang."),
                        ("cmp-pdf-table", "checklist", "Trích xuất bảng biểu", "Trích xuất các bảng số liệu và kinh phí quan trọng trong tài liệu PDF."),
                    ] {
                        action_chips = action_chips.child(glass_action_chip(
                            SharedString::new_static(cid),
                            ic,
                            lbl,
                            is_dark,
                            cx.listener(move |this, _, window, cx| {
                                if let Some(a) = this.ai.as_mut() {
                                    a.composer_actions_open = false;
                                }
                                this.ai_send(AiAction::Ask, prompt.to_string(), window, cx);
                            }),
                        ));
                    }
                }
            }

            d.child(
                v_flex()
                    .w_full()
                    .rounded(px(16.))
                    .bg(tray_bg)
                    .border_1()
                    .border_color(tray_rim)
                    .shadow(GlassTheme::card_shadow(is_dark))
                    .p(px(9.))
                    .gap(px(7.))
                    .child(
                        h_flex()
                            .w_full()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap(px(5.))
                            .child(
                                h_flex()
                                    .gap(px(5.))
                                    .child(glass_action_chip(
                                        SharedString::new_static("cmp-upload-file"),
                                        "attachment",
                                        "Đính kèm tệp",
                                        is_dark,
                                        cx.listener(|this, _, window, cx| {
                                            if let Some(a) = this.ai.as_mut() {
                                                a.composer_actions_open = false;
                                            }
                                            this.ai_pick_upload_document(window, cx);
                                        }),
                                    ))
                                    .child(glass_action_chip(
                                        SharedString::new_static("cmp-attach-sel"),
                                        "description",
                                        "Đọc vùng chọn",
                                        is_dark,
                                        cx.listener(|this, _, window, cx| {
                                            if let Some(a) = this.ai.as_mut() {
                                                a.composer_actions_open = false;
                                            }
                                            this.ai_attach_selection(window, cx);
                                        }),
                                    )),
                            )
                            .child(glass_action_chip(
                                SharedString::new_static("cmp-api-config"),
                                "lock",
                                "Cấu hình API",
                                is_dark,
                                cx.listener(|this, _, _, cx| {
                                    if let Some(a) = this.ai.as_mut() {
                                        a.composer_actions_open = false;
                                    }
                                    this.ai_sign_out(cx);
                                }),
                            )),
                    )
                    .child(div().w_full().h(px(1.)).bg(tray_rim))
                    .child(action_chips),
            )
        })
        .when(ai.composer_model_menu_open, |d| {
            // Compact floating Model & Reasoning Mode picker right above the composer
            let tray_bg: Hsla = gpui::rgba(if is_dark { 0x161D2B_F5 } else { 0xFFFFFF_F5 }).into();
            let tray_rim: Hsla = gpui::rgba(if is_dark { 0xFFFFFF_1C } else { 0x0F172A_14 }).into();
            let active_mode = ai.preferred_mode.as_deref().unwrap_or("basic");

            let mut model_col = v_flex().w_full().gap(px(3.));
            for (m_key, m_title, m_desc) in [
                ("basic", "GearAI Basic", "Nhanh, gọn cho tác vụ hằng ngày"),
                ("vip", "GearAI VIP", "Cân bằng độ sâu & tốc độ"),
                ("promax", "GearAI ProMax", "Phân tích chuyên sâu & văn bản dài"),
            ] {
                let selected = active_mode.eq_ignore_ascii_case(m_key);
                let mode_str = m_key.to_string();
                model_col = model_col.child(
                    h_flex()
                        .id(SharedString::from(format!("cmp-model-{m_key}")))
                        .w_full()
                        .px(px(9.))
                        .py(px(6.))
                        .rounded(px(10.))
                        .items_center()
                        .justify_between()
                        .cursor_pointer()
                        .bg(if selected {
                            gpui::rgba(if is_dark { 0xFFFFFF_1C } else { 0x0F172A_0E })
                        } else {
                            gpui::rgba(0x000000_00)
                        })
                        .hover(move |s| {
                            s.bg(gpui::rgba(if is_dark { 0xFFFFFF_12 } else { 0x0F172A_0A }))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(a) = this.ai.as_mut() {
                                a.preferred_mode = Some(mode_str.clone());
                                a.composer_model_menu_open = false;
                            }
                            cx.notify();
                        }))
                        .child(
                            v_flex()
                                .gap(px(1.))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(tokens.text.primary)
                                        .child(m_title),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.))
                                        .text_color(tokens.text.tertiary)
                                        .child(m_desc),
                                ),
                        )
                        .when(selected, |row| {
                            row.child(
                                Icon::new(Material("check"))
                                    .size(px(14.))
                                    .text_color(tokens.text.primary),
                            )
                        }),
                );
            }

            let adaptive_label = match kind {
                Kind::Document => Some(GearAiRouter::global().writer().config().adaptive_tier.label_vi()),
                Kind::Workbook => Some(GearAiRouter::global().spreadsheet().config().adaptive_tier.label_vi()),
                _ => None,
            };

            d.child(
                v_flex()
                    .w_full()
                    .rounded(px(16.))
                    .bg(tray_bg)
                    .border_1()
                    .border_color(tray_rim)
                    .shadow(GlassTheme::card_shadow(is_dark))
                    .p(px(8.))
                    .gap(px(5.))
                    .child(model_col)
                    .when_some(adaptive_label, |col, a_lbl| {
                        col.child(div().w_full().h(px(1.)).bg(tray_rim)).child(
                            h_flex()
                                .id("cmp-cycle-adaptive")
                                .w_full()
                                .px(px(9.))
                                .py(px(5.))
                                .rounded(px(9.))
                                .items_center()
                                .justify_between()
                                .cursor_pointer()
                                .hover(move |s| s.bg(gpui::rgba(if is_dark { 0xFFFFFF_12 } else { 0x0F172A_0A })))
                                .on_click(cx.listener(|this, _, _, cx| this.ai_cycle_adaptive_tier(cx)))
                                .child(
                                    h_flex()
                                        .gap(px(5.))
                                        .items_center()
                                        .child(Icon::new(Material("tune")).size(px(13.)).text_color(tokens.text.secondary))
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(tokens.text.secondary)
                                                .child("Chế độ xử lý"),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(gpui::rgb(if is_dark { 0x38BDF8 } else { 0x0284C7 }))
                                        .child(SharedString::new_static(a_lbl)),
                                ),
                        )
                    }),
            )
        })
        .when(ai.composer_skill_menu_open && kind == Kind::Document, |d| {
            // GearAI Skill Engine 1.0 — Floating Liquid Glass Skill Picker (`[Tự động ▾]`)
            let tray_bg: Hsla = gpui::rgba(if is_dark { 0x161D2B_F5 } else { 0xFFFFFF_F5 }).into();
            let tray_rim: Hsla = gpui::rgba(if is_dark { 0xFFFFFF_1C } else { 0x0F172A_14 }).into();
            let current_skill = GearAiRouter::global().writer().selected_skill();

            let make_skill_pill = |id_str: String,
                                   label: &'static str,
                                   target: Option<gear_ai_writer::SkillId>,
                                   cx: &mut Context<SlideEditor>| {
                let selected = current_skill == target;
                div()
                    .id(SharedString::from(id_str))
                    .px(px(8.))
                    .py(px(3.5))
                    .rounded_full()
                    .border_1()
                    .border_color(if selected {
                        gpui::rgba(if is_dark { 0xFFFFFF_40 } else { 0x0F172A_26 }).into()
                    } else {
                        tray_rim
                    })
                    .bg(if selected {
                        gpui::rgba(if is_dark { 0xFFFFFF_22 } else { 0x0F172A_12 })
                    } else {
                        gpui::rgba(if is_dark { 0xFFFFFF_0A } else { 0x0F172A_06 })
                    })
                    .text_size(px(11.))
                    .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .text_color(tokens.text.primary)
                    .when(!busy, |el| {
                        el.cursor_pointer()
                            .hover(|s| s.opacity(0.86))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                GearAiRouter::global().writer().set_selected_skill(target);
                                if let Some(a) = this.ai.as_mut() {
                                    a.composer_skill_menu_open = false;
                                }
                                cx.notify();
                            }))
                    })
                    .child(label)
            };

            let mut admin_row = h_flex().w_full().flex_wrap().gap(px(4.));
            for sk in gear_ai_writer::AdminSkillId::ALL {
                admin_row = admin_row.child(make_skill_pill(
                    format!("sk-{}", sk.id()),
                    sk.name_vi(),
                    Some(gear_ai_writer::SkillId::Admin(sk)),
                    cx,
                ));
            }
            let mut news_row = h_flex().w_full().flex_wrap().gap(px(4.));
            for sk in gear_ai_writer::NewsSkillId::ALL {
                news_row = news_row.child(make_skill_pill(
                    format!("sk-{}", sk.id()),
                    sk.name_vi(),
                    Some(gear_ai_writer::SkillId::News(sk)),
                    cx,
                ));
            }
            let mut edit_row = h_flex().w_full().flex_wrap().gap(px(4.));
            for sk in gear_ai_writer::EditingSkillId::ALL {
                edit_row = edit_row.child(make_skill_pill(
                    format!("sk-{}", sk.id()),
                    sk.name_vi(),
                    Some(gear_ai_writer::SkillId::Editing(sk)),
                    cx,
                ));
            }

            d.child(
                v_flex()
                    .w_full()
                    .rounded(px(16.))
                    .bg(tray_bg)
                    .border_style(glass_style)
                    .border_1()
                    .border_color(gpui::rgba(if is_dark { 0xFFFFFF_2B } else { 0xFFFFFF_EB }))
                    .shadow(GlassTheme::card_shadow(is_dark))
                    .p(px(9.))
                    .gap(px(6.))
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .child(make_skill_pill("sk-auto".into(), "Tự động (Nhận diện thông minh)", None, cx)),
                    )
                    .child(div().w_full().h(px(1.)).bg(tray_rim))
                    .child(div().text_size(px(10.)).font_weight(FontWeight::SEMIBOLD).text_color(tokens.text.tertiary).child("VĂN BẢN HÀNH CHÍNH"))
                    .child(admin_row)
                    .child(div().text_size(px(10.)).font_weight(FontWeight::SEMIBOLD).text_color(tokens.text.tertiary).child("BIÊN TẬP TIN"))
                    .child(news_row)
                    .child(div().text_size(px(10.)).font_weight(FontWeight::SEMIBOLD).text_color(tokens.text.tertiary).child("BIÊN TẬP, CHỈNH SỬA"))
                    .child(edit_row),
            )
        })
        .child({
            let active_model_label = match ai.preferred_mode.as_deref().unwrap_or("basic") {
                m if m.eq_ignore_ascii_case("promax") => "GearAI ProMax",
                m if m.eq_ignore_ascii_case("vip") => "GearAI VIP",
                _ => "GearAI",
            };
            let sub_mode_label = match kind {
                Kind::Document => Some(GearAiRouter::global().writer().config().adaptive_tier.label_vi()),
                Kind::Workbook => Some(GearAiRouter::global().spreadsheet().config().adaptive_tier.label_vi()),
                _ => None,
            };
            let (priv_fg, priv_icon) = match ai.privacy_mode {
                PrivacyMode::Standard => (tokens.text.secondary, "security"),
                PrivacyMode::RedactSensitiveData => (gpui::rgb(0xB45309).into(), "security"),
                PrivacyMode::LocalOnly => (gpui::rgb(0x047857).into(), "lock"),
            };
            let ghost_hover: Hsla = gpui::rgba(if is_dark { 0xFFFFFF_14 } else { 0x0F172A_0D }).into();

            // Zone 3: Standalone Apple Optical Liquid Glass Composer (unified across all 4 apps)
            v_flex()
                .w_full()
                .rounded(px(20.))
                .bg(composer_bg)
                .border_style(glass_style)
                .border_1()
                .border_color(composer_border)
                .shadow(composer_shadow)
                .px(px(12.))
                .pt(px(9.))
                .pb(px(8.))
                .gap(px(6.))
                .when_some(ai.uploaded_doc_name.clone(), |d, up_name| {
                    d.child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .child(
                                h_flex()
                                    .px(px(8.))
                                    .py(px(2.5))
                                    .rounded_full()
                                    .bg(hsla(214.0 / 360.0, 0.85, 0.55, 0.14))
                                    .border_1()
                                    .border_color(hsla(214.0 / 360.0, 0.85, 0.55, 0.32))
                                    .gap(px(4.))
                                    .items_center()
                                    .child(Icon::new(Material("attachment")).size(px(11.)).text_color(tokens.accents.primary))
                                    .child(
                                        div()
                                            .max_w(px(160.))
                                            .text_size(px(10.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.accents.primary)
                                            .truncate()
                                            .child(SharedString::from(up_name)),
                                    )
                                    .child(
                                        div()
                                            .id("ai-clear-uploaded-doc")
                                            .size(px(14.))
                                            .rounded_full()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .child(Icon::new(Material("close")).size(px(10.)).text_color(tokens.accents.primary))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if let Some(ai) = this.ai.as_mut() {
                                                    ai.uploaded_doc_name = None;
                                                    ai.uploaded_doc_text.clear();
                                                }
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                })
                .child(
                    // Borderless, appearance-free textarea so there is zero double border!
                    Textarea::new(&ai.input)
                        .appearance(false)
                        .bordered(false)
                        .small(),
                )
                .child(
                    // Single crisp bottom bar: [+] [✦ Model ▾]  ······  [🛡 Privacy ▾] [↑]
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(px(4.))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(3.))
                                .min_w_0()
                                .child(
                                    div()
                                        .id("ai-composer-plus-btn")
                                        .size(px(26.))
                                        .rounded_full()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .bg(if ai.composer_actions_open {
                                            ghost_hover
                                        } else {
                                            gpui::rgba(0x000000_00).into()
                                        })
                                        .hover(move |s| s.bg(ghost_hover))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            if let Some(a) = this.ai.as_mut() {
                                                a.composer_actions_open = !a.composer_actions_open;
                                                if a.composer_actions_open {
                                                    a.composer_model_menu_open = false;
                                                    a.composer_skill_menu_open = false;
                                                }
                                            }
                                            cx.notify();
                                        }))
                                        .child(
                                            Icon::new(Material("add"))
                                                .size(px(16.))
                                                .text_color(tokens.text.secondary),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .id("ai-composer-model-btn")
                                        .px(px(7.))
                                        .py(px(3.5))
                                        .rounded(px(9.))
                                        .gap(px(4.))
                                        .items_center()
                                        .cursor_pointer()
                                        .bg(if ai.composer_model_menu_open {
                                            ghost_hover
                                        } else {
                                            gpui::rgba(0x000000_00).into()
                                        })
                                        .hover(move |s| s.bg(ghost_hover))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            if let Some(a) = this.ai.as_mut() {
                                                a.composer_model_menu_open = !a.composer_model_menu_open;
                                                if a.composer_model_menu_open {
                                                    a.composer_actions_open = false;
                                                    a.composer_skill_menu_open = false;
                                                }
                                            }
                                            cx.notify();
                                        }))
                                        .child(
                                            Icon::new(Material("auto_awesome"))
                                                .size(px(13.))
                                                .text_color(tokens.text.primary),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(tokens.text.primary)
                                                .whitespace_nowrap()
                                                .child(SharedString::new_static(active_model_label)),
                                        )
                                        .when_some(sub_mode_label, |row, sm| {
                                            row.child(
                                                div()
                                                    .text_size(px(11.))
                                                    .text_color(tokens.text.tertiary)
                                                    .whitespace_nowrap()
                                                    .child(SharedString::new_static(sm)),
                                            )
                                        })
                                        .child(
                                            Icon::new(Material("expand_more"))
                                                .size(px(13.))
                                                .text_color(tokens.text.tertiary),
                                        ),
                                )
                                .when(kind == Kind::Workbook, |row| {
                                    let mode = ai.sheet_exec_mode;
                                    let is_local = mode == gear_ai_spreadsheet::SheetExecutionMode::GearEngine;
                                    row.child(
                                        h_flex()
                                            .id("ai-composer-sheet-mode-btn")
                                            .px(px(7.5))
                                            .py(px(3.5))
                                            .rounded(px(9.))
                                            .gap(px(3.))
                                            .items_center()
                                            .cursor_pointer()
                                            .bg(if is_local {
                                                gpui::rgba(if is_dark { 0x22C55E_2E } else { 0x16A34A_18 })
                                            } else {
                                                gpui::rgba(if is_dark { 0xFFFFFF_12 } else { 0x0F172A_0A })
                                            })
                                            .hover(move |s| s.bg(ghost_hover))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if let Some(a) = this.ai.as_mut() {
                                                    a.sheet_exec_mode = a.sheet_exec_mode.next();
                                                }
                                                cx.notify();
                                            }))
                                            .child(
                                                div()
                                                    .text_size(px(11.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(if is_local {
                                                        gpui::rgb(if is_dark { 0x4ADE80 } else { 0x16A34A }).into()
                                                    } else {
                                                        tokens.text.primary
                                                    })
                                                    .whitespace_nowrap()
                                                    .child(SharedString::new_static(mode.label_vi())),
                                            ),
                                    )
                                })
                                .when(kind == Kind::Document, |row| {
                                    let sel_skill = GearAiRouter::global().writer().selected_skill();
                                    let skill_label: SharedString = match sel_skill {
                                        Some(sk) => SharedString::from(sk.chip_label_vi()),
                                        None => SharedString::new_static("Tự động"),
                                    };
                                    let has_skill = sel_skill.is_some();
                                    row.child(
                                        h_flex()
                                            .id("ai-composer-skill-btn")
                                            .px(px(7.))
                                            .py(px(3.5))
                                            .rounded(px(9.))
                                            .gap(px(3.))
                                            .items_center()
                                            .bg(if has_skill {
                                                gpui::rgba(if is_dark { 0xFFFFFF_1C } else { 0x0F172A_0E }).into()
                                            } else if ai.composer_skill_menu_open {
                                                ghost_hover
                                            } else {
                                                gpui::rgba(0x000000_00).into()
                                            })
                                            .when(!busy, |el| {
                                                el.cursor_pointer()
                                                    .hover(move |s| s.bg(ghost_hover))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        if let Some(a) = this.ai.as_mut() {
                                                            a.composer_skill_menu_open = !a.composer_skill_menu_open;
                                                            if a.composer_skill_menu_open {
                                                                a.composer_actions_open = false;
                                                                a.composer_model_menu_open = false;
                                                            }
                                                        }
                                                        cx.notify();
                                                    }))
                                            })
                                            .when(busy, |el| el.opacity(0.6))
                                            .child(
                                                div()
                                                    .max_w(px(135.))
                                                    .text_size(px(11.))
                                                    .font_weight(if has_skill { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                                                    .text_color(if has_skill {
                                                        tokens.text.primary
                                                    } else {
                                                        tokens.text.secondary
                                                    })
                                                    .truncate()
                                                    .child(skill_label),
                                            )
                                            .child(
                                                Icon::new(Material("expand_more"))
                                                    .size(px(12.))
                                                    .text_color(tokens.text.tertiary),
                                            ),
                                    )
                                }),
                        )
                        .child(
                            h_flex()
                                .flex_shrink_0()
                                .items_center()
                                .gap(px(4.))
                                .child(
                                    h_flex()
                                        .id("ai-composer-privacy-btn")
                                        .px(px(6.5))
                                        .py(px(3.5))
                                        .rounded(px(9.))
                                        .gap(px(3.))
                                        .items_center()
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(ghost_hover))
                                        .on_click(cx.listener(|this, _, _, cx| this.ai_cycle_privacy_mode(cx)))
                                        .child(Icon::new(Material(priv_icon)).size(px(12.5)).text_color(priv_fg))
                                        .child(
                                            div()
                                                .text_size(px(11.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(priv_fg)
                                                .whitespace_nowrap()
                                                .child(ai.privacy_mode.short_badge_vi()),
                                        )
                                        .child(
                                            Icon::new(Material("expand_more"))
                                                .size(px(12.))
                                                .text_color(tokens.text.tertiary),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("ai-send-btn")
                                        .size(px(28.))
                                        .rounded_full()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .when(!busy, |d| {
                                            let send_bg: Hsla = gpui::rgb(match (kind, is_dark) {
                                                (Kind::Document, false) => 0x2563EB,
                                                (Kind::Document, true) => 0x3B82F6,
                                                (Kind::Workbook, false) => 0x16A34A,
                                                (Kind::Workbook, true) => 0x22C55E,
                                                (Kind::Presentation, false) => 0xEA580C,
                                                (Kind::Presentation, true) => 0xF97316,
                                                (Kind::Pdf, false) => 0xDC2626,
                                                (Kind::Pdf, true) => 0xEF4444,
                                            })
                                            .into();
                                            let send_shadow: Hsla = gpui::rgba(match kind {
                                                Kind::Document => 0x2563EB_38,
                                                Kind::Workbook => 0x16A34A_38,
                                                Kind::Presentation => 0xEA580C_38,
                                                Kind::Pdf => 0xDC2626_38,
                                            })
                                            .into();
                                            d.bg(send_bg)
                                                .shadow(vec![gpui::BoxShadow {
                                                    color: send_shadow,
                                                    offset: point(px(0.), px(2.)),
                                                    blur_radius: px(8.),
                                                    spread_radius: px(0.),
                                                    inset: false,
                                                }])
                                        })
                                        .when(busy, |d| d.bg(gpui::rgb(0xEF4444)))
                                        .text_color(gpui::white())
                                        .cursor_pointer()
                                        .hover(|s| s.opacity(0.9))
                                        .active(|s| s.opacity(0.82))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            if let Some(a) = this.ai.as_mut() {
                                                a.composer_actions_open = false;
                                                a.composer_model_menu_open = false;
                                                a.composer_skill_menu_open = false;
                                            }
                                            if busy {
                                                this.ai_stop_streaming(cx);
                                            } else {
                                                let text = this.ai.as_ref().map(|ai| ai.input.read(cx).value().to_string()).unwrap_or_default();
                                                this.ai_send(AiAction::Ask, text, window, cx);
                                            }
                                        }))
                                        .child(
                                            Icon::new(Material(if busy { "stop" } else { "arrow_upward" }))
                                                .size(px(15.))
                                                .text_color(gpui::white()),
                                        ),
                                ),
                        ),
                )
        })
        .into_any_element()
}
