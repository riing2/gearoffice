//! Controlled GearEngine interface trait for Spreadsheet AI.
//!
//! `gear-ai-spreadsheet` NEVER duplicates GearOffice's Calculation Engine or Workbook Model.
//! GearOffice injects an implementation of [`SpreadsheetWorkbookPort`] backed by the real live
//! `Service` / `ibis-calc` / `ibis-doc-model` so Spreadsheet AI stays 100% decoupled from `ibis-*`.

use serde_json::Value;

use gear_ai_transport::{ToolExecutionOutput, ToolSchemaSpec};

use crate::context::SpreadsheetContextSnapshot;

/// Controlled bridge between `gear-ai-spreadsheet` and GearOffice's live Workbook & Calculation Engine.
pub trait SpreadsheetWorkbookPort {
    /// Stable ID of the active Excel workbook bound to this port.
    fn workbook_id(&self) -> &str;

    /// Current revision hash/version of the workbook.
    fn workbook_revision(&self) -> String;

    /// Total number of worksheets currently in the workbook (including hidden/veryHidden).
    fn worksheet_count(&self) -> usize;

    /// Captures a complete structural workbook snapshot across all worksheets.
    fn capture_context(&self) -> SpreadsheetContextSnapshot;

    /// Returns the raw catalog of tools available from GearEngine; [`crate::SpreadsheetToolRegistry`]
    /// filters this strictly to Spreadsheet-domain tools (`xlsx_*`, `system_*`, undo/redo).
    fn raw_tool_catalog(&self) -> Vec<ToolSchemaSpec>;

    /// Executes a validated Spreadsheet-domain tool directly on GearEngine's live workbook.
    fn execute_spreadsheet_tool(
        &mut self,
        tool_name: &str,
        args: Value,
    ) -> Result<ToolExecutionOutput, String>;

    /// Counts live formula error cells (`#REF!`, `#DIV/0!`, `#VALUE!`, `#NAME?`, etc.) on `sheet_name`.
    fn count_sheet_formula_errors(&self, sheet_name: &str) -> usize;

    /// Begins an atomic Undo transaction for a bulk/multi-step Spreadsheet turn.
    fn begin_undo_transaction(&mut self) -> Result<(), String> {
        Ok(())
    }

    /// Commits the atomic Undo transaction.
    fn commit_undo_transaction(&mut self) -> Result<(), String> {
        Ok(())
    }

    /// Rolls back workbook changes if a batch/multi-step turn fails or is cancelled mid-way.
    fn rollback_undo_transaction(&mut self) -> Result<bool, String> {
        Ok(false)
    }
}
