# GEAROFFICE – PERFORMANCE ARCHITECTURE

## 1. Core Architectural Principle

**Render First. Initialize On Demand.**

GearOffice remains a single unified All-in-One native Rust + GPUI desktop application (`GearOffice.exe`) integrating Writer, Spreadsheet, Presentation, PDF Editor, GearOffice AI, and GearEngine. Performance optimizations are built directly into the native architecture rather than using fake splash screens, artificial OS working-set trimming, or splitting into multiple executables.

---

## 2. Startup Critical Path vs. Deferred / Lazy Subsystems

```text
OS Process Launch (t = 0 ms)
  ├─ 1. Single-instance IPC handoff (if another instance is running)
  ├─ 2. Argument parsing + optional early file read on background thread
  ├─ 3. GPUI Windows Platform init (Direct3D 11 + DirectWrite + HWND)
  ├─ 4. Minimal `init(cx)`:
  │     ├─ Fast-path settings check (0 disk writes on repeat launch)
  │     ├─ Lazy `metafile_fonts::install` (stores hook only, 0 font enum)
  │     ├─ Theme palette + keyboard bindings
  ├─ 5. Open Home Window (`SlideEditor::new`):
  │     ├─ `Resources::empty(cx)` (0 DirectWrite enum, 0 bundled fonts, 0 preload threads)
  │     ├─ Zero eager format driver initialization
  │     ├─ Zero AI credential vault / TLS network prewarm
  │     ├─ Async background load of recent files list
  └─ 6. First Frame Rendered (TTFF ~235 ms warm, ~255 ms cold-ish)

Post-First-Frame (Deferred / On-Demand Only)
  ├─ `open_with::register()` -> deferred 4s on background thread; cached by exe path (0 `reg.exe` spawns on repeat launches)
  ├─ DirectWrite system font enumeration + bundled/downloaded fonts -> initialized strictly on first DOCX/XLSX/PPTX document load (skipped completely on Home Screen and PDF open)
  ├─ Format Driver `prepare_model` -> runs ONLY for the active document's `Kind` (`format::kind_for_model`)
  ├─ GearOffice AI auth / credential manager / network session -> initialized strictly when user opens the AI pane
  ├─ Upstream font/update dialogs -> gated behind `product::UPSTREAM_UPDATES`
  └─ PDF Page Interpretation & GPU Textures -> strictly lazy per visible page with bounded LRU eviction
```

---

## 3. Event-Driven Windows VSync (Zero Idle Waste)

A critical platform-level bottleneck was identified via per-thread CPU profiling in `forks/gpui-pre-windows/src/platform.rs`:

- **Before:** `VSyncProvider` executed an unbounded `loop { DwmFlush(); RedrawWindow(hwnd, RDW_INVALIDATE); }` at full monitor refresh rate (60–144 Hz) even when the application was completely idle, waking both the DWM LPC thread and the main UI thread (`WM_PAINT` -> `draw_window()`) continuously.
- **After:** Added `VsyncWake` (`Arc<(Mutex<u32>, Condvar)>`) and implemented `PlatformWindow::frame_waker()` on `WindowsWindow` (`forks/gpui-pre-windows/src/window.rs`), wired to GPUI's `WindowInvalidator`, resize/DPI changes, deferred redraws, and Windows DirectManipulation touchpad gestures (`forks/gpui-pre-windows/src/events.rs`).
- **Behavior:**
  - Active interaction / animation / scrolling -> full native 60–144 Hz DWM-paced rendering.
  - Idle -> `VSyncProvider` sleeps on the condvar (waking at most once per 1000 ms solely for GPU device-lost health checks, with zero `DwmFlush()` and zero `RedrawWindow()` calls).

---

## 4. Memory Architecture & Bounded Caches

1. **Bounded PDF Scene & GPU Texture LRU (`crates/ibis-office-pdf/src/lib.rs`):**
   - Enforces `MAX_CACHED_PDF_SCENES = 12` (and `MAX_CACHED_XDW_SCENES = 4` for scanned DocuWorks pages).
   - Evicting an old page scene simultaneously evicts all GPU `RenderImage` entries belonging to that page (`image_cache.retain(|&(p, _), _| p != evicted)`), preventing unbounded RAM/VRAM growth on 100–500 page PDFs.
2. **Surgical Dirty-Page Invalidation (`reload_pdf_bytes_dirty_pages`):**
   - Editing a single page in the Native PDF Content Editor invalidates only modified pages (plus the previous live-edited page set for Undo/Redo correctness) instead of clearing the entire document cache.
3. **True Memory Release on Document Close (`SlideEditor::force_close_file`):**
   - Previously called `self.load(Presentation::new(), ...)`, which reconstructed `Resources::new` and re-ran format drivers just to return to the Home Screen.
   - Now directly swaps `self.resources = Resources::empty(cx)` and clears `source`, `ai`, `link_text_positions`, `toolbar_search_popup_items`, `chart_ranges`, `jtd_*`, and `repair_report`.
4. **Reusable Performance Primitives (`crates/ibis-office-base/src/perf.rs`):**
   - Provides `PerformanceBudget`, `BoundedLruCache<K, V>` (with hit/miss/eviction counters), and zero-allocation `FramePacingTracker` (64-sample rolling P95).

---

## 5. Adaptive Liquid Glass & GPU Performance Modes

Implemented all 5 user-selectable modes in `crates/ibis-office-shell/src/design_system.rs` and `settings_dialog.rs`:

| Mode | DWM Backdrop | Glass Shader | Shadows | Animations & Cursor Halo |
|---|---|---|---|---|
| **Full Visual Quality** (`HighQuality`) | Desktop Acrylic (`Blurred`) | `LiquidGlassUltra` | Dual-pass ambient + contact | Full springs + smooth pointer halo |
| **Adaptive Performance** (`Auto`, default) | MicaAlt | `LiquidGlass` | Single lightweight pass | Springs active, pointer halo disabled (zero mouse-move redraw storm) |
| **Reduced Transparency** | `Opaque` | `Solid` (0 blur passes) | Disabled | Springs preserved |
| **Reduced Motion** | MicaAlt | `LiquidGlass` | Single lightweight pass | All spring animations & halo disabled |
| **Maximum Performance** (`Performance`) | `Opaque` | `Solid` (0 blur passes) | Disabled | All non-essential animations disabled |

---

## 6. Hybrid Cargo Release Profile (`Cargo.toml`)

To shrink the Windows PE executable and reduce OS cold-paging / L1 i-cache pressure without sacrificing native calculation or rendering speed:

- **Base `[profile.release]`:** `opt-level = "s"`, `lto = "thin"`, `codegen-units = 1`, `strip = "symbols"`, `debug = false`, default `panic = "unwind"` (required by `catch_read_panic` for corrupt-file recovery).
- **Per-Package `opt-level = 3` Overrides (24 core engine crates):** `ibis-calc`, `ibis-pdf`, `ibis-ooxml`, `ibis-doc-model`, `ibis-formats`, `ibis-office-render`, `ibis-emf`, `j2k-rs`, `flate2`, `miniz_oxide`, `image`, `zune-jpeg`, `kurbo`, `lyon_tessellation`, `ttf-parser`, `skrifa`, `harfrust`, `krilla`, `resvg`, `hayro-interpret`, `hayro-syntax`, `tiny-skia`, `rustybuzz`, `swash`.
