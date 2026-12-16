//! Independent **GearAI Writer Intelligence Engine** (§2 & §§4–13).
//!
//! Owns its own:
//! - Modular Writer System Prompts ([`prompts`])
//! - Writer Context Manager ([`context`])
//! - Writer-only Tool Registry ([`tools`]) — ZERO Excel/PowerPoint tools
//! - Writer Document-Scoped Conversation Memory ([`memory`])
//! - Writer Verification & Document Review Engine ([`verify`])
//! - Writer Execution Loop (`run_turn`) & Turn Metrics ([`AiTurnMetrics`])

pub mod context;
pub mod memory;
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
    sanitize_provider_response, strip_agent_blocks,
};
use crate::clock::RuntimeClockSnapshot;
use crate::gear_ai::{AdaptiveTier, AiTurnMetrics, EngineKind, SpecializedEngineConfig};
use crate::service::Service;
use ibis_formats::Kind;

use self::context::WriterContextSnapshot;
use self::memory::WriterConversationMemory;
use self::prompts::{
    WriterOperationScope, WriterPromptPack, compose_writer_system_prompt, select_writer_packs,
};
use self::tools::WriterToolRegistry;
use self::verify::WriterVerificationEngine;

/// Prepared outbound request package produced by [`WriterIntelligenceEngine::prepare_turn`].
#[derive(Clone, Debug)]
pub struct WriterPreparedTurn {
    pub active_packs: Vec<WriterPromptPack>,
    pub scope: WriterOperationScope,
    pub resolved_tier: AdaptiveTier,
    pub include_legal: bool,
    /// True when the turn is strictly read-only (`ctx.read_only` OR `WriterIntent::Chat | Question`).
    pub read_only_turn: bool,
    pub intent: gear_ai_writer::WriterIntent,
    pub active_skill: Option<gear_ai_writer::SkillId>,
    pub system_prompt: String,
    pub runtime_protocol: String,
    pub native_tools: Vec<Value>,
}

/// Complete verified outcome of one Writer Intelligence turn.
#[derive(Clone, Debug)]
pub struct WriterTurnOutcome {
    pub final_text: String,
    pub scope: WriterOperationScope,
    pub active_packs: Vec<WriterPromptPack>,
    pub lifecycle_state: AgentLifecycleState,
    pub actions: Vec<ActionExecutionRecord>,
    pub postcondition_report: Option<PostconditionReport>,
    pub modified_document: bool,
    pub rolled_back: bool,
    pub cancelled: bool,
    pub before_revision: String,
    pub after_revision: String,
    pub undo_available: bool,
    pub warnings: Vec<String>,
    pub metrics: AiTurnMetrics,
}

/// Independent **GearAI Writer Intelligence Engine**.
pub struct WriterIntelligenceEngine {
    pub tool_registry: WriterToolRegistry,
    config: RwLock<SpecializedEngineConfig>,
    memory: RwLock<WriterConversationMemory>,
    /// Explicit user-selected Skill from the `[Tự động ▾]` UI picker (`None` = Auto-route).
    selected_skill: RwLock<Option<gear_ai_writer::SkillId>>,
}

impl WriterIntelligenceEngine {
    pub fn new() -> Self {
        Self {
            tool_registry: WriterToolRegistry::new(),
            config: RwLock::new(SpecializedEngineConfig::writer_default()),
            memory: RwLock::new(WriterConversationMemory::new()),
            selected_skill: RwLock::new(None),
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

    pub fn selected_skill(&self) -> Option<gear_ai_writer::SkillId> {
        *self.selected_skill.read().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_selected_skill(&self, skill: Option<gear_ai_writer::SkillId>) {
        *self.selected_skill.write().unwrap_or_else(|e| e.into_inner()) = skill;
    }

    pub fn memory(&self) -> &RwLock<WriterConversationMemory> {
        &self.memory
    }

    /// Prepares the isolated Writer System Prompt, Writer-only Native Tool Schemas,
    /// active Writer prompt packs, and Writer runtime protocol header.
    pub fn prepare_turn(
        &self,
        ctx: &WriterContextSnapshot,
        user_prompt: &str,
        policy: &PermissionPolicy,
    ) -> WriterPreparedTurn {
        let cfg = self.config();
        let has_sel = ctx.selected_text.as_deref().is_some_and(|s| !s.trim().is_empty());
        let resolved_skill = gear_ai_writer::route_intent_and_skill(
            user_prompt,
            self.selected_skill(),
            ctx.is_empty,
        );
        let (raw_packs, raw_scope, auto_tier) = select_writer_packs(user_prompt, ctx.is_empty, has_sel);
        let scope = match resolved_skill.intent {
            gear_ai_writer::WriterIntent::Chat | gear_ai_writer::WriterIntent::Question => {
                WriterOperationScope::AnswerQuestion
            }
            gear_ai_writer::WriterIntent::Review => WriterOperationScope::ReviewDocument,
            gear_ai_writer::WriterIntent::Format => WriterOperationScope::FormatDocument,
            gear_ai_writer::WriterIntent::Edit => {
                if has_sel {
                    WriterOperationScope::ReplaceSelection
                } else {
                    WriterOperationScope::EditExistingContent
                }
            }
            gear_ai_writer::WriterIntent::Create => WriterOperationScope::CreateDocument,
        };
        let _ = raw_scope;
        let resolved_tier = match cfg.adaptive_tier {
            AdaptiveTier::Auto => auto_tier,
            explicit => explicit,
        };
        let is_chat_or_question = matches!(
            resolved_skill.intent,
            gear_ai_writer::WriterIntent::Chat | gear_ai_writer::WriterIntent::Question
        );
        let confirmed_commit = gear_ai_writer::is_commit_confirmation(user_prompt);
        // Draft-First Policy: when creating a new document/article, draft & discuss inside the chat
        // FIRST and ONLY unlock Word write tools once the user explicitly confirms ("chốt" / "xuất Word").
        let awaiting_user_confirm =
            resolved_skill.intent == gear_ai_writer::WriterIntent::Create && !confirmed_commit;
        let read_only_turn =
            ctx.read_only || (!confirmed_commit && (is_chat_or_question || awaiting_user_confirm));
        let scope = if confirmed_commit && is_chat_or_question {
            WriterOperationScope::CreateDocument
        } else {
            scope
        };

        // STRICT SKILL ISOLATION:
        // - News skill: load ONLY Core + that single News skill (ZERO NĐ30 / Administrative / Legal packs!)
        // - Editing skill: load ONLY Core + DocumentEditing (ZERO NĐ30 unless explicitly Formatting)
        // - Chat/Question: load ONLY Core (ZERO NĐ30 write packs, ALL write tools locked!)
        // - Admin skill: load Core + AdministrativeWriting (+ LegalIntelligence when needed)
        let packs: Vec<WriterPromptPack> = match resolved_skill.skill {
            Some(gear_ai_writer::SkillId::News(_)) => vec![WriterPromptPack::Core],
            Some(gear_ai_writer::SkillId::Editing(_)) => {
                vec![WriterPromptPack::Core, WriterPromptPack::DocumentEditing]
            }
            Some(gear_ai_writer::SkillId::Admin(_)) => {
                let mut p = vec![WriterPromptPack::Core, WriterPromptPack::AdministrativeWriting];
                if raw_packs.contains(&WriterPromptPack::LegalIntelligence) {
                    p.push(WriterPromptPack::LegalIntelligence);
                }
                p
            }
            None if is_chat_or_question => vec![WriterPromptPack::Core],
            None => raw_packs,
        };

        let is_news_skill = matches!(resolved_skill.skill, Some(gear_ai_writer::SkillId::News(_)));
        let include_legal = !is_news_skill
            && !is_chat_or_question
            && (packs.contains(&WriterPromptPack::LegalIntelligence)
                || packs.contains(&WriterPromptPack::AdministrativeWriting));

        // When Chat/Question, pass `read_only_turn = true` so ALL document-mutation tools are
        // completely removed from both the prompt catalog and native OpenAI/Gemini tool schemas.
        let catalog_txt = self
            .tool_registry
            .compact_catalog_text(read_only_turn, policy, include_legal);
        let native_tools = self
            .tool_registry
            .to_openai_tools_json(read_only_turn, policy, include_legal);
        let mem_block = self
            .memory
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .format_for_prompt(&ctx.document_id);
        let env_block = ctx.runtime_env.format_prompt_block();
        let context_block = ctx.format_for_prompt();

        let mut system_prompt = compose_writer_system_prompt(
            &packs,
            scope,
            &env_block,
            &context_block,
            (!mem_block.is_empty()).then_some(mem_block.as_str()),
            &catalog_txt,
        );
        // Inject ONLY the single active Skill's rules & schema contract (GearAI Skill Engine 1.0).
        if let Some(sk) = resolved_skill.skill {
            let skill_block = sk.render_prompt_block();
            system_prompt = format!("{skill_block}\n\n{system_prompt}");
        }
        if is_chat_or_question && !confirmed_commit {
            system_prompt.push_str(
                "\n\n[KHÓA GHI TÀI LIỆU — CHẾ ĐỘ TRÒ CHUYỆN/HỎI ĐÁP]\n\
                 Người dùng đang chào hỏi, tư vấn hoặc hỏi đáp. Tuyệt đối KHÔNG sửa hay ghi nội dung vào tài liệu Word; chỉ trả lời tự nhiên trong khung chat.",
            );
        } else if awaiting_user_confirm {
            system_prompt.push_str(
                "\n\n[CHẾ ĐỘ THẢO LUẬN & CHỐT BẢN THẢO — CHƯA XUẤT RA WORD]\n\
                 Người dùng chưa chốt để xuất ra trang Word. Hãy soạn bản thảo đầy đủ, rõ ràng, đúng bố cục của skill hiện tại NGAY TRONG KHUNG CHAT để người dùng đọc, góp ý hoặc bổ sung dữ kiện. TUYỆT ĐỐI KHÔNG ghi hay xuất ra Word ở bước này. Cuối câu trả lời, hỏi ngắn gọn: \"Bạn xem bản thảo này ổn chưa — cần chỉnh gì bảo mình, khi nào ưng ý thì nhắn **chốt** (hoặc bấm **Chốt & xuất Word**) để mình đưa lên trang Word nhé.\"",
            );
        } else if confirmed_commit {
            system_prompt.push_str(
                "\n\n[NGƯỜI DÙNG ĐÃ CHỐT BẢN THẢO — XUẤT VÀO WORD 1 LẦN DUY NHẤT]\n\
                 Người dùng đã xác nhận chốt nội dung. Hãy gọi `docx_create_structured_document` ĐÚNG 1 LẦN với đầy đủ nội dung đã thống nhất trong hội thoại (đúng schema `news_draft` nếu là tin bài, hoặc `blocks` chuẩn NĐ30 nếu là văn bản hành chính) để dựng hoàn chỉnh lên trang Word.",
            );
        }
        let budget = resolved_tier.context_budget_chars(cfg.context_budget_chars);
        if system_prompt.chars().count() > budget {
            system_prompt = system_prompt.chars().take(budget).collect();
        }

        let runtime_protocol = format!(
            "[GEARAI WRITER INTELLIGENCE | {} công cụ Writer | Chế độ: {}]\n\
             {env_block}\n\
             Tài liệu Word: \"{}\" | Revision: `{}` | {} đoạn, {} bảng (~{} từ).\n\
             - Gọi trực tiếp công cụ Writer (ưu tiên native tool calling; tuyệt đối không xuất thẻ DSML thô; không tự bịa thông tin cá nhân/pháp lý; không tạo lại toàn bộ tài liệu nếu chỉ cần sửa cục bộ).",
            native_tools.len(),
            resolved_tier.label_vi(),
            ctx.document_title,
            ctx.revision,
            ctx.paragraph_count,
            ctx.table_count,
            ctx.word_count,
        );

        WriterPreparedTurn {
            active_packs: packs,
            scope,
            resolved_tier,
            include_legal,
            read_only_turn,
            intent: resolved_skill.intent,
            active_skill: resolved_skill.skill,
            system_prompt,
            runtime_protocol,
            native_tools,
        }
    }

    /// Runs the dedicated Writer Agent Execution Loop (§28):
    /// Understand Writing Intent -> Read Context -> Generate/Edit Structured Content ->
    /// Apply Writer Commands -> Validate Document Model -> Final Response.
    #[allow(clippy::too_many_arguments)]
    pub fn run_turn(
        &self,
        service: &mut Service,
        ctx: &WriterContextSnapshot,
        user_prompt: &str,
        provider: &mut dyn AiProvider,
        policy: &PermissionPolicy,
        cancel_flag: &AtomicBool,
        mut on_phase: impl FnMut(AgentPhase),
    ) -> Result<WriterTurnOutcome, String> {
        let turn_started = Instant::now();
        let cfg = self.config();
        let prepared = self.prepare_turn(ctx, user_prompt, policy);
        let max_steps = prepared.resolved_tier.max_steps_for(cfg.max_iterations);
        let active_clock: RuntimeClockSnapshot = ctx.runtime_env.clock.clone();
        let wants_mutation = !prepared.read_only_turn && is_mutation_intent(user_prompt);
        let before_revision = service
            .document_state(&ctx.document_id)
            .unwrap_or_else(|| ctx.revision.clone());

        let global_reg = DynamicToolRegistry::new();
        let executor = AgentController::new(
            &global_reg,
            AgentConfig {
                policy: policy.clone(),
                ..AgentConfig::default()
            },
        );
        let bridge_ctx = DocumentContext {
            document_id: ctx.document_id.clone(),
            kind: Kind::Document,
            file_name: ctx.document_title.clone(),
            revision: before_revision.clone(),
            read_only: prepared.read_only_turn,
            dirty: ctx.dirty,
            active_sheet: None,
            selected_range: None,
            cursor_position: ctx.cursor_position.clone(),
            active_slide: None,
            selected_shape_id: None,
            selected_text: ctx.selected_text.clone(),
            document_summary: ctx.scoped_excerpt.clone(),
            uploaded_doc_name: ctx.uploaded_doc_name.clone(),
            uploaded_doc_text: ctx.uploaded_doc_text.clone(),
            runtime_env: ctx.runtime_env.clone(),
        };

        let mut actions: Vec<ActionExecutionRecord> = Vec::new();
        let mut step_history: Vec<String> = Vec::new();
        let mut executed_action_ids: HashSet<String> = HashSet::new();
        let mut executed_reads: HashSet<String> = HashSet::new();
        let mut tx_mark: Option<ibis_doc_model::GestureMark> = None;
        let mut warnings: Vec<String> = Vec::new();
        let mut last_postcondition: Option<PostconditionReport> = None;
        let mut final_text = String::new();
        let mut modified_document = false;
        let mut rolled_back = false;
        let mut cancelled = false;
        let mut consecutive_errors = 0usize;
        let mut auto_fix_retries = 0usize;
        let mut aborted_by_errors = false;

        let mut metrics = AiTurnMetrics {
            engine: Some(EngineKind::Writer),
            resolved_tier: prepared.resolved_tier,
            used_fast_path: false,
            prompt_chars: prepared.system_prompt.chars().count() + user_prompt.chars().count(),
            tool_schema_count: prepared.native_tools.len(),
            ..Default::default()
        };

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
                document_kind: Kind::Document,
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
                        let _ = service.rollback_transaction(&ctx.document_id, mark);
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

            // 1. Parse strictly against WriterToolRegistry (rejects ALL xlsx_* / pptx_* / unregistered calls!)
            let mut calls: Vec<ToolCallRequest> = turn_out
                .native_tool_calls
                .into_iter()
                .filter(|c| WriterToolRegistry::is_writer_domain_tool(&c.tool))
                .collect();
            if calls.is_empty() {
                calls = parse_tool_calls_with_filter_public(&turn_out.text, |name| {
                    WriterToolRegistry::is_writer_domain_tool(name)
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
                    Kind::Document,
                    ctx.read_only,
                    policy,
                ) {
                    final_text = format!(
                        "Công cụ `{unknown}` không thuộc phạm vi Writer AI hoặc chưa được hỗ trợ. Tài liệu chưa bị chỉnh sửa."
                    );
                    aborted_by_errors = true;
                    break;
                }

                if wants_mutation {
                    let v_t0 = Instant::now();
                    let report = WriterVerificationEngine::verify(
                        service,
                        &ctx.document_id,
                        user_prompt,
                        &actions,
                        &before_revision,
                        &active_clock,
                    );
                    metrics.verification_ms += v_t0.elapsed().as_millis() as u64;
                    let passed = report.passed;
                    let reasons = report.unmet_reasons.clone();
                    last_postcondition = Some(report);

                    if !passed && auto_fix_retries < 2 && step_idx + 1 < max_steps {
                        auto_fix_retries += 1;
                        let detail = if reasons.is_empty() {
                            "Chưa có thay đổi nào được ghi vào tài liệu Word.".to_string()
                        } else {
                            reasons.join(" | ")
                        };
                        step_history.push(format!(
                            "[Xác minh Writer GearEngine — CHƯA ĐẠT] {detail}\nHãy gọi trực tiếp công cụ Writer phù hợp để hoàn tất yêu cầu."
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
                if !WriterToolRegistry::is_writer_domain_tool(&raw_req.tool) {
                    step_obs.push(format!(
                        "[Tool `{}` | status=BlockedByEngineIsolation] Công cụ này không thuộc Writer AI.",
                        raw_req.tool
                    ));
                    continue;
                }
                let req = normalize_tool_call_request(raw_req, &bridge_ctx, &global_reg, policy);
                let Some(cap) = self.tool_registry.get_allowed(&req.tool, ctx.read_only, policy) else {
                    step_obs.push(format!(
                        "[Tool `{}` | status=NotAllowed] Công cụ không khả dụng cho tài liệu Word này.",
                        req.tool
                    ));
                    continue;
                };
                let is_edit = cap.access == crate::catalog::Access::Edit;
                let cur_rev = service.document_state(&ctx.document_id).unwrap_or_default();

                if is_edit {
                    let key = req.idempotency_key(step_idx);
                    if !executed_action_ids.insert(key) {
                        continue;
                    }
                    any_edit_in_step = true;
                    if tx_mark.is_none() {
                        tx_mark = service.begin_transaction(&ctx.document_id).ok();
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
                            "[Tool `{}` | status=AlreadyReadAtRevision] Đã đọc cùng phạm vi ở bước trước — hãy chuyển sang chỉnh sửa trực tiếp.",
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
                        modified_document = true;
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
                let report = WriterVerificationEngine::verify(
                    service,
                    &ctx.document_id,
                    user_prompt,
                    &actions,
                    &before_revision,
                    &active_clock,
                );
                metrics.verification_ms += v_t0.elapsed().as_millis() as u64;
                if !report.passed && !report.unmet_reasons.is_empty() {
                    step_obs.push(format!(
                        "[WriterVerify FAILED] {}",
                        report.unmet_reasons.join(" | ")
                    ));
                } else if !report.verified_facts.is_empty() {
                    step_obs.push(format!(
                        "[WriterVerify PASSED] {}",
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
                    let _ = service.rollback_transaction(&ctx.document_id, mark);
                    rolled_back = true;
                    modified_document = false;
                }
                final_text = "Không thể hoàn tất chỉnh sửa Word sau nhiều lỗi liên tiếp; đã hoàn tác an toàn.".to_string();
                break;
            }
        }

        if cancelled {
            if let Some(mark) = tx_mark.take() {
                let _ = service.rollback_transaction(&ctx.document_id, mark);
                rolled_back = true;
                modified_document = false;
            }
        } else if let Some(mark) = tx_mark.take() {
            let _ = service.commit_transaction(&ctx.document_id, mark);
        }

        if !cancelled && !rolled_back && (wants_mutation || actions.iter().any(|a| a.access == crate::catalog::Access::Edit)) {
            let v_t0 = Instant::now();
            last_postcondition = Some(WriterVerificationEngine::verify(
                service,
                &ctx.document_id,
                user_prompt,
                &actions,
                &before_revision,
                &active_clock,
            ));
            metrics.verification_ms += v_t0.elapsed().as_millis() as u64;
        }

        let after_revision = service
            .document_state(&ctx.document_id)
            .unwrap_or_else(|| before_revision.clone());
        let undo_available = service.document_ref(&ctx.document_id).is_some_and(|d| d.can_undo());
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
                .unwrap_or_else(|| "Chưa xác minh được thay đổi trên tài liệu Word.".to_string());
            on_phase(AgentPhase::Incomplete(reason));
            AgentLifecycleState::Incomplete
        } else {
            on_phase(AgentPhase::Completed);
            AgentLifecycleState::Completed
        };

        metrics.total_task_ms = turn_started.elapsed().as_millis() as u64;

        // Record into isolated WriterConversationMemory (NEVER touches Spreadsheet memory!)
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
            self.memory
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .record_turn(
                    &ctx.document_id,
                    user_prompt,
                    prepared.scope,
                    ok_tools,
                    ok_summaries,
                    modified_document,
                    lifecycle_state == AgentLifecycleState::Completed,
                    &final_text,
                );
        }

        Ok(WriterTurnOutcome {
            final_text,
            scope: prepared.scope,
            active_packs: prepared.active_packs,
            lifecycle_state,
            actions,
            postcondition_report: last_postcondition,
            modified_document,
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

impl Default for WriterIntelligenceEngine {
    fn default() -> Self {
        Self::new()
    }
}
