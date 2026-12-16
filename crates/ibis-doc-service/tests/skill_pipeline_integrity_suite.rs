//! GearAI Skill Engine 1.0 — End-to-End Pipeline Integrity, Skill Isolation,
//! Pre-Commit NewsDraft Validation & Live 10-Run AI Consistency Benchmark.

use ibis_doc_service::agent::{PermissionPolicy, RuntimeEnvironmentContext};
use ibis_doc_service::gear_ai::writer::context::WriterContextSnapshot;
use ibis_doc_service::gear_ai::writer::prompts::WriterPromptPack;
use ibis_doc_service::gear_ai::writer::WriterIntelligenceEngine;
use ibis_doc_service::{Limits, Service};
use ibis_formats::Kind;
use serde_json::json;

fn sample_writer_ctx(is_empty: bool) -> WriterContextSnapshot {
    let bytes = ibis_formats::blank_file(Kind::Document).expect("blank docx");
    let opened = ibis_formats::open(bytes).expect("open blank docx");
    let mut snap = WriterContextSnapshot::capture_from_presentation(
        "doc-test-1",
        "Test.docx",
        "rev-0",
        false,
        false,
        &opened.presentation,
        None,
        None,
        None,
        RuntimeEnvironmentContext::default(),
        14_000,
    );
    snap.is_empty = is_empty;
    if !is_empty {
        snap.paragraph_count = 5;
        snap.word_count = 120;
    }
    snap
}

fn open_blank_docx_service() -> (Service, String) {
    let bytes = ibis_formats::blank_file(Kind::Document).expect("blank docx");
    let opened = ibis_formats::open(bytes).expect("open blank docx");
    let doc = ibis_doc_model::Document::new(opened.presentation);
    let mut service = Service::new(&[], false, Limits::default());
    let doc_id = service.attach_live_document(Kind::Document, doc, opened.source, None);
    (service, doc_id)
}

#[test]
fn news_skill_isolation_excludes_nd30_and_legal_packs() {
    let engine = WriterIntelligenceEngine::new();
    let ctx = sample_writer_ctx(true);
    let policy = PermissionPolicy::default();

    // Step 1: Initial draft request (NOT yet confirmed with "chốt") -> Draft-First mode!
    // Must stay read-only in chat (ZERO Word write tools) AND exclude NĐ30/Legal packs.
    let draft_turn = engine.prepare_turn(
        &ctx,
        "Viết tin hội nghị tổng kết công tác năm 2026 của UBND xã Giao Thủy, sáng 15/12, 120 đại biểu dự.",
        &policy,
    );
    assert_eq!(draft_turn.active_packs, vec![WriterPromptPack::Core]);
    assert!(!draft_turn.include_legal, "News skill must NOT pull legal/NĐ30 tools");
    assert!(
        draft_turn.read_only_turn,
        "Initial create request must stay Draft-First in chat until user confirms ('chốt')"
    );
    assert!(
        !draft_turn.system_prompt.contains("Nghị định 30/2020/NĐ-CP"),
        "News system prompt must NOT inject NĐ30 administrative rules"
    );

    // Step 2: User confirms ("Chốt, xuất ra Word") -> unlocks `docx_create_structured_document` with `news_draft`!
    let commit_turn = engine.prepare_turn(
        &ctx,
        "Chốt tin hội nghị trên, xuất ra Word",
        &policy,
    );
    assert_eq!(commit_turn.active_packs, vec![WriterPromptPack::Core]);
    assert!(!commit_turn.include_legal);
    assert!(!commit_turn.read_only_turn, "Confirmed commit must unlock Word write tools");
    assert_eq!(
        commit_turn.active_skill,
        Some(gear_ai_writer::SkillId::News(gear_ai_writer::NewsSkillId::Conference))
    );
    assert!(
        commit_turn.system_prompt.contains("\"news_draft\""),
        "News prompt must reference the exact unified `news_draft` tool schema field"
    );
    let create_tool = commit_turn
        .native_tools
        .iter()
        .find(|t| t["function"]["name"] == "docx_create_structured_document")
        .expect("docx_create_structured_document present");
    assert!(
        create_tool["function"]["parameters"]["properties"]["news_draft"].is_object(),
        "Tool schema must expose `news_draft` matching Rust NewsDraft struct"
    );

    // Step 3: Short standalone "chốt" also unlocks commit!
    let short_commit = engine.prepare_turn(&ctx, "chốt", &policy);
    assert!(!short_commit.read_only_turn, "Short 'chốt' must unlock Word commit");
}

#[test]
fn chat_and_question_intent_hard_locks_all_write_tools() {
    let engine = WriterIntelligenceEngine::new();
    let ctx = sample_writer_ctx(false);
    let policy = PermissionPolicy::default();

    for prompt in [
        "Xin chào bạn",
        "Cách viết sapo tin hội nghị hay là gì?",
        "Cảm ơn bạn nhé",
    ] {
        let turn = engine.prepare_turn(&ctx, prompt, &policy);
        assert!(
            turn.read_only_turn,
            "Prompt `{prompt}` must activate read_only_turn"
        );
        assert_eq!(turn.active_packs, vec![WriterPromptPack::Core]);
        // Verify ZERO mutating tools (`docx_create_structured_document`, `docx_replace_text`, etc.) exist in native_tools!
        let write_tools: Vec<&str> = turn
            .native_tools
            .iter()
            .filter_map(|t| t["function"]["name"].as_str())
            .filter(|name| {
                name.starts_with("docx_create")
                    || name.starts_with("docx_replace")
                    || name.starts_with("docx_insert")
                    || name.starts_with("docx_delete")
                    || name.starts_with("docx_set_")
            })
            .collect();
        assert!(
            write_tools.is_empty(),
            "Chat/Question prompt `{prompt}` leaked write tools: {write_tools:?}"
        );
    }
}

#[test]
fn news_draft_pre_commit_validation_blocks_invalid_draft_and_keeps_word_clean() {
    let (mut service, doc_id) = open_blank_docx_service();
    let before_rev = service.document_state(&doc_id).expect("rev");

    // 1. Disallowed role (`unknown_role`) for `news.conference` MUST fail BEFORE touching Word!
    let bad_role = service.call(
        "docx_create_structured_document",
        &json!({
            "document_id": doc_id,
            "doc_type": "news_article",
            "news_draft": {
                "skill_id": "news.conference",
                "title": "UBND xã Giao Thủy tổ chức hội nghị tổng kết năm 2026",
                "title_fact_ids": ["F1"],
                "lead": "Sáng 15/12/2026, UBND xã Giao Thủy tổ chức hội nghị tổng kết nhiệm vụ năm 2026.",
                "lead_fact_ids": ["F1"],
                "body": [
                    { "role": "invented_role", "text": "Hội nghị có sự tham dự của 120 đại biểu đại diện các ban ngành.", "fact_ids": ["F2"] }
                ],
                "missing_facts": [],
                "readiness": "needs_review"
            }
        }),
    );
    assert!(bad_role.is_err(), "Disallowed role must be rejected before writing Word");
    let err = bad_role.unwrap_err();
    assert_eq!(err.code, "news_validation_failed");
    assert_eq!(
        service.document_state(&doc_id).as_deref(),
        Some(before_rev.as_str()),
        "Word document must remain untouched on validation failure"
    );

    // 2. `readiness: "needs_information"` MUST fail BEFORE touching Word so draft stays in chat!
    let incomplete = service.call(
        "docx_create_structured_document",
        &json!({
            "document_id": doc_id,
            "doc_type": "news_article",
            "news_draft": {
                "skill_id": "news.conference",
                "title": "UBND xã Giao Thủy tổ chức hội nghị tổng kết năm 2026",
                "title_fact_ids": ["F1"],
                "lead": "Sáng 15/12/2026, UBND xã Giao Thủy tổ chức hội nghị tổng kết nhiệm vụ năm 2026.",
                "lead_fact_ids": ["F1"],
                "body": [
                    { "role": "event", "text": "Hội nghị có sự tham dự của đại diện các ban ngành trên địa bàn.", "fact_ids": ["F2"] }
                ],
                "missing_facts": ["Tên người chủ trì hội nghị"],
                "readiness": "needs_information"
            }
        }),
    );
    assert!(incomplete.is_err(), "needs_information draft must stay in chat");
    assert_eq!(
        service.document_state(&doc_id).as_deref(),
        Some(before_rev.as_str()),
        "Word document must remain untouched when facts are missing"
    );

    // 3. Valid `NewsDraft` commits cleanly with ZERO NĐ30 chrome and ZERO leaked `fact_ids`!
    let ok = service
        .call(
            "docx_create_structured_document",
            &json!({
                "document_id": doc_id,
                "doc_type": "news_article",
                "news_draft": {
                    "skill_id": "news.conference",
                    "title": "UBND xã Giao Thủy tổ chức hội nghị tổng kết công tác năm 2026",
                    "title_fact_ids": ["F1"],
                    "lead": "Sáng 15/12/2026, UBND xã Giao Thủy tổ chức hội nghị tổng kết công tác năm 2026 và triển khai phương hướng nhiệm vụ năm 2027 với sự tham dự của 120 đại biểu.",
                    "lead_fact_ids": ["F1", "F2"],
                    "body": [
                        { "role": "event", "text": "Tại hội nghị, các đại biểu đã nghe báo cáo đánh giá kết quả thực hiện nhiệm vụ phát triển kinh tế - xã hội năm 2026 trên địa bàn xã.", "fact_ids": ["F2"] },
                        { "role": "decision", "text": "Hội nghị thống nhất các nhóm giải pháp trọng tâm nhằm nâng cao hiệu quả cải cách hành chính và chuyển đổi số trong năm 2027.", "fact_ids": ["F3"] }
                    ],
                    "captions": [
                        { "image_id": "IMG1", "text": "Quang cảnh hội nghị tổng kết công tác năm 2026 tại xã Giao Thủy.", "fact_ids": ["F1"] }
                    ],
                    "missing_facts": [],
                    "readiness": "needs_review"
                }
            }),
        )
        .expect("valid news draft should commit cleanly");
    assert_eq!(ok["doc_type"], "news_article");

    let text_res = service
        .call("docx_get_text", &json!({ "document_id": doc_id }))
        .expect("read text");
    let full_text = text_res.to_string();
    assert!(!full_text.contains("CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM"));
    assert!(!full_text.contains("F1"));
    assert!(full_text.contains("UBND xã Giao Thủy tổ chức hội nghị tổng kết công tác năm 2026"));
}

/// Real live Gemini / DeepSeek 10-run consistency & actual token usage benchmark.
///
/// Run explicitly when an API endpoint & key are available:
///   $env:GEARAI_LIVE_URL="https://api.deepseek.com/v1/chat/completions"
///   $env:GEARAI_LIVE_KEY="sk-..."
///   $env:GEARAI_LIVE_MODEL="deepseek-chat"
///   cargo test -p ibis-doc-service --test skill_pipeline_integrity_suite live_ai_10_run_consistency_and_token_bench -- --ignored --nocapture
#[test]
#[ignore = "Requires live Gemini/DeepSeek API credentials via GEARAI_LIVE_URL & GEARAI_LIVE_KEY"]
fn live_ai_10_run_consistency_and_token_bench() {
    let url = std::env::var("GEARAI_LIVE_URL").expect("Set GEARAI_LIVE_URL");
    let key = std::env::var("GEARAI_LIVE_KEY").expect("Set GEARAI_LIVE_KEY");
    let model = std::env::var("GEARAI_LIVE_MODEL").unwrap_or_else(|_| "deepseek-chat".into());

    let engine = WriterIntelligenceEngine::new();
    let ctx = sample_writer_ctx(true);
    let policy = PermissionPolicy::default();
    let user_prompt = "Viết tin hội nghị từ dữ kiện sau (không bịa thêm): \
        F1: Sáng 15/12/2026, UBND xã Giao Thủy tổ chức Hội nghị tổng kết công tác năm 2026 và triển khai nhiệm vụ năm 2027. \
        F2: Dự hội nghị có 120 đại biểu đại diện các ban, ngành, đoàn thể và trưởng các xóm. \
        F3: Năm 2026, tổng thu ngân sách trên địa bàn đạt 108% dự toán; tỷ lệ hồ sơ giải quyết trực tuyến đạt 96%. \
        F4: Hội nghị thống nhất tập trung đẩy mạnh chuyển đổi số và cải cách hành chính trong năm 2027.";

    let prepared = engine.prepare_turn(&ctx, user_prompt, &policy);
    let mut passed_runs = 0usize;
    let mut prompt_tokens_list = Vec::new();
    let mut completion_tokens_list = Vec::new();

    for run_idx in 1..=10 {
        let body = json!({
            "model": model,
            "temperature": 0.2,
            "messages": [
                { "role": "system", "content": prepared.system_prompt },
                { "role": "user", "content": user_prompt }
            ],
            "tools": prepared.native_tools,
            "tool_choice": "auto"
        });
        let payload_str = serde_json::to_string(&body).expect("serialize request");
        let output = std::process::Command::new("curl")
            .args([
                "-sS",
                "-X",
                "POST",
                &url,
                "-H",
                "Content-Type: application/json",
                "-H",
                &format!("Authorization: Bearer {key}"),
                "--data-binary",
                "@-",
            ])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .and_then(|mut child| {
                use std::io::Write as _;
                if let Some(mut stdin) = child.stdin.take() {
                    stdin.write_all(payload_str.as_bytes())?;
                }
                child.wait_with_output()
            })
            .expect("curl API call");
        assert!(
            output.status.success(),
            "curl failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let resp: serde_json::Value =
            serde_json::from_slice(&output.stdout).expect("JSON response");

        let pt = resp["usage"]["prompt_tokens"].as_u64().unwrap_or(0);
        let ct = resp["usage"]["completion_tokens"].as_u64().unwrap_or(0);
        prompt_tokens_list.push(pt);
        completion_tokens_list.push(ct);

        let tool_args = resp["choices"][0]["message"]["tool_calls"][0]["function"]["arguments"]
            .as_str()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok());
        let valid = tool_args
            .as_ref()
            .and_then(|a| a.get("news_draft").cloned())
            .and_then(|nd| serde_json::from_value::<gear_ai_writer::NewsDraft>(nd).ok())
            .is_some_and(|draft| gear_ai_writer::validate_news_draft(&draft).passed);
        if valid {
            passed_runs += 1;
        }
        println!("Run {run_idx:02}/10 | valid={valid} | prompt_tokens={pt} | completion_tokens={ct}");
    }

    println!(
        "SUMMARY: {passed_runs}/10 valid NewsDraft | avg_prompt_tokens={} | avg_completion_tokens={}",
        prompt_tokens_list.iter().sum::<u64>() / prompt_tokens_list.len().max(1) as u64,
        completion_tokens_list.iter().sum::<u64>() / completion_tokens_list.len().max(1) as u64,
    );
    assert!(passed_runs >= 9, "Expected >= 9/10 consistent validated NewsDraft runs");
}
