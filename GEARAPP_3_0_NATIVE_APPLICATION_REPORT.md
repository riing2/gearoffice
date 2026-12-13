# GEARAPP 3.0 – NATIVE APPLICATION REPORT

- **Date:** 2026-12-13
- **Crate:** `crates/gear-app/` (Binary: `GearOffice-native`; ZERO direct or transitive `ibis-*` dependencies)
- **Production Default Binary:** `ibis-office-app` (`GearOffice.exe`) remains the default production root until all 4 domains reach verified interactive GUI parity.

## 1. Upgrade Summary (`crates/gear-app/Cargo.toml` + `crates/gear-app/src/main.rs`)

- Added `gpui-kit = { workspace = true }` (Apache-2.0/MIT) to `crates/gear-app/Cargo.toml`.
- Replaced the CLI-only stub in `crates/gear-app/src/main.rs` with an actual GPUI desktop application (`gpui_kit::application().run(...)`) hosting `GearAppShellView: Render + Focusable`:
  - **Stage 1 (`bootstrap_minimal`):** Zero eager Word, Spreadsheet, Presentation, PDF, font database, or AI initialization.
  - **Stage 2 & 3 (Window + Interactive Home):** Launches a centered `1200x780` GPUI window (`cx.open_window`) and calls `bootstrap.mark_interactive_home_ready()` ONLY inside `GearAppShellView::new` after window creation.
  - **Interactive Shell UI:** Brand top bar (`ModuleAccentPalette::for_domain`), clickable Document Tab Strip (`activate_tab` + dirty `•` badge), Dark/Light theme toggle, context-aware Ribbon strip (`ShellWindowState::ribbon_tabs_for_domain`), Recent Documents lazy opener, active authoritative native engine summary (Writer / Spreadsheet OOXML & ODF / Presentation / PDF), and Status Bar.
  - **Keyboard Dispatch:** `on_key_down` routes directly through `NativeWorkspaceRouter::dispatch_keyboard_shortcut()` (including `Ctrl+S` -> `save_document`).
  - **Non-GUI CI Smoke Flag:** `--headless-smoke` exercises `GearAppBootstrap` + `NativeWorkspaceRouter` without opening a desktop window.

## 2. Verification Status

| Check | Status | Notes |
|---|---|---|
| `cargo +1.95.0 check -p gear-app` | **PASS (0 errors)** | Verified on Windows 11 with Rust `1.95.0`, `CARGO_INCREMENTAL=0` |
| Zero `ibis-*` dependencies in `crates/gear-app/Cargo.toml` | **PASS** | Only `gear-*` + `gpui-kit` |
| Live interactive GUI launch & startup benchmark of `GearOffice-native.exe` | **NOT VERIFIED** | Release binary build & live GUI launch not executed in this milestone |
| Full interactive canvas editing for all 4 domains inside `GearAppShellView` | **PARTIAL / NOT VERIFIED** | `GearAppShellView` hosts authoritative sessions & summary/Home shell; interactive canvas views remain hosted in `ibis-office-app` (`GearOffice.exe`) until full parity cutover |
