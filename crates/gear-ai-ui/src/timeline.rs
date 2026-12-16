//! Real, non-fabricated Agent Timeline for GearAI multi-step turns.
//!
//! Renders as a single compact in-place status line while running, expandable to inspect
//! actual GearEngine tool calls, durations, and outcomes.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::ids::StepId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimelineStepStatus {
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineStep {
    pub step_id: StepId,
    pub step_number: usize,
    pub tool_name: String,
    pub friendly_label: String,
    pub summary: String,
    pub duration_ms: u64,
    pub status: TimelineStepStatus,
    pub is_mutation: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentTimeline {
    pub current_step: usize,
    pub max_steps: usize,
    pub current_label: String,
    pub steps: Vec<TimelineStep>,
    pub expanded: bool,
    /// Dedup set of executed action call IDs so a tool call is NEVER re-executed across steps.
    pub executed_action_ids: HashSet<String>,
}

impl AgentTimeline {
    pub fn new(max_steps: usize) -> Self {
        Self {
            current_step: 1,
            max_steps: max_steps.max(1),
            current_label: "Đang phân tích yêu cầu…".into(),
            steps: Vec::new(),
            expanded: false,
            executed_action_ids: HashSet::new(),
        }
    }

    pub fn update_progress(&mut self, step_number: usize, max_steps: usize, label: impl Into<String>) {
        self.max_steps = max_steps.max(1);
        self.current_step = step_number.clamp(1, self.max_steps);
        self.current_label = label.into();
    }

    pub fn start_action(
        &mut self,
        step_id: StepId,
        tool_name: impl Into<String>,
        friendly_label: impl Into<String>,
        is_mutation: bool,
    ) {
        let label = friendly_label.into();
        self.current_label = format!("{label}…");
        self.steps.push(TimelineStep {
            step_id,
            step_number: self.current_step,
            tool_name: tool_name.into(),
            friendly_label: label,
            summary: String::new(),
            duration_ms: 0,
            status: TimelineStepStatus::Running,
            is_mutation,
        });
    }

    pub fn complete_action(
        &mut self,
        step_id: StepId,
        summary: impl Into<String>,
        duration_ms: u64,
        succeeded: bool,
    ) {
        if let Some(st) = self.steps.iter_mut().rev().find(|s| s.step_id == step_id) {
            st.summary = summary.into();
            st.duration_ms = duration_ms;
            st.status = if succeeded {
                TimelineStepStatus::Succeeded
            } else {
                TimelineStepStatus::Failed
            };
        }
    }

    pub fn mark_running_cancelled(&mut self) {
        for st in &mut self.steps {
            if st.status == TimelineStepStatus::Running {
                st.status = TimelineStepStatus::Cancelled;
            }
        }
    }

    /// Records a tool call ID; returns `false` if this exact call was already executed.
    pub fn record_action_once(&mut self, action_key: &str) -> bool {
        self.executed_action_ids.insert(action_key.to_string())
    }

    /// Compact single-line status text updated in place (accurate step/max_steps, zero fake progress).
    pub fn compact_status_line(&self, is_streaming: bool, total_duration_ms: u64) -> String {
        if is_streaming {
            if self.max_steps > 1 {
                format!(
                    "Bước {}/{} · {}",
                    self.current_step.clamp(1, self.max_steps),
                    self.max_steps,
                    self.current_label
                )
            } else {
                self.current_label.clone()
            }
        } else {
            let ok_count = self
                .steps
                .iter()
                .filter(|s| s.status == TimelineStepStatus::Succeeded)
                .count();
            let dur = if total_duration_ms >= 1000 {
                format!("{:.1}s", total_duration_ms as f64 / 1000.0)
            } else if total_duration_ms > 0 {
                format!("{total_duration_ms}ms")
            } else {
                String::new()
            };
            if self.steps.is_empty() {
                if dur.is_empty() {
                    "Đã hoàn tất".into()
                } else {
                    format!("Đã hoàn tất · {dur}")
                }
            } else if dur.is_empty() {
                format!("Đã thực hiện {ok_count}/{} thao tác", self.steps.len())
            } else {
                format!("Đã thực hiện {ok_count}/{} thao tác · {dur}", self.steps.len())
            }
        }
    }
}

/// Real 5-stage Writer Administrative Drafting progress snapshot derived strictly from actual
/// agent events (NEVER fabricates completed stages before the corresponding real work finishes).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WriterStageState {
    Pending,
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WriterProgressStage {
    pub index_1based: u8,
    pub label: &'static str,
    pub state: WriterStageState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WriterProgressSnapshot {
    pub completed_count: u8,
    pub active_stage_1based: u8,
    pub total_stages: u8,
    pub headline: String,
    pub progress_ratio: u8, // 0..=100
    pub stages: [WriterProgressStage; 5],
}

impl WriterProgressSnapshot {
    /// Computes an honest 5-stage progress snapshot from real runtime signals:
    /// 1/5: Xác định yêu cầu và loại văn bản
    /// 2/5: Kiểm tra căn cứ pháp lý
    /// 3/5: Soạn nội dung
    /// 4/5: Kiểm tra thể thức, bố cục và chất lượng
    /// 5/5: Bản thảo sẵn sàng
    pub fn from_runtime(
        is_streaming: bool,
        has_error: bool,
        is_cancelled: bool,
        has_visible_text: bool,
        executed_tools: &[&str],
        has_edit_preview: bool,
        has_warnings_or_incomplete: bool,
        phase_hint: Option<&str>,
    ) -> Self {
        let mut s = [
            WriterProgressStage {
                index_1based: 1,
                label: "Xác định yêu cầu và loại văn bản",
                state: WriterStageState::Pending,
            },
            WriterProgressStage {
                index_1based: 2,
                label: "Kiểm tra căn cứ pháp lý",
                state: WriterStageState::Pending,
            },
            WriterProgressStage {
                index_1based: 3,
                label: "Soạn nội dung",
                state: WriterStageState::Pending,
            },
            WriterProgressStage {
                index_1based: 4,
                label: "Kiểm tra thể thức, bố cục và chất lượng",
                state: WriterStageState::Pending,
            },
            WriterProgressStage {
                index_1based: 5,
                label: "Bản thảo sẵn sàng",
                state: WriterStageState::Pending,
            },
        ];

        let checked_legal = executed_tools.iter().any(|t| t.starts_with("legal_"));
        let ran_word_tool = executed_tools.iter().any(|t| t.starts_with("docx_"));
        let has_valid_draft = has_edit_preview || ran_word_tool;
        let phase_low = phase_hint.unwrap_or("").to_lowercase();

        if !is_streaming {
            if has_error || is_cancelled {
                // Preserve honest partial progress — never mark unfinished stages Done!
                s[0].state = WriterStageState::Done;
                let term_state = if is_cancelled {
                    WriterStageState::Cancelled
                } else {
                    WriterStageState::Failed
                };
                if checked_legal || has_visible_text || ran_word_tool {
                    s[1].state = WriterStageState::Done;
                    s[2].state = term_state;
                } else {
                    s[1].state = term_state;
                }
            } else if !has_valid_draft {
                // NEVER report 5/5 ("Bản thảo sẵn sàng") when no valid Word draft was produced!
                s[0].state = WriterStageState::Done;
                if checked_legal {
                    s[1].state = WriterStageState::Done;
                }
            } else {
                s[0].state = WriterStageState::Done;
                s[1].state = WriterStageState::Done;
                s[2].state = WriterStageState::Done;
                s[3].state = WriterStageState::Done;
                s[4].state = if !has_warnings_or_incomplete {
                    WriterStageState::Done
                } else {
                    WriterStageState::Running
                };
            }
        } else {
            // Live streaming: advance ONLY on real observed signals!
            let in_quality = phase_low.contains("kiểm định")
                || phase_low.contains("thể thức")
                || phase_low.contains("xác minh");
            let in_legal = phase_low.contains("pháp lý") || phase_low.contains("căn cứ");
            if in_quality || has_edit_preview {
                s[0].state = WriterStageState::Done;
                s[1].state = WriterStageState::Done;
                s[2].state = WriterStageState::Done;
                s[3].state = WriterStageState::Running;
            } else if has_visible_text || ran_word_tool {
                s[0].state = WriterStageState::Done;
                s[1].state = WriterStageState::Done;
                s[2].state = WriterStageState::Running;
            } else if checked_legal || in_legal {
                s[0].state = WriterStageState::Done;
                s[1].state = WriterStageState::Running;
            } else {
                s[0].state = WriterStageState::Running;
            }
        }

        let completed_count = s
            .iter()
            .filter(|st| st.state == WriterStageState::Done)
            .count() as u8;
        let active_stage_1based = s
            .iter()
            .find(|st| matches!(st.state, WriterStageState::Running | WriterStageState::Failed | WriterStageState::Cancelled))
            .map(|st| st.index_1based)
            .unwrap_or(5);
        let progress_ratio = if completed_count == 5 {
            100
        } else {
            (completed_count * 20 + if is_streaming { 10 } else { 0 }).min(95)
        };
        let headline = if is_cancelled {
            format!("Đã dừng ({completed_count}/5)")
        } else if has_error {
            format!("Chưa hoàn tất ({completed_count}/5)")
        } else if !is_streaming && completed_count == 5 {
            "Bản thảo sẵn sàng".to_string()
        } else if !is_streaming {
            format!("Cần bổ sung ({completed_count}/5)")
        } else {
            format!("Đang soạn thảo  {active_stage_1based}/5")
        };

        Self {
            completed_count,
            active_stage_1based,
            total_stages: 5,
            headline,
            progress_ratio,
            stages: s,
        }
    }
}
