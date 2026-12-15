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
