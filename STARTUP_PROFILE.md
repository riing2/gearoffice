# GEAROFFICE – STARTUP PROFILE (`STARTUP_PROFILE.md`)

## 1. Measurement Environment

- **OS:** Microsoft Windows 11 Home (Build 26300)
- **CPU:** Intel(R) Core(TM) Ultra 5 225H (14C/14T)
- **RAM:** 31.4 GB
- **GPU:** Intel(R) Arc(TM) 130T GPU (16 GB)
- **Rust:** `rustc 1.95.0 (59807616e 2026-04-14)`
- **Target:** `dist\GearOffice-Windows\GearOffice.exe` (`x86_64-pc-windows-msvc`, Release)
- **Clock Anchor:** True OS process creation time via Win32 `kernel32::GetProcessTimes` (`crates/ibis-office-shell/src/timing.rs`) + optional internal platform spans (`GEAROFFICE_PROFILE_STARTUP=1`).

---

## 2. Exact Stage-by-Stage Breakdown (After Core Foundation Pass 2)

Measured with `GEAROFFICE_PROFILE_STARTUP=1` + 10-run `scripts\bench-performance.ps1 -StartupRuns 10`:

| Startup Stage | Original Baseline | Pass 1 (Shell Lazy) | **Pass 2 (Current Release)** | Warm Stage Cost |
|---|---:|---:|---:|---:|
| OS Process Create -> `main()` | *(unmeasured on Win)* | `15.2 ms` | **`14.8 ms`** | `+14.8 ms` (PE loader + CRT) |
| `WindowsPlatform::new`: `OleInitialize` | — | — | **`1.7 ms`** | `+1.7 ms` |
| `WindowsPlatform::new`: `DirectXDevices::new` | — | — | **`61.4 ms`** | `+59.7 ms` (D3D11 + DXGI) |
| `WindowsPlatform::new`: `DirectWriteTextSystem::new` | `~65+ ms` | `~65+ ms` | **`1.0 ms`** | **`+1.0 ms`** (`checkForUpdates=false` + lazy emoji shaders!) |
| `WindowsPlatform::new`: Message HWND + DragDrop + Icon | — | — | **`9.6 ms`** | `+9.6 ms` |
| `main()` -> `init-start` (Total `WindowsPlatform::new`) | `~149 ms` | `~149 ms` | **`73.2 ms`** | **-75.8 ms (-50.9%)** |
| `init-start` -> `init-gpui-kit` | `~15 ms` | `12.1 ms` | **`11.7 ms`** | `+11.7 ms` |
| `init-gpui-kit` -> `app` (theme, lazy metafile hook, keys) | `~11 ms` | `6.9 ms` | **`6.4 ms`** | `+6.4 ms` |
| `app` -> `window` (`SlideEditor::new` Home Screen) | `102.0 ms` | `56.3 ms` | **`59.1 ms`** | **-42.9 ms (-42.1%)** |
| `window` -> `first-frame` (**TTFF**) | `271.6 ms` *(from `main`)* | `235.1 ms` | **`171.6 ms`** *(from OS create!)* | **`+5.3 ms`** |
| `first-frame` -> `second-frame` (**TTI**) | `283.8 ms` *(from `main`)* | `250.4 ms` | **`187.1 ms`** *(from OS create!)* | `+15.5 ms` |
| **Total Warm Process Wall (Median, 9 warm runs)** | **`371.8 ms`** | `312.4 ms` | **`250.6 ms`** *(P95: `254.3 ms`, StdDev: `3.7 ms`)* | **-121.2 ms (-32.6%)** |

---

## 3. All Blocking Startup Work Removed or Deferred

1. **DirectWrite Font Cache Service RPC (`checkForUpdates = true`):** changed to `false` in `forks/gpui-pre-windows/src/direct_write.rs`.
2. **Eager D3D11 Emoji Rasterization Shaders:** deferred behind `OnceLock<EmojiPipeline>` in `forks/gpui-pre-windows/src/direct_write.rs`.
3. **Double `all_font_names()` Enumeration Before First Frame:** deferred in `metafile_fonts.rs` (`OnceLock` reusing `shape_view`) and skipped completely on Home Screen & PDF open via `Resources::empty(cx)` / `Fonts::empty()`.
4. **All 4 Format Drivers Prepared on Empty Home Screen:** skipped in `SlideEditor::new`; `SlideEditor::load` prepares ONLY the active format driver via `format::kind_for_model`.
5. **Eager GearOffice AI Credential Vault (`CredReadW`) & TLS Prewarm:** moved strictly on-demand when opening the AI pane.
6. **Pre-GPUI `reg.exe` Subprocesses (`open_with::register`):** deferred 4s post-startup on a background thread and cached by executable path (0 `reg.exe` spawns on repeat launches).
7. **Unconditional `settings.txt` Rewrite on Launch:** fast-path zero disk writes when `app.last-started-version` matches and no legacy plaintext `ai.api_key` exists.
8. **Synchronous `recent_files::load()` on UI Thread:** loaded asynchronously via `cx.background_executor().spawn(...)`.
9. **Upstream `font_setup_dialog` 5-Second Timer (`all_font_names` + `curl`):** gated behind `product::UPSTREAM_UPDATES`.

---

## 4. Remaining Startup Cost Breakdown (Warm TTFF = `171.6 ms`)

- `DirectXDevices::new` (D3D11 + DXGI hardware device): **`~60 ms`** (`35%`)
- `SlideEditor::new` + GPUI window/DirectComposition swapchain setup: **`~59 ms`** (`34%`)
- Windows PE loader + CRT to `main()`: **`~15 ms`** (`9%`)
- `gpui_kit::init` + theme + keybindings: **`~18 ms`** (`10%`)
- `CreateWindowExW` + `IDropTargetHelper` + icon + first paint: **`~19 ms`** (`11%`)
