//! Dedicated Writer AI configuration, adaptive tier, and execution policy.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

/// Writer-specific adaptive intelligence tier.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WriterAdaptiveTier {
    #[default]
    Auto,
    Fast,
    Standard,
    DeepAnalysis,
}

impl WriterAdaptiveTier {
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

    pub fn context_budget_chars(self, base_budget: usize) -> usize {
        match self {
            Self::Fast => (base_budget / 2).max(6_000),
            Self::Standard | Self::Auto => base_budget,
            Self::DeepAnalysis => (base_budget + 8_000).min(36_000),
        }
    }
}

/// Independent runtime configuration owned solely by [`crate::WriterIntelligenceEngine`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriterConfig {
    pub engine_name: String,
    pub model_hint: String,
    pub thinking_mode: bool,
    pub adaptive_tier: WriterAdaptiveTier,
    pub context_budget_chars: usize,
    pub tool_execution_budget: usize,
    pub max_iterations: usize,
    pub timeout_secs: u64,
    pub concise_response: bool,
    /// Explicit user-selected Skill from UI (`None` = Auto-route via Skill Engine).
    #[serde(default)]
    pub selected_skill: Option<crate::skill_engine::SkillId>,
}

impl Default for WriterConfig {
    fn default() -> Self {
        Self {
            engine_name: "GearAI Writer Intelligence".to_string(),
            model_hint: "deepseek-chat".to_string(),
            thinking_mode: false,
            adaptive_tier: WriterAdaptiveTier::Auto,
            context_budget_chars: 22_000,
            tool_execution_budget: 12,
            max_iterations: 8,
            timeout_secs: 90,
            concise_response: false,
            selected_skill: None,
        }
    }
}

/// Writer-only execution & safety policy (completely independent from Spreadsheet policy).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriterExecutionPolicy {
    pub allow_edit: bool,
    pub allow_file_io: bool,
    pub allow_legal_tools: bool,
    pub preserve_unrelated_formatting: bool,
    pub forbid_control_markers: bool,
    pub max_auto_fix_retries: usize,
    pub max_tools_per_step: usize,
    pub denied_tools: HashSet<String>,
}

impl Default for WriterExecutionPolicy {
    fn default() -> Self {
        Self {
            allow_edit: true,
            allow_file_io: false,
            allow_legal_tools: true,
            preserve_unrelated_formatting: true,
            forbid_control_markers: true,
            max_auto_fix_retries: 2,
            max_tools_per_step: 8,
            denied_tools: HashSet::new(),
        }
    }
}
