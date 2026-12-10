# GEARENGINE 2.0 – ARCHITECTURE

## 1. Architectural Scope & Preserved Invariants

GearEngine 2.0 upgrades GearOffice's internal document processing foundation while strictly preserving:
- Single All-in-One native executable (`GearOffice.exe`, Rust + GPUI).
- Existing Liquid Glass UI & Appearance system (frozen in this phase).
- Strictly isolated Writer AI (`gear-ai-writer`) & Spreadsheet AI (`gear-ai-spreadsheet`) engines with DeepSeek API.
- Lossless OOXML Document Engine (`ibis-ooxml`, `SaveGuardEngine`, `CompatibilityInspector`).
- Existing license headers, `LICENSE`, and `NOTICE` files.

## 2. Core Foundation Primitives Implemented (`crates/gear-core`)

All new GearEngine 2.0 runtime primitives live in the independent, zero-dependency `gear-core` crate:

| Subsystem | Module | Key Types & Guarantees |
|---|---|---|
| **GearScheduler** | `crates/gear-core/src/scheduler.rs` | Bounded worker pool (`min(cpus/2, 4).max(2)`), strict 5-tier priority queue (`P0Interactive` .. `P4Maintenance`), cooperative `CancellationToken`, stale-work `DocumentRevisionGuard`, task deduplication (`dedup_key`), zero busy-waiting (`Condvar`), and `SchedulerMetrics`. |
| **GearMemory** | `crates/gear-core/src/memory.rs` | Byte-bounded adaptive `GearMemoryBudget` with `MemoryPressure` (`Normal` / `Elevated` / `Critical`), speculative prefetch gating (`allows_prefetch()`), active-document protection (evicts inactive documents first via LRU), and deterministic `reclaim_document(doc_id)` on close. |
| **GearLoader (State Machine)** | `crates/gear-core/src/loader.rs` | Explicit 9-state `DocumentLoadStage` (`Opening`, `StructureReady`, `FirstContentReady`, `InteractiveReady`, `PartiallyLoaded`, `Calculating`, `FullyReady`, `Cancelled`, `Failed`), `LoadProgressSnapshot` reporting real work units (never fake percentages), and `ProgressiveLoadHandle` with cooperative cancel. |

## 3. Random-Access Progressive OOXML Loader (`crates/ibis-formats/src/progressive_loader.rs`)

Replaces eager full-file reads for Stage 1 & Stage 2 inspection with bounded random-access I/O:

1. **Stage 1 (`identify_file_fast`)**:
   - Opens `std::fs::File`, reads 8-byte magic header + file size, seeks directly to the last `min(file_size, 65_557)` bytes to locate ZIP End-of-Central-Directory (supporting ZIP64 EOCD Locator) and parses ONLY the Central Directory.
   - Detects format (`Docx`, `Docm`, `Xlsx`, `Xlsm`, `Pptx`, `Pptm`, `Pdf`, `LegacyBinary`, `Csv`, `Unknown`), entry count, media count/bytes, macro presence (`vbaProject.bin`), digital signatures (`_xmlsignatures/`), `customXml/`, and ZIP-bomb safety (`> 100x` ratio and `> 512 MiB` uncompressed).
   - **Reads ~65 KiB regardless of whether the file is 100 MiB or 1 GiB.**
2. **Stage 2 (`load_structure_fast`)**:
   - Uses Central Directory offsets to seek directly to individual Local File Headers and inflate ONLY structural XML (`_rels/.rels`, `xl/workbook.xml`, `xl/_rels/workbook.xml.rels`, `ppt/presentation.xml`, `docProps/app.xml`, `docProps/core.xml`) with a 16 MiB structural cap.
   - Extracts **all worksheet names, IDs, visibility (`Visible`/`Hidden`/`VeryHidden`), active tab, and relationship target parts** without touching media or unvisited sheets.
3. **Stages 3–6 (`open_progressive_staged`)**:
   - Orchestrates Stage 1 -> Stage 2 -> cancellation checks -> full model open while publishing honest work units to `ProgressiveLoadHandle` and returning per-stage timings (`stage1_ms`, `stage2_ms`, `full_open_ms`, `total_ms`).

## 4. Hot-Path Open Pipeline Optimization (`crates/ibis-formats/src/save/mod.rs`)

- Eliminated **2 redundant full ZIP Central Directory scans** and **2 redundant `_rels/.rels` decompressions** on every OOXML open in `open_progressive_with` by classifying `Kind` directly from the already-opened `ibis_ooxml::Package::relationships("")` (supporting both Transitional and Strict OOXML relationship URIs).
