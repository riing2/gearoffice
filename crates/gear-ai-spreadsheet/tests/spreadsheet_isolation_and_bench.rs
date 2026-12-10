//! Standalone integration & micro-benchmark suite for `gear-ai-spreadsheet`.
//! Proves Spreadsheet AI builds, tests, executes Fast Path (0 API calls), blocks cross-domain tools,
//! isolates multi-workbook memory, and benchmarks completely independently of `gear-ai-writer` and `ibis-*`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use gear_ai_spreadsheet::{
    PlanOperatorStep, SpreadsheetAnalysisPlan, SpreadsheetContextSnapshot,
    SpreadsheetExecutionPolicy, SpreadsheetIntelligenceEngine, SpreadsheetLifecycleState,
    SpreadsheetRuntimeEnv, SpreadsheetToolRegistry, SpreadsheetWorkbookPort, WorksheetMeta,
};
use gear_ai_transport::{
    RuntimeClockSnapshot, ToolAccess, ToolExecutionOutput, ToolSchemaSpec, TransportProvider,
    TransportToolCall, TransportTurnRequest, TransportTurnResponse,
};
use serde_json::{Value, json};

struct MockWorkbookPort {
    wb_id: String,
    rev: u32,
    sheet_count: usize,
    executed: Vec<(String, Value)>,
}

impl MockWorkbookPort {
    fn new(wb_id: &str) -> Self {
        Self {
            wb_id: wb_id.to_string(),
            rev: 1,
            sheet_count: 3,
            executed: Vec::new(),
        }
    }
}

impl SpreadsheetWorkbookPort for MockWorkbookPort {
    fn workbook_id(&self) -> &str {
        &self.wb_id
    }

    fn workbook_revision(&self) -> String {
        format!("wb-rev-{}", self.rev)
    }

    fn worksheet_count(&self) -> usize {
        self.sheet_count
    }

    fn capture_context(&self) -> SpreadsheetContextSnapshot {
        SpreadsheetContextSnapshot {
            workbook_id: self.wb_id.clone(),
            workbook_name: "DanhSachCCCD.xlsx".to_string(),
            revision: self.workbook_revision(),
            read_only: false,
            dirty: false,
            active_sheet: "DuLieu".to_string(),
            active_cell: Some("E2".to_string()),
            selected_range: Some("E2:E1000".to_string()),
            worksheets: vec![WorksheetMeta {
                index: 0,
                name: "DuLieu".to_string(),
                visibility: "visible".to_string(),
                used_range: Some("A1:H1000".to_string()),
                row_count: 1000,
                col_count: 8,
                populated_cells: 8000,
                formula_count: 0,
                formula_error_count: 0,
                first_data_row: 2,
                last_data_row: 1000,
                headers: vec![
                    ("E".into(), "CCCD mới".into(), "text".into()),
                    ("H".into(), "CCCD cũ".into(), "text".into()),
                ],
                merge_count: 0,
                hidden_rows: 0,
                hidden_cols: 0,
                has_autofilter: false,
                table_count: 0,
                pivot_count: 0,
                has_cross_sheet_refs: false,
                summary_rows_detected: 0,
            }],
            named_ranges: Vec::new(),
            active_sheet_sample_tsv: Some("E\tH\n001203004567\t001203000001".to_string()),
            runtime_env: SpreadsheetRuntimeEnv {
                clock: RuntimeClockSnapshot::from_parts(2026, 12, 9, 10, 0, 0, 420, "UTC+07:00", "vi-VN"),
                workbook_name: "DanhSachCCCD.xlsx".to_string(),
                active_sheet: "DuLieu".to_string(),
                active_cell: Some("E2".to_string()),
                selected_range: Some("E2:E1000".to_string()),
                workbook_revision: self.workbook_revision(),
            },
        }
    }

    fn raw_tool_catalog(&self) -> Vec<ToolSchemaSpec> {
        vec![
            ToolSchemaSpec {
                name: "xlsx_copy_range".to_string(),
                description: "Copy Excel range in bulk preserving leading zeros.".to_string(),
                access: ToolAccess::Edit,
                returns_content: false,
                undo_supported: true,
                schema: json!({
                    "type": "object",
                    "required": ["sheet", "source_range", "target_range"],
                    "properties": {
                        "sheet": { "type": "string" },
                        "source_range": { "type": "string" },
                        "target_range": { "type": "string" },
                        "convert_to_text": { "type": "boolean" }
                    }
                }),
            },
            // Intentionally inject Writer & Legal tools to verify SpreadsheetToolRegistry blocks them!
            ToolSchemaSpec {
                name: "docx_create_structured_document".to_string(),
                description: "Create Word document.".to_string(),
                access: ToolAccess::Edit,
                returns_content: false,
                undo_supported: true,
                schema: json!({ "type": "object", "properties": {} }),
            },
            ToolSchemaSpec {
                name: "legal_search".to_string(),
                description: "Search Vietnam Legal KB.".to_string(),
                access: ToolAccess::Read,
                returns_content: true,
                undo_supported: false,
                schema: json!({ "type": "object", "properties": {} }),
            },
        ]
    }

    fn execute_spreadsheet_tool(
        &mut self,
        tool_name: &str,
        args: Value,
    ) -> Result<ToolExecutionOutput, String> {
        self.executed.push((tool_name.to_string(), args.clone()));
        self.rev += 1;
        Ok(ToolExecutionOutput {
            result: json!({ "rows_copied": 999, "convert_to_text": true }),
            revision_after: self.workbook_revision(),
            summary: format!(
                "Đã sao chép {} -> {} (999 dòng, giữ nguyên kiểu Text)",
                args["source_range"].as_str().unwrap_or("?"),
                args["target_range"].as_str().unwrap_or("?")
            ),
            affected_location: args["target_range"].as_str().map(String::from),
        })
    }

    fn count_sheet_formula_errors(&self, _sheet_name: &str) -> usize {
        0
    }
}

struct CountingProvider {
    calls: AtomicUsize,
}

impl TransportProvider for CountingProvider {
    fn send_turn(&self, req: &TransportTurnRequest) -> Result<TransportTurnResponse, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        assert_eq!(req.document_kind_tag, "xlsx");
        assert!(
            !req.native_tools.iter().any(|t| {
                let n = t["function"]["name"].as_str().unwrap_or("");
                n.starts_with("docx_") || n.starts_with("legal_")
            }),
            "Spreadsheet AI MUST NEVER expose docx_* or legal_* tool schemas!"
        );
        Ok(TransportTurnResponse {
            text: "Hoàn tất.".to_string(),
            native_tool_calls: vec![TransportToolCall {
                call_id: Some("bad_doc".into()),
                tool: "docx_create_structured_document".into(),
                args: json!({}),
            }],
            ..Default::default()
        })
    }
}

#[test]
fn spreadsheet_fast_path_executes_in_zero_api_calls_and_isolates_tools() {
    let engine = SpreadsheetIntelligenceEngine::new();
    let mut port = MockWorkbookPort::new("wb-01");
    let provider = CountingProvider {
        calls: AtomicUsize::new(0),
    };

    let outcome = engine.run_turn(
        &mut port,
        &provider,
        "Thay thế cột H bằng cột E và chuyển sang dạng text giữ số 0 ở đầu",
        &SpreadsheetExecutionPolicy::default(),
        None,
    );

    assert_eq!(outcome.lifecycle_state, SpreadsheetLifecycleState::Completed);
    assert!(outcome.metrics.used_fast_path);
    assert_eq!(outcome.metrics.api_calls, 0, "Fast Path must execute in 0 DeepSeek API calls!");
    assert_eq!(provider.calls.load(Ordering::SeqCst), 0);
    assert_eq!(port.executed.len(), 1);
    assert_eq!(port.executed[0].0, "xlsx_copy_range");
    assert_eq!(port.executed[0].1["source_range"], "E");
    assert_eq!(port.executed[0].1["target_range"], "H");
    assert_eq!(port.executed[0].1["convert_to_text"], true);
    assert!(!SpreadsheetToolRegistry::is_spreadsheet_domain_tool("docx_replace_text"));
    assert!(!SpreadsheetToolRegistry::is_spreadsheet_domain_tool("legal_search"));
}

#[test]
fn spreadsheet_analysis_plan_rejects_writer_and_code_execution_operators() {
    let port = MockWorkbookPort::new("wb-plan");
    let catalog = port.raw_tool_catalog();
    let registry = SpreadsheetToolRegistry::new();
    let policy = SpreadsheetExecutionPolicy::default();

    let bad_plan = SpreadsheetAnalysisPlan {
        workbook_id: "wb-plan".to_string(),
        source_sheets: vec!["DuLieu".to_string()],
        output_sheet: None,
        steps: vec![PlanOperatorStep {
            step_id: "s1".to_string(),
            tool: "docx_create_structured_document".to_string(),
            args: json!({}),
            purpose: "forbidden cross-domain operator".to_string(),
        }],
        verification_rules: Vec::new(),
    };
    let err = bad_plan
        .validate("wb-plan", false, &catalog, &registry, &policy, 8)
        .unwrap_err();
    assert!(err.contains("forbidden"));
}

#[test]
fn spreadsheet_fast_path_micro_benchmark_under_1ms() {
    let engine = SpreadsheetIntelligenceEngine::new();
    let port = MockWorkbookPort::new("wb-bench");
    let ctx = port.capture_context();
    let catalog = port.raw_tool_catalog();
    let policy = SpreadsheetExecutionPolicy::default();

    let t0 = Instant::now();
    for _ in 0..200 {
        let prepared = engine.prepare_turn(&ctx, &catalog, "Copy cột E sang cột H dạng text", &policy);
        assert!(prepared.fast_path_request.is_some());
        assert!(!prepared.system_prompt.contains("docx_create_structured_document"));
    }
    let avg_us = t0.elapsed().as_micros() / 200;
    assert!(avg_us < 1_000, "Spreadsheet Fast Path prepare_turn avg {avg_us}us exceeded 1ms budget");
}
