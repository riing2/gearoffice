# GEARAI PERFORMANCE & EFFICIENCY BENCHMARK (`AI_PERFORMANCE_BENCHMARK.md`)

**Date:** 2026-12-09  
**Machine:** Windows 11 Home (Build 26300) · Intel Core Ultra 5 225H (14C/14T) · 31.4 GB RAM · Intel Arc 130T GPU (16 GB)  
**Toolchain:** `rustc 1.95.0 (59807616e 2026-04-14)` (`--offline --locked --release`)

---

## 1. API Call Reduction (Before vs. After)

| Task Category | Before (Monolithic AI) | After (GearAI Next Gen) | Mechanism |
|---|---|---|---|
| Clear bulk Spreadsheet column/range copy, overwrite, move, convert-to-text, or `"làm đi"` follow-up | Multi-step loop (`agent_describe_tools` + repeated `xlsx_get_cells` + DSML stall) | **0 API calls** (Fast Path local Rust) | `SpreadsheetIntelligenceEngine` Fast Path + `xlsx_copy_range` / `xlsx_move_range` / `xlsx_convert_range_type` |
| Complex / conditional / cross-sheet Excel edit | 3–6+ API calls (discovery + reads + cell-by-cell writes) | **1–2 API calls** (native `tool_calls`, zero `agent_describe_tools`) | Direct OpenAI/DeepSeek `tools` schema + `SpreadsheetContextSnapshot` full sheet/header awareness |
| Ordinary Word spelling/date/text edit | Loaded full legal/Excel/Writer prompt + discovery overhead | **1–2 API calls** (lean Writer prompt packs only) | Modular `WriterPromptPack` gating + `WriterToolRegistry` |
| PDF Editor tabs | Shared AI panel | **0 API calls** (manual PDF mode) | `EngineKind::DisabledPdf` |

---

## 2. Local Rust Bulk Dataset Processing (`xlsx_copy_range E -> H`, `convert_to_text=true`, format preservation + 1-step Undo)

Measured directly in Release mode (`direct_action_dsml_suite -- --nocapture`, 100% synthetic Vietnamese IDs):

| Dataset Size | Before (`PasteCells` O(N²)) | After (`PasteCells` O(N)) | Speedup | Verified Cells |
|---|---:|---:|---:|---|
| **10 rows** | `0–1 ms` | **`0 ms`** | — | 10/10 `CellValue::Text`, `@` format |
| **1,000 rows** | `4 ms` | **`3–6 ms`** | ~1.3× | 1,000/1,000 `CellValue::Text`, `@` format |
| **10,000 rows** | `82 ms` | **`40–41 ms`** | **~2.0×** | 10,000/10,000 `CellValue::Text`, `@` format |
| **100,000 rows** | `6,813 ms` | **`461–603 ms`** | **~11.3–14.8×** | 100,000/100,000 `CellValue::Text`, zero scientific notation |

---

## 3. Standalone Release Application Benchmark (`GearOffice.exe`)

Measured via `scripts\bench-performance.ps1` (7 runs, `--timing --quit-after-first-frame`, 5 s idle settle window):

| Metric | Prior Baseline | GearAI Next Gen Release | Delta / Status |
|---|---:|---:|---|
| **Executable Size** | `114.52 MB` | **`114.88 MB`** (`120,464,384 bytes`) | `+0.36 MB` (+0.3%) |
| **Archive (`GearOffice-Windows.zip`)** | `40.38 MB` | **`40.47 MB`** | `+0.09 MB` |
| **Warm TTFF (min / median)** | `145.8 ms` / `149.8 ms` | **`153.8 ms` / `175.5 ms`** (runs 4–7: `153.8–179.5 ms`) | Lazy `OnceLock` init: zero AI init at startup |
| **Home Screen RAM (settled t=8s, Working Set)** | `162.56 MB` | **`162.18 MB`** | **`-0.38 MB`** (no memory regression) |
| **Home Screen RAM (settled t=8s, Private Bytes)** | `129.45 MB` | **`129.11 MB`** | **`-0.34 MB`** (no memory regression) |
| **Idle CPU (5 s window)** | `0.312%` | **`0.312%`** (`15.62 ms / 5 s`) | Zero idle regression |
| **Linked AGPL Crates** | `22` | **`22`** | Zero license regression |
