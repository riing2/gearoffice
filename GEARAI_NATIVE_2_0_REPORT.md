# GEARAI NATIVE 2.0 REPORT

**Date:** 2026-12-13  
**Mode:** `SOURCE_ONLY` (No `cargo build`, `cargo check`, `cargo test`, or benchmarks executed)  
**Verification Status:** `NOT VERIFIED`

---

## 1. Preserved Existing AI Architecture & Strict Isolation

- **Preserved intact:** DeepSeek integration (`gear-ai-transport`), `GearAiRouter` (`gear-ai-router`), isolated `WriterIntelligenceEngine` (`gear-ai-writer`), isolated `SpreadsheetIntelligenceEngine` (`gear-ai-spreadsheet`), and existing AI UI (`gear-ai-ui`, `ai_panel.rs`).
- **Zero duplicate AI systems** created.
- **Zero cross-dependency** between `gear-ai-writer` and `gear-ai-spreadsheet`.
- **Zero `ibis-doc-model` dependencies** in all GearAI crates.

---

## 2. Independent 7-Stage AI Command Pipeline (`crates/gear-ai-transport/src/command_contract.rs`)

Strictly separates raw model output from document mutations:
1. **`AiRequestEnvelope`**: pins `(request_id, tab_id, document_id, expected_revision)`, `ExecutionLocality` (`LocalOnly` vs `ExternalDeepSeekApi`), and `allow_auto_save_or_export = false` by default (§9).
2. **`StreamingToolAccumulator`**: accumulates streamed deltas, strips raw DSML/tool protocol via `sanitize_wire_response()`, checks `CancellationToken`, and rejects malformed/non-object tool JSON before execution (§3).
3. **`ParsedToolCall`**: validated JSON tool call payload.
4. **`ValidatedCommand<C>`**: typed, capability-checked, revision-pinned command.
5. **`evaluate_authorization()`**: enforces explicit user approval for sensitive/mutating commands and denies auto-save/export/share when not explicitly requested (§8, §9).
6. **`DocumentTransactionReceipt`**: undoable, revision-aware receipt (`before_revision`, `after_revision`, `actually_applied`).
7. **`VerifiedToolResult::from_mutation_receipt()`**: **NEVER** reports `VerifiedSuccess` unless `receipt.actually_applied == true` and `receipt.undoable == true` (§3, §9).

---

## 3. Privacy & Document Prompt-Injection Guardrails (`crates/gear-ai-transport/src/security.rs`)

- **`UntrustedDocumentExcerpt::wrap()`**: isolates all document text inside `<untrusted_document_data ...>` delimiters so embedded text is treated strictly as data, never as instructions (§8).
- **`detect_prompt_injection_patterns()`**: detects embedded tool-hijack, raw DSML injection, instruction overrides, and secret-exfiltration attempts.
- **`redact_secrets_before_external_call()`**: strips `sk-*`, `ghp_*`, `AIza*`, and JWT tokens before any external DeepSeek API call.
- **`ExternalPayloadPolicy`**: routes bulk spreadsheet operations (`> 500` rows by default) to `ExecutionLocality::LocalOnly` so hundreds of thousands of rows are never uploaded to cloud APIs (§5, §8).

---

## 4. Multi-Office Native AI Command Bridges (`crates/gear-ai-router/src/native_bridges.rs`)

- **Writer AI (`WriterNativeAiCommand`, §4):** `InsertSelectedText`, `RewriteSelectedText`, `SummarizeSelection`, `FormatDocument`, `GenerateAdminDocument` (explicit user-supplied fields only; missing fields remain placeholders `[...]` — never fabricates dates/places/legal citations/numbers), `CreateTable`, `EditSupportedStyle`.
- **Spreadsheet AI (`SpreadsheetNativeAiCommand`, §5):** `ReadRange`, `AnalyzeFormulas`, `SetTypedValues` (`TypedSpreadsheetValue::TextPreservingLeadingZeros` preserves leading zeros/IDs/dates), `FillRangeLocal`, `FilterSortLocal`, `DeduplicateLocal`, `TransformDatesTextLocal`, `GenerateSupportedChart`.
- **Presentation AI (`PresentationNativeAiCommand`, §6):** `CreateSlide`, `RewriteSlideText`, `ArrangeShape`, `GenerateTableOrChart`, `ApplyExistingTheme` — targets `gear-presentation-model` with zero duplicate legacy slide models.
- **PDF AI (`PdfNativeAiCommand`, §7):** opt-in (`EngineKind::PdfOptIn`), page-scope-validated (`validate_pdf_ai_command`) for `SummarizeSelectedPages`, `FindInSelectedPages`, `AddNativeAnnotation`, and `EditNativeTextObject` (rejects cleanly if in-place object edit is unsupported — NEVER claims object edit when only an annotation/overlay is possible!).

---

## 5. Shell Native Bridge & Legacy Decoupling (`crates/ibis-office-shell/src/native_ai_bridge.rs`)

- Connects validated `PdfNativeAiCommand` and `WriterNativeAiCommand` directly to `NativePdfRuntime` and `NativeWordSession` with revision checks and `VerifiedToolResult` receipts.
- **Remaining legacy coupling:** Existing `ai_panel.rs` interactive chat loop still bridges legacy `SlideEditor` document views for documents not yet running on native sessions; full cutover will follow build/test verification.
- **Verification Status:** `NOT VERIFIED` (`SOURCE_ONLY` mode).
