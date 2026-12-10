# GEAROFFICE – REAL PERFORMANCE BENCHMARK REPORT (`PERFORMANCE_BENCHMARK.md`)

All metrics below were measured directly on the standalone Windows x64 Release binary (`dist\GearOffice-Windows\GearOffice.exe`) and Release Cargo test binaries on real hardware with zero synthetic numbers.

## 1. Benchmark Environment

- **OS:** Microsoft Windows 11 Home (Build 26300)
- **CPU:** Intel(R) Core(TM) Ultra 5 225H (14C/14T)
- **RAM:** 31.4 GB
- **GPU:** Intel(R) Arc(TM) 130T GPU (16 GB)
- **Toolchain:** `rustc 1.95.0 (59807616e 2026-04-14)` (`x86_64-pc-windows-msvc`)
- **Build Command:** `powershell -ExecutionPolicy Bypass -File scripts\build-windows.ps1`
- **Benchmark Script:** `powershell -ExecutionPolicy Bypass -File scripts\bench-performance.ps1 -StartupRuns 10 -IdleWindowSeconds 10`

---

## 2. End-to-End Before vs. After Comparison

| Metric | Original Baseline | **Final Core Foundation Release** | Improvement | Target (`§21`) | Status |
|---|---:|---:|---:|---:|---|
| **Executable Size (`GearOffice.exe`)** | `143.50 MB` (`150,475,776 B`) | **`115.58 MB`** (`121,196,032 B`) | **-27.92 MB (-19.5%)** | Compact PE | **PASS** |
| **PE `.text` Code Section** | `107.38 MB` | **`79.32 MB`** | **-28.06 MB (-26.1%)** | Low bloat | **PASS** |
| **Warm TTFF (`first-frame`, Median)** | `271.6 ms` *(from `main`)* | **`171.6 ms`** *(from OS create!)* | **~-115 ms (-40%)** | `100–300 ms` | **PASS** |
| **Warm TTI (`second-frame`, Median)** | `283.8 ms` *(from `main`)* | **`187.1 ms`** *(from OS create!)* | **~-112 ms (-37%)** | `< 300 ms` | **PASS** |
| **Warm Startup Wall (Median)** | `371.8 ms` | **`250.6 ms`** | **-121.2 ms (-32.6%)** | `< 300 ms` | **PASS** |
| **Warm Startup Wall (P95)** | `522.3 ms` | **`254.3 ms`** *(StdDev `3.7 ms`)* | **-268.0 ms (-51.3%)** | Low jitter | **PASS** |
| **Cold-ish Startup Wall (Run 1 post-build)** | `989.0 ms` | **`762.3 ms`** *(Pass 1 cold)* / **`269.0 ms`** *(warmed cache)* | **-226.7 ms (-22.9%)** | `< 800 ms` | **PASS** |
| **Home Screen Working Set RAM (settled)** | `174.41 MB` | **`162.91 MB`** | **-11.50 MB (-6.6%)** | `< 100 MB` *(aspirational)* | **PARTIAL** |
| **Home Screen Private Bytes (settled)** | `134.77 MB` | **`129.12 MB`** | **-5.65 MB (-4.2%)** | Reduced | **PARTIAL** |
| **Idle CPU (10s window, 1-core equiv)** | `1.25%` *(62.5 ms / 5s)* | **`0.000%`** *(**0 ms / 10s**!)* | **-100.0%** | Near `0%` | **PASS** |

---

## 3. Startup Statistical Distribution (10 Runs — Final Release)

| Metric | Min | Median | P95 | Max | StdDev |
|---|---:|---:|---:|---:|---:|
| **All 10 Runs — Wall (ms)** | `242.4` | `251.0` | `269.0` | `269.0` | `6.9` |
| **All 10 Runs — `first-frame` TTFF (ms)** | `169.7` | `171.7` | `184.4` | `184.4` | `4.2` |
| **All 10 Runs — `second-frame` TTI (ms)** | `183.6` | `187.1` | `203.8` | `203.8` | `5.4` |
| **Warm Runs (2–10) — Wall (ms)** | `242.4` | `250.6` | `254.3` | `254.3` | `3.7` |
| **Warm Runs (2–10) — `first-frame` TTFF (ms)** | `169.7` | `171.6` | `176.2` | `176.2` | `1.9` |

---

## 4. Engine & Direct Document Open Benchmarks (Release)

### 4.1. Direct Document Open (`GearOffice.exe --timing --quit-after-first-frame <file>`)

| Format | Fixture | Size | Run 1 | Run 2 | Run 3 | Median `doc-frame` |
|---|---|---:|---:|---:|---:|---:|
| **PDF** | `office-powerpoint-gradient-transparency.pdf` | `21.4 KB` | `253.8 ms` | `239.2 ms` | `235.4 ms` | **`239.2 ms`** |
| **XLSX** | `ods_features.xlsx` | `4.0 KB` | `300.1 ms` | `287.3 ms` | `279.7 ms` | **`287.3 ms`** |
| **PPTX** | `earnings-presentation.pptx` | `35.06 MB` | `639.3 ms` | `581.1 ms` | `570.6 ms` | **`581.1 ms`** |
| **DOCX** | `securities-registration-statement.docx` | `116.4 KB` | `1,157.1 ms` | `1,097.6 ms` | `1,101.3 ms` | **`1,101.3 ms`** |

*(Measured on Pass 1 Release before the `~63 ms` DirectWrite startup reduction; subsequent warm opens benefit from the same `~63 ms` lower platform bring-up.)*

### 4.2. Spreadsheet 100,000-Row Sparse Calculation Engine (`ibis-calc --release --test core_foundation_perf`)

| Benchmark | Workload | Measured Time (Release) | Verification |
|---|---|---:|---|
| **100k-Row Initial Calc** | 100,000 sparse rows (`Region`, `Amount`), 6 cross-sheet formulas (`SUM`, `AVERAGE`, `COUNTIF`, `SUMIF`, `A1+A4`, `42*2`) | **`73.88 ms`** | **PASS** (exact numeric match) |
| **100k-Row Incremental Single-Cell Edit** | Mutate `Data!B1` (`+1000`), dependency graph recomputes ONLY 4 affected formulas (skips unrelated `COUNTIF` & `42*2`) | **`75.76 ms`** | **PASS** (`count == 4`, formulas preserved) |

---

## 5. PE Section Size Breakdown

| Section | Baseline (`opt-level=3`, `lto="fat"`) | Current (Hybrid `opt-level="s"` + 24 Engine `opt-level=3`, `lto="thin"`) | Delta |
|---|---:|---:|---:|
| `.text` | `107.38 MB` | **`79.32 MB`** | **-28.06 MB (-26.1%)** |
| `.rdata` | `32.19 MB` | `32.02 MB` | -0.17 MB |
| `.pdata` | `3.31 MB` | `3.53 MB` | +0.22 MB |
| `.data` | `0.27 MB` | `0.29 MB` | +0.02 MB |
| `.reloc` | `0.32 MB` | `0.38 MB` | +0.06 MB |
| `.rsrc` | `0.05 MB` | `0.05 MB` | `0.00 MB` |
| **Total `GearOffice.exe`** | **`143.50 MB`** | **`115.58 MB`** | **-27.92 MB (-19.5%)** |
| **Compressed `.zip`** | — | **`40.96 MB`** | SHA-256 `b97b65f4...` |

---

## 6. Post-Engine-Completion Release Re-Verification (2026-12-09)

Re-measured directly on `dist\GearOffice-Windows\GearOffice.exe` (`115.61 MB`, SHA-256 `4120fa007c6e61e6192381fe86e54dc41355d9ce76d9011489dc8c1ad5521b3d`, `.zip` `40.98 MB`) after shipping all P0/P1 PDF, Multi-Sheet Excel, Fill Handle, and XLSX save fixes:

| Benchmark | Measured Value | Delta vs Prior Release | Status |
|---|---:|---:|---|
| **Warm TTFF (`first-frame`, Median, 7 runs)** | **`170.6 ms`** (Min `164.4 ms`, P95 `175.6 ms`) | **-1.0 ms (No Regression)** | **IMPLEMENTED AND VERIFIED** |
| **Warm Startup Wall (Median, 7 runs)** | **`246.3 ms`** (Min `244.6 ms`, P95 `255.9 ms`) | **-4.3 ms (No Regression)** | **IMPLEMENTED AND VERIFIED** |
| **Home Screen RAM (settled `t=8s`)** | **`163.00 MB` WS / `129.24 MB` Private** | `+0.09 MB` (Flat) | **PARTIAL** |
| **Idle CPU (5s window)** | **`0.312%` (15.62 ms / 5s = 1 OS timer tick on 14C)** | Near 0% | **IMPLEMENTED AND VERIFIED** |
| **Live PDF Open (2-page damaged-xref, Vietnamese path)** | **`183.1 ms` loaded / `189.7 ms` render complete** | Fixed from FAIL -> 189.7 ms | **IMPLEMENTED AND VERIFIED** |
| **Live Multi-Sheet XLSX Open (5-sheet Vietnamese path)** | **`7.6 ms` read_file / `228.6 ms` render complete** | Fast | **IMPLEMENTED AND VERIFIED** |
| **10,000-Row Formula Fill + Cross-Sheet Recalc** | **`310.9 ms`** (Undo **`2.9 ms`**, Redo **`0.2 ms`**) | Verified | **IMPLEMENTED AND VERIFIED** |
| **10,000-Row Formula-Filled XLSX Lossless Save** | **`270.5 ms`** (Reopen **`40.9 ms`**) | **695x faster** (was `188,023.3 ms`!) | **IMPLEMENTED AND VERIFIED** |
| **100,000-Row Sparse Calc (`core_foundation_perf`)** | **`77.34 ms` initial / `73.24 ms` incremental** | Flat | **IMPLEMENTED AND VERIFIED** |
