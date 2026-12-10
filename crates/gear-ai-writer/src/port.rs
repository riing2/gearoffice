//! Controlled GearEngine interface trait for Writer AI.
//!
//! `gear-ai-writer` NEVER duplicates GearOffice's Word Document Model or Layout Engine.
//! Instead, GearOffice injects an implementation of [`WriterDocumentPort`] backed by the
//! real live `FlowDocument` / `Service` so Writer AI stays 100% decoupled from `ibis-*` crates.

use serde_json::Value;

use gear_ai_transport::{ToolExecutionOutput, ToolSchemaSpec};

use crate::context::WriterContextSnapshot;
use crate::verify::WriterDocumentReviewReport;

/// Controlled bridge between `gear-ai-writer` and GearOffice's live Writer engine.
pub trait WriterDocumentPort {
    /// Stable ID of the active Word document bound to this port.
    fn document_id(&self) -> &str;

    /// Current revision hash/version of the Word document.
    fn document_revision(&self) -> String;

    /// Captures a bounded structured snapshot of the Word document.
    fn capture_context(&self, max_excerpt_chars: usize) -> WriterContextSnapshot;

    /// Returns the raw catalog of tools available from GearEngine; [`crate::WriterToolRegistry`]
    /// filters this strictly to Writer-domain tools (`docx_*`, `legal_*`, `system_*`, undo/redo).
    fn raw_tool_catalog(&self) -> Vec<ToolSchemaSpec>;

    /// Executes a validated Writer-domain tool directly on GearEngine's live Word document.
    fn execute_writer_tool(&mut self, tool_name: &str, args: Value) -> Result<ToolExecutionOutput, String>;

    /// Inspects the real live Word document body for leaked markers, duplicates, spacing, and formatting quality.
    fn review_live_document(&self, user_prompt: Option<&str>) -> WriterDocumentReviewReport;

    /// Checks whether any body paragraph contains forbidden control markers (`[SPLIT_SIGN]`, DSML).
    fn count_leaked_control_markers(&self) -> usize;

    /// Begins an atomic Undo transaction for a multi-step Writer turn.
    fn begin_undo_transaction(&mut self) -> Result<(), String> {
        Ok(())
    }

    /// Commits the atomic Undo transaction.
    fn commit_undo_transaction(&mut self) -> Result<(), String> {
        Ok(())
    }

    /// Rolls back mutations if a multi-step Writer turn fails or is cancelled mid-way.
    fn rollback_undo_transaction(&mut self) -> Result<bool, String> {
        Ok(false)
    }
}
