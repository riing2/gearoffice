//! Standalone integration & micro-benchmark suite for `gear-ai-writer`.
//! Proves Writer AI builds, tests, executes, verifies, and benchmarks completely
//! independently of `gear-ai-spreadsheet` and `ibis-*`.

use std::sync::Mutex;
use std::time::Instant;

use gear_ai_transport::{
    RuntimeClockSnapshot, ToolAccess, ToolExecutionOutput, ToolSchemaSpec, TransportProvider,
    TransportToolCall, TransportTurnRequest, TransportTurnResponse,
};
use gear_ai_writer::{
    WriterContextSnapshot, WriterDocumentPort, WriterDocumentReviewReport, WriterExecutionPolicy,
    WriterIntelligenceEngine, WriterLifecycleState, WriterPromptPack, WriterRuntimeEnv,
    WriterToolRegistry,
};
use serde_json::{Value, json};

struct MockWriterPort {
    doc_id: String,
    rev: u32,
    paragraphs: Vec<String>,
}

impl MockWriterPort {
    fn new(doc_id: &str, paragraphs: Vec<&str>) -> Self {
        Self {
            doc_id: doc_id.to_string(),
            rev: 1,
            paragraphs: paragraphs.into_iter().map(String::from).collect(),
        }
    }
}

impl WriterDocumentPort for MockWriterPort {
    fn document_id(&self) -> &str {
        &self.doc_id
    }

    fn document_revision(&self) -> String {
        format!("rev-{}", self.rev)
    }

    fn capture_context(&self, _max_excerpt_chars: usize) -> WriterContextSnapshot {
        let excerpt = self
            .paragraphs
            .iter()
            .enumerate()
            .map(|(i, p)| format!("[P{i}] {p}"))
            .collect::<Vec<_>>()
            .join("\n");
        let words: usize = self.paragraphs.iter().map(|p| p.split_whitespace().count()).sum();
        WriterContextSnapshot {
            document_id: self.doc_id.clone(),
            document_title: "CongVan.docx".to_string(),
            revision: self.document_revision(),
            read_only: false,
            dirty: false,
            is_empty: self.paragraphs.is_empty(),
            word_count: words,
            paragraph_count: self.paragraphs.len(),
            table_count: 0,
            image_count: 0,
            heading_outline: vec!["CÔNG VĂN ĐỀ NGHỊ".to_string()],
            font_families: vec!["Times New Roman".to_string()],
            page_setup_summary: "A4 (210x297mm)".to_string(),
            has_header: false,
            has_footer: false,
            cursor_position: Some("P0".to_string()),
            selected_text: None,
            scoped_excerpt: excerpt,
            uploaded_doc_name: None,
            uploaded_doc_text: None,
            runtime_env: WriterRuntimeEnv {
                clock: RuntimeClockSnapshot::from_parts(2026, 12, 9, 10, 0, 0, 420, "UTC+07:00", "vi-VN"),
                document_title: "CongVan.docx".to_string(),
                cursor_position: Some("P0".to_string()),
                selected_excerpt: None,
                document_revision: self.document_revision(),
            },
        }
    }

    fn raw_tool_catalog(&self) -> Vec<ToolSchemaSpec> {
        vec![
            ToolSchemaSpec {
                name: "docx_replace_text".to_string(),
                description: "Replace text in Word document preserving formatting.".to_string(),
                access: ToolAccess::Edit,
                returns_content: false,
                undo_supported: true,
                schema: json!({
                    "type": "object",
                    "required": ["find", "replace"],
                    "properties": {
                        "find": { "type": "string" },
                        "replace": { "type": "string" }
                    }
                }),
            },
            // Intentionally inject Spreadsheet tools into raw catalog to verify WriterToolRegistry blocks them!
            ToolSchemaSpec {
                name: "xlsx_copy_range".to_string(),
                description: "Copy Excel column range.".to_string(),
                access: ToolAccess::Edit,
                returns_content: false,
                undo_supported: true,
                schema: json!({ "type": "object", "properties": {} }),
            },
            ToolSchemaSpec {
                name: "xlsx_statistical_analysis".to_string(),
                description: "Excel statistical analysis.".to_string(),
                access: ToolAccess::Read,
                returns_content: true,
                undo_supported: false,
                schema: json!({ "type": "object", "properties": {} }),
            },
        ]
    }

    fn execute_writer_tool(&mut self, tool_name: &str, args: Value) -> Result<ToolExecutionOutput, String> {
        if tool_name == "docx_replace_text" {
            let find = args["find"].as_str().unwrap_or("");
            let replace = args["replace"].as_str().unwrap_or("");
            let mut hits = 0usize;
            for p in &mut self.paragraphs {
                if p.contains(find) {
                    *p = p.replace(find, replace);
                    hits += 1;
                }
            }
            self.rev += 1;
            return Ok(ToolExecutionOutput {
                result: json!({ "replaced_paragraphs": hits }),
                revision_after: self.document_revision(),
                summary: format!("Đã thay thế `{find}` -> `{replace}` ({hits} đoạn)"),
                affected_location: Some("P0".to_string()),
            });
        }
        Err(format!("Unsupported tool `{tool_name}`"))
    }

    fn review_live_document(&self, _user_prompt: Option<&str>) -> WriterDocumentReviewReport {
        WriterDocumentReviewReport {
            paragraph_count: self.paragraphs.len(),
            table_count: 0,
            word_count: self.paragraphs.iter().map(|p| p.split_whitespace().count()).sum(),
            findings: Vec::new(),
        }
    }

    fn count_leaked_control_markers(&self) -> usize {
        self.paragraphs
            .iter()
            .filter(|p| p.contains("[SPLIT_SIGN]") || p.contains("<|DSML|"))
            .count()
    }
}

struct ScriptedProvider {
    turns: Mutex<Vec<TransportTurnResponse>>,
}

impl TransportProvider for ScriptedProvider {
    fn send_turn(&self, req: &TransportTurnRequest) -> Result<TransportTurnResponse, String> {
        assert_eq!(req.document_kind_tag, "docx");
        assert!(
            !req.native_tools
                .iter()
                .any(|t| t["function"]["name"].as_str().unwrap_or("").starts_with("xlsx_")),
            "Writer AI MUST NEVER expose xlsx_* tool schemas!"
        );
        let mut guard = self.turns.lock().unwrap();
        Ok(if guard.is_empty() {
            TransportTurnResponse::default()
        } else {
            guard.remove(0)
        })
    }
}

#[test]
fn writer_engine_strict_tool_isolation_and_verified_execution() {
    let engine = WriterIntelligenceEngine::new();
    let mut port = MockWriterPort::new("doc-w1", vec!["Hà Nội, ngày 01 tháng 01 năm 2025"]);
    let provider = ScriptedProvider {
        turns: Mutex::new(vec![
            TransportTurnResponse {
                text: String::new(),
                native_tool_calls: vec![
                    // Cross-domain tool call attempt MUST be blocked by WriterToolRegistry!
                    TransportToolCall {
                        call_id: Some("bad_1".to_string()),
                        tool: "xlsx_copy_range".to_string(),
                        args: json!({}),
                    },
                    TransportToolCall {
                        call_id: Some("ok_1".to_string()),
                        tool: "docx_replace_text".to_string(),
                        args: json!({
                            "find": "ngày 01 tháng 01 năm 2025",
                            "replace": "ngày 09 tháng 12 năm 2026"
                        }),
                    },
                ],
                ..Default::default()
            },
            TransportTurnResponse {
                text: "Đã cập nhật ngày công văn sang ngày 09 tháng 12 năm 2026.".to_string(),
                ..Default::default()
            },
        ]),
    };

    let outcome = engine.run_turn(
        &mut port,
        &provider,
        "Đổi ngày công văn sang hôm nay",
        &WriterExecutionPolicy::default(),
        None,
    );

    assert_eq!(outcome.lifecycle_state, WriterLifecycleState::Completed);
    assert!(outcome.modified_document);
    assert_eq!(port.paragraphs[0], "Hà Nội, ngày 09 tháng 12 năm 2026");
    assert!(
        outcome.warnings.iter().any(|w| w.contains("xlsx_copy_range")),
        "Cross-domain xlsx_copy_range must be explicitly blocked & logged"
    );
    assert!(outcome.active_packs.contains(&WriterPromptPack::AdministrativeWriting));
    assert!(!WriterToolRegistry::is_writer_domain_tool("xlsx_copy_range"));
    assert!(WriterToolRegistry::is_writer_domain_tool("docx_replace_text"));
}

#[test]
fn writer_memory_isolates_multiple_word_documents() {
    let engine = WriterIntelligenceEngine::new();
    {
        let mut mem = engine.memory().write().unwrap();
        mem.set_writing_preferences("doc-A", Some("Trang trọng hành chính".into()), None);
        mem.set_writing_preferences("doc-B", Some("Thân mật cá nhân".into()), None);
    }
    let mem = engine.memory().read().unwrap();
    let prompt_a = mem.format_for_prompt("doc-A");
    let prompt_b = mem.format_for_prompt("doc-B");
    assert!(prompt_a.contains("Trang trọng hành chính"));
    assert!(!prompt_a.contains("Thân mật cá nhân"));
    assert!(prompt_b.contains("Thân mật cá nhân"));
    assert!(!prompt_b.contains("Trang trọng hành chính"));
}

#[test]
fn writer_prepare_turn_micro_benchmark_under_5ms() {
    let engine = WriterIntelligenceEngine::new();
    let port = MockWriterPort::new("doc-bench", vec!["Cộng hòa xã hội chủ nghĩa Việt Nam"]);
    let ctx = port.capture_context(22_000);
    let catalog = port.raw_tool_catalog();
    let policy = WriterExecutionPolicy::default();

    let t0 = Instant::now();
    for _ in 0..100 {
        let prepared = engine.prepare_turn(&ctx, &catalog, "Sửa lỗi chính tả đoạn này", &policy);
        assert!(!prepared.system_prompt.contains("xlsx_copy_range"));
    }
    let avg_us = t0.elapsed().as_micros() / 100;
    assert!(avg_us < 5_000, "Writer prepare_turn avg {avg_us}us exceeded 5ms budget");
}
