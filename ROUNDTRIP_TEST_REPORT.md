# GearOffice Round-Trip, Compatibility & AI Isolation Test Report

**Environment**: Windows (`x86_64-pc-windows-msvc`), Rust `1.95.0`, `--offline --locked --release`.
**Reference Note**: Automated tests verify OPC package integrity, XML well-formedness, SHA-256 part preservation, model round-trip (`Open -> Save -> Reopen`, `Open -> Edit -> Save -> Reopen`, `Open -> Edit -> Undo -> Save -> Reopen`), formula calculation, and strict AI crate isolation locally without requiring Microsoft Office runtime. Differential comparison against Microsoft Office Desktop UI is marked `NOT VERIFIED` where MS Office is not automated in this test run.

## Verified Test Summary (121 / 121 PASS, 0 FAIL)

| Suite / Crate | Passed | Failed | Runtime | Coverage Highlights |
|---|---:|---:|---:|---|
| `gear-ai-transport` | 2 | 0 | <0.01s | Neutral DSML allowlist parsing, Vietnamese ASCII folding |
| `gear-ai-writer` | 3 | 0 | <0.01s | Cross-domain `xlsx_*` block, doc-scoped memory, prepare_turn bench (<5ms) |
| `gear-ai-spreadsheet` | 3 | 0 | <0.01s | Fast Path 0 API calls, plan rejects `docx_*`, Fast Path bench (<1ms) |
| `gear-ai-router` | 3 | 0 | <0.01s | Strict lazy `OnceLock` per engine, tab/doc-ID/revision binding isolation |
| `gear-ai-ui` | 2 | 0 | <0.01s | Segregated module themes/quick-actions, zero cross-tab message bleed |
| `ibis-ooxml` (unit) | 46 | 0 | 1.04s | Untouched byte-identical save, targeted XML edit, OPC `Package::validate()`, ZIP/CRC/encryption |
| `lossless_roundtrip_lab` | 5 | 0 | 0.01s | `.docm`/`.xlsx`/`.pptm` SHA-256 preservation, Undo round-trip, Save Guard, Missing Font metadata check, save bench (<25ms) |
| `p0_data_integrity` | 4 | 0 | 8.77s | Unknown parts, `customXml`, OLE embeddings, `mc:AlternateContent`, `_xlfn.*` cached values, macro-free Save As |
| `p2_p3_word_ppt_compat` | 4 | 0 | 0.81s | Complex Word tables/merges, missing font metadata, PowerPoint masters/notes/animations/media |
| `p4_future_compat` | 4 | 0 | 0.01s | Strict OOXML profile, `CompatibilityHandlerRegistry`, unknown `extLst`, `_xlfn.*` preservation |
| `spreadsheet_multisheet_fill_suite` | 5 | 0 | 0.73s | 1/5/20/100 sheets lossless round-trip, hidden/veryHidden sheets, bulk formula fill 10k cells |
| `strict_ai_isolation_suite` | 4 | 0 | 0.13s | Cargo manifest zero cross-deps, live port boundaries, live Fast Path without initializing Writer AI |
| `gear_ai_specialized_suite` | 5 | 0 | 0.13s | Specialized Writer & Spreadsheet engines end-to-end |
| `direct_action_dsml_suite` | 8 | 0 | 27.38s | Native tools, DSML security, Vietnamese CCCD leading-zero Text, 100k-row bulk copy |
| `ai_regression_suite` | 8 | 0 | 0.16s | Runtime OS clock, completion guard, postcondition verification, rollback |
| `structured_doc_suite` | 6 | 0 | 0.06s | Zero `[SPLIT_SIGN]` leak, signature block engine, Word Quality Gate |
| `gear-core` (unit) | 9 | 0 | 0.02s | Atomic write (`ReplaceFileW`), LRU cache, frame pacing, Smart Zoom |
| **Total** | **121** | **0** | — | **100% PASS** |
