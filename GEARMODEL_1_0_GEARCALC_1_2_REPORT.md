# GEARMODEL 1.0 + GEARCALC 1.2 – TECHNICAL VERIFICATION REPORT

**Date:** 2026-12-13  
**Repository:** `https://github.com/riing2/gearoffice`  
**Baseline Commit:** `8ada1f2e660e2fdca91dfc1ac562e48426e7e0ea` *(preserving the verified streaming ODS Sheet 3 OOM fix in `crates/ibis-odf/src/ods_stream.rs`)*  
**Toolchain & Profile:** `cargo +1.95.0 --locked --offline --release --target x86_64-pc-windows-msvc`  

---

## 1. Executive Summary

This milestone advances GearOffice along three simultaneous tracks without regressing Microsoft Word, Spreadsheet, Presentation, PDF, or GearAI:

1. **P0 Data Integrity & Calculation Accuracy Fixes:**
   - Replaced lossy boolean/string formula cache patching with strongly typed **`FormulaCache`** (`Missing | Stale | Pending | Number | Text | EmptyString | Boolean | Error`) and **`CellPatchValue::TypedFormula`** in `crates/gear-spreadsheet`.
   - Fixed a real OOXML ECMA-376 bug caught by the new regression suite: `patch.rs` now strips any leading `=` when serializing `<f>...</f>`, emits exact `t="b"` / `t="e"` / `t="str"`, and omits `<v>` for `Missing | Stale | Pending` (never emitting fake `<v>0</v>`).
   - Replaced floating-point tolerance `(a - b).abs() < 1e-12` in `crates/ibis-office-shell/src/native_sheet.rs` with exact bit-level comparison (`a.to_bits() == b.to_bits()`), so legitimate small numeric edits are never skipped on Save.
   - Added `NA()`, strict dimension & `match_mode`/`search_mode` validation (`#VALUE!` on invalid modes), and **true $O(\log N)$ binary search** for `XLOOKUP(..., search_mode = 2 | -2)` in `crates/gear-calc`.

2. **GearCalc 1.2 Live Cross-Sheet `CalculationSession`:**
   - Implemented per-workbook stateful `CalculationSession` (`crates/gear-calc/src/session.rs`) with `ast_cache`, range-aware `DependencyGraph`, `WaveDataSource` (single-pass topological evaluation across `Sheet1 -> Sheet2 -> Sheet3`), Tarjan SCC `cycle_nodes` vs `downstream_blocked`, revision-stamped `CacheEntryState`, and `CalcMode::Automatic | Manual`.
   - Wired `CalculationSession` into `NativeWorkbookSession` in `crates/ibis-office-shell/src/native_sheet.rs` for live cross-sheet recalculation writing typed `FormulaCache`.

3. **Independent Document Model Foundation (`gear-model-primitives` 1.0 + `gear-writer-model` 1.0):**
   - Created `crates/gear-model-primitives` (exact checked `Emu`, `Twip`, `HalfPoint`, `SizeEmu`, `RectEmu`, `RgbColor`, `ColorSpec`, `DocumentId`, `StableNodeId`, `ResourceId`, `RevisionId` — **only 1 dep: `gear-core`**, **0 `ibis-*`**).
   - Created `crates/gear-writer-model` (flow-based `WriterDocument`, `SectionProps`, `Paragraph`, `Run`, `WordTable` with nested tables / `gridSpan` / `vMerge`, `WordStyleSheet` with `basedOn` cascade + cycle guard, OPC-resolved DOCX reader, and lossless targeted paragraph patcher via `gear-ooxml::StreamingPackageWriter` — **0 `ibis-*`**).
   - Verified byte-for-byte preservation of `word/vbaProject.bin`, `customXml/item1.xml`, `word/styles.xml`, tables, and section geometry on a Vietnamese administrative `.docm` fixture (A4, `Times New Roman`, `Justify`, `firstLine` indent).

---

## 2. Dependency Isolation Proof (`cargo tree`)

Verified via `cargo +1.95.0 tree -p gear-model-primitives -p gear-writer-model -p gear-calc -p gear-spreadsheet -p gear-ooxml --target x86_64-pc-windows-msvc --offline`:

| Independent Crate | Direct Dependencies | Transitive `ibis-*` Dependencies | Status |
|---|---|---:|---|
| `gear-model-primitives` | `gear-core` | **0** | **VERIFIED INDEPENDENT** |
| `gear-writer-model` | `gear-core`, `gear-model-primitives`, `gear-ooxml` | **0** | **VERIFIED INDEPENDENT** |
| `gear-calc` | `gear-core` | **0** | **VERIFIED INDEPENDENT** |
| `gear-spreadsheet` | `gear-core`, `gear-ooxml` | **0** | **VERIFIED INDEPENDENT** |
| `gear-ooxml` | `gear-core`, `crc32fast`, `flate2` (`zlib-rs`) | **0** | **VERIFIED INDEPENDENT** |

Total independent GearOffice workspace crates: **7** (`gear-core`, `gear-ai`, `gear-ooxml`, `gear-spreadsheet`, `gear-calc`, `gear-model-primitives`, `gear-writer-model`).  
`GearOffice.exe` still links 22 `AGPL-3.0-only` crates; `LICENSE`, `NOTICE`, and copyright headers remain 100% preserved.

---

## 3. Verified Release Test & Benchmark Results

All tests executed in **Release mode** (`--locked --offline --release --target x86_64-pc-windows-msvc`):

| Gate / Suite | Command | Result | Key Measured Metrics |
|---|---|---|---|
| **Independent `gear-ooxml`** | `-p gear-ooxml` | **4/4 PASS** (0.04s) | CRC32, ZIP bomb, namespace collision, OPC streaming save |
| **Independent `gear-spreadsheet`** | `-p gear-spreadsheet` | **6/6 PASS** (0.20s) | Dense 100k load = `77.24 ms`, 10k random lookups = `10.579 ms`, 50-row viewport @ 99,900 = `0.0133 ms`, Typed `FormulaCache` OOXML round-trip PASS |
| **Independent `gear-calc` 1.2** | `-p gear-calc` | **4/4 PASS** (0.06s) | Sparse `SUM(A:A)+COUNTBLANK(1M)` = `0.0211 ms`, Dense 100k `SUMIF` = `38.28 ms`, 3-sheet live `CalculationSession`, `NA()`, Binary `XLOOKUP` (`2`/`-2`) PASS |
| **Independent `gear-writer-model` + `gear-model-primitives`** | `-p gear-writer-model` | **3/3 PASS** (0.04s) | Exact EMU/Twip/HalfPoint, `basedOn` style cascade + cycle guard, Vietnamese `.docm` lossless paragraph patch (`vbaProject.bin` + `customXml` byte-identical) |
| **Gate 5 – Word Regression (`ibis-office-docx`)** | `-p ibis-office-docx --lib` | **70/70 PASS** (0.01s) | Zero regression across flow layout, Vietnamese typography, Justify/Distribute, tables, fonts, fields |
| **Gate 6 – Production `GearOffice.exe` Check** | `cargo check --release -p ibis-office-shell -p ibis-office-app --bin GearOffice` | **PASS** (exit 0, 1m 46s) | `NativeWorkbookSession` + `CalculationSession` + `FormulaCache` + exact `to_bits()` compile cleanly |

---

## 4. Honest Verification Boundaries (`NOT VERIFIED`)

- **Interactive GPUI GUI Frame Rate / Live Window Clicks:** `NOT VERIFIED` in this headless CLI session (requires manual GUI launch of `GearOffice.exe`).
- **OS Private Bytes / Working Set under Live GUI:** `NOT VERIFIED` in this session.
- **External Microsoft Word / Excel Desktop Interoperability Comparison:** `NOT VERIFIED` (no automated COM/Office interop comparison was run against Microsoft Word/Excel 2024 in this turn).
- **Full `GearWriter` Layout & Rendering Cutover:** `gear-writer-model` 1.0 delivers the independent model + lossless DOCX vertical slice; production DOCX rendering/editing remains on the verified `ibis-office-docx` path (70/70 PASS) until layout/render cutover in a future milestone.
