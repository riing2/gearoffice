# GEARAI NEXT GENERATION – ARCHITECTURE (`GEARAI_ARCHITECTURE.md`)

**Date:** 2026-12-09  
**Application:** GearOffice All-in-One (`GearOffice.exe`, Rust + GPUI + DeepSeek API)  
**Active Specialized Engines:** **Writer Intelligence (W)** & **Spreadsheet Intelligence (E)**  
**Preserved Unchanged:** Presentation (`EngineKind::PresentationLegacy`), PDF Editor (`EngineKind::DisabledPdf` — manual Native PDF Editing only)

---

## 1. Before vs. After Architecture

### Before (Monolithic General-Purpose AI)
- Single `DynamicToolRegistry` exposing overlapping catalog metadata and `agent_describe_tools` across all document types.
- Single `build_agent_context_prompt_with_memory` mixing Word (`[SPLIT_SIGN]`, `docx_create_structured_document`) and Excel rules in one prompt template.
- Single `ConversationMemory` and `ai.messages` cleared on document switch instead of preserving per-document isolated state.
- Shared `RuntimeEnvironmentContext::format_prompt_block()` leaked administrative document prose (`Nghị định 30`, `văn bản hành chính`) into Excel requests.

### After (Multi-Engine Specialized Intelligence)

```text
GearOffice All-in-One (GearOffice.exe)
└── GearAI Sidebar (ai_panel.rs) ──► GearAiRouter (gear_ai/mod.rs, OnceLock lazy init)
    │
    ├── Kind::Document  ──► WriterIntelligenceEngine (gear_ai/writer/)
    │                       ├── prompts.rs  (Writer Core §42 + 10 modular Writer packs)
    │                       ├── context.rs  (WriterContextSnapshot: sections/headings/tables/fonts/page setup)
    │                       ├── tools.rs    (WriterToolRegistry: docx_*, legal_*, system_*, undo/redo ONLY)
    │                       ├── memory.rs   (WriterConversationMemory, keyed by document_id)
    │                       ├── verify.rs   (WriterVerificationEngine + review_flow_document)
    │                       └── mod.rs      (Writer run_turn loop + AdaptiveTier + AiTurnMetrics)
    │
    ├── Kind::Workbook  ──► SpreadsheetIntelligenceEngine (gear_ai/spreadsheet/)
    │                       ├── prompts.rs  (Spreadsheet Core §43 + 10 modular Spreadsheet packs)
    │                       ├── context.rs  (SpreadsheetContextSnapshot: ALL sheets/UsedRange/types/formulas)
    │                       ├── tools.rs    (SpreadsheetToolRegistry: xlsx_*, system_*, undo/redo ONLY)
    │                       ├── memory.rs   (SpreadsheetConversationMemory, keyed by workbook_id)
    │                       ├── planner.rs  (SpreadsheetAnalysisPlan strict operator validator)
    │                       ├── verify.rs   (SpreadsheetVerificationEngine: target types/dedup/sheet count)
    │                       └── mod.rs      (Fast Path 0-API + Multi-step loop + AdaptiveTier + AiTurnMetrics)
    │
    ├── Kind::Presentation ─► EngineKind::PresentationLegacy (existing Presentation AI preserved)
    └── Kind::Pdf          ─► EngineKind::DisabledPdf (manual Native PDF Editing only, zero AI calls)

Shared Non-Business Infrastructure ONLY:
- DeepSeek Chat Completions Proxy (server/src/services/ai.service.js, chat.routes.js)
- HTTP/SSE Transport, Auth/JWT & Windows Credential Manager (crates/ibis-office-shell/src/ai_auth.rs)
- Cancellation (AtomicBool), Privacy/PII Scanner (crates/gear-ai/src/privacy.rs), Liquid Glass UI chrome
```

---

## 2. Lazy Initialization & Startup Cost

`GearAiRouter` stores both specialized engines behind `std::sync::OnceLock`:
- `is_writer_initialized() == false` and `is_spreadsheet_initialized() == false` at GearOffice startup.
- Opening a Word document and invoking Writer AI initializes ONLY `WriterIntelligenceEngine` (Spreadsheet stays uninitialized), and vice versa.
- Zero DeepSeek API calls are made at startup; zero legal KB or spreadsheet analytics structures load until first use.

---

## 3. Adaptive Intelligence & Independent Configuration

Both engines own independent `SpecializedEngineConfig` (`RwLock<SpecializedEngineConfig>`):
- `model_hint` (`deepseek-chat`), `thinking_mode`, `adaptive_tier` (`Auto | Fast | Standard | DeepAnalysis`), `context_budget_chars`, `tool_execution_budget`, `max_iterations`, `timeout_secs`, `concise_response`.
- Changing Writer AI's `AdaptiveTier` has zero effect on Spreadsheet AI's `AdaptiveTier`.
- Existing `Basic | VIP | ProMax` authentication & tier controls remain unchanged.

---

## 4. DeepSeek Native Tool Calling & DSML Safeguards

- Proxy forwards OpenAI/DeepSeek native `tools` + `tool_choice: "auto"` to `${baseUrl}/chat/completions`, assembles chunked `delta.tool_calls`, isolates `delta.reasoning_content` (emitting only brief `reasoning_summary`), and intercepts chunk-split raw `<｜DSML｜...>` tags before SSE output.
- Rust runtime parses native `tool_calls` first, supports strict allowlist-verified DSML fallback (rejecting anything inside `<untrusted_document_data>` or outside the active engine's domain), and strips all protocol/DSML tokens before UI display or memory storage.
