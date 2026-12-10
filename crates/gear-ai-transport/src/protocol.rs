//! Neutral wire-protocol DTOs, cancellation token, JSON Schema validation,
//! DSML/JSON protocol parsing, and response sanitization.
//!
//! Strictly neutral technical infrastructure — contains ZERO Writer or Spreadsheet domain logic.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Neutral tool access classification.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolAccess {
    Read,
    Edit,
    File,
}

/// Neutral tool schema descriptor carried across transport and engine boundaries.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolSchemaSpec {
    pub name: String,
    pub description: String,
    pub access: ToolAccess,
    pub returns_content: bool,
    pub undo_supported: bool,
    pub schema: Value,
}

impl ToolSchemaSpec {
    /// Converts to standard OpenAI / DeepSeek Chat Completions `tools` function schema,
    /// stripping internal routing parameters (`document_id`, `expected_revision`).
    pub fn to_deepseek_function_schema(&self) -> Value {
        let mut params = self.schema.clone();
        if let Some(props) = params.get_mut("properties").and_then(Value::as_object_mut) {
            props.remove("document_id");
            props.remove("expected_revision");
        }
        if let Some(req) = params.get_mut("required").and_then(Value::as_array_mut) {
            req.retain(|v| !matches!(v.as_str(), Some("document_id" | "expected_revision")));
        }
        let desc: String = self.description.chars().take(280).collect();
        json!({
            "type": "function",
            "function": {
                "name": self.name,
                "description": desc,
                "parameters": params,
            }
        })
    }
}

/// Neutral tool invocation request extracted from native `tool_calls` or structured wire protocol.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TransportToolCall {
    pub call_id: Option<String>,
    pub tool: String,
    pub args: Value,
}

/// Result returned by a controlled document/workbook port after executing a tool.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolExecutionOutput {
    pub result: Value,
    pub revision_after: String,
    pub summary: String,
    pub affected_location: Option<String>,
}

/// Neutral chat history turn message for DeepSeek / OpenAI-compatible wire serialization.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireMessage {
    pub role: String,
    pub content: String,
}

/// Neutral outbound request passed from an isolated AI engine to [`TransportProvider`].
#[derive(Clone, Debug)]
pub struct TransportTurnRequest {
    pub document_kind_tag: &'static str,
    pub system_prompt: String,
    pub user_prompt: String,
    pub messages: Vec<WireMessage>,
    pub native_tools: Vec<Value>,
    pub agent_step: usize,
    pub max_tokens_hint: Option<u32>,
}

/// Neutral response received from [`TransportProvider`].
#[derive(Clone, Debug, Default)]
pub struct TransportTurnResponse {
    pub text: String,
    pub native_tool_calls: Vec<TransportToolCall>,
    pub reasoning_summary: Option<String>,
    pub finish_reason: Option<String>,
}

/// Neutral transport provider interface implemented by DeepSeek HTTP/SSE clients or test doubles.
pub trait TransportProvider: Send + Sync {
    fn send_turn(&self, req: &TransportTurnRequest) -> Result<TransportTurnResponse, String>;
}

/// Neutral cancellation handle shared safely across UI and background execution threads.
#[derive(Clone, Debug, Default)]
pub struct CancellationToken(Arc<AtomicBool>);

impl CancellationToken {
    pub fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }

    pub fn from_arc(flag: Arc<AtomicBool>) -> Self {
        Self(flag)
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    pub fn as_atomic(&self) -> &AtomicBool {
        self.0.as_ref()
    }
}

/// Pure Unicode Vietnamese-to-ASCII lowercase folder (neutral text utility).
pub fn fold_vietnamese_ascii(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        let mapped = match ch {
            'á' | 'à' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ắ' | 'ằ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ấ' | 'ầ'
            | 'ẩ' | 'ẫ' | 'ậ' | 'Á' | 'À' | 'Ả' | 'Ã' | 'Ạ' | 'Ă' | 'Ắ' | 'Ằ' | 'Ẳ' | 'Ẵ' | 'Ặ'
            | 'Â' | 'Ấ' | 'Ầ' | 'Ẩ' | 'Ẫ' | 'Ậ' => 'a',
            'đ' | 'Đ' => 'd',
            'é' | 'è' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ế' | 'ề' | 'ể' | 'ễ' | 'ệ' | 'É' | 'È' | 'Ẻ'
            | 'Ẽ' | 'Ẹ' | 'Ê' | 'Ế' | 'Ề' | 'Ể' | 'Ễ' | 'Ệ' => 'e',
            'í' | 'ì' | 'ỉ' | 'ĩ' | 'ị' | 'Í' | 'Ì' | 'Ỉ' | 'Ĩ' | 'Ị' => 'i',
            'ó' | 'ò' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ố' | 'ồ' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ớ' | 'ờ'
            | 'ở' | 'ỡ' | 'ợ' | 'Ó' | 'Ò' | 'Ỏ' | 'Õ' | 'Ọ' | 'Ô' | 'Ố' | 'Ồ' | 'Ổ' | 'Ỗ' | 'Ộ'
            | 'Ơ' | 'Ớ' | 'Ờ' | 'Ở' | 'Ỡ' | 'Ợ' => 'o',
            'ú' | 'ù' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ứ' | 'ừ' | 'ử' | 'ữ' | 'ự' | 'Ú' | 'Ù' | 'Ủ'
            | 'Ũ' | 'Ụ' | 'Ư' | 'Ứ' | 'Ừ' | 'Ử' | 'Ữ' | 'Ự' => 'u',
            'ý' | 'ỳ' | 'ỷ' | 'ỹ' | 'ỵ' | 'Ý' | 'Ỳ' | 'Ỷ' | 'Ỹ' | 'Ỵ' => 'y',
            other => {
                for lc in other.to_lowercase() {
                    out.push(lc);
                }
                continue;
            }
        };
        out.push(mapped);
    }
    out
}

/// Validates JSON tool arguments against a JSON Schema subset (`type`, `required`, `enum`,
/// `additionalProperties`, `minimum`, `minItems`).
pub fn validate_json_args_against_schema(schema: &Value, args: &Value) -> Result<(), String> {
    let Some(obj) = args.as_object() else {
        return Err("Tool arguments must be a JSON object.".to_string());
    };
    if let Some(required) = schema.get("required").and_then(Value::as_array) {
        for req in required.iter().filter_map(Value::as_str) {
            if !obj.contains_key(req) || obj.get(req).is_some_and(Value::is_null) {
                return Err(format!("Missing required parameter `{req}`."));
            }
        }
    }
    let props = schema.get("properties").and_then(Value::as_object);
    let disallow_extra = schema.get("additionalProperties").and_then(Value::as_bool) == Some(false);
    for (k, v) in obj {
        if let Some(props_map) = props {
            let Some(prop_schema) = props_map.get(k) else {
                if disallow_extra {
                    return Err(format!("Unknown parameter `{k}` is not allowed by schema."));
                }
                continue;
            };
            validate_value_schema(k, prop_schema, v)?;
        }
    }
    Ok(())
}

fn validate_value_schema(field: &str, schema: &Value, value: &Value) -> Result<(), String> {
    if let Some(allowed) = schema.get("enum").and_then(Value::as_array) {
        if !allowed.iter().any(|candidate| candidate == value) {
            return Err(format!(
                "Parameter `{field}` value {value} is not in allowed enum {allowed:?}."
            ));
        }
    }
    if let Some(ty) = schema.get("type") {
        let matches = match ty {
            Value::String(s) => value_matches_type(value, s),
            Value::Array(arr) => arr.iter().filter_map(Value::as_str).any(|s| value_matches_type(value, s)),
            _ => true,
        };
        if !matches {
            return Err(format!("Parameter `{field}` has invalid type (expected {ty})."));
        }
    }
    if let Some(min) = schema.get("minimum").and_then(Value::as_f64)
        && let Some(n) = value.as_f64()
        && n < min
    {
        return Err(format!("Parameter `{field}` ({n}) is less than minimum {min}."));
    }
    if let Some(min_items) = schema.get("minItems").and_then(Value::as_u64)
        && let Some(arr) = value.as_array()
        && (arr.len() as u64) < min_items
    {
        return Err(format!("Parameter `{field}` requires at least {min_items} item(s)."));
    }
    Ok(())
}

fn value_matches_type(v: &Value, ty: &str) -> bool {
    match ty {
        "string" => v.is_string(),
        "integer" => v.is_i64() || v.is_u64(),
        "number" => v.is_number(),
        "boolean" => v.is_boolean(),
        "array" => v.is_array(),
        "object" => v.is_object(),
        "null" => v.is_null(),
        _ => true,
    }
}

/// Strips leaked internal grounding/chip URLs and raw DSML tags from assistant wire text.
/// Returns `(cleaned_text, removed_anomalies_count)`.
pub fn sanitize_wire_response(raw: &str) -> (String, usize) {
    let mut removed = 0usize;
    let mut text = raw.to_string();

    // Strip any `<｜DSML｜function_calls>...` or `<|DSML|...>` control segments.
    for opener in ["<｜DSML｜function_calls>", "<|DSML|function_calls>"] {
        while let Some(start) = text.find(opener) {
            removed += 1;
            let closer = if opener.contains('｜') {
                "</｜DSML｜function_calls>"
            } else {
                "</|DSML|function_calls>"
            };
            if let Some(end_rel) = text[start..].find(closer) {
                text.replace_range(start..start + end_rel + closer.len(), "");
            } else {
                text.truncate(start);
                break;
            }
        }
    }
    for marker in ["<｜DSML｜", "</｜DSML｜", "<|DSML|", "</|DSML|"] {
        while let Some(start) = text.find(marker) {
            removed += 1;
            if let Some(end_rel) = text[start..].find('>') {
                text.replace_range(start..start + end_rel + 1, "");
            } else {
                text.truncate(start);
                break;
            }
        }
    }

    // Strip leaked Google grounding / immersive_entry_chip URLs.
    for needle in ["immersive_entry_chip", "grounding-api-redirect"] {
        while let Some(pos) = text.to_ascii_lowercase().find(needle) {
            removed += 1;
            let start = text[..pos]
                .rfind(|c: char| c.is_whitespace() || c == '(' || c == '[')
                .map_or(0, |i| i + 1);
            let end = text[pos..]
                .find(|c: char| c.is_whitespace() || c == ')' || c == ']')
                .map_or(text.len(), |i| pos + i);
            text.replace_range(start..end, "");
        }
    }

    (text.trim().to_string(), removed)
}

/// Removes fenced `gearoffice-tool-call` / `tool-call` blocks from user-facing assistant text.
pub fn strip_protocol_blocks(text: &str) -> String {
    let mut out = text.to_string();
    for lang in ["```gearoffice-tool-call", "```tool-call"] {
        while let Some(start) = out.find(lang) {
            let after = &out[start + lang.len()..];
            if let Some(end) = after.find("```") {
                out.replace_range(start..start + lang.len() + end + 3, "");
            } else {
                out.truncate(start);
                break;
            }
        }
    }
    out.trim().to_string()
}

/// Parses structured tool calls (`gearoffice-tool-call`, fenced JSON, DSML fallback, or bare tool
/// envelope JSON) strictly filtered by the caller's domain allowlist predicate `is_allowed`.
pub fn parse_protocol_tool_calls(
    text: &str,
    is_allowed: impl Fn(&str) -> bool,
) -> Vec<TransportToolCall> {
    let mut calls = Vec::new();
    let mut saw_explicit = false;

    for lang in ["gearoffice-tool-call", "tool-call"] {
        let opener = format!("```{lang}");
        let mut rest = text;
        while let Some(start) = rest.find(&opener) {
            saw_explicit = true;
            let after_open = &rest[start + opener.len()..];
            let body_start = after_open.find('\n').map_or(0, |i| i + 1);
            let body_slice = &after_open[body_start..];
            let Some(end) = body_slice.find("```") else { break };
            parse_json_stream_into(body_slice[..end].trim(), &mut calls);
            rest = &body_slice[end + 3..];
        }
    }
    if saw_explicit && !calls.is_empty() {
        return calls.into_iter().filter(|c| is_allowed(&c.tool)).collect();
    }

    // Fenced generic JSON/tool blocks (strictly allowlisted).
    let mut rest = text;
    while let Some(start) = rest.find("```") {
        let after_ticks = &rest[start + 3..];
        let nl = after_ticks.find('\n');
        let lang_line = nl.map_or("", |i| after_ticks[..i].trim()).to_lowercase();
        let body_start = nl.map_or(0, |i| i + 1);
        let body_slice = &after_ticks[body_start..];
        let Some(end) = body_slice.find("```") else { break };
        if matches!(
            lang_line.as_str(),
            "" | "json" | "jsonc" | "tool" | "action" | "text" | "javascript" | "js"
        ) {
            let mut candidate = Vec::new();
            parse_json_stream_into(body_slice[..end].trim(), &mut candidate);
            if !candidate.is_empty() && candidate.iter().all(|c| is_allowed(&c.tool)) {
                calls.extend(candidate);
            }
        }
        rest = &body_slice[end + 3..];
    }
    if !calls.is_empty() {
        return calls;
    }

    // Strict DSML fallback (never parses untrusted document data blocks).
    let dsml_calls = parse_dsml_tool_calls(text, &is_allowed);
    if !dsml_calls.is_empty() {
        return dsml_calls;
    }

    // Bare inline JSON tool envelopes matching allowlist.
    for (start, end) in find_balanced_json_spans(text) {
        if let Ok(val) = serde_json::from_str::<Value>(&text[start..end])
            && has_explicit_tool_envelope(&val)
        {
            let mut candidate = Vec::new();
            extract_calls_from_json(&val, &mut candidate);
            if !candidate.is_empty() && candidate.iter().all(|c| is_allowed(&c.tool)) {
                calls.extend(candidate);
            }
        }
    }
    calls
}

/// Returns true if assistant output still contains raw unexecuted tool JSON or DSML markers.
pub fn detect_unexecuted_protocol_json(text: &str) -> bool {
    text.contains("```gearoffice-tool-call")
        || text.contains("```tool-call")
        || text.contains("<｜DSML｜")
        || text.contains("<|DSML|")
        || find_balanced_json_spans(text).into_iter().any(|(s, e)| {
            serde_json::from_str::<Value>(&text[s..e])
                .is_ok_and(|v| has_explicit_tool_envelope(&v))
        })
}

fn has_explicit_tool_envelope(v: &Value) -> bool {
    let Some(obj) = v.as_object() else { return false };
    obj.get("tool").and_then(Value::as_str).is_some()
        || obj.get("tool_calls").and_then(Value::as_array).is_some()
        || (obj.get("name").and_then(Value::as_str).is_some()
            && (obj.contains_key("args") || obj.contains_key("arguments")))
}

fn parse_json_stream_into(raw: &str, out: &mut Vec<TransportToolCall>) {
    if raw.is_empty() {
        return;
    }
    for item in serde_json::Deserializer::from_str(raw).into_iter::<Value>() {
        match item {
            Ok(val) => extract_calls_from_json(&val, out),
            Err(_) => break,
        }
    }
}

fn extract_calls_from_json(val: &Value, out: &mut Vec<TransportToolCall>) {
    match val {
        Value::Array(arr) => {
            for item in arr {
                extract_calls_from_json(item, out);
            }
        }
        Value::Object(obj) => {
            if let Some(arr) = obj.get("tool_calls").and_then(Value::as_array) {
                for item in arr {
                    extract_calls_from_json(item, out);
                }
                return;
            }
            if let Some(func) = obj.get("function").and_then(Value::as_object)
                && let Some(name) = func.get("name").and_then(Value::as_str)
            {
                let args = match func.get("arguments") {
                    Some(Value::String(s)) => serde_json::from_str(s).unwrap_or_else(|_| json!({})),
                    Some(v) => v.clone(),
                    None => json!({}),
                };
                out.push(TransportToolCall {
                    call_id: obj.get("id").and_then(Value::as_str).map(String::from),
                    tool: name.trim().to_string(),
                    args,
                });
                return;
            }
            if let Some(name) = obj
                .get("tool")
                .or_else(|| obj.get("name"))
                .and_then(Value::as_str)
            {
                let args = obj
                    .get("args")
                    .or_else(|| obj.get("arguments"))
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                out.push(TransportToolCall {
                    call_id: obj.get("call_id").and_then(Value::as_str).map(String::from),
                    tool: name.trim().to_string(),
                    args,
                });
            }
        }
        _ => {}
    }
}

fn parse_dsml_tool_calls(text: &str, is_allowed: &impl Fn(&str) -> bool) -> Vec<TransportToolCall> {
    if !text.contains("DSML") {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut idx = 0usize;
    let normalized = text.replace('｜', "|");
    let mut rest = normalized.as_str();
    while let Some(inv_start) = rest.find("<|DSML|invoke") {
        let after = &rest[inv_start + "<|DSML|invoke".len()..];
        let Some(tag_end) = after.find('>') else { break };
        let header = &after[..tag_end];
        let Some(name) = extract_xml_attr(header, "name") else {
            rest = &after[tag_end + 1..];
            continue;
        };
        let body_after = &after[tag_end + 1..];
        let Some(inv_close) = body_after.find("</|DSML|invoke>") else { break };
        let body = &body_after[..inv_close];
        rest = &body_after[inv_close + "</|DSML|invoke>".len()..];

        if !is_allowed(name.trim()) {
            continue;
        }
        let mut args_map = serde_json::Map::new();
        let mut p_rest = body;
        while let Some(p_start) = p_rest.find("<|DSML|parameter") {
            let p_after = &p_rest[p_start + "<|DSML|parameter".len()..];
            let Some(p_tag_end) = p_after.find('>') else { break };
            let p_hdr = &p_after[..p_tag_end];
            let p_body_after = &p_after[p_tag_end + 1..];
            let Some(p_close) = p_body_after.find("</|DSML|parameter>") else { break };
            let raw_val = p_body_after[..p_close].trim();
            p_rest = &p_body_after[p_close + "</|DSML|parameter>".len()..];
            if let Some(p_name) = extract_xml_attr(p_hdr, "name") {
                let is_str = extract_xml_attr(p_hdr, "string").as_deref() != Some("false");
                let val = if !is_str {
                    serde_json::from_str(raw_val).unwrap_or_else(|_| Value::String(raw_val.to_string()))
                } else {
                    Value::String(raw_val.to_string())
                };
                args_map.insert(p_name, val);
            }
        }
        idx += 1;
        out.push(TransportToolCall {
            call_id: Some(format!("dsml_{idx}")),
            tool: name.trim().to_string(),
            args: Value::Object(args_map),
        });
    }
    out
}

fn extract_xml_attr(tag: &str, attr: &str) -> Option<String> {
    let pat = format!("{attr}=\"");
    let start = tag.find(&pat)? + pat.len();
    let end = tag[start..].find('"')?;
    Some(tag[start..start + end].to_string())
}

fn find_balanced_json_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut depth = 0usize;
    let mut start = None;
    let mut in_str = false;
    let mut escape = false;
    for (idx, ch) in text.char_indices() {
        if in_str {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' if depth > 0 => in_str = true,
            '{' => {
                if depth == 0 {
                    start = Some(idx);
                }
                depth += 1;
            }
            '}' if depth > 0 => {
                depth -= 1;
                if depth == 0
                    && let Some(s) = start.take()
                {
                    spans.push((s, idx + 1));
                }
            }
            _ => {}
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_dsml_parser_strictly_respects_domain_allowlist() {
        let raw = r#"<｜DSML｜function_calls><｜DSML｜invoke name="xlsx_copy_range"><｜DSML｜parameter name="source_range" string="true">E</｜DSML｜parameter></｜DSML｜invoke><｜DSML｜invoke name="docx_replace_text"><｜DSML｜parameter name="old" string="true">a</｜DSML｜parameter></｜DSML｜invoke></｜DSML｜function_calls>"#;
        let xlsx_only = parse_protocol_tool_calls(raw, |name| name.starts_with("xlsx_"));
        assert_eq!(xlsx_only.len(), 1);
        assert_eq!(xlsx_only[0].tool, "xlsx_copy_range");

        let docx_only = parse_protocol_tool_calls(raw, |name| name.starts_with("docx_"));
        assert_eq!(docx_only.len(), 1);
        assert_eq!(docx_only[0].tool, "docx_replace_text");

        let (cleaned, removed) = sanitize_wire_response(raw);
        assert!(removed > 0);
        assert!(!cleaned.contains("DSML"));
    }

    #[test]
    fn fold_vietnamese_ascii_strips_diacritics_neutrally() {
        assert_eq!(fold_vietnamese_ascii("Nghị định 30/2020/NĐ-CP"), "nghi dinh 30/2020/nd-cp");
        assert_eq!(fold_vietnamese_ascii("Thay thế cột H bằng cột E"), "thay the cot h bang cot e");
    }
}
