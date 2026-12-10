# GEAROFFICE – PERFORMANCE REGRESSION GUARDRAILS

This document defines mandatory performance budgets, verification commands, and engineering rules to prevent future commits from reintroducing startup latency, RAM bloat, or idle CPU waste.

---

## 1. Enforced Performance Budgets (Windows x64 Release)

Defined in code in [`crates/ibis-office-base/src/perf.rs`](crates/ibis-office-base/src/perf.rs) (`PerformanceBudget::default()`):

| Category | Metric | Current Measured | Warning Threshold | Hard Fail Threshold |
|---|---|---:|---:|---:|
| **Startup** | Warm `first-frame` (TTFF, median) | `235.1 ms` | `> 280 ms` | `> 350 ms` |
| **Startup** | Warm Wall (median) | `312.4 ms` | `> 380 ms` | `> 450 ms` |
| **Startup** | Cold-ish Wall (Run 1) | `762.3 ms` | `> 900 ms` | `> 1,100 ms` |
| **Startup** | Window create (`app -> window`) | `56.3 ms` | `> 75 ms` | `> 100 ms` |
| **Memory** | Home Screen Working Set (settled) | `163.42 MB` | `> 175 MB` | `> 195 MB` |
| **Memory** | Home Screen Private Bytes (settled) | `129.41 MB` | `> 145 MB` | `> 165 MB` |
| **Idle CPU** | Home Screen Idle CPU (10s, 1-core equiv) | `0.312%` | `> 0.5%` | `> 1.0%` |
| **Binary Size** | `GearOffice.exe` Release size | `115.58 MB` | `> 125 MB` | `> 135 MB` |
| **PDF Cache** | Max resident `PageScene` entries | `12` (`4` XDW) | `> 12` | Unbounded |

---

## 2. How to Run the Automated Regression Benchmark

```powershell
# 1. Build standalone Release executable
powershell -ExecutionPolicy Bypass -File scripts\build-windows.ps1

# 2. Run startup, binary size, RAM, and idle CPU suite
powershell -ExecutionPolicy Bypass -File scripts\bench-performance.ps1 -StartupRuns 10 -IdleWindowSeconds 10

# 3. Verify unit tests for bounded LRU caches, frame pacing, and Native PDF editing
cargo +1.95.0 test --offline --locked -p ibis-office-base -p ibis-office-pdf -p ibis-pdf --features interpret
```

---

## 3. Non-Negotiable Architecture Rules (PR Checklist)

1. **No Synchronous Startup I/O or OS Enumeration Before First Frame:**
   - Never call `text_system.all_font_names()`, `CredReadW()`, `reg.exe`, network HTTP/TLS requests, or `fs::write` on `settings.txt` during `init(cx)` or `SlideEditor::new`.
   - Keep `Resources::empty(cx)` for the Home Screen and PDF viewer; only construct `Resources::new` when opening DOCX/XLSX/PPTX documents.
2. **Zero Idle Loops or Continuous Repaints:**
   - Never add unconditional `loop { timer(...); cx.notify(); }` or `window.on_next_frame` chains when no animation or user interaction is active.
   - Preserve event-driven `VsyncWake` + `PlatformWindow::frame_waker()` in `forks/gpui-pre-windows`.
   - Always use `SlideEditor::set_window_title_cached(...)` instead of calling `window.set_window_title(...)` inside render loops.
3. **Every Document/Page/Texture Cache Must Be Bounded:**
   - New caches for pages, raster tiles, thumbnails, or shaped layouts must enforce an explicit upper bound (e.g., `BoundedLruCache` or explicit LRU eviction) and release memory cleanly in `SlideEditor::force_close_file`.
4. **Preserve Hybrid Release Profile:**
   - Keep UI/shell crates on `opt-level = "s"` with `strip = "symbols"` and `lto = "thin"`, and keep compute/parsing/rendering engine crates at `opt-level = 3`.
   - Do **NOT** enable `panic = "abort"` (required by `catch_read_panic` for corrupt-document recovery).
5. **No Fake Benchmarks or Artificial RAM Trimming:**
   - Never call `EmptyWorkingSet` / `SetProcessWorkingSetSize(-1, -1)` to game Task Manager RAM numbers, and never show fake splash screens to mask startup latency.
