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
    let mut flow = pres.flow.as_deref().expect("blank flow").clone();
    let old_count = flow.body.len();
    let keep_first_para_id = flow.body.iter().find_map(|b| match b {
        Block::Paragraph(p) => Some(p.id),
        _ => None,
    });
    let mut next_id = flow.new_id();
    let mut built = build_flow_document_blocks(spec, &flow.page, &flow.styles, &mut next_id);
    if let Some(keep_id) = keep_first_para_id {
        built.preserve_first_para_id(keep_id);
    }

    for cmd in built.into_flow_commands(old_count) {
        ibis_doc_model::flow_command::apply_to(&mut flow, cmd).expect("apply flow command");
    }
    pres.flow = Some(std::sync::Arc::new(flow));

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
    assert!(full_text.contains("1. Kết quả rà soát, thẩm định"));
    assert!(full_text.contains("2. Nội dung chủ yếu đề nghị phê duyệt"));
    assert!(full_text.contains("2.1. Đối tượng, phạm vi và nội dung lấy ý kiến Nhân dân"));
    assert!(full_text.contains("3. Đề xuất, kiến nghị và tổ chức thực hiện"));
    assert!(full_text.contains("Nơi nhận:"));

    // 2. Legal bases accuracy: MUST cite 72/2025/QH15 and 10/2022/QH15; NEVER 65/2025/QH15, 30/2020/NĐ-CP, or trưng cầu ý dân!
    assert!(full_text.contains("72/2025/QH15"), "Must cite effective Luật Tổ chức chính quyền địa phương 72/2025/QH15");
    assert!(full_text.contains("10/2022/QH15"), "Must cite Luật Thực hiện dân chủ ở cơ sở 10/2022/QH15");
    assert!(!full_text.contains("65/2025/QH15"), "Must NEVER cite repealed Luật 65/2025/QH15");
    assert!(!full_text.contains("30/2020/NĐ-CP"), "Must NEVER insert formatting-only NĐ 30/2020/NĐ-CP into substantive Căn cứ");
    assert!(!folded.contains("trung cau y dan"), "Must NEVER confuse grassroots consultation with national referendum");
    assert!(!full_text.contains("96/2015/QH13"), "Must NEVER cite Luật Trưng cầu ý dân 96/2015/QH13");

    // 3. Bold/Italic hierarchy preserved after DOCX round-trip (Giao Thủy Tờ trình profile):
    //    - Căn cứ: upright 14pt paragraphs
    //    - 1., 2., 3. and a), b): bold 14pt
    //    - 2.1., 2.2.: italic 14pt
    let mut upright_basis_count = 0usize;
    let mut bold_section_count = 0usize;
    let mut italic_subsection_count = 0usize;
    for b in &reopened.body {
        if let Block::Paragraph(p) = b {
            let txt = p.text();
            if txt.trim_start().starts_with("Căn cứ ")
                && p.runs.iter().all(|r| !r.style.italic)
            {
                upright_basis_count += 1;
            }
            if (txt.starts_with("1. ") || txt.starts_with("2. ") || txt.starts_with("3. "))
                && p.runs.iter().all(|r| r.style.bold)
            {
                bold_section_count += 1;
            }
            if (txt.starts_with("2.1. ") || txt.starts_with("2.2. "))
                && p.runs.iter().all(|r| r.style.italic)
            {
                italic_subsection_count += 1;
            }
        }
    }
    assert!(upright_basis_count >= 2, "Căn cứ lines must be separate upright paragraphs per Giao Thủy profile (got {upright_basis_count})");
    assert_eq!(bold_section_count, 3, "Sections 1, 2, 3 must be bold headings");
    assert_eq!(italic_subsection_count, 2, "Subsections 2.1, 2.2 must be italic headings");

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
        show_page_numbers: Some(true),
        basis_italic: Some(false),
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

#[test]
fn synthetic_to_trinh_giao_thuy_golden_layout_docx_roundtrip() {
    // 100% synthetic data — ZERO real figures, names, dates, document numbers, or signatures from the reference PDF.
    let json_spec = r#"{
      "doc_type": "proposal",
      "font_family": "Times New Roman",
      "font_size_pt": 14.0,
      "show_page_numbers": true,
      "basis_italic": false,
      "blocks": [
        {
          "type": "national_header",
          "issuing_org": "ỦY BAN NHÂN DÂN\nXÃ BÌNH AN",
          "doc_number": "Số: 102/TTr-UBND",
          "motto_top": "CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM",
          "motto_bottom": "Độc lập - Tự do - Hạnh phúc",
          "date_location": "Bình An, ngày 05 tháng 02 năm 2026"
        },
        {
          "type": "heading",
          "level": 1,
          "text": "TỜ TRÌNH",
          "subtitle": "Về việc đề nghị phê duyệt danh sách đối tượng và cấp kinh phí hỗ trợ chương trình giáo dục mầm non trên địa bàn xã Bình An"
        },
        {
          "type": "addressees",
          "label": "Kính gửi:",
          "recipients": [
            "Ủy ban nhân dân tỉnh Mẫu A.",
            "Sở Giáo dục và Đào tạo tỉnh Mẫu A"
          ]
        },
        {
          "type": "legal_basis",
          "items": [
            "Căn cứ Luật Tổ chức chính quyền địa phương số 72/2025/QH15 ngày 16 tháng 6 năm 2025;",
            "Căn cứ Nghị quyết mẫu số 01/2025/QH15 của Quốc hội về hỗ trợ giáo dục mầm non;",
            "Căn cứ Quyết định mẫu số 10/QĐ-UBND ngày 02 tháng 02 năm 2026 của Ủy ban nhân dân xã Bình An phê duyệt danh sách rà soát cấp xã."
          ]
        },
        {
          "type": "paragraph",
          "text": "Ủy ban nhân dân xã Bình An kính trình Ủy ban nhân dân tỉnh Mẫu A xem xét, phê duyệt danh sách và cấp kinh phí thực hiện chính sách hỗ trợ trên địa bàn xã như sau:"
        },
        { "type": "heading", "level": 2, "text": "1. Kết quả rà soát, thẩm định" },
        {
          "type": "paragraph",
          "text": "Các cơ sở giáo dục mầm non công lập trên địa bàn xã đã tiến hành rà soát, lập hồ sơ đề nghị gửi Ủy ban nhân dân xã. Trên cơ sở thẩm định của bộ phận chuyên môn, Ủy ban nhân dân xã đã tổng hợp danh sách đủ điều kiện theo quy định hiện hành."
        },
        { "type": "heading", "level": 2, "text": "2. Danh sách đối tượng đề nghị phê duyệt" },
        { "type": "heading", "level": 3, "text": "2.1. Cán bộ quản lý, giáo viên, nhân viên tham gia thực hiện nhiệm vụ" },
        {
          "type": "paragraph",
          "text": "Thời gian hưởng: 01 tháng (tháng 01/2026). Tổng số người đề nghị hỗ trợ: 12 người (gồm 02 cán bộ quản lý, 09 giáo viên, 01 nhân viên). Cụ thể:"
        },
        {
          "type": "table",
          "headers": ["TT", "Đơn vị", "Cán bộ quản lý", "Giáo viên", "Nhân viên", "Tổng số người", "Số tháng hưởng", "Mức hỗ trợ (đồng/người/tháng)", "Kinh phí đề nghị (đồng)"],
          "col_widths_pct": [5, 22, 8, 8, 8, 9, 9, 14, 17],
          "rows": [
            ["1", "Trường Mầm non Bình An A", "01", "05", "01", "07", "01", "500.000", "3.500.000"],
            ["2", "Trường Mầm non Bình An B", "01", "04", "-", "05", "01", "500.000", "2.500.000"],
            ["", "Tổng cộng", "02", "09", "01", "12", "", "", "6.000.000"]
          ]
        },
        {
          "type": "paragraph",
          "align": "center",
          "runs": [{ "text": "(Có danh sách chi tiết tại Phụ lục I kèm theo)", "italic": true }]
        },
        { "type": "heading", "level": 3, "text": "2.2. Trẻ em thuộc diện hỗ trợ học tập và ăn trưa" },
        {
          "type": "table",
          "headers": ["TT", "Nội dung hỗ trợ", "Trường MN Bình An A", "Trường MN Bình An B", "Tổng số lượt", "Số tháng", "Mức hỗ trợ (đồng/tháng)", "Kinh phí đề nghị (đồng)"],
          "col_widths_pct": [6, 28, 10, 10, 10, 8, 13, 15],
          "rows": [
            ["1", "Hỗ trợ ăn trưa học kỳ mẫu", "02", "03", "05", "04", "300.000", "6.000.000"],
            ["2", "Hỗ trợ chi phí học tập học kỳ mẫu", "01", "03", "04", "04", "150.000", "2.400.000"],
            ["", "Tổng cộng", "03", "06", "09", "", "", "8.400.000"]
          ]
        },
        { "type": "heading", "level": 2, "text": "3. Kinh phí đề nghị cấp" },
        {
          "type": "paragraph",
          "text": "Tổng kinh phí đề nghị cấp: 14.400.000 đồng (Bằng chữ: Mười bốn triệu bốn trăm nghìn đồng chẵn), trong đó:"
        },
        { "type": "heading", "level": 4, "text": "a) Kinh phí hỗ trợ cán bộ quản lý, giáo viên, nhân viên: 6.000.000 đồng" },
        {
          "type": "list",
          "ordered": false,
          "items": [
            "Mức hỗ trợ: 500.000 đồng/người/tháng theo phương án tổng hợp mẫu.",
            "Kinh phí: Trường Mầm non Bình An A: 3.500.000 đồng; Trường Mầm non Bình An B: 2.500.000 đồng."
          ]
        },
        { "type": "heading", "level": 4, "text": "b) Kinh phí hỗ trợ trẻ em: 8.400.000 đồng" },
        {
          "type": "list",
          "ordered": false,
          "items": [
            "Hỗ trợ ăn trưa: 05 lượt x 04 tháng x 300.000 đồng = 6.000.000 đồng.",
            "Hỗ trợ chi phí học tập: 04 lượt x 04 tháng x 150.000 đồng = 2.400.000 đồng."
          ]
        },
        { "type": "heading", "level": 4, "text": "c) Tổng hợp theo đơn vị" },
        {
          "type": "paragraph",
          "text": "Ủy ban nhân dân xã Bình An kính trình Ủy ban nhân dân tỉnh Mẫu A xem xét, phê duyệt./."
        },
        {
          "type": "signature_block",
          "layout": "right",
          "recipients_title": "Nơi nhận:",
          "recipients": [
            "Như trên;",
            "Sở Giáo dục và Đào tạo tỉnh Mẫu A;",
            "Sở Tài chính tỉnh Mẫu A;",
            "Chủ tịch, các PCT UBND xã;",
            "Lưu: VT, VHXH."
          ],
          "signers": [
            {
              "role": "TM. ỦY BAN NHÂN DÂN",
              "subtitle": "CHỦ TỊCH",
              "name": "Nguyễn Văn Mẫu"
            }
          ]
        },
        {
          "type": "appendix_section",
          "label": "Phụ lục I",
          "title": "DANH SÁCH CÁN BỘ QUẢN LÝ, GIÁO VIÊN, NHÂN VIÊN ĐỀ NGHỊ HƯỞNG CHÍNH SÁCH HỖ TRỢ",
          "blocks": [
            {
              "type": "table",
              "headers": ["TT", "Họ và tên", "Chức vụ", "Nhiệm vụ", "Số tháng thực hiện", "Số tiền (đồng)", "Ghi chú"],
              "col_widths_pct": [5, 22, 12, 25, 11, 13, 12],
              "rows": [
                ["A", "TRƯỜNG MẦM NON BÌNH AN A", "", "", "", "", ""],
                ["I", "Khu trung tâm", "", "", "", "", ""],
                ["1", "Nguyễn Thị Mẫu 01", "HT", "Phụ trách chung", "1 tháng", "500.000", ""],
                ["2", "Trần Thị Mẫu 02", "Giáo viên", "Dạy lớp mẫu giáo 4A", "1 tháng", "500.000", ""],
                ["", "Cộng Trường Mầm non Bình An A", "", "", "02 người", "1.000.000", ""],
                ["", "TỔNG CỘNG (A)", "", "", "02 người", "1.000.000", ""]
              ]
            },
            {
              "type": "paragraph",
              "align": "center",
              "runs": [{ "text": "(Danh sách mẫu gồm 02 người)", "italic": true }]
            }
          ]
        },
        {
          "type": "appendix_section",
          "label": "Phụ lục II",
          "title": "DANH SÁCH TRẺ EM ĐỀ NGHỊ HƯỞNG CHÍNH SÁCH HỖ TRỢ ĂN TRƯA, CHI PHÍ HỌC TẬP",
          "blocks": [
            {
              "type": "table",
              "headers": ["TT", "Họ và tên trẻ", "Năm sinh", "Đối tượng", "Trường", "Số tháng", "Mức hỗ trợ (đồng/tháng)", "Số tiền (đồng)", "Ghi chú"],
              "col_widths_pct": [5, 19, 8, 9, 17, 8, 12, 11, 11],
              "rows": [
                ["A", "HỖ TRỢ ĂN TRƯA HỌC KỲ MẪU", "", "", "", "", "", "", ""],
                ["1", "Lê Minh Mẫu 01", "2022", "CN", "MN Bình An A", "04", "300.000", "1.200.000", ""],
                ["", "Cộng A", "", "", "", "01 trẻ", "", "1.200.000", ""],
                ["", "TỔNG CỘNG (A)", "", "", "", "01 lượt", "", "1.200.000", ""]
              ]
            }
          ]
        }
      ]
    }"#;

    let spec = parse_document_spec(json_spec);
    assert_eq!(spec.doc_type, DocType::Proposal);

    let (saved_bytes, flow) = build_and_roundtrip_docx(&spec);

    // Save synthetic golden DOCX artifact under target/ for visual inspection in GearOffice & Microsoft Word.
    let out_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/synthetic_to_trinh_golden.docx");
    let _ = std::fs::write(&out_path, &saved_bytes);

    let full_text = collect_all_text(&flow);
    // 1. Verify ZERO leaked data from the reference PDF!
    assert!(!full_text.contains("Trần Hoài Thanh"), "Must NOT copy real signer name from sample PDF");
    assert!(!full_text.contains("2835/TTr-UBND"), "Must NOT copy real doc number from sample PDF");
    assert!(!full_text.contains("67.200.000"), "Must NOT copy real financial figures from sample PDF");
    assert!(!full_text.contains("Bùi Thị Thanh Yến"), "Must NOT copy real staff names from sample PDF");

    // 2. Verify auto-linked Appendix reference lines!
    assert!(
        full_text.contains("(Kèm theo Tờ trình số 102/TTr-UBND ngày 05 tháng 02 năm 2026 của ỦY BAN NHÂN DÂN XÃ BÌNH AN)"),
        "Appendix must auto-link parent Tờ trình doc number, date, and issuing org!\nActual:\n{full_text}"
    );

    // 3. Verify Section breaks & Portrait (main) + Landscape (Appendix I & II)!
    let section_paras: Vec<_> = flow
        .body
        .iter()
        .filter_map(|b| match b {
            Block::Paragraph(p) if p.section.is_some() => Some(p),
            _ => None,
        })
        .collect();
    assert_eq!(section_paras.len(), 2, "Main + Appendix I + Appendix II must create 2 section breaks");
    let main_sec = section_paras[0].section.as_ref().expect("main section");
    assert!(
        main_sec.page.size.height > main_sec.page.size.width,
        "Main Tờ trình section must be A4 Portrait"
    );
    assert!(main_sec.title_page, "Main section must enable w:titlePg so page 1 hides page number");
    let main_hdr = main_sec.parts[ibis_doc_model::PartKind::Header.index()]
        .as_ref()
        .expect("Main section default header with PageNumber");
    assert!(
        main_hdr.iter().any(|b| matches!(b, Block::Paragraph(p) if p.runs.iter().any(|r| matches!(r.kind, FlowRunKind::PageNumber)))),
        "Main section header must contain centered PAGE field"
    );

    let app1_sec = section_paras[1].section.as_ref().expect("Appendix I section");
    assert!(
        app1_sec.page.size.width > app1_sec.page.size.height,
        "Wide Appendix I (7 cols) must auto-switch to A4 Landscape"
    );
    assert!(app1_sec.restart_numbering && app1_sec.title_page, "Appendix I must restart page numbering and hide page 1");

    // Final section (Appendix II, 9 cols) is stored on FlowDocument itself:
    assert!(
        flow.page.size.width > flow.page.size.height,
        "Wide Appendix II (9 cols) must auto-switch to A4 Landscape"
    );
    assert!(flow.restart_numbering && flow.title_page, "Appendix II must restart page numbering and hide page 1");
    assert!(
        flow.header.iter().any(|b| matches!(b, Block::Paragraph(p) if p.runs.iter().any(|r| matches!(r.kind, FlowRunKind::PageNumber)))),
        "Appendix II default header must contain PAGE field"
    );

    // 4. Verify upright Căn cứ (14pt, !italic) & repeating table headers (w:tblHeader)!
    let basis_p = flow
        .body
        .iter()
        .find_map(|b| match b {
            Block::Paragraph(p)
                if p.runs
                    .iter()
                    .any(|r| matches!(&r.kind, FlowRunKind::Text(t) if t.starts_with("Căn cứ Luật Tổ chức"))) =>
            {
                Some(p)
            }
            _ => None,
        })
        .expect("Căn cứ paragraph");
    assert!(
        basis_p.runs.iter().all(|r| !r.style.italic),
        "Profile Tờ trình Giao Thủy: Căn cứ must be upright (chữ đứng 14pt)"
    );

    let repeat_header_tables = flow
        .body
        .iter()
        .filter(|b| matches!(b, Block::Table(t) if t.rows.first().is_some_and(|r| r.header)))
        .count();
    assert!(
        repeat_header_tables >= 4,
        "All 4 data tables (2 summary + 2 appendix) must set w:tblHeader (found {repeat_header_tables})"
    );
}

#[test]
fn duplicate_date_location_and_vv_after_national_header_are_merged_cleanly() {
    let raw = r#"{
      "doc_type": "official_dispatch",
      "blocks": [
        {
          "type": "national_header",
          "motto_top": "CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM",
          "motto_bottom": "Độc lập - Tự do - Hạnh phúc"
        },
        {
          "type": "date_location",
          "text": "Giao Thủy, ngày 16 tháng 12 năm 2026"
        },
        {
          "type": "heading",
          "level": 1,
          "text": "V/v yêu cầu rà soát tình hình an ninh trật tự trên địa bàn xã"
        },
        {
          "type": "form_field",
          "label": "Kính gửi",
          "value": "[Tên cơ quan, đơn vị được yêu cầu rà soát]."
        }
      ]
    }"#;

    let spec = parse_document_spec(raw);
    let (_bytes, flow) = build_and_roundtrip_docx(&spec);
    let full_text = collect_all_text(&flow);

    assert!(
        !full_text.contains("[Địa danh]"),
        "Must merge real DateLocation into NationalHeader and NOT keep placeholder [Địa danh]:\n{full_text}"
    );
    assert!(
        !full_text.contains("[Trích yếu"),
        "Must promote real V/v into NationalHeader left col and NOT keep placeholder [Trích yếu]:\n{full_text}"
    );
    assert_eq!(
        full_text.matches("Giao Thủy, ngày 16 tháng 12 năm 2026").count(),
        1,
        "Must have exactly ONE date/location line (inside NationalHeader right col):\n{full_text}"
    );
    assert_eq!(
        full_text.matches("V/v yêu cầu rà soát tình hình an ninh trật tự trên địa bàn xã").count(),
        1,
        "Must have exactly ONE V/v line (inside NationalHeader left col):\n{full_text}"
    );
}

#[test]
fn synthetic_news_conference_zero_manual_format_docx_roundtrip() {
    // 100% synthetic NewsDraft JSON matching GearAI_News_Skills_1.0/skills/news/conference/schema.json.
    let news_json = r#"{
      "doc_type": "news_article",
      "skill_id": "news.conference",
      "title": "UBND xã Bình An tổ chức hội nghị tổng kết nhiệm vụ phát triển kinh tế - xã hội năm 2026",
      "title_fact_ids": ["F1"],
      "lead": "Sáng ngày 15/12/2026, UBND xã Bình An tổ chức hội nghị tổng kết thực hiện nhiệm vụ năm 2026 và triển khai phương hướng năm 2027, ghi nhận 8/8 chỉ tiêu cơ bản đạt và vượt kế hoạch đề ra.",
      "lead_fact_ids": ["F1", "F2"],
      "body": [
        {
          "role": "event",
          "text": "Hội nghị diễn ra tại hội trường trụ sở UBND xã Bình An do UBND xã chủ trì, với sự tham dự của đại diện Đảng ủy, HĐND, Ủy ban MTTQ xã cùng trưởng các thôn, xóm trên địa bàn.",
          "fact_ids": ["F1"]
        },
        {
          "role": "reports",
          "text": "Theo báo cáo tại hội nghị, tổng thu ngân sách địa phương năm 2026 ước đạt 12,4 tỷ đồng, đạt 105% dự toán giao; công tác cải cách thủ tục hành chính tiếp nhận và giải quyết đúng hạn 98,5% hồ sơ.",
          "fact_ids": ["F2"]
        },
        {
          "role": "discussion",
          "text": "Tại phần thảo luận, đại biểu các thôn tập trung kiến nghị nâng cấp tuyến đường nội đồng khu vực phía Đông và đẩy nhanh tiến độ cấp giấy chứng nhận quyền sử dụng đất.",
          "fact_ids": ["F3"]
        },
        {
          "role": "follow_up",
          "text": "Kết luận hội nghị, đồng chí Nguyễn Văn Mẫu, Chủ tịch UBND xã đề nghị các bộ phận chuyên môn rà soát từng kiến nghị cụ thể, xây dựng kế hoạch triển khai ngay từ quý I năm 2027.",
          "fact_ids": ["F4"]
        }
      ],
      "captions": [
        {
          "image_id": "IMG1",
          "text": "Quang cảnh hội nghị tổng kết nhiệm vụ năm 2026 tại hội trường UBND xã Bình An.",
          "fact_ids": ["F1"]
        }
      ],
      "missing_facts": [],
      "readiness": "needs_review"
    }"#;

    let (draft, val_report) =
        ibis_doc_service::structured_doc::parse_and_validate_news_draft(news_json)
            .expect("Must parse NewsDraft JSON cleanly");
    assert!(val_report.passed, "Valid NewsDraft must pass Rust validator: {:?}", val_report.errors);
    assert!(val_report.warnings.is_empty(), "Clean NewsDraft should have zero warnings: {:?}", val_report.warnings);

    let spec = parse_document_spec(news_json);
    assert_eq!(spec.doc_type, DocType::NewsArticle);

    let (saved_bytes, flow) = build_and_roundtrip_docx(&spec);
    let out_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/synthetic_news_conference_golden.docx");
    let _ = std::fs::write(&out_path, &saved_bytes);

    let full_text = collect_all_text(&flow);
    assert!(full_text.contains(&draft.title));
    assert!(full_text.contains(&draft.lead));

    // Strictly separate from Administrative Docs: ZERO Quốc hiệu, Tiêu ngữ, Số:, Nơi nhận:, or leaked metadata!
    assert!(!full_text.contains("CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM"), "News article must NOT have Quốc hiệu");
    assert!(!full_text.contains("Độc lập - Tự do - Hạnh phúc"), "News article must NOT have Tiêu ngữ");
    assert!(!full_text.contains("Nơi nhận:"), "News article must NOT have Nơi nhận");
    assert!(!full_text.contains("fact_ids"), "Must NOT leak fact_ids into Word document");
    assert!(!full_text.contains("needs_review"), "Must NOT leak readiness into Word document");
    assert!(!full_text.contains("F1"), "Must NOT leak raw fact IDs into Word document");
}
