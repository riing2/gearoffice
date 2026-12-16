//! Independent **GearAI Writer Intelligence Engine** execution loop.
//!
//! Coordinates ONLY Writer-owned subsystems (`WriterConfig`, `WriterExecutionPolicy`,
//! `WriterTaskPlanner`, `WriterPromptPack`, `WriterToolRegistry`, `WriterConversationMemory`,
//! `WriterVerificationEngine`, `WriterErrorRecovery`, `WriterAgentState`, `WriterTurnMetrics`)
//! connected to GearEngine through [`WriterDocumentPort`] and DeepSeek via [`TransportProvider`].

use std::sync::RwLock;
use std::time::Instant;

use gear_ai_transport::{
    CancellationToken, ToolAccess, TransportProvider, TransportToolCall, TransportTurnRequest,
    detect_unexecuted_protocol_json, parse_protocol_tool_calls, sanitize_wire_response,
    strip_protocol_blocks, validate_json_args_against_schema,
};
use serde_json::Value;

use crate::config::{WriterAdaptiveTier, WriterConfig, WriterExecutionPolicy};
use crate::context::WriterContextSnapshot;
use crate::memory::WriterConversationMemory;
use crate::planner::{WriterTaskPlan, WriterTaskPlanner};
use crate::port::WriterDocumentPort;
use crate::prompts::{
    WriterOperationScope, WriterPromptPack, compose_writer_system_prompt_with_skill,
};
use crate::skill_engine::{
    ResolvedSkillTurn, SkillId, SkillTokenMetrics, WriterIntent, estimate_tokens,
    route_intent_and_skill,
};
use crate::recovery::{WriterErrorRecovery, WriterRecoveryAction};
use crate::state::{
    WriterActionRecord, WriterActionStatus, WriterAgentState, WriterLifecycleState, WriterPhase,
    WriterTurnMetrics,
};
use crate::tools::WriterToolRegistry;
use crate::verify::{WriterPostconditionReport, WriterVerificationEngine};

/// Prepared Writer outbound turn bundle.
#[derive(Clone, Debug)]
pub struct WriterPreparedTurn {
    pub plan: WriterTaskPlan,
    pub active_packs: Vec<WriterPromptPack>,
    pub scope: WriterOperationScope,
    pub resolved_tier: WriterAdaptiveTier,
    pub include_legal: bool,
    pub resolved_skill: ResolvedSkillTurn,
    pub token_metrics: SkillTokenMetrics,
    pub system_prompt: String,
    pub native_tools: Vec<Value>,
}

/// Complete verified outcome of one Writer Intelligence turn.
#[derive(Clone, Debug)]
pub struct WriterTurnOutcome {
    pub document_id: String,
    pub final_text: String,
    pub scope: WriterOperationScope,
    pub active_packs: Vec<WriterPromptPack>,
    pub lifecycle_state: WriterLifecycleState,
    pub actions: Vec<WriterActionRecord>,
    pub postcondition_report: Option<WriterPostconditionReport>,
    pub modified_document: bool,
    pub rolled_back: bool,
    pub cancelled: bool,
    pub before_revision: String,
    pub after_revision: String,
    pub warnings: Vec<String>,
    pub metrics: WriterTurnMetrics,
}

/// Completely independent **GearAI Writer Intelligence Engine**.
pub struct WriterIntelligenceEngine {
    pub tool_registry: WriterToolRegistry,
    pub planner: WriterTaskPlanner,
    pub verifier: WriterVerificationEngine,
    pub recovery: WriterErrorRecovery,
    config: RwLock<WriterConfig>,
    memory: RwLock<WriterConversationMemory>,
}

impl WriterIntelligenceEngine {
    pub fn new() -> Self {
        Self {
            tool_registry: WriterToolRegistry::new(),
            planner: WriterTaskPlanner::new(),
            verifier: WriterVerificationEngine::new(),
            recovery: WriterErrorRecovery::new(),
            config: RwLock::new(WriterConfig::default()),
            memory: RwLock::new(WriterConversationMemory::new()),
        }
    }

    pub fn config(&self) -> WriterConfig {
        self.config.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set_config(&self, cfg: WriterConfig) {
        *self.config.write().unwrap_or_else(|e| e.into_inner()) = cfg;
    }

    pub fn set_adaptive_tier(&self, tier: WriterAdaptiveTier) {
        self.config.write().unwrap_or_else(|e| e.into_inner()).adaptive_tier = tier;
    }

    pub fn set_selected_skill(&self, skill: Option<SkillId>) {
        self.config.write().unwrap_or_else(|e| e.into_inner()).selected_skill = skill;
    }

    pub fn memory(&self) -> &RwLock<WriterConversationMemory> {
        &self.memory
    }

    /// Prepares the isolated Writer System Prompt, Writer-only Native Tool Schemas,
    /// active Writer prompt packs, and Writer task plan.
    pub fn prepare_turn(
        &self,
        ctx: &WriterContextSnapshot,
        raw_catalog: &[gear_ai_transport::ToolSchemaSpec],
        user_prompt: &str,
        policy: &WriterExecutionPolicy,
    ) -> WriterPreparedTurn {
        let cfg = self.config();
        let has_sel = ctx.selected_text.as_deref().is_some_and(|s| !s.trim().is_empty());
        let resolved_skill = route_intent_and_skill(user_prompt, cfg.selected_skill, ctx.is_empty);
        let plan = self.planner.plan(user_prompt, ctx.is_empty, has_sel);
        let effective_scope = match resolved_skill.intent {
            WriterIntent::Chat | WriterIntent::Question => WriterOperationScope::AnswerQuestion,
            WriterIntent::Review => WriterOperationScope::ReviewDocument,
            WriterIntent::Format => WriterOperationScope::FormatDocument,
            WriterIntent::Edit => {
                if has_sel {
                    WriterOperationScope::ReplaceSelection
                } else {
                    WriterOperationScope::EditExistingContent
                }
            }
            WriterIntent::Create => WriterOperationScope::CreateDocument,
        };
        let resolved_tier = match cfg.adaptive_tier {
            WriterAdaptiveTier::Auto => plan.recommended_tier,
            explicit => explicit,
        };
        // Only load legal tools for administrative/legal tasks — NEVER for News or casual Chat!
        let is_news_skill = matches!(resolved_skill.skill, Some(SkillId::News(_)));
        let include_legal = !is_news_skill
            && resolved_skill.intent != WriterIntent::Chat
            && plan.include_legal_tools
            && policy.allow_legal_tools;
        let mem_block = {
            let guard = self.memory.read().unwrap_or_else(|e| e.into_inner());
            let formatted = guard.format_for_prompt(&ctx.document_id);
            (!formatted.is_empty()).then_some(formatted)
        };
        let env_block = ctx.runtime_env.format_for_prompt();
        let context_block = ctx.format_for_prompt();
        let tools_catalog =
            self.tool_registry
                .compact_catalog_text(raw_catalog, ctx.read_only, policy, include_legal);
        let system_prompt = compose_writer_system_prompt_with_skill(
            &plan.active_packs,
            effective_scope,
            resolved_skill.skill,
            &env_block,
            &context_block,
            mem_block.as_deref(),
            &tools_catalog,
        );
        let token_metrics = SkillTokenMetrics {
            skill_id: resolved_skill.skill.map(|s| s.id().to_string()),
            prompt_chars: system_prompt.chars().count(),
            estimated_prompt_tokens: estimate_tokens(&system_prompt),
            api_calls: 0,
        };
        let native_tools =
            self.tool_registry
                .native_tool_schemas(raw_catalog, ctx.read_only, policy, include_legal);

        WriterPreparedTurn {
            active_packs: plan.active_packs.clone(),
            scope: effective_scope,
            resolved_tier,
            include_legal,
            resolved_skill,
            token_metrics,
            plan,
            system_prompt,
            native_tools,
        }
    }

    /// Runs a complete, isolated Writer turn through [`WriterDocumentPort`] and [`TransportProvider`].
    pub fn run_turn(
        &self,
        port: &mut dyn WriterDocumentPort,
        provider: &dyn TransportProvider,
        user_prompt: &str,
        policy: &WriterExecutionPolicy,
        cancel: Option<&CancellationToken>,
    ) -> WriterTurnOutcome {
        let started = Instant::now();
        let cfg = self.config();
        let before_rev = port.document_revision();
        let doc_id = port.document_id().to_string();
        let ctx = port.capture_context(cfg.context_budget_chars);
        let raw_catalog = port.raw_tool_catalog();

        let prepared = self.prepare_turn(&ctx, &raw_catalog, user_prompt, policy);
        let max_steps = prepared
            .resolved_tier
            .max_iterations_for(cfg.max_iterations)
            .clamp(1, 16);

        let mut state = WriterAgentState::new(&doc_id, &before_rev, prepared.scope);
        let mut metrics = WriterTurnMetrics {
            resolved_tier: prepared.resolved_tier,
            prompt_chars: prepared.system_prompt.chars().count(),
            tool_schema_count: prepared.native_tools.len(),
            estimated_input_tokens: WriterTurnMetrics::estimate_tokens(
                prepared.system_prompt.chars().count() + user_prompt.chars().count(),
            ),
            ..Default::default()
        };

        let history_msgs = self
            .memory
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .to_wire_messages(&doc_id, 6);

        let mut step_observations: Vec<String> = Vec::new();
        let mut final_text = String::new();
        let mut rolled_back = false;
        let mut cancelled = false;
        let mut last_postcondition: Option<WriterPostconditionReport> = None;
        let _ = port.begin_undo_transaction();

        for step_idx in 0..max_steps {
            state.step_index = step_idx;
            if cancel.is_some_and(CancellationToken::is_cancelled) {
                cancelled = true;
                state.lifecycle = WriterLifecycleState::Cancelled;
                rolled_back = port.rollback_undo_transaction().unwrap_or(false);
                break;
            }

            state.lifecycle = WriterLifecycleState::Planning;
            state.phase = WriterPhase::WaitingProvider {
                step: step_idx + 1,
                max_steps,
            };

            let step_prompt = if step_observations.is_empty() {
                user_prompt.to_string()
            } else {
                format!(
                    "{user_prompt}\n\n[Kết quả thực tế từ GearEngine Writer sau bước trước]\n{}",
                    step_observations.join("\n\n")
                )
            };

            let req = TransportTurnRequest {
                document_kind_tag: "docx",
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
                        WriterRecoveryAction::RollbackAndAbort(msg) => {
                            rolled_back = port.rollback_undo_transaction().unwrap_or(false);
                            final_text = msg;
                        }
                        WriterRecoveryAction::FailWithoutRollback(msg)
                        | WriterRecoveryAction::RetryWithFeedback(msg) => {
                            final_text = msg;
                        }
                    }
                    state.lifecycle = WriterLifecycleState::Failed;
                    state.phase = WriterPhase::Failed(err);
                    break;
                }
            };
            metrics.api_calls += 1;
            metrics.network_latency_ms += net_t0.elapsed().as_millis() as u64;
            metrics.estimated_output_tokens +=
                WriterTurnMetrics::estimate_tokens(resp.text.chars().count());

            let mut calls: Vec<TransportToolCall> = if !resp.native_tool_calls.is_empty() {
                resp.native_tool_calls
            } else {
                parse_protocol_tool_calls(&resp.text, WriterToolRegistry::is_writer_domain_tool)
            };

            // Strictly enforce Writer-domain tool isolation before execution!
            let mut rejected_cross_domain = Vec::new();
            calls.retain(|c| {
                if WriterToolRegistry::is_writer_domain_tool(&c.tool) {
                    true
                } else {
                    rejected_cross_domain.push(c.tool.clone());
                    false
                }
            });
            for bad in rejected_cross_domain {
                state.warnings.push(format!(
                    "Writer AI đã chặn công cụ ngoài miền Writer: `{bad}`."
                ));
                state.actions.push(WriterActionRecord {
                    step: step_idx + 1,
                    tool: bad,
                    is_mutation: false,
                    status: WriterActionStatus::Blocked,
                    summary: "Bị chặn bởi ranh giới cô lập Writer AI".to_string(),
                    result: Value::Null,
                    error: Some("Cross-engine tool blocked by WriterToolRegistry".to_string()),
                });
            }

            if calls.is_empty() {
                let (sanitized, _) = sanitize_wire_response(&strip_protocol_blocks(&resp.text));
                let ver_t0 = Instant::now();
                state.lifecycle = WriterLifecycleState::Verifying;
                state.phase = WriterPhase::VerifyingQuality;
                let report = self.verifier.verify(
                    port,
                    prepared.scope,
                    &state.actions,
                    &before_rev,
                    policy.forbid_control_markers,
                );
                metrics.verification_ms += ver_t0.elapsed().as_millis() as u64;

                let has_raw_json = detect_unexecuted_protocol_json(&resp.text);
                if (!report.passed || has_raw_json) && step_idx + 1 < max_steps {
                    match self.recovery.decide_on_unmet_postcondition(&state, &report, policy) {
                        WriterRecoveryAction::RetryWithFeedback(fb) => {
                            state.auto_fix_retries += 1;
                            step_observations.push(fb);
                            last_postcondition = Some(report);
                            continue;
                        }
                        WriterRecoveryAction::RollbackAndAbort(msg) => {
                            rolled_back = port.rollback_undo_transaction().unwrap_or(false);
                            final_text = msg;
                            state.lifecycle = WriterLifecycleState::Failed;
                            last_postcondition = Some(report);
                            break;
                        }
                        WriterRecoveryAction::FailWithoutRollback(msg) => {
                            final_text = if sanitized.is_empty() { msg } else { sanitized };
                            state.lifecycle = WriterLifecycleState::Incomplete;
                            last_postcondition = Some(report);
                            break;
                        }
                    }
                }

                final_text = sanitized;
                state.lifecycle = if report.passed {
                    WriterLifecycleState::Completed
                } else {
                    WriterLifecycleState::Incomplete
                };
                state.phase = WriterPhase::Completed;
                last_postcondition = Some(report);
                break;
            }

            // Execute bounded Writer tool batch
            let batch_t0 = Instant::now();
            state.lifecycle = WriterLifecycleState::Executing;
            let mut obs_lines = Vec::new();
            for call in calls.into_iter().take(policy.max_tools_per_step) {
                let Some(spec) =
                    self.tool_registry
                        .get_allowed(&raw_catalog, &call.tool, ctx.read_only, policy)
                else {
                    state.actions.push(WriterActionRecord {
                        step: step_idx + 1,
                        tool: call.tool.clone(),
                        is_mutation: false,
                        status: WriterActionStatus::Blocked,
                        summary: format!("Công cụ `{}` không được phép trong Writer.", call.tool),
                        result: Value::Null,
                        error: Some("Blocked by WriterExecutionPolicy".to_string()),
                    });
                    obs_lines.push(format!("- `{}`: BỊ CHẶN bởi chính sách Writer.", call.tool));
                    continue;
                };

                let is_mutation = spec.access == ToolAccess::Edit;
                state.phase = if is_mutation {
                    WriterPhase::EditingDocument {
                        tool: call.tool.clone(),
                        step: step_idx + 1,
                        max_steps,
                    }
                } else {
                    WriterPhase::ReadingDocument {
                        tool: call.tool.clone(),
                        step: step_idx + 1,
                        max_steps,
                    }
                };

                if let Err(schema_err) = validate_json_args_against_schema(&spec.schema, &call.args) {
                    state.actions.push(WriterActionRecord {
                        step: step_idx + 1,
                        tool: call.tool.clone(),
                        is_mutation,
                        status: WriterActionStatus::Failed,
                        summary: format!("Tham số không hợp lệ: {schema_err}"),
                        result: Value::Null,
                        error: Some(schema_err.clone()),
                    });
                    obs_lines.push(format!("- `{}` LỖI SCHEMA: {schema_err}", call.tool));
                    continue;
                }

                metrics.tool_calls_executed += 1;
                match port.execute_writer_tool(&call.tool, call.args.clone()) {
                    Ok(out) => {
                        state.current_revision = out.revision_after.clone();
                        obs_lines.push(format!("- `{}` THÀNH CÔNG: {}", call.tool, out.summary));
                        state.actions.push(WriterActionRecord {
                            step: step_idx + 1,
                            tool: call.tool,
                            is_mutation,
                            status: WriterActionStatus::Succeeded,
                            summary: out.summary,
                            result: out.result,
                            error: None,
                        });
                    }
                    Err(err) => {
                        obs_lines.push(format!("- `{}` LỖI: {err}", call.tool));
                        state.actions.push(WriterActionRecord {
                            step: step_idx + 1,
                            tool: call.tool,
                            is_mutation,
                            status: WriterActionStatus::Failed,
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

        if !rolled_back && !cancelled {
            let _ = port.commit_undo_transaction();
        }
        let after_rev = port.document_revision();
        let modified_document = !rolled_back && (after_rev != before_rev || state.has_successful_mutation());
        let completed = state.lifecycle == WriterLifecycleState::Completed;

        // Record strictly inside WriterConversationMemory under `doc_id`.
        {
            let mut mem = self.memory.write().unwrap_or_else(|e| e.into_inner());
            let tools: Vec<String> = state.actions.iter().map(|a| a.tool.clone()).collect();
            let summaries: Vec<String> = state
                .actions
                .iter()
                .filter(|a| a.status == WriterActionStatus::Succeeded)
                .map(|a| a.summary.clone())
                .collect();
            mem.record_turn(
                &doc_id,
                user_prompt,
                prepared.scope,
                tools,
                summaries,
                modified_document,
                completed,
                &final_text,
            );
        }

        metrics.total_task_ms = started.elapsed().as_millis() as u64;

        WriterTurnOutcome {
            document_id: doc_id,
            final_text,
            scope: prepared.scope,
            active_packs: prepared.active_packs,
            lifecycle_state: state.lifecycle,
            actions: state.actions,
            postcondition_report: last_postcondition,
            modified_document,
            rolled_back,
            cancelled,
            before_revision: before_rev,
            after_revision: after_rev,
            warnings: state.warnings,
            metrics,
        }
    }
}

impl Default for WriterIntelligenceEngine {
    fn default() -> Self {
        Self::new()
    }
}
