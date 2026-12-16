// Copyright (c) 2026 GearOffice Contributors (2Gear).
//! Layer 2: Vietnamese Administrative Template Registry & Agency Profile Engine.
//!
//! Reference legal basis:
//! - Nghị định 30/2020/NĐ-CP (Phụ lục I: thể thức & kỹ thuật trình bày;
//!   Phụ lục II: quy tắc viết hoa; Phụ lục III: chữ viết tắt & Mẫu 1.1–2.2).
//! - Distinguishes strictly between `FormattingMode::Nd30Strict` ("Chuẩn Nghị định 30")
//!   and `FormattingMode::AgencyTemplate` ("Theo mẫu cơ quan").
//! - Runs 100% locally in Rust with ZERO AI API dependency.
//! - NEVER fabricates document numbers, dates, legal bases, signer names, or authority prefixes
//!   (`TM.`, `KT.`, `TL.`, `TUQ.`). Missing items remain explicit verifiable placeholders.

use crate::legal::kb::fold_vietnamese;
use crate::structured_doc::{
    DocBlock, DocType, ListItemSpec, PageMarginsMm, SignatureLayout, SignerSpec,
    StructuredDocument, TextAlignSpec, TextRunSpec,
};

/// Strictness mode separating Nghị định 30/2020/NĐ-CP baseline from local agency conventions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FormattingMode {
    /// Strict compliance with Nghị định 30/2020/NĐ-CP Phụ lục I–III.
    #[default]
    Nd30Strict,
    /// Follows local agency style (e.g. bold `Kính gửi:` or agency-specific spacing) while
    /// flagging any divergence from NĐ30/2020 as an informational note.
    AgencyTemplate,
}

impl FormattingMode {
    pub fn as_key(self) -> &'static str {
        match self {
            Self::Nd30Strict => "nd30_strict",
            Self::AgencyTemplate => "agency_template",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key.trim().to_ascii_lowercase().as_str() {
            "agency" | "agency_template" | "mau_co_quan" => Self::AgencyTemplate,
            _ => Self::Nd30Strict,
        }
    }

    pub fn label_vi(self) -> &'static str {
        match self {
            Self::Nd30Strict => "Chuẩn Nghị định 30",
            Self::AgencyTemplate => "Theo mẫu cơ quan",
        }
    }
}

/// Configurable Agency Profile (Hồ sơ cơ quan) persisted in GearOffice settings.
/// Contains ONLY organizational defaults — never copies wet signatures, stamps, or personal PII.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgencyProfile {
    pub parent_org: Option<String>,
    pub issuing_org: String,
    pub org_abbrev: String,
    pub dept_abbrev: String,
    pub location: String,
    pub default_signer_role: String,
    pub default_signer_name: String,
    pub default_recipients: Vec<String>,
    pub formatting_mode: FormattingMode,
}

impl Default for AgencyProfile {
    fn default() -> Self {
        Self {
            parent_org: None,
            issuing_org: "[TÊN CƠ QUAN BAN HÀNH]".to_string(),
            org_abbrev: "UBND".to_string(),
            dept_abbrev: "VP".to_string(),
            location: "[Địa danh]".to_string(),
            default_signer_role: "[CHỨC VỤ NGƯỜI KÝ]".to_string(),
            default_signer_name: "[Họ và tên người ký]".to_string(),
            default_recipients: vec![
                "Như trên;".to_string(),
                "Lưu: VT, [Đơn vị soạn thảo].".to_string(),
            ],
            formatting_mode: FormattingMode::Nd30Strict,
        }
    }
}

impl AgencyProfile {
    /// Synthetic agency profile matching a commune People's Committee layout (for testing & presets).
    pub fn commune_preset(issuing_org: &str, location: &str) -> Self {
        Self {
            parent_org: None,
            issuing_org: issuing_org.to_string(),
            org_abbrev: "UBND".to_string(),
            dept_abbrev: "VP".to_string(),
            location: location.to_string(),
            default_signer_role: "CHỦ TỊCH".to_string(),
            default_signer_name: "[Họ và tên Chủ tịch]".to_string(),
            default_recipients: vec![
                "Như trên;".to_string(),
                "TT Đảng ủy, TT HĐND xã (để b/c);".to_string(),
                "Chủ tịch, các Phó Chủ tịch UBND xã;".to_string(),
                "Lưu: VT.".to_string(),
            ],
            formatting_mode: FormattingMode::Nd30Strict,
        }
    }

    pub fn doc_number_placeholder(&self, kind_abbrev: Option<&str>) -> String {
        let org = if self.org_abbrev.trim().is_empty() {
            "CQ"
        } else {
            self.org_abbrev.trim()
        };
        match kind_abbrev {
            Some(k) if !k.is_empty() => format!("Số: .../ {k}-{org}").replace(".../", ".../"),
            _ => {
                if self.dept_abbrev.trim().is_empty() {
                    format!("Số: .../{org}")
                } else {
                    format!("Số: .../{org}-{}", self.dept_abbrev.trim())
                }
            }
        }
    }

    pub fn date_location_placeholder(&self) -> String {
        let loc = if self.location.trim().is_empty() {
            "[Địa danh]"
        } else {
            self.location.trim()
        };
        format!("{loc}, ngày ... tháng ... năm 202...")
    }
}

/// Verified metadata entry in the Administrative Template Registry.
#[derive(Clone, Debug)]
pub struct AdminTemplateMeta {
    pub doc_type: DocType,
    pub code: &'static str,
    pub label_vi: &'static str,
    pub legal_sample_ref: &'static str,
    pub uses_two_col_header: bool,
    pub dispatch_subject_in_left_col: bool,
    pub uses_state_recipients: bool,
}

/// Returns the complete verified Administrative Template Registry (NĐ30/2020/NĐ-CP Phụ lục III + common forms).
pub fn template_registry() -> &'static [AdminTemplateMeta] {
    &[
        AdminTemplateMeta {
            doc_type: DocType::OfficialDispatch,
            code: "official_dispatch",
            label_vi: "Công văn hành chính",
            legal_sample_ref: "Mẫu 1.5 — Phụ lục III NĐ 30/2020/NĐ-CP",
            uses_two_col_header: true,
            dispatch_subject_in_left_col: true,
            uses_state_recipients: true,
        },
        AdminTemplateMeta {
            doc_type: DocType::Decision,
            code: "decision",
            label_vi: "Quyết định cá biệt (quy định trực tiếp)",
            legal_sample_ref: "Mẫu 1.2 — Phụ lục III NĐ 30/2020/NĐ-CP",
            uses_two_col_header: true,
            dispatch_subject_in_left_col: false,
            uses_state_recipients: true,
        },
        AdminTemplateMeta {
            doc_type: DocType::DecisionWithAttachment,
            code: "decision_with_attachment",
            label_vi: "Quyết định cá biệt (ban hành quy chế/phụ lục)",
            legal_sample_ref: "Mẫu 1.3 — Phụ lục III NĐ 30/2020/NĐ-CP",
            uses_two_col_header: true,
            dispatch_subject_in_left_col: false,
            uses_state_recipients: true,
        },
        AdminTemplateMeta {
            doc_type: DocType::PersonalApplication,
            code: "personal_application",
            label_vi: "Đơn cá nhân (xin nghỉ phép / đề nghị / xác nhận)",
            legal_sample_ref: "Mẫu đơn cá nhân thông dụng (không gắn thể thức CQNN)",
            uses_two_col_header: false,
            dispatch_subject_in_left_col: false,
            uses_state_recipients: false,
        },
        AdminTemplateMeta {
            doc_type: DocType::LeaveCertificate,
            code: "leave_certificate",
            label_vi: "Giấy nghỉ phép (cơ quan cấp)",
            legal_sample_ref: "Mẫu 1.10 — Phụ lục III NĐ 30/2020/NĐ-CP",
            uses_two_col_header: true,
            dispatch_subject_in_left_col: false,
            uses_state_recipients: true,
        },
        AdminTemplateMeta {
            doc_type: DocType::Invitation,
            code: "invitation",
            label_vi: "Giấy mời",
            legal_sample_ref: "Mẫu 1.8 — Phụ lục III NĐ 30/2020/NĐ-CP",
            uses_two_col_header: true,
            dispatch_subject_in_left_col: false,
            uses_state_recipients: true,
        },
        AdminTemplateMeta {
            doc_type: DocType::Notice,
            code: "notice",
            label_vi: "Thông báo",
            legal_sample_ref: "Mẫu 1.7 — Phụ lục III NĐ 30/2020/NĐ-CP",
            uses_two_col_header: true,
            dispatch_subject_in_left_col: false,
            uses_state_recipients: true,
        },
        AdminTemplateMeta {
            doc_type: DocType::Proposal,
            code: "proposal",
            label_vi: "Tờ trình",
            legal_sample_ref: "Mẫu 1.4 — Phụ lục III NĐ 30/2020/NĐ-CP",
            uses_two_col_header: true,
            dispatch_subject_in_left_col: false,
            uses_state_recipients: true,
        },
        AdminTemplateMeta {
            doc_type: DocType::Report,
            code: "report",
            label_vi: "Báo cáo",
            legal_sample_ref: "Mẫu 1.4 — Phụ lục III NĐ 30/2020/NĐ-CP",
            uses_two_col_header: true,
            dispatch_subject_in_left_col: false,
            uses_state_recipients: true,
        },
        AdminTemplateMeta {
            doc_type: DocType::Plan,
            code: "plan",
            label_vi: "Kế hoạch",
            legal_sample_ref: "Mẫu 1.4 — Phụ lục III NĐ 30/2020/NĐ-CP",
            uses_two_col_header: true,
            dispatch_subject_in_left_col: false,
            uses_state_recipients: true,
        },
        AdminTemplateMeta {
            doc_type: DocType::Minutes,
            code: "minutes",
            label_vi: "Biên bản",
            legal_sample_ref: "Mẫu 1.4 — Phụ lục III NĐ 30/2020/NĐ-CP",
            uses_two_col_header: true,
            dispatch_subject_in_left_col: false,
            uses_state_recipients: false,
        },
        AdminTemplateMeta {
            doc_type: DocType::Resolution,
            code: "resolution",
            label_vi: "Nghị quyết cá biệt",
            legal_sample_ref: "Mẫu 1.1 — Phụ lục III NĐ 30/2020/NĐ-CP",
            uses_two_col_header: true,
            dispatch_subject_in_left_col: false,
            uses_state_recipients: true,
        },
        AdminTemplateMeta {
            doc_type: DocType::IntroductionLetter,
            code: "introduction_letter",
            label_vi: "Giấy giới thiệu",
            legal_sample_ref: "Mẫu 1.9 — Phụ lục III NĐ 30/2020/NĐ-CP",
            uses_two_col_header: true,
            dispatch_subject_in_left_col: false,
            uses_state_recipients: false,
        },
        AdminTemplateMeta {
            doc_type: DocType::PowerOfAttorney,
            code: "power_of_attorney",
            label_vi: "Giấy ủy quyền",
            legal_sample_ref: "Mẫu 1.4 — Phụ lục III NĐ 30/2020/NĐ-CP",
            uses_two_col_header: true,
            dispatch_subject_in_left_col: false,
            uses_state_recipients: true,
        },
        AdminTemplateMeta {
            doc_type: DocType::Appendix,
            code: "appendix",
            label_vi: "Phụ lục kèm theo văn bản",
            legal_sample_ref: "Mẫu 2.2 — Phụ lục III NĐ 30/2020/NĐ-CP",
            uses_two_col_header: false,
            dispatch_subject_in_left_col: false,
            uses_state_recipients: false,
        },
    ]
}

/// Enforces Nghị định 30/2020/NĐ-CP Phụ lục I date zero-padding rule:
/// - Day 1..=9 MUST have a leading `0` (e.g. `ngày 05`).
/// - Month 1..=2 MUST have a leading `0` (e.g. `tháng 01`, `tháng 02`).
/// - Months 3..=12 are preserved as written (no alteration).
/// - Placeholders like `ngày ... tháng ... năm ...` are preserved verbatim.
pub fn normalize_vn_date_zero_padding(input: &str) -> String {
    let mut out = input.to_string();
    // Normalize "ngày D " where D is single digit 1..=9
    out = pad_single_digit_after(&out, "ngày ", 1, 9);
    out = pad_single_digit_after(&out, "Ngày ", 1, 9);
    // Normalize "tháng M " where M is 1 or 2
    out = pad_single_digit_after(&out, "tháng ", 1, 2);
    out = pad_single_digit_after(&out, "Tháng ", 1, 2);
    out
}

fn pad_single_digit_after(input: &str, keyword: &str, min_v: u32, max_v: u32) -> String {
    let mut result = String::with_capacity(input.len() + 4);
    let mut rest = input;
    while let Some(pos) = rest.find(keyword) {
        result.push_str(&rest[..pos + keyword.len()]);
        let after = &rest[pos + keyword.len()..];
        let mut chars = after.chars();
        if let Some(d1) = chars.next()
            && d1.is_ascii_digit()
        {
            let next_ch = chars.next();
            let is_single_digit = next_ch.is_none_or(|c| !c.is_ascii_digit());
            if is_single_digit {
                let val = d1.to_digit(10).unwrap_or(0);
                if val >= min_v && val <= max_v {
                    result.push('0');
                    result.push(d1);
                    rest = &after[d1.len_utf8()..];
                    continue;
                }
            }
        }
        rest = after;
    }
    result.push_str(rest);
    result
}

/// Detects whether a date string violates NĐ30/2020 Phụ lục I zero-padding (day < 10 or month 1–2).
pub fn has_unpadded_vn_date(text: &str) -> bool {
    normalize_vn_date_zero_padding(text) != text
}

/// Automatically classifies a Vietnamese user request into the exact [`DocType`].
pub fn detect_admin_doc_type(prompt: &str) -> DocType {
    let low = fold_vietnamese(prompt);
    // Check leave certificate BEFORE personal leave application so they are NEVER confused!
    if low.contains("giay nghi phep") || low.contains("mau 1.10") || low.contains("gnp") {
        return DocType::LeaveCertificate;
    }
    if low.contains("don xin")
        || low.contains("don de nghi")
        || low.contains("don kien nghi")
        || low.contains("don khieu nai")
        || low.contains("don trinh bay")
        || low.contains("xin nghi phep")
        || low.contains("xin nghi viec")
        || low.contains("xin xac nhan")
    {
        return DocType::PersonalApplication;
    }
    if low.contains("cong van") || low.contains("v/v") {
        return DocType::OfficialDispatch;
    }
    if low.contains("quyet dinh") {
        if low.contains("ban hanh quy che")
            || low.contains("ban hanh ke hoach")
            || low.contains("kem theo phu luc")
            || low.contains("kem phu luc")
            || low.contains("mau 1.3")
        {
            return DocType::DecisionWithAttachment;
        }
        return DocType::Decision;
    }
    if low.contains("giay moi") || low.contains("thu moi hop") {
        return DocType::Invitation;
    }
    if low.contains("giay gioi thieu") {
        return DocType::IntroductionLetter;
    }
    if low.contains("giay uy quyen") {
        return DocType::PowerOfAttorney;
    }
    if low.contains("nghi quyet") {
        return DocType::Resolution;
    }
    if low.contains("thong bao") {
        return DocType::Notice;
    }
    if low.contains("to trinh") {
        return DocType::Proposal;
    }
    if low.contains("bao cao") {
        return DocType::Report;
    }
    if low.contains("ke hoach") {
        return DocType::Plan;
    }
    if low.contains("bien ban") {
        return DocType::Minutes;
    }
    if low.contains("phu luc") {
        return DocType::Appendix;
    }
    if low.contains("hop dong") {
        return DocType::Contract;
    }
    DocType::Administrative
}

fn nd30_margins() -> PageMarginsMm {
    PageMarginsMm {
        top: Some(20.0),
        bottom: Some(20.0),
        left: Some(30.0),
        right: Some(20.0),
    }
}

fn body_para(text: impl Into<String>) -> DocBlock {
    DocBlock::Paragraph {
        runs: vec![TextRunSpec::plain(text)],
        align: Some(TextAlignSpec::Justify),
        first_line_indent_cm: Some(1.27),
        left_indent_cm: None,
        space_before_pt: Some(0.0),
        space_after_pt: Some(6.0),
        font_size_pt: Some(14.0),
    }
}

fn italic_basis_para(text: impl Into<String>) -> DocBlock {
    DocBlock::Paragraph {
        runs: vec![TextRunSpec {
            text: text.into(),
            bold: false,
            italic: true,
            underline: false,
            font_size_pt: Some(14.0),
        }],
        align: Some(TextAlignSpec::Justify),
        first_line_indent_cm: Some(1.27),
        left_indent_cm: None,
        space_before_pt: Some(0.0),
        space_after_pt: Some(6.0),
        font_size_pt: Some(14.0),
    }
}

fn article_para(label: &str, body: &str) -> DocBlock {
    DocBlock::Paragraph {
        runs: vec![
            TextRunSpec {
                text: format!("{label} "),
                bold: true,
                italic: false,
                underline: false,
                font_size_pt: Some(14.0),
            },
            TextRunSpec::plain(body),
        ],
        align: Some(TextAlignSpec::Justify),
        first_line_indent_cm: Some(1.27),
        left_indent_cm: None,
        space_before_pt: Some(0.0),
        space_after_pt: Some(6.0),
        font_size_pt: Some(14.0),
    }
}

fn std_national_header(
    profile: &AgencyProfile,
    kind_abbrev: Option<&str>,
    dispatch_subject: Option<String>,
) -> DocBlock {
    DocBlock::NationalHeader {
        parent_org: profile.parent_org.clone(),
        issuing_org: Some(profile.issuing_org.clone()),
        doc_number: Some(profile.doc_number_placeholder(kind_abbrev)),
        dispatch_subject,
        motto_top: "CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM".to_string(),
        motto_bottom: "Độc lập - Tự do - Hạnh phúc".to_string(),
        date_location: Some(profile.date_location_placeholder()),
    }
}

fn std_signature_block(profile: &AgencyProfile, with_recipients: bool) -> DocBlock {
    DocBlock::SignatureBlock {
        signers: vec![SignerSpec {
            role: profile.default_signer_role.clone(),
            subtitle: None,
            instruction: None,
            date_location: None,
            name: Some(profile.default_signer_name.clone()),
            sign_space_pt: Some(54.0),
        }],
        layout: SignatureLayout::Right,
        recipients_title: with_recipients.then(|| "Nơi nhận:".to_string()),
        recipients: if with_recipients {
            profile.default_recipients.clone()
        } else {
            Vec::new()
        },
    }
}

/// Layer 2 local template builder: generates a complete, NĐ30/2020-compliant [`StructuredDocument`]
/// for any supported Vietnamese administrative or personal document type — 100% locally offline!
pub fn build_admin_template(
    doc_type: DocType,
    profile: &AgencyProfile,
    topic_hint: Option<&str>,
) -> StructuredDocument {
    let topic = topic_hint
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("[Nội dung/Trích yếu cần xác minh]");
    let bold_kinh_gui = profile.formatting_mode == FormattingMode::AgencyTemplate;

    match doc_type {
        // A. Công văn — Mẫu 1.5 (KHÔNG có heading "CÔNG VĂN"; V/v nằm ở cột trái dưới Số/ký hiệu!)
        DocType::OfficialDispatch => {
            let subj = if topic.starts_with("V/v") || topic.starts_with("Về việc") {
                topic.to_string()
            } else {
                format!("V/v {topic}")
            };
            StructuredDocument {
                doc_type: DocType::OfficialDispatch,
                font_family: Some("Times New Roman".into()),
                font_size_pt: Some(14.0),
                margins_mm: Some(nd30_margins()),
                header: None,
                footer: None,
                show_page_numbers: Some(true),
                basis_italic: Some(false),
                blocks: vec![
                    std_national_header(profile, None, Some(subj)),
                    DocBlock::FormField {
                        label: "Kính gửi:".into(),
                        value: "[Tên cơ quan, tổ chức, cá nhân nhận công văn]".into(),
                        bold_label: bold_kinh_gui,
                        indent_cm: Some(1.27),
                    },
                    body_para(format!(
                        "Thực hiện [văn bản chỉ đạo / yêu cầu cần xác minh], {} trao đổi/đề nghị nội dung liên quan đến {topic} như sau:",
                        profile.issuing_org
                    )),
                    body_para("1. [Nội dung chính thứ nhất — trình bày cụ thể, căn cứ thực tế và số liệu đã xác minh]."),
                    body_para("2. [Nội dung đề nghị phối hợp / kiến nghị và thời hạn phản hồi nếu có]."),
                    body_para(format!("{} trân trọng đề nghị Quý cơ quan quan tâm, phối hợp thực hiện./.", profile.issuing_org)),
                    std_signature_block(profile, true),
                ],
            }
        }

        // B1. Quyết định cá biệt (quy định trực tiếp — Mẫu 1.2)
        DocType::Decision => StructuredDocument {
            doc_type: DocType::Decision,
            font_family: Some("Times New Roman".into()),
            font_size_pt: Some(14.0),
            margins_mm: Some(nd30_margins()),
            header: None,
            footer: None,
            show_page_numbers: Some(true),
            basis_italic: Some(true),
            blocks: vec![
                std_national_header(profile, Some("QĐ"), None),
                DocBlock::Heading {
                    level: 1,
                    text: "QUYẾT ĐỊNH".into(),
                    subtitle: Some(format!("Về việc {topic}")),
                    align: Some(TextAlignSpec::Center),
                },
                DocBlock::Paragraph {
                    runs: vec![TextRunSpec {
                        text: format!("{} {}", profile.default_signer_role.to_uppercase(), profile.issuing_org.to_uppercase()),
                        bold: true,
                        italic: false,
                        underline: false,
                        font_size_pt: Some(14.0),
                    }],
                    align: Some(TextAlignSpec::Center),
                    first_line_indent_cm: None,
                    left_indent_cm: None,
                    space_before_pt: Some(6.0),
                    space_after_pt: Some(6.0),
                    font_size_pt: Some(14.0),
                },
                italic_basis_para("Căn cứ Luật Tổ chức chính quyền địa phương số 72/2025/QH15 ngày 16 tháng 6 năm 2025;"),
                italic_basis_para("Căn cứ [văn bản pháp lý chuyên ngành liên quan — cần xác minh];"),
                italic_basis_para("Xét đề nghị của [Chức danh/Đơn vị đề nghị — cần xác minh]."),
                DocBlock::Paragraph {
                    runs: vec![TextRunSpec {
                        text: "QUYẾT ĐỊNH:".into(),
                        bold: true,
                        italic: false,
                        underline: false,
                        font_size_pt: Some(14.0),
                    }],
                    align: Some(TextAlignSpec::Center),
                    first_line_indent_cm: None,
                    left_indent_cm: None,
                    space_before_pt: Some(6.0),
                    space_after_pt: Some(6.0),
                    font_size_pt: Some(14.0),
                },
                article_para("Điều 1.", &format!("[Nội dung quyết định trực tiếp về {topic}].")),
                article_para("Điều 2.", "[Trách nhiệm tổ chức thực hiện và tiến độ cụ thể]."),
                article_para("Điều 3.", "Quyết định này có hiệu lực kể từ ngày ký. [Chánh Văn phòng / Các cơ quan, đơn vị, cá nhân liên quan] chịu trách nhiệm thi hành Quyết định này./."),
                std_signature_block(profile, true),
            ],
        },

        // B2. Quyết định cá biệt ban hành quy chế/kế hoạch/phụ lục kèm theo — Mẫu 1.3
        DocType::DecisionWithAttachment => StructuredDocument {
            doc_type: DocType::DecisionWithAttachment,
            font_family: Some("Times New Roman".into()),
            font_size_pt: Some(14.0),
            margins_mm: Some(nd30_margins()),
            header: None,
            footer: None,
            show_page_numbers: Some(true),
            basis_italic: Some(true),
            blocks: vec![
                std_national_header(profile, Some("QĐ"), None),
                DocBlock::Heading {
                    level: 1,
                    text: "QUYẾT ĐỊNH".into(),
                    subtitle: Some(format!("Về việc ban hành {topic}")),
                    align: Some(TextAlignSpec::Center),
                },
                DocBlock::Paragraph {
                    runs: vec![TextRunSpec {
                        text: format!("{} {}", profile.default_signer_role.to_uppercase(), profile.issuing_org.to_uppercase()),
                        bold: true,
                        italic: false,
                        underline: false,
                        font_size_pt: Some(14.0),
                    }],
                    align: Some(TextAlignSpec::Center),
                    first_line_indent_cm: None,
                    left_indent_cm: None,
                    space_before_pt: Some(6.0),
                    space_after_pt: Some(6.0),
                    font_size_pt: Some(14.0),
                },
                italic_basis_para("Căn cứ Luật Tổ chức chính quyền địa phương số 72/2025/QH15 ngày 16 tháng 6 năm 2025;"),
                italic_basis_para("Xét đề nghị của [Đơn vị trình — cần xác minh]."),
                DocBlock::Paragraph {
                    runs: vec![TextRunSpec {
                        text: "QUYẾT ĐỊNH:".into(),
                        bold: true,
                        italic: false,
                        underline: false,
                        font_size_pt: Some(14.0),
                    }],
                    align: Some(TextAlignSpec::Center),
                    first_line_indent_cm: None,
                    left_indent_cm: None,
                    space_before_pt: Some(6.0),
                    space_after_pt: Some(6.0),
                    font_size_pt: Some(14.0),
                },
                article_para("Điều 1.", &format!("Ban hành kèm theo Quyết định này {topic}.")),
                article_para("Điều 2.", "Quyết định này có hiệu lực thi hành kể từ ngày [ngày/tháng/năm hoặc ngày ký]."),
                article_para("Điều 3.", "[Các cơ quan, đơn vị, tổ chức và cá nhân có liên quan] chịu trách nhiệm thi hành Quyết định này./."),
                std_signature_block(profile, true),
                DocBlock::PageBreak,
                DocBlock::Heading {
                    level: 1,
                    text: "PHỤ LỤC".into(),
                    subtitle: Some(format!(
                        "{topic}\n(Ban hành kèm theo Quyết định số .../QĐ-{} ngày ... tháng ... năm ... của {})",
                        profile.org_abbrev, profile.issuing_org
                    )),
                    align: Some(TextAlignSpec::Center),
                },
                DocBlock::Table {
                    headers: vec!["STT".into(), "Nội dung".into(), "Đơn vị thực hiện".into(), "Thời hạn".into()],
                    rows: vec![vec!["1".into(), "[Nội dung 1]".into(), "[Đơn vị]".into(), "[Thời hạn]".into()]],
                    col_widths_pct: vec![10.0, 45.0, 25.0, 20.0],
                    bordered: true,
                },
            ],
        },

        // C. Đơn cá nhân (Đơn xin nghỉ phép / nghỉ việc / xác nhận / đề nghị — KHÔNG gắn số hiệu/CQNN/Nơi nhận!)
        DocType::PersonalApplication => {
            let low = fold_vietnamese(topic);
            let is_leave = low.contains("nghi phep");
            let title = if is_leave {
                "ĐƠN XIN NGHỈ PHÉP"
            } else if low.contains("nghi viec") {
                "ĐƠN XIN NGHỈ VIỆC"
            } else if low.contains("xac nhan") {
                "ĐƠN XIN XÁC NHẬN"
            } else if low.contains("xin viec") {
                "ĐƠN XIN VIỆC"
            } else {
                "ĐƠN ĐỀ NGHỊ"
            };
            let mut blocks = vec![
                DocBlock::NationalHeader {
                    parent_org: None,
                    issuing_org: None,
                    doc_number: None,
                    dispatch_subject: None,
                    motto_top: "CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM".into(),
                    motto_bottom: "Độc lập - Tự do - Hạnh phúc".into(),
                    date_location: None,
                },
                DocBlock::Heading {
                    level: 1,
                    text: title.into(),
                    subtitle: None,
                    align: Some(TextAlignSpec::Center),
                },
                DocBlock::FormField {
                    label: "Kính gửi:".into(),
                    value: if is_leave {
                        "[Thủ trưởng cơ quan, đơn vị / Trưởng phòng Tổ chức - Hành chính]".into()
                    } else {
                        "[Tên lãnh đạo / Cơ quan / Phòng ban có thẩm quyền]".into()
                    },
                    bold_label: true,
                    indent_cm: Some(1.0),
                },
                DocBlock::FormField {
                    label: "Tôi tên là:".into(),
                    value: "[Họ và tên]".into(),
                    bold_label: false,
                    indent_cm: None,
                },
                DocBlock::FormField {
                    label: "Chức vụ, đơn vị công tác:".into(),
                    value: "[Chức vụ, phòng/ban công tác]".into(),
                    bold_label: false,
                    indent_cm: None,
                },
            ];
            if is_leave {
                blocks.push(DocBlock::FormField {
                    label: "Thời gian xin nghỉ phép:".into(),
                    value: "Từ ngày [dd/mm/yyyy] đến hết ngày [dd/mm/yyyy] (tổng số [...] ngày làm việc).".into(),
                    bold_label: false,
                    indent_cm: None,
                });
                blocks.push(DocBlock::FormField {
                    label: "Lý do xin nghỉ phép:".into(),
                    value: "[Ghi rõ lý do xin nghỉ phép].".into(),
                    bold_label: false,
                    indent_cm: None,
                });
                blocks.push(DocBlock::FormField {
                    label: "Nơi nghỉ phép và số điện thoại liên hệ:".into(),
                    value: "[Địa chỉ nơi nghỉ, số điện thoại liên hệ].".into(),
                    bold_label: false,
                    indent_cm: None,
                });
                blocks.push(DocBlock::FormField {
                    label: "Người được bàn giao công việc:".into(),
                    value: "[Họ và tên, chức vụ người nhận bàn giao công việc].".into(),
                    bold_label: false,
                    indent_cm: None,
                });
                blocks.push(body_para("Tôi xin cam kết đã bàn giao đầy đủ công việc đang phụ trách và sẽ trở lại làm việc đúng thời hạn quy định."));
                blocks.push(body_para("Kính mong Thủ trưởng cơ quan, đơn vị xem xét, chấp thuận. Tôi xin trân trọng cảm ơn!"));
            } else {
                blocks.push(DocBlock::FormField {
                    label: "Số điện thoại liên hệ:".into(),
                    value: "[Số điện thoại]".into(),
                    bold_label: false,
                    indent_cm: None,
                });
                blocks.push(body_para(format!("Nay tôi làm đơn này kính đề nghị Quý lãnh đạo xem xét giải quyết nội dung: {topic}.")));
                blocks.push(body_para("Lý do / căn cứ đề nghị: [Ghi rõ lý do, thông tin cụ thể]."));
                blocks.push(body_para("Kính mong Quý lãnh đạo xem xét, chấp thuận. Tôi xin trân trọng cảm ơn!"));
            }
            blocks.push(DocBlock::SignatureBlock {
                signers: vec![
                    SignerSpec {
                        role: "Ý KIẾN CỦA LÃNH ĐẠO PHÊ DUYỆT".into(),
                        subtitle: None,
                        instruction: Some("(Ký, ghi rõ họ tên)".into()),
                        date_location: None,
                        name: None,
                        sign_space_pt: Some(48.0),
                    },
                    SignerSpec {
                        role: "NGƯỜI LÀM ĐƠN".into(),
                        subtitle: None,
                        instruction: Some("(Ký và ghi rõ họ tên)".into()),
                        date_location: Some(profile.date_location_placeholder()),
                        name: Some("[Họ và tên]".into()),
                        sign_space_pt: Some(48.0),
                    },
                ],
                layout: SignatureLayout::Columns,
                recipients_title: None,
                recipients: Vec::new(),
            });
            StructuredDocument {
                doc_type: DocType::PersonalApplication,
                font_family: Some("Times New Roman".into()),
                font_size_pt: Some(14.0),
                margins_mm: Some(nd30_margins()),
                header: None,
                footer: None,
                show_page_numbers: Some(false),
                basis_italic: Some(false),
                blocks,
            }
        }

        // D. Giấy nghỉ phép cơ quan cấp — Mẫu 1.10 Phụ lục III (KHÔNG nhầm với Đơn xin nghỉ phép!)
        DocType::LeaveCertificate => StructuredDocument {
            doc_type: DocType::LeaveCertificate,
            font_family: Some("Times New Roman".into()),
            font_size_pt: Some(14.0),
            margins_mm: Some(nd30_margins()),
            header: None,
            footer: None,
            show_page_numbers: Some(false),
            basis_italic: Some(false),
            blocks: vec![
                std_national_header(profile, Some("GNP"), None),
                DocBlock::Heading {
                    level: 1,
                    text: "GIẤY NGHỈ PHÉP".into(),
                    subtitle: None,
                    align: Some(TextAlignSpec::Center),
                },
                body_para("Xét Đơn xin nghỉ phép ngày [dd/mm/yyyy] của ông/bà [Họ và tên],"),
                DocBlock::FormField {
                    label: "Cấp cho ông/bà:".into(),
                    value: "[Họ và tên cán bộ, công chức, viên chức]".into(),
                    bold_label: false,
                    indent_cm: None,
                },
                DocBlock::FormField {
                    label: "Chức vụ, đơn vị công tác:".into(),
                    value: "[Chức vụ, phòng/ban]".into(),
                    bold_label: false,
                    indent_cm: None,
                },
                DocBlock::FormField {
                    label: "Được nghỉ phép (chế độ nghỉ):".into(),
                    value: "[Nghỉ phép năm / Nghỉ việc riêng — cần xác minh]".into(),
                    bold_label: false,
                    indent_cm: None,
                },
                DocBlock::FormField {
                    label: "Thời gian nghỉ:".into(),
                    value: "Từ ngày [dd/mm/yyyy] đến hết ngày [dd/mm/yyyy] ([...] ngày làm việc)".into(),
                    bold_label: false,
                    indent_cm: None,
                },
                DocBlock::FormField {
                    label: "Nơi nghỉ phép:".into(),
                    value: "[Địa chỉ nơi nghỉ phép]".into(),
                    bold_label: false,
                    indent_cm: None,
                },
                std_signature_block(profile, true),
            ],
        },

        // E1. Giấy mời — Mẫu 1.8 & thực tế UBND xã Ninh Bình
        DocType::Invitation => StructuredDocument {
            doc_type: DocType::Invitation,
            font_family: Some("Times New Roman".into()),
            font_size_pt: Some(14.0),
            margins_mm: Some(nd30_margins()),
            header: None,
            footer: None,
            show_page_numbers: Some(true),
            basis_italic: Some(false),
            blocks: vec![
                std_national_header(profile, Some("GM"), None),
                DocBlock::Heading {
                    level: 1,
                    text: "GIẤY MỜI".into(),
                    subtitle: Some(topic.to_string()),
                    align: Some(TextAlignSpec::Center),
                },
                DocBlock::FormField {
                    label: "Kính gửi:".into(),
                    value: "[Tên đại biểu / Cơ quan, đơn vị được mời]".into(),
                    bold_label: bold_kinh_gui,
                    indent_cm: Some(1.27),
                },
                body_para(format!("{} trân trọng kính mời Quý đại biểu tham dự hội nghị/cuộc họp về nội dung: {topic}.", profile.issuing_org)),
                DocBlock::FormField {
                    label: "1. Thành phần:".into(),
                    value: "[Ghi rõ thành phần tham dự]".into(),
                    bold_label: true,
                    indent_cm: Some(1.27),
                },
                DocBlock::FormField {
                    label: "2. Nội dung:".into(),
                    value: topic.to_string(),
                    bold_label: true,
                    indent_cm: Some(1.27),
                },
                DocBlock::FormField {
                    label: "3. Thời gian:".into(),
                    value: "[Giờ:phút], ngày [dd] tháng [mm] năm [yyyy]".into(),
                    bold_label: true,
                    indent_cm: Some(1.27),
                },
                DocBlock::FormField {
                    label: "4. Địa điểm:".into(),
                    value: "[Phòng họp / Trụ sở cơ quan]".into(),
                    bold_label: true,
                    indent_cm: Some(1.27),
                },
                DocBlock::FormField {
                    label: "5. Yêu cầu chuẩn bị:".into(),
                    value: "[Tài liệu, báo cáo hoặc ý kiến chuẩn bị nếu có]".into(),
                    bold_label: true,
                    indent_cm: Some(1.27),
                },
                body_para("Đề nghị Quý đại biểu bố trí thời gian tham dự đúng thành phần và đúng giờ./."),
                std_signature_block(profile, true),
            ],
        },

        // E2. Thông báo — Mẫu 1.7
        DocType::Notice => StructuredDocument {
            doc_type: DocType::Notice,
            font_family: Some("Times New Roman".into()),
            font_size_pt: Some(14.0),
            margins_mm: Some(nd30_margins()),
            header: None,
            footer: None,
            show_page_numbers: Some(true),
            basis_italic: Some(false),
            blocks: vec![
                std_national_header(profile, Some("TB"), None),
                DocBlock::Heading {
                    level: 1,
                    text: "THÔNG BÁO".into(),
                    subtitle: Some(topic.to_string()),
                    align: Some(TextAlignSpec::Center),
                },
                body_para(format!("{} thông báo đến các cơ quan, đơn vị, tổ chức và cá nhân liên quan nội dung về {topic} như sau:", profile.issuing_org)),
                body_para("1. [Nội dung thông báo cụ thể]."),
                body_para("2. [Thời gian, địa điểm hoặc hướng dẫn tổ chức thực hiện]."),
                body_para(format!("{} thông báo để các cơ quan, đơn vị biết và phối hợp thực hiện./.", profile.issuing_org)),
                std_signature_block(profile, true),
            ],
        },

        // E3. Tờ trình — Mẫu 1.4 Phụ lục III NĐ 30/2020/NĐ-CP & Profile Tờ trình Giao Thủy
        DocType::Proposal => {
            let topic_fold = fold_vietnamese(topic);
            let is_public_consultation = topic_fold.contains("lay y kien nhan dan")
                || topic_fold.contains("dan chu o co so")
                || topic_fold.contains("lay y kien cu tri")
                || topic_fold.contains("lay y kien cong dong");
            let clean_subject = topic
                .strip_prefix("Về việc ")
                .or_else(|| topic.strip_prefix("về việc "))
                .or_else(|| topic.strip_prefix("V/v "))
                .unwrap_or(topic);

            let mut blocks = vec![
                std_national_header(profile, Some("TTr"), None),
                DocBlock::Heading {
                    level: 1,
                    text: "TỜ TRÌNH".into(),
                    subtitle: Some(format!("Về việc {clean_subject}")),
                    align: Some(TextAlignSpec::Center),
                },
                DocBlock::Addressees {
                    label: "Kính gửi:".into(),
                    recipients: vec![
                        "[Ủy ban nhân dân cấp trên có thẩm quyền phê duyệt]".into(),
                        "[Sở/Ngành hoặc cơ quan chuyên môn phối hợp (nếu có)]".into(),
                    ],
                },
                // Profile Tờ trình Giao Thủy: Căn cứ trình bày từng đoạn riêng, chữ đứng 14pt, thụt đầu dòng 1,27cm, căn đều.
                body_para("Căn cứ Luật Tổ chức chính quyền địa phương số 72/2025/QH15 ngày 16 tháng 6 năm 2025;"),
            ];
            if is_public_consultation {
                blocks.push(body_para(
                    "Căn cứ Luật Thực hiện dân chủ ở cơ sở số 10/2022/QH15 ngày 10 tháng 11 năm 2022;",
                ));
            }
            blocks.push(body_para(
                "Căn cứ [văn bản pháp lý chuyên ngành, quyết định hoặc hồ sơ thẩm định liên quan — cần xác minh];",
            ));
            blocks.push(body_para(format!(
                "{} kính trình [Cơ quan có thẩm quyền] xem xét, phê duyệt nội dung về {clean_subject} như sau:",
                profile.issuing_org
            )));
            blocks.push(DocBlock::Heading {
                level: 2,
                text: "1. Kết quả rà soát, thẩm định".into(),
                subtitle: None,
                align: Some(TextAlignSpec::Left),
            });
            blocks.push(body_para(
                "[Trình bày hiện trạng, kết quả rà soát, thẩm định hồ sơ và yêu cầu thực tiễn tại địa phương].",
            ));
            blocks.push(DocBlock::Heading {
                level: 2,
                text: "2. Nội dung chủ yếu đề nghị phê duyệt".into(),
                subtitle: None,
                align: Some(TextAlignSpec::Left),
            });
            if is_public_consultation {
                blocks.push(DocBlock::Heading {
                    level: 3,
                    text: "2.1. Đối tượng, phạm vi và nội dung lấy ý kiến Nhân dân".into(),
                    subtitle: None,
                    align: Some(TextAlignSpec::Left),
                });
                blocks.push(body_para(
                    "[Nhân dân, hộ gia đình, đại diện thôn/xóm/tổ dân phố chịu tác động trực tiếp; quy mô, địa điểm và phương án tổ chức thực hiện].",
                ));
                blocks.push(DocBlock::Heading {
                    level: 3,
                    text: "2.2. Hình thức, thời gian và tổ chức tổng hợp kết quả".into(),
                    subtitle: None,
                    align: Some(TextAlignSpec::Left),
                });
                blocks.push(body_para(
                    "[Họp thôn/tổ dân phố, phát phiếu lấy ý kiến, niêm yết công khai tại trụ sở UBND và nhà văn hóa; thời gian dự kiến từ ngày ... đến ngày ...].",
                ));
            } else {
                blocks.push(DocBlock::Heading {
                    level: 3,
                    text: "2.1. Danh sách đối tượng / hạng mục đề nghị phê duyệt".into(),
                    subtitle: None,
                    align: Some(TextAlignSpec::Left),
                });
                blocks.push(body_para(
                    "[Nêu cụ thể số lượng đối tượng, đơn vị hoặc hạng mục đề nghị phê duyệt. Cụ thể:]",
                ));
                blocks.push(DocBlock::Table {
                    headers: vec![
                        "TT".into(),
                        "Đơn vị / Hạng mục".into(),
                        "Số lượng".into(),
                        "Mức hỗ trợ / Đơn giá (đồng)".into(),
                        "Kinh phí đề nghị (đồng)".into(),
                    ],
                    rows: vec![
                        vec!["1".into(), "[Đơn vị / Hạng mục 1]".into(), "[SL]".into(), "[Đơn giá]".into(), "[Thành tiền]".into()],
                        vec!["".into(), "Tổng cộng".into(), "[Tổng SL]".into(), "".into(), "[Tổng kinh phí]".into()],
                    ],
                    col_widths_pct: vec![8.0, 36.0, 14.0, 21.0, 21.0],
                    bordered: true,
                });
            }
            blocks.push(DocBlock::Heading {
                level: 2,
                text: "3. Đề xuất, kiến nghị và tổ chức thực hiện".into(),
                subtitle: None,
                align: Some(TextAlignSpec::Left),
            });
            blocks.push(DocBlock::Heading {
                level: 4,
                text: "a) Phương án kinh phí / nguồn lực thực hiện".into(),
                subtitle: None,
                align: Some(TextAlignSpec::Left),
            });
            blocks.push(body_para("[Nêu rõ tổng kinh phí (bằng số và bằng chữ), nguồn vốn và phân bổ theo đơn vị nếu có]."));
            blocks.push(DocBlock::Heading {
                level: 4,
                text: "b) Kiến nghị xem xét, phê duyệt".into(),
                subtitle: None,
                align: Some(TextAlignSpec::Left),
            });
            blocks.push(body_para(format!(
                "{} kính trình [Cơ quan có thẩm quyền] xem xét, phê duyệt./.",
                profile.issuing_org
            )));
            blocks.push(std_signature_block(profile, true));

            StructuredDocument {
                doc_type: DocType::Proposal,
                font_family: Some("Times New Roman".into()),
                font_size_pt: Some(14.0),
                margins_mm: Some(nd30_margins()),
                header: None,
                footer: None,
                show_page_numbers: Some(true),
                basis_italic: Some(false),
                blocks,
            }
        }

        // E4. Báo cáo — Mẫu 1.4
        DocType::Report => StructuredDocument {
            doc_type: DocType::Report,
            font_family: Some("Times New Roman".into()),
            font_size_pt: Some(14.0),
            margins_mm: Some(nd30_margins()),
            header: None,
            footer: None,
            show_page_numbers: Some(true),
            basis_italic: Some(false),
            blocks: vec![
                std_national_header(profile, Some("BC"), None),
                DocBlock::Heading {
                    level: 1,
                    text: "BÁO CÁO".into(),
                    subtitle: Some(topic.to_string()),
                    align: Some(TextAlignSpec::Center),
                },
                DocBlock::FormField {
                    label: "Kính gửi:".into(),
                    value: "[Cơ quan nhận báo cáo]".into(),
                    bold_label: bold_kinh_gui,
                    indent_cm: Some(1.27),
                },
                DocBlock::Heading { level: 2, text: "I. TÌNH HÌNH THỰC HIỆN VÀ KẾT QUẢ ĐẠT ĐƯỢC".into(), subtitle: None, align: Some(TextAlignSpec::Left) },
                body_para("[Tóm tắt kết quả thực hiện và số liệu đã xác minh]."),
                DocBlock::Table {
                    headers: vec!["STT".into(), "Chỉ tiêu".into(), "Đơn vị tính".into(), "Kết quả".into()],
                    rows: vec![vec!["1".into(), "[Chỉ tiêu 1]".into(), "[ĐVT]".into(), "[Số liệu]".into()]],
                    col_widths_pct: vec![10.0, 45.0, 20.0, 25.0],
                    bordered: true,
                },
                DocBlock::Heading { level: 2, text: "II. TỒN TẠI, HẠN CHẾ VÀ NGUYÊN NHÂN".into(), subtitle: None, align: Some(TextAlignSpec::Left) },
                body_para("[Nêu rõ tồn tại và nguyên nhân khách quan, chủ quan]."),
                DocBlock::Heading { level: 2, text: "III. PHƯƠNG HƯỚNG, NHIỆM VỤ VÀ KIẾN NGHỊ".into(), subtitle: None, align: Some(TextAlignSpec::Left) },
                body_para("[Đề xuất giải pháp và kiến nghị cụ thể]."),
                std_signature_block(profile, true),
            ],
        },

        // E5. Kế hoạch — Mẫu 1.4
        DocType::Plan => StructuredDocument {
            doc_type: DocType::Plan,
            font_family: Some("Times New Roman".into()),
            font_size_pt: Some(14.0),
            margins_mm: Some(nd30_margins()),
            header: None,
            footer: None,
            show_page_numbers: Some(true),
            basis_italic: Some(false),
            blocks: vec![
                std_national_header(profile, Some("KH"), None),
                DocBlock::Heading {
                    level: 1,
                    text: "KẾ HOẠCH".into(),
                    subtitle: Some(topic.to_string()),
                    align: Some(TextAlignSpec::Center),
                },
                DocBlock::Heading { level: 2, text: "I. MỤC ĐÍCH, YÊU CẦU".into(), subtitle: None, align: Some(TextAlignSpec::Left) },
                body_para("[Nêu rõ mục đích, yêu cầu cần đạt được]."),
                DocBlock::Heading { level: 2, text: "II. NỘI DUNG VÀ TIẾN ĐỘ THỰC HIỆN".into(), subtitle: None, align: Some(TextAlignSpec::Left) },
                DocBlock::Table {
                    headers: vec!["STT".into(), "Nhiệm vụ".into(), "Đơn vị chủ trì".into(), "Thời hạn".into()],
                    rows: vec![vec!["1".into(), "[Nhiệm vụ 1]".into(), "[Đơn vị]".into(), "[Thời hạn]".into()]],
                    col_widths_pct: vec![10.0, 45.0, 25.0, 20.0],
                    bordered: true,
                },
                DocBlock::Heading { level: 2, text: "III. TỔ CHỨC THỰC HIỆN".into(), subtitle: None, align: Some(TextAlignSpec::Left) },
                body_para("[Phân công trách nhiệm cụ thể cho các phòng, ban, đơn vị]."),
                std_signature_block(profile, true),
            ],
        },

        // E6. Biên bản — Mẫu 1.4 (nhiều khối ký đúng vai trò: Thư ký + Chủ tọa)
        DocType::Minutes => StructuredDocument {
            doc_type: DocType::Minutes,
            font_family: Some("Times New Roman".into()),
            font_size_pt: Some(14.0),
            margins_mm: Some(nd30_margins()),
            header: None,
            footer: None,
            show_page_numbers: Some(true),
            basis_italic: Some(false),
            blocks: vec![
                std_national_header(profile, Some("BB"), None),
                DocBlock::Heading {
                    level: 1,
                    text: "BIÊN BẢN".into(),
                    subtitle: Some(topic.to_string()),
                    align: Some(TextAlignSpec::Center),
                },
                DocBlock::FormField { label: "Thời gian:".into(), value: "Bắt đầu lúc [hh:mm], ngày [dd] tháng [mm] năm [yyyy]".into(), bold_label: true, indent_cm: None },
                DocBlock::FormField { label: "Địa điểm:".into(), value: "[Phòng họp / Trụ sở cơ quan]".into(), bold_label: true, indent_cm: None },
                DocBlock::FormField { label: "Thành phần tham dự:".into(), value: "[Chủ tọa, Thư ký và các thành viên tham dự]".into(), bold_label: true, indent_cm: None },
                DocBlock::Heading { level: 2, text: "I. DIỄN BIẾN CUỘC HỌP".into(), subtitle: None, align: Some(TextAlignSpec::Left) },
                body_para("[Ghi nhận trung thực ý kiến phát biểu, thảo luận]."),
                DocBlock::Heading { level: 2, text: "II. KẾT LUẬN".into(), subtitle: None, align: Some(TextAlignSpec::Left) },
                DocBlock::List {
                    ordered: true,
                    items: vec![ListItemSpec {
                        runs: vec![TextRunSpec::plain("[Kết luận số 1 và phân công thực hiện].")],
                        level: 0,
                    }],
                },
                body_para("Biên bản kết thúc vào lúc [hh:mm] cùng ngày, đã được thông qua trước cuộc họp và thống nhất ký tên./."),
                DocBlock::SignatureBlock {
                    signers: vec![
                        SignerSpec {
                            role: "THƯ KÝ".into(),
                            subtitle: None,
                            instruction: Some("(Ký, ghi rõ họ tên)".into()),
                            date_location: None,
                            name: Some("[Họ và tên Thư ký]".into()),
                            sign_space_pt: Some(50.0),
                        },
                        SignerSpec {
                            role: "CHỦ TỌA".into(),
                            subtitle: None,
                            instruction: Some("(Ký, ghi rõ họ tên)".into()),
                            date_location: None,
                            name: Some("[Họ và tên Chủ tọa]".into()),
                            sign_space_pt: Some(50.0),
                        },
                    ],
                    layout: SignatureLayout::Columns,
                    recipients_title: None,
                    recipients: Vec::new(),
                },
            ],
        },

        // E7. Nghị quyết cá biệt — Mẫu 1.1
        DocType::Resolution => StructuredDocument {
            doc_type: DocType::Resolution,
            font_family: Some("Times New Roman".into()),
            font_size_pt: Some(14.0),
            margins_mm: Some(nd30_margins()),
            header: None,
            footer: None,
            show_page_numbers: Some(true),
            basis_italic: Some(true),
            blocks: vec![
                std_national_header(profile, Some("NQ"), None),
                DocBlock::Heading {
                    level: 1,
                    text: "NGHỊ QUYẾT".into(),
                    subtitle: Some(topic.to_string()),
                    align: Some(TextAlignSpec::Center),
                },
                italic_basis_para("Căn cứ Luật Tổ chức chính quyền địa phương số 72/2025/QH15 ngày 16 tháng 6 năm 2025;"),
                italic_basis_para("Xét Tờ trình số .../TTr-... và ý kiến thảo luận tại kỳ họp."),
                DocBlock::Paragraph {
                    runs: vec![TextRunSpec { text: "QUYẾT NGHỊ:".into(), bold: true, italic: false, underline: false, font_size_pt: Some(14.0) }],
                    align: Some(TextAlignSpec::Center),
                    first_line_indent_cm: None,
                    left_indent_cm: None,
                    space_before_pt: Some(6.0),
                    space_after_pt: Some(6.0),
                    font_size_pt: Some(14.0),
                },
                article_para("Điều 1.", &format!("[Nội dung nghị quyết về {topic}].")),
                article_para("Điều 2.", "[Tổ chức thực hiện và giám sát]."),
                std_signature_block(profile, true),
            ],
        },

        // E8. Giấy giới thiệu — Mẫu 1.9
        DocType::IntroductionLetter => StructuredDocument {
            doc_type: DocType::IntroductionLetter,
            font_family: Some("Times New Roman".into()),
            font_size_pt: Some(14.0),
            margins_mm: Some(nd30_margins()),
            header: None,
            footer: None,
            show_page_numbers: Some(false),
            basis_italic: Some(false),
            blocks: vec![
                std_national_header(profile, Some("GGT"), None),
                DocBlock::Heading {
                    level: 1,
                    text: "GIẤY GIỚI THIỆU".into(),
                    subtitle: None,
                    align: Some(TextAlignSpec::Center),
                },
                DocBlock::FormField { label: "Kính gửi:".into(), value: "[Tên cơ quan, tổ chức đến liên hệ công tác]".into(), bold_label: bold_kinh_gui, indent_cm: Some(1.27) },
                DocBlock::FormField { label: "Trân trọng giới thiệu ông/bà:".into(), value: "[Họ và tên]".into(), bold_label: false, indent_cm: None },
                DocBlock::FormField { label: "Chức vụ:".into(), value: "[Chức vụ, đơn vị]".into(), bold_label: false, indent_cm: None },
                DocBlock::FormField { label: "Được cử đến:".into(), value: "[Cơ quan, tổ chức]".into(), bold_label: false, indent_cm: None },
                DocBlock::FormField { label: "Về việc:".into(), value: topic.to_string(), bold_label: false, indent_cm: None },
                body_para("Giấy giới thiệu này có giá trị đến hết ngày [dd/mm/yyyy]. Đề nghị Quý cơ quan tạo điều kiện để ông/bà hoàn thành nhiệm vụ./."),
                std_signature_block(profile, false),
            ],
        },

        // E9. Giấy ủy quyền
        DocType::PowerOfAttorney => StructuredDocument {
            doc_type: DocType::PowerOfAttorney,
            font_family: Some("Times New Roman".into()),
            font_size_pt: Some(14.0),
            margins_mm: Some(nd30_margins()),
            header: None,
            footer: None,
            show_page_numbers: Some(true),
            basis_italic: Some(false),
            blocks: vec![
                std_national_header(profile, Some("GUQ"), None),
                DocBlock::Heading {
                    level: 1,
                    text: "GIẤY ỦY QUYỀN".into(),
                    subtitle: Some(topic.to_string()),
                    align: Some(TextAlignSpec::Center),
                },
                DocBlock::FormField { label: "Bên ủy quyền:".into(), value: "[Họ tên, chức vụ, cơ quan]".into(), bold_label: true, indent_cm: None },
                DocBlock::FormField { label: "Bên được ủy quyền:".into(), value: "[Họ tên, chức vụ, đơn vị]".into(), bold_label: true, indent_cm: None },
                body_para(format!("Nội dung ủy quyền: {topic}.")),
                body_para("Thời hạn ủy quyền: Từ ngày [dd/mm/yyyy] đến ngày [dd/mm/yyyy]."),
                std_signature_block(profile, true),
            ],
        },

        // E10. Phụ lục — Mẫu 2.2
        DocType::Appendix => StructuredDocument {
            doc_type: DocType::Appendix,
            font_family: Some("Times New Roman".into()),
            font_size_pt: Some(14.0),
            margins_mm: Some(nd30_margins()),
            header: None,
            footer: None,
            show_page_numbers: Some(true),
            basis_italic: Some(false),
            blocks: vec![
                DocBlock::Heading {
                    level: 1,
                    text: "PHỤ LỤC".into(),
                    subtitle: Some(format!(
                        "{topic}\n(Kèm theo văn bản số .../{} ngày ... tháng ... năm ... của {})",
                        profile.org_abbrev, profile.issuing_org
                    )),
                    align: Some(TextAlignSpec::Center),
                },
                DocBlock::Table {
                    headers: vec!["STT".into(), "Nội dung".into(), "Ghi chú".into()],
                    rows: vec![vec!["1".into(), "[Mục 1]".into(), "[Ghi chú]".into()]],
                    col_widths_pct: vec![12.0, 58.0, 30.0],
                    bordered: true,
                },
            ],
        },

        // Fallback Administrative / Contract / General
        _ => StructuredDocument {
            doc_type,
            font_family: Some("Times New Roman".into()),
            font_size_pt: Some(14.0),
            margins_mm: Some(nd30_margins()),
            header: None,
            footer: None,
            show_page_numbers: None,
            basis_italic: None,
            blocks: vec![
                std_national_header(profile, None, None),
                DocBlock::Heading {
                    level: 1,
                    text: topic.to_uppercase(),
                    subtitle: None,
                    align: Some(TextAlignSpec::Center),
                },
                body_para("[Nội dung văn bản]."),
                std_signature_block(profile, doc_type.uses_vn_admin_margins()),
            ],
        },
    }
}
