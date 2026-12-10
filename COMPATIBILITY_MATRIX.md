# GEAROFFICE – OFFICE & DOCUMENT COMPATIBILITY MATRIX (`COMPATIBILITY_MATRIX.md`)

**Date:** 2026-12-09  
**Architecture:** Single unified All-in-One native Rust + GPUI desktop application (`GearOffice.exe`)

| Format | Extension(s) | Read | Edit | Lossless Save / Round-Trip | Status | Notes & Evidence |
|---|---|---|---|---|---|---|
| **Word OOXML** | `.docx`, `.docm`, `.dotx`, `.dotm` | Yes | Yes | Yes (macros, customXml, unknown parts, fonts preserved) | **IMPLEMENTED AND VERIFIED** | `p0_data_integrity`, `p2_p3_word_ppt_compat`, `p4_future_compat`, `ai_regression_suite` PASS |
| **Excel OOXML (Transitional & Strict)** | `.xlsx`, `.xlsm`, `.xltx`, `.xltm` | Yes | Yes | Yes (multi-sheet 1–100+, hidden/veryHidden, formulas, `_xlfn`, macros preserved) | **IMPLEMENTED AND VERIFIED** | `spreadsheet_multisheet_fill_suite` 5/5 PASS, `p1_excel_compat` 5/5 PASS, `core_foundation_perf` PASS |
| **PowerPoint OOXML** | `.pptx`, `.pptm`, `.ppsx`, `.ppsm`, `.potx`, `.potm` | Yes | Yes | Yes (slides, layouts, animations, Morph, media preserved) | **IMPLEMENTED AND VERIFIED** | `p2_p3_word_ppt_compat`, `ai_regression_suite` PASS |
| **PDF (ISO 32000-1 / 32000-2)** | `.pdf` | Yes | Yes (Native manual editing) | Yes (Incremental & Strict signature policy, zero white-box cover) | **IMPLEMENTED AND VERIFIED** | `pdf_open_and_edit_acceptance` 5/5 PASS, `pdf_native_edit_suite` 16/16 PASS, `ibis-pdf` 23/23 PASS, live `GearOffice.exe` open `189.7 ms` |
| **OpenDocument** | `.odt`, `.ods`, `.odp` | Yes | Yes | Saves as OOXML / ODF export | **PARTIAL** | Reader & conversion in `ibis-odf`; full ODF round-trip not audited against LibreOffice GUI |
| **Legacy Office Binary** | `.doc`, `.xls`, `.ppt` | Yes (best-effort) | Converts to OOXML on save | `.xls` write supported; `.doc`/`.ppt` save as `.docx`/`.pptx` | **PARTIAL** | Legacy binary parser exists; complex legacy files need wider corpus testing |
| **Excel Binary** | `.xlsb` | No | No | No | **NOT IMPLEMENTED** | Not claimed |
| **CSV / TSV / Markdown / RTF / TXT** | `.csv`, `.tsv`, `.md`, `.rtf`, `.txt` | Yes | Yes | Yes (progressive CSV streaming for large files) | **IMPLEMENTED AND VERIFIED** | Progressive reader + `read_file` dispatch |
| **VBA Macros Execution** | `.docm`, `.xlsm`, `.pptm` | Preserved (`vbaProject.bin`) | No execution | Preserved losslessly | **PARTIAL** | Safe preservation verified; sandboxed VBA runtime **NOT IMPLEMENTED** |
| **Microsoft Office 2024 / 365 Desktop GUI Pixel Parity** | All | — | — | — | **NOT VERIFIED** | No automated MS Office GUI pixel-diff harness executed in this offline environment |
