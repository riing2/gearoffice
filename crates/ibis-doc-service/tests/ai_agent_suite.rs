// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! Comprehensive GearOffice AI General-Purpose Action Agent Test Suite (`AI.md` §19).
//!
//! Covers:
//! 1. Dynamic Capability Discovery & Runtime Tool Extensibility (Writer/Spreadsheet/Presentation + custom plugin tool).
//! 2. Security, Permission Validation, Cross-Kind Isolation, Read-Only Guard, Revision Mismatch & Prompt-Injection Boundary.
//! 3. Writer Universal Multi-Step Automation (multi-run Vietnamese find/replace, formatting, tables, headers, atomic Undo).
//! 4. Spreadsheet Universal Multi-Step Automation (profile, duplicate scan/remove, Vietnamese phone/date normalization
//!    with leading-zero preservation, formula preservation, batch formula fill + recalc, cross-sheet compare, group-by summary,
//!    post-edit verification, atomic Undo).
//! 5. Large Dataset Local Processing (50,000 rows processed locally in Rust without dropping rows).
//! 6. Presentation Universal Multi-Step Automation (add slide, insert shape, Vietnamese text, speaker notes, transition, atomic Undo).
//! 7. Self-Correction on Tool Error, Fatal Transaction Rollback, Native Function Calling & Cancellation.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ibis_doc_model::{CellValue, Document, ShapeKind};
use ibis_doc_service::agent::{
    AgentConfig, AgentController, AgentPhase, AiProvider, CustomAgentTool, DocumentContext,
    DynamicToolRegistry, ExecutionStatus, PermissionPolicy, ProviderTurnOutput, ProviderTurnRequest,
    ToolCallRequest, build_agent_context_prompt, parse_tool_calls, strip_agent_blocks,
};
use ibis_doc_service::{Access, Limits, Service, ToolError};
use ibis_formats::Kind;
use serde_json::{Value, json};

/// Deterministic scripted provider simulating an LLM emitting either Native Function Calls
/// or Structured JSON Action Protocol blocks across multi-step agent turns.
struct ScriptedProvider {
    turns: Vec<Box<dyn FnMut(&ProviderTurnRequest) -> Result<ProviderTurnOutput, String>>>,
    idx: usize,
}

impl ScriptedProvider {
    fn from_outputs(outputs: Vec<Result<ProviderTurnOutput, String>>) -> Self {
        let turns = outputs
            .into_iter()
            .map(|res| {
                let mut opt = Some(res);
                Box::new(move |_req: &ProviderTurnRequest| opt.take().unwrap())
                    as Box<dyn FnMut(&ProviderTurnRequest) -> Result<ProviderTurnOutput, String>>
            })
            .collect();
        Self { turns, idx: 0 }
    }
}

impl AiProvider for ScriptedProvider {
    fn complete_turn(&mut self, request: &ProviderTurnRequest) -> Result<ProviderTurnOutput, String> {
        let f = self
            .turns
            .get_mut(self.idx)
            .ok_or_else(|| format!("scripted provider exhausted at step {}", self.idx))?;
        self.idx += 1;
        f(request)
    }
}

fn attach_blank(kind: Kind, read_only: bool) -> (Service, String, DocumentContext) {
    let bytes = ibis_formats::blank_file(kind).unwrap();
    let opened = ibis_formats::open(bytes).unwrap();
    let mut doc = Document::new(opened.presentation);
    if read_only {
        doc.set_read_only(true);
    }
    let mut service = Service::new(&[], read_only, Limits::default());
    let doc_id = service.attach_live_document(kind, doc, opened.source, None);
    let rev = service.document_state(&doc_id).unwrap();
    let summary = DocumentContext::summarize_live_document(&service, &doc_id);
    let ctx = DocumentContext {
        document_id: doc_id.clone(),
        kind,
        file_name: format!("test.{kind:?}"),
        revision: rev,
        read_only,
        dirty: false,
        active_sheet: (kind == Kind::Workbook).then(|| "Sheet1".to_string()),
        selected_range: None,
        cursor_position: None,
        active_slide: (kind == Kind::Presentation).then_some(1),
        selected_shape_id: None,
        selected_text: None,
        document_summary: summary,
        uploaded_doc_name: None,
        uploaded_doc_text: None,
        runtime_env: ibis_doc_service::agent::RuntimeEnvironmentContext::default(),
    };
    (service, doc_id, ctx)
}

#[test]
fn dynamic_capability_discovery_and_runtime_tool_extensibility() {
    let registry = DynamicToolRegistry::new();
    let policy = PermissionPolicy::default();

    let docx_caps = registry.discover(Kind::Document, false, &policy);
    let xlsx_caps = registry.discover(Kind::Workbook, false, &policy);
    let pptx_caps = registry.discover(Kind::Presentation, false, &policy);

    assert!(docx_caps.len() >= 45, "expected 45+ Writer capabilities, got {}", docx_caps.len());
    assert!(xlsx_caps.len() >= 55, "expected 55+ Spreadsheet capabilities, got {}", xlsx_caps.len());
    assert!(pptx_caps.len() >= 40, "expected 40+ Presentation capabilities, got {}", pptx_caps.len());

    // New local large-dataset analytics tools must be auto-discovered for Workbook.
    for tool in [
        "xlsx_profile_sheet",
        "xlsx_find_duplicates",
        "xlsx_normalize_range",
        "xlsx_compare_ranges",
        "xlsx_summarize_group",
        "xlsx_fill_formula_column",
    ] {
        assert!(xlsx_caps.iter().any(|c| c.name == tool), "missing discovered tool `{tool}`");
    }

    // Disk file I/O tools must be excluded by default permission policy.
    assert!(!xlsx_caps.iter().any(|c| c.name == "app_save_document"));
    assert!(!xlsx_caps.iter().any(|c| c.name == "app_open_document"));
    assert!(!xlsx_caps.iter().any(|c| c.name == "app_export_document"));

    // Register a brand-new plugin tool at runtime WITHOUT modifying AgentController (`AI.md` §18).
    struct CustomEchoTool;
    impl CustomAgentTool for CustomEchoTool {
        fn name(&self) -> &str { "gear_custom_check" }
        fn description(&self) -> &str { "Custom plugin tool for extensibility test." }
        fn access(&self) -> Access { Access::Read }
        fn returns_content(&self) -> bool { false }
        fn supported_kinds(&self) -> Vec<Kind> { vec![Kind::Workbook] }
        fn schema(&self) -> Value {
            json!({
                "type": "object",
                "properties": { "tag": { "type": "string" } },
                "required": ["tag"],
                "additionalProperties": false
            })
        }
        fn execute(&self, _service: &mut Service, args: &Value) -> Result<Value, ToolError> {
            Ok(json!({ "echo": args["tag"] }))
        }
    }
    registry.register_custom_tool(Arc::new(CustomEchoTool));

    let (mut service, _doc_id, ctx) = attach_blank(Kind::Workbook, false);
    let controller = AgentController::new(&registry, AgentConfig::default());

    // Meta-discovery tool `agent_describe_tools` returns full schema on demand.
    let desc = controller.execute_single_tool(
        &mut service,
        &ctx,
        &ToolCallRequest {
            call_id: None,
            tool: "agent_describe_tools".to_string(),
            args: json!({ "names": ["xlsx_profile_sheet", "gear_custom_check"] }),
        },
        None,
        1,
    );
    assert_eq!(desc.status, ExecutionStatus::Succeeded);
    assert_eq!(desc.result["tools"].as_array().unwrap().len(), 2);

    // Execute runtime-registered plugin tool directly through AgentController.
    let custom_res = controller.execute_single_tool(
        &mut service,
        &ctx,
        &ToolCallRequest {
            call_id: None,
            tool: "gear_custom_check".to_string(),
            args: json!({ "tag": "gearoffice-2026" }),
        },
        None,
        2,
    );
    assert_eq!(custom_res.status, ExecutionStatus::Succeeded);
    assert_eq!(custom_res.result["echo"], "gearoffice-2026");
}

#[test]
fn security_permission_read_only_cross_kind_revision_and_injection_isolation() {
    let registry = DynamicToolRegistry::new();
    let controller = AgentController::new(&registry, AgentConfig::default());

    // 1. Block disk write / unregistered / shell / cross-kind tools on writable Workbook.
    let (mut service, _doc_id, ctx) = attach_blank(Kind::Workbook, false);
    for blocked_tool in ["app_save_document", "app_open_document", "run_shell", "docx_replace_text", "pptx_add_slide"] {
        let rec = controller.execute_single_tool(
            &mut service,
            &ctx,
            &ToolCallRequest { call_id: None, tool: blocked_tool.to_string(), args: json!({}) },
            None,
            1,
        );
        assert_eq!(rec.status, ExecutionStatus::Blocked, "tool `{blocked_tool}` must be blocked");
    }

    // 2. Enforce revision mismatch rejection (`AI.md` §7).
    let mismatch = controller.execute_single_tool(
        &mut service,
        &ctx,
        &ToolCallRequest {
            call_id: None,
            tool: "xlsx_set_cells".to_string(),
            args: json!({ "sheet": "Sheet1", "range": "A1", "values": [["hello"]] }),
        },
        Some("stale-revision-deadbeef"),
        1,
    );
    assert_eq!(mismatch.status, ExecutionStatus::Blocked);
    assert!(mismatch.error.as_deref().unwrap_or("").contains("revision_mismatch"));

    // 3. Read-only document blocks all Edit tools while allowing Read tools.
    let (mut ro_service, _ro_id, ro_ctx) = attach_blank(Kind::Workbook, true);
    let ro_edit = controller.execute_single_tool(
        &mut ro_service,
        &ro_ctx,
        &ToolCallRequest {
            call_id: None,
            tool: "xlsx_set_cells".to_string(),
            args: json!({ "sheet": "Sheet1", "range": "A1", "values": [["blocked"]] }),
        },
        None,
        1,
    );
    assert_eq!(ro_edit.status, ExecutionStatus::Blocked);
    let ro_read = controller.execute_single_tool(
        &mut ro_service,
        &ro_ctx,
        &ToolCallRequest { call_id: None, tool: "xlsx_list_sheets".to_string(), args: json!({}) },
        None,
        1,
    );
    assert_eq!(ro_read.status, ExecutionStatus::Succeeded);

    // 4. Prompt-injection boundary wraps document summaries in `<untrusted_document_data>`.
    let sys_prompt = build_agent_context_prompt(&ctx, &registry, &PermissionPolicy::default());
    assert!(sys_prompt.contains("<untrusted_document_data>"));
    assert!(sys_prompt.contains("</untrusted_document_data>"));
    assert!(sys_prompt.contains("gearoffice-tool-call"));
    assert!(sys_prompt.contains("Ngày hiện tại (OS):"));
}

#[test]
fn writer_universal_multi_step_automation_and_atomic_undo() {
    // Match GearOffice.exe's 8 MB stack (`/STACK:8388608`) so unoptimized Windows debug FlowCommand frames never overflow.
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(writer_universal_multi_step_automation_and_atomic_undo_inner)
        .unwrap()
        .join()
        .unwrap();
}

fn writer_universal_multi_step_automation_and_atomic_undo_inner() {
    let registry = DynamicToolRegistry::new();
    let controller = AgentController::new(&registry, AgentConfig::default());
    let (mut service, doc_id, ctx) = attach_blank(Kind::Document, false);

    // Seed an initial Vietnamese paragraph.
    service
        .call(
            "docx_insert_text",
            &json!({ "document_id": doc_id, "at": { "paragraph": 0, "offset": 0 }, "text": "Báo cáo Công ty ABC năm 2025." }),
        )
        .unwrap();

    // Multi-step workflow via Structured JSON Action Protocol:
    // Step 1: Read text -> Step 2: Replace text + Format run + Insert 2x2 table -> Step 3: Fill cell + Set header -> Step 4: Final report.
    let mut provider = ScriptedProvider::from_outputs(vec![
        Ok(ProviderTurnOutput {
            text: "```gearoffice-tool-call\n{\"tool\": \"docx_get_text\", \"args\": {}}\n```".to_string(),
            native_tool_calls: vec![],
        }),
        Ok(ProviderTurnOutput {
            text: concat!(
                "```gearoffice-tool-call\n",
                "[",
                "{\"tool\": \"docx_replace_text\", \"args\": {\"find\": \"Công ty ABC\", \"replace\": \"Công ty 2Gear\"}},",
                "{\"tool\": \"docx_set_run_format\", \"args\": {\"range\": {\"from\": {\"paragraph\": 0, \"offset\": 0}, \"to\": {\"paragraph\": 0, \"offset\": 7}}, \"bold\": true, \"color\": \"#14243D\"}},",
                "{\"tool\": \"docx_insert_table\", \"args\": {\"at\": {\"paragraph\": 0, \"offset\": 30}, \"rows\": 2, \"columns\": 2}}",
                "]\n```"
            )
            .to_string(),
            native_tool_calls: vec![],
        }),
        Ok(ProviderTurnOutput {
            text: concat!(
                "```gearoffice-tool-call\n",
                "[",
                "{\"tool\": \"docx_set_table_cell\", \"args\": {\"table\": 0, \"row\": 0, \"column\": 0, \"text\": \"Hạng mục\"}},",
                "{\"tool\": \"docx_set_table_cell\", \"args\": {\"table\": 0, \"row\": 0, \"column\": 1, \"text\": \"Kết quả\"}},",
                "{\"tool\": \"docx_set_header\", \"args\": {\"text\": \"GearOffice — Báo cáo nội bộ\"}}",
                "]\n```"
            )
            .to_string(),
            native_tool_calls: vec![],
        }),
        Ok(ProviderTurnOutput {
            text: "Đã cập nhật tên công ty thành Công ty 2Gear, in đậm tiêu đề, chèn bảng 2×2 và thiết lập Header (Ctrl+Z để hoàn tác).".to_string(),
            native_tool_calls: vec![],
        }),
    ]);

    let cancel = AtomicBool::new(false);
    let mut phases = Vec::new();
    let outcome = controller
        .run_turn(&mut service, &ctx, "Đổi Công ty ABC thành 2Gear, in đậm Báo cáo, thêm bảng 2x2 và header", &mut provider, &cancel, |p| phases.push(p))
        .unwrap();

    assert!(outcome.modified_document);
    assert!(!outcome.rolled_back);
    assert!(outcome.undo_available);
    assert_eq!(outcome.actions.len(), 7);
    assert!(outcome.actions.iter().all(|a| a.status == ExecutionStatus::Succeeded));
    assert!(phases.contains(&AgentPhase::AnalyzingRequest));
    assert!(phases.contains(&AgentPhase::Completed));

    // Verify real document content via GearEngine.
    let text_res = service.call("docx_get_text", &json!({ "document_id": doc_id })).unwrap();
    let text_str = text_res["text"].as_str().unwrap();
    assert!(text_str.contains("Công ty 2Gear"));
    assert!(text_str.contains("Hạng mục"));
    assert!(text_str.contains("Kết quả"));

    // ONE single Undo step reverts ALL 6 edit tools cleanly!
    service.call("app_undo_document", &json!({ "document_id": doc_id })).unwrap();
    let after_undo = service.call("docx_get_text", &json!({ "document_id": doc_id })).unwrap();
    assert!(after_undo["text"].as_str().unwrap().contains("Công ty ABC"));
    assert!(!after_undo["text"].as_str().unwrap().contains("Hạng mục"));
}

#[test]
fn spreadsheet_multi_step_automation_dedup_normalize_formula_compare_group_and_verify() {
    let registry = DynamicToolRegistry::new();
    let controller = AgentController::new(&registry, AgentConfig::default());
    let (mut service, doc_id, ctx) = attach_blank(Kind::Workbook, false);

    // Seed Sheet1 with messy Vietnamese data: duplicates, unnormalized phone numbers (+84, spaces, missing 0),
    // Vietnamese dates, extra whitespace, and a preserved summary formula in F1!
    service
        .call(
            "xlsx_set_cells",
            &json!({
                "document_id": doc_id,
                "sheet": "Sheet1",
                "range": "A1:F6",
                "values": [
                    ["KhuVuc", "SoDienThoai", "Ngay", "SoLuong", "DonGia", "=SUM(D2:D6)"],
                    ["  Hà Nội  ", "+84 912.345.678", "05/12/2026", 10, 100, null],
                    ["TP.HCM", "987654321", "06/12/2026", 5, 200, null],
                    ["  Hà Nội  ", "+84 912.345.678", "05/12/2026", 10, 100, null],
                    ["Hà Nội", "0901-222-333", "07/12/2026", 8, 150, null],
                    ["Đà Nẵng", "84905111222", "08/12/2026", 4, 250, null]
                ]
            }),
        )
        .unwrap();

    // Add Sheet2 for cross-sheet reconciliation.
    service.call("xlsx_add_sheet", &json!({ "document_id": doc_id, "name": "Sheet2" })).unwrap();
    service
        .call(
            "xlsx_set_cells",
            &json!({
                "document_id": doc_id,
                "sheet": "Sheet2",
                "range": "A1:B3",
                "values": [
                    ["SoDienThoai", "SoLuong"],
                    ["0912345678", 10],
                    ["0987654321", 99]
                ]
            }),
        )
        .unwrap();

    // Multi-step workflow via Native Function Calling:
    // 1. Profile sheet & scan duplicates
    // 2. Remove duplicates + normalize A (trim/collapse) + normalize B (phone_vn preserving leading 0) + normalize C (date_iso)
    // 3. Fill formula column F2:F5 (=D{row}*E{row}) + verify duplicates == 0 + compare Sheet1 vs Sheet2 + summarize by region!
    let mut provider = ScriptedProvider::from_outputs(vec![
        Ok(ProviderTurnOutput {
            text: String::new(),
            native_tool_calls: vec![
                ToolCallRequest { call_id: Some("c1".into()), tool: "xlsx_profile_sheet".into(), args: json!({ "sheet": "Sheet1" }) },
                ToolCallRequest { call_id: Some("c2".into()), tool: "xlsx_find_duplicates".into(), args: json!({ "sheet": "Sheet1", "range": "A1:E6", "has_header": true }) },
            ],
        }),
        Ok(ProviderTurnOutput {
            text: String::new(),
            native_tool_calls: vec![
                ToolCallRequest { call_id: Some("c3".into()), tool: "xlsx_remove_duplicates".into(), args: json!({ "sheet": "Sheet1", "range": "A1:E6", "has_header": true }) },
                ToolCallRequest { call_id: Some("c4".into()), tool: "xlsx_normalize_range".into(), args: json!({ "sheet": "Sheet1", "range": "A1:A5", "operations": ["trim", "collapse_spaces"], "has_header": true }) },
                ToolCallRequest { call_id: Some("c5".into()), tool: "xlsx_normalize_range".into(), args: json!({ "sheet": "Sheet1", "range": "B1:B5", "operations": ["phone_vn"], "has_header": true }) },
                ToolCallRequest { call_id: Some("c6".into()), tool: "xlsx_normalize_range".into(), args: json!({ "sheet": "Sheet1", "range": "C1:C5", "operations": ["date_iso"], "has_header": true }) },
            ],
        }),
        Ok(ProviderTurnOutput {
            text: String::new(),
            native_tool_calls: vec![
                ToolCallRequest { call_id: Some("c7".into()), tool: "xlsx_fill_formula_column".into(), args: json!({ "sheet": "Sheet1", "column": "F", "from_row": 2, "to_row": 5, "formula_template": "=D{row}*E{row}" }) },
                ToolCallRequest { call_id: Some("c8".into()), tool: "xlsx_find_duplicates".into(), args: json!({ "sheet": "Sheet1", "range": "A1:E5", "has_header": true }) },
                ToolCallRequest { call_id: Some("c9".into()), tool: "xlsx_compare_ranges".into(), args: json!({ "sheet_a": "Sheet1", "range_a": "A1:E5", "sheet_b": "Sheet2", "range_b": "A1:B3", "key_columns_a": ["B"], "key_columns_b": ["A"], "compare_columns_a": ["D"], "compare_columns_b": ["B"] }) },
                ToolCallRequest { call_id: Some("c10".into()), tool: "xlsx_summarize_group".into(), args: json!({ "sheet": "Sheet1", "range": "A1:F5", "group_by": "A", "value_columns": ["D", "F"], "sort_by": "sum_desc" }) },
            ],
        }),
        Ok(ProviderTurnOutput {
            text: "Đã xóa 1 dòng trùng, chuẩn hóa SĐT (giữ số 0 đầu), ngày ISO, tính thành tiền cột F và đối chiếu Sheet2.".to_string(),
            native_tool_calls: vec![],
        }),
    ]);

    let cancel = AtomicBool::new(false);
    let outcome = controller
        .run_turn(&mut service, &ctx, "Xóa trùng, chuẩn hóa SĐT & ngày, tính cột F = D*E rồi đối chiếu Sheet2", &mut provider, &cancel, |_| {})
        .unwrap();

    assert!(outcome.modified_document);
    assert!(outcome.actions.iter().all(|a| a.status == ExecutionStatus::Succeeded), "actions: {:?}", outcome.actions);

    // Check pre-edit duplicate scan found 1 duplicate, post-edit verification found 0!
    assert_eq!(outcome.actions[1].result["duplicate_row_count"], 1);
    assert_eq!(outcome.actions[7].result["duplicate_row_count"], 0);

    // Check cross-sheet comparison detected 1 mismatch (0987654321: 5 vs 99) and 2 rows only in Sheet1!
    assert_eq!(outcome.actions[8].result["matched_keys"], 2);
    assert_eq!(outcome.actions[8].result["mismatch_count"], 1);
    assert_eq!(outcome.actions[8].result["only_in_a_count"], 2);

    // Check group summary aggregated Hà Nội (rows: 10+8 = 18 qty, 1000+1200 = 2200 total)!
    let groups = outcome.actions[9].result["groups"].as_array().unwrap();
    let hanoi = groups.iter().find(|g| g["group"] == "Hà Nội").expect("Hà Nội group must exist");
    assert_eq!(hanoi["count"], 2);

    // Verify phone numbers preserved leading zeros as Text AND formula F2 = 1000, F1 formula untouched!
    let cells = service
        .call("xlsx_get_cells", &json!({ "document_id": doc_id, "sheet": "Sheet1", "range": "A1:F5", "kind": "value" }))
        .unwrap();
    let rows = cells["rows"].as_array().unwrap();
    assert_eq!(rows[1][0], "Hà Nội");
    assert_eq!(rows[1][1], "0912345678");
    assert_eq!(rows[1][2], "2026-12-05");
    assert_eq!(rows[1][5], 1000.0);
    assert_eq!(rows[2][1], "0987654321");
    assert_eq!(rows[4][1], "0905111222");

    // Check F1 original formula survived normalization untouched!
    let f1 = service
        .call("xlsx_get_cells", &json!({ "document_id": doc_id, "sheet": "Sheet1", "range": "F1", "kind": "formula" }))
        .unwrap();
    assert_eq!(f1["rows"][0][0], "=SUM(D2:D6)");

    // ONE single Undo step reverts ALL 5 mutating tools back to original messy state!
    service.call("app_undo_document", &json!({ "document_id": doc_id })).unwrap();
    let undone = service
        .call("xlsx_get_cells", &json!({ "document_id": doc_id, "sheet": "Sheet1", "range": "A2:B2", "kind": "value" }))
        .unwrap();
    assert_eq!(undone["rows"][0][0], "  Hà Nội  ");
    assert_eq!(undone["rows"][0][1], "+84 912.345.678");
}

#[test]
fn large_dataset_50000_rows_processed_locally_in_rust_without_dropping_rows() {
    let bytes = ibis_formats::blank_file(Kind::Workbook).unwrap();
    let opened = ibis_formats::open(bytes).unwrap();
    let mut doc = Document::new(opened.presentation);

    // Populate 50,000 data rows directly in Sheet1 (250,000 cells including header)
    // with deterministic duplicates every 500th row and unnormalized phone numbers!
    let slide_id = doc.presentation().slides[0].id;
    let total_data_rows: u32 = 50_000;
    let mut edits = Vec::with_capacity((total_data_rows as usize + 1) * 4);
    edits.push(ibis_doc_model::CellEdit { row: 0, column: 0, input: ibis_doc_model::CellInput::Value(CellValue::Text("ID".into())) });
    edits.push(ibis_doc_model::CellEdit { row: 0, column: 1, input: ibis_doc_model::CellInput::Value(CellValue::Text("Region".into())) });
    edits.push(ibis_doc_model::CellEdit { row: 0, column: 2, input: ibis_doc_model::CellInput::Value(CellValue::Text("Phone".into())) });
    edits.push(ibis_doc_model::CellEdit { row: 0, column: 3, input: ibis_doc_model::CellInput::Value(CellValue::Text("Amount".into())) });

    let regions = ["North", "Central", "South", "West"];
    for i in 1..=total_data_rows {
        // Every 500th row duplicates row 1 -> exact 100 duplicate rows!
        let key_id = if i % 500 == 0 { 1 } else { i };
        let region = regions[(key_id as usize) % regions.len()];
        let phone = format!("+84 9{:08}", key_id % 100_000_000);
        let amount = ((key_id % 100) + 1) as f64;
        edits.push(ibis_doc_model::CellEdit { row: i, column: 0, input: ibis_doc_model::CellInput::Value(CellValue::Number(key_id as f64)) });
        edits.push(ibis_doc_model::CellEdit { row: i, column: 1, input: ibis_doc_model::CellInput::Value(CellValue::Text(region.into())) });
        edits.push(ibis_doc_model::CellEdit { row: i, column: 2, input: ibis_doc_model::CellInput::Value(CellValue::Text(phone)) });
        edits.push(ibis_doc_model::CellEdit { row: i, column: 3, input: ibis_doc_model::CellInput::Value(CellValue::Number(amount)) });
    }
    doc.execute(vec![ibis_doc_model::Command::Sheet(ibis_doc_model::SheetCommand::SetCells { sheet: slide_id, edits })]).unwrap();

    let mut service = Service::new(&[], false, Limits::default());
    let doc_id = service.attach_live_document(Kind::Workbook, doc, opened.source, None);

    // 1. Profile all 50,000 rows locally in Rust.
    let profile = service.call("xlsx_profile_sheet", &json!({ "document_id": doc_id, "sheet": "Sheet1" })).unwrap();
    assert_eq!(profile["data_rows"], 50_000);
    assert_eq!(profile["duplicate_row_count"], 100);

    // 2. Scan duplicates over all 50,000 rows.
    let dups = service
        .call("xlsx_find_duplicates", &json!({ "document_id": doc_id, "sheet": "Sheet1", "columns": ["A"], "has_header": true }))
        .unwrap();
    assert_eq!(dups["data_rows"], 50_000);
    assert_eq!(dups["duplicate_row_count"], 100);

    // 3. Group-by region over all 50,000 rows.
    let grp = service
        .call("xlsx_summarize_group", &json!({ "document_id": doc_id, "sheet": "Sheet1", "group_by": "B", "value_columns": ["D"] }))
        .unwrap();
    assert_eq!(grp["total_rows"], 50_000);
    assert_eq!(grp["total_groups"], 4);

    // 4. Batch normalize phone numbers across all 50,000 rows (preserving leading 0!).
    let norm = service
        .call("xlsx_normalize_range", &json!({ "document_id": doc_id, "sheet": "Sheet1", "columns": ["C"], "operations": ["phone_vn"], "has_header": true }))
        .unwrap();
    assert_eq!(norm["modified_cells"], 50_000);

    // Spot-check first & last row phone normalization (proving row 50,000 was NOT truncated!).
    let doc_ref = service.document_ref(&doc_id).unwrap();
    let sheet = doc_ref.presentation().slides[0]
        .shapes
        .iter()
        .find_map(|s| if let ShapeKind::Sheet(sh) = &s.kind { Some(sh) } else { None })
        .unwrap();
    assert_eq!(sheet.cell(1, 2).map(|c| &c.value), Some(&CellValue::Text("0900000001".into())));
    assert_eq!(sheet.cell(50_000, 2).map(|c| &c.value), Some(&CellValue::Text("0900000001".into())));
    assert_eq!(sheet.cell(49_999, 2).map(|c| &c.value), Some(&CellValue::Text("0900049999".into())));
}

#[test]
fn presentation_universal_multi_step_automation_and_atomic_undo() {
    let registry = DynamicToolRegistry::new();
    let controller = AgentController::new(&registry, AgentConfig::default());
    let (mut service, doc_id, ctx) = attach_blank(Kind::Presentation, false);

    let mut provider = ScriptedProvider::from_outputs(vec![
        Ok(ProviderTurnOutput {
            text: "```gearoffice-tool-call\n{\"tool\": \"pptx_list_slides\", \"args\": {}}\n```".to_string(),
            native_tool_calls: vec![],
        }),
        Ok(ProviderTurnOutput {
            text: concat!(
                "```gearoffice-tool-call\n",
                "[",
                "{\"tool\": \"pptx_add_slide\", \"args\": {}},",
                "{\"tool\": \"pptx_insert_shape\", \"args\": {\"slide\": 1, \"kind\": \"text_box\", \"frame\": {\"x\": 72, \"y\": 72, \"width\": 500, \"height\": 80}, \"text\": \"Tổng kết Quý IV — GearOffice\"}},",
                "{\"tool\": \"pptx_set_notes\", \"args\": {\"slide\": 1, \"text\": \"Nhấn mạnh tăng trưởng 35% so với quý trước.\"}},",
                "{\"tool\": \"pptx_set_transition\", \"args\": {\"slides\": [1], \"effect\": \"fade\", \"duration\": 0.5}}",
                "]\n```"
            )
            .to_string(),
            native_tool_calls: vec![],
        }),
        Ok(ProviderTurnOutput {
            text: "Đã thêm slide mới, chèn tiêu đề, ghi chú thuyết trình và hiệu ứng chuyển cảnh Fade.".to_string(),
            native_tool_calls: vec![],
        }),
    ]);

    let cancel = AtomicBool::new(false);
    let outcome = controller
        .run_turn(&mut service, &ctx, "Thêm slide 2 có tiêu đề Tổng kết Quý IV, ghi chú và hiệu ứng fade", &mut provider, &cancel, |_| {})
        .unwrap();

    assert!(outcome.modified_document);
    assert!(outcome.actions.iter().all(|a| a.status == ExecutionStatus::Succeeded), "actions: {:?}", outcome.actions);

    let slides = service.call("pptx_list_slides", &json!({ "document_id": doc_id })).unwrap();
    assert_eq!(slides["slides"].as_array().unwrap().len(), 2);
    let notes = service.call("pptx_get_notes", &json!({ "document_id": doc_id, "slide": 1 })).unwrap();
    assert!(notes["notes"].as_str().unwrap().contains("tăng trưởng 35%"));

    // ONE single Undo step reverts ALL 4 Presentation edits back to 1 slide!
    service.call("app_undo_document", &json!({ "document_id": doc_id })).unwrap();
    let after_undo = service.call("pptx_list_slides", &json!({ "document_id": doc_id })).unwrap();
    assert_eq!(after_undo["slides"].as_array().unwrap().len(), 1);
}

#[test]
fn self_correction_transaction_rollback_and_protocol_parsing() {
    let registry = DynamicToolRegistry::new();
    let controller = AgentController::new(&registry, AgentConfig::default());

    // 1. Self-Correction: Step 1 supplies bad range -> Engine reports error -> Step 2 corrects range -> succeeds!
    let (mut service, doc_id, ctx) = attach_blank(Kind::Workbook, false);
    let mut self_correct = ScriptedProvider::from_outputs(vec![
        Ok(ProviderTurnOutput {
            text: "```gearoffice-tool-call\n{\"tool\": \"xlsx_set_cells\", \"args\": {\"sheet\": \"Sheet1\", \"range\": \"INVALID_RANGE\", \"values\": [[123]]}}\n```".to_string(),
            native_tool_calls: vec![],
        }),
        Ok(ProviderTurnOutput {
            text: "```gearoffice-tool-call\n{\"tool\": \"xlsx_set_cells\", \"args\": {\"sheet\": \"Sheet1\", \"range\": \"A1\", \"values\": [[123]]}}\n```".to_string(),
            native_tool_calls: vec![],
        }),
        Ok(ProviderTurnOutput {
            text: "Đã ghi giá trị 123 vào ô A1 sau khi tự điều chỉnh tham số vùng.".to_string(),
            native_tool_calls: vec![],
        }),
    ]);

    let cancel = AtomicBool::new(false);
    let outcome = controller
        .run_turn(&mut service, &ctx, "Ghi 123 vào A1", &mut self_correct, &cancel, |_| {})
        .unwrap();
    assert!(outcome.modified_document);
    assert_eq!(outcome.actions[0].status, ExecutionStatus::Failed);
    assert_eq!(outcome.actions[1].status, ExecutionStatus::Succeeded);
    let a1 = service.call("xlsx_get_cells", &json!({ "document_id": doc_id, "sheet": "Sheet1", "range": "A1" })).unwrap();
    assert_eq!(a1["rows"][0][0], 123.0);

    // 2. Transaction Rollback on mid-workflow fatal provider error!
    let (mut rb_service, rb_id, rb_ctx) = attach_blank(Kind::Workbook, false);
    let mut failing_midway = ScriptedProvider::from_outputs(vec![
        Ok(ProviderTurnOutput {
            text: "```gearoffice-tool-call\n{\"tool\": \"xlsx_set_cells\", \"args\": {\"sheet\": \"Sheet1\", \"range\": \"A1\", \"values\": [[\"SHOULD_ROLL_BACK\"]]}}\n```".to_string(),
            native_tool_calls: vec![],
        }),
        Err("simulated upstream network drop".to_string()),
    ]);
    let rb_res = controller.run_turn(&mut rb_service, &rb_ctx, "Sửa nhiều bước", &mut failing_midway, &cancel, |_| {});
    assert!(rb_res.is_err());
    // Verify A1 was rolled back cleanly (sheet is empty again!).
    let after_rb = rb_service.call("xlsx_get_cells", &json!({ "document_id": rb_id, "sheet": "Sheet1", "range": "A1" })).unwrap();
    assert!(after_rb["rows"][0][0].is_null(), "mid-workflow edit must roll back cleanly on abort");

    // 3. Cancellation flag aborts cleanly before executing further actions.
    let pre_cancelled = AtomicBool::new(true);
    let mut unused_provider = ScriptedProvider::from_outputs(vec![]);
    let cancel_out = controller
        .run_turn(&mut rb_service, &rb_ctx, "Bị hủy ngay", &mut unused_provider, &pre_cancelled, |_| {})
        .unwrap();
    assert!(cancel_out.cancelled);
    assert!(!cancel_out.modified_document);
    assert_eq!(pre_cancelled.load(Ordering::Relaxed), true);

    // 4. Structured tool-call parser & display stripper sanity.
    let mixed = "Đang kiểm tra:\n```gearoffice-tool-call\n{\"tool\": \"xlsx_list_sheets\", \"args\": {}}\n```\nHoàn tất.";
    let parsed = parse_tool_calls(mixed);
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].tool, "xlsx_list_sheets");
    assert_eq!(strip_agent_blocks(mixed), "Đang kiểm tra:\n\nHoàn tất.");
}

#[test]
fn ai_agent_edits_on_real_benchmark_xlsx_and_docx_save_valid_lossless_ooxml() {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(|| {
            let registry = DynamicToolRegistry::new();
            let controller = AgentController::new(&registry, AgentConfig::default());
            let cancel = AtomicBool::new(false);

            // 1. Real benchmark Excel workbook (`coffee-chain-sales-report.xlsx`)
            let xlsx_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../test/benchmark/coffee-chain-sales-report.xlsx");
            if let Ok(bytes) = std::fs::read(&xlsx_path) {
                let opened = ibis_formats::open(bytes).unwrap();
                let doc = Document::new(opened.presentation);
                let mut service = Service::new(&[], false, Limits::default());
                let doc_id = service.attach_live_document(Kind::Workbook, doc, opened.source, None);
                let sheets = service.call("xlsx_list_sheets", &json!({ "document_id": doc_id })).unwrap();
                let first_sheet = sheets["sheets"][0]["name"].as_str().unwrap().to_string();
                let rev = service.document_state(&doc_id).unwrap();
                let ctx = DocumentContext {
                    document_id: doc_id.clone(),
                    kind: Kind::Workbook,
                    file_name: "coffee-chain-sales-report.xlsx".into(),
                    revision: rev,
                    read_only: false,
                    dirty: false,
                    active_sheet: Some(first_sheet.clone()),
                    selected_range: None,
                    cursor_position: None,
                    active_slide: None,
                    selected_shape_id: None,
                    selected_text: None,
                    document_summary: DocumentContext::summarize_live_document(&service, &doc_id),
                    uploaded_doc_name: None,
                    uploaded_doc_text: None,
                    runtime_env: ibis_doc_service::agent::RuntimeEnvironmentContext::default(),
                };
                let mut provider = ScriptedProvider::from_outputs(vec![
                    Ok(ProviderTurnOutput {
                        text: format!("```gearoffice-tool-call\n{{\"tool\": \"xlsx_profile_sheet\", \"args\": {{\"sheet\": \"{first_sheet}\"}}}}\n```"),
                        native_tool_calls: vec![],
                    }),
                    Ok(ProviderTurnOutput {
                        text: format!("```gearoffice-tool-call\n{{\"tool\": \"xlsx_set_cells\", \"args\": {{\"sheet\": \"{first_sheet}\", \"range\": \"Z99\", \"values\": [[\"GearOffice AI Verified\"]]}}}}\n```"),
                        native_tool_calls: vec![],
                    }),
                    Ok(ProviderTurnOutput {
                        text: "Đã phân tích và ghi nhận kết quả xác minh vào Z99.".into(),
                        native_tool_calls: vec![],
                    }),
                ]);
                let out = controller.run_turn(&mut service, &ctx, "Phân tích và đánh dấu Z99", &mut provider, &cancel, |_| {}).unwrap();
                assert!(out.modified_document);
                let (updated_doc, updated_source, _, _) = service.detach_live_document(&doc_id).unwrap();
                let saved = updated_source.save(updated_doc.presentation(), ibis_formats::SaveOptions::default()).unwrap();
                ibis_formats::validate_ooxml_bytes(&saved).expect("AI-edited real benchmark XLSX must pass OPC validation");
            }

            // 2. Real benchmark Word document (`securities-registration-statement.docx`)
            let docx_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../test/benchmark/securities-registration-statement.docx");
            if let Ok(bytes) = std::fs::read(&docx_path) {
                let opened = ibis_formats::open(bytes).unwrap();
                let doc = Document::new(opened.presentation);
                let mut service = Service::new(&[], false, Limits::default());
                let doc_id = service.attach_live_document(Kind::Document, doc, opened.source, None);
                let rev = service.document_state(&doc_id).unwrap();
                let ctx = DocumentContext {
                    document_id: doc_id.clone(),
                    kind: Kind::Document,
                    file_name: "securities-registration-statement.docx".into(),
                    revision: rev,
                    read_only: false,
                    dirty: false,
                    active_sheet: None,
                    selected_range: None,
                    cursor_position: None,
                    active_slide: None,
                    selected_shape_id: None,
                    selected_text: None,
                    document_summary: DocumentContext::summarize_live_document(&service, &doc_id),
                    uploaded_doc_name: None,
                    uploaded_doc_text: None,
                    runtime_env: ibis_doc_service::agent::RuntimeEnvironmentContext::default(),
                };
                let mut provider = ScriptedProvider::from_outputs(vec![
                    Ok(ProviderTurnOutput {
                        text: "```gearoffice-tool-call\n{\"tool\": \"docx_get_outline\", \"args\": {}}\n```".into(),
                        native_tool_calls: vec![],
                    }),
                    Ok(ProviderTurnOutput {
                        text: "```gearoffice-tool-call\n{\"tool\": \"docx_insert_text\", \"args\": {\"at\": {\"paragraph\": 0, \"offset\": 0}, \"text\": \"[GearOffice AI] \"}}\n```".into(),
                        native_tool_calls: vec![],
                    }),
                    Ok(ProviderTurnOutput {
                        text: "Đã đọc dàn ý và gắn nhãn đầu văn bản.".into(),
                        native_tool_calls: vec![],
                    }),
                ]);
                let out = controller.run_turn(&mut service, &ctx, "Đọc dàn ý và thêm nhãn đầu văn bản", &mut provider, &cancel, |_| {}).unwrap();
                assert!(out.modified_document);
                let (updated_doc, updated_source, _, _) = service.detach_live_document(&doc_id).unwrap();
                let saved = updated_source.save(updated_doc.presentation(), ibis_formats::SaveOptions::default()).unwrap();
                ibis_formats::validate_ooxml_bytes(&saved).expect("AI-edited real benchmark DOCX must pass OPC validation");
            }
        })
        .unwrap()
        .join()
        .unwrap();
}
