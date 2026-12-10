//! Independent **GearAI Spreadsheet Intelligence Engine** (§2 & §§14–26).
//!
//! Owns its own:
//! - Modular Spreadsheet System Prompts ([`prompts`]) — ZERO Word/Legal/Prose rules
//! - Spreadsheet Context Manager ([`context`]) — ALL worksheets, schema, types, formulas, merges
//! - Spreadsheet-only Tool Registry ([`tools`]) — ZERO `docx_*` / `legal_*` / `pptx_*` tools
//! - Spreadsheet Workbook-Scoped Conversation Memory ([`memory`])
//! - Structured Analysis Plan Validator ([`planner`])
//! - Fast Path Bulk Execution Engine (0 API calls for unambiguous bulk ops & `"làm đi"`)
//! - Spreadsheet Execution Loop (`run_turn`), Verification Engine ([`verify`]) & Turn Metrics

pub mod context;
pub mod memory;
pub mod planner;
pub mod prompts;
pub mod tools;
pub mod verify;

use std::collections::HashSet;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use serde_json::Value;

use crate::agent::{
    ActionExecutionRecord, AgentConfig, AgentController, AgentLifecycleState, AgentPhase,
    AiProvider, DocumentContext, DynamicToolRegistry, ExecutionStatus, PermissionPolicy,
    PostconditionReport, ProviderTurnRequest, ToolCallRequest, detect_unexecuted_tool_json,
    is_mutation_intent, normalize_tool_call_request, parse_tool_calls_with_filter_public,
    sanitize_provider_response, strip_agent_blocks, try_resolve_spreadsheet_fast_path,
};
use crate::clock::RuntimeClockSnapshot;
use crate::gear_ai::{AdaptiveTier, AiTurnMetrics, EngineKind, SpecializedEngineConfig};
use crate::service::Service;
use ibis_formats::Kind;

use self::context::SpreadsheetContextSnapshot;
use self::memory::SpreadsheetConversationMemory;
use self::prompts::{
    SpreadsheetPromptPack, SpreadsheetTaskKind, compose_spreadsheet_system_prompt,
    select_spreadsheet_packs,
};
use self::tools::SpreadsheetToolRegistry;
use self::verify::SpreadsheetVerificationEngine;

/// Prepared outbound request package produced by [`SpreadsheetIntelligenceEngine::prepare_turn`].
#[derive(Clone, Debug)]
pub struct SpreadsheetPreparedTurn {
    pub active_packs: Vec<SpreadsheetPromptPack>,
    pub task_kind: SpreadsheetTaskKind,
    pub resolved_tier: AdaptiveTier,
    pub fast_path_request: Option<ToolCallRequest>,
    pub system_prompt: String,
    pub runtime_protocol: String,
    pub native_tools: Vec<Value>,
}

/// Complete verified outcome of one Spreadsheet Intelligence turn.
#[derive(Clone, Debug)]
pub struct SpreadsheetTurnOutcome {
    pub final_text: String,
    pub task_kind: SpreadsheetTaskKind,
    pub active_packs: Vec<SpreadsheetPromptPack>,
    pub lifecycle_state: AgentLifecycleState,
    pub actions: Vec<ActionExecutionRecord>,
    pub postcondition_report: Option<PostconditionReport>,
    pub modified_workbook: bool,
    pub rolled_back: bool,
    pub cancelled: bool,
    pub before_revision: String,
    pub after_revision: String,
    pub undo_available: bool,
    pub warnings: Vec<String>,
    pub metrics: AiTurnMetrics,
}

/// Independent **GearAI Spreadsheet Intelligence Engine**.
pub struct SpreadsheetIntelligenceEngine {
    pub tool_registry: SpreadsheetToolRegistry,
    config: RwLock<SpecializedEngineConfig>,
    memory: RwLock<SpreadsheetConversationMemory>,
}

impl SpreadsheetIntelligenceEngine {
    pub fn new() -> Self {
        Self {
            tool_registry: SpreadsheetToolRegistry::new(),
            config: RwLock::new(SpecializedEngineConfig::spreadsheet_default()),
            memory: RwLock::new(SpreadsheetConversationMemory::new()),
        }
    }

    pub fn config(&self) -> SpecializedEngineConfig {
        self.config.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set_config(&self, cfg: SpecializedEngineConfig) {
        *self.config.write().unwrap_or_else(|e| e.into_inner()) = cfg;
    }

    pub fn set_adaptive_tier(&self, tier: AdaptiveTier) {
        self.config.write().unwrap_or_else(|e| e.into_inner()).adaptive_tier = tier;
    }

    pub fn memory(&self) -> &RwLock<SpreadsheetConversationMemory> {
        &self.memory
    }

    /// Prepares the isolated Spreadsheet System Prompt, Spreadsheet-only Native Tool Schemas,
    /// active Spreadsheet prompt packs, and checks Fast Path eligibility.
    pub fn prepare_turn(
        &self,
        ctx: &SpreadsheetContextSnapshot,
        user_prompt: &str,
        policy: &PermissionPolicy,
    ) -> SpreadsheetPreparedTurn {
        let cfg = self.config();
        let (packs, task_kind, auto_tier) =
            select_spreadsheet_packs(user_prompt, ctx.active_sheet_row_count());
        let resolved_tier = match cfg.adaptive_tier {
            AdaptiveTier::Auto => auto_tier,
            explicit => explicit,
        };

        let prior_prompt = self
            .memory
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .last_substantive_prompt(&ctx.workbook_id);

        let bridge_for_fp = DocumentContext {
            document_id: ctx.workbook_id.clone(),
            kind: Kind::Workbook,
            file_name: ctx.workbook_name.clone(),
            revision: ctx.revision.clone(),
            read_only: ctx.read_only,
            dirty: ctx.dirty,
            active_sheet: Some(ctx.active_sheet.clone()),
            selected_range: ctx.selected_range.clone(),
            cursor_position: ctx.active_cell.clone(),
            active_slide: None,
            selected_shape_id: None,
            selected_text: None,
            document_summary: String::new(),
            uploaded_doc_name: None,
            uploaded_doc_text: None,
            runtime_env: ctx.runtime_env.clone(),
        };
        let fast_path_request =
            try_resolve_spreadsheet_fast_path(user_prompt, &bridge_for_fp, prior_prompt.as_deref());

        let catalog_txt = self.tool_registry.compact_catalog_text(ctx.read_only, policy);
        let native_tools = self.tool_registry.to_openai_tools_json(ctx.read_only, policy);
        let mem_block = self
            .memory
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .format_for_prompt(&ctx.workbook_id);
        let c = &ctx.runtime_env.clock;
        let env_block = format!(
            "Ngày hiện tại (OS): {} ({}, {}) | Giờ: {} ({}, UTC{}) | Ngôn ngữ/Locale: {} ({})\nMốc thời gian tương đối: {}",
            c.iso_date(),
            c.weekday_vi(),
            c.vi_slash_date(),
            c.iso_time(),
            c.timezone_name,
            c.utc_offset_iso(),
            c.language,
            c.locale,
            c.relative_dates_summary(),
        );
        let context_block = ctx.format_for_prompt();

        let mut system_prompt = compose_spreadsheet_system_prompt(
            &packs,
            task_kind,
            &env_block,
            &context_block,
            (!mem_block.is_empty()).then_some(mem_block.as_str()),
            &catalog_txt,
        );
        let budget = resolved_tier.context_budget_chars(cfg.context_budget_chars);
        if system_prompt.chars().count() > budget {
            system_prompt = system_prompt.chars().take(budget).collect();
        }

        let runtime_protocol = format!(
            "[GEARAI SPREADSHEET INTELLIGENCE | {} công cụ Excel | Chế độ: {}]\n\
             {env_block}\n\
             Workbook: \"{}\" | Sheet đang mở: `{}` ({} dòng × {} cột) | Tổng {} worksheet | Revision: `{}`.\n\
             - Gọi trực tiếp công cụ hàng loạt Rust (`xlsx_copy_range`, `xlsx_move_range`, `xlsx_convert_range_type`, `xlsx_replace_values`, `xlsx_statistical_analysis`, `xlsx_reconcile_records`, `xlsx_audit_formulas`, `xlsx_profile_sheet`, `xlsx_find_duplicates`, `xlsx_remove_duplicates`, `xlsx_normalize_range`, `xlsx_fill_formula_column`, `xlsx_sort_range`, `xlsx_summarize_group`). KHÔNG đọc từng dòng; tuyệt đối không xuất DSML thô.",
            native_tools.len(),
            resolved_tier.label_vi(),
            ctx.workbook_name,
            ctx.active_sheet,
            ctx.active_sheet_row_count(),
            ctx.active_sheet_col_count(),
            ctx.worksheets.len(),
            ctx.revision,
        );

        SpreadsheetPreparedTurn {
            active_packs: packs,
            task_kind,
            resolved_tier,
            fast_path_request,
            system_prompt,
            runtime_protocol,
            native_tools,
        }
    }

    /// Runs the dedicated Spreadsheet Agent Execution Loop (§28):
    /// Understand Analytical Intent -> Fast Path (0 API calls) OR Native DeepSeek Loop ->
    /// Resolve Data Scope -> Execute Native Rust Bulk/Analytics Ops -> Recalculate ->
    /// Verify Real Workbook Model -> Record Isolated Workbook Memory -> Final Response.
    #[allow(clippy::too_many_arguments)]
    pub fn run_turn(
        &self,
        service: &mut Service,
        ctx: &SpreadsheetContextSnapshot,
        user_prompt: &str,
        provider: &mut dyn AiProvider,
        policy: &PermissionPolicy,
        cancel_flag: &AtomicBool,
        mut on_phase: impl FnMut(AgentPhase),
    ) -> Result<SpreadsheetTurnOutcome, String> {
        let turn_started = Instant::now();
        let cfg = self.config();
        let prepared = self.prepare_turn(ctx, user_prompt, policy);
        let max_steps = prepared.resolved_tier.max_steps_for(cfg.max_iterations);
        let active_clock: RuntimeClockSnapshot = ctx.runtime_env.clock.clone();
        let wants_mutation = is_mutation_intent(user_prompt) && !ctx.read_only;
        let before_revision = service
            .document_state(&ctx.workbook_id)
            .unwrap_or_else(|| ctx.revision.clone());
        let initial_sheet_count = service
            .document_ref(&ctx.workbook_id)
            .map_or(ctx.worksheets.len(), |d| d.presentation().slides.len());

        let global_reg = DynamicToolRegistry::new();
        let executor = AgentController::new(
            &global_reg,
            AgentConfig {
                policy: policy.clone(),
                ..AgentConfig::default()
            },
        );
        let bridge_ctx = DocumentContext {
            document_id: ctx.workbook_id.clone(),
            kind: Kind::Workbook,
            file_name: ctx.workbook_name.clone(),
            revision: before_revision.clone(),
            read_only: ctx.read_only,
            dirty: ctx.dirty,
            active_sheet: Some(ctx.active_sheet.clone()),
            selected_range: ctx.selected_range.clone(),
            cursor_position: ctx.active_cell.clone(),
            active_slide: None,
            selected_shape_id: None,
            selected_text: None,
            document_summary: String::new(),
            uploaded_doc_name: None,
            uploaded_doc_text: None,
            runtime_env: ctx.runtime_env.clone(),
        };

        let mut metrics = AiTurnMetrics {
            engine: Some(EngineKind::Spreadsheet),
            resolved_tier: prepared.resolved_tier,
            used_fast_path: false,
            prompt_chars: prepared.system_prompt.chars().count() + user_prompt.chars().count(),
            tool_schema_count: prepared.native_tools.len(),
            ..Default::default()
        };

        // --- FAST PATH (0 API calls, atomic local Rust execution + full verification) ---
        if let Some(fast_req) = prepared.fast_path_request.clone() {
            on_phase(AgentPhase::ExecutingAction {
                tool: fast_req.tool.clone(),
                step: 1,
                max_steps: 1,
            });
            let tx_mark = service.begin_transaction(&ctx.workbook_id).ok();
            let t_exec = Instant::now();
            let rec = executor.execute_single_tool(
                service,
                &bridge_ctx,
                &fast_req,
                Some(before_revision.as_str()),
                1,
            );
            metrics.tool_execution_ms += t_exec.elapsed().as_millis() as u64;
            metrics.tool_calls_executed = 1;

            if rec.status == ExecutionStatus::Succeeded {
                let actions = vec![rec.clone()];
                let v_t0 = Instant::now();
                let report = SpreadsheetVerificationEngine::verify(
                    service,
                    &ctx.workbook_id,
                    user_prompt,
                    &actions,
                    &before_revision,
                    initial_sheet_count,
                    &active_clock,
                );
                metrics.verification_ms += v_t0.elapsed().as_millis() as u64;
                if report.passed {
                    if let Some(mark) = tx_mark {
                        let _ = service.commit_transaction(&ctx.workbook_id, mark);
                    }
                    metrics.used_fast_path = true;
                    metrics.total_task_ms = turn_started.elapsed().as_millis() as u64;
                    let after_rev = service
                        .document_state(&ctx.workbook_id)
                        .unwrap_or_else(|| before_revision.clone());
                    let modified = rec.result.get("modified_cells").and_then(Value::as_u64).unwrap_or(0);
                    let processed = rec.result.get("processed_cells").and_then(Value::as_u64).unwrap_or(0);
                    let final_text = format!(
                        "{} ({modified}/{processed} ô cập nhật, hoàn tất cục bộ trong {} ms).",
                        rec.summary, metrics.total_task_ms
                    );
                    let undo_available = service.document_ref(&ctx.workbook_id).is_some_and(|d| d.can_undo());
                    self.memory
                        .write()
                        .unwrap_or_else(|e| e.into_inner())
                        .record_turn(
                            &ctx.workbook_id,
                            &ctx.active_sheet,
                            user_prompt,
                            prepared.task_kind,
                            vec![rec.tool.clone()],
                            vec![rec.summary.clone()],
                            rec.affected.range.clone().into_iter().collect(),
                            modified > 0,
                            true,
                            &final_text,
                        );
                    on_phase(AgentPhase::Completed);
                    return Ok(SpreadsheetTurnOutcome {
                        final_text,
                        task_kind: prepared.task_kind,
                        active_packs: prepared.active_packs,
                        lifecycle_state: AgentLifecycleState::Completed,
                        actions,
                        postcondition_report: Some(report),
                        modified_workbook: modified > 0,
                        rolled_back: false,
                        cancelled: false,
                        before_revision,
                        after_revision: after_rev,
                        undo_available,
                        warnings: rec.warnings,
                        metrics,
                    });
                }
            }
            // Fast path did not succeed cleanly -> rollback and fall through to DeepSeek loop!
            if let Some(mark) = tx_mark {
                let _ = service.rollback_transaction(&ctx.workbook_id, mark);
            }
        }

        // --- STANDARD / DEEP ANALYSIS MULTI-STEP SPREADSHEET AGENT LOOP ---
        let mut actions: Vec<ActionExecutionRecord> = Vec::new();
        let mut step_history: Vec<String> = Vec::new();
        let mut executed_action_ids: HashSet<String> = HashSet::new();
        let mut executed_reads: HashSet<String> = HashSet::new();
        let mut tx_mark: Option<ibis_doc_model::GestureMark> = None;
        let mut warnings: Vec<String> = Vec::new();
        let mut last_postcondition: Option<PostconditionReport> = None;
        let mut final_text = String::new();
        let mut modified_workbook = false;
        let mut rolled_back = false;
        let mut cancelled = false;
        let mut consecutive_errors = 0usize;
        let mut auto_fix_retries = 0usize;
        let mut aborted_by_errors = false;

        for step_idx in 0..max_steps {
            if cancel_flag.load(Ordering::Relaxed) {
                cancelled = true;
                on_phase(AgentPhase::Cancelled);
                break;
            }
            on_phase(if step_idx == 0 {
                AgentPhase::AnalyzingRequest
            } else {
                AgentPhase::PlanningActions {
                    step: step_idx + 1,
                    max_steps,
                }
            });

            let turn_req = ProviderTurnRequest {
                document_kind: Kind::Workbook,
                user_prompt: user_prompt.to_string(),
                system_context: prepared.system_prompt.clone(),
                step_history: step_history.clone(),
                step_index: step_idx,
            };
            metrics.api_calls += 1;
            metrics.estimated_input_tokens += AiTurnMetrics::estimate_tokens(
                turn_req.system_context.chars().count()
                    + turn_req.user_prompt.chars().count()
                    + step_history.iter().map(|s| s.chars().count()).sum::<usize>(),
            );

            let net_t0 = Instant::now();
            let turn_out = match provider.complete_turn(&turn_req) {
                Ok(out) => out,
                Err(err) => {
                    if let Some(mark) = tx_mark.take() {
                        let _ = service.rollback_transaction(&ctx.workbook_id, mark);
                    }
                    on_phase(AgentPhase::Failed(err.clone()));
                    return Err(err);
                }
            };
            let net_ms = net_t0.elapsed().as_millis() as u64;
            metrics.network_latency_ms += net_ms;
            if step_idx == 0 {
                metrics.time_to_first_response_ms = net_ms;
            }
            metrics.estimated_output_tokens += AiTurnMetrics::estimate_tokens(turn_out.text.chars().count());

            // 1. Parse strictly against SpreadsheetToolRegistry (rejects ALL docx_* / legal_* / pptx_* calls!)
            let mut calls: Vec<ToolCallRequest> = turn_out
                .native_tool_calls
                .into_iter()
                .filter(|c| SpreadsheetToolRegistry::is_spreadsheet_domain_tool(&c.tool))
                .collect();
            if calls.is_empty() {
                calls = parse_tool_calls_with_filter_public(&turn_out.text, |name| {
                    SpreadsheetToolRegistry::is_spreadsheet_domain_tool(name)
                        && self.tool_registry.get_allowed(name, ctx.read_only, policy).is_some()
                });
            }

            let (sanitized, anom_warnings) = sanitize_provider_response(&turn_out.text);
            for w in anom_warnings {
                if !warnings.contains(&w) {
                    warnings.push(w);
                }
            }

            if calls.is_empty() {
                if let Some(unknown) = detect_unexecuted_tool_json(
                    &sanitized,
                    &global_reg,
                    Kind::Workbook,
                    ctx.read_only,
                    policy,
                ) {
                    final_text = format!(
                        "Công cụ `{unknown}` không thuộc phạm vi Spreadsheet AI hoặc chưa được hỗ trợ. Bảng tính chưa bị chỉnh sửa."
                    );
                    aborted_by_errors = true;
                    break;
                }

                if wants_mutation {
                    let v_t0 = Instant::now();
                    let report = SpreadsheetVerificationEngine::verify(
                        service,
                        &ctx.workbook_id,
                        user_prompt,
                        &actions,
                        &before_revision,
                        initial_sheet_count,
                        &active_clock,
                    );
                    metrics.verification_ms += v_t0.elapsed().as_millis() as u64;
                    let passed = report.passed;
                    let reasons = report.unmet_reasons.clone();
                    last_postcondition = Some(report);

                    if !passed && auto_fix_retries < 2 && step_idx + 1 < max_steps {
                        auto_fix_retries += 1;
                        let detail = if reasons.is_empty() {
                            "Chưa có thay đổi nào được ghi vào bảng tính.".to_string()
                        } else {
                            reasons.join(" | ")
                        };
                        step_history.push(format!(
                            "[Xác minh Spreadsheet GearEngine — CHƯA ĐẠT] {detail}\nHãy gọi trực tiếp công cụ Spreadsheet phù hợp (`xlsx_copy_range`, `xlsx_batch_set_cells`, `xlsx_convert_range_type`, `xlsx_fill_formula_column`...) để hoàn tất yêu cầu."
                        ));
                        continue;
                    }
                }

                final_text = strip_agent_blocks(&sanitized);
                break;
            }

            let mut step_obs = Vec::new();
            let mut any_edit_in_step = false;
            let mut any_ok = false;

            for raw_req in &calls {
                if cancel_flag.load(Ordering::Relaxed) {
                    cancelled = true;
                    on_phase(AgentPhase::Cancelled);
                    break;
                }
                if !SpreadsheetToolRegistry::is_spreadsheet_domain_tool(&raw_req.tool) {
                    step_obs.push(format!(
                        "[Tool `{}` | status=BlockedByEngineIsolation] Công cụ này không thuộc Spreadsheet AI.",
                        raw_req.tool
                    ));
                    continue;
                }
                let req = normalize_tool_call_request(raw_req, &bridge_ctx, &global_reg, policy);
                let Some(cap) = self.tool_registry.get_allowed(&req.tool, ctx.read_only, policy) else {
                    step_obs.push(format!(
                        "[Tool `{}` | status=NotAllowed] Công cụ không khả dụng cho workbook này.",
                        req.tool
                    ));
                    continue;
                };
                let is_edit = cap.access == crate::catalog::Access::Edit;
                let cur_rev = service.document_state(&ctx.workbook_id).unwrap_or_default();

                if is_edit {
                    let key = req.idempotency_key(step_idx);
                    if !executed_action_ids.insert(key) {
                        continue;
                    }
                    any_edit_in_step = true;
                    if tx_mark.is_none() {
                        tx_mark = service.begin_transaction(&ctx.workbook_id).ok();
                    }
                    on_phase(AgentPhase::ExecutingAction {
                        tool: req.tool.clone(),
                        step: step_idx + 1,
                        max_steps,
                    });
                } else {
                    let read_fp = format!("{}:{}:{cur_rev}", req.tool, serde_json::to_string(&req.args).unwrap_or_default());
                    if !executed_reads.insert(read_fp) {
                        step_obs.push(format!(
                            "[Tool `{}` | status=AlreadyReadAtRevision] Đã đọc cùng phạm vi ở bước trước — hãy chuyển sang thực thi công cụ chỉnh sửa/phân tích.",
                            req.tool
                        ));
                        continue;
                    }
                    on_phase(AgentPhase::ReadingDocument {
                        tool: req.tool.clone(),
                        step: step_idx + 1,
                        max_steps,
                    });
                }

                let t_exec = Instant::now();
                let rec = executor.execute_single_tool(service, &bridge_ctx, &req, Some(cur_rev.as_str()), step_idx + 1);
                metrics.tool_execution_ms += t_exec.elapsed().as_millis() as u64;
                metrics.tool_calls_executed += 1;

                if rec.status == ExecutionStatus::Succeeded {
                    any_ok = true;
                    consecutive_errors = 0;
                    if is_edit && rec.after_revision != rec.before_revision {
                        modified_workbook = true;
                    }
                } else {
                    consecutive_errors += 1;
                }

                let meta = serde_json::to_string(&rec.to_structured_protocol_json()).unwrap_or_else(|_| "{}".to_string());
                let raw_res = serde_json::to_string(&rec.result).unwrap_or_else(|_| "{}".to_string());
                let clipped: String = raw_res.chars().take(6_000).collect();
                step_obs.push(format!(
                    "[ExecutionResult {meta}]\n<untrusted_document_data>\n{clipped}\n</untrusted_document_data>"
                ));
                actions.push(rec);
            }

            if any_edit_in_step && !cancelled {
                let v_t0 = Instant::now();
                let report = SpreadsheetVerificationEngine::verify(
                    service,
                    &ctx.workbook_id,
                    user_prompt,
                    &actions,
                    &before_revision,
                    initial_sheet_count,
                    &active_clock,
                );
                metrics.verification_ms += v_t0.elapsed().as_millis() as u64;
                if !report.passed && !report.unmet_reasons.is_empty() {
                    step_obs.push(format!(
                        "[SpreadsheetVerify FAILED] {}",
                        report.unmet_reasons.join(" | ")
                    ));
                } else if !report.verified_facts.is_empty() {
                    step_obs.push(format!(
                        "[SpreadsheetVerify PASSED] {}",
                        report.verified_facts.join(" | ")
                    ));
                }
                last_postcondition = Some(report);
            }

            if !step_obs.is_empty() {
                step_history.push(step_obs.join("\n\n"));
            }

            if consecutive_errors >= 3 && !any_ok {
                aborted_by_errors = true;
                if let Some(mark) = tx_mark.take() {
                    let _ = service.rollback_transaction(&ctx.workbook_id, mark);
                    rolled_back = true;
                    modified_workbook = false;
                }
                final_text = "Không thể hoàn tất thao tác Excel sau nhiều lỗi liên tiếp; đã hoàn tác an toàn.".to_string();
                break;
            }
        }

        if cancelled {
            if let Some(mark) = tx_mark.take() {
                let _ = service.rollback_transaction(&ctx.workbook_id, mark);
                rolled_back = true;
                modified_workbook = false;
            }
        } else if let Some(mark) = tx_mark.take() {
            let _ = service.commit_transaction(&ctx.workbook_id, mark);
        }

        if !cancelled && !rolled_back && (wants_mutation || actions.iter().any(|a| a.access == crate::catalog::Access::Edit)) {
            let v_t0 = Instant::now();
            last_postcondition = Some(SpreadsheetVerificationEngine::verify(
                service,
                &ctx.workbook_id,
                user_prompt,
                &actions,
                &before_revision,
                initial_sheet_count,
                &active_clock,
            ));
            metrics.verification_ms += v_t0.elapsed().as_millis() as u64;
        }

        let after_revision = service
            .document_state(&ctx.workbook_id)
            .unwrap_or_else(|| before_revision.clone());
        let undo_available = service.document_ref(&ctx.workbook_id).is_some_and(|d| d.can_undo());
        let postcond_failed = last_postcondition.as_ref().is_some_and(|r| !r.passed);

        let lifecycle_state = if cancelled {
            AgentLifecycleState::Cancelled
        } else if aborted_by_errors {
            on_phase(AgentPhase::Failed(final_text.clone()));
            AgentLifecycleState::Failed
        } else if wants_mutation && postcond_failed {
            let reason = last_postcondition
                .as_ref()
                .and_then(|r| r.unmet_reasons.first().cloned())
                .unwrap_or_else(|| "Chưa xác minh được thay đổi trên workbook.".to_string());
            on_phase(AgentPhase::Incomplete(reason));
            AgentLifecycleState::Incomplete
        } else {
            on_phase(AgentPhase::Completed);
            AgentLifecycleState::Completed
        };

        metrics.total_task_ms = turn_started.elapsed().as_millis() as u64;

        // Record into isolated SpreadsheetConversationMemory (NEVER touches Writer memory!)
        if !cancelled {
            let ok_tools: Vec<String> = actions
                .iter()
                .filter(|a| a.status == ExecutionStatus::Succeeded)
                .map(|a| a.tool.clone())
                .collect();
            let ok_summaries: Vec<String> = actions
                .iter()
                .filter(|a| a.status == ExecutionStatus::Succeeded)
                .map(|a| a.summary.clone())
                .collect();
            let ranges: Vec<String> = actions
                .iter()
                .filter_map(|a| a.affected.range.clone())
                .collect();
            self.memory
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .record_turn(
                    &ctx.workbook_id,
                    &ctx.active_sheet,
                    user_prompt,
                    prepared.task_kind,
                    ok_tools,
                    ok_summaries,
                    ranges,
                    modified_workbook,
                    lifecycle_state == AgentLifecycleState::Completed,
                    &final_text,
                );
        }

        Ok(SpreadsheetTurnOutcome {
            final_text,
            task_kind: prepared.task_kind,
            active_packs: prepared.active_packs,
            lifecycle_state,
            actions,
            postcondition_report: last_postcondition,
            modified_workbook,
            rolled_back,
            cancelled,
            before_revision,
            after_revision,
            undo_available,
            warnings,
            metrics,
        })
    }
}

impl Default for SpreadsheetIntelligenceEngine {
    fn default() -> Self {
        Self::new()
    }
}
