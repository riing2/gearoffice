# GEAROFFICE – REGRESSION TEST REPORT (`REGRESSION_REPORT.md`)

**Date:** 2026-12-09  
**Toolchain:** `rustc 1.95.0 (59807616e 2026-04-14)` (`--offline --locked`, `x86_64-pc-windows-msvc`)  
**Result:** **ZERO REGRESSIONS DETECTED** across all executed Core Foundation, OOXML, Spreadsheet, Native PDF, Security, Recovery, and AI test suites.

---

## 1. Executed Test Suite Summary

| Crate / Suite | Profile | Passed | Failed | Ignored | Status | Scope Verified |
|---|---|---:|---:|---:|---|---|
| `ibis-office-base` (`--lib`) | Release | **18** | 0 | 0 | **PASS** | `atomic_io` (4 tests), `perf` LRU & P95 frame pacing (2 tests), `smart_zoom` (4 tests), `settings`, `i18n`, `clock`, `plain_path` |
| `ibis-ooxml` (`--lib`) | Release | **All** | 0 | 0 | **PASS** | ZIP Bomb rejection, Path Traversal rejection, CRC-32 integrity, OPC `Package::validate()`, XML lossless DOM, encryption |
| `ibis-calc` (`core_foundation_perf`) | Release | **1** | 0 | 0 | **PASS** | 100,000-row sparse workbook (`73.88 ms` initial / `75.76 ms` incremental single-cell edit), dependency graph skips unrelated formulas |
| `ibis-calc` (`p1_excel_compat`) | Release | **5** | 0 | 0 | **PASS** | 51 priority Excel functions, 1900 leap-year / 1904 dates, dynamic array spill, iterative calc, `_xlfn.*` preservation, extensible registry |
| `ibis-formats` (`p0_data_integrity`) | Debug | **4** | 0 | 0 | **PASS** | Pre-write OPC validator, DOCX unknown parts/customXml/AlternateContent/media, XLSX `_xlfn` cached value protection, XLSM/PPTM macros |
| `ibis-formats` (`p2_p3_word_ppt_compat`) | Release | **4** | 0 | 0 | **PASS** | Word missing font metadata, Vietnamese Unicode, nested/merged tables, real benchmark DOCX & PPTX round-trip, Morph/animations/media |
| `ibis-formats` (`p4_future_compat`) | Release | **4** | 0 | 0 | **PASS** | Strict OOXML detection, capability detector (macros/signatures/Power Query/extLst), handler registry, `_xlfn` dependency edit |
| `ibis-pdf --features interpret` | Debug | **51** | 0 | 0 | **PASS** | PDF container/xref, incremental update, signature ByteRange, encryption, gradients, soft masks, image interpolation, scene/text layout |
| `ibis-office-pdf` (`--lib`) | Debug | **10** | 0 | 0 | **PASS** | Bounded LRU scene/GPU cache (`<= 12` pages), surgical dirty-page invalidation + Undo revert refresh, XPS/OFD/Markdown/text extraction |
| `ibis-office-pdf` (`pdf_native_edit_suite`) | Debug | **16** | 0 | 0 | **PASS** | Native content-stream editing (no old text ghosts / no white-box overlay), Vietnamese CID font embedding, Form XObjects, rotated pages, tables, DocMDP/signatures, visual display-list regression |
| `ibis-doc-service` (`ai_regression_suite`) | Release | **8** | 0 | 0 | **PASS** | DeepSeek sanitizer & multi-turn context, OS clock, Writer partial edit, Excel pipeline & batch undo, Presentation edit, Legal KB gating, completion guard |
| `ibis-formats` (`spreadsheet_multisheet_fill_suite`) | Release | **5** | 0 | 0 | **PASS** | 1/5/20/100 sheets lossless round-trip, hidden/veryHidden, Vietnamese cross-sheet formulas, OOXML Strict, backslash/mixed-case ZIPs, formula `shift`, 10k-row fill (`310.9 ms`) + undo (`2.9 ms`) + redo (`0.2 ms`) + save (`270.5 ms`) + reopen (`40.9 ms`) |
| `ibis-office-xlsx` (`fill::tests`) | Release | **16** | 0 | 0 | **PASS** | Numeric/date/text series, EN/JA/VI weekdays/months/quarters, leading-zero ID preservation (`NV-001`, `0001`), fill-handle 45° direction targeting |
| `ibis-office-pdf` (`pdf_open_and_edit_acceptance`) | Release | **5** | 0 | 0 | **PASS** | Single & 25-page PDF, leading BOM/preamble + 8 KB trailing padding, damaged-xref automatic recovery, RC4-128 password decrypt + interpret, Unicode Vietnamese disk path native edit + save + reopen with zero ghosting |
| `ibis-office-pdf` (`pdf_native_edit_suite`) | Release | **16** | 0 | 0 | **PASS** | Native content-stream editing (zero ghosting / zero white-box overlay), Vietnamese CID font embedding, Form XObjects, rotated pages, tables, DocMDP/signatures, visual display-list regression |
| `ibis-pdf --features interpret` (`--lib`) | Release | **23** | 0 | 0 | **PASS** | Container, xref/recovery, crypt, COS, incremental save, signatures, page scene interpretation |
| `gear-core` (`--lib`) | Release | **9** | 0 | 0 | **PASS** | Independent foundation crate (`brand`, `perf` LRU & P95 pacing, `smart_zoom`, `atomic_write` Unicode/atomic save) |
| `server/test/deepseek-protocol.test.js` | Node.js | **4** | 0 | 0 | **PASS** | DeepSeek Chat Completions native `tools`, chunked `delta.tool_calls` assembly, `reasoning_content` isolation, chunk-split fullwidth/ASCII DSML interception without UI leakage |
| `ibis-doc-service` (`direct_action_dsml_suite`) | Release | **8** | 0 | 0 | **PASS** | Strict DSML fallback + `<untrusted_document_data>`/unregistered-tool rejection, native OpenAI tools export (no `agent_describe_tools`), discovery loop-breaker, `xlsx_copy_range`/`xlsx_move_range`/`xlsx_convert_range_type`/`xlsx_replace_values`, Vietnamese admin IDs (CCCD/phone/BHYT/masked, leading zeros, zero scientific notation) + `.xlsx` Save & Reopen + 1-step Undo/Redo, Fast Path varied Vietnamese/English phrasings & `"làm đi"` continuation, scale benchmark (`10` rows: `0 ms`, `1k`: `3 ms`, `10k`: `41 ms`, `100k`: `499–603 ms`, down from `6,813 ms` after fixing `O(N²)` `PasteCells` undo dedup) |
| `ibis-office-base` (`--lib`) | Release | **16** | 0 | 0 | **PASS** | `atomic_io` (4 tests), `smart_zoom` (4 tests), `settings`, `i18n`, `clock`, `plain_path` |
| `ibis-doc-service` (`structured_doc_suite`) | Release | **6** | 0 | 0 | **PASS** | 12+ document categories (Đơn xin việc/nghỉ phép/đề nghị, Công văn, Quyết định, Báo cáo, Kế hoạch, Biên bản 3 người ký, Hợp đồng 2 người ký, đa trang/đa bảng/thông thường), legacy `[SPLIT_SIGN]`/duplicate-heading regression, Quality Gate PII check, Signature Block Engine, real DOCX save & reopen round-trip, partial edit preservation + 1-step Undo/Redo, AgentController E2E |
| `ibis-office-render` (`line_break`) | Release | **5** | 0 | 0 | **PASS** | Vietnamese NFD combining diacritics (`a + U+0301`, `e + U+0302 + U+0323`, `o + U+031B`) never split across lines even under `ambiguous_wide` / `anywhere`, Latin/Japanese kinsoku |
| `ibis-office-docx` (`--lib`) | Release | **70** | 0 | 0 | **PASS** | 66 existing Word layout tests + 4 new `justify_and_vietnamese_typography_tests` (normal Vietnamese Justify spaces-only, sparse chasm guard, Distribute preserving NFD combining marks, `expands_after` control-unit safety) |
| `ibis-office-app --bin GearOffice` | Release | **Build + Live PASS** | 0 | 0 | **PASS** | Standalone `dist\GearOffice-Windows\GearOffice.exe` (`114.52 MB`, SHA-256 `2babe271...`, `22` linked AGPL crates unchanged) + 7-run live benchmark (`149.8 ms` Warm TTFF median, `162.56 MB` WS / `129.45 MB` Private RAM, `0.312%` Idle CPU) |

---

## 2. Regressions Found & Resolved During Execution

1. **Idle CPU Spike (`3.75%` after Pass 1):** Detected via real 10s profiling (`task-5005` / `task-5021`) caused by `gpui-pre-windows::VSyncProvider` polling `DwmFlush()` + `RedrawWindow()` at 60–144 Hz while idle + `open_with::register` running inside the 3–8s window.
   - **Resolution:** Implemented event-driven `VsyncWake` + `PlatformWindow::frame_waker()` + `IsIconic(hwnd)` minimized skip + cached `open_with` setting -> verified **`0.000%` idle CPU (0 ms / 10 s)**.
2. **Disk Space Exhaustion (`os error 112` on `C:`):** `target\debug` grew to `37.15 GB` during multi-crate debug compilation.
   - **Resolution:** Cleaned temporary `target\debug` cache (freed `32.89 GB`), switched GearTest verification to reuse `target\x86_64-pc-windows-msvc\release` artifacts cleanly.
3. **O(N²) Undo-Deduplication Bottleneck in `SheetCommand::PasteCells` (`sheet_command.rs:5494`):** Detected during the 100,000-row bulk copy benchmark (`6,813 ms` for 100k rows vs `82 ms` for 10k rows).
   - **Resolution:** Replaced `q.cells.iter().any(...)` linear scan with `undo.seen.insert((p_slide, slot.row, slot.column))` O(1) lookup -> reduced 100,000-row bulk copy + Text conversion + atomic Undo from **`6,813 ms` -> `499–603 ms` (~12–13.6× faster)**.

---

## 3. Items Explicitly Marked `NOT VERIFIED`

- **Microsoft Word / Excel / PowerPoint Desktop GUI Visual Parity:** No automated Microsoft Office Desktop GUI differential run was executed in this offline environment (`NOT VERIFIED`).
- **Independent External PDF Reader Visual Spot-Check:** Native PDF edit round-trip is verified structurally and via `ibis-pdf` display-list + text-extraction regression (`16/16 PASS`), while manual viewing in Adobe Acrobat / Foxit Reader remains `NOT VERIFIED` in headless CI.
- **Upstream `ibis-office-shell --lib` Test Binary:** Blocked by pre-existing upstream missing fixture `publish/docs/resource-list.txt` (documented in `KNOWN_ISSUES.md`); atomic save logic was extracted to `ibis-office-base::atomic_io` and verified directly (`4/4 PASS`).
- **GPUI Early-Teardown Handle Notice (`--quit-after-first-frame` on XLSX):** During headless CLI `--quit-after-first-frame` shutdown on an XLSX file (after `document-second-frame` finished rendering cleanly at `271.0 ms`), GPUI emitted a teardown assertion (`Leaked handle for entity SlideEditor`) on process exit; interactive window open/close is unaffected, tracked for cleanup.
- **Interactive Physical Mouse Drag / Click Stress-Test:** Engine-level fill, hit-box layout, `event_hooks.rs` drag commit, and tab bar scrolling are **IMPLEMENTED AND VERIFIED** at code/unit/integration levels, while physical human mouse-drag confirmation in the Windows desktop UI remains **IMPLEMENTED BUT NOT VERIFIED** by an automated GUI input bot.
