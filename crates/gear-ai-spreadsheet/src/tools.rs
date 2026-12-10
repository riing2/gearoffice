//! Dedicated Spreadsheet Tool Registry.
//!
//! Strictly permits ONLY Spreadsheet (`xlsx_*`), OS clock (`system_*`), and safe workbook undo/redo.
//! Physically rejects ANY `docx_*`, `legal_*`, `pptx_*`, `pdf_*`, or arbitrary execution tool.

use std::collections::HashSet;

use gear_ai_transport::{ToolAccess, ToolSchemaSpec};
use serde_json::Value;

use crate::config::SpreadsheetExecutionPolicy;

/// Isolated tool registry dedicated exclusively to GearAI Spreadsheet Intelligence.
#[derive(Clone, Debug, Default)]
pub struct SpreadsheetToolRegistry;

impl SpreadsheetToolRegistry {
    pub fn new() -> Self {
        Self
    }

    /// Strict domain allowlist for Spreadsheet AI.
    pub fn is_spreadsheet_domain_tool(name: &str) -> bool {
        name.starts_with("xlsx_")
            || name.starts_with("system_")
            || matches!(name, "app_undo_document" | "app_redo_document")
    }

    /// Filters a raw catalog from GearEngine down to strictly allowed Spreadsheet tools.
    pub fn filter_allowed(
        &self,
        raw_catalog: &[ToolSchemaSpec],
        read_only: bool,
        policy: &SpreadsheetExecutionPolicy,
    ) -> Vec<ToolSchemaSpec> {
        raw_catalog
            .iter()
            .filter(|tool| {
                if !Self::is_spreadsheet_domain_tool(&tool.name) {
                    return false;
                }
                if policy.denied_tools.contains(&tool.name) {
                    return false;
                }
                match tool.access {
                    ToolAccess::Read => true,
                    ToolAccess::Edit => !read_only && policy.allow_edit,
                    ToolAccess::File => policy.allow_file_io,
                }
            })
            .cloned()
            .collect()
    }

    /// Looks up one specific Spreadsheet tool (explicitly returning `None` for any `docx_*`/`legal_*`/`pptx_*`).
    pub fn get_allowed(
        &self,
        raw_catalog: &[ToolSchemaSpec],
        name: &str,
        read_only: bool,
        policy: &SpreadsheetExecutionPolicy,
    ) -> Option<ToolSchemaSpec> {
        if !Self::is_spreadsheet_domain_tool(name) {
            return None;
        }
        self.filter_allowed(raw_catalog, read_only, policy)
            .into_iter()
            .find(|t| t.name == name)
    }

    /// Compact Spreadsheet tool catalog for Spreadsheet System Prompt.
    pub fn compact_catalog_text(
        &self,
        raw_catalog: &[ToolSchemaSpec],
        read_only: bool,
        policy: &SpreadsheetExecutionPolicy,
    ) -> String {
        let caps = self.filter_allowed(raw_catalog, read_only, policy);
        let mut lines = Vec::with_capacity(caps.len());
        for cap in caps {
            let tag = match cap.access {
                ToolAccess::Read => "READ",
                ToolAccess::Edit => "EDIT",
                ToolAccess::File => "FILE",
            };
            let req: HashSet<&str> = cap
                .schema
                .get("required")
                .and_then(Value::as_array)
                .map(|arr| arr.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let params: Vec<String> = cap
                .schema
                .get("properties")
                .and_then(Value::as_object)
                .map(|obj| {
                    obj.iter()
                        .filter(|(k, _)| !matches!(k.as_str(), "document_id" | "expected_revision"))
                        .map(|(k, v)| {
                            let star = if req.contains(k.as_str()) { "*" } else { "" };
                            if let Some(en) = v.get("enum").and_then(Value::as_array) {
                                let vals: Vec<&str> = en.iter().filter_map(Value::as_str).collect();
                                if !vals.is_empty() && vals.len() <= 6 {
                                    return format!("{k}{star}:{}", vals.join("|"));
                                }
                            }
                            format!("{k}{star}")
                        })
                        .collect()
                })
                .unwrap_or_default();
            let short_desc: String = cap
                .description
                .split('.')
                .next()
                .unwrap_or(&cap.description)
                .chars()
                .take(110)
                .collect();
            lines.push(format!("- `{}` [{}]({}): {}", cap.name, tag, params.join(", "), short_desc));
        }
        lines.join("\n")
    }

    /// Exports Spreadsheet-only native OpenAI / DeepSeek function schemas (strictly ZERO `docx_*`/`legal_*`).
    pub fn native_tool_schemas(
        &self,
        raw_catalog: &[ToolSchemaSpec],
        read_only: bool,
        policy: &SpreadsheetExecutionPolicy,
    ) -> Vec<Value> {
        self.filter_allowed(raw_catalog, read_only, policy)
            .into_iter()
            .map(|cap| cap.to_deepseek_function_schema())
            .collect()
    }
}
