//! Dedicated Spreadsheet Agent State, Lifecycle, Action Records, and Performance Metrics.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::SpreadsheetAdaptiveTier;
use crate::prompts::SpreadsheetTaskKind;

/// Explicit lifecycle state machine owned strictly by Spreadsheet AI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpreadsheetLifecycleState {
    Understanding,
    FastPathExecuting,
    Reading,
    Planning,
    Executing,
    Verifying,
    Completed,
    Incomplete,
    Failed,
    Cancelled,
}

/// Fine-grained phase indicator for Spreadsheet UI progress reporting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpreadsheetPhase {
    PreparingWorkbookContext,
    RunningFastPath { tool: String },
    WaitingProvider { step: usize, max_steps: usize },
    ReadingSheet { tool: String, step: usize, max_steps: usize },
    MutatingWorkbook { tool: String, step: usize, max_steps: usize },
    VerifyingWorkbook,
    Completed,
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpreadsheetActionStatus {
    Succeeded,
    Failed,
    Blocked,
}

/// Record of one Spreadsheet tool execution inside a turn.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SpreadsheetActionRecord {
    pub step: usize,
    pub tool: String,
    pub is_mutation: bool,
    pub target_worksheet: Option<String>,
    pub target_range: Option<String>,
    pub status: SpreadsheetActionStatus,
    pub summary: String,
    pub result: Value,
    pub error: Option<String>,
}

/// Runtime state pinned to one Spreadsheet turn and one specific `(workbook_id, revision)`.
#[derive(Clone, Debug)]
pub struct SpreadsheetAgentState {
    pub workbook_id: String,
    pub active_sheet: String,
    pub initial_revision: String,
    pub current_revision: String,
    pub initial_sheet_count: usize,
    pub task_kind: SpreadsheetTaskKind,
    pub lifecycle: SpreadsheetLifecycleState,
    pub phase: SpreadsheetPhase,
    pub step_index: usize,
    pub auto_fix_retries: usize,
    pub actions: Vec<SpreadsheetActionRecord>,
    pub warnings: Vec<String>,
}

impl SpreadsheetAgentState {
    pub fn new(
        workbook_id: impl Into<String>,
        active_sheet: impl Into<String>,
        initial_revision: impl Into<String>,
        initial_sheet_count: usize,
        task_kind: SpreadsheetTaskKind,
    ) -> Self {
        let rev = initial_revision.into();
        Self {
            workbook_id: workbook_id.into(),
            active_sheet: active_sheet.into(),
            initial_revision: rev.clone(),
            current_revision: rev,
            initial_sheet_count,
            task_kind,
            lifecycle: SpreadsheetLifecycleState::Understanding,
            phase: SpreadsheetPhase::PreparingWorkbookContext,
            step_index: 0,
            auto_fix_retries: 0,
            actions: Vec::new(),
            warnings: Vec::new(),
        }
    }

    pub fn has_successful_mutation(&self) -> bool {
        self.actions
            .iter()
            .any(|a| a.is_mutation && a.status == SpreadsheetActionStatus::Succeeded)
    }
}

/// Independent telemetry captured on every Spreadsheet AI turn.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpreadsheetTurnMetrics {
    pub resolved_tier: SpreadsheetAdaptiveTier,
    pub used_fast_path: bool,
    pub api_calls: usize,
    pub tool_calls_executed: usize,
    pub rows_processed: usize,
    pub prompt_chars: usize,
    pub tool_schema_count: usize,
    pub estimated_input_tokens: usize,
    pub estimated_output_tokens: usize,
    pub network_latency_ms: u64,
    pub tool_execution_ms: u64,
    pub verification_ms: u64,
    pub total_task_ms: u64,
}

impl SpreadsheetTurnMetrics {
    pub fn estimate_tokens(chars: usize) -> usize {
        if chars == 0 {
            0
        } else {
            (chars * 10).div_ceil(35)
        }
    }
}
