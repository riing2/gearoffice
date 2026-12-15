//! GearAI Chat v2 Acceptance Suite (12-Step Mock Provider, 50k-char Streaming,
//! Cross-Document Tab Isolation, Cancel/Network Failure, Smart Auto-Scroll, and One-Shot Animation).

use gear_ai_ui::{
    ChatCitation, ChatEvent, ChatStore, DocumentId, IncrementalMarkdownCache, MdBlock, MessageId,
    StepId, TurnId, TurnStatus,
};

#[test]
fn mock_provider_12_steps_preserves_step3_through_step12_and_never_replays_tools() {
    let mut store = ChatStore::new();
    let doc_id = DocumentId::new("doc-ubnd-giao-thuy.docx");
    store.set_active_document(doc_id.clone());

    let turn_id = TurnId::next();
    let user_msg = MessageId::next();
    let ai_msg = MessageId::next();

    store.reduce(ChatEvent::UserMessageSubmitted {
        doc_id: doc_id.clone(),
        turn_id,
        message_id: user_msg,
        text: "Tổng hợp báo cáo 12 bước có bảng biểu và rà soát NĐ30".into(),
        note: Some("Writer AI".into()),
    });
    store.reduce(ChatEvent::AssistantTurnStarted {
        doc_id: doc_id.clone(),
        turn_id,
        message_id: ai_msg,
        max_steps: 12,
    });

    // Entrance animation fires ONCE per newly created MessageId, NEVER on re-render!
    assert!(store.take_entrance_animation(user_msg));
    assert!(!store.take_entrance_animation(user_msg));
    assert!(store.take_entrance_animation(ai_msg));
    assert!(!store.take_entrance_animation(ai_msg));

    // Simulate 12 realistic streaming steps with Vietnamese prose, DSML/think blocks, markdown tables, and tools
    for step in 1..=12usize {
        if step > 1 {
            store.reduce(ChatEvent::StepStarted {
                doc_id: doc_id.clone(),
                turn_id,
                step_number: step,
                max_steps: 12,
                label: format!("Đang xử lý bước {step}/12…"),
            });
        }

        let step_id = StepId::next();
        let action_key = format!("tool-step-{step}");
        let should_run = store
            .thread_mut(&doc_id)
            .message_by_turn_mut(turn_id)
            .unwrap()
            .timeline
            .record_action_once(&action_key);
        assert!(should_run, "First execution of {action_key} must be allowed");
        // Attempt duplicate replay of the same tool call -> MUST be blocked!
        let replay = store
            .thread_mut(&doc_id)
            .message_by_turn_mut(turn_id)
            .unwrap()
            .timeline
            .record_action_once(&action_key);
        assert!(!replay, "Duplicate replay of {action_key} must be rejected");

        store.reduce(ChatEvent::ActionStarted {
            doc_id: doc_id.clone(),
            turn_id,
            step_id,
            tool_name: "docx_read_section".into(),
            friendly_label: format!("Đọc mục {step}"),
            is_mutation: false,
        });

        // Stream raw provider chunks including internal <think> and <｜DSML｜> tags that MUST be stripped!
        let chunks: Vec<&str> = match step {
            3 => vec![
                "<think>suy luận nội bộ không được lộ</think>",
                "## Phần A — Nội dung quan trọng tại bước 3\n\n",
                "UBND xã Giao Thủy hoàn thành **100% chỉ tiêu** giải quyết TTHC [Trang 4].",
                "<｜DSML｜function_calls><invoke name=\"docx_read\"/></｜DSML｜function_calls>",
            ],
            5 => vec![
                "### Bảng tổng hợp bước 5\n\n",
                "| Chỉ tiêu | Kế hoạch | Thực hiện |\n",
                "|---|---|---|\n",
                "| Hồ sơ đúng hạn | 95% | 99.2% |\n",
            ],
            8 => vec![
                "```gearoffice-action\n{\"tool\":\"internal_hidden\"}\n```",
                "> Trích dẫn Nghị định 30/2020/NĐ-CP về thể thức văn bản hành chính.",
            ],
            12 => vec![
                "**Kết luận bước 12:** Toàn bộ 12 bước đã hoàn tất đầy đủ, không mất chữ.",
            ],
            _ => vec!["<think>kiểm tra nội bộ</think>"],
        };
        for ch in chunks {
            store.reduce(ChatEvent::AnswerDelta {
                doc_id: doc_id.clone(),
                turn_id,
                raw_chunk: ch.into(),
            });
        }

        store.reduce(ChatEvent::ActionCompleted {
            doc_id: doc_id.clone(),
            turn_id,
            step_id,
            summary: format!("Hoàn tất bước {step}"),
            duration_ms: 18,
            succeeded: step != 7, // Simulate 1 non-fatal tool error at step 7
        });

        if step == 3 {
            let msg = store.thread(&doc_id).unwrap().messages.last().unwrap();
            assert!(msg.visible_text.contains("Phần A — Nội dung quan trọng tại bước 3"));
            assert!(!msg.visible_text.contains("suy luận nội bộ"));
            assert!(!msg.visible_text.contains("DSML"));
        }
        if step == 5 {
            let msg = store.thread(&doc_id).unwrap().messages.last().unwrap();
            assert!(
                msg.visible_text.contains("Phần A — Nội dung quan trọng tại bước 3"),
                "CRITICAL: Step 3 content A MUST still exist at Step 5!"
            );
            assert!(msg.visible_text.contains("Bảng tổng hợp bước 5"));
        }
    }

    store.reduce(ChatEvent::CitationAdded {
        doc_id: doc_id.clone(),
        turn_id,
        citation: ChatCitation {
            label: "Trang 4".into(),
            page_1based: Some(4),
            detail: Some("Phụ lục chỉ tiêu xã Giao Thủy".into()),
        },
    });
    store.reduce(ChatEvent::Completed {
        doc_id: doc_id.clone(),
        turn_id,
        status_badge: Some("Hoàn thành".into()),
        total_duration_ms: 640,
    });

    let msg = store.thread(&doc_id).unwrap().messages.last().unwrap();
    assert_eq!(msg.status, TurnStatus::Completed);
    assert_eq!(msg.timeline.steps.len(), 12);
    assert!(msg.visible_text.contains("Phần A — Nội dung quan trọng tại bước 3"));
    assert!(msg.visible_text.contains("Bảng tổng hợp bước 5"));
    assert!(msg.visible_text.contains("Trích dẫn Nghị định 30/2020/NĐ-CP"));
    assert!(msg.visible_text.contains("Kết luận bước 12"));
    assert!(!msg.visible_text.contains("internal_hidden"));
    assert!(!msg.visible_text.contains("DSML"));
    assert!(msg.md_cache.iter_blocks().any(|b| matches!(b, MdBlock::Table { .. })));
    assert!(msg.md_cache.iter_blocks().any(|b| matches!(b, MdBlock::Blockquote(_))));
}

#[test]
fn cross_document_tab_switch_mid_stream_has_zero_leakage_and_preserves_cancel_and_error_text() {
    let mut store = ChatStore::new();
    let doc_a = DocumentId::new("doc-A-writer.docx");
    let doc_b = DocumentId::new("doc-B-sheet.xlsx");
    store.set_active_document(doc_a.clone());

    let turn_a = TurnId::next();
    store.reduce(ChatEvent::AssistantTurnStarted {
        doc_id: doc_a.clone(),
        turn_id: turn_a,
        message_id: MessageId::next(),
        max_steps: 4,
    });
    store.reduce(ChatEvent::AnswerDelta {
        doc_id: doc_a.clone(),
        turn_id: turn_a,
        raw_chunk: "Nội dung mật thuộc tài liệu A.".into(),
    });

    // User switches active tab to Doc B while Doc A is still streaming!
    store.set_active_document(doc_b.clone());
    store.reduce(ChatEvent::AnswerDelta {
        doc_id: doc_a.clone(),
        turn_id: turn_a,
        raw_chunk: " Thêm đoạn 2 của tài liệu A.".into(),
    });
    // Network error occurs on Doc A -> MUST preserve already-received text!
    store.reduce(ChatEvent::Failed {
        doc_id: doc_a.clone(),
        turn_id: turn_a,
        error_message: "Mất kết nối mạng giữa chừng".into(),
        total_duration_ms: 420,
    });

    // Doc B MUST have 0 messages (zero cross-document leakage!)
    assert!(store.thread(&doc_b).unwrap().messages.is_empty());

    // Doc A MUST preserve 100% of received text + separate error_banner!
    let msg_a = &store.thread(&doc_a).unwrap().messages[0];
    assert_eq!(msg_a.status, TurnStatus::Failed);
    assert!(msg_a.visible_text.contains("Nội dung mật thuộc tài liệu A."));
    assert!(msg_a.visible_text.contains("Thêm đoạn 2 của tài liệu A."));
    assert_eq!(msg_a.error_banner.as_deref(), Some("Mất kết nối mạng giữa chừng"));
}

#[test]
fn long_50k_char_incremental_markdown_and_scroll_up_lock() {
    let mut store = ChatStore::new();
    let doc = DocumentId::new("doc-long.docx");
    store.set_active_document(doc.clone());

    let turn = TurnId::next();
    store.reduce(ChatEvent::AssistantTurnStarted {
        doc_id: doc.clone(),
        turn_id: turn,
        message_id: MessageId::next(),
        max_steps: 1,
    });

    // User scrolls up to read history -> auto_scroll_pinned becomes false
    store.thread_mut(&doc).set_user_scrolled_up(true);

    let para = "Đoạn báo cáo tổng hợp tình hình kinh tế xã hội xã Giao Thủy có đầy đủ số liệu và trích dẫn [Trang 12].\n\n";
    let mut total_chars = 0usize;
    while total_chars < 50_000 {
        store.reduce(ChatEvent::AnswerDelta {
            doc_id: doc.clone(),
            turn_id: turn,
            raw_chunk: para.into(),
        });
        total_chars += para.chars().count();
    }

    let thread = store.thread(&doc).unwrap();
    assert!(!thread.auto_scroll_pinned, "Scroll-up lock must stay respected!");
    assert!(thread.has_unread_below, "Must show 'Về tin nhắn mới' pill when new content arrives!");

    let msg = &thread.messages[0];
    assert!(msg.visible_text.chars().count() >= 50_000);
    assert!(
        msg.md_cache.committed_count() > 200,
        "Completed paragraphs must be incrementally committed into cache!"
    );

    // Direct cache smoke check on 50k chars
    let mut cache = IncrementalMarkdownCache::new();
    cache.update(&msg.visible_text);
    assert_eq!(cache.total_block_count(), msg.md_cache.total_block_count());
}
