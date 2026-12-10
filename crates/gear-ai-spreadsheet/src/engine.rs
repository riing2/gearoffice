//! Independent **GearAI Spreadsheet Intelligence Engine** execution loop.
//!
//! Coordinates ONLY Spreadsheet-owned subsystems (`SpreadsheetConfig`, `SpreadsheetExecutionPolicy`,
//! `SpreadsheetTaskPlanner`, `SpreadsheetFastPathResolver`, `SpreadsheetPromptPack`,
//! `SpreadsheetToolRegistry`, `SpreadsheetConversationMemory`, `SpreadsheetVerificationEngine`,
//! `SpreadsheetErrorRecovery`, `SpreadsheetAgentState`, `SpreadsheetTurnMetrics`) connected to
//! GearEngine through [`SpreadsheetWorkbookPort`] and DeepSeek via [`TransportProvider`].

use std::sync::RwLock;
use std::time::Instant;

use gear_ai_transport::{
    CancellationToken, ToolAccess, ToolSchemaSpec, TransportProvider, TransportToolCall,
    TransportTurnRequest, detect_unexecuted_protocol_json, parse_protocol_tool_calls,
    sanitize_wire_response, strip_protocol_blocks, validate_json_args_against_schema,
};
use serde_json::Value;

use crate::config::{SpreadsheetAdaptiveTier, SpreadsheetConfig, SpreadsheetExecutionPolicy};
use crate::context::SpreadsheetContextSnapshot;
use crate::memory::SpreadsheetConversationMemory;
use crate::planner::SpreadsheetTaskPlanner;
use crate::port::SpreadsheetWorkbookPort;
use crate::prompts::{
    SpreadsheetPromptPack, SpreadsheetTaskKind, compose_spreadsheet_system_prompt,
};
use crate::recovery::{SpreadsheetErrorRecovery, SpreadsheetRecoveryAction};
use crate::state::{
    SpreadsheetActionRecord, SpreadsheetActionStatus, SpreadsheetAgentState,
    SpreadsheetLifecycleState, SpreadsheetPhase, SpreadsheetTurnMetrics,
};
use crate::tools::SpreadsheetToolRegistry;
use crate::verify::{SpreadsheetPostconditionReport, SpreadsheetVerificationEngine};

/// Prepared Spreadsheet outbound turn bundle.
#[derive(Clone, Debug)]
pub struct SpreadsheetPreparedTurn {
    pub active_packs: Vec<SpreadsheetPromptPack>,
    pub task_kind: SpreadsheetTaskKind,
    pub resolved_tier: SpreadsheetAdaptiveTier,
    pub fast_path_request: Option<TransportToolCall>,
    pub system_prompt: String,
    pub native_tools: Vec<Value>,
}

/// Complete verified outcome of one Spreadsheet Intelligence turn.
#[derive(Clone, Debug)]
pub struct SpreadsheetTurnOutcome {
    pub workbook_id: String,
    pub final_text: String,
    pub task_kind: SpreadsheetTaskKind,
    pub active_packs: Vec<SpreadsheetPromptPack>,
    pub lifecycle_state: SpreadsheetLifecycleState,
    pub actions: Vec<SpreadsheetActionRecord>,
    pub postcondition_report: Option<SpreadsheetPostconditionReport>,
    pub modified_workbook: bool,
    pub rolled_back: bool,
    pub cancelled: bool,
    pub before_revision: String,
    pub after_revision: String,
    pub warnings: Vec<String>,
    pub metrics: SpreadsheetTurnMetrics,
}

/// Completely independent **GearAI Spreadsheet Intelligence Engine**.
pub struct SpreadsheetIntelligenceEngine {
    pub tool_registry: SpreadsheetToolRegistry,
    pub planner: SpreadsheetTaskPlanner,
    pub verifier: SpreadsheetVerificationEngine,
    pub recovery: SpreadsheetErrorRecovery,
    config: RwLock<SpreadsheetConfig>,
    memory: RwLock<SpreadsheetConversationMemory>,
}

impl SpreadsheetIntelligenceEngine {
    pub fn new() -> Self {
        Self {
            tool_registry: SpreadsheetToolRegistry::new(),
            planner: SpreadsheetTaskPlanner::new(),
            verifier: SpreadsheetVerificationEngine::new(),
            recovery: SpreadsheetErrorRecovery::new(),
            config: RwLock::new(SpreadsheetConfig::default()),
            memory: RwLock::new(SpreadsheetConversationMemory::new()),
        }
    }

    pub fn config(&self) -> SpreadsheetConfig {
        self.config.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set_config(&self, cfg: SpreadsheetConfig) {
        *self.config.write().unwrap_or_else(|e| e.into_inner()) = cfg;
    }

    pub fn set_adaptive_tier(&self, tier: SpreadsheetAdaptiveTier) {
        self.config.write().unwrap_or_else(|e| e.into_inner()).adaptive_tier = tier;
    }

    pub fn memory(&self) -> &RwLock<SpreadsheetConversationMemory> {
        &self.memory
    }

    /// Prepares the isolated Spreadsheet System Prompt, Spreadsheet-only Native Tool Schemas,
    /// active Spreadsheet prompt packs, and Fast Path bulk execution check.
    pub fn prepare_turn(
        &self,
        ctx: &SpreadsheetContextSnapshot,
        raw_catalog: &[ToolSchemaSpec],
        user_prompt: &str,
        policy: &SpreadsheetExecutionPolicy,
    ) -> SpreadsheetPreparedTurn {
        let cfg = self.config();
        let (prior_prompt, mem_block) = {
            let guard = self.memory.read().unwrap_or_else(|e| e.into_inner());
            let prior = guard.last_substantive_prompt(&ctx.workbook_id);
            let formatted = guard.format_for_prompt(&ctx.workbook_id);
            (prior, (!formatted.is_empty()).then_some(formatted))
        };
        let (packs, task_kind, auto_tier, fast_path_request) =
            self.planner
                .plan(user_prompt, ctx, prior_prompt.as_deref(), policy.enable_fast_path);
        let resolved_tier = match cfg.adaptive_tier {
            SpreadsheetAdaptiveTier::Auto => auto_tier,
            explicit => explicit,
        };
        let env_block = ctx.runtime_env.format_for_prompt();
        let context_block = ctx.format_for_prompt();
        let tools_catalog = self
            .tool_registry
            .compact_catalog_text(raw_catalog, ctx.read_only, policy);
        let system_prompt = compose_spreadsheet_system_prompt(
            &packs,
            task_kind,
            &env_block,
            &context_block,
            mem_block.as_deref(),
            &tools_catalog,
        );
        let native_tools = self
            .tool_registry
            .native_tool_schemas(raw_catalog, ctx.read_only, policy);

        SpreadsheetPreparedTurn {
            active_packs: packs,
            task_kind,
            resolved_tier,
            fast_path_request,
            system_prompt,
            native_tools,
        }
    }

    /// Runs a complete, isolated Spreadsheet turn (Fast Path 0-API-call bulk execution OR
    /// multi-step Agent loop) through [`SpreadsheetWorkbookPort`] and [`TransportProvider`].
    pub fn run_turn(
        &self,
        port: &mut dyn SpreadsheetWorkbookPort,
        provider: &dyn TransportProvider,
        user_prompt: &str,
        policy: &SpreadsheetExecutionPolicy,
        cancel: Option<&CancellationToken>,
    ) -> SpreadsheetTurnOutcome {
        let started = Instant::now();
        let cfg = self.config();
        let wb_id = port.workbook_id().to_string();
        let before_rev = port.workbook_revision();
        let initial_sheets = port.worksheet_count();
        let ctx = port.capture_context();
        let raw_catalog = port.raw_tool_catalog();

        let prepared = self.prepare_turn(&ctx, &raw_catalog, user_prompt, policy);
        let mut state = SpreadsheetAgentState::new(
            &wb_id,
            &ctx.active_sheet,
            &before_rev,
            initial_sheets,
            prepared.task_kind,
        );
        let mut metrics = SpreadsheetTurnMetrics {
            resolved_tier: prepared.resolved_tier,
            prompt_chars: prepared.system_prompt.chars().count(),
            tool_schema_count: prepared.native_tools.len(),
            estimated_input_tokens: SpreadsheetTurnMetrics::estimate_tokens(
                prepared.system_prompt.chars().count() + user_prompt.chars().count(),
            ),
            ..Default::default()
        };

        let _ = port.begin_undo_transaction();
        let mut rolled_back = false;
        let mut cancelled = false;
        let mut final_text = String::new();
        let mut last_postcondition: Option<SpreadsheetPostconditionReport> = None;

        // 1. Deterministic Fast Path (0 API calls for unambiguous bulk ops!)
        if let Some(fp_call) = prepared.fast_path_request.clone() {
            state.lifecycle = SpreadsheetLifecycleState::FastPathExecuting;
            state.phase = SpreadsheetPhase::RunningFastPath {
                tool: fp_call.tool.clone(),
            };
            if let Some(spec) =
                self.tool_registry
                    .get_allowed(&raw_catalog, &fp_call.tool, ctx.read_only, policy)
            {
                let tool_t0 = Instant::now();
                let is_mutation = spec.access == ToolAccess::Edit;
                metrics.used_fast_path = true;
                metrics.tool_calls_executed += 1;
                match port.execute_spreadsheet_tool(&fp_call.tool, fp_call.args.clone()) {
                    Ok(out) => {
                        metrics.tool_execution_ms += tool_t0.elapsed().as_millis() as u64;
                        if let Some(rows) = out.result.get("rows_copied").or_else(|| out.result.get("rows_updated")).and_then(Value::as_u64) {
                            metrics.rows_processed += rows as usize;
                        }
                        state.current_revision = out.revision_after.clone();
                        state.actions.push(SpreadsheetActionRecord {
                            step: 1,
                            tool: fp_call.tool.clone(),
                            is_mutation,
                            target_worksheet: fp_call
                                .args
                                .get("sheet")
                                .and_then(Value::as_str)
                                .map(String::from),
                            target_range: fp_call
                                .args
                                .get("target_range")
                                .or_else(|| fp_call.args.get("range"))
                                .and_then(Value::as_str)
                                .map(String::from),
                            status: SpreadsheetActionStatus::Succeeded,
                            summary: out.summary.clone(),
                            result: out.result,
                            error: None,
                        });
                        let ver_t0 = Instant::now();
                        let report = self.verifier.verify(
                            port,
                            prepared.task_kind,
                            &state.actions,
                            &before_rev,
                            initial_sheets,
                            policy.protect_worksheet_count,
                        );
                        metrics.verification_ms += ver_t0.elapsed().as_millis() as u64;
                        state.lifecycle = if report.passed {
                            SpreadsheetLifecycleState::Completed
                        } else {
                            SpreadsheetLifecycleState::Incomplete
                        };
                        state.phase = SpreadsheetPhase::Completed;
                        final_text = format!("Đã thực hiện trực tiếp (Fast Path): {}.", out.summary);
                        last_postcondition = Some(report);
                    }
                    Err(err) => {
                        metrics.tool_execution_ms += tool_t0.elapsed().as_millis() as u64;
                        state.warnings.push(format!("Fast Path fallback do lỗi `{}`: {err}", fp_call.tool));
                    }
                }
            }
        }

        // 2. Multi-step Spreadsheet Agent Loop (when Fast Path did not finish the turn)
        if state.lifecycle != SpreadsheetLifecycleState::Completed {
            let max_steps = prepared
                .resolved_tier
                .max_iterations_for(cfg.max_iterations)
                .clamp(1, 16);
            let history_msgs = self
                .memory
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .to_wire_messages(&wb_id, 6);
            let mut step_observations: Vec<String> = Vec::new();

            for step_idx in 0..max_steps {
                state.step_index = step_idx;
                if cancel.is_some_and(CancellationToken::is_cancelled) {
                    cancelled = true;
                    state.lifecycle = SpreadsheetLifecycleState::Cancelled;
                    rolled_back = port.rollback_undo_transaction().unwrap_or(false);
                    break;
                }

                state.lifecycle = SpreadsheetLifecycleState::Planning;
                state.phase = SpreadsheetPhase::WaitingProvider {
                    step: step_idx + 1,
                    max_steps,
                };
                let step_prompt = if step_observations.is_empty() {
                    user_prompt.to_string()
                } else {
                    format!(
                        "{user_prompt}\n\n[Kết quả thực tế từ GearEngine Spreadsheet sau bước trước]\n{}",
                        step_observations.join("\n\n")
                    )
                };

                let req = TransportTurnRequest {
                    document_kind_tag: "xlsx",
                    system_prompt: prepared.system_prompt.clone(),
                    user_prompt: step_prompt,
                    messages: history_msgs.clone(),
                    native_tools: prepared.native_tools.clone(),
                    agent_step: step_idx,
                    max_tokens_hint: None,
                };

                let net_t0 = Instant::now();
                let resp = match provider.send_turn(&req) {
                    Ok(r) => r,
                    Err(err) => {
                        metrics.network_latency_ms += net_t0.elapsed().as_millis() as u64;
                        match self.recovery.decide_on_provider_error(&state, &err) {
                            SpreadsheetRecoveryAction::RollbackAndAbort(msg) => {
                                rolled_back = port.rollback_undo_transaction().unwrap_or(false);
                                final_text = msg;
                            }
                            SpreadsheetRecoveryAction::FailWithoutRollback(msg)
                            | SpreadsheetRecoveryAction::RetryWithFeedback(msg) => {
                                final_text = msg;
                            }
                        }
                        state.lifecycle = SpreadsheetLifecycleState::Failed;
                        state.phase = SpreadsheetPhase::Failed(err);
                        break;
                    }
                };
                metrics.api_calls += 1;
                metrics.network_latency_ms += net_t0.elapsed().as_millis() as u64;
                metrics.estimated_output_tokens +=
                    SpreadsheetTurnMetrics::estimate_tokens(resp.text.chars().count());

                let mut calls: Vec<TransportToolCall> = if !resp.native_tool_calls.is_empty() {
                    resp.native_tool_calls
                } else {
                    parse_protocol_tool_calls(
                        &resp.text,
                        SpreadsheetToolRegistry::is_spreadsheet_domain_tool,
                    )
                };

                // Strictly block any cross-domain (Writer/Legal/PPTX/PDF) tool call!
                let mut rejected = Vec::new();
                calls.retain(|c| {
                    if SpreadsheetToolRegistry::is_spreadsheet_domain_tool(&c.tool) {
                        true
                    } else {
                        rejected.push(c.tool.clone());
                        false
                    }
                });
                for bad in rejected {
                    state.warnings.push(format!(
                        "Spreadsheet AI đã chặn công cụ ngoài miền Spreadsheet: `{bad}`."
                    ));
                    state.actions.push(SpreadsheetActionRecord {
                        step: step_idx + 1,
                        tool: bad,
                        is_mutation: false,
                        target_worksheet: None,
                        target_range: None,
                        status: SpreadsheetActionStatus::Blocked,
                        summary: "Bị chặn bởi ranh giới cô lập Spreadsheet AI".to_string(),
                        result: Value::Null,
                        error: Some("Cross-engine tool blocked by SpreadsheetToolRegistry".to_string()),
                    });
                }

                if calls.is_empty() {
                    let (sanitized, _) = sanitize_wire_response(&strip_protocol_blocks(&resp.text));
                    let ver_t0 = Instant::now();
                    state.lifecycle = SpreadsheetLifecycleState::Verifying;
                    state.phase = SpreadsheetPhase::VerifyingWorkbook;
                    let report = self.verifier.verify(
                        port,
                        prepared.task_kind,
                        &state.actions,
                        &before_rev,
                        initial_sheets,
                        policy.protect_worksheet_count,
                    );
                    metrics.verification_ms += ver_t0.elapsed().as_millis() as u64;

                    let has_raw_json = detect_unexecuted_protocol_json(&resp.text);
                    if (!report.passed || has_raw_json) && step_idx + 1 < max_steps {
                        match self.recovery.decide_on_unmet_postcondition(&state, &report, policy) {
                            SpreadsheetRecoveryAction::RetryWithFeedback(fb) => {
                                state.auto_fix_retries += 1;
                                step_observations.push(fb);
                                last_postcondition = Some(report);
                                continue;
                            }
                            SpreadsheetRecoveryAction::RollbackAndAbort(msg) => {
                                rolled_back = port.rollback_undo_transaction().unwrap_or(false);
                                final_text = msg;
                                state.lifecycle = SpreadsheetLifecycleState::Failed;
                                last_postcondition = Some(report);
                                break;
                            }
                            SpreadsheetRecoveryAction::FailWithoutRollback(msg) => {
                                final_text = if sanitized.is_empty() { msg } else { sanitized };
                                state.lifecycle = SpreadsheetLifecycleState::Incomplete;
                                last_postcondition = Some(report);
                                break;
                            }
                        }
                    }

                    final_text = sanitized;
                    state.lifecycle = if report.passed {
                        SpreadsheetLifecycleState::Completed
                    } else {
                        SpreadsheetLifecycleState::Incomplete
                    };
                    state.phase = SpreadsheetPhase::Completed;
                    last_postcondition = Some(report);
                    break;
                }

                let batch_t0 = Instant::now();
                state.lifecycle = SpreadsheetLifecycleState::Executing;
                let mut obs_lines = Vec::new();
                for call in calls.into_iter().take(policy.max_tools_per_step) {
                    let Some(spec) =
                        self.tool_registry
                            .get_allowed(&raw_catalog, &call.tool, ctx.read_only, policy)
                    else {
                        state.actions.push(SpreadsheetActionRecord {
                            step: step_idx + 1,
                            tool: call.tool.clone(),
                            is_mutation: false,
                            target_worksheet: None,
                            target_range: None,
                            status: SpreadsheetActionStatus::Blocked,
                            summary: format!("Công cụ `{}` không được phép trong Spreadsheet.", call.tool),
                            result: Value::Null,
                            error: Some("Blocked by SpreadsheetExecutionPolicy".to_string()),
                        });
                        obs_lines.push(format!("- `{}`: BỊ CHẶN bởi chính sách Spreadsheet.", call.tool));
                        continue;
                    };

                    let is_mutation = spec.access == ToolAccess::Edit;
                    state.phase = if is_mutation {
                        SpreadsheetPhase::MutatingWorkbook {
                            tool: call.tool.clone(),
                            step: step_idx + 1,
                            max_steps,
                        }
                    } else {
                        SpreadsheetPhase::ReadingSheet {
                            tool: call.tool.clone(),
                            step: step_idx + 1,
                            max_steps,
                        }
                    };

                    if let Err(schema_err) = validate_json_args_against_schema(&spec.schema, &call.args) {
                        state.actions.push(SpreadsheetActionRecord {
                            step: step_idx + 1,
                            tool: call.tool.clone(),
                            is_mutation,
                            target_worksheet: None,
                            target_range: None,
                            status: SpreadsheetActionStatus::Failed,
                            summary: format!("Tham số không hợp lệ: {schema_err}"),
                            result: Value::Null,
                            error: Some(schema_err.clone()),
                        });
                        obs_lines.push(format!("- `{}` LỖI SCHEMA: {schema_err}", call.tool));
                        continue;
                    }

                    metrics.tool_calls_executed += 1;
                    match port.execute_spreadsheet_tool(&call.tool, call.args.clone()) {
                        Ok(out) => {
                            state.current_revision = out.revision_after.clone();
                            obs_lines.push(format!("- `{}` THÀNH CÔNG: {}", call.tool, out.summary));
                            state.actions.push(SpreadsheetActionRecord {
                                step: step_idx + 1,
                                tool: call.tool,
                                is_mutation,
                                target_worksheet: call
                                    .args
                                    .get("sheet")
                                    .and_then(Value::as_str)
                                    .map(String::from),
                                target_range: call
                                    .args
                                    .get("target_range")
                                    .or_else(|| call.args.get("range"))
                                    .and_then(Value::as_str)
                                    .map(String::from),
                                status: SpreadsheetActionStatus::Succeeded,
                                summary: out.summary,
                                result: out.result,
                                error: None,
                            });
                        }
                        Err(err) => {
                            obs_lines.push(format!("- `{}` LỖI: {err}", call.tool));
                            state.actions.push(SpreadsheetActionRecord {
                                step: step_idx + 1,
                                tool: call.tool,
                                is_mutation,
                                target_worksheet: None,
                                target_range: None,
                                status: SpreadsheetActionStatus::Failed,
                                summary: format!("Lỗi thực thi: {err}"),
                                result: Value::Null,
                                error: Some(err),
                            });
                        }
                    }
                }
                metrics.tool_execution_ms += batch_t0.elapsed().as_millis() as u64;
                step_observations.push(obs_lines.join("\n"));
            }
        }

        if !rolled_back && !cancelled {
            let _ = port.commit_undo_transaction();
        }
        let after_rev = port.workbook_revision();
        let modified_workbook = !rolled_back && (after_rev != before_rev || state.has_successful_mutation());
        let completed = state.lifecycle == SpreadsheetLifecycleState::Completed;

        // Record strictly inside SpreadsheetConversationMemory under `wb_id`.
        {
            let mut mem = self.memory.write().unwrap_or_else(|e| e.into_inner());
            let tools: Vec<String> = state.actions.iter().map(|a| a.tool.clone()).collect();
            let summaries: Vec<String> = state
                .actions
                .iter()
                .filter(|a| a.status == SpreadsheetActionStatus::Succeeded)
                .map(|a| a.summary.clone())
                .collect();
            let ranges: Vec<String> = state
                .actions
                .iter()
                .filter_map(|a| a.target_range.clone())
                .collect();
            mem.record_turn(
                &wb_id,
                &ctx.active_sheet,
                user_prompt,
                prepared.task_kind,
                tools,
                summaries,
                ranges,
                modified_workbook,
                completed,
                &final_text,
            );
        }

        metrics.total_task_ms = started.elapsed().as_millis() as u64;

        SpreadsheetTurnOutcome {
            workbook_id: wb_id,
            final_text,
            task_kind: prepared.task_kind,
            active_packs: prepared.active_packs,
            lifecycle_state: state.lifecycle,
            actions: state.actions,
            postcondition_report: last_postcondition,
            modified_workbook,
            rolled_back,
            cancelled,
            before_revision: before_rev,
            after_revision: after_rev,
            warnings: state.warnings,
            metrics,
        }
    }
}

impl Default for SpreadsheetIntelligenceEngine {
    fn default() -> Self {
        Self::new()
    }
}
