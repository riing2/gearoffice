//! Dedicated Spreadsheet Conversation Memory.
//!
//! Strictly keyed by `workbook_id` so switching between workbooks or Word tabs preserves each
//! workbook's data schema, previous analyses, matching rules, formula context, operations, and
//! unfinished data tasks — and NEVER mixes with Writer memory.

use std::collections::HashMap;

use gear_ai_transport::{
    WireMessage, fold_vietnamese_ascii, sanitize_wire_response, strip_protocol_blocks,
};

use crate::prompts::SpreadsheetTaskKind;

/// Checks whether `prompt` is a short continuation follow-up (e.g. `"làm đi"`, `"thay thế đi"`).
pub fn is_spreadsheet_continuation_followup(prompt: &str) -> bool {
    let f = fold_vietnamese_ascii(prompt);
    let trimmed = f.trim().trim_matches(|c: char| matches!(c, '.' | '!' | '?' | ',' | ' '));
    if trimmed.is_empty() || trimmed.split_whitespace().count() > 6 {
        return false;
    }
    matches!(
        trimmed,
        "lam di"
            | "thuc hien di"
            | "thuc hien"
            | "thay the di"
            | "copy di"
            | "sao chep di"
            | "chuyen di"
            | "sua di"
            | "chay di"
            | "tiep tuc"
            | "tiep di"
            | "lam tiep"
            | "lam tiep di"
            | "ap dung"
            | "ap dung di"
            | "ok lam di"
            | "ok thuc hien di"
            | "dong y"
            | "bat dau di"
            | "do it"
            | "go ahead"
            | "proceed"
            | "continue"
            | "run it"
    )
}

/// One completed Spreadsheet turn stored in [`SpreadsheetWorkbookSession`].
#[derive(Clone, Debug)]
pub struct SpreadsheetTurnRecord {
    pub user_prompt: String,
    pub task_kind: SpreadsheetTaskKind,
    pub active_sheet: String,
    pub executed_tools: Vec<String>,
    pub executed_summaries: Vec<String>,
    pub affected_ranges: Vec<String>,
    pub modified_workbook: bool,
    pub assistant_excerpt: String,
}

/// Per-workbook Spreadsheet working memory (`workbook_id`-scoped).
#[derive(Clone, Debug, Default)]
pub struct SpreadsheetWorkbookSession {
    pub workbook_id: String,
    pub known_schema_summary: Option<String>,
    pub matching_rules: Vec<String>,
    pub formula_notes: Vec<String>,
    pub unfinished_task: Option<String>,
    pub turns: Vec<SpreadsheetTurnRecord>,
}

/// Isolated conversation memory store owned exclusively by Spreadsheet AI.
#[derive(Clone, Debug, Default)]
pub struct SpreadsheetConversationMemory {
    sessions: HashMap<String, SpreadsheetWorkbookSession>,
    max_turns_per_wb: usize,
}

impl SpreadsheetConversationMemory {
    pub fn new() -> Self {
        Self {
            sessions: HashMap::new(),
            max_turns_per_wb: 12,
        }
    }

    pub fn session(&self, workbook_id: &str) -> Option<&SpreadsheetWorkbookSession> {
        self.sessions.get(workbook_id)
    }

    pub fn clear_workbook(&mut self, workbook_id: &str) {
        self.sessions.remove(workbook_id);
    }

    pub fn tracked_workbook_ids(&self) -> Vec<String> {
        self.sessions.keys().cloned().collect()
    }

    pub fn last_substantive_prompt(&self, workbook_id: &str) -> Option<String> {
        let sess = self.sessions.get(workbook_id)?;
        if let Some(pending) = &sess.unfinished_task
            && !is_spreadsheet_continuation_followup(pending)
        {
            return Some(pending.clone());
        }
        sess.turns
            .iter()
            .rev()
            .find(|t| !is_spreadsheet_continuation_followup(&t.user_prompt))
            .map(|t| t.user_prompt.clone())
    }

    pub fn record_matching_rule(&mut self, workbook_id: &str, rule: impl Into<String>) {
        let entry = self
            .sessions
            .entry(workbook_id.to_string())
            .or_insert_with(|| SpreadsheetWorkbookSession {
                workbook_id: workbook_id.to_string(),
                ..Default::default()
            });
        let r = rule.into();
        if !entry.matching_rules.contains(&r) {
            entry.matching_rules.push(r);
            if entry.matching_rules.len() > 8 {
                entry.matching_rules.remove(0);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_turn(
        &mut self,
        workbook_id: &str,
        active_sheet: &str,
        user_prompt: &str,
        task_kind: SpreadsheetTaskKind,
        executed_tools: Vec<String>,
        executed_summaries: Vec<String>,
        affected_ranges: Vec<String>,
        modified_workbook: bool,
        completed: bool,
        assistant_text: &str,
    ) {
        let entry = self
            .sessions
            .entry(workbook_id.to_string())
            .or_insert_with(|| SpreadsheetWorkbookSession {
                workbook_id: workbook_id.to_string(),
                ..Default::default()
            });
        let (clean_asst, _) = sanitize_wire_response(&strip_protocol_blocks(assistant_text));
        if !completed {
            entry.unfinished_task = Some(user_prompt.trim().chars().take(600).collect());
        } else if modified_workbook {
            entry.unfinished_task = None;
        }
        entry.turns.push(SpreadsheetTurnRecord {
            user_prompt: user_prompt.trim().chars().take(1_600).collect(),
            task_kind,
            active_sheet: active_sheet.to_string(),
            executed_tools,
            executed_summaries,
            affected_ranges,
            modified_workbook,
            assistant_excerpt: clean_asst.trim().chars().take(1_200).collect(),
        });
        let cap = self.max_turns_per_wb.max(4);
        while entry.turns.len() > cap {
            entry.turns.remove(0);
        }
    }

    pub fn to_wire_messages(&self, workbook_id: &str, max_turns: usize) -> Vec<WireMessage> {
        let Some(sess) = self.sessions.get(workbook_id) else {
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
                asst.push_str(&format!(
                    "[Spreadsheet đã thực thi trên `{}`: {}]",
                    t.active_sheet,
                    t.executed_summaries.join("; ")
                ));
                if !t.affected_ranges.is_empty() {
                    asst.push_str(&format!(" (Vùng: {})", t.affected_ranges.join(", ")));
                }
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

    pub fn format_for_prompt(&self, workbook_id: &str) -> String {
        let Some(sess) = self.sessions.get(workbook_id) else {
            return String::new();
        };
        if sess.turns.is_empty() && sess.unfinished_task.is_none() && sess.matching_rules.is_empty() {
            return String::new();
        }
        let mut lines = vec!["=== BỘ NHỚ HỘI THOẠI SPREADSHEET (CHỈ WORKBOOK NÀY) ===".to_string()];
        if !sess.matching_rules.is_empty() {
            lines.push(format!("- Quy tắc đối chiếu đã dùng: {}", sess.matching_rules.join("; ")));
        }
        if let Some(pending) = &sess.unfinished_task {
            lines.push(format!("- Tác vụ dữ liệu đang dang dở: {pending}"));
        }
        for (idx, t) in sess.turns.iter().rev().take(6).rev().enumerate() {
            let mut line = format!(
                "- Lượt {} [Sheet `{}`] | Người dùng: {}",
                idx + 1,
                t.active_sheet,
                t.user_prompt
            );
            if !t.executed_summaries.is_empty() {
                line.push_str(&format!(" | Đã thực hiện: {}", t.executed_summaries.join("; ")));
            }
            if !t.affected_ranges.is_empty() {
                line.push_str(&format!(" | Vùng: {}", t.affected_ranges.join(", ")));
            }
            if !t.assistant_excerpt.is_empty() {
                let short: String = t.assistant_excerpt.chars().take(220).collect();
                line.push_str(&format!(" | Kết quả: {short}"));
            }
            lines.push(line);
        }
        lines.join("\n")
    }
}
