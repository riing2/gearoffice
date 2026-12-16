//! # GearAI Skill Engine 1.0 — Modular Skill Registry, Two-Layer Router & Context Builder
//!
//! Solves output-structure inconsistency by routing every Writer request through TWO independent layers:
//! 1. **Intent Layer (`WriterIntent`):** `Chat`, `Question`, `Create`, `Edit`, `Format`, `Review`
//!    (casual greetings like `"Ê"`, `"Chào"`, `"Cách viết công văn?"` NEVER mutate the document).
//! 2. **Skill Layer (`SkillId`):** 22 embedded local skills across 3 categories:
//!    - `news/*` (8 skills: conference, leadership, economy, culture, education, welfare, community_story, public_information)
//!    - `administrative/*` (10 skills: official_dispatch, decision, proposal, report, plan, minutes, invitation, notice, personal_application, leave_certificate)
//!    - `editing/*` (4 skills: rewrite, proofread, summarize, formatting)
//!
//! **Token Optimization Guarantee:**
//! Only loads the short core prompt + the SINGLE active skill's `SKILL.md` + compact schema contract.
//! NEVER injects all 22 skills, the full legal KB, or all `examples.json` into any API turn.

use gear_ai_transport::fold_vietnamese_ascii;
use serde::{Deserialize, Serialize};

use crate::news_skills::{NewsSkillId, compose_news_skill_prompt, select_news_skill};

/// Layer 1: Independent user intent classification.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WriterIntent {
    /// Casual greeting / acknowledgement (`"Ê"`, `"Chào"`, `"Ok cảm ơn"`): chat-only, zero mutation.
    Chat,
    /// Advice / how-to / legal lookup (`"Cách viết công văn?"`): chat-only, zero mutation.
    Question,
    /// Explicit request to draft/create a new document or article.
    Create,
    /// Partial edit / rewrite / insert / proofread of existing document content.
    Edit,
    /// Layout / formatting / NĐ30 standardization preserving 100% of existing text.
    Format,
    /// Legal / spelling / quality review without mutating the document.
    Review,
}

impl WriterIntent {
    pub fn allows_document_mutation(self) -> bool {
        matches!(self, Self::Create | Self::Edit | Self::Format)
    }

    pub fn label_vi(self) -> &'static str {
        match self {
            Self::Chat => "Trò chuyện",
            Self::Question => "Hỏi đáp / Tư vấn",
            Self::Create => "Soạn thảo mới",
            Self::Edit => "Chỉnh sửa nội dung",
            Self::Format => "Định dạng & Thể thức",
            Self::Review => "Rà soát & Kiểm định",
        }
    }
}

/// Administrative document skills (10 distinct NĐ30/2020 & agency profiles).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AdminSkillId {
    OfficialDispatch,
    Decision,
    Proposal,
    Report,
    Plan,
    Minutes,
    Invitation,
    Notice,
    PersonalApplication,
    LeaveCertificate,
}

impl AdminSkillId {
    pub const ALL: [Self; 10] = [
        Self::Proposal,
        Self::OfficialDispatch,
        Self::Decision,
        Self::Report,
        Self::Plan,
        Self::Minutes,
        Self::Invitation,
        Self::Notice,
        Self::PersonalApplication,
        Self::LeaveCertificate,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::OfficialDispatch => "admin.official_dispatch",
            Self::Decision => "admin.decision",
            Self::Proposal => "admin.proposal",
            Self::Report => "admin.report",
            Self::Plan => "admin.plan",
            Self::Minutes => "admin.minutes",
            Self::Invitation => "admin.invitation",
            Self::Notice => "admin.notice",
            Self::PersonalApplication => "admin.personal_application",
            Self::LeaveCertificate => "admin.leave_certificate",
        }
    }

    pub fn doc_type_key(self) -> &'static str {
        match self {
            Self::OfficialDispatch => "official_dispatch",
            Self::Decision => "decision",
            Self::Proposal => "proposal",
            Self::Report => "report",
            Self::Plan => "plan",
            Self::Minutes => "minutes",
            Self::Invitation => "invitation",
            Self::Notice => "notice",
            Self::PersonalApplication => "personal_application",
            Self::LeaveCertificate => "leave_certificate",
        }
    }

    pub fn name_vi(self) -> &'static str {
        match self {
            Self::OfficialDispatch => "Công văn",
            Self::Decision => "Quyết định",
            Self::Proposal => "Tờ trình",
            Self::Report => "Báo cáo",
            Self::Plan => "Kế hoạch",
            Self::Minutes => "Biên bản",
            Self::Invitation => "Giấy mời",
            Self::Notice => "Thông báo",
            Self::PersonalApplication => "Đơn cá nhân",
            Self::LeaveCertificate => "Giấy nghỉ phép",
        }
    }

    pub fn skill_markdown(self) -> &'static str {
        match self {
            Self::OfficialDispatch => include_str!("../skills/administrative/official_dispatch/SKILL.md"),
            Self::Decision => include_str!("../skills/administrative/decision/SKILL.md"),
            Self::Proposal => include_str!("../skills/administrative/proposal/SKILL.md"),
            Self::Report => include_str!("../skills/administrative/report/SKILL.md"),
            Self::Plan => include_str!("../skills/administrative/plan/SKILL.md"),
            Self::Minutes => include_str!("../skills/administrative/minutes/SKILL.md"),
            Self::Invitation => include_str!("../skills/administrative/invitation/SKILL.md"),
            Self::Notice => include_str!("../skills/administrative/notice/SKILL.md"),
            Self::PersonalApplication => include_str!("../skills/administrative/personal_application/SKILL.md"),
            Self::LeaveCertificate => include_str!("../skills/administrative/leave_certificate/SKILL.md"),
        }
    }
}

/// Editing & document-analysis skills (4 specialized skills).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EditingSkillId {
    Rewrite,
    Proofread,
    Summarize,
    Formatting,
}

impl EditingSkillId {
    pub const ALL: [Self; 4] = [
        Self::Rewrite,
        Self::Proofread,
        Self::Summarize,
        Self::Formatting,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Rewrite => "editing.rewrite",
            Self::Proofread => "editing.proofread",
            Self::Summarize => "editing.summarize",
            Self::Formatting => "editing.formatting",
        }
    }

    pub fn name_vi(self) -> &'static str {
        match self {
            Self::Rewrite => "Viết lại",
            Self::Proofread => "Hiệu đính / Chính tả",
            Self::Summarize => "Tóm tắt",
            Self::Formatting => "Định dạng & NĐ30",
        }
    }

    pub fn skill_markdown(self) -> &'static str {
        match self {
            Self::Rewrite => include_str!("../skills/editing/rewrite/SKILL.md"),
            Self::Proofread => include_str!("../skills/editing/proofread/SKILL.md"),
            Self::Summarize => include_str!("../skills/editing/summarize/SKILL.md"),
            Self::Formatting => include_str!("../skills/editing/formatting/SKILL.md"),
        }
    }
}

/// High-level skill category for UI grouping in the Liquid Glass `[Tự động ▾]` picker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SkillCategory {
    Administrative,
    News,
    Editing,
}

impl SkillCategory {
    pub fn label_vi(self) -> &'static str {
        match self {
            Self::Administrative => "Văn bản hành chính",
            Self::News => "Biên tập tin",
            Self::Editing => "Biên tập, chỉnh sửa",
        }
    }
}

/// Layer 2: Unified Skill identifier across all 22 embedded local skills.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SkillId {
    News(NewsSkillId),
    Admin(AdminSkillId),
    Editing(EditingSkillId),
}

impl SkillId {
    pub fn category(self) -> SkillCategory {
        match self {
            Self::Admin(_) => SkillCategory::Administrative,
            Self::News(_) => SkillCategory::News,
            Self::Editing(_) => SkillCategory::Editing,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::News(n) => n.id(),
            Self::Admin(a) => a.id(),
            Self::Editing(e) => e.id(),
        }
    }

    /// Short UI chip label (e.g. `"Biên tập tin · Hội nghị"`, `"Hành chính · Tờ trình"`).
    pub fn chip_label_vi(self) -> String {
        match self {
            Self::News(n) => format!("Biên tập tin · {}", n.name_vi()),
            Self::Admin(a) => format!("Hành chính · {}", a.name_vi()),
            Self::Editing(e) => format!("Chỉnh sửa · {}", e.name_vi()),
        }
    }

    pub fn short_name_vi(self) -> &'static str {
        match self {
            Self::News(n) => n.name_vi(),
            Self::Admin(a) => a.name_vi(),
            Self::Editing(e) => e.name_vi(),
        }
    }

    /// Renders ONLY this single skill's prompt block (token-optimized; never loads sibling skills!).
    pub fn render_prompt_block(self) -> String {
        match self {
            Self::News(n) => compose_news_skill_prompt(n),
            Self::Admin(a) => format!(
                "=== SKILL VĂN BẢN HÀNH CHÍNH ({} — {}) ===\n\
                 {}\n\
                 - BẮT BUỘC: Gọi `docx_create_structured_document` với `doc_type: \"{}\"` và các block ngữ nghĩa sạch. Rust Template Engine tự dựng font, lề, cỡ chữ, đường kẻ thật (`w:pBdr`), lặp tiêu đề bảng (`w:tblHeader`) và khối ký — AI KHÔNG tự căn bằng khoảng trắng hay marker.\n\
                 - Chỉ trích dẫn văn bản pháp luật còn hiệu lực (ví dụ 72/2025/QH15, 10/2022/QH15); KHÔNG dùng 65/2025/QH15, 77/2015/QH13 hay đưa NĐ30 vào Căn cứ nội dung chuyên môn.",
                a.id(),
                a.name_vi(),
                a.skill_markdown(),
                a.doc_type_key()
            ),
            Self::Editing(e) => format!(
                "=== SKILL BIÊN TẬP & CHỈNH SỬA ({} — {}) ===\n{}",
                e.id(),
                e.name_vi(),
                e.skill_markdown()
            ),
        }
    }
}

/// Complete resolved routing decision locked for one turn (never silently switched mid-turn!).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedSkillTurn {
    pub intent: WriterIntent,
    pub skill: Option<SkillId>,
    pub user_override: bool,
}

/// Per-turn token & API call telemetry (contains ZERO API keys or confidential user data).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillTokenMetrics {
    pub skill_id: Option<String>,
    pub prompt_chars: usize,
    pub estimated_prompt_tokens: usize,
    pub api_calls: u32,
}

/// Returns `true` when the user explicitly confirms ("chốt") or asks to write/export the
/// finalized draft onto the Word document. Until confirmed, Writer `Create` turns stay in
/// **Draft-First mode** inside the chat so Word is never spammed or overwritten prematurely.
pub fn is_commit_confirmation(prompt: &str) -> bool {
    let f = fold_vietnamese_ascii(prompt);
    let trimmed = f.trim().trim_end_matches(['!', '?', '.', ',']);
    if matches!(
        trimmed,
        "chot" | "ok chot" | "oke chot" | "chot nhe" | "chot di" | "chot luon"
            | "chot ban nay" | "chot ban thao" | "chot van ban" | "duyet" | "ok duyet"
            | "xuat word" | "xuat ra word" | "dua vao word" | "dua len word"
            | "ghi vao word" | "ap dung vao word" | "gen ra word" | "gen vao word"
    ) {
        return true;
    }
    let has_any = |needles: &[&str]| needles.iter().any(|n| f.contains(n));
    has_any(&[
        "chot ban thao",
        "chot van ban",
        "chot bai",
        "chot roi",
        "chot nhe",
        "chot di",
        "chot luon",
        "xuat ra word",
        "xuat vao word",
        "xuat word",
        "dua vao word",
        "dua len word",
        "ghi vao word",
        "ap dung vao word",
        "chen vao word",
        "gen ra word",
        "gen vao word",
        "tao luon vao word",
        "chuan hoa nd30",
        "format lai",
    ])
}

/// Two-layer Intent + Skill Router.
///
/// 1. Classifies `WriterIntent` (`Chat`, `Question`, `Create`, `Edit`, `Format`, `Review`).
/// 2. If the user explicitly picked a skill in the UI (`explicit_skill = Some(s)`), locks that skill
///    (and promotes `Create`/`Edit`/`Format` only if the message is not a pure greeting/question).
/// 3. Otherwise auto-detects the single best skill from the prompt without using single ambiguous
///    keywords to trigger document mutation!
pub fn route_intent_and_skill(
    prompt: &str,
    explicit_skill: Option<SkillId>,
    document_is_empty: bool,
) -> ResolvedSkillTurn {
    let f = fold_vietnamese_ascii(prompt);
    let trimmed = f.trim();
    let has_any = |needles: &[&str]| needles.iter().any(|n| f.contains(n));

    // 1. Pure greeting / casual chat detection (NEVER mutates document!)
    let is_pure_chat = trimmed.len() <= 24
        && matches!(
            trimmed.trim_end_matches(['!', '?', '.', ',']),
            "e" | "eh" | "chao" | "chao ban" | "xin chao" | "hi" | "hello" | "alo"
                | "ok" | "oke" | "cam on" | "ok cam on" | "thanks" | "test" | "co ai khong"
        );
    if is_pure_chat {
        return ResolvedSkillTurn {
            intent: WriterIntent::Chat,
            skill: explicit_skill,
            user_override: explicit_skill.is_some(),
        };
    }

    // 2. Pure how-to / advice / question detection (`"Cách viết công văn?"`, `"Quy định về..."`)
    let is_question_pattern = (trimmed.ends_with('?')
        || has_any(&[
            "cach viet", "cach soan", "la gi", "nhu the nao", "quy dinh gi",
            "gom nhung gi", "can gi", "khac nhau giua", "tu van", "giai thich",
            "hoi ve", "cho hoi",
        ]))
        && !has_any(&[
            "soan giup", "soan cho", "viet giup", "viet cho", "tao giup", "tao cho",
            "sua giup", "sua cho", "format lai", "chuan hoa",
        ]);
    if is_question_pattern {
        return ResolvedSkillTurn {
            intent: WriterIntent::Question,
            skill: explicit_skill,
            user_override: explicit_skill.is_some(),
        };
    }

    // 3. Determine Intent
    let is_review = has_any(&["ra soat", "kiem tra loi", "soat loi", "review", "kiem dinh"]);
    let is_format = has_any(&[
        "format lai", "dinh dang lai", "chuan hoa nd30", "chuan hoa the thuc",
        "can le", "chinh font", "sua dinh dang",
    ]);
    let is_summarize = has_any(&["tom tat", "rut gon", "y chinh", "summarize"]);
    let is_proofread = has_any(&["chinh ta", "hieu dinh", "ngu phap", "proofread"]);
    let is_edit = has_any(&[
        "sua doan", "chinh sua", "thay the", "viet lai", "bo sung", "chen ",
        "xoa doan", "doi ngay", "cap nhat", "rewrite",
    ]);
    let is_create = has_any(&[
        "soan ", "soan thao", "viet ", "tao mau", "tao van ban", "tao to trinh",
        "tao cong van", "tao quyet dinh", "tao bao cao", "tao ke hoach",
        "lap bien ban", "lap to trinh", "lam don", "lam to trinh", "lam cong van",
        "ban tin", "viet tin", "soan tin", "viet bai", "bai phan anh", "draft ",
    ]);

    // 4. Determine Skill (explicit UI choice ALWAYS takes priority!)
    let detected_skill = explicit_skill.or_else(|| {
        if let Some(news_sk) = select_news_skill(prompt) {
            return Some(SkillId::News(news_sk));
        }
        if has_any(&["giay nghi phep", "gnp"]) {
            return Some(SkillId::Admin(AdminSkillId::LeaveCertificate));
        }
        if has_any(&["don xin", "don de nghi", "don nghi phep", "don nghi viec"]) {
            return Some(SkillId::Admin(AdminSkillId::PersonalApplication));
        }
        if has_any(&["to trinh", "kinh trinh"]) {
            return Some(SkillId::Admin(AdminSkillId::Proposal));
        }
        if has_any(&["cong van"]) {
            return Some(SkillId::Admin(AdminSkillId::OfficialDispatch));
        }
        if has_any(&["quyet dinh"]) {
            return Some(SkillId::Admin(AdminSkillId::Decision));
        }
        if has_any(&["bien ban"]) {
            return Some(SkillId::Admin(AdminSkillId::Minutes));
        }
        if has_any(&["giay moi"]) {
            return Some(SkillId::Admin(AdminSkillId::Invitation));
        }
        if has_any(&["thong bao"]) {
            return Some(SkillId::Admin(AdminSkillId::Notice));
        }
        if has_any(&["ke hoach"]) {
            return Some(SkillId::Admin(AdminSkillId::Plan));
        }
        if has_any(&["bao cao"]) {
            return Some(SkillId::Admin(AdminSkillId::Report));
        }
        if is_format {
            return Some(SkillId::Editing(EditingSkillId::Formatting));
        }
        if is_proofread {
            return Some(SkillId::Editing(EditingSkillId::Proofread));
        }
        if is_summarize {
            return Some(SkillId::Editing(EditingSkillId::Summarize));
        }
        if is_edit {
            return Some(SkillId::Editing(EditingSkillId::Rewrite));
        }
        None
    });

    let intent = if is_review && !is_edit && !is_format && !is_create {
        WriterIntent::Review
    } else if is_format && !is_create {
        WriterIntent::Format
    } else if is_summarize && !is_create && !is_edit {
        WriterIntent::Question
    } else if is_edit || is_proofread {
        WriterIntent::Edit
    } else if is_create
        || (explicit_skill.is_some_and(|s| matches!(s, SkillId::News(_) | SkillId::Admin(_)))
            && (document_is_empty || trimmed.len() >= 18))
    {
        WriterIntent::Create
    } else {
        WriterIntent::Question
    };

    ResolvedSkillTurn {
        intent,
        skill: detected_skill,
        user_override: explicit_skill.is_some(),
    }
}

/// Estimates token count (approx 3.8 chars/token for Vietnamese UTF-8 text) for telemetry.
pub fn estimate_tokens(text: &str) -> usize {
    (text.chars().count() as f64 / 3.8).ceil() as usize
}

/// Total size of all 22 embedded skills combined (used in benchmarks to prove single-skill savings).
pub fn all_skills_combined_chars() -> usize {
    let mut total = crate::news_skills::NEWS_CORE_SKILL_MD.len();
    for s in NewsSkillId::ALL {
        total += s.skill_markdown().len();
    }
    for s in AdminSkillId::ALL {
        total += s.skill_markdown().len();
    }
    for s in EditingSkillId::ALL {
        total += s.skill_markdown().len();
    }
    total
}
