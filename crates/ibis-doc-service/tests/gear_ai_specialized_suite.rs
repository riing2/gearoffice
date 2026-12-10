// GearAI Next Generation — Comprehensive Writer Intelligence, Spreadsheet Intelligence,
// and Mandatory AI Engine Isolation Test Suite (§§39–41).
// Uses 100% synthetic test data.

use std::sync::atomic::AtomicBool;

use ibis_doc_model::{CellValue, Document, ShapeKind};
use ibis_doc_service::agent::{
    AgentLifecycleState, AiProvider, PermissionPolicy, ProviderTurnOutput, ProviderTurnRequest,
    RuntimeEnvironmentContext, ToolCallRequest,
};
use ibis_doc_service::gear_ai::spreadsheet::context::SpreadsheetContextSnapshot;
use ibis_doc_service::gear_ai::spreadsheet::planner::{PlanOperatorStep, SpreadsheetAnalysisPlan};
use ibis_doc_service::gear_ai::spreadsheet::prompts::SpreadsheetPromptPack;
use ibis_doc_service::gear_ai::writer::context::WriterContextSnapshot;
use ibis_doc_service::gear_ai::writer::prompts::{WriterOperationScope, WriterPromptPack};
use ibis_doc_service::gear_ai::{AdaptiveTier, EngineKind, GearAiRouter};
use ibis_doc_service::{Limits, Service};
use ibis_formats::Kind;
use serde_json::json;

struct ScriptedProvider {
    turns: Vec<ProviderTurnOutput>,
    seen_prompts: Vec<String>,
    idx: usize,
}

impl ScriptedProvider {
    fn new(turns: Vec<ProviderTurnOutput>) -> Self {
        Self {
            turns,
            seen_prompts: Vec::new(),
            idx: 0,
        }
    }
}

impl AiProvider for ScriptedProvider {
    fn complete_turn(&mut self, req: &ProviderTurnRequest) -> Result<ProviderTurnOutput, String> {
        self.seen_prompts.push(req.system_context.clone());
        let out = self
            .turns
            .get(self.idx)
            .cloned()
            .unwrap_or_else(|| ProviderTurnOutput {
                text: "Hoàn tất.".to_string(),
                native_tool_calls: Vec::new(),
            });
        self.idx += 1;
        Ok(out)
    }
}

fn attach_blank(kind: Kind) -> (Service, String) {
    let bytes = ibis_formats::blank_file(kind).unwrap();
    let opened = ibis_formats::open(bytes).unwrap();
    let doc = Document::new(opened.presentation);
    let mut service = Service::new(&[], false, Limits::default());
    let doc_id = service.attach_live_document(kind, doc, opened.source, None);
    (service, doc_id)
}

fn find_cell_value(service: &Service, doc_id: &str, sheet_name: &str, row: u32, col: u32) -> Option<CellValue> {
    let doc = service.document_ref(doc_id)?;
    let pres = doc.presentation();
    for (idx, slide) in pres.slides.iter().enumerate() {
        let name = slide
            .name
            .as_deref()
            .or_else(|| pres.workbook.as_deref().and_then(|wb| wb.sheets.get(idx)).map(|s| s.name.as_str()));
        if name == Some(sheet_name) {
            for sh in &slide.shapes {
                if let ShapeKind::Sheet(sheet) = &sh.kind {
                    return sheet.cells.iter().find(|c| c.row == row && c.column == col).map(|c| c.value.clone());
                }
            }
        }
    }
    None
}

// =========================================================================
// 1. MANDATORY AI ENGINE ISOLATION TESTS (§41)
// =========================================================================

#[test]
fn test_router_lazy_initialization_and_document_routing() {
    let router = GearAiRouter::new();
    // Zero engines initialized on startup!
    assert!(!router.is_writer_initialized());
    assert!(!router.is_spreadsheet_initialized());

    // Exact document routing
    assert_eq!(router.route(Kind::Document), EngineKind::Writer);
    assert_eq!(router.route(Kind::Workbook), EngineKind::Spreadsheet);
    assert_eq!(router.route(Kind::Presentation), EngineKind::PresentationLegacy);
    assert_eq!(router.route(Kind::Pdf), EngineKind::DisabledPdf);

    // Accessing Writer initializes ONLY Writer (Spreadsheet remains uninitialized!)
    let _w = router.writer();
    assert!(router.is_writer_initialized());
    assert!(!router.is_spreadsheet_initialized());

    // Independent per-engine configuration
    router.writer().set_adaptive_tier(AdaptiveTier::DeepAnalysis);
    assert_eq!(router.writer().config().adaptive_tier, AdaptiveTier::DeepAnalysis);
    assert_eq!(router.spreadsheet().config().adaptive_tier, AdaptiveTier::Auto);
    assert!(router.is_spreadsheet_initialized());
}

#[test]
fn test_strict_tool_prompt_context_and_memory_isolation() {
    let router = GearAiRouter::new();
    let policy = PermissionPolicy::default();

    // 1. Tool Registry Isolation: Writer gets ZERO xlsx_*/pptx_* tools; Spreadsheet gets ZERO docx_*/legal_*/pptx_* tools!
    let writer_tools = router.writer().tool_registry.to_openai_tools_json(false, &policy, true);
    let writer_names: Vec<&str> = writer_tools
        .iter()
        .filter_map(|t| t.pointer("/function/name").and_then(|v| v.as_str()))
        .collect();
    assert!(writer_names.contains(&"docx_create_structured_document"));
    assert!(writer_names.contains(&"docx_review_document"));
    assert!(!writer_names.iter().any(|n| n.starts_with("xlsx_")), "Writer MUST NOT receive any xlsx_* tools!");
    assert!(!writer_names.iter().any(|n| n.starts_with("pptx_")), "Writer MUST NOT receive any pptx_* tools!");
    assert!(!writer_names.contains(&"agent_describe_tools"));

    let sheet_tools = router.spreadsheet().tool_registry.to_openai_tools_json(false, &policy);
    let sheet_names: Vec<&str> = sheet_tools
        .iter()
        .filter_map(|t| t.pointer("/function/name").and_then(|v| v.as_str()))
        .collect();
    assert!(sheet_names.contains(&"xlsx_copy_range"));
    assert!(sheet_names.contains(&"xlsx_statistical_analysis"));
    assert!(sheet_names.contains(&"xlsx_reconcile_records"));
    assert!(sheet_names.contains(&"xlsx_audit_formulas"));
    assert!(!sheet_names.iter().any(|n| n.starts_with("docx_")), "Spreadsheet MUST NOT receive any docx_* tools!");
    assert!(!sheet_names.iter().any(|n| n.starts_with("legal_")), "Spreadsheet MUST NOT receive any legal_* tools!");
    assert!(!sheet_names.iter().any(|n| n.starts_with("pptx_")), "Spreadsheet MUST NOT receive any pptx_* tools!");
    assert!(!sheet_names.contains(&"agent_describe_tools"));

    // 2. Prompt & Modular Pack Isolation:
    let (doc_svc, doc_id) = attach_blank(Kind::Document);
    let w_ctx = WriterContextSnapshot::capture_from_service(
        &doc_svc,
        &doc_id,
        "BaoCao.docx",
        RuntimeEnvironmentContext::default(),
    )
    .unwrap();
    let w_spell = router
        .writer()
        .prepare_turn(&w_ctx, "Sửa lỗi chính tả đoạn thứ hai giúp tôi", &policy);
    assert!(w_spell.system_prompt.contains("GearAI Writer Intelligence"));
    assert!(!w_spell.active_packs.contains(&WriterPromptPack::LegalIntelligence), "Spelling fix must NOT load Legal pack");
    assert!(!w_spell.system_prompt.contains("xlsx_copy_range"), "Writer prompt must not mention Excel tools");

    let w_legal = router
        .writer()
        .prepare_turn(&w_ctx, "Rà soát thể thức công văn theo Nghị định 30/2020/NĐ-CP", &policy);
    assert!(w_legal.active_packs.contains(&WriterPromptPack::AdministrativeWriting));
    assert!(w_legal.active_packs.contains(&WriterPromptPack::LegalIntelligence));

    let (wb_svc, wb_id) = attach_blank(Kind::Workbook);
    let s_ctx = SpreadsheetContextSnapshot::capture_from_service(
        &wb_svc,
        &wb_id,
        "DuLieu.xlsx",
        Some("Sheet1".into()),
        RuntimeEnvironmentContext::default(),
    )
    .unwrap();
    let s_prep = router
        .spreadsheet()
        .prepare_turn(&s_ctx, "Phân tích thống kê cột doanh thu", &policy);
    assert!(s_prep.system_prompt.contains("GearAI Spreadsheet Intelligence"));
    assert!(s_prep.active_packs.contains(&SpreadsheetPromptPack::Statistics));
    assert!(!s_prep.system_prompt.contains("SPLIT_SIGN"), "Spreadsheet prompt must not contain Word rules");
    assert!(!s_prep.system_prompt.contains("docx_"), "Spreadsheet prompt must not mention Word tools");
    assert!(!s_prep.system_prompt.contains("Nghị định 30"), "Spreadsheet prompt must not contain legal drafting rules");
    assert!(!s_prep.system_prompt.contains("văn bản hành chính"), "Spreadsheet prompt must not mention administrative document prose");

    // 3. Memory Isolation (Writer vs Spreadsheet AND Doc A vs Doc B):
    router.writer().memory().write().unwrap().record_turn(
        "doc-A",
        "Viết thư mời họp",
        WriterOperationScope::CreateDocument,
        vec!["docx_create_structured_document".into()],
        vec!["Đã soạn thư mời".into()],
        true,
        true,
        "Hoàn tất thư mời.",
    );
    router.spreadsheet().memory().write().unwrap().record_turn(
        "wb-1",
        "Sheet1",
        "Thống kê cột D",
        ibis_doc_service::gear_ai::spreadsheet::prompts::SpreadsheetTaskKind::StatisticalAnalysis,
        vec!["xlsx_statistical_analysis".into()],
        vec!["Đã thống kê cột D".into()],
        vec!["D2:D100".into()],
        false,
        true,
        "Trung bình cột D là 42.",
    );

    let w_mem_a = router.writer().memory().read().unwrap().format_for_prompt("doc-A");
    let w_mem_b = router.writer().memory().read().unwrap().format_for_prompt("doc-B");
    let s_mem_1 = router.spreadsheet().memory().read().unwrap().format_for_prompt("wb-1");
    let s_mem_2 = router.spreadsheet().memory().read().unwrap().format_for_prompt("wb-2");

    assert!(w_mem_a.contains("thư mời họp") && !w_mem_a.contains("cột D"));
    assert!(w_mem_b.is_empty(), "Writer memory for doc-A must NEVER bleed into doc-B");
    assert!(s_mem_1.contains("cột D") && !s_mem_1.contains("thư mời"));
    assert!(s_mem_2.is_empty(), "Spreadsheet memory for wb-1 must NEVER bleed into wb-2");
}

#[test]
fn test_cross_engine_tool_execution_is_blocked_at_runtime() {
    let router = GearAiRouter::new();
    let policy = PermissionPolicy::default();
    let cancel = AtomicBool::new(false);

    // 1. Faulty model attempts `xlsx_clear_cells` while inside Writer Engine -> MUST be blocked!
    let (mut doc_svc, doc_id) = attach_blank(Kind::Document);
    let w_ctx = WriterContextSnapshot::capture_from_service(
        &doc_svc,
        &doc_id,
        "Doc.docx",
        RuntimeEnvironmentContext::default(),
    )
    .unwrap();
    let mut bad_writer_provider = ScriptedProvider::new(vec![ProviderTurnOutput {
        text: String::new(),
        native_tool_calls: vec![ToolCallRequest {
            call_id: Some("bad-x".into()),
            tool: "xlsx_clear_cells".into(),
            args: json!({ "sheet": "Sheet1", "range": "A1:Z9", "what": "contents" }),
        }],
    }]);
    let w_out = router
        .writer()
        .run_turn(&mut doc_svc, &w_ctx, "Xem tài liệu này", &mut bad_writer_provider, &policy, &cancel, |_| {})
        .unwrap();
    assert!(w_out.actions.is_empty(), "Writer engine must block xlsx_* tool calls!");

    // 2. Faulty model attempts `docx_replace_text` while inside Spreadsheet Engine -> MUST be blocked!
    let (mut wb_svc, wb_id) = attach_blank(Kind::Workbook);
    let s_ctx = SpreadsheetContextSnapshot::capture_from_service(
        &wb_svc,
        &wb_id,
        "Book.xlsx",
        Some("Sheet1".into()),
        RuntimeEnvironmentContext::default(),
    )
    .unwrap();
    let mut bad_sheet_provider = ScriptedProvider::new(vec![ProviderTurnOutput {
        text: String::new(),
        native_tool_calls: vec![ToolCallRequest {
            call_id: Some("bad-w".into()),
            tool: "docx_replace_text".into(),
            args: json!({ "find": "a", "replace": "b" }),
        }],
    }]);
    let s_out = router
        .spreadsheet()
        .run_turn(&mut wb_svc, &s_ctx, "Xem bảng tính này", &mut bad_sheet_provider, &policy, &cancel, |_| {})
        .unwrap();
    assert!(s_out.actions.is_empty(), "Spreadsheet engine must block docx_* tool calls!");
}

// =========================================================================
// 2. WRITER INTELLIGENCE ENGINE REGRESSION & REVIEW SUITE (§39)
// =========================================================================

#[test]
fn test_writer_engine_structured_doc_review_edit_undo_and_save_reopen() {
    let router = GearAiRouter::new();
    let policy = PermissionPolicy::default();
    let cancel = AtomicBool::new(false);
    let (mut service, doc_id) = attach_blank(Kind::Document);

    // Step 1: Create structured Vietnamese document via WriterIntelligenceEngine
    let ctx0 = WriterContextSnapshot::capture_from_service(
        &service,
        &doc_id,
        "DonDeNghi.docx",
        RuntimeEnvironmentContext::default(),
    )
    .unwrap();
    let mut create_provider = ScriptedProvider::new(vec![
        ProviderTurnOutput {
            text: String::new(),
            native_tool_calls: vec![ToolCallRequest {
                call_id: Some("w1".into()),
                tool: "docx_create_structured_document".into(),
                args: json!({
                    "doc_type": "personal_application",
                    "blocks": [
                        { "type": "heading", "level": 1, "text": "ĐƠN ĐỀ NGHỊ XÁC NHẬN CÔNG TÁC" },
                        { "type": "paragraph", "text": "Kính gửi: Phòng Tổ chức Hành chính  , Công ty Mẫu." },
                        { "type": "paragraph", "text": "Tôi tên là: [Họ và tên], hiện công tác tại Phòng Kỹ thuật." },
                        { "type": "paragraph", "text": "Nội dung này bị lặp lại nguyên vẹn để kiểm tra bộ rà soát văn bản." },
                        { "type": "paragraph", "text": "Nội dung này bị lặp lại nguyên vẹn để kiểm tra bộ rà soát văn bản." },
                        {
                            "type": "signature_block",
                            "layout": "right",
                            "signers": [{ "role": "NGƯỜI LÀM ĐƠN", "instruction": "(Ký và ghi rõ họ tên)", "name": "[Họ và tên]" }]
                        }
                    ]
                }),
            }],
        },
        ProviderTurnOutput {
            text: "Đã soạn thảo mẫu Đơn đề nghị xác nhận công tác.".to_string(),
            native_tool_calls: Vec::new(),
        },
    ]);

    let out = router
        .writer()
        .run_turn(&mut service, &ctx0, "Soạn mẫu đơn đề nghị xác nhận công tác", &mut create_provider, &policy, &cancel, |_| {})
        .unwrap();
    assert_eq!(out.lifecycle_state, AgentLifecycleState::Completed);
    assert!(out.modified_document);
    assert_eq!(out.metrics.engine, Some(EngineKind::Writer));
    assert!(out.metrics.tool_calls_executed >= 1);

    // Step 2: Run real-location `docx_review_document` and verify it detects double-space, stray punctuation space, placeholder & duplicate paragraph!
    let rev_res = service
        .call("docx_review_document", &json!({ "document_id": doc_id }))
        .unwrap();
    let findings = rev_res["findings"].as_array().unwrap();
    assert!(findings.iter().any(|f| f["category"] == "spelling_spacing"), "Must detect double-space / space before comma");
    assert!(findings.iter().any(|f| f["category"] == "missing_info"), "Must detect [Họ và tên] placeholder");
    assert!(findings.iter().any(|f| f["category"] == "duplicate_content"), "Must detect exact duplicate paragraph");

    // Step 3: Save to real `.docx` and reopen to verify Unicode & structure survive!
    let (doc_save, src_save, _, _) = service.detach_live_document(&doc_id).unwrap();
    let bytes = src_save
        .save(doc_save.presentation(), ibis_formats::SaveOptions::default())
        .unwrap();
    let reopened = ibis_formats::open(bytes).unwrap();
    let reopened_flow = reopened.presentation.flow.as_deref().unwrap();
    let joined: String = reopened_flow
        .body
        .iter()
        .filter_map(|b| match b {
            ibis_doc_model::Block::Paragraph(p) => Some(p.text()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(joined.contains("ĐƠN ĐỀ NGHỊ XÁC NHẬN CÔNG TÁC"));
    assert!(!joined.contains("[SPLIT_SIGN]"));
}

// =========================================================================
// 3. SPREADSHEET INTELLIGENCE ENGINE: FAST PATH, STATS, RECONCILIATION, AUDIT (§40)
// =========================================================================

#[test]
fn test_spreadsheet_engine_fast_path_zero_api_calls_and_statistics_reconciliation_audit() {
    let router = GearAiRouter::new();
    let policy = PermissionPolicy::default();
    let cancel = AtomicBool::new(false);
    let (mut service, wb_id) = attach_blank(Kind::Workbook);

    // Seed Sheet1 with synthetic Vietnamese admin IDs + numeric revenue/cost + formulas + 1 intentional #DIV/0! error
    service
        .call("xlsx_add_sheet", &json!({ "document_id": wb_id, "name": "DoiChieu_B" }))
        .unwrap();
    service
        .call(
            "xlsx_set_cells",
            &json!({
                "document_id": wb_id,
                "sheet": "Sheet1",
                "range": "A1:H6",
                "values": [
                    ["HoTen", "NgaySinh", "DoanhThu", "ChiPhi", "CCCD_Moi", "TyLe", "KiemTra", "CCCD_Cu"],
                    ["Nguyễn  Văn A", "01/01/1990", 100.0, 20.0, "001090000111", "=C2/D2", "=TODAY()", "OLD1"],
                    ["Trần Thị Bình", "02/02/1992", 120.0, 24.0, 1092000222.0, "=C3/D3", "", "OLD2"],
                    ["Lê Hoàng C", "03/03/1995", 110.0, 22.0, "001095***333", "=C4/D4", "", "OLD3"],
                    ["Phạm Minh D", "04/04/1998", 130.0, 26.0, "0900112233", "=C5/0", "", "OLD4"],
                    ["Võ Gia E", "05/05/2000", 950.0, 190.0, "001200000555", "=C6/D6", "", "OLD5"]
                ]
            }),
        )
        .unwrap();
    service
        .call(
            "xlsx_set_cells",
            &json!({
                "document_id": wb_id,
                "sheet": "DoiChieu_B",
                "range": "A1:C5",
                "values": [
                    ["HoTen", "NgaySinh", "TrangThai"],
                    ["nguyen van a", "01/01/1990", "DaDuyet"],
                    ["Trần Thị Bính", "02/02/1992", "DaDuyet"],
                    ["Lê Hoàng C", "03/03/1995", "KhacGiaTri"],
                    ["Hoàng Thị F", "06/06/1999", "Moi"]
                ]
            }),
        )
        .unwrap();

    // 1. Fast Path through `SpreadsheetIntelligenceEngine::run_turn` -> ZERO API calls!
    let s_ctx = SpreadsheetContextSnapshot::capture_from_service(
        &service,
        &wb_id,
        "AdminBook.xlsx",
        Some("Sheet1".into()),
        RuntimeEnvironmentContext::default(),
    )
    .unwrap();
    assert_eq!(s_ctx.worksheets.len(), 2, "SpreadsheetContextSnapshot must see ALL sheets");
    let mut should_never_call_provider = ScriptedProvider::new(vec![]);
    let fp_out = router
        .spreadsheet()
        .run_turn(
            &mut service,
            &s_ctx,
            "Thay thế cột H bằng dữ liệu cột E dạng text",
            &mut should_never_call_provider,
            &policy,
            &cancel,
            |_| {},
        )
        .unwrap();
    assert_eq!(fp_out.lifecycle_state, AgentLifecycleState::Completed);
    assert!(fp_out.metrics.used_fast_path);
    assert_eq!(fp_out.metrics.api_calls, 0, "Fast Path MUST use 0 DeepSeek API calls!");
    assert_eq!(find_cell_value(&service, &wb_id, "Sheet1", 0, 7), Some(CellValue::Text("CCCD_Cu".into())));
    assert_eq!(find_cell_value(&service, &wb_id, "Sheet1", 1, 7), Some(CellValue::Text("001090000111".into())));
    assert_eq!(find_cell_value(&service, &wb_id, "Sheet1", 2, 7), Some(CellValue::Text("1092000222".into())));
    assert_eq!(find_cell_value(&service, &wb_id, "Sheet1", 3, 7), Some(CellValue::Text("001095***333".into())));

    // 2. Deep Statistical Analysis (`xlsx_statistical_analysis`) on Column C (DoanhThu) correlated with Column D (ChiPhi)
    let stats = service
        .call(
            "xlsx_statistical_analysis",
            &json!({
                "document_id": wb_id,
                "sheet": "Sheet1",
                "column": "C",
                "correlate_with": "D"
            }),
        )
        .unwrap();
    assert_eq!(stats["non_empty"], json!(5));
    assert_eq!(stats["numeric_stats"]["sum"], json!(1410.0));
    assert_eq!(stats["numeric_stats"]["median"], json!(120.0));
    assert_eq!(stats["outlier_count"], json!(1), "950.0 on row 6 must be flagged as an IQR outlier!");
    let corr = stats["correlation"].as_f64().unwrap();
    assert!((corr - 1.0).abs() < 1e-6, "DoanhThu = 5 * ChiPhi must have Pearson r = 1.0, got {corr}");

    // 3. Vietnamese Composite-Key + Fuzzy Data Reconciliation (`xlsx_reconcile_records`)
    let rec = service
        .call(
            "xlsx_reconcile_records",
            &json!({
                "document_id": wb_id,
                "sheet_a": "Sheet1",
                "sheet_b": "DoiChieu_B",
                "key_columns_a": ["A", "B"],
                "key_columns_b": ["A", "B"],
                "normalize_vietnamese": true,
                "fuzzy_threshold": 0.85
            }),
        )
        .unwrap();
    // Exact normalized matches: "Nguyễn  Văn A|01/01/1990" == "nguyen van a|01/01/1990", plus "Lê Hoàng C" & "Trần Thị Bình" (accent-folded both -> tran thi binh!)
    assert_eq!(rec["exact_match_count"], json!(3));
    assert_eq!(rec["only_in_a_count"], json!(2));
    assert_eq!(rec["only_in_b_count"], json!(1));
    assert_eq!(rec["source_modified"], json!(false));

    // Also test non-accent-folded fuzzy detection (`normalize_vietnamese: false`) so "Trần Thị Bình" vs "Trần Thị Bính" flags as `suspected_match`!
    let rec_fuzzy = service
        .call(
            "xlsx_reconcile_records",
            &json!({
                "document_id": wb_id,
                "sheet_a": "Sheet1",
                "sheet_b": "DoiChieu_B",
                "key_columns_a": ["A", "B"],
                "key_columns_b": ["A", "B"],
                "normalize_vietnamese": false,
                "fuzzy_threshold": 0.85
            }),
        )
        .unwrap();
    assert!(
        rec_fuzzy["suspected_match_count"].as_u64().unwrap() >= 1,
        "Must classify slight Vietnamese diacritic variation as suspected_match (nghi trùng)"
    );

    // 4. Formula Intelligence Auditor (`xlsx_audit_formulas`)
    let audit = service
        .call("xlsx_audit_formulas", &json!({ "document_id": wb_id }))
        .unwrap();
    assert_eq!(audit["total_formulas"], json!(6));
    assert_eq!(audit["error_count"], json!(1), "Must detect #DIV/0! at F5");
    assert_eq!(audit["volatile_count"], json!(1), "Must detect TODAY() at G2");

    // 5. SpreadsheetAnalysisPlan Validator (§25): accepts registered Spreadsheet ops, rejects code/shell/cross-engine ops!
    let valid_plan = SpreadsheetAnalysisPlan {
        workbook_id: wb_id.clone(),
        source_sheets: vec!["Sheet1".into()],
        output_sheet: None,
        steps: vec![PlanOperatorStep {
            step_id: "s1".into(),
            tool: "xlsx_statistical_analysis".into(),
            args: json!({ "sheet": "Sheet1", "column": "C" }),
            purpose: "Analyze revenue".into(),
        }],
        verification_rules: vec!["non_empty == 5".into()],
    };
    assert!(valid_plan.validate(&wb_id, false, &router.spreadsheet().tool_registry, &policy, 8).is_ok());

    let evil_plan = SpreadsheetAnalysisPlan {
        workbook_id: wb_id.clone(),
        source_sheets: vec!["Sheet1".into()],
        output_sheet: None,
        steps: vec![PlanOperatorStep {
            step_id: "evil".into(),
            tool: "python_exec".into(),
            args: json!({ "code": "import os" }),
            purpose: "Run arbitrary code".into(),
        }],
        verification_rules: Vec::new(),
    };
    assert!(
        evil_plan.validate(&wb_id, false, &router.spreadsheet().tool_registry, &policy, 8).is_err(),
        "AnalysisPlan MUST reject arbitrary code execution operators!"
    );
}
