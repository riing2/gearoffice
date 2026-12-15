// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! Versioned Administrative Formatting & Legal Review Engine (`upgrade.md` §16 & §19).
//!
//! Architecture:
//! - Rules are versioned by regulatory profile (`FormattingRuleSet`, default `nd30-2020-pl1`
//!   referencing Nghị định 30/2020/NĐ-CP Phụ lục I) so future Vietnamese decrees can plug in
//!   cleanly without rewriting the engine.
//! - Classifies document type (`VanBanHanhChinh`, `VanBanQppl`, `DonTuCaNhan`, `HopDong`,
//!   `BieuMauHanhChinh`, `VanBanThongThuong`) so state-agency rules are NEVER applied
//!   mechanically to personal petitions, civil contracts, or casual documents.
//! - Directly inspects `ibis_doc_model::flow::FlowDocument` (`page`, `body`, runs, fonts, sizes)
//!   and verifies every cited legal symbol against [`LegalKnowledgeBase`].
//! - Safe Auto-Fix (`autofix_administrative_formatting`): repairs ONLY quantitative layout/font
//!   violations (A4 size, margins, Times New Roman) in one atomic Undo step — NEVER mutates
//!   legal clauses, numbers, dates, or signer lines.

use ibis_doc_model::flow::{Block, FlowDocument, FlowRunKind};
use ibis_doc_model::flow_command::{FlowCommand, FlowPos, RunChange};
use ibis_doc_model::{Command, EmuSize};
use serde_json::{Value, json};

use crate::edit::{edited, execute};
use crate::error::ToolError;
use crate::legal::kb::{
    CitationVerification, EffectiveStatus, LegalKnowledgeBase, extract_citations_from_text,
    fold_vietnamese,
};
use crate::privacy::scan_and_redact;
use crate::service::Service;
use crate::tools_docx::{body_paragraphs, flow_of};

const EMU_PER_MM: f64 = 36_000.0;

/// Document classification governing which rule families apply (`upgrade.md` §16).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentCategory {
    VanBanHanhChinh,
    VanBanQppl,
    DonTuCaNhan,
    HopDong,
    BieuMauHanhChinh,
    VanBanThongThuong,
}

impl DocumentCategory {
    pub fn as_code(self) -> &'static str {
        match self {
            Self::VanBanHanhChinh => "van_ban_hanh_chinh",
            Self::VanBanQppl => "van_ban_qppl",
            Self::DonTuCaNhan => "don_tu_ca_nhan",
            Self::HopDong => "hop_dong",
            Self::BieuMauHanhChinh => "bieu_mau_hanh_chinh",
            Self::VanBanThongThuong => "van_ban_thong_thuong",
        }
    }

    pub fn label_vi(self) -> &'static str {
        match self {
            Self::VanBanHanhChinh => "Văn bản hành chính",
            Self::VanBanQppl => "Văn bản quy phạm pháp luật",
            Self::DonTuCaNhan => "Đơn từ cá nhân",
            Self::HopDong => "Hợp đồng dân sự / thương mại",
            Self::BieuMauHanhChinh => "Biểu mẫu hành chính",
            Self::VanBanThongThuong => "Văn bản thông thường",
        }
    }

    pub fn requires_state_admin_structure(self) -> bool {
        matches!(self, Self::VanBanHanhChinh | Self::VanBanQppl)
    }
}

/// Versioned formatting rule profile (`upgrade.md` §16 — extensible for future decrees).
#[derive(Clone, Debug)]
pub struct FormattingRuleSet {
    pub id: String,
    pub legal_basis: String,
    pub paper_width_mm: f64,
    pub paper_height_mm: f64,
    pub paper_tolerance_mm: f64,
    pub margin_top_mm: (f64, f64),
    pub margin_bottom_mm: (f64, f64),
    pub margin_left_mm: (f64, f64),
    pub margin_right_mm: (f64, f64),
    pub standard_margins_mm: (f64, f64, f64, f64),
    pub required_font_family: String,
    pub body_size_pt_range: (f64, f64),
}

impl FormattingRuleSet {
    /// Baseline profile per Nghị định 30/2020/NĐ-CP Phụ lục I (effective 05/03/2020).
    pub fn nd30_2020_pl1() -> Self {
        Self {
            id: "nd30-2020-pl1".into(),
            legal_basis: "Nghị định 30/2020/NĐ-CP (Phụ lục I)".into(),
            paper_width_mm: 210.0,
            paper_height_mm: 297.0,
            paper_tolerance_mm: 2.5,
            margin_top_mm: (20.0, 25.0),
            margin_bottom_mm: (20.0, 25.0),
            margin_left_mm: (30.0, 35.0),
            margin_right_mm: (15.0, 20.0),
            standard_margins_mm: (20.0, 20.0, 30.0, 20.0),
            required_font_family: "Times New Roman".into(),
            body_size_pt_range: (13.0, 14.0),
        }
    }

    pub fn by_id(id: &str) -> Self {
        match id.trim() {
            "nd30-2020-pl1" | "" => Self::nd30_2020_pl1(),
            _ => Self::nd30_2020_pl1(),
        }
    }
}

/// Severity classification of every legal / formatting check (`upgrade.md` §16 & §19).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindingSeverity {
    Error,
    Warning,
    Suggestion,
    Verified,
    Unverified,
}

impl FindingSeverity {
    pub fn as_code(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Suggestion => "suggestion",
            Self::Verified => "verified",
            Self::Unverified => "unverified",
        }
    }

    pub fn label_vi(self) -> &'static str {
        match self {
            Self::Error => "Lỗi",
            Self::Warning => "Cảnh báo",
            Self::Suggestion => "Gợi ý",
            Self::Verified => "Đã xác minh",
            Self::Unverified => "Chưa xác minh",
        }
    }
}

/// Single traceable review finding with exact rule provenance (`upgrade.md` §16).
#[derive(Clone, Debug)]
pub struct ReviewFinding {
    pub rule_id: String,
    pub rule_source: String,
    pub severity: FindingSeverity,
    pub category: String,
    pub message: String,
    pub expected: String,
    pub actual: String,
    pub location: String,
    pub auto_fix_supported: bool,
}

impl ReviewFinding {
    pub fn to_json(&self) -> Value {
        json!({
            "rule_id": self.rule_id,
            "rule_source": self.rule_source,
            "severity": self.severity.as_code(),
            "severity_label": self.severity.label_vi(),
            "category": self.category,
            "message": self.message,
            "expected": self.expected,
            "actual": self.actual,
            "location": self.location,
            "auto_fix_supported": self.auto_fix_supported,
        })
    }
}

/// Complete structured report produced by [`review_flow_document`].
#[derive(Clone, Debug)]
pub struct DocumentReviewReport {
    pub category: DocumentCategory,
    pub rule_set_id: String,
    pub rule_set_basis: String,
    pub findings: Vec<ReviewFinding>,
    pub citations: Vec<CitationVerification>,
    pub has_autofixable_issues: bool,
    pub error_count: usize,
    pub warning_count: usize,
    pub unverified_count: usize,
    pub verified_count: usize,
    pub pii_summary: Value,
}

impl DocumentReviewReport {
    pub fn to_json(&self) -> Value {
        json!({
            "document_category": self.category.as_code(),
            "document_category_label": self.category.label_vi(),
            "rule_set_id": self.rule_set_id,
            "rule_set_basis": self.rule_set_basis,
            "error_count": self.error_count,
            "warning_count": self.warning_count,
            "unverified_count": self.unverified_count,
            "verified_count": self.verified_count,
            "has_autofixable_issues": self.has_autofixable_issues,
            "findings": self.findings.iter().map(ReviewFinding::to_json).collect::<Vec<_>>(),
            "citations": self.citations.iter().map(CitationVerification::to_json).collect::<Vec<_>>(),
            "pii_security": self.pii_summary,
        })
    }
}

/// Classifies a Vietnamese document from its body text so rules fit the true document genre.
pub fn classify_document(full_text: &str) -> DocumentCategory {
    let f = fold_vietnamese(full_text);
    // Personal petitions first (they often contain "Cộng hòa xã hội chủ nghĩa Việt Nam" too!).
    for kw in [
        "don khieu nai",
        "don to cao",
        "don de nghi",
        "don xin xac nhan",
        "don xin nghi phep",
        "don xin viec",
        "don kien nghi",
        "nguoi lam don",
        "nguoi khieu nai",
        "nguoi to cao",
    ] {
        if f.contains(kw) {
            return DocumentCategory::DonTuCaNhan;
        }
    }
    if f.contains("hop dong") && (f.contains("ben a") || f.contains("ben b")) {
        return DocumentCategory::HopDong;
    }
    if f.contains("to khai") || f.contains("bieu mau") {
        return DocumentCategory::BieuMauHanhChinh;
    }
    // Official state administrative documents
    let admin_signals = [
        "uy ban nhan dan",
        "bo truong",
        "so:",
        "noi nhan:",
        "quyet dinh",
        "cong van",
        "to trinh",
        "thong bao",
        "ke hoach",
        "bao cao",
        "giay moi",
        "bien ban",
        "cong dien",
        "phieu chuyen",
    ];
    let hit_count = admin_signals.iter().filter(|k| f.contains(**k)).count();
    if f.contains("van ban quy pham phap luat") || (f.contains("nghi dinh") && f.contains("chinh phu") && f.contains("dieu 1.")) {
        return DocumentCategory::VanBanQppl;
    }
    if hit_count >= 2 || (f.contains("cong hoa xa hoi chu nghia viet nam") && (f.contains("so:") || f.contains("noi nhan"))) {
        return DocumentCategory::VanBanHanhChinh;
    }
    DocumentCategory::VanBanThongThuong
}

fn collect_all_text(flow: &FlowDocument) -> String {
    let mut parts = Vec::new();
    for block in &flow.body {
        match block {
            Block::Paragraph(p) => parts.push(p.text()),
            Block::Table(tb) => {
                for row in &tb.rows {
                    for cell in &row.cells {
                        for b in &cell.blocks {
                            if let Block::Paragraph(p) = b {
                                parts.push(p.text());
                            }
                        }
                    }
                }
            }
        }
    }
    parts.join("\n")
}

/// Reusable Legal Intelligence validator shared by both [`review_flow_document`] and the
/// pre-render [`crate::structured_doc::DocumentQualityReport`] Quality Gate.
///
/// Checks:
/// 1. Effective status of every legal symbol against [`LegalKnowledgeBase`] (catches repealed laws
///    like `65/2025/QH15` → `72/2025/QH15`).
/// 2. Misplaced `Nghị định 30/2020/NĐ-CP` inside substantive `Căn cứ ...` lines of non-clerical docs.
/// 3. Scope confusion between grassroots consultation (`lấy ý kiến Nhân dân` — Luật 10/2022/QH15)
///    and national referendum (`trưng cầu ý dân` — Luật 96/2015/QH13).
pub fn inspect_legal_basis_compliance(
    full_text: &str,
    kb: &LegalKnowledgeBase,
) -> (Vec<ReviewFinding>, Vec<CitationVerification>) {
    let mut findings = Vec::new();
    let mut citations = Vec::new();
    let folded_full = fold_vietnamese(full_text);

    // Determine clerical topic ONLY from non-"Căn cứ" lines (title/subject/body),
    // because the title of Nghị định 30/2020/NĐ-CP itself contains "về công tác văn thư"!
    let non_basis_folded = full_text
        .lines()
        .map(str::trim)
        .filter(|line| !fold_vietnamese(line).starts_with("can cu"))
        .map(fold_vietnamese)
        .collect::<Vec<_>>()
        .join("\n");

    let is_clerical_topic = non_basis_folded.contains("cong tac van thu")
        || non_basis_folded.contains("the thuc van ban")
        || non_basis_folded.contains("quan ly van ban di")
        || non_basis_folded.contains("luu tru ho so");

    let is_local_level_context = folded_full.contains("uy ban nhan dan")
        || folded_full.contains("ubnd")
        || folded_full.contains("hdnd")
        || folded_full.contains("hoi dong nhan dan")
        || folded_full.contains("tai xa ")
        || folded_full.contains("xa giao thuy")
        || folded_full.contains("phuong ")
        || folded_full.contains("lay y kien nhan dan")
        || folded_full.contains("phuong an xay dung")
        || folded_full.contains("cong trinh");

    // Check individual `Căn cứ ...` lines for formatting-only NĐ30 misuse.
    let mut nd30_in_substantive_basis = false;
    for line in full_text.lines() {
        let lf = fold_vietnamese(line.trim());
        if lf.starts_with("can cu")
            && (lf.contains("30/2020/nd-cp") || lf.contains("nghi dinh 30/2020") || lf.contains("nghi dinh so 30/2020"))
            && !is_clerical_topic
        {
            nd30_in_substantive_basis = true;
            break;
        }
    }
    if nd30_in_substantive_basis {
        findings.push(ReviewFinding {
            rule_id: "LEG-ND30-SUBSTANTIVE-MISUSE".into(),
            rule_source: "Nghị định 30/2020/NĐ-CP (chỉ áp dụng cho thể thức & công tác văn thư)".into(),
            severity: FindingSeverity::Error,
            category: "Căn cứ pháp lý".into(),
            message: "Nghị định 30/2020/NĐ-CP chỉ dùng để quy định thể thức và kỹ thuật trình bày văn bản, KHÔNG đưa vào phần \"Căn cứ ...\" nội dung chuyên môn của văn bản không thuộc lĩnh vực văn thư, lưu trữ.".into(),
            expected: "Loại bỏ Nghị định 30/2020/NĐ-CP khỏi phần Căn cứ nội dung; chỉ giữ các văn bản luật chuyên ngành còn hiệu lực.".into(),
            actual: "Trích dẫn 30/2020/NĐ-CP trong dòng Căn cứ nội dung".into(),
            location: "Phần Căn cứ pháp lý".into(),
            auto_fix_supported: false,
        });
    }

    // Check confusion between grassroots consultation and national referendum.
    let mentions_referendum = folded_full.contains("trung cau y dan")
        || folded_full.contains("96/2015/qh13");
    if mentions_referendum && is_local_level_context {
        findings.push(ReviewFinding {
            rule_id: "LEG-REFERENDUM-SCOPE-MISMATCH".into(),
            rule_source: "Luật Thực hiện dân chủ ở cơ sở 10/2022/QH15 & Luật Trưng cầu ý dân 96/2015/QH13".into(),
            severity: FindingSeverity::Error,
            category: "Căn cứ pháp lý".into(),
            message: "Nhầm lẫn phạm vi pháp lý: \"Trưng cầu ý dân\" (Luật 96/2015/QH13) chỉ thuộc thẩm quyền Quốc hội trên phạm vi cả nước. Ở cấp xã/địa phương phải dùng \"lấy ý kiến Nhân dân ở cơ sở\" theo Luật Thực hiện dân chủ ở cơ sở số 10/2022/QH15.".into(),
            expected: "Dùng thuật ngữ \"lấy ý kiến Nhân dân\" và căn cứ Luật Thực hiện dân chủ ở cơ sở số 10/2022/QH15.".into(),
            actual: "Sử dụng \"trưng cầu ý dân\" / Luật 96/2015/QH13 trong văn bản địa phương".into(),
            location: "Nội dung / Căn cứ pháp lý".into(),
            auto_fix_supported: false,
        });
    }

    let cited_symbols = extract_citations_from_text(full_text);
    for sym in cited_symbols {
        let ver = kb.verify_citation(&sym);
        match ver.status {
            EffectiveStatus::HetHieuLuc => {
                findings.push(ReviewFinding {
                    rule_id: "LEG-CITATION-EXPIRED".into(),
                    rule_source: "Kho tri thức pháp luật Việt Nam".into(),
                    severity: FindingSeverity::Error,
                    category: "Căn cứ pháp lý".into(),
                    message: ver.message.clone(),
                    expected: ver
                        .document
                        .as_ref()
                        .filter(|d| !d.van_ban_thay_the.is_empty())
                        .map(|d| format!("Thay bằng: {}", d.van_ban_thay_the.join(", ")))
                        .unwrap_or_else(|| "Văn bản còn hiệu lực".into()),
                    actual: format!("{sym} (Hết hiệu lực)"),
                    location: "Căn cứ pháp lý trong văn bản".into(),
                    auto_fix_supported: false,
                });
            }
            EffectiveStatus::SuaDoiBoSung => {
                findings.push(ReviewFinding {
                    rule_id: "LEG-CITATION-AMENDED".into(),
                    rule_source: "Kho tri thức pháp luật Việt Nam".into(),
                    severity: FindingSeverity::Warning,
                    category: "Căn cứ pháp lý".into(),
                    message: ver.message.clone(),
                    expected: "Ghi chú thêm văn bản sửa đổi, bổ sung nếu cần thiết".into(),
                    actual: format!("{sym} (Đã được sửa đổi, bổ sung)"),
                    location: "Căn cứ pháp lý trong văn bản".into(),
                    auto_fix_supported: false,
                });
            }
            EffectiveStatus::ConHieuLuc => {
                findings.push(ReviewFinding {
                    rule_id: "LEG-CITATION-VERIFIED".into(),
                    rule_source: "Kho tri thức pháp luật Việt Nam".into(),
                    severity: FindingSeverity::Verified,
                    category: "Căn cứ pháp lý".into(),
                    message: ver.message.clone(),
                    expected: "Văn bản còn hiệu lực".into(),
                    actual: format!("{sym} (Còn hiệu lực)"),
                    location: "Căn cứ pháp lý trong văn bản".into(),
                    auto_fix_supported: false,
                });
            }
            _ => {
                findings.push(ReviewFinding {
                    rule_id: "LEG-CITATION-UNVERIFIED".into(),
                    rule_source: "Kho tri thức pháp luật Việt Nam".into(),
                    severity: FindingSeverity::Unverified,
                    category: "Căn cứ pháp lý".into(),
                    message: ver.message.clone(),
                    expected: "Xác minh từ nguồn chính thống (vbpl.vn / vanban.chinhphu.vn)".into(),
                    actual: format!("{sym} (Chưa xác minh)"),
                    location: "Căn cứ pháp lý trong văn bản".into(),
                    auto_fix_supported: false,
                });
            }
        }
        citations.push(ver);
    }

    (findings, citations)
}

/// Performs a comprehensive local Rust legal & formatting review directly over `FlowDocument`.
pub fn review_flow_document(
    flow: &FlowDocument,
    kb: &LegalKnowledgeBase,
    rule_set: &FormattingRuleSet,
    category_override: Option<DocumentCategory>,
) -> DocumentReviewReport {
    let full_text = collect_all_text(flow);
    let category = category_override.unwrap_or_else(|| classify_document(&full_text));
    let mut findings = Vec::new();

    // 1. Quantitative Page Size & Margin Checks (A4 + margins per rule_set).
    let w_mm = (flow.page.size.width as f64 / EMU_PER_MM * 10.0).round() / 10.0;
    let h_mm = (flow.page.size.height as f64 / EMU_PER_MM * 10.0).round() / 10.0;
    let (short_mm, long_mm) = if w_mm <= h_mm { (w_mm, h_mm) } else { (h_mm, w_mm) };
    let is_a4 = (short_mm - rule_set.paper_width_mm).abs() <= rule_set.paper_tolerance_mm
        && (long_mm - rule_set.paper_height_mm).abs() <= rule_set.paper_tolerance_mm;

    if !is_a4 {
        let sev = if category.requires_state_admin_structure() {
            FindingSeverity::Error
        } else {
            FindingSeverity::Suggestion
        };
        findings.push(ReviewFinding {
            rule_id: "FMT-A4-SIZE".into(),
            rule_source: rule_set.legal_basis.clone(),
            severity: sev,
            category: "Khổ giấy".into(),
            message: format!("Khổ trang hiện tại là {w_mm}×{h_mm} mm, chưa đúng khổ A4 chuẩn (210×297 mm)."),
            expected: "A4 (210 × 297 mm)".into(),
            actual: format!("{w_mm} × {h_mm} mm"),
            location: "Thiết lập trang (Page Setup)".into(),
            auto_fix_supported: true,
        });
    } else if category.requires_state_admin_structure() {
        findings.push(ReviewFinding {
            rule_id: "FMT-A4-SIZE".into(),
            rule_source: rule_set.legal_basis.clone(),
            severity: FindingSeverity::Verified,
            category: "Khổ giấy".into(),
            message: "Khổ trang đạt chuẩn A4 (210 × 297 mm).".into(),
            expected: "A4 (210 × 297 mm)".into(),
            actual: format!("{w_mm} × {h_mm} mm"),
            location: "Thiết lập trang".into(),
            auto_fix_supported: false,
        });
    }

    let mt = (flow.page.top as f64 / EMU_PER_MM * 10.0).round() / 10.0;
    let mb = (flow.page.bottom as f64 / EMU_PER_MM * 10.0).round() / 10.0;
    let ml = (flow.page.left as f64 / EMU_PER_MM * 10.0).round() / 10.0;
    let mr = (flow.page.right as f64 / EMU_PER_MM * 10.0).round() / 10.0;

    if category.requires_state_admin_structure() {
        for (rule_id, label, actual, (min_mm, max_mm)) in [
            ("FMT-MARGIN-TOP", "Lề trên", mt, rule_set.margin_top_mm),
            ("FMT-MARGIN-BOTTOM", "Lề dưới", mb, rule_set.margin_bottom_mm),
            ("FMT-MARGIN-LEFT", "Lề trái", ml, rule_set.margin_left_mm),
            ("FMT-MARGIN-RIGHT", "Lề phải", mr, rule_set.margin_right_mm),
        ] {
            if actual < min_mm - 0.5 || actual > max_mm + 0.5 {
                findings.push(ReviewFinding {
                    rule_id: rule_id.into(),
                    rule_source: rule_set.legal_basis.clone(),
                    severity: FindingSeverity::Error,
                    category: "Định lề trang".into(),
                    message: format!("{label} hiện tại là {actual} mm, nằm ngoài khoảng chuẩn {min_mm}–{max_mm} mm."),
                    expected: format!("{min_mm}–{max_mm} mm"),
                    actual: format!("{actual} mm"),
                    location: "Thiết lập trang (Margins)".into(),
                    auto_fix_supported: true,
                });
            }
        }
    }

    // 2. Quantitative Font Family & Body Font Size Checks on real FlowDocument runs.
    let mut total_text_runs = 0usize;
    let mut non_tnr_runs = 0usize;
    let mut sample_wrong_fonts: Vec<String> = Vec::new();
    let mut out_of_range_size_runs = 0usize;
    let mut sample_sizes: Vec<f64> = Vec::new();

    for p in body_paragraphs(flow) {
        for r in &p.runs {
            if let FlowRunKind::Text(t) = &r.kind
                && !t.trim().is_empty()
            {
                total_text_runs += 1;
                let font_name = r.style.font.as_deref().unwrap_or("(mặc định)");
                if !font_name.eq_ignore_ascii_case(&rule_set.required_font_family) {
                    non_tnr_runs += 1;
                    if sample_wrong_fonts.len() < 3 && !sample_wrong_fonts.iter().any(|s| s == font_name) {
                        sample_wrong_fonts.push(font_name.to_string());
                    }
                }
                let pt = r.style.size as f64 / 100.0;
                if pt > 0.0 && (pt < rule_set.body_size_pt_range.0 - 1.1 || pt > rule_set.body_size_pt_range.1 + 1.1) {
                    out_of_range_size_runs += 1;
                    if sample_sizes.len() < 3 && !sample_sizes.contains(&pt) {
                        sample_sizes.push(pt);
                    }
                }
            }
        }
    }

    if total_text_runs > 0 && category.requires_state_admin_structure() {
        if non_tnr_runs > 0 {
            findings.push(ReviewFinding {
                rule_id: "FMT-FONT-FAMILY".into(),
                rule_source: rule_set.legal_basis.clone(),
                severity: FindingSeverity::Error,
                category: "Phông chữ".into(),
                message: format!(
                    "Phát hiện {non_tnr_runs}/{total_text_runs} đoạn/cụm chữ chưa sử dụng phông chuẩn {} ({}).",
                    rule_set.required_font_family,
                    sample_wrong_fonts.join(", ")
                ),
                expected: format!("{} (Unicode TCVN 6909:2001)", rule_set.required_font_family),
                actual: sample_wrong_fonts.join(", "),
                location: "Nội dung văn bản".into(),
                auto_fix_supported: true,
            });
        } else {
            findings.push(ReviewFinding {
                rule_id: "FMT-FONT-FAMILY".into(),
                rule_source: rule_set.legal_basis.clone(),
                severity: FindingSeverity::Verified,
                category: "Phông chữ".into(),
                message: format!("Toàn bộ văn bản sử dụng đúng phông {}.", rule_set.required_font_family),
                expected: rule_set.required_font_family.clone(),
                actual: rule_set.required_font_family.clone(),
                location: "Nội dung văn bản".into(),
                auto_fix_supported: false,
            });
        }

        if out_of_range_size_runs > 0 {
            findings.push(ReviewFinding {
                rule_id: "FMT-FONT-SIZE".into(),
                rule_source: rule_set.legal_basis.clone(),
                severity: FindingSeverity::Warning,
                category: "Cỡ chữ".into(),
                message: format!(
                    "Có {out_of_range_size_runs} đoạn/cụm chữ có cỡ chữ ngoài khoảng phổ biến 13–14 pt (ghi nhận: {:?} pt). Kiểm tra lại nếu không phải tiêu đề/ghi chú.",
                    sample_sizes
                ),
                expected: "13–14 pt (nội dung chính)".into(),
                actual: format!("{sample_sizes:?} pt"),
                location: "Nội dung văn bản".into(),
                auto_fix_supported: false,
            });
        }
    }

    // 3. Mandatory Administrative Structural Elements (ONLY for state administrative documents!).
    let folded = fold_vietnamese(&full_text);
    if category.requires_state_admin_structure() && !full_text.trim().is_empty() {
        if !folded.contains("cong hoa xa hoi chu nghia viet nam")
            || !folded.contains("doc lap - tu do - hanh phuc")
        {
            findings.push(ReviewFinding {
                rule_id: "ADM-QUOC-HIEU".into(),
                rule_source: rule_set.legal_basis.clone(),
                severity: FindingSeverity::Error,
                category: "Thể thức văn bản".into(),
                message: "Thiếu hoặc sai chính tả Quốc hiệu và Tiêu ngữ (\"CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM / Độc lập - Tự do - Hạnh phúc\").".into(),
                expected: "Quốc hiệu + Tiêu ngữ đầy đủ".into(),
                actual: "Chưa đầy đủ".into(),
                location: "Phần đầu văn bản".into(),
                auto_fix_supported: false,
            });
        }
        if !folded.contains("so:") && !folded.contains("so :") {
            findings.push(ReviewFinding {
                rule_id: "ADM-SO-KY-HIEU".into(),
                rule_source: rule_set.legal_basis.clone(),
                severity: FindingSeverity::Warning,
                category: "Thể thức văn bản".into(),
                message: "Chưa thấy mục \"Số:\" (Số, ký hiệu văn bản).".into(),
                expected: "Số: .../...".into(),
                actual: "Chưa phát hiện".into(),
                location: "Phần đầu văn bản".into(),
                auto_fix_supported: false,
            });
        }
        if !folded.contains("ngay") || !folded.contains("thang") || !folded.contains("nam") {
            findings.push(ReviewFinding {
                rule_id: "ADM-DIA-DANH-NGAY".into(),
                rule_source: rule_set.legal_basis.clone(),
                severity: FindingSeverity::Warning,
                category: "Thể thức văn bản".into(),
                message: "Chưa phát hiện đầy đủ Địa danh và ngày, tháng, năm ban hành văn bản.".into(),
                expected: "<Địa danh>, ngày ... tháng ... năm ...".into(),
                actual: "Chưa đầy đủ".into(),
                location: "Phần đầu văn bản".into(),
                auto_fix_supported: false,
            });
        }
        if !folded.contains("noi nhan") {
            findings.push(ReviewFinding {
                rule_id: "ADM-NOI-NHAN".into(),
                rule_source: rule_set.legal_basis.clone(),
                severity: FindingSeverity::Warning,
                category: "Thể thức văn bản".into(),
                message: "Chưa thấy mục \"Nơi nhận:\" theo Điều 8 Nghị định 30/2020/NĐ-CP.".into(),
                expected: "Nơi nhận: ...; Lưu: VT...".into(),
                actual: "Chưa phát hiện".into(),
                location: "Phần cuối văn bản".into(),
                auto_fix_supported: false,
            });
        }
        // NĐ30/2020 Phụ lục I: Ngày < 10 và tháng 1, 2 phải có số 0 ở đầu.
        if crate::admin_templates::has_unpadded_vn_date(&full_text) {
            findings.push(ReviewFinding {
                rule_id: "ND30-DATE-ZERO-PAD".into(),
                rule_source: "Nghị định 30/2020/NĐ-CP (Phụ lục I — Mục 3 Phần I)".into(),
                severity: FindingSeverity::Warning,
                category: "Ngày, tháng ban hành".into(),
                message: "Ngày dưới 10 hoặc tháng 1, 2 chưa có số 0 ở đầu (ví dụ: phải ghi \"ngày 05 tháng 02\").".into(),
                expected: "ngày 01..09; tháng 01, 02".into(),
                actual: "Thiếu số 0 ở đầu ngày/tháng".into(),
                location: "Địa danh và ngày, tháng, năm".into(),
                auto_fix_supported: false,
            });
        }
        // NĐ30/2020 Mẫu 1.5 (Công văn): KHÔNG được có tiêu đề "CÔNG VĂN" giữa trang và KHÔNG để "V/v..." làm đoạn/heading toàn trang!
        let top_level_paras: Vec<String> = flow
            .body
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph(p) => Some(p.text().trim().to_string()),
                _ => None,
            })
            .filter(|s| !s.is_empty())
            .collect();
        if top_level_paras
            .iter()
            .take(5)
            .any(|t| fold_vietnamese(t).trim() == "cong van")
        {
            findings.push(ReviewFinding {
                rule_id: "ND30-DISPATCH-NO-HEADING".into(),
                rule_source: "Nghị định 30/2020/NĐ-CP (Phụ lục III — Mẫu 1.5 Công văn)".into(),
                severity: FindingSeverity::Error,
                category: "Thể thức Công văn".into(),
                message: "Công văn hành chính KHÔNG ghi tiêu đề \"CÔNG VĂN\" giữa trang.".into(),
                expected: "Không có tiêu đề \"CÔNG VĂN\"; trích yếu V/v nằm dưới Số/ký hiệu ở cột trái".into(),
                actual: "Xuất hiện tiêu đề \"CÔNG VĂN\" giữa trang".into(),
                location: "Phần đầu văn bản".into(),
                auto_fix_supported: false,
            });
        }
        if top_level_paras.iter().take(4).any(|t| {
            let low = t.to_lowercase();
            low.starts_with("v/v ") || low.starts_with("v/v:")
        }) {
            findings.push(ReviewFinding {
                rule_id: "ND30-DISPATCH-SUBJECT-LEFT-COL".into(),
                rule_source: "Nghị định 30/2020/NĐ-CP (Phụ lục III — Mẫu 1.5 Công văn)".into(),
                severity: FindingSeverity::Error,
                category: "Thể thức Công văn".into(),
                message: "Trích yếu công văn \"V/v...\" đang đặt thành đoạn toàn trang thay vì nằm dưới Số/ký hiệu trong cột trái khối đầu trang.".into(),
                expected: "Trích yếu \"V/v...\" đặt trong cột trái khối đầu trang (12–13 pt, chữ đứng, căn giữa cột, cách Số 6 pt)".into(),
                actual: "Đoạn/Heading toàn trang ngoài bảng đầu trang".into(),
                location: "Phần đầu văn bản".into(),
                auto_fix_supported: false,
            });
        }
    }

    // 3b. Leaked internal control markers check (applies to ALL categories).
    let leaked_markers = crate::structured_doc::find_leaked_control_markers(&full_text);
    if !leaked_markers.is_empty() {
        findings.push(ReviewFinding {
            rule_id: "GEAR-NO-MARKERS".into(),
            rule_source: "GearOffice Document Quality Gate".into(),
            severity: FindingSeverity::Error,
            category: "Định dạng kỹ thuật".into(),
            message: format!(
                "Phát hiện thẻ định dạng nội bộ bị lọt vào văn bản ({}). Cần dựng bằng bảng/paragraph thực.",
                leaked_markers.join(", ")
            ),
            expected: "Không có marker nội bộ trong văn bản cuối".into(),
            actual: leaked_markers.join(", "),
            location: "Toàn văn".into(),
            auto_fix_supported: false,
        });
    }

    // 4. Unfilled Placeholders Check (all document categories).
    let placeholder_count = full_text.matches("[Cần bổ sung").count() + full_text.matches("......").count();
    if placeholder_count > 0 {
        findings.push(ReviewFinding {
            rule_id: "DOC-MISSING-SLOTS".into(),
            rule_source: "Kiểm tra tính đầy đủ nội dung".into(),
            severity: FindingSeverity::Warning,
            category: "Thông tin còn thiếu".into(),
            message: format!("Phát hiện {placeholder_count} vị trí còn để trống (`[Cần bổ sung...]` hoặc `......`) cần điền trước khi ban hành/ký."),
            expected: "Điền đầy đủ thông tin thực tế".into(),
            actual: format!("{placeholder_count} vị trí chưa điền"),
            location: "Toàn văn".into(),
            auto_fix_supported: false,
        });
    }

    // 5. Legal Citations Verification against Vietnam Legal Knowledge Base (`upgrade.md` §14–§15)
    //    plus substantive relevance & scope checks (NĐ30 clerical-only guard, grassroots vs national referendum).
    let (legal_findings, citations) = inspect_legal_basis_compliance(&full_text, kb);
    findings.extend(legal_findings);

    // 6. Sensitive Data / State Secret Security Advisory (`upgrade.md` §24).
    let (_, pii_report) = scan_and_redact(&full_text, false);
    if pii_report.has_secret_marking {
        findings.push(ReviewFinding {
            rule_id: "SEC-STATE-SECRET".into(),
            rule_source: "Luật Bảo vệ bí mật nhà nước 29/2018/QH14 (Điều 5, Điều 8)".into(),
            severity: FindingSeverity::Warning,
            category: "An toàn thông tin".into(),
            message: format!(
                "Phát hiện dấu hiệu độ mật ({}). Không gửi tài liệu này lên dịch vụ AI đám mây; chỉ xử lý ở chế độ Cục bộ (Local-Only).",
                pii_report.detected_secret_markers.join(", ")
            ),
            expected: "Chế độ Local-Only".into(),
            actual: pii_report.detected_secret_markers.join(", "),
            location: "Toàn văn".into(),
            auto_fix_supported: false,
        });
    }

    let error_count = findings.iter().filter(|f| f.severity == FindingSeverity::Error).count();
    let warning_count = findings.iter().filter(|f| f.severity == FindingSeverity::Warning).count();
    let unverified_count = findings.iter().filter(|f| f.severity == FindingSeverity::Unverified).count();
    let verified_count = findings.iter().filter(|f| f.severity == FindingSeverity::Verified).count();
    let has_autofixable_issues = findings.iter().any(|f| f.auto_fix_supported);

    DocumentReviewReport {
        category,
        rule_set_id: rule_set.id.clone(),
        rule_set_basis: rule_set.legal_basis.clone(),
        findings,
        citations,
        has_autofixable_issues,
        error_count,
        warning_count,
        unverified_count,
        verified_count,
        pii_summary: pii_report.to_json(),
    }
}

/// Safe Auto-Fix (`upgrade.md` §16): repairs ONLY deterministic layout/font rules
/// (A4 page size, Nghị định 30 margins 20/20/30/20 mm, Times New Roman font) in one atomic Undo step.
/// NEVER modifies legal clauses, document numbers, dates, or signer lines.
pub fn autofix_administrative_formatting(
    service: &mut Service,
    doc_id: &str,
    rule_set: &FormattingRuleSet,
    fix_page_setup: bool,
    fix_font: bool,
) -> Result<Value, ToolError> {
    let open = service.open_document(doc_id)?;
    let flow = flow_of(open)?;

    let mut commands: Vec<FlowCommand> = Vec::new();
    let mut applied_fixes: Vec<String> = Vec::new();

    if fix_page_setup {
        let mut page = flow.page;
        let target_w = (rule_set.paper_width_mm * EMU_PER_MM).round() as i64;
        let target_h = (rule_set.paper_height_mm * EMU_PER_MM).round() as i64;
        let (tw, th) = if page.size.width > page.size.height {
            (target_h, target_w)
        } else {
            (target_w, target_h)
        };
        let (std_top, std_bottom, std_left, std_right) = rule_set.standard_margins_mm;
        let cur_w = page.size.width as f64 / EMU_PER_MM;
        let cur_h = page.size.height as f64 / EMU_PER_MM;
        let (short_mm, long_mm) = if cur_w <= cur_h { (cur_w, cur_h) } else { (cur_h, cur_w) };
        if (short_mm - rule_set.paper_width_mm).abs() > rule_set.paper_tolerance_mm
            || (long_mm - rule_set.paper_height_mm).abs() > rule_set.paper_tolerance_mm
        {
            page.size = EmuSize { width: tw, height: th };
            applied_fixes.push("Đặt khổ giấy chuẩn A4 (210 × 297 mm)".into());
        }

        let mt = page.top as f64 / EMU_PER_MM;
        let mb = page.bottom as f64 / EMU_PER_MM;
        let ml = page.left as f64 / EMU_PER_MM;
        let mr = page.right as f64 / EMU_PER_MM;
        let mut margins_changed = false;
        if mt < rule_set.margin_top_mm.0 - 0.5 || mt > rule_set.margin_top_mm.1 + 0.5 {
            page.top = (std_top * EMU_PER_MM).round() as i64;
            margins_changed = true;
        }
        if mb < rule_set.margin_bottom_mm.0 - 0.5 || mb > rule_set.margin_bottom_mm.1 + 0.5 {
            page.bottom = (std_bottom * EMU_PER_MM).round() as i64;
            margins_changed = true;
        }
        if ml < rule_set.margin_left_mm.0 - 0.5 || ml > rule_set.margin_left_mm.1 + 0.5 {
            page.left = (std_left * EMU_PER_MM).round() as i64;
            margins_changed = true;
        }
        if mr < rule_set.margin_right_mm.0 - 0.5 || mr > rule_set.margin_right_mm.1 + 0.5 {
            page.right = (std_right * EMU_PER_MM).round() as i64;
            margins_changed = true;
        }
        if margins_changed {
            applied_fixes.push(format!(
                "Chuẩn hóa căn lề trang: Trên {std_top} mm, Dưới {std_bottom} mm, Trái {std_left} mm, Phải {std_right} mm"
            ));
        }

        if page != flow.page {
            commands.push(FlowCommand::SetPage { page });
        }
    }

    if fix_font {
        use ibis_doc_model::{Block, FlowAlign, LineHeight, ParaChange};
        fn collect_paragraphs<'a>(blocks: &'a [Block], in_table: bool, out: &mut Vec<(&'a ibis_doc_model::FlowParagraph, bool)>) {
            for b in blocks {
                match b {
                    Block::Paragraph(p) => out.push((p, in_table)),
                    Block::Table(t) => {
                        for row in &t.rows {
                            for cell in &row.cells {
                                collect_paragraphs(&cell.blocks, true, out);
                            }
                        }
                    }
                }
            }
        }
        let mut all_paras = Vec::new();
        collect_paragraphs(&flow.body, false, &mut all_paras);

        let mut fixed_font_paras = 0usize;
        let mut fixed_size_paras = 0usize;
        let mut fixed_layout_paras = 0usize;
        let mut fixed_table_paras = 0usize;

        for (p, in_table) in all_paras {
            let total_len: usize = p.runs.iter().map(|r| r.len()).sum();
            if total_len == 0 {
                continue;
            }
            let text_joined: String = p
                .runs
                .iter()
                .filter_map(|r| match &r.kind {
                    FlowRunKind::Text(t) => Some(t.as_str()),
                    _ => None,
                })
                .collect();
            let trimmed = text_joined.trim();
            if trimmed.is_empty() {
                continue;
            }
            let has_inline_media = p.runs.iter().any(|r| !matches!(r.kind, FlowRunKind::Text(_)));

            // 1. Font family synchronization (both body AND tables — preserves all inline images/objects)
            let needs_font = p.runs.iter().any(|r| {
                matches!(&r.kind, FlowRunKind::Text(t) if !t.trim().is_empty())
                    && !r
                        .style
                        .font
                        .as_deref()
                        .is_some_and(|f| f.eq_ignore_ascii_case(&rule_set.required_font_family))
            });
            if needs_font {
                commands.push(FlowCommand::SetRunFormat {
                    from: FlowPos::new(p.id, 0),
                    to: FlowPos::new(p.id, total_len),
                    change: RunChange::AllFonts(rule_set.required_font_family.clone()),
                });
                fixed_font_paras += 1;
                if in_table {
                    fixed_table_paras += 1;
                }
            }

            if in_table || has_inline_media {
                continue;
            }

            // 2. Administrative layout classification (preserves 100% of text, tables, images)
            let up = trimmed.to_uppercase();
            let is_national_motto = up.contains("CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM")
                || trimmed.starts_with("Độc lập") && trimmed.contains("Hạnh phúc");
            let is_doc_title = matches!(
                up.as_str(),
                "QUYẾT ĐỊNH"
                    | "TỜ TRÌNH"
                    | "BÁO CÁO"
                    | "KẾ HOẠCH"
                    | "THÔNG BÁO"
                    | "BIÊN BẢN"
                    | "GIẤY MỜI"
                    | "GIẤY NGHỈ PHÉP"
                    | "ĐƠN XIN NGHỈ PHÉP"
                    | "ĐƠN ĐỀ NGHỊ"
                    | "CHƯƠNG TRÌNH"
                    | "PHƯƠNG ÁN"
                    | "QUY CHẾ"
                    | "QUY ĐỊNH"
            );
            let is_dateline = trimmed.contains(", ngày ")
                && trimmed.contains(" tháng ")
                && trimmed.contains(" năm ");

            let cur_align = p.direct.align;
            if is_national_motto || is_doc_title {
                if cur_align != Some(FlowAlign::Center) {
                    commands.push(FlowCommand::SetParagraphFormat {
                        first: p.id,
                        last: p.id,
                        change: ParaChange::Alignment(FlowAlign::Center),
                    });
                    fixed_layout_paras += 1;
                }
                if p.direct.first_line != Some(0) {
                    commands.push(FlowCommand::SetParagraphFormat {
                        first: p.id,
                        last: p.id,
                        change: ParaChange::FirstLineIndent(0),
                    });
                }
                commands.push(FlowCommand::SetRunFormat {
                    from: FlowPos::new(p.id, 0),
                    to: FlowPos::new(p.id, total_len),
                    change: RunChange::Bold(true),
                });
            } else if is_dateline {
                if cur_align != Some(FlowAlign::Right) {
                    commands.push(FlowCommand::SetParagraphFormat {
                        first: p.id,
                        last: p.id,
                        change: ParaChange::Alignment(FlowAlign::Right),
                    });
                    fixed_layout_paras += 1;
                }
                commands.push(FlowCommand::SetRunFormat {
                    from: FlowPos::new(p.id, 0),
                    to: FlowPos::new(p.id, total_len),
                    change: RunChange::Italic(true),
                });
            } else if cur_align != Some(FlowAlign::Center)
                && cur_align != Some(FlowAlign::Right)
                && p.direct.num_id.is_none()
            {
                // Standard ND30 body paragraph: Justify, first-line indent 1.0 cm (360_000 EMU),
                // spacing after 6pt (76_200 EMU), line spacing 1.15x, body font size 14pt if out of 13-14pt range
                let mut layout_changed = false;
                if cur_align != Some(FlowAlign::Justify) && trimmed.chars().count() >= 45 {
                    commands.push(FlowCommand::SetParagraphFormat {
                        first: p.id,
                        last: p.id,
                        change: ParaChange::Alignment(FlowAlign::Justify),
                    });
                    layout_changed = true;
                }
                if p.direct.first_line.unwrap_or(0) == 0 && trimmed.chars().count() >= 30 {
                    commands.push(FlowCommand::SetParagraphFormat {
                        first: p.id,
                        last: p.id,
                        change: ParaChange::FirstLineIndent(360_000), // 1.0 cm (NĐ30 Phụ lục I)
                    });
                    layout_changed = true;
                }
                if p.direct.after.unwrap_or(0) == 0 {
                    commands.push(FlowCommand::SetParagraphFormat {
                        first: p.id,
                        last: p.id,
                        change: ParaChange::SpaceAfter(76_200), // 6 pt
                    });
                    layout_changed = true;
                }
                if p.direct.line.is_none() {
                    commands.push(FlowCommand::SetParagraphFormat {
                        first: p.id,
                        last: p.id,
                        change: ParaChange::LineSpacing(LineHeight::Auto(276)), // 1.15x (276/240)
                    });
                    layout_changed = true;
                }
                if layout_changed {
                    fixed_layout_paras += 1;
                }
                // Normalize out-of-range body font sizes (< 12pt or > 15pt) to 14pt (1400)
                let size_out_of_range = p.runs.iter().any(|r| {
                    matches!(&r.kind, FlowRunKind::Text(t) if !t.trim().is_empty())
                        && r.style.size > 0
                        && (r.style.size < 1200 || r.style.size > 1500)
                });
                if size_out_of_range {
                    commands.push(FlowCommand::SetRunFormat {
                        from: FlowPos::new(p.id, 0),
                        to: FlowPos::new(p.id, total_len),
                        change: RunChange::Size(1400),
                    });
                    fixed_size_paras += 1;
                }
            }
        }
        if fixed_font_paras > 0 {
            applied_fixes.push(format!(
                "Đồng bộ phông chữ {} cho {fixed_font_paras} đoạn văn bản (gồm {fixed_table_paras} đoạn trong bảng)",
                rule_set.required_font_family
            ));
        }
        if fixed_size_paras > 0 {
            applied_fixes.push(format!(
                "Chuẩn hóa cỡ chữ nội dung 14pt cho {fixed_size_paras} đoạn văn bản"
            ));
        }
        if fixed_layout_paras > 0 {
            applied_fixes.push(format!(
                "Chuẩn hóa bố cục hành chính NĐ30 (căn đều, thụt đầu dòng 1 cm, giãn dòng 1.15, giãn đoạn 6pt, căn giữa tiêu đề/căn phải ngày tháng) cho {fixed_layout_paras} đoạn — giữ nguyên toàn bộ nội dung, bảng và ảnh"
            ));
        }
    }

    if commands.is_empty() {
        return Ok(edited(
            doc_id,
            open,
            json!({
                "changed": false,
                "applied_fixes": [],
                "rule_set_id": rule_set.id,
                "note": "Khổ giấy, lề trang và phông chữ đã đạt chuẩn; không cần chỉnh sửa thêm."
            }),
            Vec::new(),
        ));
    }

    execute(open, vec![Command::Flow(FlowCommand::Many(commands))])?;
    Ok(edited(
        doc_id,
        open,
        json!({
            "changed": true,
            "applied_fixes": applied_fixes,
            "rule_set_id": rule_set.id,
            "note": "Chỉ chuẩn hóa thể thức định lượng (khổ giấy, lề, phông chữ) trong một bước Undo duy nhất; toàn bộ nội dung pháp lý được giữ nguyên."
        }),
        Vec::new(),
    ))
}
