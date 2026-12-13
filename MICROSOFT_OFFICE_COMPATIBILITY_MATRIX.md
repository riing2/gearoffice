# MICROSOFT OFFICE COMPATIBILITY MATRIX (`MICROSOFT_OFFICE_COMPATIBILITY_MATRIX.md`)

**Last Updated:** 2026-12-13  
**Policy:** Honest, evidence-based capability matrix distinguishing `READ`, `RENDER`, `EDIT`, `SAVE`, `ROUNDTRIP`, and `MS OFFICE INTEROP` (no unverified 100% claims).

---

## 1. Spreadsheet (`.xlsx`, `.xlsm`)

| Capability | Engine | READ | RENDER | EDIT | SAVE | ROUNDTRIP | MS Office Interop |
|---|---|---|---|---|---|---|---|
| Multi-sheet workbook, sheet visibility (`visible`/`hidden`/`veryHidden`) | `gear-spreadsheet` + `gear-ooxml` | VERIFIED | VERIFIED | VERIFIED | VERIFIED | VERIFIED | NOT VERIFIED (automated) |
| Typed cells (numbers, leading-zero text, Vietnamese Unicode, booleans, errors) | `gear-spreadsheet` | VERIFIED | VERIFIED | VERIFIED | VERIFIED | VERIFIED | NOT VERIFIED (automated) |
| Styles (`fonts`, `fills`, `borders`, `alignment`, `numFmts`, `ThemePalette` + HSL tint) | `gear-spreadsheet` | VERIFIED | VERIFIED | PARTIAL | VERIFIED | VERIFIED | NOT VERIFIED (automated) |
| Row heights, column widths, hidden rows/cols, merges, freeze panes | `gear-spreadsheet` | VERIFIED | VERIFIED | VERIFIED | PARTIAL | VERIFIED | NOT VERIFIED (automated) |
| Formulas (61 core functions Groups A–F, `NA()`, `XLOOKUP` binary `2/-2`, live cross-sheet `CalculationSession`, typed `FormulaCache` `t="b"/"e"/"str"`) | `gear-calc` 1.2 + `gear-spreadsheet` 1.2 | VERIFIED | VERIFIED | VERIFIED | VERIFIED | VERIFIED | NOT VERIFIED (automated) |
| Complex XML preservation (19 structures, `extLst`, unknown namespaces, `vbaProject.bin`) | `gear-ooxml` 1.1 | VERIFIED | N/A | N/A | VERIFIED | VERIFIED | NOT VERIFIED (automated) |
| PivotTables, Charts, Drawings, External Links, Conditional Formatting, Data Validation | Legacy fallback (`ibis-formats` / `ibis-office-xlsx`) | VERIFIED | VERIFIED | VERIFIED | VERIFIED | VERIFIED | Legacy parity |
| XML Digital Signatures (`_xmlsignatures/`) | Legacy signature-aware path | VERIFIED | VERIFIED | GUARDED | GUARDED | VERIFIED | Warns before invalidating |

## 2. Word (`.docx`, `.docm`)

| Capability | Engine | READ | RENDER | EDIT | SAVE | ROUNDTRIP | Notes |
|---|---|---|---|---|---|---|---|
| Page setup (A4, margins, orientation, sections, headers/footers, page numbers) | `ibis-office-docx` + `ibis-formats` | VERIFIED | VERIFIED | VERIFIED | VERIFIED | VERIFIED | Zero regression in GearSpreadsheet 1.2 |
| Vietnamese typography, Justify/Distribute alignment, Times New Roman | `ibis-office-docx` + `ibis-office-render` | VERIFIED | VERIFIED | VERIFIED | VERIFIED | VERIFIED | Administrative document layout preserved |
| Tables, merged cells, nested tables, styles, lists, images, floating objects | `ibis-office-docx` + `ibis-formats` | VERIFIED | VERIFIED | VERIFIED | VERIFIED | VERIFIED | Untouched by Excel engine migration |
| Macro payload (`vbaProject.bin` in `.docm`) | `ibis-formats` + `gear-ooxml` + `gear-writer-model` 1.0 | VERIFIED | N/A | PRESERVED | VERIFIED | VERIFIED | Byte-for-byte preserved on lossless paragraph patch |
| Independent flow-based Word model (`WriterDocument`, A4, `Times New Roman`, `Justify`, `gridSpan`/`vMerge`, `basedOn` cascade) | `gear-writer-model` 1.0 + `gear-model-primitives` 1.0 | VERIFIED | N/A (model vertical slice) | VERIFIED (targeted paragraph patch) | VERIFIED | VERIFIED | NOT VERIFIED (external MS Word) |

## 3. Presentation (`.pptx`, `.pptm`)

| Capability | Engine | READ | RENDER | EDIT | SAVE | ROUNDTRIP | Notes |
|---|---|---|---|---|---|---|---|
| Slides, masters, layouts, themes, shapes, tables, images, speaker notes | `ibis-office-pptx` + `ibis-formats` | VERIFIED | VERIFIED | VERIFIED | VERIFIED | VERIFIED | Untouched by Excel engine migration |
| Animations, transitions, embedded media | `ibis-office-pptx` + `ibis-formats` | VERIFIED | VERIFIED | PARTIAL | VERIFIED | VERIFIED | Preserved on round-trip |


---

## GearWriter Formats 1.0 + GearTypography 1.0 Status (2026-12-13 — Source-Only, `NOT VERIFIED`)

| Capability | Engine | READ | RENDER | EDIT | SAVE | ROUNDTRIP | MS WORD INTEROP | Verification |
|---|---|---|---|---|---|---|---|---|
| DOCX / DOCM / DOTX / DOTM OPC Package & Relationships | `gear-writer-formats` | Implemented | Legacy fallback | Targeted changeset | Implemented (atomic) | Implemented (byte-preserving untouched parts) | Pending MS Word check | `NOT VERIFIED` (no build/test run) |
| Word Styles (`docDefaults`, `basedOn`, Theme fonts/colors) | `gear-writer-formats` | Implemented | Legacy fallback | Partial (run/para direct) | Targeted XML | Preserved | Pending MS Word check | `NOT VERIFIED` |
| Numbering, Settings, Headers/Footers, Notes, Comments, Bookmarks, SDTs | `gear-writer-formats` | Implemented | Legacy fallback | Preserved untouched | Byte-for-byte preserved | Preserved | Pending MS Word check | `NOT VERIFIED` |
| DOCM VBA Payload (`vbaProject.bin`) & Digital Signature Guard | `gear-writer-formats` | Implemented | N/A | Blocked unless acknowledged (signed) | Preserved verbatim (VBA) | Preserved | Pending MS Word check | `NOT VERIFIED` |
| Native Font Discovery, OpenType Metrics, HarfRust Shaping, Vietnamese NFC/NFD, UAX #14 Line Break | `gear-typography` | N/A | Foundation + measurement consumer | Grapheme-safe caret/delete | N/A | N/A | Pending MS Word metric diff | `NOT VERIFIED` |


---

## GearLayout 1.0 + GearTypography 1.1 + GearWriter Formats 1.1 (2026-12-13 — Source-Only, `NOT VERIFIED`)

| Capability | Engine | READ | RENDER | EDIT | SAVE | ROUNDTRIP | WORD REF VERIFIED | Verification |
|---|---|---|---|---|---|---|---|---|
| Run-Aware Word Text Mutations (`ReplaceRunText`, `InsertTextInRun`, `DeleteTextRangeInRun`) | `gear-writer-formats` 1.1 | Implemented | Legacy fallback | Implemented (run-level) | Transactional staging + atomic replace | Preserves sibling runs & complex inline | Pending | `NOT VERIFIED` |
| Protected Inline Preservation (Hyperlinks, Fields, Track Changes, Drawings, Equations, Notes) | `gear-writer-formats` 1.1 | Implemented | Legacy fallback | Guarded (`ProtectedInlineBoundary`) | Byte/node preserved | Preserved | Pending | `NOT VERIFIED` |
| Namespace/Prefix-Safe WML Patching (Strict & Transitional) | `gear-writer-formats` 1.1 | Implemented | Legacy fallback | Prefix-preserving | Staging XML + OPC Level-2 validated | Preserved | Pending | `NOT VERIFIED` |
| Zero Silent Glyph Loss + Grapheme-Aware Fallback + O(1) Prefix-Sum Paragraph Line Breaking | `gear-typography` 1.1 | N/A | `.notdef` fallback + shaping | Grapheme-safe | N/A | N/A | Pending | `NOT VERIFIED` |
| Independent Word Layout, Flow Pagination, Table Pagination & Repeated Headers, Hit-Test, Incremental Relayout | `gear-layout` 1.0 | N/A | Neutral snapshot (UI-agnostic) | Hit-test + caret + incremental | N/A | N/A | Pending | `NOT VERIFIED` |
