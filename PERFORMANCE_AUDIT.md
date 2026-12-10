# GEAROFFICE – PHASE 0 PERFORMANCE AUDIT

## 1. Audited Components

Direct source inspection covered:
- `crates/ibis-office-shell/src/read_file.rs`
- `crates/ibis-formats/src/save/mod.rs`
- `crates/ibis-formats/src/package.rs`
- `crates/ibis-formats/src/reader.rs`
- `crates/ibis-formats/src/docx.rs`
- `crates/ibis-ooxml/src/package.rs`
- `crates/gear-core/src/lib.rs`

## 2. Root-Cause Bottlenecks Identified

| # | Severity | Location | Finding | Status |
|---|---|---|---|---|
| 1 | **P0** | `crates/ibis-formats/src/save/mod.rs:315-334` | Every OOXML open parsed the ZIP Central Directory **3–4 times** (`Package::open`, `reader::is_workbook`, `docx::is_document`, then format reader). | **FIXED** — `Kind` now classified directly from the already-opened `ibis_ooxml::Package` relationships. |
| 2 | **P0** | `crates/ibis-office-shell/src/read_file.rs:55` | Eager `std::fs::read(path)` loaded entire 100 MB+ files into RAM before format identification or structural inspection. | **ENGINE READY** — Random-access `identify_file_fast` & `load_structure_fast` implemented and verified (`65 KiB` read on a `100.01 MiB` file); shell UI wiring queued for next phase. |
| 3 | **P1** | `crates/ibis-formats/src/save/mod.rs` | Only `.csv` had progressive staged loading (`CsvProgressiveChunk`); `.docx`/`.xlsx`/`.pptx` lacked Stage 1–6 state machine and cooperative cancellation. | **FIXED AT ENGINE LAYER** — `DocumentLoadStage`, `ProgressiveLoadHandle`, and `open_progressive_staged` implemented and tested. |
| 4 | **P1** | `crates/ibis-formats/src/save/mod.rs:250,338` | Raw unbounded `std::thread::spawn` used for background work instead of a bounded priority scheduler. | **PRIMITIVE READY** — `GearScheduler` (bounded pool, P0–P4 priorities, revision guard, cancel, dedup) implemented and tested in `gear-core`. |
| 5 | **P1** | Workspace-wide | No centralized adaptive byte budget to protect active documents from inactive-document cache pressure or guarantee reclamation on close. | **PRIMITIVE READY** — `GearMemoryBudget` implemented and tested in `gear-core`. |
