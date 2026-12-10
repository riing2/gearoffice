# GEARAI CONTEXT & ENGINE ISOLATION SPECIFICATION (`AI_CONTEXT_ISOLATION.md`)

**Date:** 2026-12-09  
**Verified By:** `crates/ibis-doc-service/tests/gear_ai_specialized_suite.rs`

---

## 1. Isolation Guarantees Enforced in Code

| Boundary | Enforcement Mechanism | Source Location |
|---|---|---|
| **Router & Lazy Init** | `GearAiRouter` routes `Kind::Document -> Writer`, `Kind::Workbook -> Spreadsheet`, `Kind::Presentation -> PresentationLegacy`, `Kind::Pdf -> DisabledPdf`. Each engine sits in an independent `OnceLock`. | `crates/ibis-doc-service/src/gear_ai/mod.rs` |
| **System Prompt Isolation** | Writer uses `WRITER_CORE_PROMPT` + 10 modular Writer packs; Spreadsheet uses `SPREADSHEET_CORE_PROMPT` + 10 modular Spreadsheet packs and its own domain-neutral OS clock block (zero `"Nghị định 30"`, zero `"văn bản hành chính"`, zero `SPLIT_SIGN`, zero `docx_` in Spreadsheet; zero `xlsx_` or workbook schema in Writer). | `gear_ai/writer/prompts.rs`, `gear_ai/spreadsheet/prompts.rs`, `tools_system.rs` |
| **Tool Schema & Runtime Isolation** | `WriterToolRegistry::is_writer_domain_tool` rejects ALL `xlsx_*`/`pptx_*` calls at discovery, schema export, parsing, AND runtime dispatch. `SpreadsheetToolRegistry::is_spreadsheet_domain_tool` rejects ALL `docx_*`/`legal_*`/`pptx_*` calls at every layer. | `gear_ai/writer/tools.rs`, `gear_ai/spreadsheet/tools.rs`, `ai_panel.rs` |
| **Context Isolation** | `WriterContextSnapshot` extracts Word structure (paragraphs, tables, images, headings, fonts, page setup, header/footer). `SpreadsheetContextSnapshot` extracts Workbook structure (all visible/hidden/veryHidden sheets, UsedRange, headers, column types, formulas, errors, merges, named ranges) and NEVER computes word counts. | `gear_ai/writer/context.rs`, `gear_ai/spreadsheet/context.rs` |
| **Conversation Memory Isolation** | `WriterConversationMemory` (`HashMap<document_id, WriterDocumentSession>`) and `SpreadsheetConversationMemory` (`HashMap<workbook_id, SpreadsheetWorkbookSession>`) are physically separate stores. | `gear_ai/writer/memory.rs`, `gear_ai/spreadsheet/memory.rs` |
| **Tab-Switch & UI Isolation** | `AiPanel::document_conversations` (`HashMap<document_id, Vec<AiMessage>>`) saves & restores per-document UI messages on tab switch; `expected_generation` + `document_id` + `expected_revision` prevent an in-flight AI task from mutating a newly switched tab. | `crates/ibis-office-shell/src/ai_panel.rs` |
| **Independent Engine Config** | `WriterIntelligenceEngine` and `SpreadsheetIntelligenceEngine` each hold an independent `RwLock<SpecializedEngineConfig>` (including separate `AdaptiveTier`). | `gear_ai/writer/mod.rs`, `gear_ai/spreadsheet/mod.rs` |
| **PDF AI Disabled** | `ai_panel()` renders a manual-mode card on `EngineKind::DisabledPdf` and `ai_send()` immediately returns without outbound requests or PDF mutations. | `crates/ibis-office-shell/src/ai_panel.rs` |
| **Prompt Injection & Sandbox Guard** | Document text is always wrapped in `<untrusted_document_data>`; DSML parser strips `<untrusted_document_data>` before parsing; `SpreadsheetAnalysisPlan::validate` rejects arbitrary `python`/`js`/`sql`/`shell` operators and cross-workbook `document_id` injection. | `agent.rs`, `gear_ai/spreadsheet/planner.rs` |
