//! Dedicated Writer Tool Registry (§2, §4 & §41).
//!
//! Strictly exposes ONLY Writer (`docx_*`), Writer-scoped legal (`legal_*` when enabled),
//! OS environment (`system_*`), and safe document undo/redo tools.
//! Physically incapable of exposing ANY `xlsx_*` or `pptx_*` tool to Writer AI.

use std::collections::HashSet;

use serde_json::{Value, json};

use crate::agent::{CapabilityDescriptor, PermissionPolicy};
use crate::catalog::{Access, catalog};
use ibis_formats::Kind;

/// Isolated tool registry dedicated exclusively to GearAI Writer Intelligence.
#[derive(Clone, Debug, Default)]
pub struct WriterToolRegistry;

impl WriterToolRegistry {
    pub fn new() -> Self {
        Self
    }

    /// Returns `true` iff `name` is permitted inside the Writer AI domain.
    pub fn is_writer_domain_tool(name: &str) -> bool {
        name.starts_with("docx_")
            || name.starts_with("legal_")
            || name.starts_with("system_")
            || matches!(name, "app_undo_document" | "app_redo_document")
    }

    /// Discover all allowed Writer tools (strictly zero `xlsx_*` or `pptx_*` tools).
    pub fn discover(
        &self,
        read_only: bool,
        policy: &PermissionPolicy,
        include_legal: bool,
    ) -> Vec<CapabilityDescriptor> {
        let mut out = Vec::new();
        for tool in catalog() {
            if !Self::is_writer_domain_tool(tool.name) {
                continue;
            }
            if !include_legal && tool.name.starts_with("legal_") {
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
                supported_kinds: vec![Kind::Document],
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
        if !Self::is_writer_domain_tool(name) {
            return None;
        }
        // Always allow legal tools if explicitly called in Writer domain, even if omitted from prompt list.
        self.discover(read_only, policy, true)
            .into_iter()
            .find(|c| c.name == name)
    }

    /// Compact Writer tool catalog for system prompt (omits `document_id`, `expected_revision`,
    /// and never includes meta-discovery or Excel/PowerPoint tools).
    pub fn compact_catalog_text(
        &self,
        read_only: bool,
        policy: &PermissionPolicy,
        include_legal: bool,
    ) -> String {
        let caps = self.discover(read_only, policy, include_legal);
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

    /// Exports OpenAI/DeepSeek Chat Completions native `tools` JSON exclusively for Writer AI.
    pub fn to_openai_tools_json(
        &self,
        read_only: bool,
        policy: &PermissionPolicy,
        include_legal: bool,
    ) -> Vec<Value> {
        const PRIORITY: &[&str] = &[
            "docx_create_structured_document",
            "docx_review_document",
            "docx_get_text",
            "docx_find_text",
            "docx_replace_text",
            "docx_insert_text",
            "docx_delete_text",
            "docx_insert_paragraph",
            "docx_set_run_format",
            "docx_set_paragraph_format",
            "docx_set_table_cell",
            "docx_insert_table",
            "docx_set_page_setup",
            "docx_set_header",
            "docx_set_footer",
            "legal_search",
            "legal_verify_citation",
            "legal_review_document",
            "legal_autofix_formatting",
            "legal_generate_template",
            "system_get_current_date",
            "system_get_current_time",
        ];

        let mut caps = self.discover(read_only, policy, include_legal);
        caps.sort_by_key(|c| PRIORITY.iter().position(|&p| p == c.name).unwrap_or(PRIORITY.len() + 1));
        caps.truncate(32);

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
