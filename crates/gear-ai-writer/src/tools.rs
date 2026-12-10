//! Dedicated Writer Tool Registry.
//!
//! Strictly permits ONLY Writer (`docx_*`), Writer-scoped legal (`legal_*` when enabled),
//! OS environment (`system_*`), and safe document undo/redo tools.
//! Physically rejects ANY `xlsx_*`, `pptx_*`, `pdf_*`, or arbitrary execution tool.

use std::collections::HashSet;

use gear_ai_transport::{ToolAccess, ToolSchemaSpec};
use serde_json::Value;

use crate::config::WriterExecutionPolicy;

/// Isolated tool registry dedicated exclusively to GearAI Writer Intelligence.
#[derive(Clone, Debug, Default)]
pub struct WriterToolRegistry;

impl WriterToolRegistry {
    pub fn new() -> Self {
        Self
    }

    /// Strict domain allowlist for Writer AI.
    pub fn is_writer_domain_tool(name: &str) -> bool {
        name.starts_with("docx_")
            || name.starts_with("legal_")
            || name.starts_with("system_")
            || matches!(name, "app_undo_document" | "app_redo_document")
    }

    /// Filters a raw catalog from GearEngine down to strictly allowed Writer tools.
    pub fn filter_allowed(
        &self,
        raw_catalog: &[ToolSchemaSpec],
        read_only: bool,
        policy: &WriterExecutionPolicy,
        include_legal: bool,
    ) -> Vec<ToolSchemaSpec> {
        raw_catalog
            .iter()
            .filter(|tool| {
                if !Self::is_writer_domain_tool(&tool.name) {
                    return false;
                }
                if tool.name.starts_with("legal_") && (!include_legal || !policy.allow_legal_tools) {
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

    /// Looks up one specific Writer tool (explicitly returning `None` for any `xlsx_*`/`pptx_*`/`pdf_*`).
    pub fn get_allowed(
        &self,
        raw_catalog: &[ToolSchemaSpec],
        name: &str,
        read_only: bool,
        policy: &WriterExecutionPolicy,
    ) -> Option<ToolSchemaSpec> {
        if !Self::is_writer_domain_tool(name) {
            return None;
        }
        self.filter_allowed(raw_catalog, read_only, policy, policy.allow_legal_tools)
            .into_iter()
            .find(|t| t.name == name)
    }

    /// Renders a compact human/LLM-readable Writer tool catalog for system prompt.
    pub fn compact_catalog_text(
        &self,
        raw_catalog: &[ToolSchemaSpec],
        read_only: bool,
        policy: &WriterExecutionPolicy,
        include_legal: bool,
    ) -> String {
        let caps = self.filter_allowed(raw_catalog, read_only, policy, include_legal);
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

    /// Exports Writer-only native OpenAI / DeepSeek function schemas (strictly zero `xlsx_*`).
    pub fn native_tool_schemas(
        &self,
        raw_catalog: &[ToolSchemaSpec],
        read_only: bool,
        policy: &WriterExecutionPolicy,
        include_legal: bool,
    ) -> Vec<Value> {
        self.filter_allowed(raw_catalog, read_only, policy, include_legal)
            .into_iter()
            .map(|cap| cap.to_deepseek_function_schema())
            .collect()
    }
}
