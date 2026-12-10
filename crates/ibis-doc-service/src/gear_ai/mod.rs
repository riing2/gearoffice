//! GearAI Next Generation — Independent Specialized Intelligence Engines.
//!
//! Architecture:
//! - [`GearAiRouter`]: Automatic document-type router with lazy `OnceLock` initialization
//!   so zero AI engines are loaded at GearOffice startup.
//! - [`writer::WriterIntelligenceEngine`]: Completely independent Writer AI (prompts, context,
//!   tool registry, conversation memory, execution loop, document review & verification).
//! - [`spreadsheet::SpreadsheetIntelligenceEngine`]: Completely independent Spreadsheet AI
//!   (prompts, context, tool registry, conversation memory, Fast Path, analysis planner,
//!   execution loop & workbook verification).
//!
//! Strict Isolation Guarantees:
//! - Writer AI NEVER receives `xlsx_*` tools, workbook context, or Spreadsheet instructions.
//! - Spreadsheet AI NEVER receives `docx_*` / `legal_*` tools, Word prose rules, or Writer memory.
//! - PDF AI is explicitly disabled (`EngineKind::DisabledPdf`) so manual PDF editing is untouched.
//! - Presentation remains on legacy compatibility routing (`EngineKind::PresentationLegacy`).

pub mod ports;
pub mod spreadsheet;
pub mod writer;

/// Strictly isolated standalone crates re-exported for controlled GearEngine integration.
pub use gear_ai_router as isolated_router;
pub use gear_ai_spreadsheet as isolated_spreadsheet;
pub use gear_ai_transport as isolated_transport;
pub use gear_ai_writer as isolated_writer;

use std::sync::OnceLock;

use ibis_formats::Kind;

use self::spreadsheet::SpreadsheetIntelligenceEngine;
use self::writer::WriterIntelligenceEngine;

/// Which specialized AI engine owns a given open document tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EngineKind {
    Writer,
    Spreadsheet,
    PresentationLegacy,
    DisabledPdf,
}

impl EngineKind {
    pub fn from_document_kind(kind: Kind) -> Self {
        match kind {
            Kind::Document => Self::Writer,
            Kind::Workbook => Self::Spreadsheet,
            Kind::Presentation => Self::PresentationLegacy,
            Kind::Pdf => Self::DisabledPdf,
        }
    }

    pub fn display_title(self) -> &'static str {
        match self {
            Self::Writer => "GearAI Writer Intelligence",
            Self::Spreadsheet => "GearAI Spreadsheet Intelligence",
            Self::PresentationLegacy => "GearOffice AI",
            Self::DisabledPdf => "GearOffice PDF (Thủ công)",
        }
    }

    pub fn subtitle_vi(self) -> &'static str {
        match self {
            Self::Writer => "Soạn thảo, biên tập, rà soát thể thức & pháp luật Việt Nam",
            Self::Spreadsheet => "Bảng tính, công thức, thống kê, đối chiếu & xử lý dữ liệu lớn",
            Self::PresentationLegacy => "Tạo, chỉnh sửa, bố cục & ghi chú trực tiếp trên Slide",
            Self::DisabledPdf => "Chỉnh sửa PDF thủ công chuyên sâu (chưa bật AI ở giai đoạn này)",
        }
    }
}

/// Adaptive Intelligence processing tier selected automatically per task complexity (§34).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AdaptiveTier {
    /// Automatic complexity classification based on request intent & document scale.
    #[default]
    Auto,
    /// Deterministic / simple single-step task (Fast Path or single direct tool call).
    Fast,
    /// Ordinary drafting, editing, formatting, or single-sheet analysis.
    Standard,
    /// Complex multi-step analysis, cross-sheet reconciliation, legal review, or long-doc work.
    DeepAnalysis,
}

impl AdaptiveTier {
    pub fn label_vi(self) -> &'static str {
        match self {
            Self::Auto => "Tự động",
            Self::Fast => "Nhanh",
            Self::Standard => "Chuẩn",
            Self::DeepAnalysis => "Phân tích sâu",
        }
    }

    pub fn cycle_next(self) -> Self {
        match self {
            Self::Auto => Self::Fast,
            Self::Fast => Self::Standard,
            Self::Standard => Self::DeepAnalysis,
            Self::DeepAnalysis => Self::Auto,
        }
    }

    pub fn max_steps_for(self, default_steps: usize) -> usize {
        match self {
            Self::Fast => 3,
            Self::Standard | Self::Auto => default_steps,
            Self::DeepAnalysis => default_steps.max(12),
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

/// Independent runtime configuration for either Writer AI or Spreadsheet AI (§33).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpecializedEngineConfig {
    pub engine_name: &'static str,
    pub model_hint: String,
    pub thinking_mode: bool,
    pub adaptive_tier: AdaptiveTier,
    pub context_budget_chars: usize,
    pub tool_execution_budget: usize,
    pub max_iterations: usize,
    pub timeout_secs: u64,
    pub concise_response: bool,
}

impl SpecializedEngineConfig {
    pub fn writer_default() -> Self {
        Self {
            engine_name: "GearAI Writer Intelligence",
            model_hint: "deepseek-chat".to_string(),
            thinking_mode: false,
            adaptive_tier: AdaptiveTier::Auto,
            context_budget_chars: 22_000,
            tool_execution_budget: 12,
            max_iterations: 8,
            timeout_secs: 90,
            concise_response: false,
        }
    }

    pub fn spreadsheet_default() -> Self {
        Self {
            engine_name: "GearAI Spreadsheet Intelligence",
            model_hint: "deepseek-chat".to_string(),
            thinking_mode: false,
            adaptive_tier: AdaptiveTier::Auto,
            context_budget_chars: 18_000,
            tool_execution_budget: 14,
            max_iterations: 8,
            timeout_secs: 90,
            concise_response: true,
        }
    }
}

/// Real measured execution & efficiency metrics captured on every AI turn (§37).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AiTurnMetrics {
    pub engine: Option<EngineKind>,
    pub resolved_tier: AdaptiveTier,
    pub used_fast_path: bool,
    pub api_calls: usize,
    pub tool_calls_executed: usize,
    pub prompt_chars: usize,
    pub tool_schema_count: usize,
    pub estimated_input_tokens: usize,
    pub estimated_output_tokens: usize,
    pub network_latency_ms: u64,
    pub time_to_first_response_ms: u64,
    pub tool_execution_ms: u64,
    pub verification_ms: u64,
    pub total_task_ms: u64,
}

impl AiTurnMetrics {
    /// Conservative UTF-8 token estimator (~3.5 chars/token for Vietnamese + JSON).
    pub fn estimate_tokens(chars: usize) -> usize {
        if chars == 0 {
            0
        } else {
            (chars * 10).div_ceil(35)
        }
    }
}

/// Automatic Document Router with lazy `OnceLock` initialization (§3 & §37).
/// Neither Writer Intelligence nor Spreadsheet Intelligence is constructed until first use.
pub struct GearAiRouter {
    writer: OnceLock<WriterIntelligenceEngine>,
    spreadsheet: OnceLock<SpreadsheetIntelligenceEngine>,
}

static GLOBAL_ROUTER: OnceLock<GearAiRouter> = OnceLock::new();

impl GearAiRouter {
    /// Global lazily-initialized router (O(1), zero allocation at GearOffice startup).
    pub fn global() -> &'static Self {
        GLOBAL_ROUTER.get_or_init(Self::new)
    }

    /// Construct a fresh isolated router instance (ideal for deterministic tests).
    pub fn new() -> Self {
        Self {
            writer: OnceLock::new(),
            spreadsheet: OnceLock::new(),
        }
    }

    /// Classify which specialized engine handles `kind`.
    pub fn route(&self, kind: Kind) -> EngineKind {
        EngineKind::from_document_kind(kind)
    }

    /// Lazily initialize and borrow the independent **Writer Intelligence Engine**.
    pub fn writer(&self) -> &WriterIntelligenceEngine {
        self.writer.get_or_init(WriterIntelligenceEngine::new)
    }

    /// Lazily initialize and borrow the independent **Spreadsheet Intelligence Engine**.
    pub fn spreadsheet(&self) -> &SpreadsheetIntelligenceEngine {
        self.spreadsheet.get_or_init(SpreadsheetIntelligenceEngine::new)
    }

    /// Returns true if Writer Engine has already been initialized on demand.
    pub fn is_writer_initialized(&self) -> bool {
        self.writer.get().is_some()
    }

    /// Returns true if Spreadsheet Engine has already been initialized on demand.
    pub fn is_spreadsheet_initialized(&self) -> bool {
        self.spreadsheet.get().is_some()
    }
}

impl Default for GearAiRouter {
    fn default() -> Self {
        Self::new()
    }
}
