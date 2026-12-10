//! Dedicated Spreadsheet Tool Registry (§2, §17 & §41).
//!
//! Strictly exposes ONLY Spreadsheet (`xlsx_*`), OS clock (`system_*`), and safe workbook undo/redo tools.
//! Physically incapable of exposing ANY `docx_*`, `legal_*`, or `pptx_*` tool to Spreadsheet AI!

use std::collections::HashSet;

use serde_json::{Value, json};

use crate::agent::{CapabilityDescriptor, PermissionPolicy};
use crate::catalog::{Access, catalog};
use ibis_formats::Kind;

/// Isolated tool registry dedicated exclusively to GearAI Spreadsheet Intelligence.
#[derive(Clone, Debug, Default)]
pub struct SpreadsheetToolRegistry;

impl SpreadsheetToolRegistry {
    pub fn new() -> Self {
        Self
    }

    /// Returns `true` iff `name` belongs strictly to the Spreadsheet AI domain.
    pub fn is_spreadsheet_domain_tool(name: &str) -> bool {
        name.starts_with("xlsx_")
            || name.starts_with("system_")
            || matches!(name, "app_undo_document" | "app_redo_document")
    }

    /// Discover all allowed Spreadsheet tools (strictly ZERO `docx_*`, `legal_*`, or `pptx_*` tools).
    pub fn discover(&self, read_only: bool, policy: &PermissionPolicy) -> Vec<CapabilityDescriptor> {
        let mut out = Vec::new();
        for tool in catalog() {
            if !Self::is_spreadsheet_domain_tool(tool.name) {
                continue;
            }
            if policy.denied_tools.contains(tool.name) {
                continue;
            }
            match tool.access {
                Access::Read => {}
                Access::Edit if read_only || !policy.allow_edit => continue,
                Access::File if !policy.allow_file_io => continue,
                _ => {}
            }
            out.push(CapabilityDescriptor {
                name: tool.name.to_string(),
                description: tool.description.to_string(),
                access: tool.access,
                returns_content: tool.returns_content,
                supported_kinds: vec![Kind::Workbook],
                undo_supported: tool.access == Access::Edit,
                schema: (tool.schema)(),
            });
        }
        out
    }

    pub fn get_allowed(
        &self,
        name: &str,
        read_only: bool,
        policy: &PermissionPolicy,
    ) -> Option<CapabilityDescriptor> {
        if !Self::is_spreadsheet_domain_tool(name) {
            return None;
        }
        self.discover(read_only, policy)
            .into_iter()
            .find(|c| c.name == name)
    }

    /// Compact Spreadsheet tool catalog with inline parameter enums & required markers
    /// (excludes `document_id`, `expected_revision`, and meta-discovery tools).
    pub fn compact_catalog_text(&self, read_only: bool, policy: &PermissionPolicy) -> String {
        let caps = self.discover(read_only, policy);
        let mut lines = Vec::with_capacity(caps.len());
        for cap in caps {
            let tag = match cap.access {
                Access::Read => "READ",
                Access::Edit => "EDIT",
                Access::File => "FILE",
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

    /// Exports OpenAI/DeepSeek Chat Completions native `tools` JSON exclusively for Spreadsheet AI.
    pub fn to_openai_tools_json(&self, read_only: bool, policy: &PermissionPolicy) -> Vec<Value> {
        const PRIORITY: &[&str] = &[
            "xlsx_copy_range",
            "xlsx_move_range",
            "xlsx_convert_range_type",
            "xlsx_replace_values",
            "xlsx_statistical_analysis",
            "xlsx_reconcile_records",
            "xlsx_audit_formulas",
            "xlsx_get_cells",
            "xlsx_set_cells",
            "xlsx_batch_set_cells",
            "xlsx_clear_cells",
            "xlsx_set_format",
            "xlsx_normalize_range",
            "xlsx_fill_formula_column",
            "xlsx_sort_range",
            "xlsx_find_duplicates",
            "xlsx_remove_duplicates",
            "xlsx_compare_ranges",
            "xlsx_summarize_group",
            "xlsx_profile_sheet",
            "xlsx_list_sheets",
            "xlsx_add_sheet",
            "xlsx_rename_sheet",
            "xlsx_delete_sheet",
            "xlsx_insert_rows",
            "xlsx_delete_rows",
            "xlsx_insert_columns",
            "xlsx_delete_columns",
            "xlsx_add_chart",
            "system_get_current_date",
            "system_get_current_time",
        ];

        let mut caps = self.discover(read_only, policy);
        caps.sort_by_key(|c| PRIORITY.iter().position(|&p| p == c.name).unwrap_or(PRIORITY.len() + 1));
        caps.truncate(36);

        caps.into_iter()
            .map(|cap| {
                let mut schema = cap.schema;
                if let Some(obj) = schema.as_object_mut() {
                    if let Some(props) = obj.get_mut("properties").and_then(Value::as_object_mut) {
                        props.remove("document_id");
                        props.remove("expected_revision");
                    }
                    if let Some(req) = obj.get_mut("required").and_then(Value::as_array_mut) {
                        req.retain(|v| !matches!(v.as_str(), Some("document_id") | Some("expected_revision")));
                    }
                    if !obj.contains_key("type") {
                        obj.insert("type".to_string(), Value::String("object".to_string()));
                    }
                }
                let desc: String = cap.description.chars().take(240).collect();
                json!({
                    "type": "function",
                    "function": {
                        "name": cap.name,
                        "description": desc,
                        "parameters": schema,
                    }
                })
            })
            .collect()
    }
}
