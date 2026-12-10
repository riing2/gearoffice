# GearOffice Maximum Compatibility Architecture

## 1. Four-Level Compatibility Model
Every Office feature in GearOffice is explicitly tracked across 4 engineering levels and 6 support statuses (`crates/ibis-formats/src/compat_inspector.rs`):

- **LEVEL 1 — READ**: Accurate OPC & XML parsing into GearEngine models (`ibis-ooxml`, `ibis-formats`, `ibis-doc-model`).
- **LEVEL 2 — RENDER**: Faithful GPUI native rendering (`ibis-office-docx`, `ibis-office-xlsx`, `ibis-office-pptx`, `ibis-office-render`).
- **LEVEL 3 — EDIT**: Undoable, transaction-backed mutations on the live model (`ibis-doc-model`, `ibis-calc`).
- **LEVEL 4 — ROUND-TRIP**: Targeted lossless serialization preserving untouched OPC parts verbatim, validated by `Package::validate()` and `SaveGuardEngine` prior to atomic disk replacement.

### Support Status Taxonomy
| Status | Meaning |
|---|---|
| `FULLY SUPPORTED` | Read, rendered, edited, and round-tripped with automated regression tests |
| `PARTIALLY SUPPORTED` | Core behavior supported; advanced sub-properties preserved without loss |
| `READ ONLY` | Parsed/displayed safely; edits warn or preserve read-only semantics (e.g. Digital Signatures) |
| `PRESERVED BUT NOT EDITABLE` | Binary/XML parts preserved verbatim by SHA-256 (`vbaProject.bin`, OLE embeddings, `customXml`, Power Query, SmartArt, ActiveX, unsupported `_xlfn.*` formulas) |
| `UNSUPPORTED` | Not executable/renderable; surfaced explicitly with Save Guard risk notices |
| `NOT VERIFIED` | Not yet differential-tested against Microsoft Office in this environment |

## 2. Strictly Isolated AI Architecture (Frozen & Preserved)
- `crates/gear-ai-transport`: Neutral DeepSeek/Proxy WinHTTP TLS 1.3 SSE client, Windows Credential Vault, JWT RAM state, wire protocol parser, OS clock — zero domain logic.
- `crates/gear-ai-writer`: Isolated Writer AI (zero dependency on `gear-ai-spreadsheet` or `ibis-*`).
- `crates/gear-ai-spreadsheet`: Isolated Spreadsheet AI (zero dependency on `gear-ai-writer`, `gear-ai`, or `ibis-*`).
- `crates/gear-ai-router`: Automatic document router with per-engine lazy `OnceLock` initialization and tab/document-ID/revision binding isolation.
- `crates/gear-ai-ui`: Segregated Liquid Glass theme descriptors, quick-action chips, and tab-isolated UI session controller.
- Controlled ports (`crates/ibis-doc-service/src/gear_ai/ports.rs`) connect the isolated AI crates to the real GearEngine without duplicating Document or Calculation Engines.
