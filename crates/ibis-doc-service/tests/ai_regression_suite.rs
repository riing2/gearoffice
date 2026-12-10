// SPDX-License-Identifier: AGPL-3.0-only
// Comprehensive Anti-Regression & Excel/Word/PPT End-to-End Test Suite
// Verifies actual live Document Model state before and after every AI operation
// (never marks PASS based solely on LLM prose text).

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use ibis_doc_model::flow::{Block, FlowRunKind};
use ibis_doc_model::{CellValue, Command, Document, FlowCommand, FlowPos, InsertFormat, RunFormat, ShapeKind};
use ibis_doc_service::agent::{
    AgentConfig, AgentController, AgentLifecycleState, AiIntelligenceMode, AiProvider,
    ConversationMemory, DocumentContext, DynamicToolRegistry, ExecutionStatus, PermissionPolicy,
    ProviderTurnOutput, ProviderTurnRequest, RuntimeEnvironmentContext, ToolCallRequest,
    build_action_protocol_instruction, build_agent_context_prompt_with_memory,
    detect_intelligence_mode, is_legal_intent, normalize_tool_call_request,
    parse_tool_calls_for_registry, sanitize_provider_response, strip_agent_blocks_for_registry,
};
use ibis_doc_service::clock::{
    FixedClock, RuntimeClockSnapshot, SystemClock, fmt_iso, with_clock_override,
};
use ibis_doc_service::{Limits, Service};
use ibis_formats::Kind;
use serde_json::json;

fn attach_blank(kind: Kind) -> (Service, String, DocumentContext) {
    let bytes = ibis_formats::blank_file(kind).unwrap();
    let opened = ibis_formats::open(bytes).unwrap();
    let doc = Document::new(opened.presentation);
    let mut service = Service::new(&[], false, Limits::default());
    let doc_id = service.attach_live_document(kind, doc, opened.source, None);
    let rev = service.document_state(&doc_id).unwrap();
    let summary = DocumentContext::summarize_live_document(&service, &doc_id);
    let ctx = DocumentContext {
        document_id: doc_id.clone(),
        kind,
        file_name: format!("regression.{kind:?}"),
        revision: rev,
        read_only: false,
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
        runtime_env: RuntimeEnvironmentContext::default(),
    };
    (service, doc_id, ctx)
}

struct MockProvider {
    turns: Vec<Result<ProviderTurnOutput, String>>,
    seen_requests: Vec<ProviderTurnRequest>,
    idx: usize,
}

impl MockProvider {
    fn from_ok(outputs: Vec<ProviderTurnOutput>) -> Self {
        Self {
            turns: outputs.into_iter().map(Ok).collect(),
            seen_requests: Vec::new(),
            idx: 0,
        }
    }

    fn from_results(turns: Vec<Result<ProviderTurnOutput, String>>) -> Self {
        Self {
            turns,
            seen_requests: Vec::new(),
            idx: 0,
        }
    }
}

impl AiProvider for MockProvider {
    fn complete_turn(&mut self, req: &ProviderTurnRequest) -> Result<ProviderTurnOutput, String> {
        self.seen_requests.push(req.clone());
        let item = self
            .turns
            .get(self.idx)
            .cloned()
            .unwrap_or_else(|| Err("mock provider exhausted".to_string()));
        self.idx += 1;
        item
    }
}

fn read_cell_text(service: &Service, doc_id: &str, sheet_name: &str, row_0: u32, col_0: u32) -> String {
    let doc = service.document_ref(doc_id).unwrap();
    let pres = doc.presentation();
    for (idx, slide) in pres.slides.iter().enumerate() {
        let name = slide
            .name
            .as_deref()
            .or_else(|| pres.workbook.as_deref().and_then(|wb| wb.sheets.get(idx)).map(|s| s.name.as_str()));
        if name == Some(sheet_name) {
            for sh in &slide.shapes {
                if let ShapeKind::Sheet(sheet) = &sh.kind {
                    if let Some(cell) = sheet.cells.iter().find(|c| c.row == row_0 && c.column == col_0) {
                        if !cell.text.is_empty() {
                            return cell.text.clone();
                        }
                        return match &cell.value {
                            CellValue::Empty => String::new(),
                            CellValue::Text(s) => s.clone(),
                            CellValue::Number(n) => n.to_string(),
                            CellValue::Bool(b) => if *b { "TRUE".into() } else { "FALSE".into() },
                            CellValue::Error(e) => e.to_string(),
                        };
                    }
                }
            }
        }
    }
    String::new()
}

fn read_cell_number(service: &Service, doc_id: &str, sheet_name: &str, row_0: u32, col_0: u32) -> Option<f64> {
    let doc = service.document_ref(doc_id).unwrap();
    let pres = doc.presentation();
    for (idx, slide) in pres.slides.iter().enumerate() {
        let name = slide
            .name
            .as_deref()
            .or_else(|| pres.workbook.as_deref().and_then(|wb| wb.sheets.get(idx)).map(|s| s.name.as_str()));
        if name == Some(sheet_name) {
            for sh in &slide.shapes {
                if let ShapeKind::Sheet(sheet) = &sh.kind {
                    if let Some(cell) = sheet.cells.iter().find(|c| c.row == row_0 && c.column == col_0) {
                        if let CellValue::Number(n) = cell.value {
                            return Some(n);
                        }
                    }
                }
            }
        }
    }
    None
}

// ============================================================================
// 1. OS Runtime Clock, Injectable FixedClock, Relative Dates & `system_*` Tools
// ============================================================================

#[test]
fn runtime_clock_handles_normal_month_end_year_end_and_leap_year() {
    // Live OS clock sanity check.
    let live = SystemClock::now();
    assert!(live.year >= 2024);
    assert!((1..=12).contains(&live.month));
    assert!((1..=31).contains(&live.day));
    assert!(!live.timezone_name.is_empty());
    assert!(!live.locale.is_empty());

    // 1. Leap year Feb 29, 2024
    let leap = RuntimeClockSnapshot::from_parts(2024, 2, 29, 9, 30, 0, 420, "SE Asia Standard Time", "vi-VN");
    assert_eq!(leap.iso_date(), "2024-02-29");
    assert_eq!(leap.vi_slash_date(), "29/02/2024");
    assert_eq!(leap.vi_admin_date(), "ngày 29 tháng 02 năm 2024");
    assert_eq!(leap.weekday_vi(), "Thứ Năm");
    assert_eq!(fmt_iso(leap.add_days(-1)), "2024-02-28");
    assert_eq!(fmt_iso(leap.add_days(1)), "2024-03-01");
    assert_eq!(fmt_iso(leap.end_of_month()), "2024-02-29");

    // 2. Non-leap year Feb 28, 2025
    let non_leap = RuntimeClockSnapshot::from_parts(2025, 2, 28, 14, 15, 0, 420, "SE Asia Standard Time", "vi-VN");
    assert_eq!(fmt_iso(non_leap.add_days(1)), "2025-03-01");
    assert_eq!(fmt_iso(non_leap.end_of_month()), "2025-02-28");

    // 3. Month-end April 30, 2026 -> tomorrow is May 1, 2026
    let month_end = RuntimeClockSnapshot::from_parts(2026, 4, 30, 18, 0, 0, 420, "SE Asia Standard Time", "vi-VN");
    assert_eq!(fmt_iso(month_end.add_days(1)), "2026-05-01");
    assert_eq!(month_end.vi_admin_date(), "ngày 30 tháng 4 năm 2026");

    // 4. Year-end December 31, 2026 -> tomorrow is Jan 1, 2027, prev month Nov 2026
    let year_end = RuntimeClockSnapshot::from_parts(2026, 12, 31, 23, 59, 0, 420, "SE Asia Standard Time", "vi-VN");
    assert_eq!(fmt_iso(year_end.add_days(1)), "2027-01-01");
    assert_eq!(fmt_iso(year_end.prev_month_range().0), "2026-11-01");
    assert_eq!(fmt_iso(year_end.prev_month_range().1), "2026-11-30");
    assert_eq!(fmt_iso(year_end.next_month_range().0), "2027-01-01");
    assert_eq!(fmt_iso(year_end.next_month_range().1), "2027-01-31");

    // 5. System tools (`system_get_current_date`, `system_get_current_time`, `system_get_timezone`, `system_get_locale`)
    //    AND dotted alias normalization (`system.get_current_date` -> `system_get_current_date`).
    let (mut service, _doc_id, ctx) = attach_blank(Kind::Document);
    let reg = DynamicToolRegistry::new();
    let policy = PermissionPolicy::default();
    let controller = AgentController::new(&reg, AgentConfig::default());

    with_clock_override(leap.clone(), || {
        let alias_req = ToolCallRequest {
            call_id: None,
            tool: "system.get_current_date".into(),
            args: json!({ "offset_days": 1 }),
        };
        let norm = normalize_tool_call_request(&alias_req, &ctx, &reg, &policy);
        assert_eq!(norm.tool, "system_get_current_date");

        let rec = controller.execute_single_tool(&mut service, &ctx, &alias_req, None, 1);
        assert_eq!(rec.status, ExecutionStatus::Succeeded);
        assert_eq!(rec.result["iso_date"], "2024-03-01");
        assert_eq!(rec.result["today_iso"], "2024-02-29");
        assert_eq!(rec.result["is_leap_year"], true);

        let time_rec = controller.execute_single_tool(
            &mut service,
            &ctx,
            &ToolCallRequest { call_id: None, tool: "system_get_current_time".into(), args: json!({}) },
            None,
            1,
        );
        assert_eq!(time_rec.result["time"], "09:30:00");
        assert_eq!(time_rec.result["utc_offset"], "+07:00");

        let tz_rec = controller.execute_single_tool(
            &mut service,
            &ctx,
            &ToolCallRequest { call_id: None, tool: "system_get_timezone".into(), args: json!({}) },
            None,
            1,
        );
        assert_eq!(tz_rec.result["utc_offset_minutes"], 420);

        let loc_rec = controller.execute_single_tool(
            &mut service,
            &ctx,
            &ToolCallRequest { call_id: None, tool: "system_get_locale".into(), args: json!({}) },
            None,
            1,
        );
        assert_eq!(loc_rec.result["locale"], "vi-VN");
        assert_eq!(loc_rec.result["language"], "vi");
    });
}

// ============================================================================
// 2. Writer Reliability: Multi-Run Formatting, NBSP, Table, Postcondition & Clock
// ============================================================================

#[test]
fn writer_partial_edit_preserves_multirun_formatting_catches_wrong_date_and_verifies_real_model() {
    // Match GearOffice.exe's 8 MB stack (`/STACK:8388608`) for debug FlowCommand frames on Windows.
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(writer_partial_edit_preserves_multirun_formatting_catches_wrong_date_and_verifies_real_model_inner)
        .unwrap()
        .join()
        .unwrap();
}

fn writer_partial_edit_preserves_multirun_formatting_catches_wrong_date_and_verifies_real_model_inner() {
    // Build a realistic formatted Word document BEFORE attaching: multi-run paragraph, bold/italic + custom font,
    // NBSP space inside a date, plus an untouched paragraph and table so we verify zero formatting/table loss.
    let bytes = ibis_formats::blank_file(Kind::Document).unwrap();
    let opened = ibis_formats::open(bytes).unwrap();
    let mut doc = Document::new(opened.presentation);
    let p0_id = match &doc.presentation().flow.as_deref().unwrap().body[0] {
        Block::Paragraph(p) => p.id,
        _ => panic!("expected first paragraph"),
    };
    let bold_times = InsertFormat {
        format: RunFormat {
            bold: Some(true),
            italic: Some(true),
            font: Some("Times New Roman".into()),
            size: Some(1400),
            ..RunFormat::default()
        },
        char_style: None,
    };
    doc.execute(vec![
        Command::Flow(FlowCommand::InsertText {
            at: FlowPos::new(p0_id, 0),
            text: "Địa điểm, ngày\u{00a0}".into(),
            format: Some(bold_times.clone()),
        }),
        Command::Flow(FlowCommand::InsertText {
            at: FlowPos::new(p0_id, 15),
            text: "01 tháng 01 năm 2024".into(),
            format: Some(bold_times),
        }),
    ])
    .unwrap();
    let mut service = Service::new(&[], false, Limits::default());
    let doc_id = service.attach_live_document(Kind::Document, doc, opened.source, None);
    let mut ctx = DocumentContext {
        document_id: doc_id.clone(),
        kind: Kind::Document,
        file_name: "regression.Document".into(),
        revision: service.document_state(&doc_id).unwrap(),
        read_only: false,
        dirty: false,
        active_sheet: None,
        selected_range: None,
        cursor_position: Some("P0:offset 0".into()),
        active_slide: None,
        selected_shape_id: None,
        selected_text: None,
        document_summary: String::new(),
        uploaded_doc_name: None,
        uploaded_doc_text: None,
        runtime_env: RuntimeEnvironmentContext::default(),
    };
    service
        .call(
            "docx_insert_paragraph",
            &json!({ "document_id": doc_id, "paragraph": 0, "position": "after", "text": "Đoạn nội dung giữ nguyên hoàn toàn." }),
        )
        .unwrap();
    service
        .call(
            "docx_insert_table",
            &json!({
                "document_id": doc_id,
                "at": { "paragraph": 1, "offset": 0 },
                "rows": 2,
                "columns": 2,
                "cells": [["Hạng mục", "Giá trị"], ["Hồ sơ A", "Đạt"]]
            }),
        )
        .unwrap();

    // Verify improved DocumentContext summary includes table cell text (no more blind `[Table 0: 2x2]`!).
    ctx.document_summary = DocumentContext::summarize_live_document(&service, &doc_id);
    assert!(ctx.document_summary.contains("Hồ sơ A"), "Word summary must include table cell text");
    assert!(ctx.document_summary.contains("Đoạn nội dung giữ nguyên hoàn toàn."));

    let fixed_snap = RuntimeClockSnapshot::from_parts(2026, 4, 30, 10, 0, 0, 420, "SE Asia Standard Time", "vi-VN");
    let fixed_clock = Arc::new(FixedClock(fixed_snap.clone()));
    ctx = ctx.with_clock(fixed_clock.as_ref());

    // Simulate an LLM that:
    // Step 1: accidentally tries to replace a non-existent string (`replaced: 0`) -> Postcondition catches!
    // Step 2: accidentally writes a hallucinated date ("ngày 15 tháng 03 năm 2025") when prompt says "hôm nay" -> Postcondition catches!
    // Step 3: self-corrects to the exact OS clock date ("ngày 30 tháng 4 năm 2026") -> Postcondition PASSES!
    let mut provider = MockProvider::from_ok(vec![
        ProviderTurnOutput {
            text: "```gearoffice-tool-call\n{\"tool\":\"docx_replace_text\",\"args\":{\"find\":\"chuỗi không tồn tại\",\"replace\":\"ngày 30 tháng 4 năm 2026\"}}\n```".into(),
            native_tool_calls: vec![],
        },
        ProviderTurnOutput {
            text: "```gearoffice-tool-call\n{\"tool\":\"docx_replace_text\",\"args\":{\"find\":\"ngày 01 tháng 01 năm 2024\",\"replace\":\"ngày 15 tháng 03 năm 2025\"}}\n```".into(),
            native_tool_calls: vec![],
        },
        ProviderTurnOutput {
            text: "```gearoffice-tool-call\n{\"tool\":\"docx_replace_text\",\"args\":{\"find\":\"ngày 15 tháng 03 năm 2025\",\"replace\":\"ngày 30 tháng 4 năm 2026\"}}\n```".into(),
            native_tool_calls: vec![],
        },
        ProviderTurnOutput {
            text: "Đã cập nhật ngày văn bản thành hôm nay (ngày 30 tháng 4 năm 2026).".into(),
            native_tool_calls: vec![],
        },
    ]);

    let reg = DynamicToolRegistry::new();
    let controller = AgentController::new(
        &reg,
        AgentConfig {
            clock: Some(fixed_clock),
            ..AgentConfig::default()
        },
    );
    let cancel = AtomicBool::new(false);
    let out = controller
        .run_turn(&mut service, &ctx, "Đổi ngày trong văn bản thành hôm nay", &mut provider, &cancel, |_| {})
        .unwrap();

    assert_eq!(out.lifecycle_state, AgentLifecycleState::Completed);
    assert!(out.modified_document);
    assert!(out.postcondition_report.as_ref().is_some_and(|r| r.passed));
    // Verify Step 2 received `[PostconditionCheck FAILED]` for `replaced = 0`, and Step 3 received date mismatch feedback!
    assert!(provider.seen_requests[1].step_history[0].contains("PostconditionCheck FAILED"));
    assert!(provider.seen_requests[2].step_history[1].contains("2026-04-30"));

    // Verify REAL live Document Model: text updated across multi-run + NBSP, bold/italic/Times New Roman preserved, table preserved!
    let doc = service.document_ref(&doc_id).unwrap();
    let flow = doc.presentation().flow.as_deref().unwrap();
    let Block::Paragraph(p0) = &flow.body[0] else { panic!("expected paragraph 0") };
    assert_eq!(p0.text(), "Địa điểm, ngày 30 tháng 4 năm 2026");
    let replaced_run = p0
        .runs
        .iter()
        .find(|r| matches!(&r.kind, FlowRunKind::Text(t) if t.contains("30 tháng 4 năm 2026")))
        .expect("replaced text run must exist");
    assert_eq!(replaced_run.format.bold, Some(true), "bold must be preserved after partial edit");
    assert_eq!(replaced_run.format.italic, Some(true), "italic must be preserved after partial edit");
    assert_eq!(
        replaced_run.format.font.as_deref(),
        Some("Times New Roman"),
        "font family must be preserved after partial edit"
    );
    let table_count = flow.body.iter().filter(|b| matches!(b, Block::Table(_))).count();
    assert_eq!(table_count, 1, "existing table must remain untouched");

    // Verify single-step Undo restores original multi-run NBSP date cleanly!
    service.call("app_undo_document", &json!({ "document_id": doc_id })).unwrap();
    let flow_after_undo = service.document_ref(&doc_id).unwrap().presentation().flow.as_deref().unwrap();
    let Block::Paragraph(p0_undo) = &flow_after_undo.body[0] else { panic!() };
    assert!(p0_undo.text().contains("01 tháng 01 năm 2024"), "Undo must restore original date");
}

// ============================================================================
// 3. Excel E2E: Unfenced Inline JSON, Gender Classification, Formulas, Dedup, 100k Rows
// ============================================================================

#[test]
fn excel_unfenced_inline_json_executes_read_then_batch_gender_classification_and_undo() {
    let (mut service, doc_id, mut ctx) = attach_blank(Kind::Workbook);
    // Rename Sheet1 to "Danh sách tài khoản" just like the real user scenario in upgrade2.md §1!
    service
        .call("xlsx_add_sheet", &json!({ "document_id": doc_id, "name": "Danh sách tài khoản" }))
        .unwrap();
    service
        .call(
            "xlsx_set_cells",
            &json!({
                "document_id": doc_id,
                "sheet": "Danh sách tài khoản",
                "range": "A1:E7",
                "values": [
                    ["STT", "Họ và tên", "Phòng ban", "Lương", "Giới tính"],
                    ["---", "NHÓM KẾ TOÁN", "", "", ""],
                    [1, "Nguyễn Văn Hùng", "Kế toán", 15000000, ""],
                    [2, "Trần Thị Lan Anh", "Kế toán", 16000000, ""],
                    [3, "Lê Minh Tuấn", "Nhân sự", 14500000, ""],
                    [4, "Phạm Thị Thu Hương", "Nhân sự", 15500000, ""],
                    ["Tổng cộng", "", "", "=SUM(D3:D6)", ""]
                ]
            }),
        )
        .unwrap();
    ctx.active_sheet = Some("Danh sách tài khoản".into());
    ctx.selected_range = Some("A1:E7".into());
    ctx.cursor_position = Some("E3".into());
    ctx.document_summary = DocumentContext::summarize_live_document(&service, &doc_id);

    // Step 1 emits UN-FENCED inline prose + raw JSON tool call (the EXACT bug from upgrade2.md §1)!
    // Step 2 uses `xlsx_set_cells` with `edits` array (testing schema normalization -> `xlsx_batch_set_cells` + auto sheet fill!)
    // skipping group-header row 2 and subtotal row 7!
    let mut provider = MockProvider::from_ok(vec![
        ProviderTurnOutput {
            text: "Tôi sẽ đọc bảng dữ liệu trước:\n{\"tool\":\"xlsx_get_cells\",\"args\":{\"sheet\":\"Danh sách tài khoản\",\"range\":\"A1:E7\",\"kind\":\"text\"}}".into(),
            native_tool_calls: vec![],
        },
        ProviderTurnOutput {
            text: "```json\n{\"tool\":\"xlsx_set_cells\",\"args\":{\"edits\":[{\"cell\":\"E3\",\"value\":\"Nam\"},{\"cell\":\"E4\",\"value\":\"Nữ\"},{\"cell\":\"E5\",\"value\":\"Nam\"},{\"cell\":\"E6\",\"value\":\"Nữ\"}]}}\n```".into(),
            native_tool_calls: vec![],
        },
        ProviderTurnOutput {
            text: "Đã phân loại giới tính suy luận theo họ tên vào cột E (E3:E6), bỏ qua dòng nhóm và dòng Tổng cộng.".into(),
            native_tool_calls: vec![],
        },
    ]);

    let reg = DynamicToolRegistry::new();
    let controller = AgentController::new(&reg, AgentConfig::default());
    let cancel = AtomicBool::new(false);
    let out = controller
        .run_turn(
            &mut service,
            &ctx,
            "Điền cột giới tính theo họ tên giúp tôi",
            &mut provider,
            &cancel,
            |_| {},
        )
        .unwrap();

    assert_eq!(out.lifecycle_state, AgentLifecycleState::Completed);
    assert!(out.modified_document);
    assert_eq!(out.actions.len(), 2);
    assert_eq!(out.actions[0].tool, "xlsx_get_cells");
    assert_eq!(out.actions[1].tool, "xlsx_batch_set_cells");
    // Verify Tool Result Protocol metadata
    let proto = out.actions[1].to_structured_protocol_json();
    assert!(proto["execution_id"].as_str().unwrap().starts_with("exec-"));
    assert_eq!(proto["tool_id"], "xlsx_batch_set_cells");
    assert_eq!(proto["target_worksheet"], "Danh sách tài khoản");
    assert_eq!(proto["affected_cells"], 4);
    assert_eq!(proto["undo_available"], true);
    // Final text NEVER leaks raw JSON!
    assert!(!out.final_text.contains("xlsx_get_cells"));
    assert!(!out.final_text.contains("{\"tool\""));

    // Verify ACTUAL live Excel workbook cells & recalculated formula!
    assert_eq!(read_cell_text(&service, &doc_id, "Danh sách tài khoản", 2, 4), "Nam");
    assert_eq!(read_cell_text(&service, &doc_id, "Danh sách tài khoản", 3, 4), "Nữ");
    assert_eq!(read_cell_text(&service, &doc_id, "Danh sách tài khoản", 4, 4), "Nam");
    assert_eq!(read_cell_text(&service, &doc_id, "Danh sách tài khoản", 5, 4), "Nữ");
    // Group header row 2 & subtotal row 7 untouched!
    assert_eq!(read_cell_text(&service, &doc_id, "Danh sách tài khoản", 1, 4), "");
    assert_eq!(read_cell_text(&service, &doc_id, "Danh sách tài khoản", 6, 4), "");
    assert_eq!(read_cell_number(&service, &doc_id, "Danh sách tài khoản", 6, 3), Some(61_000_000.0));

    // Single-step Undo restores E3:E6 to empty!
    service.call("app_undo_document", &json!({ "document_id": doc_id })).unwrap();
    assert_eq!(read_cell_text(&service, &doc_id, "Danh sách tài khoản", 2, 4), "");
    assert_eq!(read_cell_text(&service, &doc_id, "Danh sách tài khoản", 3, 4), "");
}

#[test]
fn excel_full_pipeline_formulas_clear_format_dedup_normalize_sort_and_large_batch() {
    let (mut service, doc_id, ctx) = attach_blank(Kind::Workbook);
    service
        .call(
            "xlsx_set_cells",
            &json!({
                "document_id": doc_id,
                "sheet": "Sheet1",
                "range": "A1:C6",
                "values": [
                    ["Tên", "Số lượng", "Đơn giá"],
                    ["  bút bi  ", 10, 5000],
                    ["  bút bi  ", 10, 5000],
                    ["  vở học sinh ", 5, 12000],
                    ["  thước kẻ ", 2, 8000],
                    ["  cục tẩy ", 4, 3000]
                ]
            }),
        )
        .unwrap();

    let mut provider = MockProvider::from_ok(vec![
        // Multi-step batch: remove duplicates -> normalize trim -> fill formula column -> format header!
        ProviderTurnOutput {
            text: "```gearoffice-tool-call\n[\
                {\"tool\":\"xlsx_remove_duplicates\",\"args\":{\"range\":\"A1:C6\",\"has_header\":true}},\
                {\"tool\":\"xlsx_normalize_range\",\"args\":{\"range\":\"A2:A5\",\"has_header\":false,\"operations\":[\"trim\",\"collapse_spaces\"]}},\
                {\"tool\":\"xlsx_fill_formula_column\",\"args\":{\"column\":\"D\",\"start_row\":2,\"end_row\":5,\"formula_template\":\"=B{row}*C{row}\"}},\
                {\"tool\":\"xlsx_set_format\",\"args\":{\"range\":\"A1:D1\",\"bold\":true}}\
            ]\n```".into(),
            native_tool_calls: vec![],
        },
        ProviderTurnOutput {
            text: "Đã xóa dòng trùng, chuẩn hóa tên hàng, tính thành tiền ở cột D và in đậm tiêu đề.".into(),
            native_tool_calls: vec![],
        },
    ]);

    let reg = DynamicToolRegistry::new();
    let controller = AgentController::new(&reg, AgentConfig::default());
    let cancel = AtomicBool::new(false);
    let out = controller
        .run_turn(&mut service, &ctx, "Xóa trùng, chuẩn hóa tên, tính thành tiền và in đậm tiêu đề", &mut provider, &cancel, |_| {})
        .unwrap();

    assert_eq!(out.lifecycle_state, AgentLifecycleState::Completed);
    assert!(out.modified_document);
    assert_eq!(read_cell_text(&service, &doc_id, "Sheet1", 1, 0), "bút bi");
    assert_eq!(read_cell_number(&service, &doc_id, "Sheet1", 1, 3), Some(50_000.0));
    assert_eq!(read_cell_number(&service, &doc_id, "Sheet1", 2, 3), Some(60_000.0));
    assert_eq!(read_cell_text(&service, &doc_id, "Sheet1", 5, 0), "", "duplicate row must be removed");

    // Clear a cell via AgentController (also verifies schema normalization `what: "values"` -> `"contents"`!) and verify empty in live model.
    let clear_rec = controller.execute_single_tool(
        &mut service,
        &ctx,
        &ToolCallRequest {
            call_id: None,
            tool: "xlsx_clear_cells".into(),
            args: json!({ "sheet": "Sheet1", "range": "D5", "what": "values" }),
        },
        None,
        2,
    );
    assert_eq!(clear_rec.status, ExecutionStatus::Succeeded);
    assert_eq!(read_cell_text(&service, &doc_id, "Sheet1", 4, 3), "");

    // Large-row coordinate batch test (editing row 100,000 directly without OOM or cloning!).
    let big_res = service
        .call(
            "xlsx_batch_set_cells",
            &json!({
                "document_id": doc_id,
                "sheet": "Sheet1",
                "edits": [
                    { "cell": "A100000", "value": "Dòng cuối 100k" },
                    { "cell": "B100000", "value": 999 }
                ]
            }),
        )
        .unwrap();
    assert_eq!(big_res["modified_cells"], 2);
    assert_eq!(read_cell_text(&service, &doc_id, "Sheet1", 99_999, 0), "Dòng cuối 100k");
    assert_eq!(read_cell_number(&service, &doc_id, "Sheet1", 99_999, 1), Some(999.0));
}

// ============================================================================
// 4. Presentation Direct Edit + Verification + Undo
// ============================================================================

#[test]
fn presentation_direct_edit_verifies_live_slides_and_supports_undo() {
    let (mut service, doc_id, ctx) = attach_blank(Kind::Presentation);
    let initial_slides = service.document_ref(&doc_id).unwrap().presentation().slides.len();

    let mut provider = MockProvider::from_ok(vec![
        ProviderTurnOutput {
            text: "```gearoffice-tool-call\n[{\"tool\":\"pptx_add_slide\",\"args\":{}},{\"tool\":\"pptx_set_notes\",\"args\":{\"slide\":1,\"text\":\"Ghi chú thuyết trình quý 4\"}}]\n```".into(),
            native_tool_calls: vec![],
        },
        ProviderTurnOutput {
            text: "Đã thêm slide mới và cập nhật ghi chú cho Slide 1.".into(),
            native_tool_calls: vec![],
        },
    ]);

    let reg = DynamicToolRegistry::new();
    let controller = AgentController::new(&reg, AgentConfig::default());
    let cancel = AtomicBool::new(false);
    let out = controller
        .run_turn(&mut service, &ctx, "Thêm một slide mới và ghi chú cho slide 1", &mut provider, &cancel, |_| {})
        .unwrap();

    assert_eq!(out.lifecycle_state, AgentLifecycleState::Completed);
    assert!(out.modified_document);
    assert_eq!(service.document_ref(&doc_id).unwrap().presentation().slides.len(), initial_slides + 1);

    // Undo restores exact slide count.
    service.call("app_undo_document", &json!({ "document_id": doc_id })).unwrap();
    assert_eq!(service.document_ref(&doc_id).unwrap().presentation().slides.len(), initial_slides);
}

// ============================================================================
// 5. Completion Guard, Duplicate-Read Protection, Unsupported Tool & Rollback
// ============================================================================

#[test]
fn completion_guard_blocks_fake_completed_and_handles_stall_unsupported_and_api_rollback() {
    let reg = DynamicToolRegistry::new();
    let cancel = AtomicBool::new(false);

    // Case A: Text-only promise without calling any edit tool -> MUST NOT mark Completed!
    {
        let (mut service, _doc_id, ctx) = attach_blank(Kind::Workbook);
        let mut provider = MockProvider::from_ok(vec![
            ProviderTurnOutput { text: "Tôi sẽ cập nhật ô A1 thành 100 ngay nhé.".into(), native_tool_calls: vec![] },
            ProviderTurnOutput { text: "Vẫn chỉ mô tả kế hoạch mà không gọi công cụ.".into(), native_tool_calls: vec![] },
            ProviderTurnOutput { text: "Xin lỗi, tôi chưa gọi công cụ.".into(), native_tool_calls: vec![] },
        ]);
        let controller = AgentController::new(&reg, AgentConfig::default());
        let out = controller
            .run_turn(&mut service, &ctx, "Điền số 100 vào ô A1", &mut provider, &cancel, |_| {})
            .unwrap();
        assert_eq!(out.lifecycle_state, AgentLifecycleState::Incomplete);
        assert!(!out.modified_document);
    }

    // Case B: Read-only stall -> Auto-nudge inside same turn -> AI executes mutation -> Completed!
    {
        let (mut service, doc_id, ctx) = attach_blank(Kind::Workbook);
        let mut provider = MockProvider::from_ok(vec![
            ProviderTurnOutput {
                text: "{\"tool\":\"xlsx_get_cells\",\"args\":{\"sheet\":\"Sheet1\",\"range\":\"A1:B2\"}}".into(),
                native_tool_calls: vec![],
            },
            ProviderTurnOutput {
                text: "Tôi đã đọc xong A1:B2.".into(),
                native_tool_calls: vec![],
            },
            // Auto-nudged inside the SAME turn!
            ProviderTurnOutput {
                text: "```gearoffice-tool-call\n{\"tool\":\"xlsx_set_cells\",\"args\":{\"sheet\":\"Sheet1\",\"range\":\"A1\",\"values\":[[\"Đã điền\"]]}}\n```".into(),
                native_tool_calls: vec![],
            },
            ProviderTurnOutput {
                text: "Đã điền xong ô A1.".into(),
                native_tool_calls: vec![],
            },
        ]);
        let controller = AgentController::new(&reg, AgentConfig::default());
        let out = controller
            .run_turn(&mut service, &ctx, "Điền chữ Đã điền vào A1", &mut provider, &cancel, |_| {})
            .unwrap();
        assert_eq!(out.lifecycle_state, AgentLifecycleState::Completed);
        assert_eq!(read_cell_text(&service, &doc_id, "Sheet1", 0, 0), "Đã điền");
    }

    // Case C: Unsupported tool JSON -> Failed honestly, zero raw JSON shown!
    {
        let (mut service, _doc_id, ctx) = attach_blank(Kind::Workbook);
        let mut provider = MockProvider::from_ok(vec![ProviderTurnOutput {
            text: "{\"tool\":\"quantum_ai_pivot_solver\",\"args\":{\"sheet\":\"Sheet1\"}}".into(),
            native_tool_calls: vec![],
        }]);
        let controller = AgentController::new(&reg, AgentConfig::default());
        let out = controller
            .run_turn(&mut service, &ctx, "Chạy quantum pivot", &mut provider, &cancel, |_| {})
            .unwrap();
        assert_eq!(out.lifecycle_state, AgentLifecycleState::Failed);
        assert!(out.final_text.contains("quantum_ai_pivot_solver"));
        assert!(!out.final_text.contains("{\"tool\""));
    }

    // Case D: Duplicate-read loop protection prevents infinite loop!
    {
        let (mut service, _doc_id, ctx) = attach_blank(Kind::Workbook);
        let repeat = ProviderTurnOutput {
            text: "{\"tool\":\"xlsx_get_cells\",\"args\":{\"sheet\":\"Sheet1\",\"range\":\"A1:B2\"}}".into(),
            native_tool_calls: vec![],
        };
        let mut provider = MockProvider::from_ok(vec![repeat.clone(), repeat.clone(), repeat.clone(), repeat]);
        let controller = AgentController::new(&reg, AgentConfig::default());
        let out = controller
            .run_turn(&mut service, &ctx, "Cập nhật dữ liệu Sheet1", &mut provider, &cancel, |_| {})
            .unwrap();
        assert_eq!(out.lifecycle_state, AgentLifecycleState::Incomplete);
        assert_eq!(out.actions.len(), 1, "identical read at same revision must only execute once");
    }

    // Case E: API error mid-turn rolls back partial mutation atomically!
    {
        let (mut service, doc_id, ctx) = attach_blank(Kind::Workbook);
        let mut provider = MockProvider::from_results(vec![
            Ok(ProviderTurnOutput {
                text: "```gearoffice-tool-call\n{\"tool\":\"xlsx_set_cells\",\"args\":{\"sheet\":\"Sheet1\",\"range\":\"A1\",\"values\":[[\"Tạm\"]]}}\n```".into(),
                native_tool_calls: vec![],
            }),
            Err("HTTP 502 Upstream DeepSeek error".into()),
        ]);
        let controller = AgentController::new(&reg, AgentConfig::default());
        let err = controller
            .run_turn(&mut service, &ctx, "Điền Tạm vào A1", &mut provider, &cancel, |_| {})
            .unwrap_err();
        assert!(err.contains("502"));
        assert_eq!(read_cell_text(&service, &doc_id, "Sheet1", 0, 0), "", "failed API turn must roll back partial edits");
    }
}

// ============================================================================
// 6. Provider Anomaly Sanitizer, Multi-Turn Memory & Cross-Document Isolation
// ============================================================================

#[test]
fn provider_anomaly_sanitizer_and_document_scoped_multiturn_conversation() {
    // 1. Strip leaked Google chip URLs, grounding redirects, and `<think>` blocks with diagnostic warning.
    let raw = "<think>internal chain of thought</think>Đã cập nhật xong [nguồn](http://googleusercontent.com/immersive_entry_chip/0) và https://vertexaisearch.cloud.google.com/grounding-api-redirect/abc123 cảm ơn.";
    let (clean, warnings) = sanitize_provider_response(raw);
    assert!(!clean.contains("internal chain of thought"));
    assert!(!clean.contains("immersive_entry_chip"));
    assert!(!clean.contains("vertexaisearch.cloud.google.com"));
    assert!(clean.contains("Đã cập nhật xong"));
    assert!(warnings.len() >= 2);

    // 2. Non-tool explanatory JSON in prose stays untouched by tool parser/stripper!
    let reg = DynamicToolRegistry::new();
    let policy = PermissionPolicy::default();
    let prose = "Cấu trúc mẫu: {\"ho_ten\": \"Trần Bình\", \"tuoi\": 30}";
    assert!(parse_tool_calls_for_registry(prose, &reg, Kind::Workbook, false, &policy).is_empty());
    assert_eq!(strip_agent_blocks_for_registry(prose, &reg, Kind::Workbook, false, &policy), prose);

    // 3. Multi-turn ConversationMemory remembers Turn 1 user data & actions for Turn 2 follow-up,
    //    sanitizes any anomalous URLs, AND strictly isolates context when switching documents!
    let mut mem = ConversationMemory::new("doc-1");
    mem.record_turn_raw(
        "doc-1",
        "Họ tên người làm đơn là Lê Hoàng Nam, chức vụ Chuyên viên.",
        AiIntelligenceMode::DocumentEditing,
        vec![],
        vec![],
        vec![],
        false,
        "Đã ghi nhận thông tin http://googleusercontent.com/immersive_entry_chip/7.",
    );
    mem.record_turn_raw(
        "doc-1",
        "Điền thông tin đó vào đơn",
        AiIntelligenceMode::DocumentEditing,
        vec!["docx_replace_text".into()],
        vec!["Đã thay thế 2 vị trí trong tài liệu Word".into()],
        vec!["P3".into()],
        true,
        "Đã điền họ tên Lê Hoàng Nam và chức vụ Chuyên viên.",
    );
    let msgs = mem.to_chat_messages("doc-1", 8);
    assert_eq!(msgs.len(), 4);
    assert_eq!(msgs[0].role, "user");
    assert!(msgs[0].content.contains("Lê Hoàng Nam"));
    assert!(!msgs[1].content.contains("immersive_entry_chip"), "memory must never store anomalous URLs");
    assert!(msgs[3].content.contains("Đã thay thế 2 vị trí"));

    // Switching to Doc 2 MUST completely isolate history!
    assert!(mem.to_chat_messages("doc-2", 8).is_empty());
    mem.bind_document("doc-2");
    assert!(mem.turns.is_empty());
}

// ============================================================================
// 7. Legal Intelligence Scoping (No Mechanical Trigger on Ordinary Edits)
// ============================================================================

#[test]
fn legal_intelligence_does_not_bloat_ordinary_edits_but_activates_for_real_legal_queries() {
    let reg = DynamicToolRegistry::new();
    let policy = PermissionPolicy::default();
    let (_service, _doc_id, ctx) = attach_blank(Kind::Document);

    // Ordinary date/text edit -> NOT legal intent -> prompt stays lean without `legal_*` clutter!
    assert!(!is_legal_intent("Đổi ngày trong đơn thành hôm nay"));
    let ordinary_mode = detect_intelligence_mode(Kind::Document, "Đổi ngày trong đơn thành hôm nay");
    assert_eq!(ordinary_mode, AiIntelligenceMode::DocumentEditing);
    let ordinary_prompt = build_agent_context_prompt_with_memory(&ctx, &reg, &policy, ordinary_mode, None);
    assert!(!ordinary_prompt.contains("`legal_search`"), "ordinary edit prompt must not be bloated with legal tools");
    assert!(ordinary_prompt.contains("Ngày hiện tại (OS):"));

    // Explicit legal query -> activates LegalResearch & includes `legal_*` tools!
    assert!(is_legal_intent("Tra cứu Nghị định 30/2020/NĐ-CP còn hiệu lực không"));
    let legal_mode = detect_intelligence_mode(Kind::Document, "Tra cứu Nghị định 30/2020/NĐ-CP còn hiệu lực không");
    assert_eq!(legal_mode, AiIntelligenceMode::LegalResearch);
    let legal_prompt = build_agent_context_prompt_with_memory(&ctx, &reg, &policy, legal_mode, None);
    assert!(legal_prompt.contains("`legal_search`"));
    assert!(legal_prompt.contains("`legal_verify_citation`"));

    // Verify Action Protocol instruction carries real OS clock & active doc metadata cleanly.
    let proto = build_action_protocol_instruction(&ctx, &reg, &policy);
    assert!(proto.contains("Ngày hiện tại (OS):"));
    assert!(proto.contains("gearoffice-tool-call"));

    // Real legal tool execution check (110/2004/NĐ-CP replaced by 30/2020/NĐ-CP).
    let (mut service, _doc_id2, ctx2) = attach_blank(Kind::Document);
    let controller = AgentController::new(&reg, AgentConfig::default());
    let rec = controller.execute_single_tool(
        &mut service,
        &ctx2,
        &ToolCallRequest {
            call_id: None,
            tool: "legal_verify_citation".into(),
            args: json!({ "citation": "110/2004/NĐ-CP" }),
        },
        None,
        1,
    );
    assert_eq!(rec.status, ExecutionStatus::Succeeded);
    assert_eq!(rec.result["citation"]["tinh_trang_hieu_luc"], "het_hieu_luc");
    assert!(rec.result["replacement_notice"].as_str().unwrap_or("").contains("30/2020/NĐ-CP"));
}
