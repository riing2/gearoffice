# GEARSHELL 3.0 FOUNDATION – UNIFIED COMMAND ROUTER & WORKSPACE CONTRACT REPORT

**Date:** 2026-12-13  
**Repository:** `https://github.com/riing2/gearoffice`  
**Baseline:** `1b3a6ee0366152180f439845ae056615a183ec50`

---

## 1. Shared IME-Safe & Modal-Safe Command Router (§16 & §17)

- **[commands.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-shell/src/commands.rs)** & **[lib.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-shell/src/lib.rs)**:
  - Added `ShortcutInputContext { modal_dialog_open, in_text_input, ime_composing }` and `CommandRouter::dispatch_keyboard_shortcut()`.
  - Unifies `Ctrl+S`, `Ctrl+Shift+S`, `Ctrl+Z`, `Ctrl+Y`, and `Ctrl+Shift+Z` routing across all 4 domains (`Writer`, `Spreadsheet`, `Presentation`, `Pdf`) while guaranteeing:
    - Modal dialogs and active Vietnamese/CJK IME composition are never interrupted.
    - `Ctrl+S` and `Ctrl+Shift+S` always route cleanly even when an inline text input has focus.
    - Domain isolation prevents Writer commands from routing into Spreadsheet, Presentation, or PDF sessions.

## 2. Verified Results & Remaining `ibis-*` Application Cutover (§18 & §19)

- `gear-shell`: **PASS 3/3 (`0.00 s`)** — ZERO `ibis-*` dependencies.
- **Actual Application Root:** `GearOffice.exe` still boots from `crates/ibis-office-app` + `crates/ibis-office-shell` while `crates/gear-app` and `crates/gear-shell` hold the independent lifecycle, command router, recovery, and security contracts. Default entry-point cutover remains gated until native GPUI workspaces for Word, Spreadsheet, Presentation, and PDF reach verified GUI parity.
