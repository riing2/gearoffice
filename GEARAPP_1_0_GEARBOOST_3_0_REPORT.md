# GEARAPP 1.0 + GEARBOOST 3.0 REPORT

**Date:** 2026-12-13  
**Mode:** `SOURCE_ONLY` (No `cargo build`, `cargo check`, `cargo test`, benchmarks, or packaging executed)  
**Verification Status:** `NOT VERIFIED`

---

## 1. Unified Application Architecture (`crates/gear-boost/`)

Created independent `crates/gear-boost/` (`0` `ibis-*` dependencies; depends only on `gear-core`, `gear-shell`, `gear-formats`) and registered it in `Cargo.toml`, `ibis-office-shell`, and `ibis-office-app` (the single `GearOffice.exe` binary):

- **`src/app.rs` (`GearAppBootstrap`)**: Single unified bootstrap coordinator integrating `GearShell`, `GearBoost`, `GearRecovery`, and `GearGuard` as internal subsystems of one `GearOffice.exe`.
- **`src/startup.rs` (`StartupOrchestrator`)**: 6-stage startup pipeline (`MinimalProcessInit` → `WindowCreation` → `InteractiveHome` → `LazyServices` → `OnDemandDocumentEngine` → `OptionalBackgroundInit`). Enforces zero eager initialization of Word/Spreadsheet/Presentation/PDF/FontDatabase/AI at startup and uses **zero splash screens**.

---

## 2. Global Memory Budgets (`src/memory.rs`)

Configured explicit desktop caps and priority eviction across all 10 subsystems:

| Subsystem Pool | Default Cap | Eviction Priority | Notes |
|---|---|---|---|
| `DocumentModels` | 256 MiB | **NEVER EVICT** | Authoritative live document state |
| `UndoHistory` | 64 MiB | **NEVER EVICT** | Unsaved edits & undo stacks are never traded for RAM |
| `FormulaGraphs` | 128 MiB | 10 (Low) | Recomputable dependency caches |
| `SharedStrings` | 128 MiB | 20 | Cold sheet string pools |
| `FontCaches` | 48 MiB | 30 | Re-queryable system font metadata |
| `GlyphAtlas` | 32 MiB | 40 | GPU glyph raster cache |
| `LayoutSnapshots` | 48 MiB | 60 | Cold page layout snapshots |
| `GpuTextures` | 96 MiB | 70 | Off-screen page/image GPU textures |
| `ImageCache` | 96 MiB | 80 | Decoded off-screen image bitmaps |
| `XmlZipBuffers` | 32 MiB | 90 (Evict First) | Transient decompression scratch buffers |

---

## 3. CPU, GPU & File Performance Policies

- **CPU (`gear-core::GearScheduler` + `gear-shell::ShellTaskCoordinator`):** Event-driven bounded worker pool (`(cpus / 2).clamp(2, 8)`), 5-tier priority queue (`P0Interactive`..`P4Maintenance`), deduplication, revision guards, immediate cancellation on document close, idle CPU targeting ~0% (zero busy-wait polling).
- **GPU (`src/gpu_policy.rs` — `GpuRenderPolicy`):** Enforces `batch_draw_commands = true`, `reuse_textures = true`, `clip_visible_regions = true`, `partial_repaint_only = true`, `continuous_repaint_when_idle = false`, bounded glyph atlas, and adaptive Liquid Glass parameters across all 5 visual modes.
- **File I/O:** Progressive open across DOCX, XLSX, ODS, PPTX, and PDF; bounded streaming save; no unconditional dual native+legacy parsing.

---

## 4. GearTest Instrumentation & Reference Objectives (`src/instrumentation.rs`)

Prepared `GearTestMetrics` and `PerformanceObjectives` (reference targets ONLY — **NOT measured results**):
- Warm startup target: `< 300 ms` (`NOT VERIFIED`)
- Cold startup target: `< 800 ms` (`NOT VERIFIED`)
- Home RAM target: `< 100 MB` (`NOT VERIFIED`)
- P95 frame time target: `< 16.7 ms` (`NOT VERIFIED`)
- P95 input latency target: `< 30 ms` (`NOT VERIFIED`)
- Idle CPU target: `~0%` (`NOT VERIFIED`)

---

## 5. Single-EXE Packaging Preparation & Remaining Legacy Dependencies

- **`src/packaging.rs` (`SingleExePackagingManifest`)**: Source configuration for single `GearOffice.exe`, one Windows installer, unified file associations (`.docx`, `.docm`, `.odt`, `.xlsx`, `.xlsm`, `.ods`, `.pptx`, `.pptm`, `.odp`, `.pdf`), and clean uninstallation preserving user documents.
- **Remaining legacy dependencies in `ibis-office-app`:** Still links `ibis-office-shell`, `ibis-office-docx`, `ibis-office-xlsx`, `ibis-office-pptx`, `ibis-office-pdf`, `ibis-doc-model`, `ibis-formats`, `ibis-odf`, `ibis-calc`, `ibis-office-render`, `ibis-office-base`, `ibis-office-macros`, and `ibis-mcp` until full build, verification, and parity cutover are completed.
- **Verification Status:** `NOT VERIFIED` (`SOURCE_ONLY` mode).
