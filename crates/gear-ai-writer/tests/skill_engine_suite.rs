//! GearAI Skill Engine 1.0 — Full Acceptance Test Suite.
//!
//! Verifies:
//! 1. All 22 skills (8 news + 10 administrative + 4 editing) load cleanly from embedded packs.
//! 2. 10-run determinism: same input produces identical Intent + Skill routing 10/10 times.
//! 3. Same report content routed to `News(Conference)` vs `Admin(Proposal)` stays strictly segregated.
//! 4. Casual greetings & questions (`"Ê"`, `"Chào"`, `"Cách viết công văn?"`) NEVER mutate documents.
//! 5. Token optimization: single-skill prompt is dramatically smaller than loading all 22 skills.

use gear_ai_writer::{
    AdminSkillId, EditingSkillId, NewsSkillId, SkillId, WriterIntent,
    all_skills_combined_chars, estimate_tokens, route_intent_and_skill,
};

#[test]
fn all_22_embedded_skills_are_non_empty_and_distinct() {
    let mut ids = std::collections::HashSet::new();
    for s in NewsSkillId::ALL {
        assert!(ids.insert(s.id()), "Duplicate skill id {}", s.id());
        assert!(s.skill_markdown().len() > 200);
        assert!(!s.allowed_roles().is_empty());
    }
    for s in AdminSkillId::ALL {
        assert!(ids.insert(s.id()), "Duplicate skill id {}", s.id());
        assert!(s.skill_markdown().len() > 100);
    }
    for s in EditingSkillId::ALL {
        assert!(ids.insert(s.id()), "Duplicate skill id {}", s.id());
        assert!(s.skill_markdown().len() > 80);
    }
    assert_eq!(ids.len(), 22, "Skill Registry must contain exactly 22 embedded skills");
}

#[test]
fn ten_run_consistency_across_skills_with_zero_bleed() {
    let cases: [(&str, Option<SkillId>, WriterIntent, SkillId); 5] = [
        (
            "Viết tin hội nghị tổng kết nhiệm vụ phát triển kinh tế xã hội năm 2026 của xã Bình An",
            None,
            WriterIntent::Create,
            SkillId::News(NewsSkillId::Conference),
        ),
        (
            "Viết bài về kết quả sản xuất nông nghiệp và sản phẩm OCOP vụ mùa năm nay",
            None,
            WriterIntent::Create,
            SkillId::News(NewsSkillId::Economy),
        ),
        (
            "Soạn tờ trình đề nghị phê duyệt danh sách và kinh phí hỗ trợ giáo dục mầm non",
            None,
            WriterIntent::Create,
            SkillId::Admin(AdminSkillId::Proposal),
        ),
        (
            "Soạn công văn góp ý dự thảo kế hoạch phát triển kinh tế xã hội",
            None,
            WriterIntent::Create,
            SkillId::Admin(AdminSkillId::OfficialDispatch),
        ),
        (
            "Chuẩn hóa NĐ30 và định dạng lại văn bản đang mở",
            None,
            WriterIntent::Format,
            SkillId::Editing(EditingSkillId::Formatting),
        ),
    ];

    for (prompt, explicit, expected_intent, expected_skill) in cases {
        for run_idx in 0..10 {
            let resolved = route_intent_and_skill(prompt, explicit, true);
            assert_eq!(
                resolved.intent, expected_intent,
                "Run {run_idx}: intent mismatch for `{prompt}`"
            );
            assert_eq!(
                resolved.skill,
                Some(expected_skill),
                "Run {run_idx}: skill mismatch for `{prompt}`"
            );
        }
    }
}

#[test]
fn explicit_ui_skill_override_separates_conference_news_from_proposal_on_same_report() {
    let shared_report_prompt =
        "Dựa trên báo cáo tổng kết năm 2026 của UBND xã Bình An (tổng thu 12 tỷ đồng, hoàn thành 8/8 chỉ tiêu), hãy soạn văn bản hoàn chỉnh.";

    let as_news = route_intent_and_skill(
        shared_report_prompt,
        Some(SkillId::News(NewsSkillId::Conference)),
        true,
    );
    let as_proposal = route_intent_and_skill(
        shared_report_prompt,
        Some(SkillId::Admin(AdminSkillId::Proposal)),
        true,
    );

    assert_eq!(as_news.intent, WriterIntent::Create);
    assert_eq!(as_news.skill, Some(SkillId::News(NewsSkillId::Conference)));
    assert!(as_news.user_override);

    assert_eq!(as_proposal.intent, WriterIntent::Create);
    assert_eq!(as_proposal.skill, Some(SkillId::Admin(AdminSkillId::Proposal)));
    assert!(as_proposal.user_override);

    let news_prompt = as_news.skill.unwrap().render_prompt_block();
    let prop_prompt = as_proposal.skill.unwrap().render_prompt_block();
    assert!(news_prompt.contains("news.conference") && news_prompt.contains("news_article"));
    assert!(prop_prompt.contains("admin.proposal") && prop_prompt.contains("proposal"));
    assert!(!news_prompt.contains("admin.proposal"));
    assert!(!prop_prompt.contains("news.conference"));
}

#[test]
fn casual_greetings_and_how_to_questions_never_mutate_document() {
    for msg in [
        "Ê",
        "Chào",
        "Chào bạn",
        "Cách viết công văn?",
        "Tờ trình gồm những phần nào?",
        "Ok cảm ơn",
    ] {
        let resolved = route_intent_and_skill(msg, None, true);
        assert!(
            !resolved.intent.allows_document_mutation(),
            "Message `{msg}` must NEVER trigger document mutation (got {:?})",
            resolved.intent
        );
    }
}

#[test]
fn single_skill_prompt_saves_over_70_percent_tokens_vs_loading_all_skills() {
    let all_chars = all_skills_combined_chars();
    let all_tokens = estimate_tokens(&"a".repeat(all_chars));

    let single_admin_prompt = SkillId::Admin(AdminSkillId::Proposal).render_prompt_block();
    let single_admin_tokens = estimate_tokens(&single_admin_prompt);

    assert!(
        single_admin_tokens * 4 < all_tokens,
        "Single-skill prompt ({single_admin_tokens} tok) must be < 25% of all 22 skills ({all_tokens} tok)"
    );
}
