use std::time::Instant;

use gear_ai_ui::{
    ChatEvent, ChatStore, DocumentId, MessageId, StepId, TurnId, TurnStatus,
    WriterProgressSnapshot, WriterStageState,
};

#[test]
fn writer_12_step_stream_preserves_all_visible_text_without_reset() {
    let mut store = ChatStore::default();
    let doc = DocumentId::new("writer-doc-1");
    let turn = TurnId::next();
    let u_msg = MessageId::next();
    let a_msg = MessageId::next();

    store.reduce(ChatEvent::UserMessageSubmitted {
        doc_id: doc.clone(),
        turn_id: turn,
        message_id: u_msg,
        text: "Soạn tờ trình lấy ý kiến Nhân dân tại xã Giao Thủy".into(),
        note: None,
    });
    store.reduce(ChatEvent::AssistantTurnStarted {
        doc_id: doc.clone(),
        turn_id: turn,
        message_id: a_msg,
        max_steps: 12,
    });

    let mut prev_len = 0usize;
    for step in 1..=12 {
        store.reduce(ChatEvent::StepStarted {
            doc_id: doc.clone(),
            turn_id: turn,
            step_number: step,
            max_steps: 12,
            label: format!("Bước xử lý {step}"),
        });
        let sid = StepId::next();
        store.reduce(ChatEvent::ActionStarted {
            doc_id: doc.clone(),
            turn_id: turn,
            step_id: sid,
            tool_name: "legal_verify_citation".into(),
            friendly_label: format!("Kiểm tra bước {step}"),
            is_mutation: false,
        });
        store.reduce(ChatEvent::AnswerDelta {
            doc_id: doc.clone(),
            turn_id: turn,
            raw_chunk: format!("Đoạn nội dung bước {step}.\n\n"),
        });
        store.reduce(ChatEvent::ActionCompleted {
            doc_id: doc.clone(),
            turn_id: turn,
            step_id: sid,
            summary: "OK".into(),
            duration_ms: 12,
            succeeded: true,
        });

        let cur = &store.thread(&doc).unwrap().messages[1].visible_text;
        assert!(
            cur.len() >= prev_len,
            "Step {step} must NEVER wipe or shrink already-displayed text!"
        );
        prev_len = cur.len();
    }

    store.reduce(ChatEvent::Completed {
        doc_id: doc.clone(),
        turn_id: turn,
        status_badge: Some("Hoàn thành".into()),
        total_duration_ms: 240,
    });

    let msg = &store.thread(&doc).unwrap().messages[1];
    assert_eq!(msg.status, TurnStatus::Completed);
    for step in 1..=12 {
        assert!(msg.visible_text.contains(&format!("Đoạn nội dung bước {step}.")));
    }
}

#[test]
fn writer_50k_char_streaming_markdown_cache_stays_fast() {
    let mut store = ChatStore::default();
    let doc = DocumentId::new("writer-doc-50k");
    let turn = TurnId::next();
    store.reduce(ChatEvent::AssistantTurnStarted {
        doc_id: doc.clone(),
        turn_id: turn,
        message_id: MessageId::next(),
        max_steps: 5,
    });

    let para = "## Mục nội dung hành chính\n- **Căn cứ:** Luật Tổ chức chính quyền địa phương số 72/2025/QH15 và Luật Thực hiện dân chủ ở cơ sở số 10/2022/QH15.\n- **Triển khai:** Tổ chức lấy ý kiến Nhân dân công khai, minh bạch, đúng trình tự tại xã Giao Thủy.\n\n";
    let t0 = Instant::now();
    let mut total_chars = 0usize;
    while total_chars < 50_000 {
        store.reduce(ChatEvent::AnswerDelta {
            doc_id: doc.clone(),
            turn_id: turn,
            raw_chunk: para.to_string(),
        });
        total_chars += para.chars().count();
    }
    let elapsed_ms = t0.elapsed().as_millis();

    let msg = &store.thread(&doc).unwrap().messages[0];
    assert!(msg.visible_text.chars().count() >= 50_000);
    assert!(msg.md_cache.iter_blocks().next().is_some());
    assert!(
        elapsed_ms < 1_500,
        "50k-char incremental markdown stream should complete well under 1.5s (took {elapsed_ms}ms)"
    );
}

#[test]
fn writer_tab_isolation_cancel_and_network_failure_preserve_content() {
    let mut store = ChatStore::default();
    let doc_a = DocumentId::new("writer-tab-a");
    let doc_b = DocumentId::new("writer-tab-b");

    let turn_a = TurnId::next();
    store.reduce(ChatEvent::AssistantTurnStarted {
        doc_id: doc_a.clone(),
        turn_id: turn_a,
        message_id: MessageId::next(),
        max_steps: 5,
    });
    store.reduce(ChatEvent::AnswerDelta {
        doc_id: doc_a.clone(),
        turn_id: turn_a,
        raw_chunk: "Bản thảo phần I tại tab A.".into(),
    });

    // Switch to tab B while tab A is streaming; cancel tab A
    let turn_b = TurnId::next();
    store.reduce(ChatEvent::AssistantTurnStarted {
        doc_id: doc_b.clone(),
        turn_id: turn_b,
        message_id: MessageId::next(),
        max_steps: 5,
    });
    store.reduce(ChatEvent::AnswerDelta {
        doc_id: doc_b.clone(),
        turn_id: turn_b,
        raw_chunk: "Nội dung độc lập tại tab B.".into(),
    });
    store.reduce(ChatEvent::Cancelled {
        doc_id: doc_a.clone(),
        turn_id: turn_a,
        total_duration_ms: 85,
    });
    store.reduce(ChatEvent::Failed {
        doc_id: doc_b.clone(),
        turn_id: turn_b,
        error_message: "Hết hạn mức token / mất kết nối mạng.".into(),
        total_duration_ms: 110,
    });

    let msg_a = &store.thread(&doc_a).unwrap().messages[0];
    assert_eq!(msg_a.status, TurnStatus::Cancelled);
    assert_eq!(msg_a.visible_text, "Bản thảo phần I tại tab A.");
    assert!(!msg_a.visible_text.contains("tab B"));

    let msg_b = &store.thread(&doc_b).unwrap().messages[0];
    assert_eq!(msg_b.status, TurnStatus::Failed);
    assert_eq!(msg_b.visible_text, "Nội dung độc lập tại tab B.");
    assert!(msg_b.error_banner.as_deref().unwrap_or("").contains("token"));
}

#[test]
fn writer_5_stage_progress_snapshot_never_fabricates_completion() {
    // Stage 1: initial thinking
    let s1 = WriterProgressSnapshot::from_runtime(true, false, false, false, &[], false, false, None);
    assert_eq!(s1.active_stage_1based, 1);
    assert_eq!(s1.completed_count, 0);
    assert_eq!(s1.stages[0].state, WriterStageState::Running);

    // Stage 2: checking legal basis
    let s2 = WriterProgressSnapshot::from_runtime(
        true,
        false,
        false,
        false,
        &["legal_verify_citation"],
        false,
        false,
        None,
    );
    assert_eq!(s2.active_stage_1based, 2);
    assert_eq!(s2.completed_count, 1);
    assert_eq!(s2.stages[0].state, WriterStageState::Done);
    assert_eq!(s2.stages[1].state, WriterStageState::Running);

    // Stage 3: drafting content
    let s3 = WriterProgressSnapshot::from_runtime(
        true,
        false,
        false,
        true,
        &["legal_verify_citation"],
        false,
        false,
        None,
    );
    assert_eq!(s3.active_stage_1based, 3);
    assert_eq!(s3.completed_count, 2);
    assert_eq!(s3.stages[2].state, WriterStageState::Running);

    // Cancelled mid-stream: NEVER fabricates stages 4 & 5 as Done!
    let sc = WriterProgressSnapshot::from_runtime(
        false,
        false,
        true,
        true,
        &["legal_verify_citation"],
        false,
        false,
        None,
    );
    assert_eq!(sc.stages[2].state, WriterStageState::Cancelled);
    assert_eq!(sc.stages[3].state, WriterStageState::Pending);
    assert_eq!(sc.stages[4].state, WriterStageState::Pending);

    // Completed with ready draft
    let s5 = WriterProgressSnapshot::from_runtime(
        false,
        false,
        false,
        true,
        &["legal_verify_citation", "docx_create_structured_document"],
        true,
        false,
        None,
    );
    assert_eq!(s5.completed_count, 5);
    assert_eq!(s5.progress_ratio, 100);
    assert_eq!(s5.headline, "Bản thảo sẵn sàng");

    // Chat-only turn with NO valid Word draft must NEVER report 5/5!
    let s_no_draft = WriterProgressSnapshot::from_runtime(
        false,
        false,
        false,
        true,
        &[],
        false,
        false,
        None,
    );
    assert!(s_no_draft.completed_count < 5, "Must never report 5/5 without a valid Word draft");
    assert_ne!(s_no_draft.headline, "Bản thảo sẵn sàng");
}
