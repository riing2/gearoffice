# GEAROFFICE – CORE FOUNDATION AUDIT (`CORE_FOUNDATION_AUDIT.md`)

**Date:** 2026-12-09  
**Workspace:** `c:\Users\Admin\Desktop\office` (Unified Rust + GPUI All-in-One Desktop Office Suite)  
**Target Binary:** `dist\GearOffice-Windows\GearOffice.exe` (`x86_64-pc-windows-msvc`, Rust `1.95.0`)

---

## 1. Real Workspace Architecture (33 Cargo Workspace Crates + 9 Local GPUI Forks)

GearOffice operates as a single native executable (`GearOffice.exe`) with modular source crates:

| Architectural Pillar | Real Crates / Modules | Current Audit Status |
|---|---|---|
| **Application Shell & Entry** | `crates/ibis-office-app`, `crates/ibis-office-shell`, `crates/ibis-office-base` | **PASS** — Render First startup (`171.6 ms` warm TTFF), single-instance IPC, unified window chrome, 5-tier `PerformanceMode` |
| **GPU & Platform Layer** | `forks/gpui-pre`, `forks/gpui-pre-windows`, `forks/gpui-component` | **PASS** — Direct3D 11 + DirectComposition + DirectWrite; event-driven `VsyncWake` (`0.0%` idle CPU), minimized-window redraw skip, cached system font collection (`1.0 ms`), lazy emoji shaders |
| **GearEngine — OOXML & Formats** | `crates/ibis-ooxml`, `crates/ibis-doc-model`, `crates/ibis-formats`, `crates/ibis-odf`, `crates/ibis-jtd` | **PASS** — Lossless OPC round-trip, unknown part/XML/extension/macro preservation, pre-write validation |
| **GearEngine — Writer** | `crates/ibis-office-docx`, `crates/ibis-office-render` | **PARTIAL** — Full editing & lossless round-trip verified; large DOCX open (`~1,101 ms`) still paginates synchronously upfront; Office Desktop visual parity `NOT VERIFIED` |
| **GearEngine — Spreadsheet** | `crates/ibis-calc`, `crates/ibis-office-xlsx` | **PASS** — 51 priority Excel functions + extensible registry + sparse storage + incremental dependency recalc (**`73.88 ms`** on 100k rows Release); Office Desktop visual parity `NOT VERIFIED` |
| **GearEngine — Presentation** | `crates/ibis-office-pptx` | **PASS** — Masters/layouts/themes/notes/hidden slides/animations/Morph/media preserved; 35 MB PPTX opens in `581.1 ms`; PowerPoint Desktop visual parity `NOT VERIFIED` |
| **GearEngine — Native PDF Editor** | `crates/ibis-pdf`, `crates/ibis-office-pdf` | **PASS** — Native content-stream editing (no white-box overlay), font fidelity + Vietnamese TrueType/CID embedding, bounded LRU scene/GPU cache (`12` PDF / `4` XDW), surgical dirty-page invalidation; AI intentionally NOT integrated |
| **GearRecovery** | `crates/ibis-office-base/src/atomic_io.rs`, `crates/ibis-office-shell/src/{save.rs,autorecover.rs,backup_save.rs}` | **PASS** — Shared crash-proof Atomic Save (`sync_all` + retry rename + rollback backup) verified across Unicode paths & failure modes; AutoRecover snapshots & Undo/Redo |
| **GearGuard** | `crates/ibis-ooxml/src/zip.rs`, `crates/ibis-formats/src/zip.rs`, `crates/ibis-doc-service/src/privacy.rs`, `crates/ibis-office-pdf/src/sign.rs` | **PASS** — ZIP bomb (>512 MiB entry / >2 GiB total / >200:1 ratio), Path Traversal, CRC-32, DocMDP/signature protection, zero macro auto-execution, PII/LocalOnly guardrails |
| **GearOffice AI** | `crates/ibis-doc-service`, `crates/ibis-office-shell/src/{ai_panel.rs,ai_auth.rs}` | **PASS** — DeepSeek runtime preserved untouched; zero startup auth/network overhead; 8/8 regression tests PASS |
| **GearTest** | `crates/*/tests/`, `scripts/bench-performance.ps1` | **PASS** — Automated offline regression suites (`ibis-office-base`, `ibis-ooxml`, `ibis-calc`, `ibis-formats`, `ibis-pdf`, `ibis-office-pdf`, `ibis-doc-service`) + repeatable Release benchmark script |

---

## 2. Critical Bottlenecks Discovered & Fixed

1. **Unconditional 60–144 Hz VSync Polling (`gpui-pre-windows/src/platform.rs`):**
   - `VSyncProvider` spun forever calling `DwmFlush()` + `RedrawWindow()` even while idle or minimized, consuming `1.25%–3.75%` CPU.
   - **Fix:** Event-driven `VsyncWake` + `PlatformWindow::frame_waker()` + `IsIconic(hwnd)` minimized-window skip -> **`0.0%` idle CPU (0 ms over 10 s)**.
2. **Synchronous DirectWrite Font Cache RPC & Eager Emoji Shaders (`gpui-pre-windows/src/direct_write.rs`):**
   - `GetSystemFontCollection(false, &mut result, true)` forced synchronous Font Cache Service update checks, and `GPUState::new` created D3D11 emoji shaders eagerly on startup.
   - **Fix:** Switched to cached collection (`checkForUpdates = false`), lazy `OnceLock<EmojiPipeline>`, and bounded `font_files` (`16` entries) -> cut `WindowsPlatform::new` from **`149 ms` to `73.2 ms`** (`DirectWriteTextSystem::new` now **`1.0 ms`**!).
3. **Duplicate DirectWrite Font Enumeration & Eager Drivers/AI in `SlideEditor::new`:**
   - `metafile_fonts::install` + `Resources::new` enumerated system fonts twice; all 4 format drivers ran `prepare_model`; AI ran `CredReadW` + WinHTTP TLS prewarm; `open_with::register` spawned `reg.exe` pre-GPUI; `settings::migrate_on_startup` wrote disk on every start.
   - **Fix:** `Resources::empty(cx)`, `Fonts::empty()`, `Preload::empty()`, lazy `metafile_fonts` `OnceLock`, single-driver `prepare_model`, PDF skips DirectWrite font enum, deferred cached `open_with`, async `recent_files`, zero-write `settings` fast path, lazy AI auth.
4. **Unbounded PDF Scene/Texture Cache & Full-Cache Wipe on Single-Page Edit:**
   - **Fix:** Bounded LRU (`12` PDF / `4` XDW) evicting both `scene_cache` and `image_cache` per page + `reload_pdf_bytes_dirty_pages`.
5. **143.50 MB Oversized Binary (107.38 MB `.text`):**
   - **Fix:** Hybrid `[profile.release]` (`opt-level = "s"` + `lto = "thin"` + `strip = "symbols"` base, `opt-level = 3` on 24 compute/render/parse engine crates, `panic = "unwind"` preserved for `catch_read_panic`) -> **`115.58 MB` (-27.92 MB / -19.5%)**.
6. **Fragmented Atomic Save Implementation:**
   - **Fix:** Extracted shared `ibis_office_base::atomic_io` used by document save (`save.rs`) and AutoRecover config (`autorecover.rs`), backed by dedicated unit tests.

---

## 3. Honest Remaining Limitations & Next Priorities

1. **Direct3D 11 Device Initialization (`~61 ms` inside `DirectXDevices::new`):** Now the single largest remaining component of warm startup (`~35%` of `171.6 ms` TTFF).
2. **Large Multi-Page DOCX Open (`~1,101 ms` on `116.4 KB` registration statement):** `docx::prepare_model` paginates all pages synchronously before first render; incremental viewport-first pagination is the top remaining Writer latency item.
3. **Home Screen Settled RAM (`162.91 MB` Working Set / `129.12 MB` Private):** Reduced by `11.5 MB` from `174.41 MB`, still above the long-term `< 100 MB` aspirational target largely due to DX11 swapchain/atlas buffers + `32.02 MB` static `.rdata` (ICU/Unicode/i18n tables).
4. **Microsoft Office Desktop Differential Visual Testing:** External Microsoft Word/Excel/PowerPoint GUI comparison remains **`NOT VERIFIED`** in this offline workspace.
