# GEARAI NEXT GENERATION – REGRESSION & ISOLATION TEST REPORT (`AI_REGRESSION_REPORT.md`)

**Date:** 2026-12-09  
**Toolchain:** `rustc 1.95.0 (59807616e 2026-04-14)` (`--offline --locked --release`, `x86_64-pc-windows-msvc`) + Node.js  
**Overall Result:** **50 / 50 PASS (0 failures, 0 regressions)** across all 8 automated test suites.

---

## 1. Executed Test Suite Matrix

| Suite | File / Target | Passed | Failed | Scope Verified |
|---|---|---:|---:|---|
| **GearAI Specialized & Isolation (§39–§41)** | `ibis-doc-service --test gear_ai_specialized_suite` | **5** | 0 | Lazy `OnceLock` init, Document Router (`W`/`E`/`P`/`PDF`), zero cross-engine tools/prompts/context/memory bleed, runtime blocking of cross-engine calls, independent `AdaptiveTier`, Writer structured doc + `docx_review_document` + `.docx` Save/Reopen, Spreadsheet Fast Path (0 API calls) + `xlsx_statistical_analysis` + `xlsx_reconcile_records` (exact + Vietnamese fuzzy `suspected_match`) + `xlsx_audit_formulas` + `SpreadsheetAnalysisPlan::validate` |
| **Direct Action, DSML & 100k Scale** | `ibis-doc-service --test direct_action_dsml_suite` | **8** | 0 | Fullwidth/ASCII DSML fallback + stripping, `<untrusted_document_data>` & unregistered tool rejection, native OpenAI tools schema, discovery loop-breaker, `xlsx_copy_range`/`xlsx_move_range`/`xlsx_convert_range_type`/`xlsx_replace_values`, Vietnamese CCCD/SĐT/BHYT/masked Text + `.xlsx` Save/Reopen + 1-step Undo/Redo, Fast Path phrasings & `"làm đi"`, 10/1k/10k/100k-row scale benchmark |
| **DeepSeek Proxy Protocol** | `node --test server/test/deepseek-protocol.test.js` | **4** | 0 | Native `tools`, chunked `delta.tool_calls` assembly, `reasoning_content` isolation, chunk-split DSML interception without UI leakage |
| **AI Anti-Regression** | `ibis-doc-service --test ai_regression_suite` | **8** | 0 | Sanitizer, OS clock (leap year/month-end), Writer partial edit + multirun format preservation, Excel full pipeline, Presentation direct edit, Legal gating, Completion Guard |
| **Writer Structured Document** | `ibis-doc-service --test structured_doc_suite` | **6** | 0 | 12+ Vietnamese document types, legacy `[SPLIT_SIGN]` / duplicate-heading regression, Quality Gate PII check, Signature Block Engine, `.docx` round-trip, partial edit + Undo |
| **Spreadsheet Multi-Sheet & Fill** | `ibis-formats --test spreadsheet_multisheet_fill_suite` | **5** | 0 | 1/5/20/100 sheets lossless round-trip, hidden/veryHidden, Vietnamese cross-sheet formulas, Strict OOXML, 10k-row fill + Undo/Redo + Save/Reopen |
| **PDF Acceptance (Unchanged Manual Engine)** | `ibis-office-pdf --test pdf_open_and_edit_acceptance` | **5** | 0 | 1 & 25-page PDFs, damaged xref recovery, RC4-128 password, Unicode path native edit + Save/Reopen with zero ghosting |
| **Independent Core Foundation** | `gear-core --lib` | **9** | 0 | `brand`, `perf` LRU & P95 pacing, `smart_zoom`, `atomic_write` Unicode atomic save |
| **TOTAL** | **8 Suites** | **50** | **0** | **ZERO REGRESSIONS** |

---

## 2. Isolation Defect Caught & Fixed During Testing

- **Cross-Domain Prompt Leak Caught by `test_strict_tool_prompt_context_and_memory_isolation`:**
  - `tools_system.rs` (`system_get_current_date` description) contained `"Nghị định 30 formal date"`, and `RuntimeEnvironmentContext::format_prompt_block()` included `"văn bản hành chính:"`, causing Vietnamese administrative wording to appear inside Spreadsheet AI prompts.
  - **Fix:** Made `system_get_current_date` domain-neutral (`"formal Vietnamese date"`) and gave `SpreadsheetIntelligenceEngine` its own clean numeric/calendar OS environment block (zero administrative prose). Re-verified **PASS**.

---

## 3. Items Explicitly Marked `NOT VERIFIED`

- **Live Internet DeepSeek API Round-Trips:** All protocol, native `tool_calls`, DSML chunking, and agent loop behaviors were verified using deterministic local mock streams matching DeepSeek Chat Completions specs (`NOT VERIFIED` against live production internet API in this offline test run).
- **Proxy Server Deployment Restart:** Updated `server/src/services/ai.service.js` and `server/src/routes/chat.routes.js` require restarting/deploying the running AI Proxy service to activate native `tool_calls` from the server side.
- **Interactive Desktop Mouse/Keyboard GUI Stress-Test:** Engine routing, tab-switch memory preservation, and PDF disabled-AI panel are implemented and compile-verified in `GearOffice.exe`; automated GUI pointer-click replay was not run (`NOT VERIFIED`).
