# GEARENGINE 2.0 – IMPLEMENTATION PROGRESS

## Completed & Verified in This Milestone

1. **Phase 0 Performance Audit** ([PERFORMANCE_AUDIT.md](file:///c:/Users/Admin/Desktop/office/PERFORMANCE_AUDIT.md)):
   - Identified 5 root-cause bottlenecks across `ibis-formats` and `ibis-office-shell`.
2. **Independent Core Foundation (`crates/gear-core`)**:
   - `GearScheduler` (`crates/gear-core/src/scheduler.rs`): bounded worker pool, 5-level priority queues (`P0..P4`), `CancellationToken`, `DocumentRevisionGuard`, dedup, zero busy-wait.
   - `GearMemoryBudget` (`crates/gear-core/src/memory.rs`): adaptive byte budget, `MemoryPressure`, active-document protection, deterministic `reclaim_document`.
   - `ProgressiveLoadHandle` & 9-state `DocumentLoadStage` (`crates/gear-core/src/loader.rs`).
   - Verified: **11 / 11 unit tests PASS** (`cargo test --release -p gear-core --lib`).
3. **Random-Access Progressive OOXML Loader (`crates/ibis-formats/src/progressive_loader.rs`)**:
   - Stage 1 `identify_file_fast` (ZIP/ZIP64 EOCD + Central Directory tail seek; reads `65 KiB` on a `100.01 MiB` file).
   - Stage 2 `load_structure_fast` (single-entry DEFLATE seek; extracts all worksheets/visibility/active tab in `0.238 ms` on a `100.01 MiB` file).
   - Stages 3–6 `open_progressive_staged` with cooperative cancellation and real per-stage timings.
4. **Hot-Path Open Optimization (`crates/ibis-formats/src/save/mod.rs`)**:
   - Eliminated 2 redundant full ZIP Central Directory scans on every OOXML open.
5. **GearBench Large-File & Multi-Sheet Suite (`crates/ibis-formats/tests/gearengine2_large_doc_bench.rs`)**:
   - Verified: **3 / 3 Release benchmarks PASS** (100.01 MiB media-rich OOXML, 20-sheet 50,000-cell formula workbook with SHA-256 round-trip audit, and concurrent scheduler + memory budget).
6. **Persistent Rules Updated**:
   - Appended Section 32 to `AGENTS.md` without modifying prior rules.
7. **GearSheet 2.1 — Instant Worksheet Switching & Large Sheet Streaming (2026-12-10)**:
   - **GPUI Main-Thread Sheet Switch & Render Fixes**:
     - `crates/ibis-office-xlsx/src/sheet_view.rs`: Replaced synchronous up-to-1,048,576 grid `Quad` pre-generation in `Part::Base` with O(`visible_rows + visible_cols`) viewport-virtualized grid line painting inside the canvas paint closure; scoped merge-range scans per part (`merge_overlaps_part`); shared `column_offsets` / `row_offsets` slices across `Part::Base` & `Part::Rows` chunks instead of re-allocating on every 64-row chunk. (`sheet_view`: 31/31 PASS; `ibis-office-xlsx --lib`: 163 passed / 2 pre-existing unrelated locale/fixture failures).
     - `crates/ibis-office-xlsx/src/conditional.rs`: Capped `cells_of` range expansion above `50,000` cells (e.g. `A1:Z1048576`) to scan only populated cells inside `sheet.cells` via `partition_point`, eliminating multi-second Main Thread stalls on conditional formatting when switching sheets.
     - `crates/ibis-formats/src/reader.rs`: Eliminated a full second decompression pass across all worksheet XMLs (`tabSelected` is now detected from the first 8 KiB of already-decompressed XML).
   - **File-Backed Package Store & Lazy Sheet Lifecycle (`crates/ibis-formats/src/lazy_workbook.rs`)**:
     - Implemented `FileBackedPackage` (tail-seek ZIP/ZIP64 Central Directory index + on-demand single-part read + atomic raw-copy `save_lossless_targeted`), 10-state `WorksheetLifecycle`, `stream_worksheet_rows_chunked`, and `LazyWorkbookStore` with `GearScheduler` (`P1ActiveDocument` + `DocumentRevisionGuard` + `CancellationToken`) and `GearMemoryBudget` eviction protecting `Dirty` sheets.
     - Verified via `crates/ibis-formats/tests/gearsheet21_switching_bench.rs`: **3 / 3 PASS** (500k rows / 1M cells: first visible `73.73 ms`, full `513.7 ms`, cached return `0.002 ms`; 20-sheet lossless save with 18 unloaded sheets: `3.72 ms`, `25/26` SHA-256 parts identical; 101.18 MiB media-rich open: `3.18 ms`, `65,557 B` read, clean eviction + 100% RAM reclaim).
   - All 5 `ibis-formats` Release suites PASS (`20 / 20` tests across `gearengine2_large_doc_bench`, `gearsheet21_switching_bench`, `lossless_roundtrip_lab`, `p0_data_integrity`, `spreadsheet_multisheet_fill_suite`).
8. **GearSheet 2.2 — True Streaming DEFLATE + XML Lexer & Lossless Worksheet Patch Engine (2026-12-13)**:
   - Replaced full-XML buffer decompression in `lazy_workbook.rs` with bounded `64 KiB` `flate2::read::DeflateDecoder` (`zlib-rs`) + independent `xml_stream.rs` (`XmlStreamReader`, handles arbitrary namespace prefixes `x:row`/`x:c`, XML entities, UTF-8 Vietnamese, rich text, trailing metadata `WorksheetTrailingMeta`).
   - **Time To First Parsed Cells** dropped from `73.73 ms` -> **`0.55 ms`** (**134× faster**) on 500k rows / 1M cells, and `18.23 ms` -> **`0.56 ms`** (**32.5× faster**) on 100k rows.
   - Replaced destructive `serialize_streamed_sheet` with true streaming lossless XML patcher (`worksheet_patch.rs`: `patch_worksheet_xml_streaming`) + pre-commit ZIP validation + `sync_all` + atomic rename. Verified **4 / 4 PASS** in `gearsheet22_lossless_patch.rs` (all 19 complex worksheet structures + `x:` prefix + `extLst` preserved verbatim on the edited worksheet; failed save leaves original byte-identical).
   - Attached `LazyWorkbookStore` capability handle to `Loaded.lazy_workbook` in `crates/ibis-office-shell/src/read_file.rs` with explicit fallback logging. Full report: [GEARSHEET_2_2_REPORT.md](file:///c:/Users/Admin/Desktop/office/GEARSHEET_2_2_REPORT.md).

## Next GearEngine 2.0 / GearSheet 2.1 Milestones

1. **Shell Integration (`crates/ibis-office-shell/src/read_file.rs`)** — **PARTIALLY DONE (2026-12-10)**:
   - Files ≥ 8 MiB now run Stage 1 + Stage 2 (`load_structure_fast`) before the full read; the loading box shows a real detail line (`XLSX · 20 trang tính · 100.0 MB`).
   - **Remaining UI Runtime Wiring**: Connect `LazyWorkbookStore` / `FileBackedPackage` directly to `SlideEditor` & `ibis-doc-model` so opening a multi-sheet 500 MB–1 GB workbook in the live GUI leaves non-active tabs `Unloaded` until clicked (with non-blocking per-sheet progress/retry, interactive Cancel button, and live GPUI P95 frame-time telemetry).
2. **Incremental Formula Dependency Graph & Multithreaded Recalc**: Wire dirty-subtree recalculation onto `GearScheduler` (`P1`/`P2`) and support automatic dependency loading when formulas reference `Unloaded` sheets.
3. **E AI Workbook State Integration**: Expose per-sheet lifecycle (`Unloaded` / `PartiallyLoaded` / `Ready`) to `gear-ai-spreadsheet` so E AI ensures required sheets are materialized before whole-workbook analysis.
4. **Writer Viewport-First Progressive Pagination**: Paginate visible pages first (`P0`/`P1`) and continue remaining pages in background (`P3`).
