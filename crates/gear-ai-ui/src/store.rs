//! Authoritative Event-Reduced `ChatStore` for GearAI.
//!
//! Guarantees:
//! - Isolated per-`DocumentId` threads: switching tabs mid-stream NEVER leaks tokens or
//!   mutates another document's conversation.
//! - Stable `TurnId`, `MessageId`, `StepId` addressing (NEVER `Vec` index lookup).
//! - Non-destructive multi-step streaming: `StepStarted` NEVER wipes already-displayed text!
//! - Error, Stop/Cancel, and network failures ALWAYS preserve already-received text and
//!   attach an explicit status/error state separately.
//! - Smart auto-scroll state (`auto_scroll_pinned` + `has_unread_below`) and one-shot
//!   entrance animation tracking (`newly_created_message_ids`).

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::ids::{DocumentId, MessageId, StepId, TurnId};
use crate::markdown::IncrementalMarkdownCache;
use crate::streaming::StreamDeltaFilter;
use crate::timeline::AgentTimeline;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChatRole {
    User,
    Assistant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TurnStatus {
    Streaming,
    Completed,
    Cancelled,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatCitation {
    pub label: String,
    pub page_1based: Option<usize>,
    pub detail: Option<String>,
}

/// One stable chat bubble in a document's conversation thread.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatMessage {
    pub message_id: MessageId,
    pub turn_id: TurnId,
    pub doc_id: DocumentId,
    pub role: ChatRole,
    pub status: TurnStatus,
    /// Clean user-facing text (append-only across multi-step turns; NEVER wiped on step N+1!).
    pub visible_text: String,
    /// Separate non-destructive error banner (preserves `visible_text` on network/API failure!).
    pub error_banner: Option<String>,
    /// Optional subtle note/subtitle (e.g., mode or context label).
    pub note: Option<String>,
    /// Real outcome badge (`Hoàn thành`, `Đã dừng`, `Lỗi`, `Có cảnh báo`).
    pub status_badge: Option<String>,
    /// Real per-turn `AgentTimeline` (steps, tools, durations).
    pub timeline: AgentTimeline,
    /// Structured citations attached to this message.
    pub citations: Vec<ChatCitation>,
    /// Total measured processing time in ms.
    pub total_duration_ms: u64,
    /// Incremental Markdown block cache (only parses trailing streaming block!).
    #[serde(skip)]
    pub md_cache: IncrementalMarkdownCache,
    /// Incremental 3-stream protocol/DSML filter for this turn.
    #[serde(skip)]
    pub stream_filter: StreamDeltaFilter,
}

impl ChatMessage {
    pub fn new_user(
        doc_id: DocumentId,
        turn_id: TurnId,
        message_id: MessageId,
        text: String,
        note: Option<String>,
    ) -> Self {
        let mut md_cache = IncrementalMarkdownCache::new();
        md_cache.update(&text);
        Self {
            message_id,
            turn_id,
            doc_id,
            role: ChatRole::User,
            status: TurnStatus::Completed,
            visible_text: text,
            error_banner: None,
            note,
            status_badge: None,
            timeline: AgentTimeline::default(),
            citations: Vec::new(),
            total_duration_ms: 0,
            md_cache,
            stream_filter: StreamDeltaFilter::new(),
        }
    }

    pub fn new_assistant(
        doc_id: DocumentId,
        turn_id: TurnId,
        message_id: MessageId,
        max_steps: usize,
    ) -> Self {
        Self {
            message_id,
            turn_id,
            doc_id,
            role: ChatRole::Assistant,
            status: TurnStatus::Streaming,
            visible_text: String::new(),
            error_banner: None,
            note: None,
            status_badge: None,
            timeline: AgentTimeline::new(max_steps),
            citations: Vec::new(),
            total_duration_ms: 0,
            md_cache: IncrementalMarkdownCache::new(),
            stream_filter: StreamDeltaFilter::new(),
        }
    }

    /// True when the assistant bubble is still waiting for its first visible token (shows typing indicator).
    pub fn is_awaiting_first_token(&self) -> bool {
        self.role == ChatRole::Assistant
            && self.status == TurnStatus::Streaming
            && self.visible_text.trim().is_empty()
    }
}

/// Typed event stream driving `ChatStore::reduce()`.
#[derive(Clone, Debug)]
pub enum ChatEvent {
    UserMessageSubmitted {
        doc_id: DocumentId,
        turn_id: TurnId,
        message_id: MessageId,
        text: String,
        note: Option<String>,
    },
    AssistantTurnStarted {
        doc_id: DocumentId,
        turn_id: TurnId,
        message_id: MessageId,
        max_steps: usize,
    },
    StepStarted {
        doc_id: DocumentId,
        turn_id: TurnId,
        step_number: usize,
        max_steps: usize,
        label: String,
    },
    /// Raw or pre-filtered delta for the active step; filtered incrementally and APPENDED (never replaces!).
    AnswerDelta {
        doc_id: DocumentId,
        turn_id: TurnId,
        raw_chunk: String,
    },
    /// Explicit revision notice when AI intentionally revises a previous draft (never silently deletes!).
    DraftRevisionAppended {
        doc_id: DocumentId,
        turn_id: TurnId,
        heading: String,
        revised_text: String,
    },
    ProgressUpdated {
        doc_id: DocumentId,
        turn_id: TurnId,
        step_number: usize,
        max_steps: usize,
        label: String,
    },
    ActionStarted {
        doc_id: DocumentId,
        turn_id: TurnId,
        step_id: StepId,
        tool_name: String,
        friendly_label: String,
        is_mutation: bool,
    },
    ActionCompleted {
        doc_id: DocumentId,
        turn_id: TurnId,
        step_id: StepId,
        summary: String,
        duration_ms: u64,
        succeeded: bool,
    },
    CitationAdded {
        doc_id: DocumentId,
        turn_id: TurnId,
        citation: ChatCitation,
    },
    Completed {
        doc_id: DocumentId,
        turn_id: TurnId,
        status_badge: Option<String>,
        total_duration_ms: u64,
    },
    Cancelled {
        doc_id: DocumentId,
        turn_id: TurnId,
        total_duration_ms: u64,
    },
    Failed {
        doc_id: DocumentId,
        turn_id: TurnId,
        error_message: String,
        total_duration_ms: u64,
    },
}

/// Isolated chat thread for a single `DocumentId`.
#[derive(Clone, Debug, Default)]
pub struct DocumentChatThread {
    pub messages: Vec<ChatMessage>,
    /// True when the viewport is pinned to the bottom (auto-scroll follows new deltas).
    /// Set to `false` when the user manually scrolls up to read history!
    pub auto_scroll_pinned: bool,
    /// True when new content arrived while `auto_scroll_pinned == false` (shows "Về tin nhắn mới").
    pub has_unread_below: bool,
    /// Active streaming turn ID if a generation is in flight for this document.
    pub active_turn: Option<TurnId>,
}

impl DocumentChatThread {
    pub fn new() -> Self {
        Self {
            messages: Vec::new(),
            auto_scroll_pinned: true,
            has_unread_below: false,
            active_turn: None,
        }
    }

    pub fn message_by_turn_mut(&mut self, turn_id: TurnId) -> Option<&mut ChatMessage> {
        self.messages
            .iter_mut()
            .rev()
            .find(|m| m.role == ChatRole::Assistant && m.turn_id == turn_id)
    }

    pub fn message_by_id_mut(&mut self, message_id: MessageId) -> Option<&mut ChatMessage> {
        self.messages.iter_mut().rev().find(|m| m.message_id == message_id)
    }

    pub fn set_user_scrolled_up(&mut self, scrolled_up: bool) {
        self.auto_scroll_pinned = !scrolled_up;
        if !scrolled_up {
            self.has_unread_below = false;
        }
    }
}

/// Multi-document event-reduced GearAI ChatStore (zero cross-document leakage).
#[derive(Clone, Debug, Default)]
pub struct ChatStore {
    active_doc: Option<DocumentId>,
    threads: HashMap<DocumentId, DocumentChatThread>,
    /// Message IDs that have NOT yet played their one-shot 150ms entrance animation.
    unanimated_messages: HashSet<MessageId>,
}

impl ChatStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_active_document(&mut self, doc_id: DocumentId) {
        self.threads
            .entry(doc_id.clone())
            .or_insert_with(DocumentChatThread::new);
        self.active_doc = Some(doc_id);
    }

    pub fn active_document(&self) -> Option<&DocumentId> {
        self.active_doc.as_ref()
    }

    pub fn thread(&self, doc_id: &DocumentId) -> Option<&DocumentChatThread> {
        self.threads.get(doc_id)
    }

    pub fn thread_mut(&mut self, doc_id: &DocumentId) -> &mut DocumentChatThread {
        self.threads
            .entry(doc_id.clone())
            .or_insert_with(DocumentChatThread::new)
    }

    pub fn active_thread(&self) -> Option<&DocumentChatThread> {
        self.active_doc.as_ref().and_then(|id| self.threads.get(id))
    }

    /// Returns `true` ONLY ONCE when `message_id` is brand new (triggers 150ms entrance animation).
    pub fn take_entrance_animation(&mut self, message_id: MessageId) -> bool {
        self.unanimated_messages.remove(&message_id)
    }

    /// Pure deterministic reducer for all GearAI chat events.
    pub fn reduce(&mut self, event: ChatEvent) {
        match event {
            ChatEvent::UserMessageSubmitted {
                doc_id,
                turn_id,
                message_id,
                text,
                note,
            } => {
                let thread = self.thread_mut(&doc_id);
                thread
                    .messages
                    .push(ChatMessage::new_user(doc_id, turn_id, message_id, text, note));
                thread.auto_scroll_pinned = true;
                thread.has_unread_below = false;
                self.unanimated_messages.insert(message_id);
            }

            ChatEvent::AssistantTurnStarted {
                doc_id,
                turn_id,
                message_id,
                max_steps,
            } => {
                let thread = self.thread_mut(&doc_id);
                thread.active_turn = Some(turn_id);
                thread.messages.push(ChatMessage::new_assistant(
                    doc_id, turn_id, message_id, max_steps,
                ));
                if !thread.auto_scroll_pinned {
                    thread.has_unread_below = true;
                }
                self.unanimated_messages.insert(message_id);
            }

            ChatEvent::StepStarted {
                doc_id,
                turn_id,
                step_number,
                max_steps,
                label,
            } => {
                let thread = self.thread_mut(&doc_id);
                if let Some(msg) = thread.message_by_turn_mut(turn_id) {
                    // Flush trailing visible bytes from prior step, then start new step WITHOUT wiping visible_text!
                    let tail = msg.stream_filter.finish_step();
                    if !tail.is_empty() {
                        msg.visible_text.push_str(&tail);
                        msg.md_cache.update(&msg.visible_text);
                    }
                    msg.stream_filter.begin_next_step();
                    msg.timeline.update_progress(step_number, max_steps, label);
                }
            }

            ChatEvent::AnswerDelta {
                doc_id,
                turn_id,
                raw_chunk,
            } => {
                let thread = self.thread_mut(&doc_id);
                let pinned = thread.auto_scroll_pinned;
                if let Some(msg) = thread.message_by_turn_mut(turn_id) {
                    let clean = msg.stream_filter.push_raw_delta(&raw_chunk);
                    if !clean.is_empty() {
                        msg.visible_text.push_str(&clean);
                        msg.md_cache.update(&msg.visible_text);
                        if !pinned {
                            thread.has_unread_below = true;
                        }
                    }
                }
            }

            ChatEvent::DraftRevisionAppended {
                doc_id,
                turn_id,
                heading,
                revised_text,
            } => {
                let thread = self.thread_mut(&doc_id);
                if let Some(msg) = thread.message_by_turn_mut(turn_id) {
                    if !msg.visible_text.trim().is_empty() {
                        msg.visible_text.push_str("\n\n---\n\n");
                    }
                    msg.visible_text.push_str(&format!("**{heading}**\n\n{revised_text}"));
                    msg.md_cache.update(&msg.visible_text);
                }
            }

            ChatEvent::ProgressUpdated {
                doc_id,
                turn_id,
                step_number,
                max_steps,
                label,
            } => {
                let thread = self.thread_mut(&doc_id);
                if let Some(msg) = thread.message_by_turn_mut(turn_id) {
                    msg.timeline.update_progress(step_number, max_steps, label);
                }
            }

            ChatEvent::ActionStarted {
                doc_id,
                turn_id,
                step_id,
                tool_name,
                friendly_label,
                is_mutation,
            } => {
                let thread = self.thread_mut(&doc_id);
                if let Some(msg) = thread.message_by_turn_mut(turn_id) {
                    msg.timeline
                        .start_action(step_id, tool_name, friendly_label, is_mutation);
                }
            }

            ChatEvent::ActionCompleted {
                doc_id,
                turn_id,
                step_id,
                summary,
                duration_ms,
                succeeded,
            } => {
                let thread = self.thread_mut(&doc_id);
                if let Some(msg) = thread.message_by_turn_mut(turn_id) {
                    msg.timeline
                        .complete_action(step_id, summary, duration_ms, succeeded);
                }
            }

            ChatEvent::CitationAdded {
                doc_id,
                turn_id,
                citation,
            } => {
                let thread = self.thread_mut(&doc_id);
                if let Some(msg) = thread.message_by_turn_mut(turn_id) {
                    if !msg.citations.contains(&citation) {
                        msg.citations.push(citation);
                    }
                }
            }

            ChatEvent::Completed {
                doc_id,
                turn_id,
                status_badge,
                total_duration_ms,
            } => {
                let thread = self.thread_mut(&doc_id);
                if thread.active_turn == Some(turn_id) {
                    thread.active_turn = None;
                }
                if let Some(msg) = thread.message_by_turn_mut(turn_id) {
                    let tail = msg.stream_filter.finish_step();
                    if !tail.is_empty() {
                        msg.visible_text.push_str(&tail);
                        msg.md_cache.update(&msg.visible_text);
                    }
                    msg.status = TurnStatus::Completed;
                    msg.total_duration_ms = total_duration_ms;
                    msg.status_badge = status_badge.or_else(|| Some("Hoàn thành".into()));
                }
            }

            ChatEvent::Cancelled {
                doc_id,
                turn_id,
                total_duration_ms,
            } => {
                let thread = self.thread_mut(&doc_id);
                if thread.active_turn == Some(turn_id) {
                    thread.active_turn = None;
                }
                if let Some(msg) = thread.message_by_turn_mut(turn_id) {
                    // Preserve 100% of already-received `visible_text`!
                    let tail = msg.stream_filter.finish_step();
                    if !tail.is_empty() {
                        msg.visible_text.push_str(&tail);
                        msg.md_cache.update(&msg.visible_text);
                    }
                    msg.timeline.mark_running_cancelled();
                    msg.status = TurnStatus::Cancelled;
                    msg.total_duration_ms = total_duration_ms;
                    msg.status_badge = Some("Đã dừng".into());
                }
            }

            ChatEvent::Failed {
                doc_id,
                turn_id,
                error_message,
                total_duration_ms,
            } => {
                let thread = self.thread_mut(&doc_id);
                if thread.active_turn == Some(turn_id) {
                    thread.active_turn = None;
                }
                if let Some(msg) = thread.message_by_turn_mut(turn_id) {
                    // Preserve 100% of already-received `visible_text` and attach error separately!
                    let tail = msg.stream_filter.finish_step();
                    if !tail.is_empty() {
                        msg.visible_text.push_str(&tail);
                        msg.md_cache.update(&msg.visible_text);
                    }
                    msg.status = TurnStatus::Failed;
                    msg.error_banner = Some(error_message);
                    msg.total_duration_ms = total_duration_ms;
                    msg.status_badge = Some("Lỗi".into());
                }
            }
        }
    }
}
