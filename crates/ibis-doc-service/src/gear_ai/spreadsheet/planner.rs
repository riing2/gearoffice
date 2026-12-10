//! Structured Spreadsheet Analysis Plan Validator (§25).
//!
//! Validates complex analytical / reconciliation / reporting plans against registered
//! [`SpreadsheetToolRegistry`] operators only. Explicitly rejects arbitrary code execution
//! (`python`, `js`, `sql`, `shell`, `eval`) or out-of-scope workbook access.

use serde_json::Value;

use crate::agent::{PermissionPolicy, ToolCallRequest, validate_args_against_schema};
use crate::gear_ai::spreadsheet::tools::SpreadsheetToolRegistry;

/// One validated operator step inside a [`SpreadsheetAnalysisPlan`].
#[derive(Clone, Debug)]
pub struct PlanOperatorStep {
    pub step_id: String,
    pub tool: String,
    pub args: Value,
    pub purpose: String,
}

/// Structured analytical plan for complex multi-step Spreadsheet tasks (§25).
#[derive(Clone, Debug)]
pub struct SpreadsheetAnalysisPlan {
    pub workbook_id: String,
    pub source_sheets: Vec<String>,
    pub output_sheet: Option<String>,
    pub steps: Vec<PlanOperatorStep>,
    pub verification_rules: Vec<String>,
}

impl SpreadsheetAnalysisPlan {
    /// Strictly validates every step in the plan against `registry` and `policy`:
    /// - Rejects empty plans or plans exceeding `max_steps`
    /// - Rejects any non-Spreadsheet tool, unregistered operator, or code/shell execution attempt
    /// - Validates every step's arguments against its JSON Schema
    /// - Rejects cross-workbook `document_id` injection
    pub fn validate(
        &self,
        expected_workbook_id: &str,
        read_only: bool,
        registry: &SpreadsheetToolRegistry,
        policy: &PermissionPolicy,
        max_steps: usize,
    ) -> Result<Vec<ToolCallRequest>, String> {
        if self.workbook_id != expected_workbook_id {
            return Err(format!(
                "Plan workbook_id `{}` does not match active workbook `{expected_workbook_id}`.",
                self.workbook_id
            ));
        }
        if self.steps.is_empty() {
            return Err("SpreadsheetAnalysisPlan must contain at least one operator step.".to_string());
        }
        if self.steps.len() > max_steps {
            return Err(format!(
                "SpreadsheetAnalysisPlan has {} steps, exceeding limit {max_steps}.",
                self.steps.len()
            ));
        }

        let mut validated = Vec::with_capacity(self.steps.len());
        for step in &self.steps {
            let tool = step.tool.trim();
            if !SpreadsheetToolRegistry::is_spreadsheet_domain_tool(tool) {
                return Err(format!(
                    "Operator `{tool}` is forbidden in SpreadsheetAnalysisPlan (only registered Spreadsheet operators are permitted)."
                ));
            }
            let Some(cap) = registry.get_allowed(tool, read_only, policy) else {
                return Err(format!(
                    "Operator `{tool}` is not registered or blocked by security policy."
                ));
            };
            let mut prepared = step.args.clone();
            if let Some(obj) = prepared.as_object_mut() {
                if let Some(explicit_doc) = obj.get("document_id").and_then(Value::as_str)
                    && explicit_doc != expected_workbook_id
                {
                    return Err(format!(
                        "Step `{}` attempted out-of-scope workbook access (`{explicit_doc}`).",
                        step.step_id
                    ));
                }
                if cap
                    .schema
                    .get("properties")
                    .and_then(Value::as_object)
                    .is_some_and(|p| p.contains_key("document_id"))
                {
                    obj.insert("document_id".to_string(), Value::String(expected_workbook_id.to_string()));
                }
            }
            validate_args_against_schema(&cap.schema, &prepared)
                .map_err(|e| format!("Step `{}` (`{tool}`) schema error: {e}", step.step_id))?;

            validated.push(ToolCallRequest {
                call_id: Some(format!("plan_{}", step.step_id)),
                tool: tool.to_string(),
                args: step.args.clone(),
            });
        }
        Ok(validated)
    }
}
