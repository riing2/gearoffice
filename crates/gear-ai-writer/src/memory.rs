//! Dedicated Writer Conversation Memory.
//!
//! Strictly keyed by `document_id` so switching between Word documents preserves each document's
//! writing preferences, structure, previous edits, unfinished writing tasks, and administrative
//! context — and NEVER mixes with Spreadsheet memory.

use std::collections::HashMap;

use gear_ai_transport::{WireMessage, sanitize_wire_response, strip_protocol_blocks};

use crate::prompts::WriterOperationScope;

/// One completed Writer turn stored in [`WriterDocumentSession`].
#[derive(Clone, Debug)]
pub struct WriterTurnRecord {
    pub user_prompt: String,
    pub scope: WriterOperationScope,
    pub executed_tools: Vec<String>,
    pub executed_summaries: Vec<String>,
    pub modified_document: bool,
    pub assistant_excerpt: String,
}

/// Per-document Writer working memory (`document_id`-scoped).
#[derive(Clone, Debug, Default)]
pub struct WriterDocumentSession {
    pub document_id: String,
    pub writing_style_pref: Option<String>,
    pub administrative_context: Option<String>,
    pub unfinished_task: Option<String>,
    pub turns: Vec<WriterTurnRecord>,
}

/// Isolated conversation memory store owned exclusively by Writer AI.
#[derive(Clone, Debug, Default)]
pub struct WriterConversationMemory {
    sessions: HashMap<String, WriterDocumentSession>,
    max_turns_per_doc: usize,
}

impl WriterConversationMemory {
    pub fn new() -> Self {
        Self {
            sessions: HashMap::new(),
            max_turns_per_doc: 12,
        }
    }

    pub fn session(&self, document_id: &str) -> Option<&WriterDocumentSession> {
        self.sessions.get(document_id)
    }

    pub fn clear_document(&mut self, document_id: &str) {
        self.sessions.remove(document_id);
    }

    pub fn tracked_document_ids(&self) -> Vec<String> {
        self.sessions.keys().cloned().collect()
    }

    pub fn set_writing_preferences(
        &mut self,
        document_id: &str,
        style_pref: Option<String>,
        admin_ctx: Option<String>,
    ) {
        let entry = self
            .sessions
            .entry(document_id.to_string())
            .or_insert_with(|| WriterDocumentSession {
                document_id: document_id.to_string(),
                ..Default::default()
            });
        if style_pref.is_some() {
            entry.writing_style_pref = style_pref;
        }
        if admin_ctx.is_some() {
            entry.administrative_context = admin_ctx;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_turn(
        &mut self,
        document_id: &str,
        user_prompt: &str,
        scope: WriterOperationScope,
        executed_tools: Vec<String>,
        executed_summaries: Vec<String>,
        modified_document: bool,
        completed: bool,
        assistant_text: &str,
    ) {
        let entry = self
            .sessions
            .entry(document_id.to_string())
            .or_insert_with(|| WriterDocumentSession {
                document_id: document_id.to_string(),
                ..Default::default()
            });
        let (clean_asst, _) = sanitize_wire_response(&strip_protocol_blocks(assistant_text));
        if !completed {
            entry.unfinished_task = Some(user_prompt.trim().chars().take(600).collect());
        } else if modified_document {
            entry.unfinished_task = None;
        }
        entry.turns.push(WriterTurnRecord {
            user_prompt: user_prompt.trim().chars().take(1_600).collect(),
            scope,
            executed_tools,
            executed_summaries,
            modified_document,
            assistant_excerpt: clean_asst.trim().chars().take(1_200).collect(),
        });
        let cap = self.max_turns_per_doc.max(4);
        while entry.turns.len() > cap {
            entry.turns.remove(0);
        }
    }

    /// Serializes recent turns for `document_id` into clean wire messages.
    pub fn to_wire_messages(&self, document_id: &str, max_turns: usize) -> Vec<WireMessage> {
        let Some(sess) = self.sessions.get(document_id) else {
            return Vec::new();
        };
        if sess.turns.is_empty() || max_turns == 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        let start = sess.turns.len().saturating_sub(max_turns);
        for t in &sess.turns[start..] {
            if !t.user_prompt.is_empty() {
                out.push(WireMessage {
                    role: "user".to_string(),
                    content: t.user_prompt.clone(),
                });
            }
            let mut asst = String::new();
            if !t.executed_summaries.is_empty() {
                asst.push_str(&format!("[Writer đã thực thi: {}]", t.executed_summaries.join("; ")));
                if !t.assistant_excerpt.is_empty() {
                    asst.push('\n');
                }
            }
            asst.push_str(&t.assistant_excerpt);
            if !asst.trim().is_empty() {
                out.push(WireMessage {
                    role: "assistant".to_string(),
                    content: asst,
                });
            }
        }
        out
    }

    /// Formats Writer-specific memory context for `document_id` (zero cross-document bleed).
    pub fn format_for_prompt(&self, document_id: &str) -> String {
        let Some(sess) = self.sessions.get(document_id) else {
            return String::new();
        };
        if sess.turns.is_empty() && sess.unfinished_task.is_none() && sess.writing_style_pref.is_none() {
            return String::new();
        }
        let mut lines = vec!["=== BỘ NHỚ HỘI THOẠI WRITER (CHỈ TÀI LIỆU NÀY) ===".to_string()];
        if let Some(style) = &sess.writing_style_pref {
            lines.push(format!("- Văn phong ưu tiên: {style}"));
        }
        if let Some(admin) = &sess.administrative_context {
            lines.push(format!("- Ngữ cảnh cơ quan/hành chính: {admin}"));
        }
        if let Some(pending) = &sess.unfinished_task {
            lines.push(format!("- Tác vụ soạn thảo đang dang dở: {pending}"));
        }
        for (idx, t) in sess.turns.iter().rev().take(6).rev().enumerate() {
            let mut line = format!("- Lượt {} | Người dùng: {}", idx + 1, t.user_prompt);
            if !t.executed_summaries.is_empty() {
                line.push_str(&format!(" | Đã thực hiện: {}", t.executed_summaries.join("; ")));
            }
            if !t.assistant_excerpt.is_empty() {
                let short: String = t.assistant_excerpt.chars().take(220).collect();
                line.push_str(&format!(" | Phản hồi: {short}"));
            }
            lines.push(line);
        }
        lines.join("\n")
    }
}
