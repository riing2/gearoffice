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
