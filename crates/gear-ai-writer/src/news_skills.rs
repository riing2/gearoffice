//! GearAI News Skills 1.0 — Embedded Skill Registry, Single-Skill Router & Rust Validator.
//!
//! Strictly follows `GearAI_News_Skills_1.0/README.md` & `registry.json`:
//! - Loads ONLY `_common/SKILL.md` + the SINGLE matched specialized `SKILL.md` into the prompt.
//! - NEVER injects all 8 skills or `examples.json` into context.
//! - Enforces the `NewsDraft` JSON schema contract (`title`, `title_fact_ids`, `lead`,
//!   `lead_fact_ids`, `body[{role, text, fact_ids}]`, `captions`, `missing_facts`, `readiness`)
//!   so the Template Engine renders a publication-ready Word article with ZERO manual formatting.
//! - Strictly separated from Vietnamese Administrative Documents (Nghị định 30/2020/NĐ-CP):
//!   NEVER emits Quốc hiệu, Tiêu ngữ, Số văn bản, Nơi nhận, or UBND signature blocks.

use gear_ai_transport::fold_vietnamese_ascii;
use serde::{Deserialize, Serialize};

pub const NEWS_CORE_SKILL_MD: &str = include_str!("../skills/news/_common/SKILL.md");

/// The 8 specialized Vietnamese local-portal news editorial skills.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NewsSkillId {
    Conference,
    Leadership,
    Economy,
    Culture,
    Education,
    Welfare,
    CommunityStory,
    PublicInformation,
}

impl NewsSkillId {
    pub const ALL: [Self; 8] = [
        Self::Conference,
        Self::Leadership,
        Self::Economy,
        Self::Culture,
        Self::Education,
        Self::Welfare,
        Self::CommunityStory,
        Self::PublicInformation,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Conference => "news.conference",
            Self::Leadership => "news.leadership",
            Self::Economy => "news.economy",
            Self::Culture => "news.culture",
            Self::Education => "news.education",
            Self::Welfare => "news.welfare",
            Self::CommunityStory => "news.community_story",
            Self::PublicInformation => "news.public_information",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.id() == id)
    }

    pub fn name_vi(self) -> &'static str {
        match self {
            Self::Conference => "Hội nghị, kỳ họp",
            Self::Leadership => "Hoạt động lãnh đạo, kiểm tra",
            Self::Economy => "Kinh tế, nông nghiệp",
            Self::Culture => "Văn hóa, thể thao, lễ hội",
            Self::Education => "Giáo dục, trường học",
            Self::Welfare => "Y tế, an sinh xã hội",
            Self::CommunityStory => "Gương người tốt, chuyện cộng đồng",
            Self::PublicInformation => "Thông tin, hướng dẫn, thông báo",
        }
    }

    pub fn skill_markdown(self) -> &'static str {
        match self {
            Self::Conference => include_str!("../skills/news/conference/SKILL.md"),
            Self::Leadership => include_str!("../skills/news/leadership/SKILL.md"),
            Self::Economy => include_str!("../skills/news/economy/SKILL.md"),
            Self::Culture => include_str!("../skills/news/culture/SKILL.md"),
            Self::Education => include_str!("../skills/news/education/SKILL.md"),
            Self::Welfare => include_str!("../skills/news/welfare/SKILL.md"),
            Self::CommunityStory => include_str!("../skills/news/community_story/SKILL.md"),
            Self::PublicInformation => include_str!("../skills/news/public_information/SKILL.md"),
        }
    }

    pub fn allowed_roles(self) -> &'static [&'static str] {
        match self {
            Self::Conference => &["event", "participants", "reports", "discussion", "decision", "follow_up"],
            Self::Leadership => &["event", "site_status", "findings", "exchange", "directions", "follow_up"],
            Self::Economy => &["context", "event", "metrics", "implementation", "constraints", "outlook"],
            Self::Culture => &["scene", "event", "activities", "result", "meaning"],
            Self::Education => &["event", "participants", "activities", "learning", "result", "meaning"],
            Self::Welfare => &["event", "context", "beneficiaries", "support", "result", "next_steps"],
            Self::CommunityStory => &["background", "action", "evidence", "community", "meaning"],
            Self::PublicInformation => &["audience", "schedule", "instructions", "requirements", "contact"],
        }
    }
}

/// Detects whether the user prompt requests a **News / Portal Editorial Article** and selects
/// the SINGLE best-matching [`NewsSkillId`].
///
/// Returns `None` for administrative legal documents (`Tờ trình`, `Quyết định`, `Công văn`,
/// `Biên bản`, `Đơn xin...`) so administrative and news pipelines never collide.
pub fn select_news_skill(prompt: &str) -> Option<NewsSkillId> {
    let f = fold_vietnamese_ascii(prompt);
    let has_any = |needles: &[&str]| needles.iter().any(|n| f.contains(n));

    // Explicit administrative document requests must stay in AdministrativeWriting, NOT News!
    let is_explicit_admin_doc = has_any(&[
        "soan to trinh", "viet to trinh", "tao to trinh",
        "soan cong van", "viet cong van", "tao cong van",
        "soan quyet dinh", "viet quyet dinh", "tao quyet dinh",
        "soan nghi quyet", "du thao nghi quyet", "lap bien ban", "soan bien ban",
        "don xin", "don de nghi", "giay moi", "giay gioi thieu", "chuan hoa nd30",
        "nghi dinh 30",
    ]);
    if is_explicit_admin_doc {
        return None;
    }

    let is_news_intent = has_any(&[
        "viet tin", "soan tin", "ban tin", "tin bai", "viet bai", "bai viet",
        "bai phan anh", "tin tuc", "cong thong tin", "trang thong tin",
        "bien tap tin", "dang cong", "tin hoat dong", "tin hoi nghi",
        "tin giao duc", "tin van hoa", "tin kinh te", "tin an sinh",
        "guong nguoi tot", "news_article", "news draft",
    ]);
    if !is_news_intent {
        return None;
    }

    // Score each specialized skill by domain keywords and pick the single highest match.
    let candidates: [(NewsSkillId, &[&str]); 8] = [
        (
            NewsSkillId::Conference,
            &[
                "hoi nghi", "ky hop", "tong ket", "so ket", "tiep xuc cu tri",
                "tap huan", "doi thoai", "hop chuyen de", "dai hoi",
            ],
        ),
        (
            NewsSkillId::Leadership,
            &[
                "kiem tra", "khao sat", "doan cong tac", "lanh dao", "lam viec tai",
                "tham hoi cong vu", "chi dao truc tiep", "tien do cong trinh",
            ],
        ),
        (
            NewsSkillId::Economy,
            &[
                "kinh te", "nong nghiep", "san xuat", "thu hoach", "dau tu cong",
                "ocop", "thuong mai", "du an", "vu mua", "hop tac xa", "xay dung nong thon moi",
            ],
        ),
        (
            NewsSkillId::Culture,
            &[
                "van hoa", "van nghe", "the thao", "le hoi", "le ky niem",
                "di san", "giai bong", "hoi thao", "trung bay", "trien lam",
            ],
        ),
        (
            NewsSkillId::Education,
            &[
                "giao duc", "truong hoc", "hoc sinh", "giao vien", "mam non",
                "tieu hoc", "thcs", "thpt", "trai nghiem", "hoi thi", "khai giang",
            ],
        ),
        (
            NewsSkillId::Welfare,
            &[
                "y te", "an sinh", "kham sang loc", "kham benh", "nguoi co cong",
                "trao qua", "ho ngheo", "can ngheo", "cham lo", "bao tro", "thien nguyen",
            ],
        ),
        (
            NewsSkillId::CommunityStory,
            &[
                "guong", "nguoi tot", "viec tot", "dien hinh", "chuyen cong dong",
                "nep nha", "nghe truyen thong", "bai phan anh", "doi thuong",
            ],
        ),
        (
            NewsSkillId::PublicInformation,
            &[
                "huong dan", "lich tiep nhan", "thu tuc", "dang ky", "canh bao",
                "thong bao dich vu", "thong tin cong khai", "lich cat dien", "lich tiem",
            ],
        ),
    ];

    let mut best = (NewsSkillId::Conference, 0usize);
    for (skill, keywords) in candidates {
        let score = keywords.iter().filter(|k| f.contains(**k)).count();
        if score > best.1 {
            best = (skill, score);
        }
    }
    Some(best.0)
}

/// Composes the compact, single-skill prompt block containing ONLY `_common/SKILL.md`,
/// the single selected skill's `SKILL.md`, and the exact `NewsDraft` JSON output contract.
pub fn compose_news_skill_prompt(skill: NewsSkillId) -> String {
    let roles = skill.allowed_roles().join("\", \"");
    format!(
        "=== CHẾ ĐỘ BIÊN TẬP TIN BÀI CỔNG THÔNG TIN (Skill: {} — {}) ===\n\
         {NEWS_CORE_SKILL_MD}\n\n\
         {}\n\n\
         === HỢP ĐỒNG ĐẦU RA BẮT BUỘC (THỐNG NHẤT RUST -> AI -> VALIDATOR) ===\n\
         - Nếu người dùng CHƯA cung cấp đủ dữ kiện cốt lõi (sự kiện/chủ thể, thời gian/địa bàn, nội dung chính): HÃY HỎI LÀM RÕ ngắn gọn bằng tiếng Việt tự nhiên trước khi tạo bản thảo — KHÔNG tự bịa tên người, chức vụ, số liệu hay phát biểu.\n\
         - Khi ĐỦ dữ kiện, gọi `docx_create_structured_document` với đúng 2 trường `doc_type: \"news_article\"` và `news_draft` theo schema chuẩn:\n\
         {{\n\
           \"doc_type\": \"news_article\",\n\
           \"news_draft\": {{\n\
             \"skill_id\": \"{}\",\n\
             \"title\": \"Tiêu đề câu rõ chủ thể + hành động + trọng tâm\",\n\
             \"title_fact_ids\": [\"F1\"],\n\
             \"lead\": \"Đoạn sapo độc lập 2–4 câu, không trùng nguyên văn thân bài\",\n\
             \"lead_fact_ids\": [\"F1\", \"F2\"],\n\
             \"body\": [\n\
               {{ \"role\": \"<một trong: \"{}\">\", \"text\": \"Nội dung đoạn văn\", \"fact_ids\": [\"F2\"] }}\n\
             ],\n\
             \"captions\": [ {{ \"image_id\": \"IMG1\", \"text\": \"Chú thích ảnh từ tư liệu\", \"fact_ids\": [\"F3\"] }} ],\n\
             \"byline\": \"(chỉ điền nếu có nguồn/tác giả được cung cấp, không thì bỏ qua)\",\n\
             \"missing_facts\": [],\n\
             \"readiness\": \"needs_review\"\n\
           }}\n\
         }}\n\
         - Cổng kiểm định Rust (`validate_news_draft`) sẽ kiểm tra `news_draft` TRƯỚC KHI ghi vào Word (tiêu đề, sapo, `role` hợp lệ, không trùng sapo, `readiness`). Nếu chưa đạt, Word sẽ KHÔNG bị ghi đè và bản nháp được giữ trong chat để sửa lại.\n\
         - Khi đạt kiểm định, Template Engine tự dựng bản Word hoàn chỉnh (A4, Times New Roman, tiêu đề 16pt đậm, sapo 14pt đậm căn đều, thân bài 14pt căn đều thụt đầu dòng 1,27cm, chú thích ảnh 13pt nghiêng giữa, KHÔNG Quốc hiệu/Tiêu ngữ/Số văn bản/Khối ký UBND, KHÔNG làm lộ `fact_ids`). Luôn nhắc người phụ trách duyệt trước khi đăng.",
        skill.id(),
        skill.name_vi(),
        skill.skill_markdown(),
        skill.id(),
        roles
    )
}

/// Structured NewsDraft contract matching `GearAI_News_Skills_1.0/skills/news/*/schema.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewsBodyItem {
    pub role: String,
    pub text: String,
    #[serde(default)]
    pub fact_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewsCaption {
    pub image_id: String,
    pub text: String,
    #[serde(default)]
    pub fact_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewsDraft {
    #[serde(default)]
    pub skill_id: Option<String>,
    pub title: String,
    #[serde(default)]
    pub title_fact_ids: Vec<String>,
    pub lead: String,
    #[serde(default)]
    pub lead_fact_ids: Vec<String>,
    pub body: Vec<NewsBodyItem>,
    #[serde(default)]
    pub captions: Vec<NewsCaption>,
    #[serde(default)]
    pub byline: Option<String>,
    #[serde(default)]
    pub missing_facts: Vec<String>,
    #[serde(default = "default_readiness")]
    pub readiness: String,
}

fn default_readiness() -> String {
    "needs_review".to_string()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewsValidationReport {
    pub passed: bool,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub missing_facts: Vec<String>,
}

/// Rust implementation of `GearAI_News_Skills_1.0/skills/news/*/validation.json`.
pub fn validate_news_draft(draft: &NewsDraft) -> NewsValidationReport {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();

    if draft.title.trim().chars().count() < 8 {
        errors.push("Tiêu đề bản tin quá ngắn (< 8 ký tự).".into());
    }
    if draft.lead.trim().chars().count() < 10 {
        errors.push("Đoạn sapo (lead) quá ngắn (< 10 ký tự).".into());
    }
    if draft.body.is_empty() {
        errors.push("Thân bài bản tin đang rỗng.".into());
    }
    if draft.title_fact_ids.is_empty() {
        warnings.push("Thiếu fact_ids đối chiếu cho tiêu đề (fact_reference_exists).".into());
    }
    if draft.lead_fact_ids.is_empty() {
        warnings.push("Thiếu fact_ids đối chiếu cho đoạn sapo (fact_reference_exists).".into());
    }

    let allowed_roles: Option<&'static [&'static str]> = draft
        .skill_id
        .as_deref()
        .and_then(NewsSkillId::from_id)
        .map(|s| s.allowed_roles());

    let lead_norm = fold_vietnamese_ascii(draft.lead.trim());
    for (idx, item) in draft.body.iter().enumerate() {
        let text_t = item.text.trim();
        if text_t.chars().count() < 10 {
            errors.push(format!("Đoạn thân bài #{} quá ngắn (< 10 ký tự).", idx + 1));
        }
        if let Some(allowed) = allowed_roles
            && !allowed.contains(&item.role.as_str())
        {
            errors.push(format!(
                "Đoạn thân bài #{} dùng role `{}` không thuộc schema của skill `{}` (hợp lệ: {}).",
                idx + 1,
                item.role,
                draft.skill_id.as_deref().unwrap_or(""),
                allowed.join(", ")
            ));
        }
        if item.fact_ids.is_empty() {
            warnings.push(format!(
                "Đoạn thân bài #{} ({}) chưa gắn fact_ids đối chiếu.",
                idx + 1,
                item.role
            ));
        }
        // Duplication check: Sapo must not copy a body paragraph verbatim.
        if !lead_norm.is_empty() && fold_vietnamese_ascii(text_t) == lead_norm {
            warnings.push(format!(
                "Đoạn sapo đang trùng nguyên văn với đoạn thân bài #{} (duplication).",
                idx + 1
            ));
        }
    }

    for (idx, cap) in draft.captions.iter().enumerate() {
        if cap.fact_ids.is_empty() {
            warnings.push(format!("Chú thích ảnh #{} chưa gắn fact_ids.", idx + 1));
        }
    }

    if matches!(draft.readiness.as_str(), "needs_information" | "needs_facts") {
        errors.push("Bản tin còn thiếu dữ kiện cốt lõi (readiness = needs_information), giữ bản nháp trong chat để bổ sung trước khi ghi vào Word.".into());
    }

    NewsValidationReport {
        passed: errors.is_empty(),
        errors,
        warnings,
        missing_facts: draft.missing_facts.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_all_8_news_skills_and_excludes_admin_docs() {
        assert_eq!(
            select_news_skill("Viết tin hội nghị tổng kết công tác năm của xã"),
            Some(NewsSkillId::Conference)
        );
        assert_eq!(
            select_news_skill("Viết tin đoàn công tác lãnh đạo đi kiểm tra tiến độ công trình"),
            Some(NewsSkillId::Leadership)
        );
        assert_eq!(
            select_news_skill("Viết bài về sản xuất nông nghiệp và sản phẩm OCOP"),
            Some(NewsSkillId::Economy)
        );
        assert_eq!(
            select_news_skill("Viết tin lễ hội văn hóa thể thao chào mừng kỷ niệm"),
            Some(NewsSkillId::Culture)
        );
        assert_eq!(
            select_news_skill("Viết tin hoạt động trải nghiệm của học sinh trường THCS"),
            Some(NewsSkillId::Education)
        );
        assert_eq!(
            select_news_skill("Viết tin khám sàng lọc y tế và trao quà an sinh xã hội"),
            Some(NewsSkillId::Welfare)
        );
        assert_eq!(
            select_news_skill("Viết bài phản ánh gương người tốt việc tốt ở địa phương"),
            Some(NewsSkillId::CommunityStory)
        );
        assert_eq!(
            select_news_skill("Viết tin hướng dẫn lịch tiếp nhận hồ sơ và thủ tục đăng ký"),
            Some(NewsSkillId::PublicInformation)
        );
        // Must NEVER hijack administrative documents!
        assert_eq!(select_news_skill("Soạn tờ trình đề nghị phê duyệt kinh phí"), None);
        assert_eq!(select_news_skill("Soạn công văn góp ý dự thảo kế hoạch"), None);
        assert_eq!(select_news_skill("Viết đơn xin nghỉ phép"), None);
    }

    #[test]
    fn validator_catches_duplication_and_missing_facts() {
        let draft = NewsDraft {
            skill_id: Some("news.conference".into()),
            title: "UBND xã tổ chức hội nghị tổng kết công tác năm".into(),
            title_fact_ids: vec!["F1".into()],
            lead: "Sáng 10/12, UBND xã tổ chức hội nghị tổng kết nhiệm vụ năm và triển khai phương hướng mới.".into(),
            lead_fact_ids: vec!["F1".into()],
            body: vec![NewsBodyItem {
                role: "event".into(),
                text: "Sáng 10/12, UBND xã tổ chức hội nghị tổng kết nhiệm vụ năm và triển khai phương hướng mới.".into(),
                fact_ids: vec!["F1".into()],
            }],
            captions: vec![],
            byline: None,
            missing_facts: vec!["Tỷ lệ biểu quyết cụ thể".into()],
            readiness: "needs_review".into(),
        };
        let report = validate_news_draft(&draft);
        assert!(report.passed);
        assert!(report.warnings.iter().any(|w| w.contains("duplication")));
        assert_eq!(report.missing_facts.len(), 1);
    }
}
