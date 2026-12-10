# GEARAI WRITER INTELLIGENCE ENGINE (`WRITER_AI_ENGINE.md`)

**Module:** `crates/ibis-doc-service/src/gear_ai/writer/`  
**UI Title:** `GearAI Writer Intelligence`  
**Domain Boundary:** Word (`.docx`, `.docm`, `.dotx`, `.dotm`) — ZERO Spreadsheet/Excel rules or tools.

---

## 1. Architecture Components

| Component | Source File | Responsibility |
|---|---|---|
| Core Engine & Loop | `crates/ibis-doc-service/src/gear_ai/writer/mod.rs` | `WriterIntelligenceEngine::prepare_turn`, `run_turn`, `SpecializedEngineConfig`, `AiTurnMetrics`, runtime cross-engine tool blocker |
| Modular Prompt System | `crates/ibis-doc-service/src/gear_ai/writer/prompts.rs` | Section 42 Writer Core Prompt + 10 dynamic prompt packs (`Core`, `DocumentCreation`, `DocumentEditing`, `Proofreading`, `ProfessionalWriting`, `AdministrativeWriting`, `LegalIntelligence`, `Formatting`, `Translation`, `Summarization`) |
| Context Manager | `crates/ibis-doc-service/src/gear_ai/writer/context.rs` | `WriterContextSnapshot`: Document ID/Title/Revision, Selection, Cursor, Paragraph/Table/Image/Word counts, Heading outline, Fonts, Page Setup (A4/margins mm), Header/Footer presence, bounded scoped excerpt |
| Tool Registry | `crates/ibis-doc-service/src/gear_ai/writer/tools.rs` | `WriterToolRegistry`: strictly `docx_*`, `legal_*` (when legal/admin pack active), `system_*`, `app_undo_document`, `app_redo_document` |
| Conversation Memory | `crates/ibis-doc-service/src/gear_ai/writer/memory.rs` | `WriterConversationMemory`: keyed by `document_id`, tracks writing style preference, administrative context, unfinished writing task, and sanitized turn summaries |
| Verification & Review | `crates/ibis-doc-service/src/gear_ai/writer/verify.rs` | `WriterVerificationEngine` (real `FlowDocument` postcondition checks + leaked marker guard) & `review_flow_document` backing `docx_review_document` |
| Structured Doc Builder | `crates/ibis-doc-service/src/structured_doc.rs` | JSON-first semantic document builder (`docx_create_structured_document`), Signature Block Engine, Document Quality Gate |
| Legal Knowledge Base | `crates/gear-ai/src/legal/`, `crates/ibis-doc-service/src/tools_legal.rs` | Verified Vietnamese legal retrieval, citation status (`còn hiệu lực` / `hết hiệu lực`), Nghị định 30/2020/NĐ-CP review & safe formatting autofix |

---

## 2. Dynamic Prompt Pack Activation

Writer AI loads only the packs needed for each request:
- **Spelling / proofreading fix** (`"Sửa lỗi chính tả đoạn thứ hai"`) → activates `Core` + `DocumentEditing` + `Proofreading` (does **NOT** load `LegalIntelligence` or `AdministrativeWriting`).
- **Administrative / legal drafting or review** (`"Rà soát thể thức công văn theo Nghị định 30/2020/NĐ-CP"`) → activates `Core` + `AdministrativeWriting` + `LegalIntelligence` + exposes `legal_*` native tools.
- **New document drafting** → activates `DocumentCreation` + `Formatting`, enforcing semantic JSON blocks (`docx_create_structured_document`) with zero `[SPLIT_SIGN]`/`||` markers and placeholders for missing PII.

---

## 3. Real-Location Document Review (`docx_review_document`)

Inspects the live `FlowDocument` locally in Rust without guessing:
- `spelling_spacing`: double spaces (`"  "`), stray spaces before punctuation (`" ,"`, `" ."`, `" ;"`, `" ?"`, `" !"`), flagged `safe_autofix: true`.
- `structure_format`: runs `inspect_flow_document_quality` (leaked markers, duplicate headings, abnormal Justify, ungrounded PII).
- `missing_info`: unfilled `[...]` / `....` / `____` placeholders with exact `Đoạn P#` location.
- `duplicate_content`: exact repeated non-trivial paragraphs with original & duplicate `P#` locations.
