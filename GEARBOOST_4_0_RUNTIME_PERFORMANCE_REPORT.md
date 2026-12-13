# GEARBOOST 4.0 – RUNTIME PERFORMANCE REPORT

- **Date:** 2026-12-13
- **Scope:** Global memory accounting, bounded PDF background render worker pool, and first-paint startup instrumentation.

## 1. Implemented Upgrades

| Subsystem | Change Implemented | Exact File & Symbol | Verification |
|---|---|---|---|
| **Global Memory Budget (`§21`)** | Added `global_memory_cap_bytes` (1 GiB default) and `per_doc_reserved_bytes: HashMap<DocumentId, usize>` in `NativeWorkspaceRouter`. Newly opened `GearWorkbook` instances receive a bounded slice (`remaining.min(256 MiB).max(32 MiB)`), and `force_close_document()` immediately releases reserved bytes back to `0`. | `crates/gear-shell/src/workspace.rs` (`total_reserved_memory_bytes`, `allocate_workbook_budget`, `force_close_document`) | **PASS** (`safe_close_ods_undo_after_save_conflict_and_command_execution` asserts `> 0` on open and `== 0` on close) |
| **Bounded PDF Worker Pool (`§22`)** | Replaced unbounded `std::thread::spawn()` in `crates/ibis-office-pdf/src/editor.rs` with a shared bounded `gear_core::GearScheduler` worker pool (`2..=4` workers), deduplicated by `pdf-native-render:{doc_id}:{page}:{rev}`, guarded by per-document `CancellationToken` cancelled on `State::drop` + revision check before publishing. | `crates/ibis-office-pdf/src/editor.rs` (`pdf_native_render_scheduler`, `State::native_render_cancel`, `Drop for State`), `crates/ibis-office-pdf/Cargo.toml` | **PASS** (`cargo check -p ibis-office-app --bin GearOffice` + `pdf_native_2_1_regression` 10/10 PASS) |
| **First-Paint Startup Timing (`§24`)** | Moved `bootstrap.mark_interactive_home_ready()` OUT of `GearAppShellView::new()` into the first actual `render()` paint (`first_paint_recorded`), recording `first_home_paint_ms` from `launch_instant` in `main()`. | `crates/gear-app/src/main.rs` (`GearAppShellView::render`) | Compiled (`cargo check -p gear-app` PASS); Live Release measurement `NOT VERIFIED` |

## 2. Performance Targets vs Current Measurement Status

- **Release GUI Warm/Cold Startup, Home Working Set (`< 100 MB`), Idle CPU, P95 Frame Time (`< 16.7 ms`), P95 Input Latency (`< 30 ms`):** `NOT VERIFIED` for HEAD (no Release binary build or live desktop benchmark run was executed in this milestone; previous verified Release baseline from GearOffice Performance Verification 2.0 remains `176.5 ms` warm / `483.0 ms` cold / `187.03 MB` WS on `ibis-office-app`).
