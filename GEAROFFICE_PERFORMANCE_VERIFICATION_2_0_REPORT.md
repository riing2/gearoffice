# GEAROFFICE PERFORMANCE VERIFICATION 2.0 REPORT
## Actual Release GUI Benchmark, GearCalc Regression Elimination & Honest Production Audit

**Date:** 2026-12-13  
**Repository:** `https://github.com/riing2/gearoffice`  
**Baseline Commit (`HEAD`):** `367b2ee6b39ad1f4a42c9107df0ed6c93941cfed`  
**Working Tree Changes Included in Verified Build:**
- `crates/gear-calc/src/coercion.rs` (`CmpOp`, `CompiledCriteria::compile`)
- `crates/gear-calc/src/evaluator.rs` (pre-compiled criteria in `COUNTIF`, `SUMIF`, `AVERAGEIF`)

---

## 1. Test Environment & Toolchain

| Parameter | Verified Value |
|---|---|
| **OS** | Microsoft Windows 11 Home (`10.0.26300`) |
| **CPU** | Intel(R) Core(TM) Ultra 5 225H (14 cores / 14 logical processors) |
| **System RAM** | 31.4 GB |
| **Rust Toolchain** | `rustc 1.95.0 (59807616e 2026-04-14)` (`cargo +1.95.0`) |
| **Profile** | `--release` (LTO / optimizations per workspace `Cargo.toml`) |
| **Microsoft Word Installed** | Yes (`WINWORD.EXE` present) |
| **Microsoft Excel Installed** | Yes (`EXCEL.EXE` present) |
| **LibreOffice Installed** | No |

---

## 2. GearCalc Regression Investigation & Fix

### 2.1 Root Cause Analysis
Two compounding causes produced the regression observed in `GEAROFFICE_VERIFICATION_BENCHMARK_REPORT.md` (`SUM+COUNTBLANK`: `0.0246 ms → 0.1522 ms`; `Dense 100k SUMIF`: `41.07 ms → 54.49 ms`):

1. **Hot-Loop Per-Row Criteria Re-Parsing (`crates/gear-calc/src/coercion.rs` & `evaluator.rs`):**
   `matches_criteria(&val, &crit)` was called inside the row iteration loop of `SUMIF`, `COUNTIF`, and `AVERAGEIF`. On every single cell (100,000 times per `Dense 100k SUMIF`), it ran 6× `strip_prefix` checks, parsed `rest.trim().parse::<f64>()`, and allocated lowercase strings via `to_lowercase()`.
2. **Measurement Contention in Previous Report:**
   The previous `0.1522 ms` and `54.49 ms` numbers were collected while 15 `--release` test binaries ran concurrently on the same machine, inflating wall-clock timings.

### 2.2 Fix Implemented (Zero Compatibility Trade-offs)
- Added `CmpOp` and `CompiledCriteria::compile(&crit)` in `crates/gear-calc/src/coercion.rs` to parse operator prefix, numeric threshold, and case-folded/wildcard pattern **once per formula evaluation** instead of once per row.
- Wired `CompiledCriteria::compile` into `COUNTIF`, `SUMIF`, and `AVERAGEIF` in `crates/gear-calc/src/evaluator.rs`.
- Zero hardcoded benchmark outputs; full Excel coercion, numeric comparison, and wildcard (`*`, `?`, `~`) semantics preserved. All 4/4 `gear_calc_accuracy_lab` tests pass.

### 2.3 Before vs. After (5 Consecutive Isolated `--release` Runs)

Command: `cargo +1.95.0 test --release -p gear-calc --test gear_calc_accuracy_lab -- --nocapture`

| Benchmark | Prior Baseline (`GearCalc 1.1`) | Regression (`Verification 1.0`, concurrent) | Run 1 | Run 2 | Run 3 | Run 4 | Run 5 | **New Median** | **New Min** | Speedup vs. Baseline |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `SUM(A:A)+COUNTBLANK(1M)` | `0.0246 ms` | `0.1522 ms` | `0.0541 ms` | `0.0207 ms` | `0.0175 ms` | `0.0114 ms` | `0.0069 ms` | **`0.0175 ms`** | `0.0069 ms` | **1.41× faster** |
| `Dense 100k SUMIF` | `41.07 ms` | `54.49 ms` | `20.74 ms` | `20.65 ms` | `18.27 ms` | `17.86 ms` | `18.89 ms` | **`18.89 ms`** | `17.86 ms` | **2.17× faster** |

---

## 3. Actual Release Executable (`GearOffice.exe`)

| Property | Verified Value |
|---|---|
| **Build Command** | `cargo +1.95.0 build --release -p ibis-office-app --bin GearOffice` |
| **Exit Code** | `0` (`PASS`) |
| **Build Duration** | `539.88 s` (`8m 59s`) |
| **Output Binary** | `target\release\GearOffice.exe` |
| **Binary Size** | `122,736,640 bytes` (`117.05 MB`) |
| **SHA-256** | `CFED1BBAD3C468CC7E589099896437EE89568CA4FF905E6FCF3F3E0B998F1F9F` |
| **Git Commit** | `367b2ee6b39ad1f4a42c9107df0ed6c93941cfed` (+ `gear-calc` `CompiledCriteria` fix) |

### Release Dependency Graph Summary (`cargo +1.95.0 tree -p ibis-office-app --depth 2`)
- **Native Gear Crates Linked into `GearOffice.exe`:**
  `gear-boost`, `gear-core`, `gear-formats`, `gear-ooxml`, `gear-shell`, `gear-spreadsheet`, and transitively `gear-calc`, `gear-odf`, `gear-writer`, `gear-writer-model`, `gear-writer-formats`, `gear-typography`, `gear-layout`, `gear-render`, `gear-pdf`, `gear-pdf-ui`, `gear-presentation-model`, `gear-presentation-formats`, `gear-ai-router`, `gear-ai-transport`, `gear-ai-writer`, `gear-ai-spreadsheet`, `gear-ai-ui`.
- **Legacy `ibis-*` Crates Still Linked into `GearOffice.exe` (Mandatory Runtime Root):**
  `ibis-office-app`, `ibis-office-shell`, `ibis-office-base`, `ibis-office-macros`, `ibis-office-render`, `ibis-office-docx`, `ibis-office-xlsx`, `ibis-office-pptx`, `ibis-office-pdf`, `ibis-doc-model`, `ibis-doc-service`, `ibis-formats`, `ibis-ooxml`, `ibis-odf`, `ibis-calc`, `ibis-m-lang`, `ibis-pdf`, `ibis-emf`, `ibis-xps`, `ibis-mcp`.

---

## 4. Real Windows GUI Startup, Process Memory & Idle CPU Benchmark

Measured by launching the actual `target\release\GearOffice.exe` 10 consecutive times, polling until `MainWindowHandle != 0` and `WaitForInputIdle(5000)` returns, recording OS process counters (`WorkingSet64`, `PrivateMemorySize64`, `PeakWorkingSet64`), and measuring idle CPU on Run 10 after a 3-second settle window over a 2-second sampling interval.

### 4.1 Raw 10-Run Measurements

| Run | Launch Condition | Time to Interactive Window (`ms`) | Working Set (`MB`) | Private Bytes (`MB`) | Peak Working Set (`MB`) |
|---|---|---:|---:|---:|---:|
| `RUN_1` | Cold-after-build (first launch) | `483.0` | `197.49` | `170.27` | `197.49` |
| `RUN_2` | Warm | `172.3` | `184.73` | `165.76` | `184.73` |
| `RUN_3` | Warm | `177.0` | `187.02` | `165.94` | `187.02` |
| `RUN_4` | Warm | `167.0` | `185.71` | `165.79` | `185.71` |
| `RUN_5` | Warm | `175.1` | `187.03` | `165.91` | `187.03` |
| `RUN_6` | Warm | `176.5` | `187.18` | `166.10` | `187.18` |
| `RUN_7` | Warm | `177.5` | `185.83` | `165.87` | `185.83` |
| `RUN_8` | Warm | `186.9` | `190.15` | `166.35` | `190.15` |
| `RUN_9` | Warm | `171.4` | `187.03` | `165.85` | `187.03` |
| `RUN_10` | Warm | `185.6` | `191.54` | `166.64` | `191.54` |
| `IDLE_SAMPLE` | Run 10 after 3s settle, 2s window | `—` | `204.80` | `176.38` | `204.80` |

### 4.2 Aggregate Summary vs. Targets

| Metric | Measured Result | Target | Status |
|---|---:|---:|---|
| **Warm Startup Median (Runs 2–10)** | **`176.5 ms`** (Min `167.0 ms`, P95 `186.9 ms`) | `< 300 ms` | **PASS** |
| **Cold-After-Build Startup (Run 1)** | **`483.0 ms`** | `< 800 ms` | **PASS** *(Note: true post-reboot OS cold cache is `NOT VERIFIED`)* |
| **Home Working Set Median** | **`187.03 MB`** (`204.80 MB` settled) | `< 100 MB` | **ABOVE TARGET** *(GPUI DirectX + 117 MB binary + legacy `ibis-office-shell`)* |
| **Home Private Bytes Median** | **`165.91 MB`** (`176.38 MB` settled) | `< 100 MB` | **ABOVE TARGET** |
| **Idle CPU Usage (2s window)** | **`0.000%`** (`cpu_delta_ms = 0`) | `~0%` | **PASS** |

---

## 5. Preserved Automated Tests & Engine Release Benchmarks

### 5.1 Automated Test Suite
- **26/26 `crates/gear-*` crates:** `cargo +1.95.0 check` **PASS (0 errors)**
- **Automated unit & integration tests:** **69/69 PASS (0 failed)** (`gear-calc` re-verified after `CompiledCriteria` optimization: `4/4 PASS` in `0.21s`).
- **Desktop binary check:** `cargo +1.95.0 check -p ibis-office-app --bin GearOffice` **PASS (0 errors)**.

### 5.2 Engine Release Benchmarks & Active Backend Attribution

| Workload | Measured (`--release`) | Active Engine Backend |
|---|---|---|
| **ODS Large Workbook Open** (45,917 rows / 508,927 cells / `54.17 MB` `content.xml`) | **`263.4 ms`** | **Native Gear** (`gear-odf` + `gear-spreadsheet`) |
| **ODS 3× Viewport Queries** | **`0.199 ms`** | **Native Gear** (`gear-spreadsheet`) |
| **ODS Transactional Lossless Save** | **`1,954.0 ms`** | **Native Gear** (`gear-odf`) |
| **Spreadsheet `Dense100k` Load** | **`76.56 ms`** | **Native Gear** (`gear-spreadsheet`) |
| **Spreadsheet 10k Random Lookups** | **`12.033 ms`** | **Native Gear** (`gear-spreadsheet`) |
| **Spreadsheet 50-Row Viewport @ Row 99,900** | **`0.0194 ms` (`19.4 µs`)** | **Native Gear** (`gear-spreadsheet`) |
| **GearCalc `SUM(A:A)+COUNTBLANK(1M)`** | **`0.0175 ms`** (median, 5 runs) | **Native Gear** (`gear-calc`) |
| **GearCalc `Dense 100k SUMIF`** | **`18.89 ms`** (median, 5 runs) | **Native Gear** (`gear-calc`) |
| **GearAI Spreadsheet Fast Path** | **`< 1 ms`** | **Native Gear** (`gear-ai-spreadsheet`) |
| **Writer Desktop UI / Editing** | *GUI runtime not benchmarked* | **Hybrid** (`gear-writer*` + legacy `ibis-office-docx` / `ibis-office-shell`) |
| **Presentation Desktop UI / Slideshow** | *GUI runtime not benchmarked* | **Legacy ibis** (`ibis-office-pptx` + `ibis-doc-model`) |
| **PDF Desktop Rendering** | *GUI runtime not benchmarked* | **Hybrid** (`gear-pdf` + legacy `ibis-office-pdf` fallback) |
| **Application Shell & Window Loop** | `176.5 ms` warm launch | **Legacy ibis root** (`ibis-office-app` + `ibis-office-shell`) |

---

## 6. Explicitly `NOT VERIFIED` Items

Per policy, unmeasured items are **not** marked as PASS and no arbitrary overall readiness percentage is claimed without a formal scoring methodology:

- **True Post-Reboot Cold Startup:** Only cold-after-build (`483.0 ms`) was measured; OS file-cache cold boot after reboot is **`NOT VERIFIED`**.
- **GPU Dedicated / Shared VRAM Counters:** Not sampled via DXGI/PDH counters during GUI run — **`NOT VERIFIED`**.
- **End-to-End GUI Document Open-to-First-Paint Latency** (DOCX, XLSX, ODS, PPTX, PDF inside `GearOffice.exe`): **`NOT VERIFIED`**.
- **Interactive GUI Frame-Time P95 / P99, Typing Latency, and Scroll FPS** inside `GearOffice.exe`: **`NOT VERIFIED`**.
- **Automated Reference Comparison vs. Microsoft Word / Microsoft Excel** (pixel diff, page count parity, COM formula value cross-check): **`NOT VERIFIED`** (though `WINWORD.EXE` and `EXCEL.EXE` are confirmed installed on this host for a future lab run).

---

## 7. Remaining Production Blockers

1. **Home RAM Footprint (`187.03 MB` WS / `165.91 MB` Private vs. `< 100 MB` target):** Driven by linking both the native `gear-*` stack and the full legacy `ibis-*` stack (`117.05 MB` binary) plus GPUI DirectX initialization. Completing the `ibis-*` removal is required to bring Home RAM under `100 MB`.
2. **Application Shell Cutover:** `GearOffice.exe` still boots from `ibis-office-app` + `ibis-office-shell`; `crates/gear-app` and `crates/gear-shell` do not yet own the live GPUI window loop, tabs, or ribbon.
3. **Native Presentation & PDF Renderers:** Native PowerPoint slideshow/rendering (`gear-presentation-*`) and native GPU PDF page rendering (`gear-pdf` `hayro-interpret` integration) still rely on legacy `ibis-office-pptx` / `ibis-office-pdf` in the live GUI.
4. **License / Dependency Independence:** 18+ legacy `ibis-*` crates remain in the actual Release dependency graph of `GearOffice.exe`.
