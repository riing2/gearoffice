//! # GearAI Writer Intelligence Engine (`gear-ai-writer`)
//!
//! Completely independent Word / Writer AI subsystem with strict compile-time and runtime isolation:
//! - **ZERO dependency** on `gear-ai-spreadsheet` or any Spreadsheet/Excel logic.
//! - **ZERO dependency** on `ibis-*` engine internals (connects to GearEngine strictly through
//!   the controlled [`port::WriterDocumentPort`] trait without duplicating the Document Engine).
//! - Owns its own System Prompts, Document Context, Conversation Memory, Agent State,
//!   Task Planner, Tool Registry, Execution Policy, Verification Engine, Error Recovery,
//!   and Performance Metrics.

pub mod config;
pub mod context;
pub mod engine;
pub mod memory;
pub mod news_skills;
pub mod planner;
pub mod port;
pub mod prompts;
pub mod recovery;
pub mod skill_engine;
pub mod state;
pub mod tools;
pub mod verify;

pub use config::{WriterAdaptiveTier, WriterConfig, WriterExecutionPolicy};
pub use context::{WriterContextSnapshot, WriterRuntimeEnv};
pub use engine::{WriterIntelligenceEngine, WriterPreparedTurn, WriterTurnOutcome};
pub use memory::{WriterConversationMemory, WriterDocumentSession, WriterTurnRecord};
pub use planner::{WriterTaskPlan, WriterTaskPlanner, WriterTaskStep};
pub use port::WriterDocumentPort;
pub use news_skills::{
    NEWS_CORE_SKILL_MD, NewsBodyItem, NewsCaption, NewsDraft, NewsSkillId, NewsValidationReport,
    compose_news_skill_prompt, select_news_skill, validate_news_draft,
};
pub use prompts::{
    WRITER_CORE_PROMPT, WriterOperationScope, WriterPromptPack, compose_writer_system_prompt,
    compose_writer_system_prompt_with_skill, select_writer_packs,
};
pub use skill_engine::{
    AdminSkillId, EditingSkillId, ResolvedSkillTurn, SkillCategory, SkillId, SkillTokenMetrics,
    WriterIntent, all_skills_combined_chars, estimate_tokens, is_commit_confirmation,
    route_intent_and_skill,
};
pub use recovery::{WriterErrorRecovery, WriterRecoveryAction};
pub use state::{
    WriterActionRecord, WriterActionStatus, WriterAgentState, WriterLifecycleState, WriterPhase,
    WriterTurnMetrics,
};
pub use tools::WriterToolRegistry;
pub use verify::{
    WriterDocumentReviewReport, WriterPostconditionReport, WriterReviewFinding,
    WriterVerificationEngine,
};
