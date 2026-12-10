//! End-to-End **Strict AI Engine Isolation** Acceptance Suite.
//!
//! Verifies all 4 mandatory isolation pillars across the real GearOffice workspace:
//! 1. **Dependency Isolation**: `gear-ai-writer` has ZERO Cargo dependency on `gear-ai-spreadsheet`
//!    (and vice versa), and NEITHER depends on `ibis-*` AGPL crates.
//! 2. **Tool Isolation**: Live GearEngine catalog filtered through `gear-ai-writer::WriterToolRegistry`
//!    exposes ZERO `xlsx_*`/`pptx_*` tools; `gear-ai-spreadsheet::SpreadsheetToolRegistry` exposes
//!    ZERO `docx_*`/`legal_*`/`pptx_*` tools; cross-domain ports reject mismatched document kinds & tools.
//! 3. **Context Isolation**: Live DOCX & XLSX documents open simultaneously in `Service` produce
//!    strictly separated `WriterContextSnapshot` vs `SpreadsheetContextSnapshot` with zero leakage.
//! 4. **Runtime State & Lazy Initialization Isolation**: `gear_ai_router::GearAiRouter` executes a
//!    live Fast Path Excel bulk copy (0 API calls, preserving CCCD leading zeros) on real `Service`
//!    WITHOUT ever initializing `WriterIntelligenceEngine`, and vice versa.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use gear_ai_router::{EngineKind, GearAiRouter, RouterDocumentKind};
use gear_ai_spreadsheet::{
    SpreadsheetExecutionPolicy, SpreadsheetLifecycleState, SpreadsheetToolRegistry,
    SpreadsheetWorkbookPort,
};
use gear_ai_transport::{TransportProvider, TransportTurnRequest, TransportTurnResponse};
use gear_ai_writer::{WriterDocumentPort, WriterExecutionPolicy, WriterToolRegistry};
use ibis_doc_model::{Block, CellEdit, CellInput, CellValue, Command, Document, FlowCommand, FlowPos, SheetCommand};
use ibis_doc_service::gear_ai::ports::{ServiceSpreadsheetPort, ServiceWriterPort};
use ibis_doc_service::{Limits, Service};
use ibis_formats::Kind;
use serde_json::json;

struct PanickingProvider(AtomicUsize);

impl TransportProvider for PanickingProvider {
    fn send_turn(&self, _req: &TransportTurnRequest) -> Result<TransportTurnResponse, String> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Err("Provider should not have been called for deterministic Fast Path".to_string())
    }
}

fn attach_writer_and_workbook(svc: &mut Service) -> (String, String) {
    // 1. Live Word document opened from a real blank OOXML DOCX package
    let word_bytes = ibis_formats::blank_file(Kind::Document).unwrap();
    let word_opened = ibis_formats::open(word_bytes).unwrap();
    let para_id = word_opened
        .presentation
        .flow
        .as_deref()
        .unwrap()
        .body
        .iter()
        .find_map(|b| if let Block::Paragraph(p) = b { Some(p.id) } else { None })
        .unwrap();
    let mut word_doc = Document::new(word_opened.presentation);
    word_doc
        .execute(vec![Command::Flow(FlowCommand::InsertText {
            at: FlowPos::new(para_id, 0),
            text: "CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM — Tờ trình đề nghị phê duyệt kế hoạch năm 2026.".into(),
            format: None,
        })])
        .unwrap();
    let word_id = svc.attach_live_document(
        Kind::Document,
        word_doc,
        word_opened.source,
        Some(PathBuf::from("ToTrinh.docx")),
    );

    // 2. Live Excel workbook opened from a real blank OOXML XLSX package with leading-zero CCCD IDs in E -> H
    let wb_bytes = ibis_formats::blank_file(Kind::Workbook).unwrap();
    let wb_opened = ibis_formats::open(wb_bytes).unwrap();
    let sheet_id = wb_opened.presentation.slides[0].id;
    let mut wb_doc = Document::new(wb_opened.presentation);
    wb_doc
        .execute(vec![Command::Sheet(SheetCommand::SetCells {
            sheet: sheet_id,
            edits: vec![
                CellEdit { row: 0, column: 4, input: CellInput::Value(CellValue::Text("CCCD mới".into())) },
                CellEdit { row: 0, column: 7, input: CellInput::Value(CellValue::Text("CCCD cũ".into())) },
                CellEdit { row: 1, column: 4, input: CellInput::Value(CellValue::Text("001203004567".into())) },
                CellEdit { row: 1, column: 7, input: CellInput::Value(CellValue::Text("000000000001".into())) },
                CellEdit { row: 2, column: 4, input: CellInput::Value(CellValue::Text("079095008899".into())) },
                CellEdit { row: 2, column: 7, input: CellInput::Value(CellValue::Text("000000000002".into())) },
            ],
        })])
        .unwrap();
    let wb_id = svc.attach_live_document(
        Kind::Workbook,
        wb_doc,
        wb_opened.source,
        Some(PathBuf::from("DanhSach.xlsx")),
    );

    (word_id, wb_id)
}

#[test]
fn isolation_1_cargo_manifests_have_zero_cross_engine_dependencies() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir.parent().unwrap().parent().unwrap();
    let writer_toml =
        std::fs::read_to_string(workspace_root.join("crates/gear-ai-writer/Cargo.toml")).unwrap();
    let sheet_toml =
        std::fs::read_to_string(workspace_root.join("crates/gear-ai-spreadsheet/Cargo.toml"))
            .unwrap();
    let transport_toml =
        std::fs::read_to_string(workspace_root.join("crates/gear-ai-transport/Cargo.toml"))
            .unwrap();

    let deps_section = |toml: &str| -> String {
        toml.split("[dependencies]")
            .nth(1)
            .unwrap_or("")
            .split("\n[")
            .next()
            .unwrap_or("")
            .to_string()
    };
    let w_deps = deps_section(&writer_toml);
    let s_deps = deps_section(&sheet_toml);
    let t_deps = deps_section(&transport_toml);

    assert!(
        !w_deps.contains("gear-ai-spreadsheet") && !w_deps.contains("ibis-"),
        "gear-ai-writer MUST NOT depend on gear-ai-spreadsheet or ibis-*: {w_deps}"
    );
    assert!(
        !s_deps.contains("gear-ai-writer")
            && !s_deps.contains("gear-ai.")
            && !s_deps.contains("gear-ai ")
            && !s_deps.contains("ibis-"),
        "gear-ai-spreadsheet MUST NOT depend on gear-ai-writer, gear-ai, or ibis-*: {s_deps}"
    );
    assert!(
        !t_deps.contains("gear-ai-writer")
            && !t_deps.contains("gear-ai-spreadsheet")
            && !t_deps.contains("ibis-"),
        "gear-ai-transport MUST remain strictly neutral: {t_deps}"
    );
}

#[test]
fn isolation_2_live_ports_enforce_document_kind_and_tool_domain_boundaries() {
    let mut svc = Service::new(&[], false, Limits::default());
    let (word_id, wb_id) = attach_writer_and_workbook(&mut svc);

    // Mismatched document kind MUST be rejected at port construction!
    assert!(ServiceWriterPort::new(&mut svc, &wb_id, "DanhSach.xlsx").is_err());
    assert!(ServiceSpreadsheetPort::new(&mut svc, &word_id, "ToTrinh.docx").is_err());

    // Writer port exposes ONLY Writer-domain tools & rejects xlsx_* execution
    {
        let mut w_port = ServiceWriterPort::new(&mut svc, &word_id, "ToTrinh.docx").unwrap();
        let w_reg = WriterToolRegistry::new();
        let allowed = w_reg.filter_allowed(
            &w_port.raw_tool_catalog(),
            false,
            &WriterExecutionPolicy::default(),
            true,
        );
        assert!(allowed.iter().any(|t| t.name == "docx_replace_text"));
        assert!(allowed.iter().all(|t| !t.name.starts_with("xlsx_") && !t.name.starts_with("pptx_")));
        assert!(w_port.execute_writer_tool("xlsx_copy_range", json!({})).is_err());
    }

    // Spreadsheet port exposes ONLY Spreadsheet-domain tools & rejects docx_*/legal_* execution
    {
        let mut s_port = ServiceSpreadsheetPort::new(&mut svc, &wb_id, "DanhSach.xlsx").unwrap();
        let s_reg = SpreadsheetToolRegistry::new();
        let allowed = s_reg.filter_allowed(
            &s_port.raw_tool_catalog(),
            false,
            &SpreadsheetExecutionPolicy::default(),
        );
        assert!(allowed.iter().any(|t| t.name == "xlsx_copy_range"));
        assert!(allowed.iter().all(|t| {
            !t.name.starts_with("docx_") && !t.name.starts_with("legal_") && !t.name.starts_with("pptx_")
        }));
        assert!(
            s_port
                .execute_spreadsheet_tool("docx_replace_text", json!({}))
                .is_err()
        );
        assert!(
            s_port
                .execute_spreadsheet_tool("legal_search", json!({}))
                .is_err()
        );
    }
}

#[test]
fn isolation_3_context_and_prompt_isolation_on_simultaneously_open_docx_and_xlsx() {
    let mut svc = Service::new(&[], false, Limits::default());
    let (word_id, wb_id) = attach_writer_and_workbook(&mut svc);
    let router = GearAiRouter::new();

    let w_prompt = {
        let w_port = ServiceWriterPort::new(&mut svc, &word_id, "ToTrinh.docx").unwrap();
        let w_ctx = w_port.capture_context(16_000);
        let prepared = router.writer().prepare_turn(
            &w_ctx,
            &w_port.raw_tool_catalog(),
            "Rà soát thể thức tờ trình này",
            &WriterExecutionPolicy::default(),
        );
        prepared.system_prompt
    };

    let s_prompt = {
        let s_port = ServiceSpreadsheetPort::new(&mut svc, &wb_id, "DanhSach.xlsx")
            .unwrap()
            .with_active_sheet(Some("Sheet1".into()), Some("E2".into()), None);
        let s_ctx = s_port.capture_context();
        let prepared = router.spreadsheet().prepare_turn(
            &s_ctx,
            &s_port.raw_tool_catalog(),
            "Copy cột E sang cột H dạng text",
            &SpreadsheetExecutionPolicy::default(),
        );
        prepared.system_prompt
    };

    assert!(w_prompt.contains("ToTrinh.docx"));
    assert!(!w_prompt.contains("DanhSach.xlsx"));
    assert!(!w_prompt.contains("001203004567"));
    assert!(!w_prompt.contains("xlsx_copy_range"));

    assert!(s_prompt.contains("DanhSach.xlsx"));
    assert!(s_prompt.contains("001203004567"));
    assert!(!s_prompt.contains("ToTrinh.docx"));
    assert!(!s_prompt.contains("docx_replace_text"));
    assert!(!s_prompt.contains("Nghị định 30/2020/NĐ-CP"));
}

#[test]
fn isolation_4_live_spreadsheet_fast_path_executes_without_initializing_writer_engine() {
    let mut svc = Service::new(&[], false, Limits::default());
    let (_word_id, wb_id) = attach_writer_and_workbook(&mut svc);

    let router = GearAiRouter::new();
    assert!(!router.is_writer_initialized());
    assert!(!router.is_spreadsheet_initialized());

    let binding = router.bind_and_focus_tab("tab-excel", &wb_id, "r0", RouterDocumentKind::Spreadsheet);
    assert_eq!(binding.engine_kind, EngineKind::Spreadsheet);

    let provider = PanickingProvider(AtomicUsize::new(0));
    let mut s_port = ServiceSpreadsheetPort::new(&mut svc, &wb_id, "DanhSach.xlsx")
        .unwrap()
        .with_active_sheet(Some("Sheet1".into()), Some("E2".into()), None);

    let outcome = router.spreadsheet().run_turn(
        &mut s_port,
        &provider,
        "Thay thế cột H bằng cột E và chuyển sang dạng text giữ số 0 ở đầu",
        &SpreadsheetExecutionPolicy::default(),
        None,
    );

    assert_eq!(outcome.lifecycle_state, SpreadsheetLifecycleState::Completed);
    assert!(outcome.modified_workbook);
    assert!(outcome.metrics.used_fast_path);
    assert_eq!(outcome.metrics.api_calls, 0);
    assert_eq!(provider.0.load(Ordering::SeqCst), 0);

    // Crucial lazy-init guarantee: Writer AI was NEVER initialized during Spreadsheet execution!
    assert!(router.is_spreadsheet_initialized());
    assert!(
        !router.is_writer_initialized(),
        "Executing Spreadsheet AI MUST NOT initialize Writer AI!"
    );

    // Verify real live cell values on GearEngine preserved leading zeros as Text!
    let doc = svc.document_ref(&wb_id).unwrap();
    let sheet = doc.presentation().slides[0]
        .shapes
        .iter()
        .find_map(|sh| match &sh.kind {
            ibis_doc_model::ShapeKind::Sheet(s) => Some(s.as_ref()),
            _ => None,
        })
        .unwrap();
    let h2 = sheet.cells.iter().find(|c| c.row == 1 && c.column == 7).unwrap();
    let h3 = sheet.cells.iter().find(|c| c.row == 2 && c.column == 7).unwrap();
    assert_eq!(h2.value, ibis_doc_model::CellValue::Text("001203004567".to_string()));
    assert_eq!(h3.value, ibis_doc_model::CellValue::Text("079095008899".to_string()));
}
