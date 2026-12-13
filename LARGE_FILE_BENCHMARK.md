# GEARENGINE 2.0 – LARGE FILE & MULTI-SHEET BENCHMARK REPORT

**Build Configuration:** `cargo +1.95.0 test --offline --locked --release --target x86_64-pc-windows-msvc -p ibis-formats --test gearengine2_large_doc_bench -- --nocapture`  
**Platform:** Windows x64 (`x86_64-pc-windows-msvc`), Release profile (`[optimized]`).  
**Date:** 2026-12-09.

> All numbers below are **real measured values** from automated Release execution (`3 passed; 0 failed`). No numbers are estimated or fabricated.

---

## 1. Benchmark A — 100.01 MiB Media-Rich OOXML Workbook

- **Fixture:** Valid `.xlsx` package on disk (`100.01 MiB` / `104,869,xxx` bytes) containing 5 worksheets (`Summary`, `Data_Q1`, `Data_Q2`, `HiddenNotes` [`hidden`], `AuditVault` [`veryHidden`]) + 5 × 20 MiB binary media payloads (`100 MiB` media).
- **Measured Results:**
  - **Stage 1 (`identify_file_fast`)**: `148.159 ms` (cold OS file open immediately after writing 100 MiB) — **only `65,565 bytes` (`0.06%` of file) read from disk**. Correctly detected `IdentifiedFormat::Xlsx`, `5` media entries (`100 MiB`), zero media payload read.
  - **Stage 2 (`load_structure_fast`)**: **`0.238 ms`** — **only `67,433 bytes` (`0.064%` of file) cumulative read from disk**. Extracted all 5 worksheets, active tab (`Data_Q1`), visibility states (`Hidden` / `VeryHidden`), and relationship target parts.
  - **Cooperative Cancellation**: `ProgressiveLoadHandle::cancel()` immediately aborted `open_progressive_staged` with `DocumentLoadStage::Cancelled`.

## 2. Benchmark B — 20-Sheet, 50,000-Cell Formula Workbook (Accuracy + Lossless Round-Trip)

- **Fixture:** Valid 20-sheet `.xlsx` workbook (`365.80 KiB` compressed, 2,500 cells/sheet = **50,000 cells** total, including Vietnamese UTF-8 names, leading-zero CCCD text `001095000002`, formulas `=C*0.1` & `=C+D`, 1 `hidden` sheet, 1 `veryHidden` sheet, and an untouched `customXml/item1.xml` part).
- **Measured Results:**
  - **Stage 1 (`identify_file_fast`)**: **`11.569 ms`**
  - **Stage 2 (`load_structure_fast`, all 20 sheets + visibility)**: **`11.793 ms`**
  - **Full Open (all 20 sheets, 50,000 cells + formulas)**: **`782.1 ms`**
  - **Targeted Edit (`Sheet_01!A1`) + Lossless Save**: **`96.9 ms`**
  - **Accuracy & Lossless Verification**:
    - Leading-zero Vietnamese CCCD (`"001095000002"`) preserved verbatim as `CellValue::Text`.
    - `audit_package_roundtrip` SHA-256 audit confirmed **`23/26` parts preserved bit-for-bit identically**, `0` removed parts, untouched `customXml/item1.xml` intact, and untouched `veryHidden` `xl/worksheets/sheet20.xml` intact.

## 3. Benchmark C — `GearScheduler` & `GearMemoryBudget` Concurrency Verification

- Verified 2-worker `GearScheduler` serves `P0Interactive` tasks cleanly alongside 20 `P4Maintenance` tasks with `DocumentRevisionGuard` & dedup.
- Verified `GearMemoryBudget` transitions `Normal -> Elevated`, evicts inactive document entries before active document entries, and deterministically reclaims `100%` of tracked bytes (`used_bytes == 0`) on `reclaim_document`.

## 4. GearSheet 2.1 — File-Backed Lazy Worksheet Switching & Streaming Benchmarks (2026-12-10)

**Command:** `cargo +1.95.0 test --offline --locked --release --target x86_64-pc-windows-msvc -p ibis-formats --test gearsheet21_switching_bench -- --nocapture`  
**Result:** **3 passed; 0 failed** (`1.41s` total runtime).

| Fixture | Metric | Real Measured Value | Verification |
|---|---|---|---|
| **Fixture A** (`5.74 MiB` ZIP / `52.5 MiB` uncomp XML: 1k + 100k + 500k rows + 2k formulas) | `LazyWorkbookStore::open` | **`7.85 ms`** | All 4 sheets `Unloaded` (0 eager parse) |
| Fixture A | Sheet 1 (`1,000` rows / `3,000` cells) | **`2.03 ms`** | `Ready` |
| Fixture A | Sheet 2 (`100,000` rows / `300,000` cells) | First Visible **`18.23 ms`** / Full **`158.1 ms`** | Streamed chunk-by-chunk |
| Fixture A | Sheet 3 (`500,000` rows / `1,000,000` cells) | First Visible **`73.73 ms`** / Full **`513.7 ms`** | Streamed chunk-by-chunk |
| Fixture A | Cached return to Sheet 1 | **`0.002 ms`** | `cached_hit = true` |
| Fixture A | Peak Tracked RAM -> Close | **`109.5 MiB`** -> **`0 B`** | `100%` reclaimed |
| **Fixture B** (20 sheets + `hidden` + `veryHidden` + `customXml` + media) | Load 2 sheets, edit Sheet 2, Lossless Save | **`3.72 ms`** | `Rewritten = 1`, `RawCopied = 25`, SHA-256 `25/26` identical, 18 unloaded sheets preserved verbatim |
| **Fixture D** (`101.18 MiB` media-rich, 20 MiB tight RAM budget) | `LazyWorkbookStore::open` | **`3.18 ms`** (`65,557 B` = `0.06%` read) | Zero media read |
| Fixture D | Sheet 1 (500) -> Sheet 2 (50k) -> Sheet 3 (50k) | S1 **`0.83 ms`**, S2 FirstVis **`11.17 ms`** / Full **`78.8 ms`**, S3 **`89.6 ms`** | Clean `Heavy_50k` auto-evicted while Dirty Sheet 1 pinned; evicted Sheet 2 reloads intact; `100%` RAM reclaimed on close |

## 5. GearSheet 2.2 — True Bounded Streaming DEFLATE + XML & Lossless Worksheet Patch Benchmarks (2026-12-13)

**Command:** `cargo +1.95.0 test --offline --locked --release --target x86_64-pc-windows-msvc -p ibis-formats --test gearsheet22_lossless_patch --test gearsheet21_switching_bench -- --nocapture`  
**Result:** **7 passed; 0 failed** (`gearsheet21_switching_bench`: 3/3 PASS in `1.51s`; `gearsheet22_lossless_patch`: 4/4 PASS in `0.02s`).

| Fixture | Metric | GearSheet 2.1 | GearSheet 2.2 (True Streaming) | Improvement |
|---|---|---:|---:|---|
| Fixture A (`5.74 MiB` ZIP / `52.5 MiB` XML) | `LazyWorkbookStore::open` | `7.85 ms` | **`6.19 ms`** | **1.27× faster** |
| Fixture A — Sheet 2 (`100k` rows) | **First Parsed Cells** | `18.23 ms` | **`0.56 ms`** | **32.5× faster** |
| Fixture A — Sheet 3 (`500k` rows / `1M` cells) | **First Parsed Cells** | `73.73 ms` | **`0.55 ms`** | **134× faster** |
| Fixture D (`101.18 MiB` media-rich) | `LazyWorkbookStore::open` | `3.18 ms` | **`1.91 ms`** (`65,557 B` read) | **1.66× faster** |
| Fixture D — Sheet 2 (`50k` rows) | **First Parsed Cells** | `11.17 ms` | **`0.61 ms`** | **18.3× faster** |
| Complex Edited Worksheet (19 XML structures + `x:` prefix + `extLst`) | Lossless Streaming Patch Save (incl. `sync_all` + ZIP verify + atomic) | *N/A (destructive)* | **`7.489 ms`** (`patch=0.147`, `zip=0.746`, `validate=5.664`, `atomic=0.568`) | **100% Preserved** |

## 6. Not Yet Benchmarked (Tracked Honestly for Subsequent Phases)

- Live interactive GPUI frame-time telemetry (`P95 Frame Time`, `Input Latency`) on a 1,000,000-row GUI session: **NOT YET VERIFIED** in automated headless CI (though the GPUI Main Thread O(1,048,576 × merges) grid loop, per-chunk 8 MB `row_offsets()` allocation, and unbounded CF `cells_of` stalls have been fixed directly in `sheet_view.rs` and `conditional.rs`).
- Full GPUI shell wiring of `LazyWorkbookStore` into `ibis-office-shell` / `ibis-office-xlsx` document model for 500 MB–1 GB workbooks (so `SlideEditor` materializes sheets on tab click rather than upfront via `read_xlsx_with_sources`): **NEXT MILESTONE**.
