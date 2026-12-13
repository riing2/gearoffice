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


---

## GearRender 1.0 + GearWriter Native 1.0 + GearLayout 1.1 (2026-12-13 — Source-Only, `NOT VERIFIED`)

| Capability | Engine | READ | RENDER | EDIT | SAVE | ROUNDTRIP | WORD REF VERIFIED | Verification |
|---|---|---|---|---|---|---|---|---|
| Recursive Capability Gate (`Read`/`Render`/`Edit`/`Save`), OOXML Initial Section, Multi-Column Flow, Resumable Pagination (`PaginationCursor`), Incremental Convergence Relayout | `gear-layout` 1.1 | N/A | Neutral snapshot | Incremental relayout | N/A | N/A | Pending | `NOT VERIFIED` |
| Neutral Display List (`DrawGlyphRun` single-source glyphs), Transient Caret/Selection Overlay, Byte-Budgeted `DisplayListCache`, Virtualized `PageViewportScheduler` | `gear-render` 1.0 | N/A | Implemented (UI-agnostic + GPUI adapter) | Caret/selection overlay | N/A | N/A | Pending | `NOT VERIFIED` |
| `NativeWordSession`, Validated Run-Aware Commands, Grapheme-Safe Selection, Vietnamese IME Composition, Coalescing Undo/Redo, Transactional Save + Source Rebind | `gear-writer` 1.0 | Implemented | Via `gear-render` | Implemented (opt-in, run-level) | Transactional + rebind | Preserves untouched parts & DOCM VBA | Pending | `NOT VERIFIED` |


---

## GearRender 1.0 GPUI Adapter & Native Preview Wiring (2026-12-13 — `NOT VERIFIED`)

| Feature | Status | Notes |
|---|---|---|
| `gear-render` Neutral Display List & `PageViewportScheduler` | Implemented (`NOT VERIFIED`) | UI-agnostic, 0 `ibis-*` deps. |
| GPUI `paint_glyph` + `with_content_mask` + `paint_path` Adapter | Implemented (`NOT VERIFIED`) | `native_writer_render.rs`; GPU acceleration & visual parity NOT YET runtime-verified. |
| Opt-In Native Read-Only Word Preview in `workspace.rs` | Implemented (`NOT VERIFIED`) | Gated behind `GEAROFFICE_NATIVE_WORD=preview|edit`; defaults to `Legacy`. |
| `DrawImage` GPU Texture Adapter | Unsupported / Pending | Guarded by `LayoutCapabilityGate` (falls back to legacy Word). |


---

## GearWriter Native 1.0 Vertical Slice (2026-12-13 — `NOT VERIFIED`)

| Feature | Status | Notes |
|---|---|---|
| Opt-In Native Word Open -> Render -> Edit -> Save -> Reopen | Implemented (`NOT VERIFIED`) | Active only when `GEAROFFICE_NATIVE_WORD=edit` + `LayoutCapabilityGate` passes. |
| Keyboard Navigation, Grapheme Backspace/Delete, Undo/Redo, Caret/Selection Overlay | Implemented (`NOT VERIFIED`) | `text_keys.rs` -> `native_writer.rs` -> `gear-writer`. |
| Ctrl+S Transactional Native DOCX/DOCM Save + Rebind | Implemented (`NOT VERIFIED`) | `save.rs::save_to()` -> `NativeWordSession::save_lossless()`. |
| GearAI Writer Selection-Aware Bridge | Implemented (`NOT VERIFIED`) | `gear_writer::ai_bridge`; strictly undoable & error-honest. |
| `SplitParagraph` / `MergeParagraph` Structural Serializer | Unsupported (explicitly blocked) | Returns `WriterError::UnsupportedStructuralEdit`. |


---

## GearWriter 2.0 Professional Tools & Lab (2026-12-13 — `NOT VERIFIED`)

| Capability | Engine | Status | Notes |
|---|---|---|---|
| Multilevel Lists & Restart | `gear-layout/src/list_layout.rs` | Implemented (`NOT VERIFIED`) | Full OOXML level formatting & reset rules. |
| Find/Replace, Outline, Word Count, Format Painter, Local Mail Merge | `gear-writer/src/tools.rs` | Implemented (`NOT VERIFIED`) | All mutations run through validated undoable `WriterCommand`s. |
| Table Row/Col Insert/Delete, Horizontal Merge/Split, Page Setup | `gear-writer/src/table_ops.rs` | Partial (`NOT VERIFIED`) | Authoritative model ops ready; structural DOCX XML serializer pending. |
| Print Preview & Vector PDF Plan | `gear-writer/src/tools.rs` | Partial (`NOT VERIFIED`) | `PageDisplayList` page plans ready; PDF byte emitter hook pending. |
| Word Compatibility Lab Fixtures (VN A4, Multi-Section, 500-Page) | `gear-writer/src/compat_lab.rs` | Implemented (`NOT VERIFIED`) | Synthetic fixtures only; MS Word reference run pending. |


---

## GearSpreadsheet Native 3.0 + GearCalc 2.0 (2026-12-13 — `NOT VERIFIED`)

| Capability | Engine | Status | Notes |
|---|---|---|---|
| Financial (`PMT`/`FV`/`PV`/`NPV`/`IRR`/`SLN`), Statistical, `XLOOKUP`/`XMATCH`, Dynamic Arrays (`SpillGrid`), 1900/1904 Dates | `gear-calc` 2.0 | Implemented (`NOT VERIFIED`) | Real implementations; evaluator dispatch wiring & Excel numeric parity tests pending. |
| OpenFormula (`of:=...`) Translation & Formula Auditing / `#SPILL!` | `gear-calc` 2.0 | Implemented (`NOT VERIFIED`) | Preserves original OpenFormula for ODS round-trip. |
| Fill Handle, AutoFilter, Sparse Find, Named Ranges, Data Validation, Local PQ Transform | `gear-spreadsheet` 3.0 | Implemented (`NOT VERIFIED`) | Unified XLSX + ODS Fill Handle & Find exposed in `native_sheet.rs`. |
| Charts & PivotTables Native Rendering | Legacy fallback (`ibis-office-xlsx`) | Preserved / Fallback | Preserved byte-for-byte on lossless save. |


---

## GearPresentation Model 1.0 + Formats 1.0 (2026-12-13 — `NOT VERIFIED`)

| Capability | Engine | READ | RENDER | EDIT | SAVE | ROUNDTRIP | Verification |
|---|---|---|---|---|---|---|---|
| PPTX / PPTM / PPSX / PPSM / POTX / POTM OPC + Progressive Slide Reader | `gear-presentation-formats` 1.0 | Implemented (progressive) | Legacy (`ibis-office-pptx`) | Shape text + EMU transform | Transactional staging + atomic replace | Preserves animations, transitions, notes, media, VBA | `NOT VERIFIED` |
| Presentation Capability Gate | `gear-presentation-model` 1.0 | Implemented | Guarded | Guarded | Implemented | Preserved | `NOT VERIFIED` |


---

## GearPDF Core 1.0 Interoperability Matrix (2026-12-13 — `SOURCE_ONLY`, `NOT VERIFIED`)

| Capability | Engine | Status | Notes |
|---|---|---|---|
| PDF Classic XRef & Incremental Revisions | `gear-pdf` | Implemented (`NOT VERIFIED`) | Progressive page index, cycle & depth guards |
| PDF 1.5+ XRef Streams & Object Streams | `gear-pdf` | Unsupported (safe fallback) | Returns `UnsupportedFeature`; planned via `hayro-syntax` |
| Stream Decompression (`FlateDecode`) | `gear-pdf` | Implemented (`NOT VERIFIED`) | 32 MiB & 100x ratio decompression bomb guards |
| Security Hardening (Encryption, JS, Signatures) | `gear-pdf` | Implemented (`NOT VERIFIED`) | Rejects unauthenticated `/Encrypt`, flags JS, blocks silent signed-PDF edits |
| Explicit `ToUnicode` Text Extraction | `gear-pdf` | Implemented (`NOT VERIFIED`) | Preserves visual coordinates; never guesses unmapped glyphs |
| Safe Incremental Mutations (Rotate/Reorder/Insert/Delete/Annot/Form/Metadata) | `gear-pdf` | Implemented (`NOT VERIFIED`) | Preserves original bytes verbatim + transactional re-parse validation |
| Visual GPU PDF Page Rendering | `ibis-pdf` (legacy) | Active fallback | `gear-pdf` sets `can_native_render = false` until `hayro-interpret` → `gear-render` adapter |


---

## GearFormats 1.0 + GearODF 2.0 Summary (2026-12-13 — `SOURCE_ONLY`, `NOT VERIFIED`)

- Full multi-format capability matrix (`DOCX`/`DOCM`/`DOTX`/`DOTM`, `XLSX`/`XLSM`/`XLTX`/`XLTM`, `PPTX`/`PPTM`/`PPSX`/`PPSM`/`POTX`/`POTM`, `PDF`, `ODS`/`OTS`, `ODT`/`OTT`, `ODP`/`OTP`, `DOC`/`XLS`/`PPT`, `RTF`/`HTML`/`TXT`/`CSV`/`TSV`) recorded in `GEARFORMATS_1_0_GEARODF_2_0_REPORT.md`.
- Content-first signature detection prevents ODS-as-XLSX misrouting; explicit conversion contract blocks unconfirmed or silent lossy conversions.


---

## Final Independence Audit Note (2026-12-13 — `SOURCE_ONLY`, `NOT VERIFIED`)

- Full engine independence vs legacy fallback mapping is consolidated in `GEAROFFICE_FINAL_INDEPENDENCE_AUDIT.md`.
- No legacy compatibility fallbacks were deleted prior to build/test verification; Microsoft Office compatibility remains protected across Word, Excel, PowerPoint, OpenDocument, and PDF.


---

## GearWriter 2.1 + GearRender 1.1 Word Parity Closure (2026-12-13 — `SOURCE_ONLY`, `NOT VERIFIED`)

- Closed structural DOCX serialization gaps (`SplitParagraph`, `MergeParagraph`, `Insert/Delete Paragraph`, `Table Row/Col/Merge/Split`, `SectionProps`, `styles.xml`, `numbering.xml`, `header/footer`), GPU `DrawImage`/`Transform` rendering gaps, and actual vector PDF 1.4 export.
- Native Word backend stays opt-in until compiled and verified against Microsoft Word reference fixtures.


---

## GearSpreadsheet Native 3.1 + GearCalc 2.1 Note (2026-12-13 — `SOURCE_ONLY`, `NOT VERIFIED`)

- Live formula dispatcher expanded with Financial, Statistical, Lookup (`XMATCH`), and Dynamic Array (`SEQUENCE`, `TEXTSPLIT`) functions; PivotTable, Conditional Formatting, Structured Tables, and Native Grid controller added in `gear-spreadsheet`.
- Working ODS scrolling/save and legacy `ibis-office-xlsx` fallback remain untouched until verified.


---

## GearFormats 2.0 + GearODF 2.1 Format & Media Parity (2026-12-13 — `SOURCE_ONLY`, `NOT VERIFIED`)

- ODT/ODP now support native transactional save (`GearODF` 2.1); EMF/WMF, EOT (uncompressed & XOR), OpenXPS/XPS, and RTF/HTML/CSV rich export have clean-room implementations in `gear-formats` 2.0 (`NOT VERIFIED`).
