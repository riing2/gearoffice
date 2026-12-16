//! # GearAI Spreadsheet Intelligence Engine (`gear-ai-spreadsheet`)
//!
//! Completely independent Excel / Spreadsheet AI subsystem with strict compile-time and runtime isolation:
//! - **ZERO dependency** on `gear-ai-writer`, legal/Word modules, or `ibis-*` engine internals.
//! - Connects to GearOffice's live Workbook & Calculation Engine strictly through the controlled
//!   [`port::SpreadsheetWorkbookPort`] trait (never duplicates the Calculation Engine).
//! - Owns its own System Prompts, Workbook Context, Conversation Memory, Agent State,
//!   Fast Path & Analysis Plan Planner, Tool Registry, Execution Policy, Verification Engine,
//!   Error Recovery, and Performance Metrics.

pub mod config;
pub mod context;
pub mod engine;
pub mod memory;
pub mod planner;
pub mod port;
pub mod prompts;
pub mod recovery;
pub mod skills_registry;
pub mod state;
pub mod tools;
pub mod verify;

pub use config::{SpreadsheetAdaptiveTier, SpreadsheetConfig, SpreadsheetExecutionPolicy};
pub use context::{SpreadsheetContextSnapshot, SpreadsheetRuntimeEnv, WorksheetMeta};
pub use engine::{SpreadsheetIntelligenceEngine, SpreadsheetPreparedTurn, SpreadsheetTurnOutcome};
pub use memory::{
    SpreadsheetConversationMemory, SpreadsheetTurnRecord, SpreadsheetWorkbookSession,
    is_spreadsheet_continuation_followup,
};
pub use planner::{
    PlanOperatorStep, SpreadsheetAnalysisPlan, SpreadsheetFastPathResolver,
    SpreadsheetTaskPlanner,
};
pub use port::SpreadsheetWorkbookPort;
pub use prompts::{
    SPREADSHEET_CORE_PROMPT, SpreadsheetPromptPack, SpreadsheetTaskKind,
    compose_spreadsheet_system_prompt, select_spreadsheet_packs,
};
pub use recovery::{SpreadsheetErrorRecovery, SpreadsheetRecoveryAction};
pub use skills_registry::{
    A1Cell, A1Range, ComparisonMode, KeepPolicy, NativeSheetCommand, NativeSheetDialog, RowScope,
    SheetExecutionMode, SheetRouteDecision, SheetRoutingContext, col_to_letters,
    parse_a1_cell, parse_a1_range, parse_col_letters, route_spreadsheet_command,
};
pub use state::{
    SpreadsheetActionRecord, SpreadsheetActionStatus, SpreadsheetAgentState,
    SpreadsheetLifecycleState, SpreadsheetPhase, SpreadsheetTurnMetrics,
};
pub use tools::SpreadsheetToolRegistry;
pub use verify::{SpreadsheetPostconditionReport, SpreadsheetVerificationEngine};
