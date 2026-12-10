//! Dedicated Spreadsheet AI configuration, adaptive tier, and execution policy.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

/// Spreadsheet-specific adaptive intelligence tier.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpreadsheetAdaptiveTier {
    #[default]
    Auto,
    Fast,
    Standard,
    DeepAnalysis,
}

impl SpreadsheetAdaptiveTier {
    pub fn label_vi(self) -> &'static str {
        match self {
            Self::Auto => "Tự động",
            Self::Fast => "Nhanh",
            Self::Standard => "Chuẩn",
            Self::DeepAnalysis => "Phân tích sâu",
        }
    }

    pub fn max_iterations_for(self, base: usize) -> usize {
        match self {
            Self::Fast => 3,
            Self::Standard | Self::Auto => base,
            Self::DeepAnalysis => base.max(12),
        }
    }
}

/// Independent runtime configuration owned solely by [`crate::SpreadsheetIntelligenceEngine`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpreadsheetConfig {
    pub engine_name: String,
    pub model_hint: String,
    pub thinking_mode: bool,
    pub adaptive_tier: SpreadsheetAdaptiveTier,
    pub context_budget_chars: usize,
    pub tool_execution_budget: usize,
    pub max_iterations: usize,
    pub timeout_secs: u64,
    pub concise_response: bool,
}

impl Default for SpreadsheetConfig {
    fn default() -> Self {
        Self {
            engine_name: "GearAI Spreadsheet Intelligence".to_string(),
            model_hint: "deepseek-chat".to_string(),
            thinking_mode: false,
            adaptive_tier: SpreadsheetAdaptiveTier::Auto,
            context_budget_chars: 18_000,
            tool_execution_budget: 14,
            max_iterations: 8,
            timeout_secs: 90,
            concise_response: true,
        }
    }
}

/// Spreadsheet-only execution & data-integrity policy (completely independent from Writer policy).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpreadsheetExecutionPolicy {
    pub allow_edit: bool,
    pub allow_file_io: bool,
    pub enable_fast_path: bool,
    pub preserve_formulas: bool,
    pub preserve_leading_zero_ids_as_text: bool,
    pub protect_worksheet_count: bool,
    pub max_auto_fix_retries: usize,
    pub max_tools_per_step: usize,
    pub denied_tools: HashSet<String>,
}

impl Default for SpreadsheetExecutionPolicy {
    fn default() -> Self {
        Self {
            allow_edit: true,
            allow_file_io: false,
            enable_fast_path: true,
            preserve_formulas: true,
            preserve_leading_zero_ids_as_text: true,
            protect_worksheet_count: true,
            max_auto_fix_retries: 2,
            max_tools_per_step: 10,
            denied_tools: HashSet::new(),
        }
    }
}
