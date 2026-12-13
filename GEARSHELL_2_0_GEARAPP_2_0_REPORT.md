# GEARSHELL 2.0 + GEARAPP 2.0 REPORT

**Date:** 2026-12-13  
**Mode:** `SOURCE_ONLY` (DO NOT BUILD, DO NOT COMPILE, DO NOT TEST)  
**Verification Status:** `NOT VERIFIED`

---

## 1. Independent Application Crate (`crates/gear-app/` — `0` `ibis-*` Dependencies)

- Created clean-room `crates/gear-app/` with:
  - **`Cargo.toml`**: Defines `[[bin]] name = "GearOffice-native"` depending strictly on `gear-core`, `gear-boost`, `gear-shell`, `gear-formats`, `gear-ai-router` (coexists safely alongside legacy `ibis-office-app`'s `GearOffice.exe` until verified GPUI cutover, avoiding Cargo duplicate binary collisions while keeping a single unified All-in-One target).
  - **`src/main.rs`**: Actual independent entry point executing `GearAppBootstrap::bootstrap_minimal()` → `mark_interactive_home_ready()` → local `GearRecoveryJournal::discover_crash_journals()` → `NativeWorkspaceRouter::open_file()` with `GearGuard` enforcement, `StartupStage::OnDemandDocumentEngine` tracking, and per-document worker cancellation on exit.
  - **`app.manifest` & `packaging/installer-manifest.json`**: Windows Per-Monitor V2 DPI-aware, UTF-8 `activeCodePage`, `longPathAware` manifest and unified single-installer file association spec (no installer built; `LICENSE` and `NOTICE` preserved).

---

## 2. GearShell 2.0 Native Workspace & UI State (`crates/gear-shell/`)

- **`src/workspace.rs` (`NativeWorkspaceRouter`, `NativeDocumentSession`)**:
  - Routes `Writer -> NativeWordSession`, `Spreadsheet -> NativeSpreadsheetGridState`, `Presentation -> PresentationDocument`, `PDF -> NativePdfSession` via content-first `gear-formats::detect_format_from_file`.
  - **ZERO dependency on `ibis-doc-model::Presentation`**!
  - Enforces `GearGuard` on open, `ShellTaskCoordinator` cancellation on close, external modification conflict checks, and authoritative transactional Save.
- **`src/ui_shell.rs` (`ShellWindowState`, `ModuleAccentPalette`, `RibbonTabModel`, `ShellDialogKind`, `StatusBarModel`)**:
  - Clean-room UI state & Liquid Glass brand accent models for Home Screen, Document Tabs, Context-Aware Ribbon, Dialogs (`UnsavedChangesConfirm`, `PasswordPrompt`, `ExternalModificationPrompt`, `FormatConversionWarning`, `PrintDialog`), Status Bar, Theme/Liquid Glass modes. Zero copied/renamed derivative `ibis-office-shell` UI code.

---

## 3. Actual `GearBoost` Production Call Sites

- **`crates/gear-app/src/main.rs`**: Calls `GearAppBootstrap::bootstrap_minimal()`, `mark_interactive_home_ready()`, `recovery.discover_crash_journals()`, `startup.mark_subsystem_initialized(...)`, and `workspace.close_document(...)`.
- **`crates/ibis-office-app/src/main.rs`**: Initializes `ibis_office_shell::native_services::shared_app_runtime()` (`GearAppBootstrap::bootstrap_minimal()`) before `ibis_office_app::run_native()`.
- **`crates/ibis-office-shell/src/editor.rs`**: Calls `native_services::enforce_gearguard_on_document_open(&path)` on every opened file.
- **`crates/ibis-office-shell/src/ai_panel.rs`**: Calls `native_ai_bridge::sanitize_outbound_ai_context()` on every outbound AI turn.

---

## 4. Exact Remaining Legacy Consumers & Production Call Paths

| Legacy Crate | Current Production Call Path | Status |
|---|---|---|
| `ibis-office-app` | `GearOffice.exe` default GPUI window loop (`run_native()`) | Active default until `gear-app` GPUI window cutover is verified |
| `ibis-office-shell` | Live GPUI ribbon, tabs, Liquid Glass paint, `SlideEditor` | Active default; calls `native_services`, `native_ai_bridge`, `native_writer`, `native_sheet`, `native_pdf` |
| `ibis-office-docx` / `ibis-office-xlsx` / `ibis-office-pptx` / `ibis-office-pdf` | Format-specific GPUI canvases (`sheet_view.rs`, legacy Word/PPT/PDF views) | Active fallback while native GPUI canvases remain opt-in / `NOT VERIFIED` |
| `ibis-office-render` / `ibis-doc-model` / `ibis-office-base` / `ibis-office-macros` | Shared legacy rendering & UI model | Retained for legacy canvases until verified parity |
| `ibis-doc-service` / `ibis-mcp` | Legacy document service & `--mcp` mode | Retained until retired or migrated |

- **Verification Status:** `NOT VERIFIED` (`SOURCE_ONLY` mode).
- **Legal Status:** `LICENSE` (`AGPL-3.0-only`) and `NOTICE` remain completely intact.
