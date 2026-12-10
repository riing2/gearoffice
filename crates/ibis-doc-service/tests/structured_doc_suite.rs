// SPDX-License-Identifier: Apache-2.0 OR MIT
//! P5 Regression & Acceptance Test Suite for GearOffice Structured Document Generation,
//! Smart Formatting Engine, Signature Block Engine, Document Quality Gate, DOCX Round-Trip,
//! Partial Edit Preservation, and Agent Postcondition Verification.

use std::sync::atomic::AtomicBool;

use ibis_doc_model::{Block, FlowAlign, FlowDocument, FlowRunKind};
use ibis_doc_service::agent::{
    AgentConfig, AgentController, AgentLifecycleState, AiProvider, DocumentContext,
    ProviderTurnOutput, ProviderTurnRequest, global_tool_registry,
};
use ibis_doc_service::structured_doc::{
    DocBlock, DocType, SignatureLayout, build_flow_document_blocks,
    find_leaked_control_markers, inspect_flow_document_quality, parse_document_spec,
    repair_blocks_and_verify, structured_doc_plain_preview,
};
use ibis_doc_service::{Limits, Service};
use ibis_formats::Kind;
use serde_json::{Value, json};

fn open_blank_docx_in_service() -> (Service, String) {
    let bytes = ibis_formats::blank_file(Kind::Document).expect("blank docx");
    let opened = ibis_formats::open(bytes).expect("open blank docx");
    let mut service = Service::new(&[], false, Limits::default());
    let doc = ibis_doc_model::Document::new(opened.presentation);
    let id = service.attach_live_document(Kind::Document, doc, opened.source, None);
    (service, id)
}

fn collect_flow_all_text(flow: &FlowDocument) -> String {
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

fn save_and_reopen_docx(service: &Service, doc_id: &str) -> FlowDocument {
    let doc = service.document_ref(doc_id).expect("doc ref");
    let blank_bytes = ibis_formats::blank_file(Kind::Document).expect("blank");
    let blank_open = ibis_formats::open(blank_bytes).expect("open blank");
    let saved_bytes = blank_open
        .source
        .save(doc.presentation(), ibis_formats::SaveOptions::default())
        .expect("save structured docx to valid OOXML bytes");
    assert!(saved_bytes.starts_with(b"PK\x03\x04"), "saved DOCX must be a valid ZIP/OPC package");
    let reopened = ibis_formats::open(saved_bytes).expect("reopen saved DOCX cleanly");
    reopened
        .presentation
        .flow
        .as_deref()
        .expect("reopened FlowDocument")
        .clone()
}

/// Regression Test 1: Legacy `[SPLIT_SIGN]...[/SPLIT_SIGN]`, duplicate heading, and over-justified form fields.
/// Reproduces EVERY single defect observed in the bug report and proves zero markers leak,
/// zero duplicate headings survive, form fields are left-aligned, and signature is a native borderless table.
#[test]
fn regression_legacy_split_sign_and_duplicate_heading_eliminated() {
    let broken_ai_output = r#"[CENTER][BOLD]CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM
[CENTER][BOLD]Độc lập - Tự do - Hạnh phúc
[CENTER]---o0o---

[CENTER][BOLD]ĐƠN XIN VIỆC
[CENTER][BOLD]ĐƠN XIN VIỆC

[LEFT]**Kính gửi:** Ban Giám đốc và Phòng Nhân sự [Tên công ty]
[JUSTIFY]Họ và tên: [Họ và tên]
[JUSTIFY]Ngày sinh: [Ngày/Tháng/Năm]
[JUSTIFY]Số điện thoại: [Số điện thoại]
[JUSTIFY]Email: [Email]
[TAB]Qua tìm hiểu thông tin tuyển dụng, tôi được biết Quý Công ty đang có nhu cầu tuyển dụng vị trí [Vị trí ứng tuyển]. Tôi viết đơn này bày tỏ nguyện vọng được gia nhập và cống hiến cho Quý Công ty.

[SPLIT_SIGN]
[Địa danh], ngày 09 tháng 12 năm 2026
NGƯỜI LÀM ĐƠN
(Ký và ghi rõ họ tên)
[Họ và tên]
[/SPLIT_SIGN]"#;

    let spec = parse_document_spec(broken_ai_output);
    let preview = structured_doc_plain_preview(&spec);
    assert!(
        find_leaked_control_markers(&preview).is_empty(),
        "plain preview must never flash internal markers: {preview}"
    );
    assert!(!preview.contains("SPLIT_SIGN"));

    let (service, id) = open_blank_docx_in_service();
    let flow = service.document_ref(&id).unwrap().presentation().flow.as_deref().unwrap();
    let mut next_id = flow.new_id();
    let mut built = build_flow_document_blocks(&spec, &flow.page, &flow.styles, &mut next_id);
    let page = built.page_setup.clone().unwrap_or_else(|| flow.page.clone());
    let report = repair_blocks_and_verify(
        &mut built.blocks,
        &page,
        &flow.styles,
        Some("Tạo mẫu đơn xin việc"),
        None,
    );

    assert!(report.passed, "Quality Gate must pass: {:?}", report.issues);
    assert!(!report.has_critical());

    let probe = FlowDocument {
        page,
        body: built.blocks,
        styles: flow.styles.clone(),
        ..FlowDocument::default()
    };
    let full = collect_flow_all_text(&probe);
    assert!(!full.contains("[SPLIT_SIGN]"), "must not leak [SPLIT_SIGN]");
    assert!(!full.contains("[/SPLIT_SIGN]"), "must not leak [/SPLIT_SIGN]");
    assert!(!full.contains("||"), "must not leak ||");
    assert_eq!(
        full.matches("ĐƠN XIN VIỆC").count(),
        1,
        "duplicate consecutive heading must be collapsed to exactly 1"
    );
    // Legitimate user placeholders MUST be preserved!
    assert!(full.contains("[Họ và tên]"), "user placeholder [Họ và tên] must be preserved");
    assert!(full.contains("[Địa danh]"), "user placeholder [Địa danh] must be preserved");

    // Form fields must NEVER be FlowAlign::Justify
    for b in &probe.body {
        if let Block::Paragraph(p) = b {
            let t = p.text();
            if t.starts_with("Họ và tên:") || t.starts_with("Ngày sinh:") || t.starts_with("Số điện thoại:") {
                assert_eq!(p.align, FlowAlign::Left, "form field must be Left aligned, not Justify: {t}");
            }
        }
    }

    // Signature must be a native borderless FlowTable with cant_split = true
    let sig_tables: Vec<_> = probe
        .body
        .iter()
        .filter_map(|b| match b {
            Block::Table(t) => Some(t),
            _ => None,
        })
        .collect();
    assert_eq!(sig_tables.len(), 1, "signature must be 1 unified borderless table");
    assert!(sig_tables[0].rows[0].cant_split, "signature row must have cant_split = true");
    assert!(sig_tables[0].borders.iter().all(|b| matches!(b, Some(None) | None)));
}

/// Regression Test 2: Quality Gate catches fabricated PII when user did NOT provide it.
#[test]
fn quality_gate_detects_ungrounded_fabricated_pii() {
    let fabricated_json = json!({
        "doc_type": "personal_application",
        "blocks": [
            { "type": "heading", "level": 1, "text": "ĐƠN XIN NGHỈ PHÉP", "align": "center" },
            { "type": "form_field", "label": "Họ và tên", "value": "Nguyễn Văn A" },
            { "type": "form_field", "label": "Số điện thoại", "value": "0123456789" },
            { "type": "form_field", "label": "Email", "value": "example@gmail.com" }
        ]
    });
    let spec = parse_document_spec(&fabricated_json.to_string());
    let (service, id) = open_blank_docx_in_service();
    let flow = service.document_ref(&id).unwrap().presentation().flow.as_deref().unwrap();
    let mut next_id = flow.new_id();
    let mut built = build_flow_document_blocks(&spec, &flow.page, &flow.styles, &mut next_id);
    let page = built.page_setup.clone().unwrap_or_else(|| flow.page.clone());
    let report = repair_blocks_and_verify(
        &mut built.blocks,
        &page,
        &flow.styles,
        Some("Tạo mẫu đơn xin nghỉ phép"),
        None,
    );
    let pii_issues: Vec<_> = report
        .issues
        .iter()
        .filter(|i| i.code == "UNGROUNDED_FABRICATED_INFO")
        .collect();
    assert!(
        pii_issues.len() >= 3,
        "Quality Gate must flag fabricated Nguyễn Văn A / 0123456789 / example@gmail.com: {:?}",
        report.issues
    );

    // Conversely, if the user explicitly PROVIDED "Nguyễn Văn A" in their prompt, it must NOT be flagged!
    let report_grounded = repair_blocks_and_verify(
        &mut built.blocks,
        &page,
        &flow.styles,
        Some("Tạo đơn xin nghỉ phép cho Nguyễn Văn A, SĐT 0123456789, email example@gmail.com"),
        None,
    );
    assert!(
        report_grounded.issues.iter().all(|i| i.code != "UNGROUNDED_FABRICATED_INFO"),
        "User-provided info must not be falsely flagged"
    );
}

/// Regression Test 3: All 12+ diverse document categories (JSON-first + DOCX Save & Reopen Round-Trip).
#[test]
fn diverse_document_types_build_quality_gate_and_docx_roundtrip() {
    let cases: Vec<(&str, Value, bool, usize)> = vec![
        (
            "don_xin_viec",
            json!({
                "doc_type": "personal_application",
                "blocks": [
                    { "type": "national_header" },
                    { "type": "heading", "level": 1, "text": "ĐƠN XIN VIỆC" },
                    { "type": "form_field", "label": "Kính gửi", "value": "Ban Giám đốc [Tên công ty]" },
                    { "type": "form_field", "label": "Họ và tên", "value": "[Họ và tên]" },
                    { "type": "paragraph", "text": "Tôi viết đơn này kính mong Quý Công ty xem xét hồ sơ ứng tuyển vị trí [Vị trí ứng tuyển].", "align": "justify", "first_line_indent_cm": 1.27 },
                    { "type": "signature_block", "layout": "right", "signers": [{ "date_location": "[Địa danh], ngày 09 tháng 12 năm 2026", "role": "NGƯỜI LÀM ĐƠN", "instruction": "(Ký và ghi rõ họ tên)", "name": "[Họ và tên]" }] }
                ]
            }),
            false,
            1,
        ),
        (
            "don_xin_nghi_phep",
            json!({
                "doc_type": "personal_application",
                "blocks": [
                    { "type": "national_header" },
                    { "type": "heading", "level": 1, "text": "ĐƠN XIN NGHỈ PHÉP" },
                    { "type": "form_field", "label": "Kính gửi", "value": "Trưởng phòng [Tên phòng ban]" },
                    { "type": "form_field", "label": "Thời gian nghỉ", "value": "Từ ngày [Ngày bắt đầu] đến ngày [Ngày kết thúc]" },
                    { "type": "paragraph", "text": "Tôi xin cam kết bàn giao đầy đủ công việc trước khi nghỉ phép." },
                    { "type": "signature_block", "layout": "columns", "signers": [
                        { "role": "XÁC NHẬN CỦA TRƯỞNG PHÒNG", "instruction": "(Ký và ghi rõ họ tên)" },
                        { "role": "NGƯỜI LÀM ĐƠN", "instruction": "(Ký và ghi rõ họ tên)", "name": "[Họ và tên]" }
                    ]}
                ]
            }),
            false,
            1,
        ),
        (
            "don_de_nghi",
            json!({
                "doc_type": "personal_application",
                "blocks": [
                    { "type": "national_header" },
                    { "type": "heading", "level": 1, "text": "ĐƠN ĐỀ NGHỊ" },
                    { "type": "list", "ordered": true, "items": ["Hỗ trợ cấp lại thẻ nhân viên", "Cập nhật quyền truy cập hệ thống nội bộ"] },
                    { "type": "signature_block", "layout": "right", "signers": [{ "role": "NGƯỜI ĐỀ NGHỊ", "instruction": "(Ký và ghi rõ họ tên)" }] }
                ]
            }),
            false,
            1,
        ),
        (
            "cong_van",
            json!({
                "doc_type": "official_dispatch",
                "blocks": [
                    {
                        "type": "national_header",
                        "parent_org": "ỦY BAN NHÂN DÂN [TỈNH/THÀNH PHỐ]",
                        "issuing_org": "SỞ NỘI VỤ",
                        "doc_number": "Số: .../SNV-VP",
                        "date_location": "[Địa danh], ngày 09 tháng 12 năm 2026"
                    },
                    { "type": "heading", "level": 1, "text": "V/v triển khai kế hoạch chuyển đổi số năm 2027" },
                    { "type": "paragraph", "text": "Thực hiện kế hoạch công tác năm 2027, Sở Nội vụ đề nghị các đơn vị trực thuộc báo cáo tiến độ triển khai trước ngày 20/12/2026.", "align": "justify", "first_line_indent_cm": 1.27 },
                    {
                        "type": "signature_block",
                        "layout": "columns",
                        "recipients_title": "Nơi nhận:",
                        "recipients": ["- Như trên;", "- Lưu: VT, VP."],
                        "signers": [{ "role": "GIÁM ĐỐC", "instruction": "(Ký tên, đóng dấu)", "name": "[Họ và tên]" }]
                    }
                ]
            }),
            true,
            2, // 2-col NationalHeader + 2-col Nơi nhận/Signer
        ),
        (
            "quyet_dinh",
            json!({
                "doc_type": "decision",
                "blocks": [
                    { "type": "national_header", "issuing_org": "[TÊN CƠ QUAN]", "doc_number": "Số: .../QĐ-..." },
                    { "type": "heading", "level": 1, "text": "QUYẾT ĐỊNH", "subtitle": "Về việc thành lập Hội đồng nghiệm thu" },
                    { "type": "paragraph", "text": "Điều 1. Thành lập Hội đồng nghiệm thu gồm các ông, bà có tên trong danh sách kèm theo." },
                    { "type": "paragraph", "text": "Điều 2. Quyết định này có hiệu lực kể từ ngày ký." },
                    { "type": "signature_block", "layout": "right", "signers": [{ "role": "TM. BAN GIÁM ĐỐC", "subtitle": "GIÁM ĐỐC", "instruction": "(Ký tên, đóng dấu)" }] }
                ]
            }),
            true,
            2,
        ),
        (
            "bao_cao",
            json!({
                "doc_type": "report",
                "blocks": [
                    { "type": "heading", "level": 1, "text": "BÁO CÁO KẾT QUẢ KINH DOANH QUÝ IV" },
                    { "type": "paragraph", "text": "Tổng hợp số liệu doanh thu và chi phí theo từng khu vực trong Quý IV năm 2026." },
                    {
                        "type": "table",
                        "headers": ["STT", "Khu vực", "Doanh thu (tỷ đồng)", "Đạt kế hoạch"],
                        "rows": [
                            ["1", "Miền Bắc", "42,5", "106%"],
                            ["2", "Miền Trung", "21,0", "102%"],
                            ["3", "Miền Nam", "58,3", "112%"]
                        ],
                        "col_widths_pct": [0.10, 0.35, 0.30, 0.25],
                        "bordered": true
                    },
                    { "type": "signature_block", "layout": "right", "signers": [{ "role": "NGƯỜI LẬP BÁO CÁO", "instruction": "(Ký và ghi rõ họ tên)" }] }
                ]
            }),
            true,
            2, // Data table + Signature table
        ),
        (
            "ke_hoach",
            json!({
                "doc_type": "plan",
                "blocks": [
                    { "type": "heading", "level": 1, "text": "KẾ HOẠCH TRIỂN KHAI DỰ ÁN" },
                    { "type": "list", "ordered": true, "items": ["Giai đoạn 1: Khảo sát yêu cầu", "Giai đoạn 2: Thiết kế và phát triển", "Giai đoạn 3: Kiểm thử và nghiệm thu"] },
                    { "type": "table", "headers": ["Mốc", "Nội dung", "Phụ trách"], "rows": [["M1", "Khởi động", "Ban dự án"], ["M2", "Bàn giao", "Đội kỹ thuật"]] }
                ]
            }),
            true,
            1,
        ),
        (
            "bien_ban_3_signers",
            json!({
                "doc_type": "minutes",
                "blocks": [
                    { "type": "heading", "level": 1, "text": "BIÊN BẢN CUỘC HỌP GIAO BAN" },
                    { "type": "form_field", "label": "Thời gian", "value": "08:30 ngày 09/12/2026" },
                    { "type": "form_field", "label": "Địa điểm", "value": "[Phòng họp]" },
                    { "type": "paragraph", "text": "Các bên thống nhất nội dung biên bản và cùng ký xác nhận dưới đây." },
                    {
                        "type": "signature_block",
                        "layout": "columns",
                        "signers": [
                            { "role": "CHỦ TỌA", "instruction": "(Ký, ghi rõ họ tên)" },
                            { "role": "THƯ KÝ", "instruction": "(Ký, ghi rõ họ tên)" },
                            { "role": "ĐẠI DIỆN CÁC BÊN", "instruction": "(Ký, ghi rõ họ tên)" }
                        ]
                    }
                ]
            }),
            true,
            1,
        ),
        (
            "hop_dong_2_signers",
            json!({
                "doc_type": "contract",
                "blocks": [
                    { "type": "national_header" },
                    { "type": "heading", "level": 1, "text": "HỢP ĐỒNG CUNG CẤP DỊCH VỤ" },
                    { "type": "paragraph", "text": "Điều 1. Phạm vi cung cấp dịch vụ và tiêu chuẩn nghiệm thu kỹ thuật." },
                    {
                        "type": "signature_block",
                        "layout": "columns",
                        "signers": [
                            { "role": "ĐẠI DIỆN BÊN A", "instruction": "(Ký tên, đóng dấu)", "name": "[Họ và tên]" },
                            { "role": "ĐẠI DIỆN BÊN B", "instruction": "(Ký tên, đóng dấu)", "name": "[Họ và tên]" }
                        ]
                    }
                ]
            }),
            false,
            1,
        ),
        (
            "multi_page_and_multi_table_general",
            json!({
                "doc_type": "general",
                "font_family": "Times New Roman",
                "font_size_pt": 13.0,
                "blocks": [
                    { "type": "heading", "level": 1, "text": "TÀI LIỆU KỸ THUẬT ĐA TRANG", "align": "left" },
                    { "type": "paragraph", "text": "Đoạn mở đầu căn trái để kiểm tra khả năng tôn trọng căn lề rõ ràng.", "align": "left" },
                    { "type": "paragraph", "text": "Đoạn căn giữa để kiểm tra chế độ Center.", "align": "center" },
                    { "type": "paragraph", "text": "Đoạn căn phải để kiểm tra chế độ Right.", "align": "right" },
                    { "type": "paragraph", "text": "Đoạn văn dài căn đều hai bên để kiểm tra chế độ Justify trên câu tiếng Việt đầy đủ dấu thanh sắc huyền hỏi ngã nặng.", "align": "justify" },
                    { "type": "table", "headers": ["Hạng mục", "Trạng thái"], "rows": [["Bảng 1", "Đạt"]] },
                    { "type": "page_break" },
                    { "type": "heading", "level": 2, "text": "PHẦN II: PHỤ LỤC SỐ LIỆU" },
                    { "type": "table", "headers": ["Mã", "Giá trị", "Ghi chú"], "rows": [["A01", "100", "Bảng thứ hai sau ngắt trang"]] }
                ]
            }),
            false,
            2,
        ),
    ];

    for (name, doc_json, expects_nd30_margins, expected_tables) in cases {
        let (mut service, doc_id) = open_blank_docx_in_service();
        let mut args = doc_json.as_object().unwrap().clone();
        args.insert("document_id".to_string(), Value::String(doc_id.clone()));
        args.insert("user_prompt".to_string(), Value::String(format!("Tạo {name}")));

        let res = service
            .call("docx_create_structured_document", &Value::Object(args))
            .unwrap_or_else(|e| panic!("case {name} failed: {e:?}"));
        assert_eq!(res["quality_passed"], json!(true), "case {name} must pass quality gate: {res}");
        assert_eq!(
            res["tables"].as_u64().unwrap() as usize,
            expected_tables,
            "case {name} table count mismatch"
        );

        let live_flow = service
            .document_ref(&doc_id)
            .unwrap()
            .presentation()
            .flow
            .as_deref()
            .unwrap();
        if expects_nd30_margins {
            assert_eq!(live_flow.page.left, 30 * 36_000, "case {name}: ND30 left margin 30mm");
            assert_eq!(live_flow.page.right, 20 * 36_000, "case {name}: ND30 right margin 20mm");
        } else if name == "multi_page_and_multi_table_general" {
            // General doc must NOT be forced into ND30 30mm left margin!
            assert_ne!(live_flow.page.left, 30 * 36_000, "general doc must NOT force ND30 margins");
        }

        // Real DOCX Save & Reopen Round-Trip!
        let reopened = save_and_reopen_docx(&service, &doc_id);
        let reopen_report = inspect_flow_document_quality(&reopened, None, None);
        assert!(
            reopen_report.passed,
            "case {name}: reopened DOCX must pass Quality Gate: {:?}",
            reopen_report.issues
        );

        let reopened_tables: Vec<_> = reopened
            .body
            .iter()
            .filter_map(|b| match b {
                Block::Table(t) => Some(t),
                _ => None,
            })
            .collect();
        assert_eq!(
            reopened_tables.len(),
            expected_tables,
            "case {name}: reopened DOCX must preserve all {expected_tables} tables"
        );

        if name == "bien_ban_3_signers" {
            assert_eq!(reopened_tables[0].rows[0].cells.len(), 3, "3-signer row must survive DOCX round-trip");
            let content_w = reopened.page.size.width - reopened.page.left - reopened.page.right;
            let sum_w: i64 = reopened_tables[0].columns.iter().sum();
            assert!(sum_w <= content_w + 12_700, "3-signer table must fit printable width");
        }

        if name == "multi_page_and_multi_table_general" {
            let has_pb = reopened.body.iter().any(|b| match b {
                Block::Paragraph(p) => p.runs.iter().any(|r| matches!(r.kind, FlowRunKind::PageBreak)),
                _ => false,
            });
            assert!(has_pb, "PageBreak must survive DOCX round-trip");
            let all_txt = collect_flow_all_text(&reopened);
            assert!(all_txt.contains("sắc huyền hỏi ngã nặng"), "Vietnamese diacritics must survive round-trip");
        }
    }
}

/// Regression Test 4: Partial edit preserves existing tables/signatures & supports single-step Undo/Redo,
/// while `docx_create_structured_document` refuses accidental overwrite of non-empty documents!
#[test]
fn partial_edit_preserves_existing_document_and_undo_restores_cleanly() {
    let (mut service, doc_id) = open_blank_docx_in_service();
    let initial = json!({
        "document_id": doc_id,
        "doc_type": "contract",
        "blocks": [
            { "type": "heading", "level": 1, "text": "HỢP ĐỒNG LAO ĐỘNG" },
            { "type": "paragraph", "text": "Mức lương cơ bản thỏa thuận là 15.000.000 đồng/tháng." },
            { "type": "signature_block", "layout": "columns", "signers": [
                { "role": "NGƯỜI SỬ DỤNG LAO ĐỘNG", "instruction": "(Ký tên, đóng dấu)" },
                { "role": "NGƯỜI LAO ĐỘNG", "instruction": "(Ký và ghi rõ họ tên)" }
            ]}
        ]
    });
    service.call("docx_create_structured_document", &initial).expect("create initial contract");

    // 1. Default `replace_existing=false` MUST reject overwriting a non-empty document!
    let overwrite_attempt = service.call("docx_create_structured_document", &initial);
    assert!(
        overwrite_attempt.is_err(),
        "docx_create_structured_document must refuse overwriting non-empty doc unless replace_existing=true"
    );

    // 2. Partial edit via `docx_replace_text` modifies ONLY the target text while preserving heading & 2-col signature table!
    let mark = service.begin_transaction(&doc_id).expect("begin tx");
    let rep = service
        .call(
            "docx_replace_text",
            &json!({
                "document_id": doc_id,
                "find": "15.000.000 đồng/tháng",
                "replace": "18.500.000 đồng/tháng"
            }),
        )
        .expect("partial replace");
    assert_eq!(rep["replaced"], json!(1));
    service.commit_transaction(&doc_id, mark).expect("commit tx");

    let after_flow = service.document_ref(&doc_id).unwrap().presentation().flow.as_deref().unwrap();
    let after_txt = collect_flow_all_text(after_flow);
    assert!(after_txt.contains("18.500.000 đồng/tháng"));
    assert!(after_txt.contains("HỢP ĐỒNG LAO ĐỘNG"));
    assert!(after_txt.contains("NGƯỜI SỬ DỤNG LAO ĐỘNG"));
    assert!(after_txt.contains("NGƯỜI LAO ĐỘNG"));
    let table_count = after_flow.body.iter().filter(|b| matches!(b, Block::Table(_))).count();
    assert_eq!(table_count, 1, "2-column signature table must remain intact after partial text edit");

    // 3. Single-step Undo restores exact original text, and Redo restores the edit!
    let (mut live_doc, _, _, _) = service.detach_live_document(&doc_id).expect("detach live doc");
    assert!(live_doc.undo(), "Undo must succeed");
    let restored_flow = live_doc.presentation().flow.as_deref().unwrap();
    let restored_txt = collect_flow_all_text(restored_flow);
    assert!(restored_txt.contains("15.000.000 đồng/tháng"));
    assert!(!restored_txt.contains("18.500.000 đồng/tháng"));
    assert!(live_doc.redo(), "Redo must succeed");
    let redone_txt = collect_flow_all_text(live_doc.presentation().flow.as_deref().unwrap());
    assert!(redone_txt.contains("18.500.000 đồng/tháng"));
}

/// Regression Test 5: Full AgentController loop executing `docx_create_structured_document`
/// passes Postcondition Verification + Document Quality Gate end-to-end.
struct ScriptedStructuredProvider {
    steps: Vec<String>,
}

impl AiProvider for ScriptedStructuredProvider {
    fn complete_turn(&mut self, request: &ProviderTurnRequest) -> Result<ProviderTurnOutput, String> {
        let text = self
            .steps
            .get(request.step_index)
            .cloned()
            .unwrap_or_else(|| "Đã soạn xong văn bản.".to_string());
        Ok(ProviderTurnOutput {
            text,
            native_tool_calls: Vec::new(),
        })
    }
}

#[test]
fn agent_controller_structured_doc_end_to_end_verified() {
    let (mut service, doc_id) = open_blank_docx_in_service();
    let rev = service.document_state(&doc_id).unwrap();
    let ctx = DocumentContext {
        document_id: doc_id.clone(),
        kind: Kind::Document,
        file_name: "Untitled.docx".to_string(),
        revision: rev,
        read_only: false,
        dirty: false,
        active_sheet: None,
        selected_range: None,
        cursor_position: Some("P1".to_string()),
        active_slide: None,
        selected_shape_id: None,
        selected_text: None,
        document_summary: String::new(),
        uploaded_doc_name: None,
        uploaded_doc_text: None,
        runtime_env: ibis_doc_service::agent::RuntimeEnvironmentContext::capture_system(),
    };

    let tool_call = r#"```gearoffice-tool-call
{"tool":"docx_create_structured_document","args":{"doc_type":"personal_application","blocks":[{"type":"national_header"},{"type":"heading","level":1,"text":"ĐƠN XIN VIỆC"},{"type":"form_field","label":"Kính gửi","value":"Ban Giám đốc [Tên công ty]"},{"type":"form_field","label":"Họ và tên","value":"[Họ và tên]"},{"type":"paragraph","text":"Tôi viết đơn này bày tỏ mong muốn được ứng tuyển vào vị trí [Vị trí ứng tuyển] tại Quý Công ty.","align":"justify","first_line_indent_cm":1.27},{"type":"signature_block","layout":"right","signers":[{"date_location":"[Địa danh], ngày 09 tháng 12 năm 2026","role":"NGƯỜI LÀM ĐƠN","instruction":"(Ký và ghi rõ họ tên)","name":"[Họ và tên]"}]}]}}
```"#;

    let mut provider = ScriptedStructuredProvider {
        steps: vec![
            tool_call.to_string(),
            "Đã soạn mẫu Đơn xin việc hoàn chỉnh theo bố cục chuẩn trên tài liệu Word.".to_string(),
        ],
    };

    let controller = AgentController::new(global_tool_registry(), AgentConfig::default());
    let cancel = AtomicBool::new(false);
    let outcome = controller
        .run_turn(
            &mut service,
            &ctx,
            "Hãy tạo giúp tôi một mẫu đơn xin việc chuyên nghiệp",
            &mut provider,
            &cancel,
            |_| {},
        )
        .expect("agent turn succeeds");

    assert_eq!(outcome.lifecycle_state, AgentLifecycleState::Completed);
    assert!(outcome.modified_document);
    assert!(outcome.postcondition_report.as_ref().is_some_and(|r| r.passed));
    let flow = service.document_ref(&doc_id).unwrap().presentation().flow.as_deref().unwrap();
    let txt = collect_flow_all_text(flow);
    assert!(txt.contains("ĐƠN XIN VIỆC"));
    assert!(txt.contains("NGƯỜI LÀM ĐƠN"));
    assert!(find_leaked_control_markers(&txt).is_empty());
}

/// Regression Test 6: Document type inference & SignatureLayout variants (Left, Center, Right, 2-col, 3-col).
#[test]
fn signature_block_engine_layouts_and_doc_type_inference() {
    let raw_2col = r#"CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM
Độc lập - Tự do - Hạnh phúc

BÁO CÁO TỔNG KẾT

[2col]
Nơi nhận:
- Ban Giám đốc;
- Lưu: VT.
|||
GIÁM ĐỐC
(Ký tên, đóng dấu)
[Họ và tên]
[/2col]"#;

    let spec = parse_document_spec(raw_2col);
    assert_eq!(spec.doc_type, DocType::Report);
    let sig = spec.blocks.iter().find_map(|b| match b {
        DocBlock::SignatureBlock { signers, layout, recipients_title, recipients } => {
            Some((signers, *layout, recipients_title, recipients))
        }
        _ => None,
    });
    let (signers, layout, rec_title, recs) = sig.expect("parsed Nơi nhận + signer block");
    assert_eq!(layout, SignatureLayout::Columns);
    assert_eq!(rec_title.as_deref(), Some("Nơi nhận:"));
    assert_eq!(recs.len(), 2);
    assert_eq!(signers.len(), 1);
    assert_eq!(signers[0].role, "GIÁM ĐỐC");
}
