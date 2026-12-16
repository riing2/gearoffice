// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Hosted inside ibis-doc-service pending Phase F/G gear-model transition.
//! GearOffice Structured Document Generation, Smart Formatting Engine,
//! Signature Block Engine, and Document Quality Gate.
//!
//! Decouples semantic document structure (produced by DeepSeek via JSON schema
//! or legacy fallback text) from native WordprocessingML (`ibis_doc_model::FlowDocument`)
//! building, layout-safe typography, and post-build verification.

use std::sync::Arc;

use ibis_doc_model::{
    AutoFit, Block, BorderStyle, Emu, EmuSize, FlowAlign, FlowBorder, FlowCell, FlowDocument,
    FlowParagraph, FlowRow, FlowRun, FlowRunKind, FlowStyles, FlowTable, LineHeight, PageSetup,
    ParaFormat, PreferredWidth, Rgb, RunFormat, SectionBreak, SectionSetup,
};
use ibis_doc_model::flow_command::SectionState;

const PT: i64 = 12_700;
const MM: i64 = 36_000;
const TWIP: i64 = 635;

fn pt(v: f32) -> i64 {
    (v * PT as f32).round() as i64
}

fn cm(v: f32) -> i64 {
    (v * 360_000.0).round() as i64
}

fn snap_twip(emu: i64) -> i64 {
    (emu / TWIP) * TWIP
}

// ---------------------------------------------------------------------------
// 1. Structured Document Schema (JSON-first, semantic objects)
// ---------------------------------------------------------------------------

/// High-level semantic document category used by the Smart Formatting Engine
/// to choose page margins and typographic defaults without forcing state-admin
/// formatting onto informal or personal documents.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DocType {
    PersonalApplication,
    LeaveCertificate,
    Administrative,
    OfficialDispatch,
    Decision,
    DecisionWithAttachment,
    Resolution,
    Notice,
    Invitation,
    IntroductionLetter,
    PowerOfAttorney,
    Appendix,
    Report,
    Plan,
    Proposal,
    Minutes,
    Contract,
    /// Vietnamese local-portal / journalistic news article (`GearAI News Skills 1.0`).
    /// Strictly separate from administrative documents: NEVER adds Quốc hiệu, Tiêu ngữ,
    /// Số văn bản, Nơi nhận, or UBND signature blocks.
    NewsArticle,
    #[default]
    General,
}

impl DocType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PersonalApplication => "personal_application",
            Self::LeaveCertificate => "leave_certificate",
            Self::Administrative => "administrative",
            Self::OfficialDispatch => "official_dispatch",
            Self::Decision => "decision",
            Self::DecisionWithAttachment => "decision_with_attachment",
            Self::Resolution => "resolution",
            Self::Notice => "notice",
            Self::Invitation => "invitation",
            Self::IntroductionLetter => "introduction_letter",
            Self::PowerOfAttorney => "power_of_attorney",
            Self::Appendix => "appendix",
            Self::Report => "report",
            Self::Plan => "plan",
            Self::Proposal => "proposal",
            Self::Minutes => "minutes",
            Self::Contract => "contract",
            Self::NewsArticle => "news_article",
            Self::General => "general",
        }
    }

    /// Whether Vietnamese Nghị định 30/2020/NĐ-CP A4 page margins (20/20/30/20 mm) apply.
    pub fn uses_vn_admin_margins(self) -> bool {
        matches!(
            self,
            Self::Administrative
                | Self::OfficialDispatch
                | Self::Decision
                | Self::DecisionWithAttachment
                | Self::LeaveCertificate
                | Self::Resolution
                | Self::Notice
                | Self::Invitation
                | Self::IntroductionLetter
                | Self::PowerOfAttorney
                | Self::Appendix
                | Self::Proposal
                | Self::Minutes
                | Self::Report
                | Self::Plan
        )
    }

    pub fn from_str_loose(s: &str) -> Self {
        let low = crate::legal::kb::fold_vietnamese(s);
        if low.contains("leave_certificate") || low.contains("giay nghi phep") || low.contains("gnp") {
            Self::LeaveCertificate
        } else if low.contains("don xin") || low.contains("don de nghi") || low.contains("personal") {
            Self::PersonalApplication
        } else if low.contains("cong van") || low.contains("dispatch") {
            Self::OfficialDispatch
        } else if low.contains("decision_with_attachment") || (low.contains("quyet dinh") && (low.contains("quy che") || low.contains("phu luc"))) {
            Self::DecisionWithAttachment
        } else if low.contains("quyet dinh") || low.contains("decision") {
            Self::Decision
        } else if low.contains("nghi quyet") || low.contains("resolution") {
            Self::Resolution
        } else if low.contains("thong bao") || low.contains("notice") {
            Self::Notice
        } else if low.contains("giay moi") || low.contains("invitation") {
            Self::Invitation
        } else if low.contains("giay gioi thieu") || low.contains("introduction") {
            Self::IntroductionLetter
        } else if low.contains("giay uy quyen") || low.contains("power_of_attorney") {
            Self::PowerOfAttorney
        } else if low.contains("phu luc") || low.contains("appendix") {
            Self::Appendix
        } else if low.contains("bao cao") || low.contains("report") {
            Self::Report
        } else if low.contains("ke hoach") || low.contains("plan") {
            Self::Plan
        } else if low.contains("to trinh") || low.contains("proposal") {
            Self::Proposal
        } else if low.contains("bien ban") || low.contains("minutes") {
            Self::Minutes
        } else if low.contains("hop dong") || low.contains("contract") {
            Self::Contract
        } else if low.contains("news_article") || low.contains("news_draft") || low.contains("ban tin") || low.contains("tin tuc") || low == "news" {
            Self::NewsArticle
        } else if low.contains("hanh chinh") || low.contains("admin") {
            Self::Administrative
        } else {
            Self::General
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlignSpec {
    Left,
    Center,
    Right,
    Justify,
}

impl From<TextAlignSpec> for FlowAlign {
    fn from(v: TextAlignSpec) -> Self {
        match v {
            TextAlignSpec::Left => FlowAlign::Left,
            TextAlignSpec::Center => FlowAlign::Center,
            TextAlignSpec::Right => FlowAlign::Right,
            TextAlignSpec::Justify => FlowAlign::Justify,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageMarginsMm {
    pub top: Option<f32>,
    pub bottom: Option<f32>,
    pub left: Option<f32>,
    pub right: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextRunSpec {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub font_size_pt: Option<f32>,
}

impl TextRunSpec {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            bold: false,
            italic: false,
            underline: false,
            font_size_pt: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SignerSpec {
    /// Signer role / title (e.g. `"NGƯỜI LÀM ĐƠN"`, `"GIÁM ĐỐC"`, `"ĐẠI DIỆN BÊN A"`).
    pub role: String,
    /// Optional subtitle under role (e.g. `"TM. BAN GIÁM ĐỐC"` or department).
    pub subtitle: Option<String>,
    /// Optional instruction line (e.g. `"(Ký và ghi rõ họ tên)"`).
    pub instruction: Option<String>,
    /// Optional date/location directly above role (for right-side personal application signature).
    pub date_location: Option<String>,
    /// Signer name or placeholder (e.g. `"[Họ và tên]"`). Never fabricated by engine.
    pub name: Option<String>,
    /// Extra blank vertical signing space in points (default 48pt ≈ 3.5 lines).
    pub sign_space_pt: Option<f32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SignatureLayout {
    #[default]
    Auto,
    Right,
    Left,
    Center,
    Columns,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ListItemSpec {
    pub runs: Vec<TextRunSpec>,
    pub level: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DocBlock {
    /// Vietnamese National Header (Quốc hiệu & Tiêu ngữ), optionally paired on the left
    /// with Issuing Organization & Document Number (for OfficialDispatch / Decision / Proposal).
    NationalHeader {
        parent_org: Option<String>,
        issuing_org: Option<String>,
        doc_number: Option<String>,
        /// Official Dispatch subject (`V/v ...`) placed in the LEFT header column directly below
        /// `doc_number` per Nghị định 30/2020/NĐ-CP Mẫu 1.5 — NEVER a full-width Heading!
        dispatch_subject: Option<String>,
        motto_top: String,
        motto_bottom: String,
        date_location: Option<String>,
    },
    DateLocation {
        text: String,
        align: Option<TextAlignSpec>,
    },
    Heading {
        level: u8,
        text: String,
        subtitle: Option<String>,
        align: Option<TextAlignSpec>,
    },
    Paragraph {
        runs: Vec<TextRunSpec>,
        align: Option<TextAlignSpec>,
        first_line_indent_cm: Option<f32>,
        left_indent_cm: Option<f32>,
        space_before_pt: Option<f32>,
        space_after_pt: Option<f32>,
        font_size_pt: Option<f32>,
    },
    /// Multi-recipient `Kính gửi:` block supporting 1 centered recipient or 2+ aligned bullet recipients
    /// (matching Nghị định 30/2020/NĐ-CP & Giao Thủy Tờ trình golden layout).
    Addressees {
        label: String,
        recipients: Vec<String>,
    },
    /// Key-value form line (`Họ và tên: [Họ và tên]`, `Kính gửi: ...`) — ALWAYS left-aligned!
    FormField {
        label: String,
        value: String,
        bold_label: bool,
        indent_cm: Option<f32>,
    },
    List {
        ordered: bool,
        items: Vec<ListItemSpec>,
    },
    Table {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
        col_widths_pct: Vec<f32>,
        bordered: bool,
    },
    /// Structured Signature Block Engine: supports 1 right/left/center signer,
    /// 2 signers, 3+ multi-column signers, and optional left-side `Nơi nhận:` block.
    SignatureBlock {
        signers: Vec<SignerSpec>,
        layout: SignatureLayout,
        recipients_title: Option<String>,
        recipients: Vec<String>,
    },
    /// Standalone Appendix section starting on a real OOXML `SectionBreak::NextPage`,
    /// automatically selecting Portrait or Landscape based on table width, auto-linking
    /// the parent document number/date/org, and restarting top-centered page numbering
    /// (hidden on page 1 of the appendix, shown from page 2 onward).
    AppendixSection {
        label: String,
        title: String,
        ref_line: Option<String>,
        landscape: Option<bool>,
        blocks: Vec<DocBlock>,
    },
    HorizontalRule,
    PageBreak,
}

fn default_quoc_hieu() -> String {
    "CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM".to_string()
}

fn default_tieu_ngu() -> String {
    "Độc lập - Tự do - Hạnh phúc".to_string()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StructuredDocument {
    pub doc_type: DocType,
    pub font_family: Option<String>,
    pub font_size_pt: Option<f32>,
    pub margins_mm: Option<PageMarginsMm>,
    pub header: Option<String>,
    pub footer: Option<String>,
    /// Whether top-centered page numbers (hidden on page 1 via `w:titlePg`) are emitted.
    /// `None` defaults to `true` for Vietnamese administrative documents (except PersonalApplication / LeaveCertificate).
    pub show_page_numbers: Option<bool>,
    /// Whether `Căn cứ ...;` paragraphs render italic (`true`, NĐ30 Quyết định/Nghị quyết)
    /// or upright (`false`, Tờ trình Giao Thủy profile). `None` chooses by `doc_type`.
    pub basis_italic: Option<bool>,
    pub blocks: Vec<DocBlock>,
}

// ---------------------------------------------------------------------------
// 2. Known Internal Control Markers (never allowed to leak into document text)
// ---------------------------------------------------------------------------

/// Exhaustive list of legacy internal control tags that GearOffice's prompt used previously
/// or LLMs commonly invent in paired form. Legitimate Vietnamese/English user placeholders
/// like `[Họ và tên]`, `[Địa danh]`, `[Tên công ty]` are intentionally NOT in this list.
const CONTROL_TAGS: &[&str] = &[
    "[split_sign]",
    "[/split_sign]",
    "[2col]",
    "[/2col]",
    "[center]",
    "[/center]",
    "[right]",
    "[/right]",
    "[left]",
    "[/left]",
    "[justify]",
    "[/justify]",
    "[tab]",
    "[/tab]",
    "[bold]",
    "[/bold]",
    "[italic]",
    "[/italic]",
    "[underline]",
    "[/underline]",
    "[sig]",
    "[/sig]",
    "[sign]",
    "[/sign]",
    "[signature]",
    "[/signature]",
    "[header]",
    "[/header]",
    "[footer]",
    "[/footer]",
    "[title]",
    "[/title]",
    "[h1]",
    "[/h1]",
    "[h2]",
    "[/h2]",
    "[h3]",
    "[/h3]",
    "[table]",
    "[/table]",
    "[pagebreak]",
    "[page_break]",
    "[br]",
];

fn strip_ci_tag(input: &mut String, tag: &str) -> usize {
    let mut count = 0;
    let tag_lower = tag.to_ascii_lowercase();
    loop {
        let lower = input.to_ascii_lowercase();
        let Some(pos) = lower.find(&tag_lower) else { break };
        input.replace_range(pos..pos + tag.len(), "");
        count += 1;
    }
    count
}

/// Detects whether a text string contains any leaked internal formatting control marker
/// or fake column pipe (`||` / `|||`). Never flags user placeholders like `[Họ và tên]`.
pub fn find_leaked_control_markers(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let lower = text.to_ascii_lowercase();
    for &tag in CONTROL_TAGS {
        if lower.contains(tag) {
            found.push(tag.to_string());
        }
    }
    if text.contains("|||") {
        found.push("|||".to_string());
    } else if text.contains("||") {
        found.push("||".to_string());
    }
    found
}

/// Strips any leaked internal control tags from a text string while preserving all real content
/// and legitimate placeholders such as `[Họ và tên]`.
pub fn strip_all_control_markers(input: &str) -> String {
    let mut out = input.to_string();
    for &tag in CONTROL_TAGS {
        strip_ci_tag(&mut out, tag);
    }
    if out.contains("|||") {
        out = out.replace("|||", " ");
    }
    if out.contains("||") {
        out = out.replace("||", " ");
    }
    collapse_excess_spaces(&out).trim().to_string()
}

fn collapse_excess_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space_run = 0usize;
    for ch in s.chars() {
        if ch == ' ' {
            space_run += 1;
            if space_run <= 1 {
                out.push(' ');
            }
        } else {
            space_run = 0;
            out.push(ch);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// 3. Inline Markdown Parser (**bold**, *italic*, ***bold+italic***)
// ---------------------------------------------------------------------------

pub fn parse_inline_markdown(raw: &str) -> Vec<TextRunSpec> {
    let mut runs: Vec<TextRunSpec> = Vec::new();
    let mut buf = String::new();
    let mut rest = raw;

    let flush = |buf: &mut String, runs: &mut Vec<TextRunSpec>| {
        if !buf.is_empty() {
            runs.push(TextRunSpec::plain(std::mem::take(buf)));
        }
    };

    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("***")
            && let Some(end) = after.find("***")
            && end > 0
        {
            flush(&mut buf, &mut runs);
            runs.push(TextRunSpec {
                text: after[..end].to_string(),
                bold: true,
                italic: true,
                underline: false,
                font_size_pt: None,
            });
            rest = &after[end + 3..];
            continue;
        }
        if let Some(after) = rest.strip_prefix("**")
            && let Some(end) = after.find("**")
            && end > 0
        {
            flush(&mut buf, &mut runs);
            runs.push(TextRunSpec {
                text: after[..end].to_string(),
                bold: true,
                italic: false,
                underline: false,
                font_size_pt: None,
            });
            rest = &after[end + 2..];
            continue;
        }
        if let Some(after) = rest.strip_prefix('*')
            && !after.starts_with('*')
            && !after.starts_with(' ')
            && let Some(end) = after.find('*')
            && end > 0
        {
            flush(&mut buf, &mut runs);
            runs.push(TextRunSpec {
                text: after[..end].to_string(),
                bold: false,
                italic: true,
                underline: false,
                font_size_pt: None,
            });
            rest = &after[end + 1..];
            continue;
        }
        let mut chars = rest.chars();
        if let Some(ch) = chars.next() {
            buf.push(ch);
            rest = chars.as_str();
        } else {
            break;
        }
    }
    flush(&mut buf, &mut runs);
    runs
}

fn runs_plain_text(runs: &[TextRunSpec]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

// ---------------------------------------------------------------------------
// 4. Unified Parser: Structured JSON First + Zero-Leak Legacy Fallback
// ---------------------------------------------------------------------------

/// Parses either a Structured Document JSON payload OR legacy text/Markdown/marker content
/// into a clean, normalized, deduplicated [`StructuredDocument`] with ZERO leaked control markers.
pub fn parse_document_spec(raw: &str) -> StructuredDocument {
    let trimmed = raw.trim();
    if let Some(mut doc) = try_parse_structured_json(trimmed) {
        normalize_and_deduplicate(&mut doc);
        return doc;
    }
    let mut doc = parse_legacy_text_to_structured(trimmed);
    normalize_and_deduplicate(&mut doc);
    doc
}

/// Parses and validates a `NewsDraft` JSON payload (`GearAI_News_Skills_1.0` schema) if present.
pub fn parse_and_validate_news_draft(
    raw: &str,
) -> Option<(gear_ai_writer::NewsDraft, gear_ai_writer::NewsValidationReport)> {
    let trimmed = raw.trim();
    let candidate = if trimmed.starts_with('{') {
        trimmed
    } else if let Some(inner) = strip_single_json_fence(trimmed) {
        inner
    } else {
        return None;
    };
    let val: serde_json::Value = serde_json::from_str(candidate).ok()?;
    let obj = val.as_object()?;
    if !(obj.contains_key("title") && obj.contains_key("lead") && obj.contains_key("body")) {
        return None;
    }
    let draft: gear_ai_writer::NewsDraft = serde_json::from_value(val).ok()?;
    let report = gear_ai_writer::validate_news_draft(&draft);
    Some((draft, report))
}

/// Deterministically converts a validated [`gear_ai_writer::NewsDraft`] into a publication-ready
/// [`StructuredDocument`] (`DocType::NewsArticle`) with ZERO manual formatting needed and ZERO
/// leaked `fact_ids` / `role` / `readiness` / `source_refs` metadata.
pub fn news_draft_to_structured_document(draft: &gear_ai_writer::NewsDraft) -> StructuredDocument {
    let mut blocks: Vec<DocBlock> = Vec::with_capacity(draft.body.len() + draft.captions.len() + 3);

    let title_clean = strip_all_control_markers(draft.title.trim());
    if !title_clean.is_empty() {
        blocks.push(DocBlock::Heading {
            level: 1,
            text: title_clean,
            subtitle: None,
            align: Some(TextAlignSpec::Left),
        });
    }

    let lead_clean = strip_all_control_markers(draft.lead.trim());
    if !lead_clean.is_empty() {
        blocks.push(DocBlock::Paragraph {
            runs: vec![TextRunSpec {
                text: lead_clean,
                bold: true,
                italic: false,
                underline: false,
                font_size_pt: Some(14.0),
            }],
            align: Some(TextAlignSpec::Justify),
            first_line_indent_cm: Some(0.0),
            left_indent_cm: None,
            space_before_pt: Some(0.0),
            space_after_pt: Some(10.0),
            font_size_pt: Some(14.0),
        });
    }

    for item in &draft.body {
        let txt = strip_all_control_markers(item.text.trim());
        if txt.is_empty() {
            continue;
        }
        // Support multi-line bullet instructions cleanly (e.g. `news.public_information`).
        let lines: Vec<&str> = txt.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        if lines.len() > 1 && lines.iter().all(|l| l.starts_with("- ") || l.starts_with("• ")) {
            blocks.push(DocBlock::List {
                ordered: false,
                items: lines
                    .into_iter()
                    .map(|l| ListItemSpec {
                        runs: vec![TextRunSpec::plain(
                            l.trim_start_matches(['-', '•', ' ']).to_string(),
                        )],
                        level: 0,
                    })
                    .collect(),
            });
        } else {
            blocks.push(DocBlock::Paragraph {
                runs: parse_inline_markdown(&txt),
                align: Some(TextAlignSpec::Justify),
                first_line_indent_cm: Some(1.27),
                left_indent_cm: None,
                space_before_pt: Some(0.0),
                space_after_pt: Some(6.0),
                font_size_pt: Some(14.0),
            });
        }
    }

    for cap in &draft.captions {
        let cap_txt = strip_all_control_markers(cap.text.trim());
        if !cap_txt.is_empty() {
            blocks.push(DocBlock::Paragraph {
                runs: vec![TextRunSpec {
                    text: cap_txt,
                    bold: false,
                    italic: true,
                    underline: false,
                    font_size_pt: Some(13.0),
                }],
                align: Some(TextAlignSpec::Center),
                first_line_indent_cm: Some(0.0),
                left_indent_cm: None,
                space_before_pt: Some(4.0),
                space_after_pt: Some(8.0),
                font_size_pt: Some(13.0),
            });
        }
    }

    if let Some(byline) = draft.byline.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        blocks.push(DocBlock::Paragraph {
            runs: vec![TextRunSpec {
                text: strip_all_control_markers(byline),
                bold: true,
                italic: false,
                underline: false,
                font_size_pt: Some(14.0),
            }],
            align: Some(TextAlignSpec::Right),
            first_line_indent_cm: Some(0.0),
            left_indent_cm: None,
            space_before_pt: Some(8.0),
            space_after_pt: Some(4.0),
            font_size_pt: Some(14.0),
        });
    }

    StructuredDocument {
        doc_type: DocType::NewsArticle,
        font_family: Some("Times New Roman".into()),
        font_size_pt: Some(14.0),
        margins_mm: Some(PageMarginsMm {
            top: Some(20.0),
            bottom: Some(20.0),
            left: Some(25.0),
            right: Some(20.0),
        }),
        header: None,
        footer: None,
        show_page_numbers: Some(false),
        basis_italic: Some(false),
        blocks,
    }
}

fn try_parse_structured_json(trimmed: &str) -> Option<StructuredDocument> {
    let candidate = if trimmed.starts_with('{') {
        trimmed
    } else if let Some(inner) = strip_single_json_fence(trimmed) {
        inner
    } else {
        return None;
    };
    let val: serde_json::Value = serde_json::from_str(candidate).ok()?;
    let obj = val.as_object()?;
    // Native NewsDraft JSON (`GearAI News Skills 1.0`) support!
    if obj.contains_key("title") && obj.contains_key("lead") && obj.contains_key("body") {
        if let Ok(draft) = serde_json::from_value::<gear_ai_writer::NewsDraft>(val.clone()) {
            return Some(news_draft_to_structured_document(&draft));
        }
    }
    if !obj.contains_key("blocks") {
        return None;
    }
    parse_tolerant_json_document(obj)
}

fn strip_single_json_fence(s: &str) -> Option<&str> {
    for prefix in ["```gearoffice-document", "```json", "```"] {
        if let Some(rest) = s.strip_prefix(prefix)
            && let Some(nl) = rest.find('\n')
        {
            let body = &rest[nl + 1..];
            if let Some(end) = body.rfind("```") {
                let inner = body[..end].trim();
                if inner.starts_with('{') {
                    return Some(inner);
                }
            }
        }
    }
    None
}

fn json_opt_f32(v: &serde_json::Map<String, serde_json::Value>, key: &str) -> Option<f32> {
    v.get(key).and_then(|x| x.as_f64()).map(|x| x as f32)
}

fn json_opt_clean_str(v: &serde_json::Map<String, serde_json::Value>, key: &str) -> Option<String> {
    v.get(key)
        .and_then(|x| x.as_str())
        .map(strip_all_control_markers)
        .filter(|s| !s.is_empty())
}

fn parse_text_run_value(v: &serde_json::Value) -> Option<TextRunSpec> {
    if let Some(s) = v.as_str() {
        let clean = strip_all_control_markers(s);
        return (!clean.is_empty()).then(|| TextRunSpec::plain(clean));
    }
    let obj = v.as_object()?;
    let text = strip_all_control_markers(obj.get("text").and_then(|x| x.as_str()).unwrap_or(""));
    if text.is_empty() {
        return None;
    }
    Some(TextRunSpec {
        text,
        bold: obj.get("bold").and_then(|x| x.as_bool()).unwrap_or(false),
        italic: obj.get("italic").and_then(|x| x.as_bool()).unwrap_or(false),
        underline: obj.get("underline").and_then(|x| x.as_bool()).unwrap_or(false),
        font_size_pt: json_opt_f32(obj, "font_size_pt"),
    })
}

fn parse_signer_value(v: &serde_json::Value) -> Option<SignerSpec> {
    let obj = v.as_object()?;
    let role = strip_all_control_markers(obj.get("role").and_then(|x| x.as_str()).unwrap_or(""));
    let subtitle = json_opt_clean_str(obj, "subtitle");
    let instruction = json_opt_clean_str(obj, "instruction");
    let date_location = json_opt_clean_str(obj, "date_location");
    let name = json_opt_clean_str(obj, "name");
    let sign_space_pt = json_opt_f32(obj, "sign_space_pt");
    if role.is_empty() && name.is_none() && instruction.is_none() {
        return None;
    }
    Some(SignerSpec {
        role,
        subtitle,
        instruction,
        date_location,
        name,
        sign_space_pt,
    })
}

fn parse_tolerant_json_document(
    obj: &serde_json::Map<String, serde_json::Value>,
) -> Option<StructuredDocument> {
    let doc_type = obj
        .get("doc_type")
        .and_then(|v| v.as_str())
        .map(DocType::from_str_loose)
        .unwrap_or(DocType::General);
    let font_family = obj.get("font_family").and_then(|v| v.as_str()).map(str::to_string);
    let font_size_pt = json_opt_f32(obj, "font_size_pt");
    let header = obj.get("header").and_then(|v| v.as_str()).map(str::to_string);
    let footer = obj.get("footer").and_then(|v| v.as_str()).map(str::to_string);
    let show_page_numbers = obj.get("show_page_numbers").and_then(|v| v.as_bool());
    let basis_italic = obj.get("basis_italic").and_then(|v| v.as_bool());
    let margins_mm = obj.get("margins_mm").and_then(|v| v.as_object()).map(|m| PageMarginsMm {
        top: json_opt_f32(m, "top"),
        bottom: json_opt_f32(m, "bottom"),
        left: json_opt_f32(m, "left"),
        right: json_opt_f32(m, "right"),
    });

    let arr = obj.get("blocks")?.as_array()?;
    let blocks = parse_json_blocks_array(arr);
    if blocks.is_empty() {
        return None;
    }
    Some(StructuredDocument {
        doc_type,
        font_family,
        font_size_pt,
        margins_mm,
        header,
        footer,
        show_page_numbers,
        basis_italic,
        blocks,
    })
}

fn parse_json_blocks_array(arr: &[serde_json::Value]) -> Vec<DocBlock> {
    let mut blocks = Vec::new();
    for item in arr {
        let Some(bobj) = item.as_object() else { continue };
        let kind = bobj
            .get("type")
            .and_then(|v| v.as_str())
            .unwrap_or("paragraph")
            .to_ascii_lowercase();
        let align = bobj
            .get("align")
            .and_then(|v| v.as_str())
            .and_then(|a| match a.to_ascii_lowercase().as_str() {
                "left" => Some(TextAlignSpec::Left),
                "center" => Some(TextAlignSpec::Center),
                "right" => Some(TextAlignSpec::Right),
                "justify" => Some(TextAlignSpec::Justify),
                _ => None,
            });
        match kind.as_str() {
            "national_header" => {
                let dispatch_subject = json_opt_clean_str(bobj, "dispatch_subject")
                    .or_else(|| json_opt_clean_str(bobj, "subject"))
                    .or_else(|| json_opt_clean_str(bobj, "trich_yeu"));
                blocks.push(DocBlock::NationalHeader {
                    parent_org: json_opt_clean_str(bobj, "parent_org"),
                    issuing_org: json_opt_clean_str(bobj, "issuing_org"),
                    doc_number: json_opt_clean_str(bobj, "doc_number"),
                    dispatch_subject,
                    motto_top: json_opt_clean_str(bobj, "motto_top").unwrap_or_else(default_quoc_hieu),
                    motto_bottom: json_opt_clean_str(bobj, "motto_bottom").unwrap_or_else(default_tieu_ngu),
                    date_location: json_opt_clean_str(bobj, "date_location"),
                });
            }
            "date_location" | "date" => {
                if let Some(text) = json_opt_clean_str(bobj, "text") {
                    blocks.push(DocBlock::DateLocation { text, align });
                }
            }
            "heading" => {
                let text = strip_all_control_markers(
                    bobj.get("text").and_then(|v| v.as_str()).unwrap_or(""),
                );
                if !text.is_empty() {
                    blocks.push(DocBlock::Heading {
                        level: bobj.get("level").and_then(|v| v.as_u64()).unwrap_or(1) as u8,
                        text,
                        subtitle: json_opt_clean_str(bobj, "subtitle"),
                        align,
                    });
                }
            }
            "paragraph" => {
                let text = bobj.get("text").and_then(|v| v.as_str()).unwrap_or("");
                let runs: Vec<TextRunSpec> = if let Some(rarr) = bobj.get("runs").and_then(|v| v.as_array()) {
                    rarr.iter().filter_map(parse_text_run_value).collect()
                } else {
                    parse_inline_markdown(&strip_all_control_markers(text))
                };
                if !runs.is_empty() {
                    blocks.push(DocBlock::Paragraph {
                        runs,
                        align,
                        first_line_indent_cm: json_opt_f32(bobj, "first_line_indent_cm"),
                        left_indent_cm: json_opt_f32(bobj, "left_indent_cm"),
                        space_before_pt: json_opt_f32(bobj, "space_before_pt"),
                        space_after_pt: json_opt_f32(bobj, "space_after_pt"),
                        font_size_pt: json_opt_f32(bobj, "font_size_pt"),
                    });
                }
            }
            "form_field" | "field" => {
                let label = strip_all_control_markers(
                    bobj.get("label").and_then(|v| v.as_str()).unwrap_or(""),
                );
                let value = strip_all_control_markers(
                    bobj.get("value").and_then(|v| v.as_str()).unwrap_or(""),
                );
                if !label.is_empty() || !value.is_empty() {
                    blocks.push(DocBlock::FormField {
                        label: label.trim_end_matches(':').trim().to_string(),
                        value,
                        bold_label: bobj.get("bold_label").and_then(|v| v.as_bool()).unwrap_or(true),
                        indent_cm: json_opt_f32(bobj, "indent_cm"),
                    });
                }
            }
            "list" => {
                let ordered = bobj.get("ordered").and_then(|v| v.as_bool()).unwrap_or(false);
                let mut items = Vec::new();
                if let Some(iarr) = bobj.get("items").and_then(|v| v.as_array()) {
                    for it in iarr {
                        if let Some(s) = it.as_str() {
                            items.push(ListItemSpec {
                                runs: parse_inline_markdown(&strip_all_control_markers(s)),
                                level: 0,
                            });
                        } else if let Some(iobj) = it.as_object() {
                            let level = iobj.get("level").and_then(|v| v.as_u64()).unwrap_or(0) as u8;
                            let runs = if let Some(rarr) = iobj.get("runs").and_then(|v| v.as_array()) {
                                rarr.iter().filter_map(parse_text_run_value).collect()
                            } else if let Some(txt) = iobj.get("text").and_then(|v| v.as_str()) {
                                parse_inline_markdown(&strip_all_control_markers(txt))
                            } else {
                                Vec::new()
                            };
                            if !runs.is_empty() {
                                items.push(ListItemSpec { runs, level });
                            }
                        }
                    }
                }
                if !items.is_empty() {
                    blocks.push(DocBlock::List { ordered, items });
                }
            }
            "table" => {
                let headers: Vec<String> = bobj
                    .get("headers")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(strip_all_control_markers))
                            .collect()
                    })
                    .unwrap_or_default();
                let rows: Vec<Vec<String>> = bobj
                    .get("rows")
                    .and_then(|v| v.as_array())
                    .map(|ra| {
                        ra.iter()
                            .filter_map(|r| {
                                r.as_array().map(|ca| {
                                    ca.iter()
                                        .map(|c| {
                                            c.as_str()
                                                .map(strip_all_control_markers)
                                                .unwrap_or_else(|| c.to_string())
                                        })
                                        .collect()
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let col_widths_pct: Vec<f32> = bobj
                    .get("col_widths_pct")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_f64().map(|f| f as f32)).collect())
                    .unwrap_or_default();
                let bordered = bobj.get("bordered").and_then(|v| v.as_bool()).unwrap_or(true);
                if !headers.is_empty() || !rows.is_empty() {
                    blocks.push(DocBlock::Table {
                        headers,
                        rows,
                        col_widths_pct,
                        bordered,
                    });
                }
            }
            "signature" | "signature_block" => {
                let signers: Vec<SignerSpec> = bobj
                    .get("signers")
                    .and_then(|v| v.as_array())
                    .map(|arr| arr.iter().filter_map(parse_signer_value).collect())
                    .unwrap_or_default();
                let layout = match bobj
                    .get("layout")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_ascii_lowercase())
                    .as_deref()
                {
                    Some("right") => SignatureLayout::Right,
                    Some("left") => SignatureLayout::Left,
                    Some("center") => SignatureLayout::Center,
                    Some("columns") => SignatureLayout::Columns,
                    _ => SignatureLayout::Auto,
                };
                if !signers.is_empty() {
                    blocks.push(DocBlock::SignatureBlock {
                        signers,
                        layout,
                        recipients_title: json_opt_clean_str(bobj, "recipients_title"),
                        recipients: bobj
                            .get("recipients")
                            .and_then(|v| v.as_array())
                            .map(|a| {
                                a.iter()
                                    .filter_map(|v| v.as_str().map(strip_all_control_markers))
                                    .filter(|s| !s.is_empty())
                                    .collect()
                            })
                            .unwrap_or_default(),
                    });
                }
            }
            "addressees" | "kinh_gui" => {
                let label = json_opt_clean_str(bobj, "label")
                    .unwrap_or_else(|| "Kính gửi:".to_string());
                let recipients: Vec<String> = bobj
                    .get("recipients")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(strip_all_control_markers))
                            .filter(|s| !s.is_empty())
                            .collect()
                    })
                    .unwrap_or_default();
                if !recipients.is_empty() {
                    blocks.push(DocBlock::Addressees { label, recipients });
                }
            }
            "legal_basis" | "can_cu" => {
                let items: Vec<String> = bobj
                    .get("items")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(strip_all_control_markers))
                            .filter(|s| !s.is_empty())
                            .collect()
                    })
                    .unwrap_or_default();
                for it in items {
                    blocks.push(DocBlock::Paragraph {
                        runs: vec![TextRunSpec::plain(it)],
                        align: Some(TextAlignSpec::Justify),
                        first_line_indent_cm: Some(1.27),
                        left_indent_cm: None,
                        space_before_pt: None,
                        space_after_pt: Some(4.0),
                        font_size_pt: None,
                    });
                }
            }
            "appendix_section" | "appendix" => {
                let label = json_opt_clean_str(bobj, "label")
                    .unwrap_or_else(|| "Phụ lục".to_string());
                let title = json_opt_clean_str(bobj, "title").unwrap_or_default();
                let ref_line = json_opt_clean_str(bobj, "ref_line");
                let landscape = bobj.get("landscape").and_then(|v| v.as_bool());
                let inner_blocks = bobj
                    .get("blocks")
                    .and_then(|v| v.as_array())
                    .map(|a| parse_json_blocks_array(a))
                    .unwrap_or_default();
                if !title.is_empty() || !inner_blocks.is_empty() {
                    blocks.push(DocBlock::AppendixSection {
                        label,
                        title,
                        ref_line,
                        landscape,
                        blocks: inner_blocks,
                    });
                }
            }
            "horizontal_rule" | "hr" | "divider" => {
                blocks.push(DocBlock::HorizontalRule);
            }
            "page_break" | "pagebreak" => {
                blocks.push(DocBlock::PageBreak);
            }
            _ => {}
        }
    }
    blocks
}

/// Converts legacy Markdown / bracket-tagged AI output into a clean [`StructuredDocument`],
/// properly grouping multi-line `[SPLIT_SIGN]...[/SPLIT_SIGN]`, `[2col]...|||...[/2col]`,
/// Markdown tables, bullet/numbered lists, form fields, and signatures with ZERO leaked markers.
fn parse_legacy_text_to_structured(raw_text: &str) -> StructuredDocument {
    let mut blocks: Vec<DocBlock> = Vec::new();
    let mut rest = raw_text.trim();

    // Pre-pass: extract `[2col]...[/2col]` and multi-line `[SPLIT_SIGN]...[/SPLIT_SIGN]` blocks cleanly.
    while !rest.is_empty() {
        let next_2col = find_ci(rest, "[2col]");
        let next_split_pair = find_paired_split_sign(rest);

        match (next_2col, next_split_pair) {
            (Some(pos2), s_opt) if s_opt.is_none_or(|(ps, _)| pos2 <= ps) => {
                let before = rest[..pos2].trim();
                if !before.is_empty() {
                    parse_legacy_lines_into_blocks(before, &mut blocks);
                }
                let after_open = &rest[pos2 + "[2col]".len()..];
                if let Some(end) = find_ci(after_open, "[/2col]") {
                    let inner = &after_open[..end];
                    blocks.push(parse_two_col_legacy_block(inner));
                    rest = after_open[end + "[/2col]".len()..].trim();
                } else {
                    // Unclosed [2col]: still parse cleanly without leaking the tag!
                    blocks.push(parse_two_col_legacy_block(after_open));
                    break;
                }
            }
            (_, Some((pos_s, end_s))) => {
                let before = rest[..pos_s].trim();
                if !before.is_empty() {
                    parse_legacy_lines_into_blocks(before, &mut blocks);
                }
                let inner = &rest[pos_s + "[split_sign]".len()..end_s];
                if let Some(sig_blk) = parse_split_sign_block(inner) {
                    blocks.push(sig_blk);
                }
                rest = rest[end_s + "[/split_sign]".len()..].trim();
            }
            _ => {
                parse_legacy_lines_into_blocks(rest, &mut blocks);
                break;
            }
        }
    }

    let doc_type = infer_doc_type(&blocks);
    StructuredDocument {
        doc_type,
        font_family: Some("Times New Roman".to_string()),
        font_size_pt: Some(if doc_type.uses_vn_admin_margins() { 14.0 } else { 13.5 }),
        margins_mm: None,
        header: None,
        footer: None,
        show_page_numbers: None,
        basis_italic: None,
        blocks,
    }
}

fn find_ci(haystack: &str, needle_lower: &str) -> Option<usize> {
    haystack.to_ascii_lowercase().find(needle_lower)
}

/// Finds a paired `[split_sign] ... [/split_sign]` block (case-insensitive).
fn find_paired_split_sign(s: &str) -> Option<(usize, usize)> {
    let low = s.to_ascii_lowercase();
    let start = low.find("[split_sign]")?;
    let after = start + "[split_sign]".len();
    let end_rel = low[after..].find("[/split_sign]")?;
    Some((start, after + end_rel))
}

fn parse_two_col_legacy_block(inner: &str) -> DocBlock {
    let (left_raw, right_raw) = inner
        .split_once("|||")
        .or_else(|| inner.split_once("||"))
        .unwrap_or((inner, ""));
    let left_clean: Vec<String> = left_raw
        .lines()
        .map(strip_all_control_markers)
        .filter(|s| !s.is_empty())
        .collect();
    let right_clean: Vec<String> = right_raw
        .lines()
        .map(strip_all_control_markers)
        .filter(|s| !s.is_empty())
        .collect();

    let right_joined_upper = right_clean.join(" ").to_uppercase();
    let left_joined_lower = left_clean.join(" ").to_lowercase();

    if right_joined_upper.contains("CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM") {
        let mut parent_org = None;
        let mut issuing_org = None;
        let mut doc_number = None;
        for (i, line) in left_clean.iter().enumerate() {
            let low = line.to_lowercase();
            if low.starts_with("số:") || low.starts_with("số ") {
                doc_number = Some(line.clone());
            } else if i == 0 && left_clean.len() >= 3 {
                parent_org = Some(line.clone());
            } else if issuing_org.is_none() {
                issuing_org = Some(line.clone());
            } else if doc_number.is_none() {
                doc_number = Some(line.clone());
            }
        }
        let dispatch_subject = left_clean
            .iter()
            .find(|l| {
                let ll = l.trim().to_lowercase();
                ll.starts_with("v/v") || ll.starts_with("về việc")
            })
            .cloned();
        let date_location = right_clean
            .iter()
            .find(|l| is_date_location_line(l))
            .cloned();
        return DocBlock::NationalHeader {
            parent_org,
            issuing_org,
            doc_number,
            dispatch_subject,
            motto_top: default_quoc_hieu(),
            motto_bottom: default_tieu_ngu(),
            date_location,
        };
    }

    if left_joined_lower.contains("nơi nhận") {
        let title = left_clean
            .first()
            .cloned()
            .unwrap_or_else(|| "Nơi nhận:".to_string());
        let recipients = left_clean.into_iter().skip(1).collect();
        let signer = parse_signer_lines(&right_clean);
        return DocBlock::SignatureBlock {
            signers: vec![signer],
            layout: SignatureLayout::Columns,
            recipients_title: Some(title),
            recipients,
        };
    }

    // Default: 2-column signature block (e.g. Bên A ||| Bên B or Người lập ||| Người duyệt).
    let left_signer = parse_signer_lines(&left_clean);
    let right_signer = parse_signer_lines(&right_clean);
    DocBlock::SignatureBlock {
        signers: vec![left_signer, right_signer],
        layout: SignatureLayout::Columns,
        recipients_title: None,
        recipients: Vec::new(),
    }
}

/// Parses a `[SPLIT_SIGN]...[/SPLIT_SIGN]` block (single-line or multi-line with `|`, `||`, or `|||`)
/// into a single unified [`DocBlock::SignatureBlock`].
fn parse_split_sign_block(inner: &str) -> Option<DocBlock> {
    let mut left_lines = Vec::new();
    let mut right_lines = Vec::new();

    if inner.contains("|||") || inner.contains("||") {
        let (l, r) = inner
            .split_once("|||")
            .or_else(|| inner.split_once("||"))
            .unwrap_or((inner, ""));
        for line in l.lines() {
            let clean = strip_all_control_markers(line);
            if !clean.is_empty() {
                left_lines.push(clean);
            }
        }
        for line in r.lines() {
            let clean = strip_all_control_markers(line);
            if !clean.is_empty() {
                right_lines.push(clean);
            }
        }
    } else {
        for raw_line in inner.lines() {
            let clean_line = strip_all_control_markers(raw_line);
            if clean_line.is_empty() {
                continue;
            }
            if let Some((l, r)) = clean_line.split_once('|') {
                let lt = l.trim().to_string();
                let rt = r.trim().to_string();
                if !lt.is_empty() {
                    left_lines.push(lt);
                }
                if !rt.is_empty() {
                    right_lines.push(rt);
                }
            } else {
                // Single-column line inside [SPLIT_SIGN] (e.g. a single right-side signer!)
                right_lines.push(clean_line);
            }
        }
    }

    if left_lines.is_empty() && right_lines.is_empty() {
        return None;
    }
    if left_lines.is_empty() {
        return Some(DocBlock::SignatureBlock {
            signers: vec![parse_signer_lines(&right_lines)],
            layout: SignatureLayout::Right,
            recipients_title: None,
            recipients: Vec::new(),
        });
    }
    if right_lines.is_empty() {
        return Some(DocBlock::SignatureBlock {
            signers: vec![parse_signer_lines(&left_lines)],
            layout: SignatureLayout::Right,
            recipients_title: None,
            recipients: Vec::new(),
        });
    }
    Some(DocBlock::SignatureBlock {
        signers: vec![
            parse_signer_lines(&left_lines),
            parse_signer_lines(&right_lines),
        ],
        layout: SignatureLayout::Columns,
        recipients_title: None,
        recipients: Vec::new(),
    })
}

fn parse_signer_lines(lines: &[String]) -> SignerSpec {
    let mut date_location = None;
    let mut role = String::new();
    let mut subtitle = None;
    let mut instruction = None;
    let mut name = None;

    for raw in lines {
        let s = strip_inline_md_plain(raw);
        let trimmed = s.trim();
        if trimmed.is_empty() || is_horizontal_rule_line(trimmed) {
            continue;
        }
        let low = trimmed.to_lowercase();
        if date_location.is_none() && role.is_empty() && is_date_location_line(trimmed) {
            date_location = Some(trimmed.to_string());
        } else if is_sig_instruction_line(&low) {
            instruction = Some(trimmed.to_string());
        } else if role.is_empty() {
            role = trimmed.to_string();
        } else if instruction.is_none() && subtitle.is_none() && trimmed.chars().all(|c| !c.is_lowercase()) {
            subtitle = Some(trimmed.to_string());
        } else {
            name = Some(trimmed.to_string());
        }
    }

    SignerSpec {
        role,
        subtitle,
        instruction,
        date_location,
        name,
        sign_space_pt: None,
    }
}

fn strip_inline_md_plain(raw: &str) -> String {
    runs_plain_text(&parse_inline_markdown(raw))
}

fn parse_legacy_lines_into_blocks(raw_text: &str, out: &mut Vec<DocBlock>) {
    let lines: Vec<&str> = raw_text.lines().collect();
    let mut i = 0usize;
    let mut in_sig_section = false;
    let mut pending_sig_lines: Vec<String> = Vec::new();
    let mut pending_split_left: Vec<String> = Vec::new();
    let mut pending_split_right: Vec<String> = Vec::new();

    let flush_pending_sigs = |out: &mut Vec<DocBlock>,
                              pending_sig: &mut Vec<String>,
                              pending_l: &mut Vec<String>,
                              pending_r: &mut Vec<String>| {
        if !pending_l.is_empty() || !pending_r.is_empty() {
            let mut signers = Vec::new();
            if !pending_l.is_empty() {
                signers.push(parse_signer_lines(pending_l));
            }
            if !pending_r.is_empty() {
                signers.push(parse_signer_lines(pending_r));
            }
            let layout = if signers.len() >= 2 {
                SignatureLayout::Columns
            } else {
                SignatureLayout::Right
            };
            out.push(DocBlock::SignatureBlock {
                signers,
                layout,
                recipients_title: None,
                recipients: Vec::new(),
            });
            pending_l.clear();
            pending_r.clear();
        }
        if !pending_sig.is_empty() {
            out.push(DocBlock::SignatureBlock {
                signers: vec![parse_signer_lines(pending_sig)],
                layout: SignatureLayout::Right,
                recipients_title: None,
                recipients: Vec::new(),
            });
            pending_sig.clear();
        }
    };

    while i < lines.len() {
        let mut line_str = lines[i].trim().to_string();
        i += 1;

        // Detect Markdown table (`| col1 | col2 |` followed by `|---|---|`)
        if line_str.starts_with('|') && line_str.ends_with('|') && line_str.matches('|').count() >= 3 {
            flush_pending_sigs(out, &mut pending_sig_lines, &mut pending_split_left, &mut pending_split_right);
            in_sig_section = false;
            let mut tbl_lines = vec![line_str];
            while i < lines.len() {
                let nxt = lines[i].trim();
                if nxt.starts_with('|') && nxt.ends_with('|') {
                    tbl_lines.push(nxt.to_string());
                    i += 1;
                } else {
                    break;
                }
            }
            if let Some(tbl) = parse_markdown_table(&tbl_lines) {
                out.push(tbl);
                continue;
            }
            // Fall through if not a real table
            line_str = tbl_lines.into_iter().next().unwrap_or_default();
        }

        let mut had_tag = false;
        let mut explicit_align: Option<TextAlignSpec> = None;
        let mut tag_bold = false;
        let mut tag_italic = false;
        let mut tab_count: usize = 0;
        let mut is_split_sign = false;
        let mut is_page_break = false;

        if strip_ci_tag(&mut line_str, "[split_sign]") > 0 {
            is_split_sign = true;
            had_tag = true;
        }
        if strip_ci_tag(&mut line_str, "[/split_sign]") > 0 {
            had_tag = true;
            flush_pending_sigs(out, &mut pending_sig_lines, &mut pending_split_left, &mut pending_split_right);
        }
        if strip_ci_tag(&mut line_str, "[sig]") > 0 || strip_ci_tag(&mut line_str, "[signature]") > 0 {
            in_sig_section = true;
            had_tag = true;
        }
        if strip_ci_tag(&mut line_str, "[/sig]") > 0 || strip_ci_tag(&mut line_str, "[/signature]") > 0 {
            in_sig_section = false;
            had_tag = true;
            flush_pending_sigs(out, &mut pending_sig_lines, &mut pending_split_left, &mut pending_split_right);
        }
        if strip_ci_tag(&mut line_str, "[pagebreak]") > 0 || strip_ci_tag(&mut line_str, "[page_break]") > 0 {
            is_page_break = true;
            had_tag = true;
        }
        for (tag, align_val) in [
            ("[center]", TextAlignSpec::Center),
            ("[right]", TextAlignSpec::Right),
            ("[justify]", TextAlignSpec::Justify),
            ("[left]", TextAlignSpec::Left),
        ] {
            if strip_ci_tag(&mut line_str, tag) > 0 {
                explicit_align = Some(align_val);
                had_tag = true;
            }
        }
        let tabs_found = strip_ci_tag(&mut line_str, "[tab]");
        if tabs_found > 0 {
            tab_count = tabs_found.min(3);
            had_tag = true;
        }
        if strip_ci_tag(&mut line_str, "[bold]") > 0 {
            tag_bold = true;
            had_tag = true;
        }
        if strip_ci_tag(&mut line_str, "[italic]") > 0 {
            tag_italic = true;
            had_tag = true;
        }
        // Strip every remaining control tag so ZERO tags can ever leak into content!
        for &tag in CONTROL_TAGS {
            if strip_ci_tag(&mut line_str, tag) > 0 {
                had_tag = true;
            }
        }

        if is_page_break {
            flush_pending_sigs(out, &mut pending_sig_lines, &mut pending_split_left, &mut pending_split_right);
            out.push(DocBlock::PageBreak);
            continue;
        }

        let trimmed_raw = line_str.trim();
        if trimmed_raw.is_empty() {
            if had_tag {
                continue;
            }
            continue;
        }

        // Accumulate consecutive `[SPLIT_SIGN]` lines or `||` split-signature lines into ONE unified SignatureBlock!
        if is_split_sign
            || ((in_sig_section || !pending_split_left.is_empty())
                && (trimmed_raw.contains("|||") || trimmed_raw.contains("||") || trimmed_raw.contains('|')))
        {
            let pair = trimmed_raw
                .split_once("|||")
                .or_else(|| trimmed_raw.split_once("||"))
                .or_else(|| trimmed_raw.split_once('|'));
            if let Some((l, r)) = pair {
                let lt = strip_all_control_markers(l);
                let rt = strip_all_control_markers(r);
                if !lt.is_empty() {
                    pending_split_left.push(lt);
                }
                if !rt.is_empty() {
                    pending_split_right.push(rt);
                }
                continue;
            }
        }

        // Clean any stray `||` or `|||` if not a split signature.
        let cleaned_str = strip_all_control_markers(trimmed_raw);
        let mut s = cleaned_str.as_str();
        if s.is_empty() {
            continue;
        }

        // Detect Markdown headings (`# `, `## `, `### `)
        let mut md_heading_level: Option<u8> = None;
        if let Some(h) = s.strip_prefix("### ") {
            md_heading_level = Some(3);
            s = h.trim();
        } else if let Some(h) = s.strip_prefix("## ") {
            md_heading_level = Some(2);
            s = h.trim();
        } else if let Some(h) = s.strip_prefix("# ") {
            md_heading_level = Some(1);
            s = h.trim();
        }

        let plain = strip_inline_md_plain(s);
        let trimmed = plain.trim();
        if trimmed.is_empty() {
            continue;
        }
        let upper = trimmed.to_uppercase();
        let lower = trimmed.to_lowercase();

        // Detect Quốc hiệu & Tiêu ngữ pair and combine into a single semantic NationalHeader.
        if upper.contains("CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM") {
            flush_pending_sigs(out, &mut pending_sig_lines, &mut pending_split_left, &mut pending_split_right);
            in_sig_section = false;
            let mut motto_bottom = default_tieu_ngu();
            // Peek ahead for Tiêu ngữ and optional rule line so they merge cleanly.
            if i < lines.len() {
                let nxt_plain = strip_inline_md_plain(&strip_all_control_markers(lines[i]));
                let nxt_low = nxt_plain.to_lowercase();
                if nxt_low.contains("độc lập") && nxt_low.contains("tự do") && nxt_low.contains("hạnh phúc") {
                    motto_bottom = nxt_plain.trim().to_string();
                    i += 1;
                    if i < lines.len() {
                        let rule_plain = strip_inline_md_plain(&strip_all_control_markers(lines[i]));
                        if is_horizontal_rule_line(rule_plain.trim()) {
                            i += 1;
                        }
                    }
                }
            }
            out.push(DocBlock::NationalHeader {
                parent_org: None,
                issuing_org: None,
                doc_number: None,
                dispatch_subject: None,
                motto_top: trimmed.to_string(),
                motto_bottom,
                date_location: None,
            });
            continue;
        }
        if lower.contains("độc lập") && lower.contains("tự do") && lower.contains("hạnh phúc") {
            // Standalone Tiêu ngữ (if Quốc hiệu wasn't immediately above)
            if matches!(out.last(), Some(DocBlock::NationalHeader { .. })) {
                continue;
            }
        }

        if is_horizontal_rule_line(trimmed) {
            // Avoid double divider under NationalHeader
            if matches!(out.last(), Some(DocBlock::NationalHeader { .. })) {
                continue;
            }
            flush_pending_sigs(out, &mut pending_sig_lines, &mut pending_split_left, &mut pending_split_right);
            out.push(DocBlock::HorizontalRule);
            continue;
        }

        // Detect signature section start or continuation
        if is_sig_role_line(&upper) || is_sig_instruction_line(&lower) {
            in_sig_section = true;
            pending_sig_lines.push(trimmed.to_string());
            continue;
        }
        if in_sig_section {
            if trimmed.chars().count() <= 55 && !trimmed.contains(':') {
                pending_sig_lines.push(trimmed.to_string());
                continue;
            } else {
                in_sig_section = false;
                flush_pending_sigs(out, &mut pending_sig_lines, &mut pending_split_left, &mut pending_split_right);
            }
        }

        // Flush any pending split signature if we moved back to ordinary content
        if !pending_split_left.is_empty() || !pending_split_right.is_empty() {
            flush_pending_sigs(out, &mut pending_sig_lines, &mut pending_split_left, &mut pending_split_right);
        }

        // Date/Location line (e.g. "Hà Nội, ngày 09 tháng 12 năm 2026" or "[Địa danh], ngày ... tháng ... năm ...")
        if is_date_location_line(trimmed) {
            // If immediately followed by a signature role, attach date_location to the signature block!
            let next_non_empty = lines[i..]
                .iter()
                .map(|l| strip_inline_md_plain(&strip_all_control_markers(l)))
                .find(|l| !l.trim().is_empty());
            if next_non_empty
                .as_deref()
                .is_some_and(|n| is_sig_role_line(&n.trim().to_uppercase()))
            {
                in_sig_section = true;
                pending_sig_lines.push(trimmed.to_string());
                continue;
            }
            out.push(DocBlock::DateLocation {
                text: trimmed.to_string(),
                align: explicit_align.or(Some(TextAlignSpec::Right)),
            });
            continue;
        }

        // Main document title / Heading
        if let Some(level) = md_heading_level {
            out.push(DocBlock::Heading {
                level,
                text: trimmed.to_string(),
                subtitle: None,
                align: explicit_align.or(if level == 1 {
                    Some(TextAlignSpec::Center)
                } else {
                    Some(TextAlignSpec::Left)
                }),
            });
            continue;
        }
        if is_doc_title_line(&upper, trimmed) {
            out.push(DocBlock::Heading {
                level: 1,
                text: trimmed.to_string(),
                subtitle: None,
                align: Some(TextAlignSpec::Center),
            });
            continue;
        }

        // Bullet or numbered list items — group consecutive list items into one DocBlock::List
        if let Some((ordered, item_text)) = parse_list_prefix(s) {
            let runs = apply_line_style(parse_inline_markdown(item_text), tag_bold, tag_italic);
            if let Some(DocBlock::List {
                ordered: prev_ord,
                items,
            }) = out.last_mut()
                && *prev_ord == ordered
            {
                items.push(ListItemSpec { runs, level: 0 });
            } else {
                out.push(DocBlock::List {
                    ordered,
                    items: vec![ListItemSpec { runs, level: 0 }],
                });
            }
            continue;
        }

        // Form field (`Kính gửi: ...`, `Họ và tên: ...`, `Ngày sinh: ...`, `Điện thoại: ...`, `Email: ...`)
        if let Some((label, value)) = detect_form_field(trimmed)
            && explicit_align != Some(TextAlignSpec::Center)
            && explicit_align != Some(TextAlignSpec::Right)
        {
            out.push(DocBlock::FormField {
                label: label.to_string(),
                value: value.to_string(),
                bold_label: true,
                indent_cm: (tab_count > 0).then(|| tab_count as f32 * 1.0),
            });
            continue;
        }

        // Regular paragraph with smart semantic alignment!
        let runs = apply_line_style(parse_inline_markdown(s), tag_bold, tag_italic);
        let smart_align = explicit_align.unwrap_or_else(|| choose_smart_paragraph_align(trimmed));
        let first_line_indent_cm = if tab_count > 0 {
            Some(tab_count as f32 * 1.27)
        } else if smart_align == TextAlignSpec::Justify && trimmed.chars().count() >= 90 {
            Some(1.0)
        } else {
            None
        };
        out.push(DocBlock::Paragraph {
            runs,
            align: Some(smart_align),
            first_line_indent_cm,
            left_indent_cm: None,
            space_before_pt: None,
            space_after_pt: None,
            font_size_pt: None,
        });
    }

    flush_pending_sigs(out, &mut pending_sig_lines, &mut pending_split_left, &mut pending_split_right);
}

fn apply_line_style(mut runs: Vec<TextRunSpec>, bold: bool, italic: bool) -> Vec<TextRunSpec> {
    if bold || italic {
        for r in &mut runs {
            r.bold |= bold;
            r.italic |= italic;
        }
    }
    runs
}

fn parse_markdown_table(lines: &[String]) -> Option<DocBlock> {
    if lines.len() < 2 {
        return None;
    }
    let split_row = |line: &str| -> Vec<String> {
        line.trim()
            .trim_start_matches('|')
            .trim_end_matches('|')
            .split('|')
            .map(|c| strip_inline_md_plain(&strip_all_control_markers(c)))
            .collect()
    };
    let is_sep = |line: &str| -> bool {
        let cells = split_row(line);
        !cells.is_empty()
            && cells.iter().all(|c| {
                let t = c.trim();
                !t.is_empty() && t.chars().all(|ch| matches!(ch, '-' | ':' | ' '))
            })
    };
    let (headers, data_start) = if is_sep(&lines[1]) {
        (split_row(&lines[0]), 2)
    } else {
        (Vec::new(), 0)
    };
    let mut rows = Vec::new();
    for line in &lines[data_start..] {
        if is_sep(line) {
            continue;
        }
        let r = split_row(line);
        if !r.is_empty() {
            rows.push(r);
        }
    }
    if headers.is_empty() && rows.is_empty() {
        return None;
    }
    Some(DocBlock::Table {
        headers,
        rows,
        col_widths_pct: Vec::new(),
        bordered: true,
    })
}

fn parse_list_prefix(s: &str) -> Option<(bool, &str)> {
    if let Some(rest) = s
        .strip_prefix("- ")
        .or_else(|| s.strip_prefix("• "))
        .or_else(|| s.strip_prefix("* "))
        .or_else(|| s.strip_prefix("+ "))
    {
        return Some((false, rest.trim()));
    }
    // Numbered list `1. ...`, `2. ...` (not `1.2` decimal)
    let bytes = s.as_bytes();
    let mut idx = 0;
    while idx < bytes.len() && idx < 3 && bytes[idx].is_ascii_digit() {
        idx += 1;
    }
    if idx > 0 && idx + 1 < bytes.len() && bytes[idx] == b'.' && bytes[idx + 1] == b' ' {
        return Some((true, s[idx + 2..].trim()));
    }
    None
}

fn detect_form_field(trimmed: &str) -> Option<(&str, &str)> {
    // Only treat short/medium `Label: Value` lines as form fields (never long narrative paragraphs).
    if trimmed.chars().count() > 140 {
        return None;
    }
    let (label, value) = trimmed.split_once(':')?;
    let label_t = label.trim();
    if label_t.is_empty() || label_t.chars().count() > 40 || label_t.contains('.') {
        return None;
    }
    let low = crate::legal::kb::fold_vietnamese(label_t);
    let known_prefix = [
        "kinh gui",
        "ho va ten",
        "toi ten la",
        "ten toi la",
        "ngay sinh",
        "sinh ngay",
        "gioi tinh",
        "cccd",
        "so cccd",
        "cmnd",
        "so cmnd",
        "ngay cap",
        "noi cap",
        "dia chi",
        "cho o",
        "ho khau",
        "dien thoai",
        "so dien thoai",
        "sdt",
        "email",
        "thu dien tu",
        "chuc vu",
        "bo phan",
        "phong ban",
        "don vi",
        "vi tri ung tuyen",
        "vi tri",
        "trinh do",
        "chuyen nganh",
        "thoi gian",
        "dia diem",
        "ly do",
        "nguoi ban giao",
        "nguoi nhan",
        "so tai khoan",
        "ma so thue",
        "dai dien",
        "noi nhan",
        "can cu",
        "ve viec",
        "v/v",
    ];
    if known_prefix.iter().any(|k| low.starts_with(k) || low == *k)
        || (value.contains("...") && label_t.split_whitespace().count() <= 6)
    {
        return Some((label_t, value.trim()));
    }
    None
}

/// Smart paragraph alignment: ONLY multi-sentence narrative prose is justified;
/// short greetings, sign-offs, labels, and single-line statements stay cleanly Left-aligned.
fn choose_smart_paragraph_align(trimmed: &str) -> TextAlignSpec {
    let char_len = trimmed.chars().count();
    let word_count = trimmed.split_whitespace().count();
    if char_len < 75 || word_count < 14 {
        return TextAlignSpec::Left;
    }
    // Dotted fill-in lines or key-value colon lines should never be stretched.
    if trimmed.contains("......") || trimmed.contains("……") {
        return TextAlignSpec::Left;
    }
    TextAlignSpec::Justify
}

fn is_horizontal_rule_line(trimmed: &str) -> bool {
    let low = trimmed.to_lowercase();
    (!trimmed.is_empty()
        && trimmed.chars().count() >= 3
        && trimmed
            .chars()
            .all(|c| matches!(c, '-' | '─' | '—' | '–' | '_' | '*' | '=' | ' ')))
        || low == "o0o"
}

fn is_date_location_line(trimmed: &str) -> bool {
    let low = trimmed.to_lowercase();
    low.contains("ngày")
        && low.contains("tháng")
        && low.contains("năm")
        && !low.contains("sinh ngày")
        && !low.contains("ngày sinh")
        && !low.contains("ngày cấp")
        && !low.contains("từ ngày")
        && !trimmed.contains(':')
        && trimmed.chars().count() <= 80
}

fn is_doc_title_line(upper: &str, trimmed: &str) -> bool {
    if upper.contains("CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM") || trimmed.chars().count() > 95 {
        return false;
    }
    // Must not look like a body sentence with colon/period at end.
    if trimmed.ends_with('.') || trimmed.contains(':') {
        return false;
    }
    let prefixes = [
        "ĐƠN ",
        "CÔNG VĂN",
        "TỜ TRÌNH",
        "BÁO CÁO",
        "QUYẾT ĐỊNH",
        "KẾ HOẠCH",
        "GIẤY ĐỀ NGHỊ",
        "GIẤY XÁC NHẬN",
        "BIÊN BẢN",
        "THÔNG BÁO",
        "HỢP ĐỒNG",
        "CAM KẾT",
        "SƠ YẾU LÝ LỊCH",
        "BẢN TƯỜNG TRÌNH",
        "BẢN KIỂM ĐIỂM",
        "PHỤ LỤC",
    ];
    prefixes.iter().any(|p| upper.starts_with(p))
}

fn is_sig_role_line(upper: &str) -> bool {
    if upper.chars().count() > 55 || upper.contains(':') {
        return false;
    }
    let prefixes = [
        "NGƯỜI LÀM ĐƠN",
        "NGƯỜI VIẾT ĐƠN",
        "NGƯỜI ĐỀ NGHỊ",
        "NGƯỜI CAM KẾT",
        "NGƯỜI BÁO CÁO",
        "NGƯỜI LẬP",
        "NGƯỜI DUYỆT",
        "NGƯỜI TƯỜNG TRÌNH",
        "NGƯỜI BÀN GIAO",
        "NGƯỜI NHẬN",
        "THỦ TRƯỞNG",
        "GIÁM ĐỐC",
        "TỔNG GIÁM ĐỐC",
        "CHỦ TỊCH",
        "CHÁNH VĂN PHÒNG",
        "HIỆU TRƯỞNG",
        "TRƯỞNG PHÒNG",
        "KẾ TOÁN TRƯỞNG",
        "ĐẠI DIỆN BÊN A",
        "ĐẠI DIỆN BÊN B",
        "BÊN A",
        "BÊN B",
        "XÁC NHẬN CỦA",
        "TM.",
        "KT.",
    ];
    prefixes.iter().any(|p| upper.starts_with(p))
}

fn is_sig_instruction_line(lower: &str) -> bool {
    lower.starts_with("(ký")
        || lower.starts_with("ký và ghi rõ")
        || lower.starts_with("ký, ghi rõ")
        || lower.starts_with("(chữ ký")
}

fn infer_doc_type(blocks: &[DocBlock]) -> DocType {
    for b in blocks {
        if let DocBlock::Heading { level: 1, text, .. } = b {
            let inferred = DocType::from_str_loose(text);
            if inferred != DocType::General {
                return inferred;
            }
        }
    }
    if blocks.iter().any(|b| matches!(b, DocBlock::NationalHeader { .. })) {
        let has_kinh_gui = blocks.iter().any(|b| match b {
            DocBlock::FormField { label, .. } => crate::legal::kb::fold_vietnamese(label).starts_with("kinh gui"),
            DocBlock::Paragraph { runs, .. } => crate::legal::kb::fold_vietnamese(&runs_plain_text(runs)).trim_start().starts_with("kinh gui"),
            _ => false,
        });
        if has_kinh_gui {
            return DocType::OfficialDispatch;
        }
        return DocType::Administrative;
    }
    DocType::General
}

// ---------------------------------------------------------------------------
// 5. Normalization & Smart Heading Conflict Deduplication (§7)
// ---------------------------------------------------------------------------

fn normalize_heading_key(s: &str) -> String {
    crate::legal::kb::fold_vietnamese(s)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Cleans any residual control markers, removes accidental consecutive duplicate headings
/// (while preserving non-consecutive valid headings), and normalizes runs.
pub fn normalize_and_deduplicate(doc: &mut StructuredDocument) {
    let mut cleaned: Vec<DocBlock> = Vec::with_capacity(doc.blocks.len());
    let mut last_heading_key: Option<String> = None;

    for block in doc.blocks.drain(..) {
        match block {
            DocBlock::Heading {
                level,
                text,
                subtitle,
                align,
            } => {
                let clean_text = strip_all_control_markers(&text);
                if clean_text.is_empty() {
                    continue;
                }
                let key = normalize_heading_key(&clean_text);
                // Deduplicate ONLY consecutive identical headings (e.g. template + AI emitted the same title twice).
                if last_heading_key.as_deref() == Some(key.as_str()) {
                    continue;
                }
                last_heading_key = Some(key);
                cleaned.push(DocBlock::Heading {
                    level: level.clamp(1, 4),
                    text: clean_text,
                    subtitle: subtitle
                        .map(|s| strip_all_control_markers(&s))
                        .filter(|s| !s.is_empty()),
                    align,
                });
            }
            DocBlock::Paragraph {
                runs,
                align,
                first_line_indent_cm,
                left_indent_cm,
                space_before_pt,
                space_after_pt,
                font_size_pt,
            } => {
                let clean_runs: Vec<TextRunSpec> = runs
                    .into_iter()
                    .map(|mut r| {
                        r.text = strip_all_control_markers(&r.text);
                        r
                    })
                    .filter(|r| !r.text.is_empty())
                    .collect();
                let plain = runs_plain_text(&clean_runs);
                let trimmed = plain.trim();
                if trimmed.is_empty() {
                    continue;
                }
                // Also catch a duplicate title immediately following a Heading block (when AI repeated title as a bold paragraph).
                if let Some(ref prev_h) = last_heading_key
                    && normalize_heading_key(trimmed) == *prev_h
                {
                    continue;
                }
                last_heading_key = None;
                // Enforce Smart Alignment: never justify short form fields or single short lines!
                let resolved_align = match align {
                    Some(TextAlignSpec::Justify)
                        if trimmed.chars().count() < 65 || detect_form_field(trimmed).is_some() =>
                    {
                        Some(TextAlignSpec::Left)
                    }
                    other => other,
                };
                cleaned.push(DocBlock::Paragraph {
                    runs: clean_runs,
                    align: resolved_align,
                    first_line_indent_cm,
                    left_indent_cm,
                    space_before_pt,
                    space_after_pt,
                    font_size_pt,
                });
            }
            DocBlock::FormField {
                label,
                value,
                bold_label,
                indent_cm,
            } => {
                last_heading_key = None;
                let cl = strip_all_control_markers(&label);
                let cv = strip_all_control_markers(&value);
                if !cl.is_empty() || !cv.is_empty() {
                    cleaned.push(DocBlock::FormField {
                        label: cl,
                        value: cv,
                        bold_label,
                        indent_cm,
                    });
                }
            }
            DocBlock::SignatureBlock {
                signers,
                layout,
                recipients_title,
                recipients,
            } => {
                last_heading_key = None;
                let clean_signers: Vec<SignerSpec> = signers
                    .into_iter()
                    .map(|mut s| {
                        s.role = strip_all_control_markers(&s.role);
                        s.subtitle = s
                            .subtitle
                            .map(|x| strip_all_control_markers(&x))
                            .filter(|x| !x.is_empty());
                        s.instruction = s
                            .instruction
                            .map(|x| strip_all_control_markers(&x))
                            .filter(|x| !x.is_empty());
                        s.date_location = s
                            .date_location
                            .map(|x| strip_all_control_markers(&x))
                            .filter(|x| !x.is_empty());
                        s.name = s
                            .name
                            .map(|x| strip_all_control_markers(&x))
                            .filter(|x| !x.is_empty());
                        s
                    })
                    .filter(|s| {
                        !s.role.is_empty() || s.instruction.is_some() || s.name.is_some()
                    })
                    .collect();
                if !clean_signers.is_empty() {
                    cleaned.push(DocBlock::SignatureBlock {
                        signers: clean_signers,
                        layout,
                        recipients_title: recipients_title
                            .map(|x| strip_all_control_markers(&x))
                            .filter(|x| !x.is_empty()),
                        recipients: recipients
                            .into_iter()
                            .map(|x| strip_all_control_markers(&x))
                            .filter(|x| !x.is_empty())
                            .collect(),
                    });
                }
            }
            other => {
                last_heading_key = None;
                cleaned.push(other);
            }
        }
    }

    doc.blocks = cleaned;
    if doc.doc_type == DocType::General {
        doc.doc_type = infer_doc_type(&doc.blocks);
    }

    // Deduplicate any explicit `HorizontalRule` placed immediately after a level-1 administrative
    // Heading with `subtitle`, since `build_flow_document_blocks` already renders the real short border.
    if doc.doc_type.uses_vn_admin_margins() {
        let mut idx = 1;
        while idx < doc.blocks.len() {
            if matches!(doc.blocks[idx], DocBlock::HorizontalRule)
                && matches!(
                    doc.blocks[idx - 1],
                    DocBlock::Heading {
                        level: 1,
                        subtitle: Some(_),
                        ..
                    }
                )
            {
                doc.blocks.remove(idx);
                continue;
            }
            idx += 1;
        }
    }

    // Absorb any standalone `DateLocation` (or date-location Paragraph) immediately following
    // `NationalHeader` into `NationalHeader.date_location` so we NEVER render 2 date/location lines!
    if let Some(nh_idx) = doc.blocks.iter().position(|b| matches!(b, DocBlock::NationalHeader { .. })) {
        let mut scan = nh_idx + 1;
        while scan < doc.blocks.len() && scan <= nh_idx + 2 {
            let extracted_date = match &doc.blocks[scan] {
                DocBlock::DateLocation { text, .. } => Some(text.trim().to_string()),
                DocBlock::Paragraph { runs, .. } => {
                    let plain = runs_plain_text(runs);
                    let tr = plain.trim();
                    is_date_location_line(tr).then(|| tr.to_string())
                }
                _ => None,
            };
            if let Some(dl_text) = extracted_date {
                if let DocBlock::NationalHeader { date_location, .. } = &mut doc.blocks[nh_idx] {
                    let existing_is_placeholder = date_location.as_deref().is_none_or(|s| {
                        let st = s.trim();
                        st.is_empty() || st.contains("[Địa danh]") || st.contains("...")
                    });
                    if existing_is_placeholder && !dl_text.is_empty() {
                        *date_location = Some(dl_text);
                    }
                }
                doc.blocks.remove(scan);
                continue;
            }
            scan += 1;
        }
    }

    // Nghị định 30/2020/NĐ-CP Mẫu 1.5 (Công văn):
    // 1. NEVER emit a centered "CÔNG VĂN" heading.
    // 2. Auto-promote any `V/v ...` / `Về việc ...` Heading or Paragraph right after
    //    `NationalHeader` into `NationalHeader.dispatch_subject` (left column under Số/ký hiệu).
    if doc.doc_type == DocType::OfficialDispatch {
        let mut i = 0;
        while i < doc.blocks.len() {
            if let DocBlock::Heading { ref text, .. } = doc.blocks[i]
                && crate::legal::kb::fold_vietnamese(text).trim() == "cong van"
            {
                doc.blocks.remove(i);
                continue;
            }
            i += 1;
        }
        if let Some(nh_idx) = doc.blocks.iter().position(|b| matches!(b, DocBlock::NationalHeader { .. })) {
            let mut scan = nh_idx + 1;
            while scan < doc.blocks.len() && scan <= nh_idx + 2 {
                let promoted = match &doc.blocks[scan] {
                    DocBlock::Heading { text, .. } => {
                        let t = text.trim();
                        let tl = t.to_lowercase();
                        (tl.starts_with("v/v") || tl.starts_with("về việc")).then(|| t.to_string())
                    }
                    DocBlock::Paragraph { runs, .. } => {
                        let t = runs_plain_text(runs);
                        let trimmed = t.trim();
                        let tl = trimmed.to_lowercase();
                        (tl.starts_with("v/v") || tl.starts_with("về việc")).then(|| trimmed.to_string())
                    }
                    _ => None,
                };
                if let Some(subj) = promoted {
                    if let DocBlock::NationalHeader { dispatch_subject, .. } = &mut doc.blocks[nh_idx] {
                        let existing_is_placeholder = dispatch_subject.as_deref().is_none_or(|s| {
                            let st = s.trim();
                            st.is_empty() || st.contains("[Trích yếu")
                        });
                        if existing_is_placeholder {
                            *dispatch_subject = Some(subj);
                        }
                    }
                    doc.blocks.remove(scan);
                    break;
                }
                scan += 1;
            }
        }
    }

    // Personal applications (Đơn cá nhân) must NEVER carry state-agency doc_number/issuing_org/Nơi nhận.
    if doc.doc_type == DocType::PersonalApplication {
        for b in &mut doc.blocks {
            match b {
                DocBlock::NationalHeader {
                    parent_org,
                    issuing_org,
                    doc_number,
                    dispatch_subject,
                    ..
                } => {
                    *parent_org = None;
                    *issuing_org = None;
                    *doc_number = None;
                    *dispatch_subject = None;
                }
                DocBlock::SignatureBlock {
                    recipients_title,
                    recipients,
                    ..
                } => {
                    *recipients_title = None;
                    recipients.clear();
                }
                _ => {}
            }
        }
    }

    // NĐ30/2020: Ensure administrative two-column header is ALWAYS complete even when the LLM omitted
    // `issuing_org`, `doc_number`, `dispatch_subject`, or `date_location` (never collapse to 1-col!),
    // and convert standalone trailing `Nơi nhận:` paragraph + bullet list into a proper 2-column `SignatureBlock`.
    if doc.doc_type.uses_vn_admin_margins() && doc.doc_type != DocType::Appendix {
        let default_num = match doc.doc_type {
            DocType::OfficialDispatch => "Số: .../[CQ]",
            DocType::Proposal => "Số: .../TTr-[CQ]",
            DocType::Decision | DocType::DecisionWithAttachment => "Số: .../QĐ-[CQ]",
            DocType::Report => "Số: .../BC-[CQ]",
            DocType::Plan => "Số: .../KH-[CQ]",
            DocType::Notice => "Số: .../TB-[CQ]",
            DocType::Invitation => "Số: .../GM-[CQ]",
            DocType::LeaveCertificate => "Số: .../GNP-[CQ]",
            DocType::Minutes => "Số: .../BB-[CQ]",
            DocType::Resolution => "Số: .../NQ-[CQ]",
            DocType::IntroductionLetter => "Số: .../GGT-[CQ]",
            DocType::PowerOfAttorney => "Số: .../GUQ-[CQ]",
            _ => "Số: .../[CQ]",
        };
        for b in &mut doc.blocks {
            if let DocBlock::NationalHeader {
                issuing_org,
                doc_number,
                dispatch_subject,
                date_location,
                ..
            } = b
            {
                if issuing_org.as_deref().is_none_or(|s| s.trim().is_empty()) {
                    *issuing_org = Some("[TÊN CƠ QUAN BAN HÀNH]".into());
                }
                if doc_number.as_deref().is_none_or(|s| s.trim().is_empty()) {
                    *doc_number = Some(default_num.into());
                }
                if date_location.as_deref().is_none_or(|s| s.trim().is_empty()) {
                    *date_location = Some("[Địa danh], ngày ... tháng ... năm 202...".into());
                }
                if doc.doc_type == DocType::OfficialDispatch
                    && dispatch_subject.as_deref().is_none_or(|s| s.trim().is_empty())
                {
                    *dispatch_subject = Some("V/v [Trích yếu nội dung công văn]".into());
                }
            }
        }

        // Auto-style short numbered/Roman/subsection/point title paragraphs in administrative docs:
        // - `I. ...`, `1. ...`, `2. ...`, `a) ...`, `b) ...`, `c) ...` → bold
        // - `2.1. ...`, `2.2. ...` in Proposal (Tờ trình Giao Thủy profile) → italic
        for b in &mut doc.blocks {
            if let DocBlock::Paragraph { runs, .. } = b
                && !runs.is_empty()
                && runs.iter().all(|r| !r.bold && !r.italic)
            {
                let plain = runs_plain_text(runs);
                let tr = plain.trim();
                let char_len = tr.chars().count();
                let bytes = tr.as_bytes();
                let is_subsection = char_len >= 6
                    && char_len <= 110
                    && !tr.ends_with('.')
                    && !tr.ends_with(';')
                    && bytes.len() >= 5
                    && bytes[0].is_ascii_digit()
                    && bytes[1] == b'.'
                    && bytes[2].is_ascii_digit()
                    && bytes[3] == b'.'
                    && bytes[4] == b' ';
                let is_point_heading = char_len >= 5
                    && char_len <= 110
                    && !tr.ends_with('.')
                    && !tr.ends_with(';')
                    && bytes.len() >= 3
                    && bytes[0].is_ascii_lowercase()
                    && bytes[1] == b')'
                    && bytes[2] == b' ';
                let is_short_section_title = char_len >= 5
                    && char_len <= 85
                    && !tr.ends_with('.')
                    && !tr.ends_with(';')
                    && (tr.starts_with("I. ")
                        || tr.starts_with("II. ")
                        || tr.starts_with("III. ")
                        || tr.starts_with("IV. ")
                        || tr.starts_with("V. ")
                        || (bytes.first().is_some_and(|c| c.is_ascii_digit())
                            && tr.get(1..3) == Some(". ")));
                if is_subsection && doc.doc_type == DocType::Proposal {
                    for r in runs.iter_mut() {
                        r.italic = true;
                    }
                } else if is_short_section_title || is_point_heading || is_subsection {
                    for r in runs.iter_mut() {
                        r.bold = true;
                    }
                }
            }
        }

        // Ensure any existing SignatureBlock has at least one signer (never recipients-only!).
        for b in &mut doc.blocks {
            if let DocBlock::SignatureBlock { signers, .. } = b
                && signers.is_empty()
            {
                signers.push(SignerSpec {
                    role: "[CHỨC VỤ NGƯỜI KÝ]".into(),
                    subtitle: None,
                    instruction: None,
                    date_location: None,
                    name: Some("[Họ và tên]".into()),
                    sign_space_pt: Some(54.0),
                });
            }
        }

        let has_sig_block = doc
            .blocks
            .iter()
            .any(|b| matches!(b, DocBlock::SignatureBlock { .. }));
        if !has_sig_block {
            if let Some(nr_idx) = doc.blocks.iter().rposition(|b| match b {
                DocBlock::Paragraph { runs, .. } => {
                    let t = crate::legal::kb::fold_vietnamese(&runs_plain_text(runs));
                    let tr = t.trim();
                    tr == "noi nhan:" || tr == "noi nhan"
                }
                _ => false,
            }) {
                let mut recipients: Vec<String> = Vec::new();
                let mut remove_end = nr_idx + 1;
                while remove_end < doc.blocks.len() {
                    match &doc.blocks[remove_end] {
                        DocBlock::List { items, .. } => {
                            for it in items {
                                let txt = runs_plain_text(&it.runs).trim().trim_start_matches(['-', '•', '*', ' ']).to_string();
                                if !txt.is_empty() {
                                    recipients.push(txt);
                                }
                            }
                            remove_end += 1;
                        }
                        DocBlock::Paragraph { runs, .. } => {
                            let raw = runs_plain_text(runs);
                            let trimmed = raw.trim();
                            if trimmed.starts_with('-') || trimmed.starts_with('•') || trimmed.starts_with("Lưu:") || trimmed.starts_with("Như trên") {
                                let clean = trimmed.trim_start_matches(['-', '•', '*', ' ']).to_string();
                                if !clean.is_empty() {
                                    recipients.push(clean);
                                }
                                remove_end += 1;
                            } else {
                                break;
                            }
                        }
                        _ => break,
                    }
                }
                doc.blocks.drain(nr_idx..remove_end);
                if recipients.is_empty() {
                    recipients = vec!["Như trên;".into(), "Lưu: VT.".into()];
                }
                doc.blocks.insert(
                    nr_idx,
                    DocBlock::SignatureBlock {
                        signers: vec![SignerSpec {
                            role: "[CHỨC VỤ NGƯỜI KÝ]".into(),
                            subtitle: None,
                            instruction: None,
                            date_location: None,
                            name: Some("[Họ và tên]".into()),
                            sign_space_pt: Some(54.0),
                        }],
                        layout: SignatureLayout::Right,
                        recipients_title: Some("Nơi nhận:".into()),
                        recipients,
                    },
                );
            } else if doc.doc_type == DocType::Minutes {
                doc.blocks.push(DocBlock::SignatureBlock {
                    signers: vec![
                        SignerSpec {
                            role: "THƯ KÝ".into(),
                            subtitle: None,
                            instruction: Some("(Ký, ghi rõ họ tên)".into()),
                            date_location: None,
                            name: Some("[Họ và tên]".into()),
                            sign_space_pt: Some(48.0),
                        },
                        SignerSpec {
                            role: "CHỦ TỌA".into(),
                            subtitle: None,
                            instruction: Some("(Ký, ghi rõ họ tên)".into()),
                            date_location: None,
                            name: Some("[Họ và tên]".into()),
                            sign_space_pt: Some(48.0),
                        },
                    ],
                    layout: SignatureLayout::Columns,
                    recipients_title: None,
                    recipients: Vec::new(),
                });
            } else {
                // Guarantee EVERY state administrative document ends with a signer block!
                doc.blocks.push(DocBlock::SignatureBlock {
                    signers: vec![SignerSpec {
                        role: "[CHỨC VỤ NGƯỜI KÝ]".into(),
                        subtitle: None,
                        instruction: None,
                        date_location: None,
                        name: Some("[Họ và tên]".into()),
                        sign_space_pt: Some(54.0),
                    }],
                    layout: SignatureLayout::Right,
                    recipients_title: Some("Nơi nhận:".into()),
                    recipients: vec!["Như trên;".into(), "Lưu: VT.".into()],
                });
            }
        }
    }

    // Also guarantee a signer block for PersonalApplication and Contract documents if omitted by AI.
    // First, absorb any trailing plain-paragraph signature lines (`Người làm đơn`, `(Ký, ghi rõ họ tên)`, `[Họ và tên]`)
    // into ONE clean right-aligned `SignatureBlock` so we NEVER render 2 signer blocks!
    if matches!(doc.doc_type, DocType::PersonalApplication | DocType::Contract)
        && !doc.blocks.iter().any(|b| matches!(b, DocBlock::SignatureBlock { .. }))
    {
        if doc.doc_type == DocType::PersonalApplication {
            let has_top_date = doc.blocks.iter().any(|b| match b {
                DocBlock::NationalHeader { date_location: Some(dl), .. } => !dl.trim().is_empty(),
                DocBlock::DateLocation { text, .. } => !text.trim().is_empty(),
                _ => false,
            });
            // Look in the last 6 blocks for a trailing plain-text `Người làm đơn` signature sequence.
            let search_start = doc.blocks.len().saturating_sub(6);
            let trailing_sig_start = (search_start..doc.blocks.len()).find(|&idx| {
                if let DocBlock::Paragraph { runs, .. } = &doc.blocks[idx] {
                    let plain = runs_plain_text(runs);
                    let tr = plain.trim();
                    is_sig_role_line(&tr.to_uppercase())
                } else {
                    false
                }
            });
            let (role, instruction, name, date_loc) = if let Some(sig_idx) = trailing_sig_start {
                let mut role = "NGƯỜI LÀM ĐƠN".to_string();
                let mut inst: Option<String> = None;
                let mut name: Option<String> = None;
                let mut dl: Option<String> = None;
                for blk in doc.blocks.drain(sig_idx..) {
                    if let DocBlock::Paragraph { runs, .. } = blk {
                        let plain = runs_plain_text(&runs);
                        let tr = plain.trim();
                        if tr.is_empty() {
                            continue;
                        }
                        if is_date_location_line(tr) {
                            dl = Some(tr.to_string());
                        } else if is_sig_role_line(&tr.to_uppercase()) {
                            role = tr.to_uppercase();
                        } else if is_sig_instruction_line(&tr.to_lowercase()) {
                            inst = Some(tr.to_string());
                        } else if name.is_none() && tr.chars().count() <= 50 {
                            name = Some(tr.to_string());
                        }
                    }
                }
                (
                    role,
                    inst.or_else(|| Some("(Ký và ghi rõ họ tên)".into())),
                    name.or_else(|| Some("[Họ và tên]".into())),
                    dl.or_else(|| (!has_top_date).then(|| "[Địa danh], ngày ... tháng ... năm 202...".into())),
                )
            } else {
                (
                    "NGƯỜI LÀM ĐƠN".into(),
                    Some("(Ký và ghi rõ họ tên)".into()),
                    Some("[Họ và tên]".into()),
                    (!has_top_date).then(|| "[Địa danh], ngày ... tháng ... năm 202...".into()),
                )
            };
            doc.blocks.push(DocBlock::SignatureBlock {
                signers: vec![SignerSpec {
                    role,
                    subtitle: None,
                    instruction,
                    date_location: date_loc,
                    name,
                    sign_space_pt: Some(48.0),
                }],
                layout: SignatureLayout::Right,
                recipients_title: None,
                recipients: Vec::new(),
            });
        } else {
            doc.blocks.push(DocBlock::SignatureBlock {
                signers: vec![
                    SignerSpec {
                        role: "ĐẠI DIỆN BÊN A".into(),
                        subtitle: None,
                        instruction: Some("(Ký, ghi rõ họ tên và đóng dấu)".into()),
                        date_location: None,
                        name: Some("[Họ và tên]".into()),
                        sign_space_pt: Some(48.0),
                    },
                    SignerSpec {
                        role: "ĐẠI DIỆN BÊN B".into(),
                        subtitle: None,
                        instruction: Some("(Ký, ghi rõ họ tên và đóng dấu)".into()),
                        date_location: None,
                        name: Some("[Họ và tên]".into()),
                        sign_space_pt: Some(48.0),
                    },
                ],
                layout: SignatureLayout::Columns,
                recipients_title: None,
                recipients: Vec::new(),
            });
        }
    }

    // Enforce NĐ30/2020 Phụ lục I zero-padding on day < 10 and month 1..=2 in headers & dates.
    for b in &mut doc.blocks {
        match b {
            DocBlock::NationalHeader { date_location: Some(dl), .. } => {
                *dl = crate::admin_templates::normalize_vn_date_zero_padding(dl);
            }
            DocBlock::DateLocation { text, .. } => {
                *text = crate::admin_templates::normalize_vn_date_zero_padding(text);
            }
            DocBlock::SignatureBlock { signers, .. } => {
                for s in signers {
                    if let Some(dl) = s.date_location.as_mut() {
                        *dl = crate::admin_templates::normalize_vn_date_zero_padding(dl);
                    }
                }
            }
            DocBlock::Paragraph { runs, align, .. } => {
                let plain = runs_plain_text(runs);
                let tr = plain.trim();
                if is_date_location_line(tr) {
                    *align = Some(TextAlignSpec::Right);
                    for r in runs.iter_mut() {
                        r.italic = true;
                        r.text = crate::admin_templates::normalize_vn_date_zero_padding(&r.text);
                    }
                }
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// 6. Native Writer Document Builder (`StructuredDocument` -> `Vec<Block>`)
// ---------------------------------------------------------------------------

pub struct BuiltDocument {
    pub blocks: Vec<Block>,
    pub page_setup: Option<PageSetup>,
    /// Optional complete section state (page margins, orientation, `w:titlePg` different first page,
    /// centered top page numbers from page 2+, and Appendix `SectionBreak::NextPage` setups).
    pub section_state: Option<SectionState>,
}

impl BuiltDocument {
    /// Preserves one baseline top-level paragraph ID for incremental DOCX saver compatibility,
    /// keeping `section_state.breaks` synchronized if the anchor paragraph carried a break.
    pub fn preserve_first_para_id(&mut self, keep_id: u32) {
        if let Some(Block::Paragraph(first_p)) = self
            .blocks
            .iter_mut()
            .find(|b| matches!(b, Block::Paragraph(_)))
        {
            let old_id = first_p.id;
            first_p.id = keep_id;
            if let Some(ref mut ss) = self.section_state {
                for (bid, _, _) in &mut ss.breaks {
                    if *bid == old_id {
                        *bid = keep_id;
                    }
                }
            }
        }
    }

    /// Produces the ordered atomic `FlowCommand` list: replaces `Body` blocks first so all
    /// section-break paragraph IDs exist, then applies `SetSections` (or `SetPage`).
    pub fn into_flow_commands(self, old_count: usize) -> Vec<ibis_doc_model::FlowCommand> {
        let mut cmds = Vec::with_capacity(2);
        cmds.push(ibis_doc_model::FlowCommand::ReplaceBlockRange {
            container: ibis_doc_model::Container::Body,
            index: 0,
            remove: old_count,
            blocks: self.blocks,
        });
        if let Some(state) = self.section_state {
            cmds.push(ibis_doc_model::FlowCommand::SetSections {
                state: Box::new(state),
            });
        } else if let Some(page) = self.page_setup {
            cmds.push(ibis_doc_model::FlowCommand::SetPage { page });
        }
        cmds
    }
}

fn make_page_number_header(
    font_family: &str,
    size_pt: f32,
    next_id: &mut u32,
    styles: &FlowStyles,
) -> Vec<Block> {
    let pid = *next_id;
    *next_id += 1;
    let hp = (size_pt * 100.0).round() as u32;
    let mut p = FlowParagraph {
        id: pid,
        direct: ParaFormat {
            align: Some(FlowAlign::Center),
            before: Some(0),
            after: Some(0),
            ..ParaFormat::default()
        },
        runs: vec![FlowRun {
            kind: FlowRunKind::PageNumber,
            format: RunFormat {
                font: Some(font_family.to_string()),
                east_asian_font: Some(font_family.to_string()),
                h_ansi_font: Some(font_family.to_string()),
                cs_font: Some(font_family.to_string()),
                size: Some(hp),
                cs_size: Some(hp),
                ..RunFormat::default()
            },
            ..FlowRun::default()
        }],
        ..FlowParagraph::default()
    };
    p.resolve(styles);
    vec![Block::Paragraph(p)]
}

fn make_short_center_rule_para(
    content_width: i64,
    side_ratio: f32,
    after_pt: f32,
    next_id: &mut u32,
    styles: &FlowStyles,
) -> FlowParagraph {
    let pid = *next_id;
    *next_id += 1;
    let side_pad = snap_twip((content_width as f32 * side_ratio) as i64);
    let mut p = FlowParagraph {
        id: pid,
        direct: ParaFormat {
            align: Some(FlowAlign::Center),
            left: Some(side_pad),
            right: Some(side_pad),
            before: Some(0),
            after: Some(pt(after_pt)),
            line: Some(LineHeight::Exact(pt(4.0))),
            borders: [
                None,
                None,
                Some(Some(FlowBorder {
                    style: BorderStyle::Single,
                    color: Rgb(0),
                    width: pt(0.75),
                    space: 0,
                    art: None,
                })),
                None,
            ],
            ..ParaFormat::default()
        },
        ..FlowParagraph::default()
    };
    p.resolve(styles);
    p
}

fn appendix_max_table_cols(blocks: &[DocBlock]) -> usize {
    blocks
        .iter()
        .map(|b| match b {
            DocBlock::Table { headers, rows, .. } => headers
                .len()
                .max(rows.iter().map(|r| r.len()).max().unwrap_or(0)),
            _ => 0,
        })
        .max()
        .unwrap_or(0)
}

fn doc_type_vn_label(dt: DocType) -> &'static str {
    match dt {
        DocType::Proposal => "Tờ trình",
        DocType::Decision | DocType::DecisionWithAttachment => "Quyết định",
        DocType::OfficialDispatch => "Công văn",
        DocType::Report => "Báo cáo",
        DocType::Plan => "Kế hoạch",
        DocType::Notice => "Thông báo",
        DocType::Resolution => "Nghị quyết",
        DocType::Invitation => "Giấy mời",
        DocType::Minutes => "Biên bản",
        _ => "Văn bản",
    }
}

/// Converts a [`StructuredDocument`] into native `ibis_doc_model::Block`s and optional
/// updated [`PageSetup`] / [`SectionState`], ready to commit atomically into `FlowDocument`.
pub fn build_flow_document_blocks(
    doc: &StructuredDocument,
    base_page: &PageSetup,
    styles: &FlowStyles,
    next_id: &mut u32,
) -> BuiltDocument {
    let font_family = doc
        .font_family
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Times New Roman");
    let is_admin = doc.doc_type.uses_vn_admin_margins();
    let is_news = doc.doc_type == DocType::NewsArticle;
    let default_size_pt = doc
        .font_size_pt
        .unwrap_or(if is_admin || is_news { 14.0 } else { 13.5 })
        .clamp(9.0, 24.0);
    let basis_italic = doc.basis_italic.unwrap_or(matches!(
        doc.doc_type,
        DocType::Decision | DocType::DecisionWithAttachment | DocType::Resolution
    ));
    let show_page_numbers = doc
        .show_page_numbers
        .unwrap_or(is_admin && doc.doc_type != DocType::LeaveCertificate);

    let mut page_setup = base_page.clone();
    let mut page_changed = false;
    if is_admin || is_news {
        // Ensure A4 portrait baseline (210mm x 297mm)
        page_setup.size = EmuSize {
            width: 210 * MM,
            height: 297 * MM,
        };
        page_setup.header = 12 * MM;
        page_setup.footer = 12 * MM;
        page_setup.first_page = 1;
        page_changed = true;
    }
    if let Some(m) = &doc.margins_mm {
        if let Some(t) = m.top {
            page_setup.top = (t * MM as f32).round() as i64;
            page_changed = true;
        }
        if let Some(b) = m.bottom {
            page_setup.bottom = (b * MM as f32).round() as i64;
            page_changed = true;
        }
        if let Some(l) = m.left {
            page_setup.left = (l * MM as f32).round() as i64;
            page_changed = true;
        }
        if let Some(r) = m.right {
            page_setup.right = (r * MM as f32).round() as i64;
            page_changed = true;
        }
    } else if is_admin {
        // Nghị định 30/2020/NĐ-CP: Top 20mm, Bottom 20mm, Left 30mm, Right 20mm.
        page_setup.top = 20 * MM;
        page_setup.bottom = 20 * MM;
        page_setup.left = 30 * MM;
        page_setup.right = 20 * MM;
        page_changed = true;
    }

    // Capture parent document identity from NationalHeader so AppendixSection can auto-link cleanly.
    let parent_meta = doc.blocks.iter().find_map(|b| {
        if let DocBlock::NationalHeader {
            issuing_org,
            doc_number,
            date_location,
            ..
        } = b
        {
            Some((
                issuing_org.clone().unwrap_or_default(),
                doc_number.clone().unwrap_or_default(),
                date_location.clone().unwrap_or_default(),
            ))
        } else {
            None
        }
    });

    let main_content_width = (page_setup.size.width - page_setup.left - page_setup.right).max(4_500_000);
    let mut blocks: Vec<Block> = Vec::with_capacity(doc.blocks.len() + 4);

    // Track multi-section state cleanly: each AppendixSection ends the previous section via
    // `SectionBreak::NextPage` and opens its own Portrait/Landscape section with restarted numbering.
    let mut current_section_page = page_setup.clone();
    let mut current_section_restart = false;
    let mut current_section_title_page = show_page_numbers;
    let mut current_section_has_page_nums = show_page_numbers;
    let mut section_breaks: Vec<(u32, SectionBreak, Option<Arc<SectionSetup>>)> = Vec::new();
    let mut has_any_appendix_section = false;

    for item in &doc.blocks {
        if let DocBlock::AppendixSection {
            label,
            title,
            ref_line,
            landscape,
            blocks: app_blocks,
        } = item
        {
            has_any_appendix_section = true;
            // Finalize the previous section on its last paragraph (inserting a compact paragraph if needed).
            if !matches!(blocks.last(), Some(Block::Paragraph(_))) {
                let pid = *next_id;
                *next_id += 1;
                let mut p = FlowParagraph {
                    id: pid,
                    ..FlowParagraph::default()
                };
                p.resolve(styles);
                blocks.push(Block::Paragraph(p));
            }
            let prev_parts: [Option<Vec<Block>>; 6] = [
                current_section_has_page_nums
                    .then(|| make_page_number_header(font_family, 13.0, next_id, styles)),
                Some(Vec::new()),
                current_section_title_page.then(Vec::new),
                Some(Vec::new()),
                None,
                None,
            ];
            let prev_setup = Arc::new(SectionSetup {
                page: current_section_page.clone(),
                restart_numbering: current_section_restart,
                page_number_format: None,
                page_chapter: None,
                title_page: current_section_title_page,
                parts: prev_parts,
            });
            if let Some(Block::Paragraph(last_p)) = blocks.last_mut() {
                last_p.section_break = SectionBreak::NextPage;
                last_p.section = Some(Arc::clone(&prev_setup));
                section_breaks.push((last_p.id, SectionBreak::NextPage, Some(prev_setup)));
            }

            // Configure new Appendix section (auto Landscape if >= 6 columns, else Portrait).
            let is_landscape = landscape.unwrap_or_else(|| appendix_max_table_cols(app_blocks) >= 6);
            let mut app_page = page_setup.clone();
            if is_landscape {
                app_page.size = EmuSize {
                    width: 297 * MM,
                    height: 210 * MM,
                };
                app_page.top = 15 * MM;
                app_page.bottom = 15 * MM;
                app_page.left = 20 * MM;
                app_page.right = 15 * MM;
                app_page.header = 10 * MM;
                app_page.footer = 10 * MM;
            } else {
                app_page.size = EmuSize {
                    width: 210 * MM,
                    height: 297 * MM,
                };
                app_page.top = 20 * MM;
                app_page.bottom = 20 * MM;
                app_page.left = 30 * MM;
                app_page.right = 20 * MM;
                app_page.header = 12 * MM;
                app_page.footer = 12 * MM;
            }
            app_page.first_page = 1;
            current_section_page = app_page;
            current_section_restart = true;
            current_section_title_page = true;
            current_section_has_page_nums = true;

            let app_content_width = (current_section_page.size.width
                - current_section_page.left
                - current_section_page.right)
                .max(4_500_000);

            // Render Appendix Label (`Phụ lục I`), Title, and auto-linked `(Kèm theo ...)` reference line.
            if !label.trim().is_empty() {
                blocks.push(Block::Paragraph(make_simple_para(
                    label.trim(),
                    font_family,
                    14.0,
                    true,
                    false,
                    false,
                    FlowAlign::Center,
                    0,
                    pt(2.0),
                    0,
                    0,
                    next_id,
                    styles,
                )));
            }
            if !title.trim().is_empty() {
                blocks.push(Block::Paragraph(make_simple_para(
                    &title.trim().to_uppercase(),
                    font_family,
                    13.0,
                    true,
                    false,
                    false,
                    FlowAlign::Center,
                    0,
                    pt(2.0),
                    0,
                    0,
                    next_id,
                    styles,
                )));
            }
            let effective_ref = ref_line.clone().or_else(|| {
                let (org, num, dl) = parent_meta.as_ref()?;
                let num_clean = num
                    .trim()
                    .strip_prefix("Số:")
                    .or_else(|| num.trim().strip_prefix("Số"))
                    .unwrap_or(num.trim())
                    .trim();
                let num_part = if num_clean.is_empty() { ".../..." } else { num_clean };
                let date_part = dl
                    .split_once(',')
                    .map(|(_, d)| d.trim())
                    .filter(|d| !d.is_empty())
                    .unwrap_or("ngày ... tháng ... năm 202...");
                let org_single = org
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
                let org_part = if org_single.is_empty() {
                    "[Tên cơ quan ban hành]".to_string()
                } else {
                    org_single
                };
                Some(format!(
                    "(Kèm theo {} số {} {} của {})",
                    doc_type_vn_label(doc.doc_type),
                    num_part,
                    date_part,
                    org_part
                ))
            });
            if let Some(rl) = effective_ref {
                blocks.push(Block::Paragraph(make_simple_para(
                    rl.trim(),
                    font_family,
                    13.0,
                    false,
                    true,
                    false,
                    FlowAlign::Center,
                    0,
                    pt(8.0),
                    0,
                    0,
                    next_id,
                    styles,
                )));
            }
            for inner in app_blocks {
                emit_single_doc_block(
                    inner,
                    doc,
                    font_family,
                    13.0, // Appendix tables/notes use crisp 13pt
                    is_admin,
                    basis_italic,
                    app_content_width,
                    &mut blocks,
                    next_id,
                    styles,
                );
            }
            continue;
        }

        emit_single_doc_block(
            item,
            doc,
            font_family,
            default_size_pt,
            is_admin,
            basis_italic,
            main_content_width,
            &mut blocks,
            next_id,
            styles,
        );
    }

    // ECMA-376 requirement: document body MUST end with a paragraph.
    if !matches!(blocks.last(), Some(Block::Paragraph(_))) {
        let pid = *next_id;
        *next_id += 1;
        let mut p = FlowParagraph {
            id: pid,
            ..FlowParagraph::default()
        };
        p.resolve(styles);
        blocks.push(Block::Paragraph(p));
    }

    let section_state = if show_page_numbers || has_any_appendix_section {
        let last_header = if current_section_has_page_nums {
            make_page_number_header(font_family, 13.0, next_id, styles)
        } else {
            Vec::new()
        };
        Some(SectionState {
            breaks: section_breaks,
            page: current_section_page,
            parts: [
                last_header,
                Vec::new(),
                Vec::new(), // HeaderFirst intentionally empty so page 1 has NO page number!
                Vec::new(),
                Vec::new(),
                Vec::new(),
            ],
            linked: [false; 6],
            title_page: current_section_title_page,
            even_and_odd: false,
            page_number_format: None,
            page_chapter: None,
            restart_numbering: current_section_restart,
        })
    } else {
        None
    };

    BuiltDocument {
        blocks,
        page_setup: page_changed.then_some(page_setup),
        section_state,
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_single_doc_block(
    item: &DocBlock,
    doc: &StructuredDocument,
    font_family: &str,
    default_size_pt: f32,
    is_admin: bool,
    basis_italic: bool,
    content_width: i64,
    blocks: &mut Vec<Block>,
    next_id: &mut u32,
    styles: &FlowStyles,
) {
    match item {
            DocBlock::NationalHeader {
                parent_org,
                issuing_org,
                doc_number,
                dispatch_subject,
                motto_top,
                motto_bottom,
                date_location,
            } => {
                if parent_org.is_some()
                    || issuing_org.is_some()
                    || doc_number.is_some()
                    || dispatch_subject.is_some()
                {
                    blocks.push(Block::Table(build_national_header_two_col(
                        parent_org.as_deref(),
                        issuing_org.as_deref(),
                        doc_number.as_deref(),
                        dispatch_subject.as_deref(),
                        motto_top,
                        motto_bottom,
                        date_location.as_deref(),
                        font_family,
                        content_width,
                        next_id,
                        styles,
                    )));
                } else {
                    blocks.push(Block::Paragraph(make_simple_para(
                        motto_top,
                        font_family,
                        12.0,
                        true,
                        false,
                        false,
                        FlowAlign::Center,
                        0,
                        pt(1.5),
                        0,
                        0,
                        next_id,
                        styles,
                    )));
                    let mut motto_p = make_simple_para(
                        motto_bottom,
                        font_family,
                        14.0,
                        true,
                        false,
                        false,
                        FlowAlign::Center,
                        0,
                        pt(8.0),
                        0,
                        0,
                        next_id,
                        styles,
                    );
                    // Real short bottom border equal to Tiêu ngữ width (NO text underline!).
                    let side_pad = snap_twip((content_width as f32 * 0.28) as i64);
                    motto_p.direct.left = Some(side_pad);
                    motto_p.direct.right = Some(side_pad);
                    motto_p.direct.borders[2] = Some(Some(FlowBorder {
                        style: BorderStyle::Single,
                        color: Rgb(0),
                        width: pt(0.75),
                        space: 0,
                        art: None,
                    }));
                    motto_p.resolve(styles);
                    blocks.push(Block::Paragraph(motto_p));
                    if let Some(dl) = date_location {
                        blocks.push(Block::Paragraph(make_simple_para(
                            dl,
                            font_family,
                            14.0,
                            false,
                            true,
                            false,
                            FlowAlign::Right,
                            pt(2.0),
                            pt(6.0),
                            0,
                            0,
                            next_id,
                            styles,
                        )));
                    }
                }
            }
            DocBlock::DateLocation { text, align } => {
                blocks.push(Block::Paragraph(make_simple_para(
                    text,
                    font_family,
                    14.0,
                    false,
                    true,
                    false,
                    align.map(FlowAlign::from).unwrap_or(FlowAlign::Right),
                    pt(4.0),
                    pt(6.0),
                    0,
                    0,
                    next_id,
                    styles,
                )));
            }
            DocBlock::Heading {
                level,
                text,
                subtitle,
                align,
            } => {
                let (size_pt, default_align, before_pt, after_pt, bold, italic, first_indent) =
                    if is_admin {
                        match level {
                            1 => (14.0, FlowAlign::Center, 10.0, 6.0, true, false, 0),
                            2 => {
                                let indent = if text.trim_start().starts_with("I.")
                                    || text.trim_start().starts_with("II.")
                                    || text.trim_start().starts_with("III.")
                                    || text.trim_start().starts_with("IV.")
                                    || text.trim_start().starts_with("V.")
                                {
                                    0
                                } else {
                                    cm(1.27)
                                };
                                (14.0, FlowAlign::Left, 6.0, 4.0, true, false, indent)
                            }
                            3 => {
                                let is_prop_sub = doc.doc_type == DocType::Proposal;
                                (14.0, FlowAlign::Left, 4.0, 3.0, !is_prop_sub, is_prop_sub, cm(1.27))
                            }
                            _ => (14.0, FlowAlign::Left, 4.0, 3.0, true, false, cm(1.27)),
                        }
                    } else if doc.doc_type == DocType::NewsArticle {
                        match level {
                            1 => (16.0, FlowAlign::Left, 0.0, 8.0, true, false, 0),
                            2 => (14.5, FlowAlign::Left, 8.0, 4.0, true, false, 0),
                            _ => (14.0, FlowAlign::Left, 6.0, 3.0, true, false, 0),
                        }
                    } else {
                        match level {
                            1 => (15.0, FlowAlign::Center, 8.0, 6.0, true, false, 0),
                            2 => (14.0, FlowAlign::Left, 8.0, 4.0, true, false, 0),
                            _ => (13.5, FlowAlign::Left, 6.0, 3.0, true, false, 0),
                        }
                    };
                blocks.push(Block::Paragraph(make_simple_para(
                    text,
                    font_family,
                    size_pt,
                    bold,
                    italic,
                    false,
                    align.map(FlowAlign::from).unwrap_or(default_align),
                    pt(before_pt),
                    pt(if subtitle.is_some() { 2.0 } else { after_pt }),
                    0,
                    first_indent,
                    next_id,
                    styles,
                )));
                if let Some(sub) = subtitle {
                    blocks.push(Block::Paragraph(make_simple_para(
                        sub,
                        font_family,
                        if is_admin { 14.0 } else { 13.0 },
                        true,
                        false,
                        false,
                        align.map(FlowAlign::from).unwrap_or(default_align),
                        0,
                        pt(if is_admin && *level == 1 { 2.0 } else { after_pt }),
                        0,
                        0,
                        next_id,
                        styles,
                    )));
                    // NĐ30 / Giao Thủy Tờ trình: real short centered bottom border under Trích yếu!
                    if is_admin && *level == 1 {
                        blocks.push(Block::Paragraph(make_short_center_rule_para(
                            content_width,
                            0.35,
                            8.0,
                            next_id,
                            styles,
                        )));
                    }
                }
            }
            DocBlock::Addressees { label, recipients } => {
                if recipients.len() == 1 {
                    let lbl = if label.trim_end().ends_with(':') {
                        format!("{} ", label.trim())
                    } else {
                        format!("{}: ", label.trim())
                    };
                    let single_runs = vec![
                        TextRunSpec::plain(lbl),
                        TextRunSpec::plain(recipients[0].trim_start_matches(['-', '•', ' ']).to_string()),
                    ];
                    blocks.push(Block::Paragraph(make_runs_para(
                        &single_runs,
                        font_family,
                        default_size_pt,
                        FlowAlign::Center,
                        pt(4.0),
                        pt(6.0),
                        0,
                        0,
                        next_id,
                        styles,
                    )));
                } else {
                    // Multi-recipient `Kính gửi:` aligned exactly like page 1 of TTr Giao Thủy PDF:
                    // Left col (~42%) right-aligned `Kính gửi:`, Right col (~58%) left-aligned `- [Cơ quan]`
                    let left_w = snap_twip((content_width as f32 * 0.42) as i64);
                    let right_w = snap_twip(content_width - left_w);
                    let lbl = if label.trim_end().ends_with(':') {
                        label.trim().to_string()
                    } else {
                        format!("{}:", label.trim())
                    };
                    let left_blocks = vec![Block::Paragraph(make_simple_para(
                        &lbl,
                        font_family,
                        default_size_pt,
                        false,
                        false,
                        false,
                        FlowAlign::Right,
                        pt(4.0),
                        pt(2.0),
                        0,
                        0,
                        next_id,
                        styles,
                    ))];
                    let mut right_blocks = Vec::with_capacity(recipients.len());
                    for (idx, r) in recipients.iter().enumerate() {
                        let line = if r.trim_start().starts_with('-') || r.trim_start().starts_with('•') {
                            r.trim().to_string()
                        } else {
                            format!("- {}", r.trim())
                        };
                        right_blocks.push(Block::Paragraph(make_simple_para(
                            &line,
                            font_family,
                            default_size_pt,
                            false,
                            false,
                            false,
                            FlowAlign::Left,
                            if idx == 0 { pt(4.0) } else { 0 },
                            if idx + 1 == recipients.len() { pt(6.0) } else { pt(2.0) },
                            0,
                            0,
                            next_id,
                            styles,
                        )));
                    }
                    blocks.push(Block::Table(build_borderless_grid_table(
                        vec![left_blocks, right_blocks],
                        vec![left_w, right_w],
                        next_id,
                        styles,
                    )));
                }
            }
            DocBlock::Paragraph {
                runs,
                align,
                first_line_indent_cm,
                left_indent_cm,
                space_before_pt,
                space_after_pt,
                font_size_pt,
            } => {
                let plain = runs_plain_text(runs);
                let trimmed_plain = plain.trim();
                let resolved_align = align
                    .map(FlowAlign::from)
                    .unwrap_or_else(|| choose_smart_paragraph_align(trimmed_plain).into());
                let is_admin_basis = is_admin && {
                    let folded = crate::legal::kb::fold_vietnamese(trimmed_plain);
                    folded.starts_with("can cu ")
                        || folded.starts_with("xet de nghi ")
                        || folded.starts_with("theo de nghi ")
                };
                let effective_runs: Vec<TextRunSpec> = if is_admin_basis
                    && basis_italic
                    && !runs.is_empty()
                    && runs.iter().all(|r| !r.italic && !r.bold)
                {
                    runs.iter()
                        .map(|r| TextRunSpec {
                            italic: true,
                            ..r.clone()
                        })
                        .collect()
                } else {
                    runs.clone()
                };
                // Default 1.27cm first-line indent for justified body & legal basis paragraphs in admin docs.
                let effective_first_indent = first_line_indent_cm
                    .map(cm)
                    .unwrap_or_else(|| {
                        if is_admin && (is_admin_basis || resolved_align == FlowAlign::Justify) {
                            cm(1.27)
                        } else {
                            0
                        }
                    });
                blocks.push(Block::Paragraph(make_runs_para(
                    &effective_runs,
                    font_family,
                    font_size_pt.unwrap_or(default_size_pt),
                    resolved_align,
                    pt(space_before_pt.unwrap_or(0.0)),
                    pt(space_after_pt.unwrap_or(4.0)),
                    left_indent_cm.map(cm).unwrap_or(0),
                    effective_first_indent,
                    next_id,
                    styles,
                )));
            }
            DocBlock::FormField {
                label,
                value,
                bold_label,
                indent_cm,
            } => {
                let mut runs = Vec::new();
                if !label.is_empty() {
                    let lbl = if label.ends_with(':') {
                        format!("{label} ")
                    } else {
                        format!("{label}: ")
                    };
                    runs.push(TextRunSpec {
                        text: lbl,
                        bold: *bold_label,
                        italic: false,
                        underline: false,
                        font_size_pt: None,
                    });
                }
                if !value.is_empty() {
                    runs.push(TextRunSpec::plain(value.clone()));
                }
                // Form fields are ALWAYS left-aligned to prevent grotesque word stretching!
                blocks.push(Block::Paragraph(make_runs_para(
                    &runs,
                    font_family,
                    default_size_pt,
                    FlowAlign::Left,
                    0,
                    pt(3.0),
                    indent_cm.map(cm).unwrap_or(0),
                    0,
                    next_id,
                    styles,
                )));
            }
            DocBlock::List { ordered, items } => {
                for (idx, item) in items.iter().enumerate() {
                    let prefix = if *ordered {
                        format!("{}. ", idx + 1)
                    } else if is_admin {
                        "- ".to_string()
                    } else {
                        "• ".to_string()
                    };
                    let mut runs = Vec::with_capacity(item.runs.len() + 1);
                    runs.push(TextRunSpec::plain(prefix));
                    runs.extend(item.runs.iter().cloned());
                    let plain = runs_plain_text(&item.runs);
                    let align = if plain.chars().count() >= 95 {
                        FlowAlign::Justify
                    } else {
                        FlowAlign::Left
                    };
                    let level_indent = if is_admin {
                        cm(1.27 + item.level as f32 * 0.5)
                    } else {
                        cm(0.75 + item.level as f32 * 0.5)
                    };
                    blocks.push(Block::Paragraph(make_runs_para(
                        &runs,
                        font_family,
                        default_size_pt,
                        align,
                        0,
                        pt(3.0),
                        level_indent,
                        if is_admin { 0 } else { -cm(0.35) },
                        next_id,
                        styles,
                    )));
                }
            }
            DocBlock::Table {
                headers,
                rows,
                col_widths_pct,
                bordered,
            } => {
                blocks.push(Block::Table(build_data_table(
                    headers,
                    rows,
                    col_widths_pct,
                    *bordered,
                    is_admin,
                    font_family,
                    (default_size_pt - 1.5).clamp(11.0, 13.0),
                    content_width,
                    next_id,
                    styles,
                )));
            }
            DocBlock::SignatureBlock {
                signers,
                layout,
                recipients_title,
                recipients,
            } => {
                blocks.push(Block::Table(build_signature_block_table(
                    signers,
                    *layout,
                    recipients_title.as_deref(),
                    recipients,
                    is_admin,
                    font_family,
                    content_width,
                    next_id,
                    styles,
                )));
            }
            DocBlock::AppendixSection { .. } => {
                // Handled at the top-level section loop above.
            }
            DocBlock::HorizontalRule => {
                blocks.push(Block::Paragraph(make_short_center_rule_para(
                    content_width,
                    0.34,
                    6.0,
                    next_id,
                    styles,
                )));
            }
            DocBlock::PageBreak => {
                let pid = *next_id;
                *next_id += 1;
                let mut p = FlowParagraph {
                    id: pid,
                    runs: vec![FlowRun {
                        kind: FlowRunKind::PageBreak,
                        ..FlowRun::default()
                    }],
                    ..FlowParagraph::default()
                };
                p.resolve(styles);
                blocks.push(Block::Paragraph(p));
            }
    }
}

#[allow(clippy::too_many_arguments)]
fn make_simple_para(
    text: &str,
    font_family: &str,
    size_pt: f32,
    bold: bool,
    italic: bool,
    underline: bool,
    align: FlowAlign,
    before: Emu,
    after: Emu,
    left_indent: Emu,
    first_line: Emu,
    next_id: &mut u32,
    styles: &FlowStyles,
) -> FlowParagraph {
    let run = TextRunSpec {
        text: text.to_string(),
        bold,
        italic,
        underline,
        font_size_pt: Some(size_pt),
    };
    make_runs_para(
        &[run],
        font_family,
        size_pt,
        align,
        before,
        after,
        left_indent,
        first_line,
        next_id,
        styles,
    )
}

#[allow(clippy::too_many_arguments)]
fn make_runs_para(
    specs: &[TextRunSpec],
    font_family: &str,
    default_size_pt: f32,
    align: FlowAlign,
    before: Emu,
    after: Emu,
    left_indent: Emu,
    first_line: Emu,
    next_id: &mut u32,
    styles: &FlowStyles,
) -> FlowParagraph {
    let pid = *next_id;
    *next_id += 1;

    let runs: Vec<FlowRun> = specs
        .iter()
        .filter(|r| !r.text.is_empty())
        .map(|r| {
            let hp = (r.font_size_pt.unwrap_or(default_size_pt) * 100.0).round() as u32;
            FlowRun {
                kind: FlowRunKind::Text(r.text.clone()),
                format: RunFormat {
                    font: Some(font_family.to_string()),
                    east_asian_font: Some(font_family.to_string()),
                    h_ansi_font: Some(font_family.to_string()),
                    cs_font: Some(font_family.to_string()),
                    size: Some(hp),
                    cs_size: Some(hp),
                    bold: r.bold.then_some(true),
                    italic: r.italic.then_some(true),
                    underline: r.underline.then_some(true),
                    ..RunFormat::default()
                },
                ..FlowRun::default()
            }
        })
        .collect();

    let mut p = FlowParagraph {
        id: pid,
        direct: ParaFormat {
            align: Some(align),
            line: Some(LineHeight::Auto(276)), // 1.15x comfortable line spacing
            before: Some(before),
            after: Some(after),
            left: (left_indent != 0).then_some(left_indent),
            first_line: (first_line != 0).then_some(first_line),
            ..ParaFormat::default()
        },
        runs,
        ..FlowParagraph::default()
    };
    p.resolve(styles);
    p
}

/// Builds a NĐ30/2020-compliant **2-row borderless National Header table**:
/// - Row 1: Left = parent_org (12pt regular) + issuing_org (12.5pt bold) + real short bottom border (1/3–1/2 width);
///          Right = Quốc hiệu (12.5pt bold) + Tiêu ngữ (13.5pt bold) + real bottom border equal to line width.
/// - Row 2: Left = Số/ký hiệu (13pt regular centered) + optional `dispatch_subject` (`V/v ...`, 12.5pt regular centered, 6pt space_before);
///          Right = Địa danh, ngày tháng năm (13.5pt italic centered).
/// Using 2 rows guarantees `Số:` and `Địa danh, ngày...` are ALWAYS horizontally aligned even when `issuing_org` wraps to 2–3 lines!
#[allow(clippy::too_many_arguments)]
fn build_national_header_two_col(
    parent_org: Option<&str>,
    issuing_org: Option<&str>,
    doc_number: Option<&str>,
    dispatch_subject: Option<&str>,
    motto_top: &str,
    motto_bottom: &str,
    date_location: Option<&str>,
    font_family: &str,
    content_width: i64,
    next_id: &mut u32,
    styles: &FlowStyles,
) -> FlowTable {
    // NĐ 30/2020/NĐ-CP Phụ lục I + Giao Thủy Tờ trình profile:
    // Left 39% (issuing_org 13pt bold + Số 13pt), Right 61% (Quốc hiệu 12pt bold single line + Tiêu ngữ 14pt bold + ngày 14pt italic)
    let left_w = snap_twip((content_width as f32 * 0.39) as i64);
    let right_w = snap_twip(content_width - left_w);

    let make_rule_para = |cell_w: i64, side_ratio: f32, next_id: &mut u32| -> FlowParagraph {
        let pid = *next_id;
        *next_id += 1;
        let pad = snap_twip((cell_w as f32 * side_ratio) as i64);
        let mut p = FlowParagraph {
            id: pid,
            direct: ParaFormat {
                align: Some(FlowAlign::Center),
                left: Some(pad),
                right: Some(pad),
                before: Some(0),
                after: Some(pt(3.0)),
                line: Some(LineHeight::Exact(pt(3.0))),
                borders: [
                    None,
                    None,
                    Some(Some(FlowBorder {
                        style: BorderStyle::Single,
                        color: Rgb(0),
                        width: pt(0.75),
                        space: 0,
                        art: None,
                    })),
                    None,
                ],
                ..ParaFormat::default()
            },
            ..FlowParagraph::default()
        };
        p.resolve(styles);
        p
    };

    // Row 1 Left: parent_org + issuing_org + short real rule (1/3–1/2 width)
    let mut row1_left = Vec::new();
    if let Some(po) = parent_org {
        row1_left.push(Block::Paragraph(make_simple_para(
            po,
            font_family,
            12.0,
            false,
            false,
            false,
            FlowAlign::Center,
            0,
            pt(1.5),
            0,
            0,
            next_id,
            styles,
        )));
    }
    if let Some(io) = issuing_org {
        for line in io.lines().map(str::trim).filter(|l| !l.is_empty()) {
            row1_left.push(Block::Paragraph(make_simple_para(
                line,
                font_family,
                13.0,
                true,
                false,
                false,
                FlowAlign::Center,
                0,
                pt(1.0),
                0,
                0,
                next_id,
                styles,
            )));
        }
        row1_left.push(Block::Paragraph(make_rule_para(left_w, 0.28, next_id)));
    }

    // Row 1 Right: Quốc hiệu (12pt bold, single line) + Tiêu ngữ (14pt bold) + real rule matching Tiêu ngữ width
    let row1_right = vec![
        Block::Paragraph(make_simple_para(
            motto_top,
            font_family,
            12.0,
            true,
            false,
            false,
            FlowAlign::Center,
            0,
            pt(1.5),
            0,
            0,
            next_id,
            styles,
        )),
        Block::Paragraph(make_simple_para(
            motto_bottom,
            font_family,
            14.0,
            true,
            false,
            false,
            FlowAlign::Center,
            0,
            pt(1.0),
            0,
            0,
            next_id,
            styles,
        )),
        Block::Paragraph(make_rule_para(right_w, 0.14, next_id)),
    ];

    // Row 2 Left: Số/ký hiệu (13pt regular) + optional dispatch_subject (`V/v ...`, 12.5pt regular, 6pt gap)
    let mut row2_left = Vec::new();
    if let Some(num) = doc_number {
        row2_left.push(Block::Paragraph(make_simple_para(
            num,
            font_family,
            13.0,
            false,
            false,
            false,
            FlowAlign::Center,
            pt(2.0),
            pt(2.0),
            0,
            0,
            next_id,
            styles,
        )));
    }
    if let Some(subj) = dispatch_subject {
        row2_left.push(Block::Paragraph(make_simple_para(
            subj,
            font_family,
            12.5,
            false,
            false,
            false,
            FlowAlign::Center,
            pt(6.0),
            pt(4.0),
            0,
            0,
            next_id,
            styles,
        )));
    }

    // Row 2 Right: Địa danh, ngày tháng năm (14pt italic, aligned on the exact same row as Số!)
    let mut row2_right = Vec::new();
    if let Some(dl) = date_location {
        let padded = crate::admin_templates::normalize_vn_date_zero_padding(dl);
        row2_right.push(Block::Paragraph(make_simple_para(
            &padded,
            font_family,
            14.0,
            false,
            true,
            false,
            FlowAlign::Center,
            pt(2.0),
            pt(4.0),
            0,
            0,
            next_id,
            styles,
        )));
    }

    let has_row2 = !row2_left.is_empty() || !row2_right.is_empty();
    let rows_spec = if has_row2 {
        vec![vec![row1_left, row1_right], vec![row2_left, row2_right]]
    } else {
        vec![vec![row1_left, row1_right]]
    };

    build_borderless_multi_row_table(rows_spec, vec![left_w, right_w], next_id, styles)
}

fn build_borderless_multi_row_table(
    rows_cols: Vec<Vec<Vec<Block>>>,
    col_widths: Vec<i64>,
    next_id: &mut u32,
    styles: &FlowStyles,
) -> FlowTable {
    let table_id = *next_id;
    *next_id += 1;

    let total_w: i64 = col_widths.iter().sum();
    let pref_cells: Vec<PreferredWidth> = col_widths.iter().map(|&w| PreferredWidth::Fixed(w)).collect();
    let mut rows = Vec::with_capacity(rows_cols.len());
    let mut autofit_cells = Vec::with_capacity(rows_cols.len());

    for cols in rows_cols {
        let row_id = *next_id;
        *next_id += 1;
        let mut cells = Vec::with_capacity(cols.len());
        for mut blocks in cols {
            if blocks.is_empty() {
                let pid = *next_id;
                *next_id += 1;
                let mut p = FlowParagraph {
                    id: pid,
                    ..FlowParagraph::default()
                };
                p.resolve(styles);
                blocks.push(Block::Paragraph(p));
            }
            let cid = *next_id;
            *next_id += 1;
            cells.push(FlowCell {
                id: cid,
                span: 1,
                margins: [0, 54 * TWIP, 0, 54 * TWIP],
                blocks,
                ..FlowCell::default()
            });
        }
        rows.push(FlowRow {
            id: row_id,
            cant_split: true,
            cells,
            ..FlowRow::default()
        });
        autofit_cells.push(pref_cells.clone());
    }

    let mut table = FlowTable {
        id: table_id,
        borders: [Some(None); 6],
        columns: col_widths,
        rows,
        fit_to_page: true,
        autofit: Some(AutoFit {
            width: PreferredWidth::Fixed(total_w),
            cells: autofit_cells,
            grid_trusted: true,
            grid_given: true,
        }),
        ..FlowTable::default()
    };
    table.resolve_borders();
    table
}

/// **P3 Signature Block Engine:**
/// Builds a structured, page-width-aware, non-splitting (`cant_split: true`) borderless table
/// for 1 right/left/center signer, 2 signers, 3+ multi-column signers, or `Nơi nhận:` + Signer.
#[allow(clippy::too_many_arguments)]
fn build_signature_block_table(
    signers: &[SignerSpec],
    layout: SignatureLayout,
    recipients_title: Option<&str>,
    recipients: &[String],
    is_admin: bool,
    font_family: &str,
    content_width: i64,
    next_id: &mut u32,
    styles: &FlowStyles,
) -> FlowTable {
    let sig_font_pt = if is_admin { 14.0 } else { 13.0 };
    let build_signer_col = |s: &SignerSpec, next_id: &mut u32| -> Vec<Block> {
        let mut col = Vec::new();
        if let Some(dl) = &s.date_location {
            col.push(Block::Paragraph(make_simple_para(
                dl,
                font_family,
                sig_font_pt,
                false,
                true,
                false,
                FlowAlign::Center,
                pt(6.0),
                pt(3.0),
                0,
                0,
                next_id,
                styles,
            )));
        }
        if !s.role.is_empty() {
            col.push(Block::Paragraph(make_simple_para(
                &s.role.to_uppercase(),
                font_family,
                sig_font_pt,
                true,
                false,
                false,
                FlowAlign::Center,
                if s.date_location.is_some() { pt(2.0) } else { pt(10.0) },
                pt(2.0),
                0,
                0,
                next_id,
                styles,
            )));
        }
        if let Some(sub) = &s.subtitle {
            col.push(Block::Paragraph(make_simple_para(
                &sub.to_uppercase(),
                font_family,
                sig_font_pt,
                true,
                false,
                false,
                FlowAlign::Center,
                0,
                pt(2.0),
                0,
                0,
                next_id,
                styles,
            )));
        }
        if let Some(inst) = &s.instruction {
            col.push(Block::Paragraph(make_simple_para(
                inst,
                font_family,
                12.5,
                false,
                true,
                false,
                FlowAlign::Center,
                0,
                pt(2.0),
                0,
                0,
                next_id,
                styles,
            )));
        }
        let sign_space = s.sign_space_pt.unwrap_or(if is_admin { 56.0 } else { 48.0 }).clamp(24.0, 96.0);
        if let Some(name) = &s.name {
            let is_placeholder = name.starts_with('[') && name.ends_with(']');
            col.push(Block::Paragraph(make_simple_para(
                name,
                font_family,
                sig_font_pt,
                is_admin || !is_placeholder,
                false,
                false,
                FlowAlign::Center,
                pt(sign_space),
                pt(4.0),
                0,
                0,
                next_id,
                styles,
            )));
        } else {
            // Preserve clean signing space even when name is left blank for wet signature.
            col.push(Block::Paragraph(make_simple_para(
                "",
                font_family,
                sig_font_pt,
                false,
                false,
                false,
                FlowAlign::Center,
                pt(sign_space),
                pt(4.0),
                0,
                0,
                next_id,
                styles,
            )));
        }
        col
    };

    // Case 1: Left-side `Nơi nhận:` + Right-side Signer(s)
    if recipients_title.is_some() || !recipients.is_empty() {
        let mut rec_blocks = Vec::new();
        rec_blocks.push(Block::Paragraph(make_simple_para(
            recipients_title.unwrap_or("Nơi nhận:"),
            font_family,
            12.0,
            true,
            true,
            false,
            FlowAlign::Left,
            pt(8.0),
            pt(2.0),
            0,
            0,
            next_id,
            styles,
        )));
        for r in recipients {
            let item_txt = if r.trim_start().starts_with('-') || r.trim_start().starts_with('•') {
                r.trim().to_string()
            } else {
                format!("- {}", r.trim())
            };
            rec_blocks.push(Block::Paragraph(make_simple_para(
                &item_txt,
                font_family,
                11.0,
                false,
                false,
                false,
                FlowAlign::Left,
                0,
                pt(1.5),
                0,
                0,
                next_id,
                styles,
            )));
        }
        let signer_blocks = signers
            .first()
            .map(|s| build_signer_col(s, next_id))
            .unwrap_or_default();
        let left_w = snap_twip((content_width as f32 * 0.45) as i64);
        let right_w = snap_twip(content_width - left_w);
        return build_borderless_grid_table(
            vec![rec_blocks, signer_blocks],
            vec![left_w, right_w],
            next_id,
            styles,
        );
    }

    // Case 2: Single signer — Right (default in VN documents), Left, or Center
    if signers.len() == 1 {
        let signer_blocks = build_signer_col(&signers[0], next_id);
        match layout {
            SignatureLayout::Left => {
                let left_w = snap_twip((content_width as f32 * 0.52) as i64);
                let right_w = snap_twip(content_width - left_w);
                return build_borderless_grid_table(
                    vec![signer_blocks, Vec::new()],
                    vec![left_w, right_w],
                    next_id,
                    styles,
                );
            }
            SignatureLayout::Center => {
                return build_borderless_grid_table(
                    vec![signer_blocks],
                    vec![snap_twip(content_width)],
                    next_id,
                    styles,
                );
            }
            SignatureLayout::Auto | SignatureLayout::Right | SignatureLayout::Columns => {
                let left_w = snap_twip((content_width as f32 * 0.46) as i64);
                let right_w = snap_twip(content_width - left_w);
                return build_borderless_grid_table(
                    vec![Vec::new(), signer_blocks],
                    vec![left_w, right_w],
                    next_id,
                    styles,
                );
            }
        }
    }

    // Case 3: 2 or more signers — evenly distributed columns fitting exact `content_width`!
    let count = signers.len().max(1);
    let each_w = snap_twip(content_width / count as i64);
    let mut cols = Vec::with_capacity(count);
    let mut widths = Vec::with_capacity(count);
    let mut allocated = 0i64;
    for (idx, s) in signers.iter().enumerate() {
        cols.push(build_signer_col(s, next_id));
        let w = if idx + 1 == count {
            snap_twip((content_width - allocated).max(TWIP))
        } else {
            each_w
        };
        allocated += w;
        widths.push(w);
    }
    build_borderless_grid_table(cols, widths, next_id, styles)
}

fn build_borderless_grid_table(
    col_blocks: Vec<Vec<Block>>,
    col_widths: Vec<i64>,
    next_id: &mut u32,
    styles: &FlowStyles,
) -> FlowTable {
    let table_id = *next_id;
    let row_id = *next_id + 1;
    *next_id += 2;

    let mut cells = Vec::with_capacity(col_blocks.len());
    for mut blocks in col_blocks {
        if blocks.is_empty() {
            let pid = *next_id;
            *next_id += 1;
            let mut p = FlowParagraph {
                id: pid,
                ..FlowParagraph::default()
            };
            p.resolve(styles);
            blocks.push(Block::Paragraph(p));
        }
        let cid = *next_id;
        *next_id += 1;
        cells.push(FlowCell {
            id: cid,
            span: 1,
            margins: [0, 54 * TWIP, 0, 54 * TWIP],
            blocks,
            ..FlowCell::default()
        });
    }

    let total_w: i64 = col_widths.iter().sum();
    let pref_cells: Vec<PreferredWidth> = col_widths.iter().map(|&w| PreferredWidth::Fixed(w)).collect();
    let row = FlowRow {
        id: row_id,
        cant_split: true, // Never tear a signature or header block across a page break!
        cells,
        ..FlowRow::default()
    };

    let mut table = FlowTable {
        id: table_id,
        borders: [Some(None); 6],
        columns: col_widths,
        rows: vec![row],
        fit_to_page: true,
        autofit: Some(AutoFit {
            width: PreferredWidth::Fixed(total_w),
            cells: vec![pref_cells],
            grid_trusted: true,
            grid_given: true,
        }),
        ..FlowTable::default()
    };
    table.resolve_borders();
    table
}

fn is_numeric_or_count_cell(txt: &str) -> bool {
    let t = txt.trim();
    if t.is_empty() {
        return false;
    }
    if t == "-" || t == "–" {
        return true;
    }
    let has_digit = t.chars().any(|c| c.is_ascii_digit());
    if !has_digit {
        return false;
    }
    // Pure formatted numbers / currency (e.g. `02`, `28`, `960.000`, `29.760.000`, `100%`)
    if t.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '%' | ' ' | '-' | '+')) {
        return true;
    }
    // Vietnamese count units (`1 tháng`, `31 người`, `05 trẻ`, `11 lượt`)
    let low = crate::legal::kb::fold_vietnamese(t);
    low.ends_with(" thang")
        || low.ends_with(" nguoi")
        || low.ends_with(" tre")
        || low.ends_with(" luot")
        || low.ends_with(" dong")
}

fn is_currency_amount_cell(txt: &str) -> bool {
    let t = txt.trim();
    t.len() >= 5
        && (t.contains('.') || t.contains(','))
        && t.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | ' ' | '-'))
}

fn is_total_row(row: &[String]) -> bool {
    row.iter().take(2).any(|c| {
        let low = crate::legal::kb::fold_vietnamese(c);
        let tr = low.trim();
        tr.starts_with("tong cong") || tr.starts_with("cong ") || tr == "cong"
    })
}

fn is_group_header_row(row: &[String], col_count: usize) -> bool {
    if col_count < 3 || row.len() < 2 {
        return false;
    }
    let c0 = row[0].trim();
    let c1 = row[1].trim();
    let is_group_key = matches!(c0, "A" | "B" | "C" | "D" | "I" | "II" | "III" | "IV" | "V");
    let rest_empty = row.iter().skip(2).all(|c| c.trim().is_empty());
    is_group_key && !c1.is_empty() && rest_empty
}

#[allow(clippy::too_many_arguments)]
fn build_data_table(
    headers: &[String],
    rows: &[Vec<String>],
    col_widths_pct: &[f32],
    bordered: bool,
    is_admin: bool,
    font_family: &str,
    size_pt: f32,
    content_width: i64,
    next_id: &mut u32,
    styles: &FlowStyles,
) -> FlowTable {
    let col_count = headers
        .len()
        .max(rows.iter().map(|r| r.len()).max().unwrap_or(0))
        .max(1);

    // Compute exact column widths summing cleanly to `content_width` (NEVER overflows page!).
    let widths: Vec<i64> = if col_widths_pct.len() == col_count {
        let sum_pct: f32 = col_widths_pct.iter().copied().filter(|&p| p > 0.0).sum();
        if sum_pct > 0.01 {
            let mut out = Vec::with_capacity(col_count);
            let mut used = 0i64;
            for (idx, &p) in col_widths_pct.iter().enumerate() {
                let w = if idx + 1 == col_count {
                    snap_twip((content_width - used).max(TWIP))
                } else {
                    snap_twip((content_width as f32 * (p.max(0.05) / sum_pct)) as i64)
                };
                used += w;
                out.push(w);
            }
            out
        } else {
            equal_col_widths(col_count, content_width)
        }
    } else {
        equal_col_widths(col_count, content_width)
    };

    let table_id = *next_id;
    *next_id += 1;

    let mut flow_rows = Vec::new();
    let mut autofit_cells = Vec::new();
    let pref_row: Vec<PreferredWidth> = widths.iter().map(|&w| PreferredWidth::Fixed(w)).collect();

    if !headers.is_empty() {
        let rid = *next_id;
        *next_id += 1;
        let mut cells = Vec::with_capacity(col_count);
        for c in 0..col_count {
            let txt = headers.get(c).map(String::as_str).unwrap_or("");
            let p = make_simple_para(
                txt,
                font_family,
                size_pt,
                true,
                false,
                false,
                FlowAlign::Center,
                pt(2.0),
                pt(2.0),
                0,
                0,
                next_id,
                styles,
            );
            let cid = *next_id;
            *next_id += 1;
            cells.push(FlowCell {
                id: cid,
                span: 1,
                margins: [55 * TWIP, 75 * TWIP, 55 * TWIP, 75 * TWIP],
                // NĐ30 / Giao Thủy administrative tables use crisp white headers with black borders.
                shading: (bordered && !is_admin).then_some(Rgb(0xF1F5F9)),
                blocks: vec![Block::Paragraph(p)],
                ..FlowCell::default()
            });
        }
        flow_rows.push(FlowRow {
            id: rid,
            header: true, // Serializes as `w:tblHeader` so headers repeat across page breaks!
            cant_split: true,
            cells,
            ..FlowRow::default()
        });
        autofit_cells.push(pref_row.clone());
    }

    for r in rows {
        let rid = *next_id;
        *next_id += 1;
        let total_row = is_total_row(r);
        let group_row = !total_row && is_group_header_row(r, col_count);

        if group_row {
            let c0_txt = r.first().map(String::as_str).unwrap_or("");
            let c1_txt = r.get(1).map(String::as_str).unwrap_or("");
            let p0 = make_simple_para(
                c0_txt,
                font_family,
                size_pt,
                true,
                false,
                false,
                FlowAlign::Center,
                pt(2.0),
                pt(2.0),
                0,
                0,
                next_id,
                styles,
            );
            let p1 = make_simple_para(
                c1_txt,
                font_family,
                size_pt,
                true,
                false,
                false,
                FlowAlign::Left,
                pt(2.0),
                pt(2.0),
                0,
                0,
                next_id,
                styles,
            );
            let cid0 = *next_id;
            let cid1 = *next_id + 1;
            *next_id += 2;
            let span_rest = (col_count - 1) as u32;
            let rest_w: i64 = widths.iter().skip(1).sum();
            flow_rows.push(FlowRow {
                id: rid,
                cant_split: true,
                cells: vec![
                    FlowCell {
                        id: cid0,
                        span: 1,
                        margins: [50 * TWIP, 75 * TWIP, 50 * TWIP, 75 * TWIP],
                        blocks: vec![Block::Paragraph(p0)],
                        ..FlowCell::default()
                    },
                    FlowCell {
                        id: cid1,
                        span: span_rest,
                        margins: [50 * TWIP, 75 * TWIP, 50 * TWIP, 75 * TWIP],
                        blocks: vec![Block::Paragraph(p1)],
                        ..FlowCell::default()
                    },
                ],
                ..FlowRow::default()
            });
            autofit_cells.push(vec![
                PreferredWidth::Fixed(widths[0]),
                PreferredWidth::Fixed(rest_w),
            ]);
            continue;
        }

        let mut cells = Vec::with_capacity(col_count);
        for c in 0..col_count {
            let txt = r.get(c).map(String::as_str).unwrap_or("");
            let is_tt_col = c == 0 && headers.first().is_some_and(|h| {
                let hl = h.trim().to_ascii_uppercase();
                hl == "TT" || hl == "STT"
            });
            let align = if total_row && c <= 1 && !is_numeric_or_count_cell(txt) {
                FlowAlign::Center
            } else if is_tt_col {
                FlowAlign::Center
            } else if is_currency_amount_cell(txt) {
                FlowAlign::Right
            } else if is_numeric_or_count_cell(txt) {
                FlowAlign::Center
            } else {
                FlowAlign::Left
            };
            let p = make_simple_para(
                txt,
                font_family,
                size_pt,
                total_row,
                false,
                false,
                align,
                pt(2.0),
                pt(2.0),
                0,
                0,
                next_id,
                styles,
            );
            let cid = *next_id;
            *next_id += 1;
            cells.push(FlowCell {
                id: cid,
                span: 1,
                margins: [45 * TWIP, 75 * TWIP, 45 * TWIP, 75 * TWIP],
                blocks: vec![Block::Paragraph(p)],
                ..FlowCell::default()
            });
        }
        flow_rows.push(FlowRow {
            id: rid,
            cant_split: true,
            cells,
            ..FlowRow::default()
        });
        autofit_cells.push(pref_row.clone());
    }

    let thin = FlowBorder {
        width: PT / 2,
        color: if is_admin { Rgb(0) } else { Rgb(0x94A3B8) },
        style: BorderStyle::Single,
        space: 0,
        art: None,
    };
    let borders = if bordered {
        [Some(Some(thin)); 6]
    } else {
        [Some(None); 6]
    };
    let total_w: i64 = widths.iter().sum();

    let mut table = FlowTable {
        id: table_id,
        borders,
        columns: widths,
        rows: flow_rows,
        fit_to_page: true,
        autofit: Some(AutoFit {
            width: PreferredWidth::Fixed(total_w),
            cells: autofit_cells,
            grid_trusted: true,
            grid_given: true,
        }),
        ..FlowTable::default()
    };
    table.resolve_borders();
    table
}

fn equal_col_widths(count: usize, content_width: i64) -> Vec<i64> {
    let each = snap_twip(content_width / count as i64);
    let mut out = Vec::with_capacity(count);
    let mut used = 0i64;
    for i in 0..count {
        let w = if i + 1 == count {
            snap_twip((content_width - used).max(TWIP))
        } else {
            each
        };
        used += w;
        out.push(w);
    }
    out
}

// ---------------------------------------------------------------------------
// 7. P4 Document Quality Gate & Safe Auto-Repair (§12)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QualitySeverity {
    Critical,
    Warning,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityIssue {
    pub severity: QualitySeverity,
    pub code: &'static str,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DocumentQualityReport {
    pub passed: bool,
    pub auto_repaired: Vec<String>,
    pub issues: Vec<QualityIssue>,
    /// Unresolved placeholders / mandatory fields that the user must supplement before signing.
    /// When non-empty, callers must NOT report `"Hoàn thành"` — instead show the checklist.
    pub missing_items: Vec<String>,
}

impl DocumentQualityReport {
    pub fn has_critical(&self) -> bool {
        self.issues
            .iter()
            .any(|i| i.severity == QualitySeverity::Critical)
    }

    pub fn is_complete(&self) -> bool {
        self.passed && !self.has_critical() && self.missing_items.is_empty()
    }

    pub fn warning_messages(&self) -> Vec<String> {
        self.issues.iter().map(|i| i.message.clone()).collect()
    }
}

/// Extracts user-facing unresolved placeholders like `[Họ và tên]`, `[Cơ quan cấp trên...]`, etc.
pub fn extract_unresolved_placeholders(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('[') {
        let after = &rest[start + 1..];
        let Some(end) = after.find(']') else { break };
        let inner = after[..end].trim();
        let full = format!("[{inner}]");
        // Skip internal control markers (handled separately) and tiny numeric indices like [1]
        let is_control = CONTROL_TAGS.iter().any(|t| t.eq_ignore_ascii_case(&full));
        let is_short_index = inner.len() <= 2 && inner.chars().all(|c| c.is_ascii_digit());
        if !inner.is_empty() && !is_control && !is_short_index && !out.contains(&full) {
            out.push(full);
            if out.len() >= 12 {
                break;
            }
        }
        rest = &after[end + 1..];
    }
    out
}

/// Inspects an actual `FlowDocument` after building/editing to detect formatting, structural,
/// marker-leak, table-overflow, and ungrounded-PII issues BEFORE reporting Completed (§12).
pub fn inspect_flow_document_quality(
    flow: &FlowDocument,
    user_prompt: Option<&str>,
    prior_doc_text: Option<&str>,
) -> DocumentQualityReport {
    let mut issues: Vec<QualityIssue> = Vec::new();
    let content_width = (flow.page.size.width - flow.page.left - flow.page.right).max(1);

    let mut prev_heading_norm: Option<String> = None;
    let mut consecutive_blanks = 0usize;
    let mut all_text = String::new();

    for block in &flow.body {
        match block {
            Block::Paragraph(p) => {
                let text = paragraph_plain_text(p);
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    all_text.push_str(trimmed);
                    all_text.push('\n');
                }

                // 1. Leaked internal control markers
                let leaked = find_leaked_control_markers(&text);
                if !leaked.is_empty() {
                    issues.push(QualityIssue {
                        severity: QualitySeverity::Critical,
                        code: "LEAKED_CONTROL_MARKER",
                        message: format!(
                            "Phát hiện cú pháp điều khiển nội bộ bị lộ trong văn bản: {}",
                            leaked.join(", ")
                        ),
                    });
                }

                // 2. Manual space padding (>= 6 consecutive spaces used to fake alignment)
                if text.contains("      ") {
                    issues.push(QualityIssue {
                        severity: QualitySeverity::Warning,
                        code: "MANUAL_SPACE_PADDING",
                        message: "Phát hiện nhiều khoảng trắng liên tiếp dùng để căn chỉnh thủ công.".to_string(),
                    });
                }

                // 3. Excessive consecutive blank paragraphs
                if trimmed.is_empty() {
                    consecutive_blanks += 1;
                    if consecutive_blanks == 4 {
                        issues.push(QualityIssue {
                            severity: QualitySeverity::Warning,
                            code: "EXCESSIVE_BLANK_LINES",
                            message: "Phát hiện quá nhiều dòng trống liên tiếp (>= 4 dòng).".to_string(),
                        });
                    }
                    continue;
                }
                consecutive_blanks = 0;

                // 4. Duplicate consecutive headings
                let is_heading_like = p.runs.iter().all(|r| r.style.bold)
                    && trimmed.chars().count() <= 90
                    && (p.align == FlowAlign::Center || is_doc_title_line(&trimmed.to_uppercase(), trimmed));
                if is_heading_like {
                    let norm = normalize_heading_key(trimmed);
                    if prev_heading_norm.as_deref() == Some(norm.as_str()) {
                        issues.push(QualityIssue {
                            severity: QualitySeverity::Critical,
                            code: "DUPLICATE_CONSECUTIVE_HEADING",
                            message: format!("Phát hiện tiêu đề bị lặp liên tiếp: \"{trimmed}\"."),
                        });
                    }
                    prev_heading_norm = Some(norm);
                } else {
                    prev_heading_norm = None;
                }

                // 5. Over-justified short form fields
                if p.align == FlowAlign::Justify
                    && (detect_form_field(trimmed).is_some() || trimmed.chars().count() < 45)
                {
                    issues.push(QualityIssue {
                        severity: QualitySeverity::Warning,
                        code: "OVER_JUSTIFIED_SHORT_LINE",
                        message: format!(
                            "Đoạn ngắn/trường biểu mẫu đang căn đều hai bên gây nguy cơ giãn chữ: \"{trimmed}\"."
                        ),
                    });
                }
            }
            Block::Table(t) => {
                consecutive_blanks = 0;
                prev_heading_norm = None;

                // 6. Table width overflowing printable page width
                let total_col_w: i64 = t.columns.iter().sum();
                if total_col_w > content_width + PT {
                    issues.push(QualityIssue {
                        severity: QualitySeverity::Critical,
                        code: "TABLE_OVERFLOW",
                        message: format!(
                            "Bảng vượt quá chiều rộng vùng in ({:.1}mm > {:.1}mm).",
                            total_col_w as f64 / MM as f64,
                            content_width as f64 / MM as f64
                        ),
                    });
                }

                // Inspect cells inside tables for leaked markers too
                for row in &t.rows {
                    for cell in &row.cells {
                        for cb in &cell.blocks {
                            if let Block::Paragraph(cp) = cb {
                                let ct = paragraph_plain_text(cp);
                                if !ct.trim().is_empty() {
                                    all_text.push_str(ct.trim());
                                    all_text.push('\n');
                                }
                                let leaked = find_leaked_control_markers(&ct);
                                if !leaked.is_empty() {
                                    issues.push(QualityIssue {
                                        severity: QualitySeverity::Critical,
                                        code: "LEAKED_CONTROL_MARKER",
                                        message: format!(
                                            "Phát hiện cú pháp điều khiển nội bộ bị lộ trong bảng/chữ ký: {}",
                                            leaked.join(", ")
                                        ),
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 7. Grounding check: detect common fabricated personal info when NOT provided by user or prior doc!
    if let Some(prompt) = user_prompt {
        let grounded = format!(
            "{}\n{}",
            crate::legal::kb::fold_vietnamese(prompt),
            crate::legal::kb::fold_vietnamese(prior_doc_text.unwrap_or(""))
        );
        let doc_folded = crate::legal::kb::fold_vietnamese(&all_text);
        for &(fake_pattern, label) in &[
            ("nguyen van a", "họ tên giả \"Nguyễn Văn A\""),
            ("tran van a", "họ tên giả \"Trần Văn A\""),
            ("nguyen thi a", "họ tên giả \"Nguyễn Thị A\""),
            ("0123456789", "số điện thoại/CCCD giả \"0123456789\""),
            ("0987654321", "số điện thoại giả \"0987654321\""),
            ("example@gmail.com", "email giả \"example@gmail.com\""),
            ("nguyenvana@", "email giả \"nguyenvana@...\""),
        ] {
            if doc_folded.contains(fake_pattern) && !grounded.contains(fake_pattern) {
                issues.push(QualityIssue {
                    severity: QualitySeverity::Warning,
                    code: "UNGROUNDED_FABRICATED_INFO",
                    message: format!(
                        "Tài liệu chứa thông tin tự suy đoán ({label}) không có trong yêu cầu của bạn; nên thay bằng placeholder."
                    ),
                });
            }
        }
    }

    // 8. Legal Intelligence Gate: check repealed laws (e.g. 65/2025/QH15 -> 72/2025/QH15),
    //    misplaced NĐ 30/2020/NĐ-CP in substantive `Căn cứ`, and grassroots vs national referendum misuse.
    if let Ok(kb) = crate::legal::kb::global_legal_kb().read() {
        let (legal_findings, _) = crate::legal::rules::inspect_legal_basis_compliance(&all_text, &kb);
        for f in legal_findings {
            match f.rule_id.as_str() {
                "LEG-CITATION-EXPIRED" => issues.push(QualityIssue {
                    severity: QualitySeverity::Critical,
                    code: "EXPIRED_LEGAL_CITATION",
                    message: format!("{} ({})", f.message, f.expected),
                }),
                "LEG-ND30-SUBSTANTIVE-MISUSE" => issues.push(QualityIssue {
                    severity: QualitySeverity::Critical,
                    code: "ND30_SUBSTANTIVE_MISUSE",
                    message: f.message,
                }),
                "LEG-REFERENDUM-SCOPE-MISMATCH" => issues.push(QualityIssue {
                    severity: QualitySeverity::Critical,
                    code: "REFERENDUM_SCOPE_MISMATCH",
                    message: f.message,
                }),
                "LEG-CITATION-UNVERIFIED" => issues.push(QualityIssue {
                    severity: QualitySeverity::Warning,
                    code: "UNVERIFIED_LEGAL_CITATION",
                    message: f.message,
                }),
                _ => {}
            }
        }
    }

    // 9. Unresolved placeholders checklist (never report "Hoàn thành" while mandatory slots remain empty).
    let missing_items = extract_unresolved_placeholders(&all_text);

    // 10. Original content/number preservation check when user requested formatting/standardization.
    if let (Some(prompt), Some(prior)) = (user_prompt, prior_doc_text) {
        let pf = crate::legal::kb::fold_vietnamese(prompt);
        let is_format_only = (pf.contains("chuan hoa") || pf.contains("dinh dang"))
            && !pf.contains("soan moi")
            && !pf.contains("viet moi");
        if is_format_only && !prior.trim().is_empty() {
            let prior_nums: Vec<&str> = prior
                .split(|c: char| !c.is_ascii_digit() && c != '/' && c != '.')
                .filter(|tok| tok.len() >= 4 && tok.chars().filter(|c| c.is_ascii_digit()).count() >= 3)
                .take(12)
                .collect();
            let lost: Vec<&str> = prior_nums
                .into_iter()
                .filter(|num| !all_text.contains(*num))
                .collect();
            if !lost.is_empty() {
                issues.push(QualityIssue {
                    severity: QualitySeverity::Critical,
                    code: "LOST_ORIGINAL_NUMBERS",
                    message: format!(
                        "Chuẩn hóa định dạng làm thất lạc số liệu gốc: {}.",
                        lost.join(", ")
                    ),
                });
            }
        }
    }

    let passed = !issues.iter().any(|i| i.severity == QualitySeverity::Critical);
    DocumentQualityReport {
        passed,
        auto_repaired: Vec::new(),
        issues,
        missing_items,
    }
}

/// Safely auto-repairs deterministic quality defects directly on `blocks` and `page_setup`,
/// then runs [`inspect_flow_document_quality`] to verify the resulting document passes!
pub fn repair_blocks_and_verify(
    blocks: &mut Vec<Block>,
    page_setup: &PageSetup,
    styles: &FlowStyles,
    user_prompt: Option<&str>,
    prior_doc_text: Option<&str>,
) -> DocumentQualityReport {
    let mut repaired: Vec<String> = Vec::new();
    let content_width = (page_setup.size.width - page_setup.left - page_setup.right).max(4_500_000);

    // 1. Clean leaked control markers & space-padding in paragraphs and table cells,
    //    fix over-justified short form fields, clamp overflowing tables, deduplicate consecutive headings.
    let mut out_blocks: Vec<Block> = Vec::with_capacity(blocks.len());
    let mut prev_heading_norm: Option<String> = None;
    let mut blank_run = 0usize;

    for mut blk in blocks.drain(..) {
        match &mut blk {
            Block::Paragraph(p) => {
                let mut had_marker = false;
                let mut had_space_pad = false;
                for run in &mut p.runs {
                    if let FlowRunKind::Text(t) = &mut run.kind {
                        if !find_leaked_control_markers(t).is_empty() {
                            *t = strip_all_control_markers(t);
                            had_marker = true;
                        }
                        if t.contains("      ") {
                            *t = collapse_excess_spaces(t);
                            had_space_pad = true;
                        }
                    }
                }
                if had_marker {
                    repaired.push("Đã gỡ bỏ cú pháp điều khiển nội bộ bị lộ".to_string());
                }
                if had_space_pad {
                    repaired.push("Đã chuẩn hóa khoảng trắng căn chỉnh thủ công".to_string());
                }

                let text = paragraph_plain_text(p);
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    if p.runs.iter().any(|r| matches!(r.kind, FlowRunKind::PageBreak)) {
                        blank_run = 0;
                        out_blocks.push(blk);
                        continue;
                    }
                    blank_run += 1;
                    if blank_run >= 3 {
                        repaired.push("Đã loại bỏ dòng trống dư thừa".to_string());
                        continue;
                    }
                    out_blocks.push(blk);
                    continue;
                }
                blank_run = 0;

                // Deduplicate consecutive identical headings
                let is_heading_like = p.runs.iter().all(|r| r.style.bold)
                    && trimmed.chars().count() <= 90
                    && (p.align == FlowAlign::Center || is_doc_title_line(&trimmed.to_uppercase(), trimmed));
                if is_heading_like {
                    let norm = normalize_heading_key(trimmed);
                    if prev_heading_norm.as_deref() == Some(norm.as_str()) {
                        repaired.push(format!("Đã loại bỏ tiêu đề bị lặp: \"{trimmed}\""));
                        continue;
                    }
                    prev_heading_norm = Some(norm);
                } else {
                    prev_heading_norm = None;
                }

                // Fix over-justified short form fields -> FlowAlign::Left
                if p.align == FlowAlign::Justify
                    && (detect_form_field(trimmed).is_some() || trimmed.chars().count() < 45)
                {
                    p.direct.align = Some(FlowAlign::Left);
                    p.resolve(styles);
                    repaired.push("Đã chuyển trường ngắn/biểu mẫu về căn trái để tránh giãn chữ".to_string());
                }

                out_blocks.push(blk);
            }
            Block::Table(t) => {
                blank_run = 0;
                prev_heading_norm = None;

                // Clamp overflowing table columns proportionally into `content_width`
                let total_w: i64 = t.columns.iter().sum();
                if total_w > content_width + PT && total_w > 0 {
                    let scale = content_width as f64 / total_w as f64;
                    let mut used = 0i64;
                    let n = t.columns.len();
                    for (i, w) in t.columns.iter_mut().enumerate() {
                        *w = if i + 1 == n {
                            snap_twip((content_width - used).max(TWIP))
                        } else {
                            snap_twip((*w as f64 * scale) as i64).max(TWIP)
                        };
                        used += *w;
                    }
                    if let Some(af) = &mut t.autofit {
                        af.width = PreferredWidth::Fixed(t.columns.iter().sum());
                        for row_cells in &mut af.cells {
                            for (i, cw) in row_cells.iter_mut().enumerate() {
                                if let Some(&col_w) = t.columns.get(i) {
                                    *cw = PreferredWidth::Fixed(col_w);
                                }
                            }
                        }
                    }
                    repaired.push("Đã tự động co chiều rộng bảng về trong vùng in trang".to_string());
                }

                // Clean any leaked markers inside table cells
                for row in &mut t.rows {
                    for cell in &mut row.cells {
                        for cb in &mut cell.blocks {
                            if let Block::Paragraph(cp) = cb {
                                for run in &mut cp.runs {
                                    if let FlowRunKind::Text(txt) = &mut run.kind
                                        && !find_leaked_control_markers(txt).is_empty()
                                    {
                                        *txt = strip_all_control_markers(txt);
                                        repaired.push("Đã gỡ cú pháp nội bộ trong ô bảng/chữ ký".to_string());
                                    }
                                }
                            }
                        }
                    }
                }
                out_blocks.push(blk);
            }
        }
    }

    *blocks = out_blocks;
    repaired.sort();
    repaired.dedup();

    // Run final verification on the repaired blocks via a lightweight FlowDocument view.
    let probe = FlowDocument {
        page: page_setup.clone(),
        body: blocks.clone(),
        styles: Arc::new(styles.clone()),
        ..FlowDocument::default()
    };
    let mut report = inspect_flow_document_quality(&probe, user_prompt, prior_doc_text);
    report.auto_repaired = repaired;
    report
}

fn paragraph_plain_text(p: &FlowParagraph) -> String {
    let mut out = String::new();
    for r in &p.runs {
        if let FlowRunKind::Text(t) = &r.kind {
            out.push_str(t);
        }
    }
    out
}

/// Flattens a [`StructuredDocument`] to clean plain preview text (for smooth progressive typing preview).
pub fn structured_doc_plain_preview(doc: &StructuredDocument) -> String {
    let mut lines = Vec::new();
    for b in &doc.blocks {
        match b {
            DocBlock::NationalHeader {
                parent_org,
                issuing_org,
                doc_number,
                dispatch_subject,
                motto_top,
                motto_bottom,
                date_location,
            } => {
                if let Some(p) = parent_org {
                    lines.push(p.clone());
                }
                if let Some(o) = issuing_org {
                    lines.push(o.clone());
                }
                if let Some(n) = doc_number {
                    lines.push(n.clone());
                }
                if let Some(s) = dispatch_subject {
                    lines.push(s.clone());
                }
                lines.push(motto_top.clone());
                lines.push(motto_bottom.clone());
                if let Some(d) = date_location {
                    lines.push(d.clone());
                }
            }
            DocBlock::DateLocation { text, .. } => lines.push(text.clone()),
            DocBlock::Heading { text, subtitle, .. } => {
                lines.push(text.clone());
                if let Some(s) = subtitle {
                    lines.push(s.clone());
                }
            }
            DocBlock::Paragraph { runs, .. } => lines.push(runs_plain_text(runs)),
            DocBlock::FormField { label, value, .. } => lines.push(format!("{label}: {value}")),
            DocBlock::List { ordered, items } => {
                for (i, it) in items.iter().enumerate() {
                    let pfx = if *ordered { format!("{}. ", i + 1) } else { "• ".to_string() };
                    lines.push(format!("{pfx}{}", runs_plain_text(&it.runs)));
                }
            }
            DocBlock::Table { headers, rows, .. } => {
                if !headers.is_empty() {
                    lines.push(headers.join(" | "));
                }
                for r in rows {
                    lines.push(r.join(" | "));
                }
            }
            DocBlock::SignatureBlock { signers, .. } => {
                for s in signers {
                    if let Some(d) = &s.date_location {
                        lines.push(d.clone());
                    }
                    if !s.role.is_empty() {
                        lines.push(s.role.clone());
                    }
                    if let Some(i) = &s.instruction {
                        lines.push(i.clone());
                    }
                    if let Some(n) = &s.name {
                        lines.push(n.clone());
                    }
                }
            }
            DocBlock::Addressees { label, recipients } => {
                lines.push(label.clone());
                for r in recipients {
                    lines.push(format!("- {r}"));
                }
            }
            DocBlock::AppendixSection { label, title, ref_line, .. } => {
                lines.push(label.clone());
                if !title.is_empty() {
                    lines.push(title.clone());
                }
                if let Some(rl) = ref_line {
                    lines.push(rl.clone());
                }
            }
            DocBlock::HorizontalRule | DocBlock::PageBreak => {}
        }
    }
    lines.join("\n")
}
