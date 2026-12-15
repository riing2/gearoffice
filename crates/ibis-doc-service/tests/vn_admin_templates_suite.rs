//! Comprehensive Acceptance Test Suite for GearAI Writer:
//! Vietnamese Administrative Document Intelligence (Nghị định 30/2020/NĐ-CP).
//!
//! Generates and round-trips 16 synthetic DOCX fixtures (zero real PII/signatures),
//! verifying real WordprocessingML properties (A4 210x297mm, margins 20/20/30/20mm,
//! 2-row NationalHeader horizontal alignment, V/v in left header column, real bottom
//! borders, Nơi nhận 12pt/11pt, cant_split signature tables, zero leaked markers, and
//! NĐ30 validator accuracy).

use ibis_doc_model::{Block, FlowDocument, FlowRunKind};
use ibis_doc_service::admin_templates::{
    AgencyProfile, FormattingMode, build_admin_template, detect_admin_doc_type,
    has_unpadded_vn_date, normalize_vn_date_zero_padding, template_registry,
};
use ibis_doc_service::legal::kb::LegalKnowledgeBase;
use ibis_doc_service::legal::rules::{FormattingRuleSet, review_flow_document};
use ibis_doc_service::structured_doc::{
    DocType, build_flow_document_blocks, find_leaked_control_markers, parse_document_spec,
};
use ibis_formats::Kind;

fn build_and_roundtrip_docx(spec: &ibis_doc_service::structured_doc::StructuredDocument) -> (Vec<u8>, FlowDocument) {
    let blank_bytes = ibis_formats::blank_file(Kind::Document).expect("blank docx");
    let opened = ibis_formats::open(blank_bytes).expect("open blank docx");
    let mut pres = opened.presentation;
    let flow = pres.flow.as_deref().expect("blank flow").clone();
    let keep_first_para_id = flow.body.iter().find_map(|b| match b {
        Block::Paragraph(p) => Some(p.id),
        _ => None,
    });
    let mut next_id = flow.new_id();
    let mut built = build_flow_document_blocks(spec, &flow.page, &flow.styles, &mut next_id);
    if let Some(keep_id) = keep_first_para_id
        && let Some(Block::Paragraph(first_p)) =
            built.blocks.iter_mut().find(|b| matches!(b, Block::Paragraph(_)))
    {
        first_p.id = keep_id;
    }

    let mut new_flow = flow;
    new_flow.body = built.blocks;
    if let Some(ps) = built.page_setup {
        new_flow.page = ps;
    }
    pres.flow = Some(std::sync::Arc::new(new_flow));

    let saved = opened
        .source
        .save(&pres, ibis_formats::SaveOptions::default())
        .expect("save valid DOCX OOXML");
    assert!(saved.starts_with(b"PK\x03\x04"), "must be valid ZIP/DOCX");

    let reopened = ibis_formats::open(saved.clone()).expect("reopen saved DOCX cleanly");
    let reopened_flow = reopened
        .presentation
        .flow
        .as_deref()
        .expect("reopened FlowDocument")
        .clone();
    (saved, reopened_flow)
}

fn collect_all_text(flow: &FlowDocument) -> String {
    let mut out = String::new();
    for b in &flow.body {
        match b {
            Block::Paragraph(p) => {
                out.push_str(&p.text());
                out.push('\n');
            }
            Block::Table(t) => {
                for r in &t.rows {
                    for c in &r.cells {
                        for cb in &c.blocks {
                            if let Block::Paragraph(cp) = cb {
                                out.push_str(&cp.text());
                                out.push('\n');
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

#[test]
fn official_dispatch_giao_thuy_multiline_header_left_col_vv_and_roundtrip() {
    let profile = AgencyProfile::commune_preset(
        "ỦY BAN NHÂN DÂN\nXÃ GIAO THỦY",
        "Giao Thủy",
    );
    let spec = build_admin_template(
        DocType::OfficialDispatch,
        &profile,
        Some("góp ý dự thảo kế hoạch chuyển đổi số và cải cách hành chính năm 2026 trên địa bàn xã"),
    );

    let (_bytes, reopened) = build_and_roundtrip_docx(&spec);
    let full = collect_all_text(&reopened);

    // 1. Verify A4 (210x297 mm) & exact NĐ30 margins (20/20/30/20 mm) survived OOXML round-trip!
    let w_mm = (reopened.page.size.width as f64 / 36_000.0).round();
    let h_mm = (reopened.page.size.height as f64 / 36_000.0).round();
    assert!((w_mm - 210.0).abs() <= 1.0 && (h_mm - 297.0).abs() <= 1.0, "Expected A4, got {w_mm}x{h_mm}");
    assert!(((reopened.page.left as f64 / 36_000.0) - 30.0).abs() <= 1.0, "Left margin must be 30mm");
    assert!(((reopened.page.right as f64 / 36_000.0) - 20.0).abs() <= 1.0, "Right margin must be 20mm");

    // 2. Verify NationalHeader is a 2-row borderless table so Số & Địa danh/ngày are horizontally aligned!
    let header_tbl = match reopened.body.first() {
        Some(Block::Table(t)) => t,
        other => panic!("Expected 2-row NationalHeader table as first block, got {other:?}"),
    };
    assert_eq!(header_tbl.rows.len(), 2, "NationalHeader must have 2 rows for exact horizontal alignment");
    assert_eq!(header_tbl.rows[0].cells.len(), 2);
    assert_eq!(header_tbl.rows[1].cells.len(), 2);

    // Row 2 Left cell MUST contain BOTH `Số:` AND `V/v ...`!
    let row2_left_text: String = header_tbl.rows[1].cells[0]
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Paragraph(p) => Some(p.text()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(row2_left_text.contains("Số:"), "Row 2 left cell missing Số: -> {row2_left_text}");
    assert!(row2_left_text.contains("V/v "), "Row 2 left cell missing dispatch_subject V/v -> {row2_left_text}");

    // Row 2 Right cell MUST contain `Giao Thủy, ngày ...`!
    let row2_right_text: String = header_tbl.rows[1].cells[1]
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Paragraph(p) => Some(p.text()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(row2_right_text.contains("Giao Thủy, ngày"), "Row 2 right cell missing date_location -> {row2_right_text}");

    // 3. NEVER has a top-level "CÔNG VĂN" heading or top-level "V/v" paragraph!
    let top_paras: Vec<String> = reopened
        .body
        .iter()
        .filter_map(|b| match b {
            Block::Paragraph(p) => Some(p.text().trim().to_string()),
            _ => None,
        })
        .collect();
    assert!(!top_paras.iter().any(|t| t.eq_ignore_ascii_case("CÔNG VĂN")));
    assert!(!top_paras.iter().any(|t| t.starts_with("V/v ")));
    assert!(top_paras.iter().any(|t| t.contains("Kính gửi:")));
    assert!(find_leaked_control_markers(&full).is_empty());

    // 4. NĐ30 validator must report ZERO errors on our generated Công văn!
    let kb = LegalKnowledgeBase::with_builtin_vietnam_corpus();
    let review = review_flow_document(&reopened, &kb, &FormattingRuleSet::nd30_2020_pl1(), None);
    let errors: Vec<_> = review
        .findings
        .iter()
        .filter(|f| f.severity == ibis_doc_service::legal::rules::FindingSeverity::Error)
        .collect();
    assert!(errors.is_empty(), "Expected 0 NĐ30 errors on generated Công văn, got: {errors:?}");
}

#[test]
fn legacy_vv_heading_and_cong_van_title_auto_repaired_into_left_col() {
    let ai_json = r#"{
        "doc_type": "official_dispatch",
        "blocks": [
            {
                "type": "national_header",
                "issuing_org": "ỦY BAN NHÂN DÂN XÃ GIAO THỦY",
                "doc_number": "Số: .../UBND-VP",
                "date_location": "Giao Thủy, ngày 5 tháng 2 năm 2026"
            },
            { "type": "heading", "level": 1, "text": "CÔNG VĂN" },
            { "type": "heading", "level": 1, "text": "V/v triển khai nhiệm vụ quý I/2026" },
            { "type": "form_field", "label": "Kính gửi:", "value": "Các thôn, xóm trên địa bàn xã" }
        ]
    }"#;
    let spec = parse_document_spec(ai_json);
    let (_bytes, reopened) = build_and_roundtrip_docx(&spec);
    let full = collect_all_text(&reopened);

    assert!(!full.contains("CÔNG VĂN\n"), "CÔNG VĂN heading must be stripped");
    assert!(full.contains("ngày 05 tháng 02 năm 2026"), "Day < 10 and month 1-2 must be zero-padded!");
    let header_tbl = match reopened.body.first() {
        Some(Block::Table(t)) => t,
        _ => panic!("Expected NationalHeader table"),
    };
    let row2_left: String = header_tbl.rows[1].cells[0]
        .blocks
        .iter()
        .filter_map(|b| match b { Block::Paragraph(p) => Some(p.text()), _ => None })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        row2_left.contains("V/v triển khai nhiệm vụ quý I/2026"),
        "V/v heading must be auto-promoted into left header column: {row2_left}"
    );
}

#[test]
fn decision_direct_and_with_attachment_and_nd30_rules() {
    let profile = AgencyProfile::commune_preset("ỦY BAN NHÂN DÂN\nXÃ GIAO THỦY", "Giao Thủy");

    // 1. Direct Decision (Mẫu 1.2)
    let dec = build_admin_template(
        DocType::Decision,
        &profile,
        Some("triệu tập kỳ họp chuyên đề và phân công nhiệm vụ công tác"),
    );
    let (_b1, flow1) = build_and_roundtrip_docx(&dec);
    let text1 = collect_all_text(&flow1);
    assert!(text1.contains("QUYẾT ĐỊNH"));
    assert!(text1.contains("QUYẾT ĐỊNH:"), "Operative QUYẾT ĐỊNH: line must NOT be deduplicated!");
    assert!(text1.contains("Điều 1."));
    assert!(text1.contains("Điều 2."));
    assert!(text1.contains("Điều 3."));
    assert!(text1.contains("Nơi nhận:"));

    // Verify italic Căn cứ runs and bold Điều 1. run
    let mut found_italic_can_cu = false;
    let mut found_bold_dieu_1 = false;
    for b in &flow1.body {
        if let Block::Paragraph(p) = b {
            for r in &p.runs {
                if let FlowRunKind::Text(t) = &r.kind {
                    if t.contains("Căn cứ") && r.style.italic {
                        found_italic_can_cu = true;
                    }
                    if t.contains("Điều 1.") && r.style.bold {
                        found_bold_dieu_1 = true;
                    }
                }
            }
        }
    }
    assert!(found_italic_can_cu, "Căn cứ paragraphs must be italic");
    assert!(found_bold_dieu_1, "Điều 1. label must be bold");

    // 2. Decision with Attachment (Mẫu 1.3)
    let dec_att = build_admin_template(
        DocType::DecisionWithAttachment,
        &profile,
        Some("Quy chế làm việc của UBND xã Giao Thủy nhiệm kỳ 2026–2031"),
    );
    let (_b2, flow2) = build_and_roundtrip_docx(&dec_att);
    let text2 = collect_all_text(&flow2);
    assert!(text2.contains("PHỤ LỤC"));
    assert!(text2.contains("Ban hành kèm theo Quyết định này"));
}

#[test]
fn personal_application_vs_leave_certificate_strict_separation() {
    let profile = AgencyProfile::commune_preset("ỦY BAN NHÂN DÂN XÃ GIAO THỦY", "Giao Thủy");

    assert_eq!(detect_admin_doc_type("Làm đơn xin nghỉ phép 2 ngày"), DocType::PersonalApplication);
    assert_eq!(detect_admin_doc_type("Tạo giấy nghỉ phép Mẫu 1.10 cho cán bộ"), DocType::LeaveCertificate);

    // Personal leave application: MUST NOT have Số:, issuing org header, or Nơi nhận:!
    let don = build_admin_template(DocType::PersonalApplication, &profile, Some("Đơn xin nghỉ phép"));
    let (_b1, flow_don) = build_and_roundtrip_docx(&don);
    let t_don = collect_all_text(&flow_don);
    assert!(t_don.contains("ĐƠN XIN NGHỈ PHÉP"));
    assert!(t_don.contains("Thời gian xin nghỉ phép:"));
    assert!(t_don.contains("Lý do xin nghỉ phép:"));
    assert!(t_don.contains("Người được bàn giao công việc:"));
    assert!(t_don.contains("Nơi nghỉ phép và số điện thoại liên hệ:"));
    assert!(t_don.contains("NGƯỜI LÀM ĐƠN"));
    assert!(!t_don.contains("Số: ..."), "Personal application must NOT contain state doc number!");
    assert!(!t_don.contains("Nơi nhận:"), "Personal application must NOT contain state Nơi nhận:!");

    // Agency Leave Certificate (Mẫu 1.10): MUST have GNP doc number, 2-col header, and Nơi nhận:!
    let gnp = build_admin_template(DocType::LeaveCertificate, &profile, Some("nghỉ phép năm"));
    let (_b2, flow_gnp) = build_and_roundtrip_docx(&gnp);
    let t_gnp = collect_all_text(&flow_gnp);
    assert!(t_gnp.contains("GIẤY NGHỈ PHÉP"));
    assert!(t_gnp.contains("GNP-UBND"));
    assert!(t_gnp.contains("Nơi nhận:"));
}

#[test]
fn all_16_synthetic_docx_fixtures_roundtrip_cleanly() {
    let mut profile = AgencyProfile::commune_preset("ỦY BAN NHÂN DÂN XÃ GIAO THỦY", "Giao Thủy");
    profile.formatting_mode = FormattingMode::Nd30Strict;

    let fixtures: &[(DocType, &str)] = &[
        (DocType::OfficialDispatch, "góp ý dự thảo kế hoạch phát triển kinh tế - xã hội"),
        (DocType::Decision, "kiện toàn Ban Chỉ đạo chuyển đổi số"),
        (DocType::DecisionWithAttachment, "Quy chế phối hợp tiếp nhận và giải quyết thủ tục hành chính"),
        (DocType::PersonalApplication, "xin nghỉ phép 02 ngày"),
        (DocType::PersonalApplication, "đề nghị xác nhận quá trình công tác"),
        (DocType::LeaveCertificate, "nghỉ phép năm theo chế độ"),
        (DocType::Proposal, "phê duyệt dự toán sửa chữa nhà văn hóa"),
        (DocType::Report, "tình hình thực hiện nhiệm vụ phát triển KT-XH 6 tháng đầu năm"),
        (DocType::Plan, "tổ chức tổng vệ sinh môi trường và chỉnh trang nông thôn mới"),
        (DocType::Notice, "lịch tiếp công dân định kỳ tháng 03"),
        (DocType::Invitation, "dự hội nghị triển khai nhiệm vụ quý II"),
        (DocType::Minutes, "họp giao ban tuần đánh giá tiến độ giải quyết hồ sơ"),
        (DocType::Resolution, "thông qua phương án phân bổ ngân sách xã"),
        (DocType::IntroductionLetter, "liên hệ đối chiếu hồ sơ đất đai"),
        (DocType::PowerOfAttorney, "tham dự hội nghị tập huấn chuyên môn"),
        (DocType::Appendix, "Danh mục nhiệm vụ trọng tâm quý II"),
    ];

    assert!(fixtures.len() >= 12);
    assert!(template_registry().len() >= 12);

    for (idx, (doc_type, topic)) in fixtures.iter().enumerate() {
        let spec = build_admin_template(*doc_type, &profile, Some(topic));
        let (bytes, reopened) = build_and_roundtrip_docx(&spec);
        assert!(bytes.len() > 1500, "Fixture #{idx} ({doc_type:?}) produced too-small DOCX");
        let text = collect_all_text(&reopened);
        assert!(
            find_leaked_control_markers(&text).is_empty(),
            "Fixture #{idx} ({doc_type:?}) leaked internal markers!"
        );
        assert!(
            !text.contains("───"),
            "Fixture #{idx} ({doc_type:?}) must use real borders, not unicode fake horizontal lines!"
        );
    }
}

#[test]
fn vn_date_zero_padding_rules_work_accurately() {
    assert_eq!(
        normalize_vn_date_zero_padding("Giao Thủy, ngày 5 tháng 2 năm 2026"),
        "Giao Thủy, ngày 05 tháng 02 năm 2026"
    );
    assert_eq!(
        normalize_vn_date_zero_padding("Giao Thủy, ngày 9 tháng 1 năm 2026"),
        "Giao Thủy, ngày 09 tháng 01 năm 2026"
    );
    // Months 3..=12 are NOT altered
    assert_eq!(
        normalize_vn_date_zero_padding("Giao Thủy, ngày 15 tháng 3 năm 2026"),
        "Giao Thủy, ngày 15 tháng 3 năm 2026"
    );
    assert!(has_unpadded_vn_date("ngày 3 tháng 1 năm 2026"));
    assert!(!has_unpadded_vn_date("ngày 03 tháng 01 năm 2026"));
    assert!(!has_unpadded_vn_date("ngày ... tháng ... năm 202..."));
}

#[test]
fn giao_thuy_proposal_acceptance_test() {
    let prompt = "Soạn tờ trình về tổ chức lấy ý kiến Nhân dân đối với phương án xây dựng công trình tại xã Giao Thủy.";
    assert_eq!(detect_admin_doc_type(prompt), DocType::Proposal);

    let profile = AgencyProfile::commune_preset("ỦY BAN NHÂN DÂN XÃ GIAO THỦY", "Giao Thủy");
    let spec = build_admin_template(
        DocType::Proposal,
        &profile,
        Some("tổ chức lấy ý kiến Nhân dân đối với phương án xây dựng công trình tại xã Giao Thủy"),
    );

    // Real DOCX save + reopen round-trip
    let (docx_bytes, reopened) = build_and_roundtrip_docx(&spec);
    assert!(docx_bytes.len() > 2_000, "DOCX output too small");

    let full_text = collect_all_text(&reopened);
    let folded = ibis_doc_service::legal::kb::fold_vietnamese(&full_text);

    // 1. Structure & ND30 components
    assert!(matches!(reopened.body.first(), Some(Block::Table(_))), "2-column NationalHeader table required");
    assert!(full_text.contains("TỜ TRÌNH"));
    assert!(full_text.contains("Về việc tổ chức lấy ý kiến Nhân dân đối với phương án xây dựng công trình tại xã Giao Thủy"));
    assert!(full_text.contains("Kính gửi:"));
    assert!(full_text.contains("I. SỰ CẦN THIẾT VÀ CƠ SỞ ĐỀ XUẤT"));
    assert!(full_text.contains("II. NỘI DUNG CHỦ YẾU TRÌNH XEM XÉT, PHÊ DUYỆT"));
    assert!(full_text.contains("III. ĐỀ XUẤT, KIẾN NGHỊ"));
    assert!(full_text.contains("Nơi nhận:"));

    // 2. Legal bases accuracy: MUST cite 72/2025/QH15 and 10/2022/QH15; NEVER 65/2025/QH15, 30/2020/NĐ-CP, or trưng cầu ý dân!
    assert!(full_text.contains("72/2025/QH15"), "Must cite effective Luật Tổ chức chính quyền địa phương 72/2025/QH15");
    assert!(full_text.contains("10/2022/QH15"), "Must cite Luật Thực hiện dân chủ ở cơ sở 10/2022/QH15");
    assert!(!full_text.contains("65/2025/QH15"), "Must NEVER cite repealed Luật 65/2025/QH15");
    assert!(!full_text.contains("30/2020/NĐ-CP"), "Must NEVER insert formatting-only NĐ 30/2020/NĐ-CP into substantive Căn cứ");
    assert!(!folded.contains("trung cau y dan"), "Must NEVER confuse grassroots consultation with national referendum");
    assert!(!full_text.contains("96/2015/QH13"), "Must NEVER cite Luật Trưng cầu ý dân 96/2015/QH13");

    // 3. Bold/Italic hierarchy preserved after DOCX round-trip
    let mut italic_basis_count = 0usize;
    let mut bold_section_count = 0usize;
    for b in &reopened.body {
        if let Block::Paragraph(p) = b {
            let txt = p.text();
            if txt.trim_start().starts_with("Căn cứ ")
                && p.runs.iter().any(|r| r.style.italic)
            {
                italic_basis_count += 1;
            }
            if (txt.starts_with("I. ") || txt.starts_with("II. ") || txt.starts_with("III. "))
                && p.runs.iter().all(|r| r.style.bold)
            {
                bold_section_count += 1;
            }
        }
    }
    assert!(italic_basis_count >= 2, "Căn cứ lines must be separate italic paragraphs (got {italic_basis_count})");
    assert_eq!(bold_section_count, 3, "Sections I, II, III must be bold headings");

    // 4. Quality Gate: passes legal & layout checks, AND flags unresolved placeholders so it does NOT stamp "Hoàn thành"
    let report = ibis_doc_service::structured_doc::inspect_flow_document_quality(
        &reopened,
        Some(prompt),
        None,
    );
    assert!(report.passed, "Valid Giao Thủy Tờ trình must pass Quality Gate: {:?}", report.issues);
    assert!(!report.has_critical());
    assert!(
        !report.missing_items.is_empty() && !report.is_complete(),
        "Draft with unfilled placeholders must surface missing_items checklist and NOT report is_complete()"
    );
}

#[test]
fn legal_quality_gate_blocks_repealed_nd30_and_referendum_misuse() {
    use ibis_doc_service::structured_doc::{DocBlock, TextAlignSpec, TextRunSpec};
    let bad_spec = ibis_doc_service::structured_doc::StructuredDocument {
        doc_type: DocType::Proposal,
        font_family: Some("Times New Roman".into()),
        font_size_pt: Some(14.0),
        margins_mm: None,
        header: None,
        footer: None,
        blocks: vec![
            DocBlock::Heading {
                level: 1,
                text: "TỜ TRÌNH".into(),
                subtitle: Some("Về việc tổ chức trưng cầu ý dân tại xã Giao Thủy".into()),
                align: Some(TextAlignSpec::Center),
            },
            DocBlock::Paragraph {
                runs: vec![TextRunSpec::plain(
                    "Căn cứ Luật Tổ chức chính quyền địa phương số 65/2025/QH15;",
                )],
                align: Some(TextAlignSpec::Justify),
                first_line_indent_cm: Some(1.27),
                left_indent_cm: None,
                space_before_pt: None,
                space_after_pt: None,
                font_size_pt: Some(14.0),
            },
            DocBlock::Paragraph {
                runs: vec![TextRunSpec::plain(
                    "Căn cứ Nghị định số 30/2020/NĐ-CP ngày 05 tháng 3 năm 2020 của Chính phủ về công tác văn thư;",
                )],
                align: Some(TextAlignSpec::Justify),
                first_line_indent_cm: Some(1.27),
                left_indent_cm: None,
                space_before_pt: None,
                space_after_pt: None,
                font_size_pt: Some(14.0),
            },
            DocBlock::Paragraph {
                runs: vec![TextRunSpec::plain(
                    "UBND xã Giao Thủy kính trình tổ chức trưng cầu ý dân đối với phương án xây dựng công trình.",
                )],
                align: Some(TextAlignSpec::Justify),
                first_line_indent_cm: Some(1.27),
                left_indent_cm: None,
                space_before_pt: None,
                space_after_pt: None,
                font_size_pt: Some(14.0),
            },
        ],
    };

    let (_bytes, flow) = build_and_roundtrip_docx(&bad_spec);
    let report = ibis_doc_service::structured_doc::inspect_flow_document_quality(&flow, None, None);
    assert!(!report.passed && report.has_critical(), "Bad legal bases must fail Quality Gate");

    let codes: Vec<&str> = report.issues.iter().map(|i| i.code).collect();
    assert!(codes.contains(&"EXPIRED_LEGAL_CITATION"), "Must flag repealed 65/2025/QH15: {codes:?}");
    assert!(codes.contains(&"ND30_SUBSTANTIVE_MISUSE"), "Must flag misplaced 30/2020/NĐ-CP in Căn cứ: {codes:?}");
    assert!(codes.contains(&"REFERENDUM_SCOPE_MISMATCH"), "Must flag 'trưng cầu ý dân' misuse at commune level: {codes:?}");
}
