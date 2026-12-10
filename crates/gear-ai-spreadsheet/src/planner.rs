//! Dedicated Spreadsheet Task Planner, Fast Path Resolver, and Structured Analysis Plan Validator.
//!
//! Strictly Spreadsheet-domain only:
//! - Resolves unambiguous bulk range operations (`xlsx_copy_range`, `xlsx_move_range`,
//!   `xlsx_convert_range_type`) deterministically in 0 API calls.
//! - Validates multi-step [`SpreadsheetAnalysisPlan`]s against registered [`SpreadsheetToolRegistry`]
//!   operators only, rejecting `docx_*`, `python`, `shell`, `eval`, or cross-workbook access.

use gear_ai_transport::{
    ToolSchemaSpec, TransportToolCall, fold_vietnamese_ascii, validate_json_args_against_schema,
};
use serde_json::{Value, json};

use crate::config::{SpreadsheetAdaptiveTier, SpreadsheetExecutionPolicy};
use crate::context::SpreadsheetContextSnapshot;
use crate::memory::is_spreadsheet_continuation_followup;
use crate::prompts::{SpreadsheetPromptPack, SpreadsheetTaskKind, select_spreadsheet_packs};
use crate::tools::SpreadsheetToolRegistry;

/// One validated operator step inside a [`SpreadsheetAnalysisPlan`].
#[derive(Clone, Debug)]
pub struct PlanOperatorStep {
    pub step_id: String,
    pub tool: String,
    pub args: Value,
    pub purpose: String,
}

/// Structured analytical plan for complex multi-step Spreadsheet tasks.
#[derive(Clone, Debug)]
pub struct SpreadsheetAnalysisPlan {
    pub workbook_id: String,
    pub source_sheets: Vec<String>,
    pub output_sheet: Option<String>,
    pub steps: Vec<PlanOperatorStep>,
    pub verification_rules: Vec<String>,
}

impl SpreadsheetAnalysisPlan {
    pub fn validate(
        &self,
        expected_workbook_id: &str,
        read_only: bool,
        raw_catalog: &[ToolSchemaSpec],
        registry: &SpreadsheetToolRegistry,
        policy: &SpreadsheetExecutionPolicy,
        max_steps: usize,
    ) -> Result<Vec<TransportToolCall>, String> {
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
            let Some(cap) = registry.get_allowed(raw_catalog, tool, read_only, policy) else {
                return Err(format!(
                    "Operator `{tool}` is not registered or blocked by SpreadsheetExecutionPolicy."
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
            validate_json_args_against_schema(&cap.schema, &prepared)
                .map_err(|e| format!("Step `{}` (`{tool}`) schema error: {e}", step.step_id))?;

            validated.push(TransportToolCall {
                call_id: Some(format!("plan_{}", step.step_id)),
                tool: tool.to_string(),
                args: step.args.clone(),
            });
        }
        Ok(validated)
    }
}

/// Deterministic Fast Path resolver for clear, unambiguous bulk Spreadsheet operations.
#[derive(Clone, Debug, Default)]
pub struct SpreadsheetFastPathResolver;

impl SpreadsheetFastPathResolver {
    pub fn resolve(
        prompt: &str,
        ctx: &SpreadsheetContextSnapshot,
        prior_user_prompt: Option<&str>,
    ) -> Option<TransportToolCall> {
        if ctx.read_only {
            return None;
        }
        let sheet = if ctx.active_sheet.trim().is_empty() {
            "Sheet1"
        } else {
            ctx.active_sheet.as_str()
        };

        if is_spreadsheet_continuation_followup(prompt) {
            if let Some(prev) = prior_user_prompt
                && !is_spreadsheet_continuation_followup(prev)
            {
                return Self::resolve(prev, ctx, None);
            }
            return None;
        }

        let folded = fold_vietnamese_ascii(prompt);
        let complex_blockers = [
            "neu ", "khi ", "dieu kien", "loc ", "filter", "trung lap", "duplicate",
            "cong thuc", "formula", "sum(", "vlookup", "xlookup", "index(", "match(",
            "if(", "sheet", "trang tinh", "!", "file ", "tep ", "tach ", "split",
            "gop ", "noi ", "concat", "merge", "phan loai", "gioi tinh", "xoa dong",
            "sap xep", "sort", "bieu do", "chart", "pivot", "chi nhung", "ngoai tru",
            "tru nhung", "where ", "except ", "only if", "tim va thay the", "find and replace",
        ];
        if complex_blockers.iter().any(|b| folded.contains(b)) {
            return None;
        }

        let refs = extract_sheet_refs_with_positions(prompt);
        let convert_to_text = folded.contains("dang text")
            || folded.contains("kieu text")
            || folded.contains("dinh dang text")
            || folded.contains("van ban")
            || folded.contains("dang chuoi")
            || folded.contains("kieu chuoi")
            || folded.contains("as text")
            || folded.contains("to text")
            || folded.contains("text format")
            || folded.contains("so 0 o dau")
            || folded.contains("leading zero");
        let convert_to_number = !convert_to_text
            && (folded.contains("dang so")
                || folded.contains("kieu so")
                || folded.contains("as number")
                || folded.contains("to number"));
        let include_header = folded.contains("ke ca tieu de")
            || folded.contains("gom tieu de")
            || folded.contains("bao gom tieu de")
            || folded.contains("ca tieu de")
            || folded.contains("include header")
            || folded.contains("with header");
        let skip_empty = folded.contains("bo qua o trong")
            || folded.contains("skip empty")
            || folded.contains("khong ghi de o trong");
        let skip_non_empty = folded.contains("chi dien o trong")
            || folded.contains("khong ghi de o co du lieu")
            || folded.contains("skip non empty")
            || folded.contains("only empty");
        let preserve_target_formatting = !folded.contains("khong giu dinh dang")
            && !folded.contains("copy dinh dang")
            && !folded.contains("sao chep dinh dang");
        let copy_mode = if folded.contains("chi dinh dang") || folded.contains("formatting only") {
            "formatting"
        } else if folded.contains("chi gia tri") || folded.contains("values only") || convert_to_text {
            "values"
        } else {
            "all"
        };

        if refs.len() == 2 {
            let (first_pos, ref first_ref) = refs[0];
            let (second_pos, ref second_ref) = refs[1];
            if first_ref == second_ref {
                return None;
            }
            let is_move = folded.contains("di chuyen")
                || folded.contains("move ")
                || (folded.contains("cat ") && folded.contains("dan "));
            let is_replace_target_with_source = folded.contains("thay the")
                || folded.contains("ghi de")
                || folded.contains("thay ")
                || folded.contains("replace ")
                || folded.contains("overwrite ");
            let is_copy = folded.contains("copy")
                || folded.contains("sao chep")
                || folded.contains("chep ")
                || folded.contains("lay du lieu")
                || folded.contains("chuyen du lieu")
                || folded.contains("dua du lieu");
            if !is_move && !is_replace_target_with_source && !is_copy {
                return None;
            }

            let folded_words: Vec<&str> = folded.split_whitespace().collect();
            let between_start = (first_pos + 1).min(folded_words.len());
            let between_end = second_pos.min(folded_words.len());
            let between_slice = if between_start < between_end {
                &folded_words[between_start..between_end]
            } else {
                &[]
            };
            let has_by_between = between_slice.iter().any(|w| matches!(*w, "bang" | "with" | "by"));
            let has_to_between = between_slice.iter().any(|w| matches!(*w, "sang" | "vao" | "to" | "into"));
            let uses_target_by_source = is_replace_target_with_source && has_by_between && !has_to_between;

            let (source_range, target_range) = if uses_target_by_source {
                (second_ref.clone(), first_ref.clone())
            } else {
                (first_ref.clone(), second_ref.clone())
            };

            let tool_name = if is_move { "xlsx_move_range" } else { "xlsx_copy_range" };
            let mut args = json!({
                "sheet": sheet,
                "source_range": source_range,
                "target_range": target_range,
                "overwrite": if skip_non_empty { "skip_non_empty" } else { "replace" },
                "skip_empty": skip_empty,
                "include_header": include_header,
                "preserve_target_formatting": preserve_target_formatting,
                "convert_to_text": convert_to_text,
            });
            if !is_move {
                args.as_object_mut()
                    .unwrap()
                    .insert("mode".to_string(), Value::String(copy_mode.to_string()));
            }
            return Some(TransportToolCall {
                call_id: Some(format!("fastpath_{tool_name}")),
                tool: tool_name.to_string(),
                args,
            });
        }

        if refs.len() == 1 && (convert_to_text || convert_to_number) {
            let is_convert_verb = folded.contains("chuyen")
                || folded.contains("doi ")
                || folded.contains("dinh dang")
                || folded.contains("ep kieu")
                || folded.contains("convert")
                || folded.contains("format");
            if is_convert_verb {
                let target_type = if convert_to_text { "text" } else { "number" };
                return Some(TransportToolCall {
                    call_id: Some("fastpath_xlsx_convert_range_type".to_string()),
                    tool: "xlsx_convert_range_type".to_string(),
                    args: json!({
                        "sheet": sheet,
                        "range": refs[0].1,
                        "target_type": target_type,
                        "include_header": include_header,
                    }),
                });
            }
        }

        None
    }
}

/// Independent task planner owned strictly by Spreadsheet AI.
#[derive(Clone, Debug, Default)]
pub struct SpreadsheetTaskPlanner;

impl SpreadsheetTaskPlanner {
    pub fn new() -> Self {
        Self
    }

    pub fn plan(
        &self,
        user_prompt: &str,
        ctx: &SpreadsheetContextSnapshot,
        prior_prompt: Option<&str>,
        enable_fast_path: bool,
    ) -> (
        Vec<SpreadsheetPromptPack>,
        SpreadsheetTaskKind,
        SpreadsheetAdaptiveTier,
        Option<TransportToolCall>,
    ) {
        let (packs, task_kind, auto_tier) =
            select_spreadsheet_packs(user_prompt, ctx.active_sheet_row_count());
        let fast_path = if enable_fast_path {
            SpreadsheetFastPathResolver::resolve(user_prompt, ctx, prior_prompt)
        } else {
            None
        };
        let tier = if fast_path.is_some() {
            SpreadsheetAdaptiveTier::Fast
        } else {
            auto_tier
        };
        (packs, task_kind, tier, fast_path)
    }
}

fn is_valid_excel_col(col: &str) -> bool {
    if col.is_empty() || col.len() > 3 || !col.bytes().all(|b| b.is_ascii_uppercase()) {
        return false;
    }
    let mut num = 0u32;
    for b in col.bytes() {
        num = num * 26 + u32::from(b - b'A') + 1;
    }
    (1..=16_384).contains(&num)
}

fn is_valid_a1_cell(tok: &str) -> bool {
    let split = tok.bytes().position(|b| b.is_ascii_digit()).unwrap_or(tok.len());
    if split == 0 || split == tok.len() {
        return false;
    }
    let (col, row_str) = (&tok[..split], &tok[split..]);
    is_valid_excel_col(col)
        && row_str.bytes().all(|b| b.is_ascii_digit())
        && row_str.parse::<u32>().is_ok_and(|r| (1..=1_048_576).contains(&r))
}

fn parse_col_or_range_token(raw: &str) -> Option<String> {
    let cleaned = raw
        .trim()
        .trim_matches(|c: char| matches!(c, ',' | '.' | ';' | ':' | '(' | ')' | '[' | ']' | '"' | '\'' | '`'));
    if cleaned.is_empty() {
        return None;
    }
    let upper = cleaned.to_ascii_uppercase();
    if upper.contains(':') {
        let parts: Vec<&str> = upper.split(':').collect();
        if parts.len() == 2 && parts.iter().all(|p| !p.is_empty()) {
            let is_col_pair = parts.iter().all(|p| is_valid_excel_col(p));
            let is_cell_pair = parts.iter().all(|p| is_valid_a1_cell(p));
            if is_col_pair || is_cell_pair {
                return Some(upper);
            }
        }
        return None;
    }
    if upper.bytes().any(|b| b.is_ascii_digit()) {
        return is_valid_a1_cell(&upper).then_some(upper);
    }
    is_valid_excel_col(&upper).then_some(upper)
}

fn extract_sheet_refs_with_positions(prompt: &str) -> Vec<(usize, String)> {
    let orig_tokens: Vec<&str> = prompt.split_whitespace().collect();
    let folded_tokens: Vec<String> = orig_tokens.iter().map(|t| fold_vietnamese_ascii(t)).collect();
    let mut refs: Vec<(usize, String)> = Vec::new();
    let mut i = 0usize;
    while i < folded_tokens.len() {
        let tok = folded_tokens[i]
            .trim_matches(|c: char| matches!(c, ',' | '.' | ';' | '(' | ')' | '"' | '\'' | '`'));
        if matches!(tok, "cot" | "column" | "col") && i + 1 < folded_tokens.len() {
            if let Some(parsed) = parse_col_or_range_token(&folded_tokens[i + 1]) {
                refs.push((i, parsed));
                i += 2;
                continue;
            }
        }
        let orig_low = orig_tokens[i]
            .trim_matches(|c: char| matches!(c, ',' | '.' | ';' | '(' | ')' | '"' | '\'' | '`'))
            .to_lowercase();
        if (matches!(tok, "vung" | "range" | "cell") || orig_low == "ô") && i + 1 < folded_tokens.len() {
            let next_tok = folded_tokens[i + 1]
                .trim_matches(|c: char| matches!(c, ',' | '.' | ';' | '(' | ')' | '"' | '\'' | '`'));
            if (next_tok.contains(':') || next_tok.bytes().any(|b| b.is_ascii_digit()))
                && let Some(parsed) = parse_col_or_range_token(next_tok)
            {
                refs.push((i, parsed));
                i += 2;
                continue;
            }
        }
        if (tok.contains(':') || tok.bytes().any(|b| b.is_ascii_digit()))
            && tok.bytes().next().is_some_and(|b| b.is_ascii_alphabetic())
            && let Some(parsed) = parse_col_or_range_token(tok)
        {
            refs.push((i, parsed));
            i += 1;
            continue;
        }
        if matches!(tok, "sang" | "vao" | "bang" | "tu" | "to" | "with" | "into" | "from")
            && i + 1 < orig_tokens.len()
        {
            let next_orig = orig_tokens[i + 1]
                .trim_matches(|c: char| matches!(c, ',' | '.' | ';' | '(' | ')' | '"' | '\'' | '`'));
            let is_single_ascii_letter =
                next_orig.len() == 1 && next_orig.bytes().all(|b| b.is_ascii_alphabetic());
            let is_uppercase_col = (2..=3).contains(&next_orig.len())
                && next_orig.bytes().all(|b| b.is_ascii_uppercase());
            if (is_single_ascii_letter || is_uppercase_col)
                && let Some(parsed) = parse_col_or_range_token(next_orig)
            {
                refs.push((i + 1, parsed));
                i += 2;
                continue;
            }
        }
        i += 1;
    }
    refs
}
