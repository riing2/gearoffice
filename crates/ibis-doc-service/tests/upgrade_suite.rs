// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! Comprehensive Automated Verification Suite for `upgrade.md` (§26).
//!
//! Covers:
//! 1. Multi-format Tool-Call Parser (`gearoffice-tool-call`, `tool-call`, registry-verified `json`,
//!    bare JSON, multi-object streams, Gemini `functionCall`, OpenAI `function`), zero raw JSON
//!    leakage, non-tool JSON prose immunity, and `ActionId` duplicate-execution idempotency.
//! 2. Automatic Intelligence Mode routing & document-scoped `ConversationMemory` isolation.
//! 3. Vietnamese PII Redaction (CCCD, phone, email, STK/MST), state-secret (`MẬT`/`TỐI MẬT`/`TUYỆT MẬT`)
//!    outbound blocking, false-positive resistance (`mật độ`, `mật khẩu`), `LocalOnly` enforcement,
//!    and sanitized `AuditLog`.
//! 4. Vietnam Legal Knowledge Base & Local Hybrid BM25 RAG (diacritic-insensitive search, repealed
//!    decree `110/2004/NĐ-CP` -> `30/2020/NĐ-CP`, amended law `80/2015/QH13` -> `63/2020/QH14`,
//!    mandatory unverified notice `"Căn cứ pháp lý này chưa được xác minh đầy đủ."`, custom JSON import).
//! 5. Versioned Administrative Formatting Rule Engine on real `FlowDocument` (A4, margins, font,
//!    citations, missing slots, personal-petition vs state-agency classification, safe atomic
//!    `legal_autofix_formatting` preserving legal content + single-step Undo).
//! 6. All 24 Structured Templates + configurable `GovernmentWorkspaceProfile` (zero tier lock-in,
//!    zero fabricated document numbers/dates/signers).
//! 7. Large-Dataset 100,000-row Excel processing + complex sheet structure summary (merges, hidden rows, totals).

use std::sync::atomic::AtomicBool;

use ibis_doc_model::sheet::CellRange;
use ibis_doc_model::sheet_command::{CellEdit, CellInput, SheetCommand};
use ibis_doc_model::{CellValue, Command, Document};
use ibis_doc_service::agent::{
    AgentConfig, AgentController, AiIntelligenceMode, AiProvider, ConversationMemory,
    DocumentContext, DynamicToolRegistry, ExecutionStatus, PermissionPolicy, ProviderTurnOutput,
    ProviderTurnRequest, ToolCallRequest, detect_intelligence_mode, friendly_tool_name,
    parse_tool_calls_for_registry, strip_agent_blocks_for_registry,
};
use ibis_doc_service::legal::kb::{
    EffectiveStatus, LegalKnowledgeBase, UNVERIFIED_CITATION_NOTICE, extract_citations_from_text,
};
use ibis_doc_service::legal::rules::{DocumentCategory, classify_document};
use ibis_doc_service::privacy::{
    DocumentClassification, OutboundDecision, PrivacyMode, PrivacyPolicy, recent_audit_events,
    record_audit_event, scan_and_redact,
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
        file_name: format!("upgrade-test.{kind:?}"),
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
        runtime_env: ibis_doc_service::agent::RuntimeEnvironmentContext::default(),
    };
    (service, doc_id, ctx)
}

struct SequenceProvider {
    outputs: Vec<ProviderTurnOutput>,
    idx: usize,
}

impl AiProvider for SequenceProvider {
    fn complete_turn(&mut self, _req: &ProviderTurnRequest) -> Result<ProviderTurnOutput, String> {
        let out = self
            .outputs
            .get(self.idx)
            .cloned()
            .ok_or_else(|| "exhausted".to_string())?;
        self.idx += 1;
        Ok(out)
    }
}

#[test]
fn tool_call_parser_multiformat_registry_verification_and_idempotency() {
    let reg = DynamicToolRegistry::new();
    let policy = PermissionPolicy::default();

    // 1. Generic ```json fence with registered Excel tool MUST parse & execute, and strip cleanly.
    let llm_json_fence = "Đang kiểm tra dữ liệu:\n```json\n{\"tool\": \"xlsx_profile_sheet\", \"args\": {\"sheet\": \"Sheet1\"}}\n```";
    let calls = parse_tool_calls_for_registry(llm_json_fence, &reg, Kind::Workbook, false, &policy);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].tool, "xlsx_profile_sheet");
    let stripped = strip_agent_blocks_for_registry(llm_json_fence, &reg, Kind::Workbook, false, &policy);
    assert!(!stripped.contains("xlsx_profile_sheet"));
    assert!(!stripped.contains('{'));

    // 2. Multi-object concatenated JSON stream inside one block (previously failed with single serde_json::from_str).
    let multi_obj = "```json\n{\"tool\": \"xlsx_profile_sheet\", \"args\": {\"sheet\": \"Sheet1\"}}\n{\"tool\": \"xlsx_find_duplicates\", \"args\": {\"sheet\": \"Sheet1\"}}\n```";
    let calls = parse_tool_calls_for_registry(multi_obj, &reg, Kind::Workbook, false, &policy);
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].tool, "xlsx_profile_sheet");
    assert_eq!(calls[1].tool, "xlsx_find_duplicates");

    // 3. Gemini native `functionCall` and OpenAI `function` with stringified JSON arguments.
    let gemini_val = json!({ "functionCall": { "name": "legal_search", "args": { "query": "30/2020/NĐ-CP" } } });
    let g_calls = ToolCallRequest::from_provider_value(&gemini_val);
    assert_eq!(g_calls.len(), 1);
    assert_eq!(g_calls[0].tool, "legal_search");

    let openai_val = json!({
        "id": "call_abc123",
        "type": "function",
        "function": { "name": "legal_verify_citation", "arguments": "{\"citation\":\"110/2004/NĐ-CP\"}" }
    });
    let o_calls = ToolCallRequest::from_provider_value(&openai_val);
    assert_eq!(o_calls.len(), 1);
    assert_eq!(o_calls[0].call_id.as_deref(), Some("call_abc123"));
    assert_eq!(o_calls[0].args["citation"], "110/2004/NĐ-CP");

    // 4. Bare top-level JSON tool call (no fences) parses ONLY when registered.
    let bare = r#"{"tool": "legal_list_templates", "args": {}}"#;
    let b_calls = parse_tool_calls_for_registry(bare, &reg, Kind::Document, false, &policy);
    assert_eq!(b_calls.len(), 1);
    assert!(strip_agent_blocks_for_registry(bare, &reg, Kind::Document, false, &policy).is_empty());

    // 5. Random explanatory JSON in prose MUST NEVER be falsely parsed or stripped!
    let prose_example = "Ví dụ JSON hồ sơ nhân sự:\n```json\n{\"name\": \"Nguyễn Văn A\", \"role\": \"Kế toán\"}\n```";
    let false_calls = parse_tool_calls_for_registry(prose_example, &reg, Kind::Document, false, &policy);
    assert!(false_calls.is_empty(), "prose JSON example must NOT be executed as a tool call");
    let kept = strip_agent_blocks_for_registry(prose_example, &reg, Kind::Document, false, &policy);
    assert!(kept.contains("Nguyễn Văn A"));

    // 6. ActionId idempotency prevents duplicate mutation inside AgentController::run_turn.
    let (mut service, doc_id, ctx) = attach_blank(Kind::Workbook);
    let controller = AgentController::new(&reg, AgentConfig::default());
    let dup_call = ToolCallRequest {
        call_id: Some("dup-edit-001".into()),
        tool: "xlsx_set_cells".into(),
        args: json!({
            "sheet": "Sheet1",
            "range": "A1",
            "values": "Đơn giá"
        }),
    };
    let mut provider = SequenceProvider {
        outputs: vec![
            ProviderTurnOutput {
                text: String::new(),
                // Same ActionId emitted twice in the same step!
                native_tool_calls: vec![dup_call.clone(), dup_call],
            },
            ProviderTurnOutput {
                text: "Đã cập nhật ô A1 an toàn.".into(),
                native_tool_calls: Vec::new(),
            },
        ],
        idx: 0,
    };
    let cancel = AtomicBool::new(false);
    let outcome = controller
        .run_turn(&mut service, &ctx, "Ghi Đơn giá vào A1", &mut provider, &cancel, |_| {})
        .unwrap();
    assert_eq!(outcome.actions.len(), 1, "duplicate ActionId must be skipped");
    assert_eq!(outcome.actions[0].status, ExecutionStatus::Succeeded);
    assert!(!friendly_tool_name("xlsx_set_cells").contains("xlsx_"));
    assert!(service.document_ref(&doc_id).unwrap().can_undo());
}

#[test]
fn intelligence_mode_and_document_scoped_conversation_memory() {
    assert_eq!(
        detect_intelligence_mode(Kind::Document, "Rà soát thể thức theo Nghị định 30/2020/NĐ-CP"),
        AiIntelligenceMode::LegalReview
    );
    assert_eq!(
        detect_intelligence_mode(Kind::Document, "Tra cứu luật khiếu nại còn hiệu lực không"),
        AiIntelligenceMode::LegalResearch
    );
    assert_eq!(
        detect_intelligence_mode(Kind::Document, "Soạn công văn đề nghị phối hợp công tác"),
        AiIntelligenceMode::AdministrativeAssistant
    );
    assert_eq!(
        detect_intelligence_mode(Kind::Workbook, "Phân tích dữ liệu và tìm dòng trùng lặp"),
        AiIntelligenceMode::DataAnalysis
    );

    let mut mem = ConversationMemory::new("doc-A");
    let dummy_outcome = ibis_doc_service::agent::AgentTurnOutcome {
        final_text: "Đã xử lý vùng A1:C20.".into(),
        mode: AiIntelligenceMode::SpreadsheetIntelligence,
        lifecycle_state: ibis_doc_service::agent::AgentLifecycleState::Completed,
        actions: Vec::new(),
        postcondition_report: None,
        modified_document: true,
        rolled_back: false,
        cancelled: false,
        before_revision: "r1".into(),
        after_revision: "r2".into(),
        undo_available: true,
        warnings: Vec::new(),
        total_duration_ms: 15,
    };
    mem.record_turn("doc-A", "Chuẩn hóa cột số điện thoại", &dummy_outcome);
    assert!(mem.format_for_prompt("doc-A").contains("Chuẩn hóa cột số điện thoại"));
    // Switching to another document MUST isolate memory cleanly!
    assert!(mem.format_for_prompt("doc-B").is_empty());
    mem.bind_document("doc-B");
    assert!(mem.turns.is_empty());
}

#[test]
fn privacy_pii_redaction_state_secret_blocking_and_audit_log() {
    let sample = "Họ tên: Nguyễn Minh Anh\nSố CCCD: 001095012345\nĐiện thoại: 0912345678 hoặc +84987654321\nEmail: minhanh@ubnd.gov.vn\nSTK: 19034567890123\nMật độ dân số khu vực ổn định.";
    let (redacted, report) = scan_and_redact(sample, true);
    assert!(!redacted.contains("001095012345"), "CCCD must be redacted");
    assert!(!redacted.contains("0912345678"), "VN phone must be redacted");
    assert!(!redacted.contains("+84987654321"), "+84 phone must be redacted");
    assert!(!redacted.contains("minhanh@ubnd.gov.vn"), "email must be redacted");
    assert!(!redacted.contains("19034567890123"), "bank account must be redacted");
    assert!(redacted.contains("[CCCD_ĐÃ_ẨN]"));
    assert!(redacted.contains("[SĐT_ĐÃ_ẨN]"));
    assert!(redacted.contains("[EMAIL_ĐÃ_ẨN]"));
    assert!(redacted.contains("[TK_MST_ĐÃ_ẨN]"));
    // "Mật độ dân số" must NOT trigger a false-positive state secret block!
    assert!(!report.has_secret_marking);
    assert!(report.total_redacted >= 5);

    // State secret markings MUST block external API transmission automatically!
    let secret_doc = "TỐI MẬT\nBáo cáo nội bộ khu vực A.";
    let (_, secret_report) = scan_and_redact(secret_doc, false);
    assert!(secret_report.has_secret_marking);
    assert_eq!(secret_report.classification_hint, DocumentClassification::Restricted);

    let std_policy = PrivacyPolicy::default();
    assert!(matches!(
        std_policy.evaluate_outbound(DocumentClassification::Public, &secret_report),
        OutboundDecision::BlockedLocalOnly(_)
    ));

    // PrivacyMode::LocalOnly MUST strictly block external transmission with ZERO silent fallback!
    let local_policy = PrivacyPolicy {
        mode: PrivacyMode::LocalOnly,
        allow_external_api: true,
        block_secret_marked_docs_external: true,
    };
    assert!(matches!(
        local_policy.evaluate_outbound(DocumentClassification::Public, &report),
        OutboundDecision::BlockedLocalOnly(_)
    ));

    // Audit log records sanitized metadata only.
    record_audit_event("doc-sec-1", "legal_review_document", PrivacyMode::LocalOnly, false, 5, "ok");
    let recent = recent_audit_events(5);
    assert!(recent.iter().any(|e| e.document_id == "doc-sec-1" && !e.outbound_allowed && e.redacted_count == 5));
}

#[test]
fn vietnam_legal_rag_hybrid_search_effective_status_and_zero_hallucination() {
    let mut kb = LegalKnowledgeBase::with_builtin_vietnam_corpus();
    assert!(kb.len() >= 10);

    // 1. Diacritic-insensitive hybrid BM25 search finds Nghị định 30/2020/NĐ-CP cleanly.
    let hits = kb.search("the thuc van ban hanh chinh kho giay A4", None, true, 5);
    assert!(!hits.is_empty());
    assert_eq!(hits[0].document.so_ky_hieu, "30/2020/NĐ-CP");
    assert_eq!(hits[0].document.tinh_trang_hieu_luc, EffectiveStatus::ConHieuLuc);
    assert!(hits[0].matched_article.is_some());

    // 2. Repealed decree detection (110/2004/NĐ-CP -> Hết hiệu lực, replaced by 30/2020/NĐ-CP).
    let expired = kb.verify_citation("110/2004/NĐ-CP");
    assert!(expired.verified);
    assert_eq!(expired.status, EffectiveStatus::HetHieuLuc);
    assert!(expired.replacement_notice.as_deref().unwrap_or("").contains("30/2020/NĐ-CP"));

    // 3. Amended statute tracking (80/2015/QH13 -> Sửa đổi bổ sung bởi 63/2020/QH14).
    let amended = kb.verify_citation("80/2015/QH13");
    assert!(amended.verified);
    assert_eq!(amended.status, EffectiveStatus::SuaDoiBoSung);
    assert!(amended.amendment_notice.as_deref().unwrap_or("").contains("63/2020/QH14"));

    // 4. Zero hallucination: unknown decree returns exact mandatory UNVERIFIED_CITATION_NOTICE!
    let unknown = kb.verify_citation("888/2099/NĐ-CP");
    assert!(!unknown.verified);
    assert_eq!(unknown.status, EffectiveStatus::ChuaXacMinh);
    assert!(unknown.message.contains(UNVERIFIED_CITATION_NOTICE));

    // 5. Citation extractor extracts multiple symbols cleanly.
    let extracted = extract_citations_from_text("Căn cứ Nghị định 110/2004/NĐ-CP, Nghị định 30/2020/NĐ-CP và Luật 45/2019/QH14.");
    assert_eq!(extracted.len(), 3);

    // 6. Custom local agency legal KB import works dynamically without code changes.
    let custom = json!({
        "so_ky_hieu": "15/2025/QĐ-UBND",
        "loai_van_ban": "Quyết định",
        "ten_van_ban": "Quyết định ban hành Quy chế quản lý hồ sơ điện tử địa phương",
        "co_quan_ban_hanh": "UBND Tỉnh",
        "ngay_hieu_luc": "01/06/2025",
        "tinh_trang_hieu_luc": "con_hieu_luc",
        "linh_vuc": ["Chuyển đổi số", "Hành chính"]
    });
    assert_eq!(kb.import_from_json(&custom).unwrap(), 1);
    let custom_ver = kb.verify_citation("15/2025/QĐ-UBND");
    assert!(custom_ver.verified);
    assert_eq!(custom_ver.status, EffectiveStatus::ConHieuLuc);
}

#[test]
fn administrative_formatting_rules_classification_and_safe_autofix_with_undo() {
    // Run on an 8 MB stack thread (matches Windows GearOffice.exe `/STACK:8388608`).
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(|| {
            // 1. Personal petition must NOT be forced into state-agency rules!
            let personal = "CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM\nĐộc lập - Tự do - Hạnh phúc\nĐƠN XIN NGHỈ PHÉP\nKính gửi: Giám đốc công ty\nNGƯỜI LÀM ĐƠN";
            assert_eq!(classify_document(personal), DocumentCategory::DonTuCaNhan);

            // 2. Create real Word DOCX with deliberate formatting violations + repealed/unknown citations.
            let (mut service, doc_id, _ctx) = attach_blank(Kind::Document);
            // Set wrong paper (Letter) & narrow margins (10pt) & wrong font (Calibri)
            service
                .call(
                    "docx_set_page_setup",
                    &json!({
                        "document_id": doc_id,
                        "paper": "letter",
                        "margins": { "top": 28.0, "bottom": 28.0, "left": 28.0, "right": 28.0 }
                    }),
                )
                .unwrap();

            let sample_lines = [
                "ỦY BAN NHÂN DÂN TỈNH ABC",
                "CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM",
                "Độc lập - Tự do - Hạnh phúc",
                "Số: [Cần bổ sung: Số văn bản]/QĐ-UBND",
                "QUYẾT ĐỊNH",
                "Căn cứ Nghị định 110/2004/NĐ-CP ngày 08/04/2004 về công tác văn thư;",
                "Căn cứ Nghị định 30/2020/NĐ-CP và văn bản 777/2099/TT-BTC;",
                "Điều 1. Ban hành quy định phối hợp xử lý hồ sơ.",
                "Nơi nhận: Như trên; Lưu: VT.",
            ];
            for (idx, line) in sample_lines.iter().enumerate() {
                if idx == 0 {
                    service
                        .call("docx_insert_text", &json!({ "document_id": doc_id, "at": { "paragraph": 0, "offset": 0 }, "text": line }))
                        .unwrap();
                } else {
                    service
                        .call("docx_insert_paragraph", &json!({ "document_id": doc_id, "paragraph": idx - 1, "position": "after", "text": line }))
                        .unwrap();
                }
            }
            service
                .call(
                    "docx_set_run_format",
                    &json!({
                        "document_id": doc_id,
                        "range": { "from": { "paragraph": 0, "offset": 0 }, "to": { "paragraph": 0, "offset": 10 } },
                        "font": "Calibri"
                    }),
                )
                .unwrap();

            // Review directly via `legal_review_document` tool!
            let review = service
                .call("legal_review_document", &json!({ "document_id": doc_id }))
                .unwrap();
            assert_eq!(review["document_category"], "van_ban_hanh_chinh");
            assert_eq!(review["has_autofixable_issues"], true);
            let findings = review["findings"].as_array().unwrap();
            let has_rule = |id: &str| findings.iter().any(|f| f["rule_id"] == id);
            assert!(has_rule("FMT-A4-SIZE"), "must detect Letter != A4");
            assert!(has_rule("FMT-MARGIN-LEFT"), "must detect wrong left margin");
            assert!(has_rule("FMT-FONT-FAMILY"), "must detect Calibri != Times New Roman");
            assert!(has_rule("LEG-CITATION-EXPIRED"), "must flag repealed 110/2004/NĐ-CP");
            assert!(has_rule("LEG-CITATION-VERIFIED"), "must verify 30/2020/NĐ-CP");
            assert!(has_rule("LEG-CITATION-UNVERIFIED"), "must flag unknown 777/2099/TT-BTC");
            assert!(has_rule("DOC-MISSING-SLOTS"), "must flag [Cần bổ sung: ...]");

            // Capture legal text before auto-fix to guarantee 100% content preservation.
            let text_before = service
                .call("docx_get_text", &json!({ "document_id": doc_id, "format": "plain" }))
                .unwrap()["text"]
                .as_str()
                .unwrap()
                .to_string();

            // Run Safe Auto-Fix (`legal_autofix_formatting`)!
            let fix = service
                .call("legal_autofix_formatting", &json!({ "document_id": doc_id }))
                .unwrap();
            assert_eq!(fix["changed"], true);

            // Verify legal text is 100% unchanged!
            let text_after = service
                .call("docx_get_text", &json!({ "document_id": doc_id, "format": "plain" }))
                .unwrap()["text"]
                .as_str()
                .unwrap()
                .to_string();
            assert_eq!(text_before, text_after, "Safe auto-fix MUST NEVER alter legal wording/clauses!");

            // Re-review: A4, margins, and font violations MUST now be completely gone!
            let review2 = service
                .call("legal_review_document", &json!({ "document_id": doc_id }))
                .unwrap();
            assert_eq!(review2["has_autofixable_issues"], false);
            let findings2 = review2["findings"].as_array().unwrap();
            assert!(!findings2.iter().any(|f| f["rule_id"] == "FMT-MARGIN-LEFT"));
            assert!(findings2.iter().any(|f| f["rule_id"] == "FMT-A4-SIZE" && f["severity"] == "verified"));
            assert!(findings2.iter().any(|f| f["rule_id"] == "FMT-FONT-FAMILY" && f["severity"] == "verified"));

            // Single-step atomic Undo restores pre-autofix page setup!
            service.call("app_undo_document", &json!({ "document_id": doc_id })).unwrap();
            let review3 = service
                .call("legal_review_document", &json!({ "document_id": doc_id }))
                .unwrap();
            assert_eq!(review3["has_autofixable_issues"], true);
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn all_24_templates_and_government_workspace_profile() {
    let (mut service, _doc_id, _ctx) = attach_blank(Kind::Document);

    let listed = service.call("legal_list_templates", &json!({})).unwrap();
    assert_eq!(listed["count"], 24, "must expose all 24 Vietnamese document templates");

    let admin_only = service
        .call("legal_list_templates", &json!({ "group": "hanh_chinh_cong_vu" }))
        .unwrap();
    assert_eq!(admin_only["count"], 15);
    let personal_only = service
        .call("legal_list_templates", &json!({ "group": "don_tu_ca_nhan" }))
        .unwrap();
    assert_eq!(personal_only["count"], 9);

    // Configure flexible agency workspace profile (zero rigid 3-tier lock-in).
    let upd = service
        .call(
            "legal_set_workspace_profile",
            &json!({
                "agency_name": "Ủy ban nhân dân phường Bến Nghé",
                "parent_agency": "Ủy ban nhân dân Thành phố Hồ Chí Minh",
                "locality": "TP. Hồ Chí Minh",
                "agency_type": "ubnd_xa_phuong",
                "default_signer_title": "CHỦ TỊCH",
                "business_domains": ["Hành chính công", "Tiếp công dân"]
            }),
        )
        .unwrap();
    assert_eq!(upd["updated"], true);

    let prof = service.call("legal_get_workspace_profile", &json!({})).unwrap();
    assert_eq!(prof["agency_name"], "Ủy ban nhân dân phường Bến Nghé");
    assert_eq!(prof["agency_type"], "ubnd_xa_phuong");

    // Generate template: populates configured agency & locality, marks missing doc number/date cleanly!
    let generated = service
        .call(
            "legal_generate_template",
            &json!({
                "template_id": "cong_van",
                "subject": "Phối hợp chuyển đổi số hồ sơ một cửa",
                "recipient": "Trung tâm Phục vụ hành chính công"
            }),
        )
        .unwrap();
    let content = generated["content"].as_str().unwrap();
    assert!(content.contains("ỦY BAN NHÂN DÂN PHƯỜNG BẾN NGHÉ"));
    assert!(content.contains("TP. Hồ Chí Minh"));
    assert!(content.contains("[Cần bổ sung: Số, ký hiệu văn bản]"));
    assert!(content.contains("[Cần bổ sung: ngày ... tháng ... năm ...]"));
    assert!(!generated["missing_fields"].as_array().unwrap().is_empty());

    // Generate every single one of the 24 templates to prove zero panics & clean structure.
    for item in listed["templates"].as_array().unwrap() {
        let tid = item["id"].as_str().unwrap();
        let res = service
            .call("legal_generate_template", &json!({ "template_id": tid }))
            .unwrap();
        assert!(!res["content"].as_str().unwrap().trim().is_empty(), "empty template {tid}");
    }
}

#[test]
fn large_dataset_100000_rows_excel_and_complex_structure_summary() {
    let bytes = ibis_formats::blank_file(Kind::Workbook).unwrap();
    let opened = ibis_formats::open(bytes).unwrap();
    let mut doc = Document::new(opened.presentation);
    let slide_id = doc.presentation().slides[0].id;

    // Populate 100,000 data rows + header + subtotal row + merged title cell locally!
    const DATA_ROWS: u32 = 100_000;
    let mut edits = Vec::with_capacity((DATA_ROWS as usize + 3) * 3);
    edits.push(CellEdit { row: 0, column: 0, input: CellInput::Value(CellValue::Text("BÁO CÁO TỔNG HỢP 100.000 DÒNG".into())) });
    edits.push(CellEdit { row: 1, column: 0, input: CellInput::Value(CellValue::Text("Mã".into())) });
    edits.push(CellEdit { row: 1, column: 1, input: CellInput::Value(CellValue::Text("Đơn vị".into())) });
    edits.push(CellEdit { row: 1, column: 2, input: CellInput::Value(CellValue::Text("Doanh thu".into())) });

    let depts = ["Kinh doanh", "Kỹ thuật", "Hành chính", "Tài chính"];
    for i in 0..DATA_ROWS {
        let r = i + 2;
        // Inject 50 exact duplicate keys cleanly at the end.
        let id_num = if i >= DATA_ROWS - 50 { i - 50 } else { i };
        edits.push(CellEdit { row: r, column: 0, input: CellInput::Value(CellValue::Text(format!("ID-{id_num:06}"))) });
        edits.push(CellEdit { row: r, column: 1, input: CellInput::Value(CellValue::Text(depts[(id_num as usize) % depts.len()].into())) });
        edits.push(CellEdit { row: r, column: 2, input: CellInput::Value(CellValue::Number(((id_num % 100) + 1) as f64 * 1000.0)) });
    }
    // Add total row at bottom
    let total_row = DATA_ROWS + 2;
    edits.push(CellEdit { row: total_row, column: 0, input: CellInput::Value(CellValue::Text("Tổng cộng".into())) });

    doc.execute(vec![
        Command::Sheet(SheetCommand::SetCells { sheet: slide_id, edits }),
        Command::Sheet(SheetCommand::Merge {
            sheet: slide_id,
            range: CellRange { first_row: 0, first_column: 0, last_row: 0, last_column: 2 },
            center: true,
        }),
    ])
    .unwrap();

    let mut service = Service::new(&[], false, Limits::default());
    let doc_id = service.attach_live_document(Kind::Workbook, doc, opened.source, None);

    // Verify complex structure summary reports merged range + multi-row header + total row!
    let summary = DocumentContext::summarize_live_document(&service, &doc_id);
    assert!(summary.contains("vùng gộp ô"), "summary must detect merged cells: {summary}");
    assert!(summary.contains("Dòng tổng/cộng nghi vấn"), "summary must detect total row: {summary}");

    // Profile all 100,000 rows locally in Rust!
    let prof = service
        .call(
            "xlsx_profile_sheet",
            &json!({ "document_id": doc_id, "sheet": "Sheet1", "range": "A2:C100002", "has_header": true }),
        )
        .unwrap();
    assert_eq!(prof["data_rows"], DATA_ROWS);
    assert_eq!(prof["column_count"], 3);

    // Find exact duplicates across all 100,000 rows locally!
    let dup = service
        .call(
            "xlsx_find_duplicates",
            &json!({ "document_id": doc_id, "sheet": "Sheet1", "range": "A2:C100002", "columns": ["A"], "has_header": true }),
        )
        .unwrap();
    assert_eq!(dup["duplicate_row_count"], 50);

    // Group-by summary across all 100,000 rows locally!
    let grp = service
        .call(
            "xlsx_summarize_group",
            &json!({
                "document_id": doc_id,
                "sheet": "Sheet1",
                "range": "A2:C100002",
                "group_by": "B",
                "value_columns": ["C"],
                "has_header": true
            }),
        )
        .unwrap();
    let groups = grp["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 4);
    let total_grouped_rows: u64 = groups.iter().map(|g| g["count"].as_u64().unwrap()).sum();
    assert_eq!(total_grouped_rows, DATA_ROWS as u64);
}
