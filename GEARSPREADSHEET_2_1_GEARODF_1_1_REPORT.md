# GEARSPREADSHEET 2.1 + GEARODF 1.1 – TECHNICAL VERIFICATION REPORT

**Date:** 2026-12-13  
**Repository:** `https://github.com/riing2/gearoffice`  
**Baseline Commit:** `9e704f19b77f51f5257094bd99473a80b3249899`  
**Toolchain & Profile:** `cargo +1.95.0 --locked --offline --release --target x86_64-pc-windows-msvc`  
**Actual Built Release Binary:** `target/x86_64-pc-windows-msvc/release/GearOffice.exe` (`121,691,136 bytes` / `116.05 MiB`, built `2026-12-13 13:06:45`)

---

## 1. P0 Fixes Implemented & Verified

### 1.1 True Streaming, Transactional, Pre-Replacement-Validated ODS Save (`crates/gear-odf/src/writer.rs`)
- **Removed monolithic RAM buffers:** Eliminated full `patched_content: Vec<u8>` and full `out_zip: Vec<u8>`. Now streams patched `content.xml` directly through `StreamingDeflateCrcWriter` (`DeflateEncoder` + running `crc32fast::Hasher`) into a unique sibling temp `.ods` file on disk (`BufWriter<File>`).
- **ODF Packaging Spec:** `mimetype` is written as **entry 0, UNCOMPRESSED (STORED, method 0)**; untouched ZIP entries (`styles.xml`, `META-INF/manifest.xml`, media, custom XML) are copied verbatim.
- **Out-of-Range Row Append:** Edits whose row exceeds the last existing `<table:table-row>` are now appended cleanly before `</table:table>` using compressed `table:number-rows-repeated` empty filler — never silently dropped!
- **Pre-Replacement Validation Gate (P0):**
  1. Verifies `patched_cells == expected_unique_edits` (mutation completeness check!).
  2. Opens staged `tmp_ods` via `OdfPackage::open`, verifies `mimetype` entry 0 method 0, and stream-validates `content.xml` CRC32 + XML well-formedness (ZERO DOM!).
  3. Verifies `SourceFileStamp` conflict check when saving in-place (aborts if external modification occurred mid-save!).
  4. **ONLY THEN** performs atomic replacement; on ANY failure, deletes `tmp_ods` and leaves the original `.ods` **100% byte-for-byte untouched**.

### 1.2 Eliminated Full Worksheet Projection in `native_sheet.rs` (§3 & §5)
- Removed ALL full-worksheet `query_sheet_viewport(idx, 0, max_r, 0, max_c)` and `query_viewport_rows(idx, 0, max_r)` calls from `try_open_native_ods`, `try_open_native_xlsx`, `materialize_native_sheet_session_background`, `materialize_native_sheet_background`, `save_native_ods_session`, and `sync_and_recalc_native_session`.
- Native open and tab activation now project **ONLY a bounded viewport window** (`NATIVE_VIEWPORT_WINDOW_ROWS = 512`, `NATIVE_VIEWPORT_WINDOW_COLS = 64`) and cap `Sheet.rows` / `Sheet.columns` allocations (never allocating 1,048,576-element height vectors).
- Added `projected_windows: Mutex<HashMap<usize, (u32, u32, u32, u32)>>` to `NativeWorkbookSession`: Save deletion detection is strictly bounded to the sheet's active projected window — cells outside the visible viewport window (e.g. row 20,000 or 45,916) can **NEVER** be inferred as deleted!
- Added `refresh_native_viewport_window(session, sheet_idx, r0, r1, c0, c1)` for `< 1 ms` viewport sliding on scroll.
- Initial active sheet selection uses `NativeWorkbookRuntime::first_visible_sheet_index()`, never auto-selecting hidden worksheets.

### 1.3 Unified `NativeWorkbookRuntime`, Bidirectional OpenFormula & `GearCalc` Bridge (§§4, 9, 10)
- Added neutral `NativeWorkbookRuntime` trait in `crates/gear-spreadsheet/src/runtime.rs`, implemented by BOTH `GearWorkbook` (OOXML) and `OdfWorkbook` (ODF) with **ZERO circular dependencies**.
- Added `translate_a1_to_openformula` in `crates/gear-odf/src/formula.rs` (bidirectional quote-aware `A1 <-> OpenFormula`, preserving semicolons inside `"..."`, `$A$1` anchors, and Vietnamese quoted sheet names `'Dữ liệu gốc'!$A$1:$A$100` <-> `['Dữ liệu gốc'.$A$1:.$A$100]`).
- Added `OdfWorkbookCalcBridge` implementing `gear_calc::EvalDataSource` directly over `OdfWorkbook`.

---

## 2. Verified Release Test & Benchmark Results

All tests executed in **Release mode** (`cargo +1.95.0 test --locked --offline --release --target x86_64-pc-windows-msvc`):

| Suite / Gate | Result | Verified Metrics |
|---|---|---|
| **`gear-odf` 1.1 (`gear_odf_suite`)** | **3/3 PASS** (`2.55 s`) | Synthetic 3-sheet ODS (59 / 261 / 45,917 rows, **508,927 populated cells**, 1,002,659 trailing empty rows, `54.17 MB` `content.xml`, `2.72 MB` ZIP): **`open = 283.4 ms`**, **`3× viewport = 0.176 ms`**, **`streaming transactional save = 1,909.6 ms`** (disk-streaming DEFLATE + pre-replace CRC32/XML validation + `sync_all()` + atomic replace). Plus: 5,000×512 repeated spans, 120-space `<text:s/>`, failed mutation abort leaves original byte-identical, external conflict abort, out-of-range row 10,000 append, hidden-sheet skip, bidirectional OpenFormula round-trip. |
| **`gear-spreadsheet` 2.1** | **6/6 PASS** (`0.23 s`) | `Dense100k_load = 84.27 ms`, `10k_random_lookups = 11.511 ms`, `viewport_50rows_at_99900 = 0.0227 ms`, `evicted=["Dense100k"]`, Typed `FormulaCache` OOXML round-trip. |
| **`gear-calc` 1.2** | **4/4 PASS** (`0.07 s`) | `SUM(A:A)+COUNTBLANK(1M) = 0.0246 ms`, `Dense 100k SUMIF = 41.07 ms`, 3-sheet live `CalculationSession`, `NA()`, binary `XLOOKUP`. |
| **`gear-ooxml` 1.1** | **4/4 PASS** (`0.03 s`) | CRC32, ZIP bomb, namespace collision, OPC streaming save. |
| **`gear-writer-model` 1.0 + `gear-model-primitives` 1.0** | **3/3 PASS** (`0.01 s`) | Exact EMU/Twip/HalfPoint, `basedOn` style cascade + cycle guard, Vietnamese `.docm` lossless paragraph patch. |
| **Microsoft Word Regression (`ibis-office-docx --lib`)** | **70/70 PASS** (`0.01 s`) | Zero regression across flow layout, Vietnamese typography, Justify/Distribute, tables, fonts, fields. |
| **Actual Release `GearOffice.exe` Build** | **PASS** (exit 0, `10m 33s`) | `target/x86_64-pc-windows-msvc/release/GearOffice.exe` (`121,691,136 bytes`). |

---

## 3. Honest Capability Status & Remaining Limitations

| Area | Status | Notes |
|---|---|---|
| Streaming transactional ODS save with pre-replace validation & conflict guard | **IMPLEMENTED AND VERIFIED** | Verified byte-identical original on error & conflict |
| Bounded native viewport projection (eliminating full `0..max_r` projection on open/tab-switch) | **IMPLEMENTED AND VERIFIED** | `NATIVE_VIEWPORT_WINDOW_ROWS = 512`, viewport-bounded deletion guard |
| Unified `NativeWorkbookRuntime` + Bidirectional OpenFormula + `OdfWorkbookCalcBridge` | **IMPLEMENTED AND VERIFIED** | Zero circular dependencies, zero `ibis-*` in `gear-odf`/`gear-spreadsheet`/`gear-calc` |
| Automatic GPUI scroll-bar trigger calling `refresh_native_viewport_window` inside `ibis-office-xlsx/src/sheet_view.rs` | **PARTIAL** | `refresh_native_viewport_window` API is implemented and compiled in `ibis-office-shell`, while live scroll-triggered window sliding inside `sheet_view.rs` still requires wiring the scroll callback from `sheet_view.rs` to `SlideEditor` |
| Interactive GUI 60 Hz P95 frame time, live scroll to row 45,917, and OS Private Bytes on `GearOffice.exe` | **NOT VERIFIED** | Headless CLI session cannot drive interactive Windows GUI; run `target\x86_64-pc-windows-msvc\release\GearOffice.exe` locally to verify on a copy of the user's `.ods` file |
| External Microsoft Word / Excel / LibreOffice visual comparison | **NOT VERIFIED** | No external Office interop executed in this turn |

### Remaining Legacy Crates & Licensing
- Independent GearOffice workspace crates: **8** (`gear-core`, `gear-ai`, `gear-ooxml`, `gear-odf`, `gear-spreadsheet`, `gear-calc`, `gear-model-primitives`, `gear-writer-model` — all **0 `ibis-*`** dependencies).
- `ibis-odf` remains for ODT/ODP and encrypted ODS fallback. `LICENSE`, `NOTICE`, and upstream copyright headers remain 100% preserved.
