//! Dedicated Writer Agent State, Lifecycle, Action Records, and Performance Metrics.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::WriterAdaptiveTier;
use crate::prompts::WriterOperationScope;

/// Explicit lifecycle state machine owned strictly by Writer AI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WriterLifecycleState {
    Understanding,
    Reading,
    Planning,
    Executing,
    Verifying,
    Completed,
    Incomplete,
    Failed,
    Cancelled,
}

/// Fine-grained phase indicator for Writer UI progress reporting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriterPhase {
    PreparingContext,
    WaitingProvider { step: usize, max_steps: usize },
    ReadingDocument { tool: String, step: usize, max_steps: usize },
    EditingDocument { tool: String, step: usize, max_steps: usize },
    VerifyingQuality,
    Completed,
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WriterActionStatus {
    Succeeded,
    Failed,
    Blocked,
}

/// Record of one Writer tool execution inside a turn.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WriterActionRecord {
    pub step: usize,
    pub tool: String,
    pub is_mutation: bool,
    pub status: WriterActionStatus,
    pub summary: String,
    pub result: Value,
    pub error: Option<String>,
}

/// Runtime state pinned to one Writer turn and one specific `(document_id, revision)`.
#[derive(Clone, Debug)]
pub struct WriterAgentState {
    pub document_id: String,
    pub initial_revision: String,
    pub current_revision: String,
    pub scope: WriterOperationScope,
    pub lifecycle: WriterLifecycleState,
    pub phase: WriterPhase,
    pub step_index: usize,
    pub auto_fix_retries: usize,
    pub actions: Vec<WriterActionRecord>,
    pub warnings: Vec<String>,
}

impl WriterAgentState {
    pub fn new(
        document_id: impl Into<String>,
        initial_revision: impl Into<String>,
        scope: WriterOperationScope,
    ) -> Self {
        let rev = initial_revision.into();
        Self {
            document_id: document_id.into(),
            initial_revision: rev.clone(),
            current_revision: rev,
            scope,
            lifecycle: WriterLifecycleState::Understanding,
            phase: WriterPhase::PreparingContext,
            step_index: 0,
            auto_fix_retries: 0,
            actions: Vec::new(),
            warnings: Vec::new(),
        }
    }

    pub fn has_successful_mutation(&self) -> bool {
        self.actions
            .iter()
            .any(|a| a.is_mutation && a.status == WriterActionStatus::Succeeded)
    }
}

/// Independent telemetry captured on every Writer AI turn.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriterTurnMetrics {
    pub resolved_tier: WriterAdaptiveTier,
    pub api_calls: usize,
    pub tool_calls_executed: usize,
    pub prompt_chars: usize,
    pub tool_schema_count: usize,
    pub estimated_input_tokens: usize,
    pub estimated_output_tokens: usize,
    pub network_latency_ms: u64,
    pub tool_execution_ms: u64,
    pub verification_ms: u64,
    pub total_task_ms: u64,
}

impl WriterTurnMetrics {
    pub fn estimate_tokens(chars: usize) -> usize {
        if chars == 0 {
            0
        } else {
            (chars * 10).div_ceil(35)
        }
    }
}
