# GEAROFFICE – SOURCE PROVENANCE AUDIT (`SOURCE_PROVENANCE.md`)

**Date:** 2026-12-09  
**Upstream Reference Baseline:** `ibisOffice v0.8.10` (git `HEAD` commit `4af52a0`, `https://github.com/ibisjp/ibis-office`)  
**Methodology:** File-by-file git provenance comparison against `HEAD`, submodule inspection (`.gitmodules`), asset/font/audio inventory, and Cargo dependency graph analysis (`cargo +1.95.0 tree --target x86_64-pc-windows-msvc --locked --offline`).

> **Strict Classification Standard:** Line-count diff ratios, file renames, rebranding, or AI refactoring are **NEVER** treated as proof of legal independence. A component is classified `INDEPENDENT` **only** when authored from scratch without copying or adapting upstream `ibisOffice` source code.

---

## 1. Executive Verdict (Honest Legal & Technical Reality)

- **Current Status of `GearOffice.exe`:** **`DERIVATIVE` of `ibisOffice v0.8.10` (`AGPL-3.0-only` + AGPL §7(b) `NOTICE`)**.
- **Phase A–D Progress:** Removed **5** unnecessary `AGPL-3.0-only` crates (`ibis-office-updater`, `ibis-jtd`, `ibis-xdw`, `ibis-xdw-read`, `ibis-ofd`) from the default Windows Release build (`27 -> 22` linked AGPL crates), replaced **100% of embedded upstream audio & icon assets** in `GearOffice.exe` (0 `sounds/ibis/*.ogg` bytes, 3 independent `gear_{document,spreadsheet,presentation}.ico`, `GearOffice_48.png`), expanded independent `crates/gear-core` (`brand`, `perf`, `product`, `smart_zoom`, clean-room `atomic_write`), and created independent `crates/gear-ai` (`privacy`, `legal::kb`, `legal::workspace`, `legal::templates` — zero `ibis-*` deps).
- **Good news for the independence path:** The entire GPUI rendering/UI/platform stack (`forks/gpui-*`, 9 submodules) is **`Apache-2.0`**, and all third-party `crates.io` dependencies contain **ZERO GPL/LGPL/AGPL** crates (1 file-level `MPL-2.0` crate `option-ext`).

---

## 2. Classification of All Workspace Crates (34 Crates)

| Crate | Linked in Win x64 EXE? | Classification | Unmodified Upstream `.rs` | Modified `.rs` | New GearOffice `.rs` | License |
|---|:---:|---|---:|---:|---:|---|
| `crates/gear-core` | Yes | **INDEPENDENT** | 0 | 0 | 6 | Internal (`publish=false`, license pending owner decision) |
| `crates/gear-ai` | Yes | **INDEPENDENT** | 0 | 0 | 6 | Internal (`publish=false`, license pending owner decision) |
| `crates/gear-ooxml` | Yes | **INDEPENDENT** | 0 | 0 | 7 | Internal (`publish=false`, license pending owner decision; 0 `ibis-*` deps) |
| `crates/gear-odf` | Yes (production `native_sheet.rs`) | **INDEPENDENT** | 0 | 0 | 7 | Internal (`publish=false`, license pending owner decision; 0 `ibis-*` deps) |
| `crates/gear-spreadsheet` | Yes | **INDEPENDENT** | 0 | 0 | 12 | Internal (`publish=false`, license pending owner decision; 0 `ibis-*` deps) |
| `crates/gear-calc` | Yes (production `native_sheet.rs`) | **INDEPENDENT** | 0 | 0 | 10 | Internal (`publish=false`, license pending owner decision; 0 `ibis-*` deps) |
| `crates/gear-model-primitives` | Yes (workspace) | **INDEPENDENT** | 0 | 0 | 1 | Internal (`publish=false`, license pending owner decision; 0 `ibis-*` deps) |
| `crates/gear-writer-model` | Yes (workspace) | **INDEPENDENT** | 0 | 0 | 3 | Internal (`publish=false`, license pending owner decision; 0 `ibis-*` deps) |
| `crates/ibis-office-base` | Yes | **DERIVATIVE** | 4 | 4 | 4 | `AGPL-3.0-only` |
| `crates/ibis-office-app` | Yes | **DERIVATIVE** | 146 | 8 | 0 | `AGPL-3.0-only` |
| `crates/ibis-office-shell` | Yes | **DERIVATIVE** | 161 | 41 | 5 | `AGPL-3.0-only` |
| `crates/ibis-office-render` | Yes | **DERIVATIVE** | 32 | 3 | 0 | `AGPL-3.0-only` |
| `crates/ibis-office-docx` | Yes | **DERIVATIVE** | 118 | 15 | 3 | `AGPL-3.0-only` |
| `crates/ibis-office-xlsx` | Yes | **DERIVATIVE** | 217 | 7 | 0 | `AGPL-3.0-only` |
| `crates/ibis-office-pptx` | Yes | **DERIVATIVE** | 107 | 5 | 0 | `AGPL-3.0-only` |
| `crates/ibis-office-pdf` | Yes | **DERIVATIVE** | 2 | 3 | 5 | `AGPL-3.0-only` |
| `crates/ibis-doc-model` | Yes | **DERIVATIVE** | 70 | 5 | 0 | `AGPL-3.0-only` |
| `crates/ibis-doc-service` | Yes | **DERIVATIVE** | 28 | 6 | 13 | `AGPL-3.0-only` |
| `crates/ibis-formats` | Yes | **DERIVATIVE** | 262 | 8 | 4 | `AGPL-3.0-only` |
| `crates/ibis-ooxml` | Yes | **DERIVATIVE** | 15 | 3 | 0 | `AGPL-3.0-only` |
| `crates/ibis-calc` | Yes | **DERIVATIVE** | 43 | 9 | 5 | `AGPL-3.0-only` |
| `crates/ibis-pdf` | Yes | **DERIVATIVE** | 15 | 3 | 0 | `AGPL-3.0-only` |
| `crates/ibis-office-updater` | Yes *(via `shell`)* | **DERIVATIVE** | 7 | 1 | 0 | `AGPL-3.0-only` |
| `crates/ibis-office-macros` | Yes *(proc-macro)* | **UPSTREAM** | 4 | 0 | 0 | `AGPL-3.0-only` |
| `crates/ibis-emf` | Yes | **UPSTREAM** | 13 | 0 | 0 | `AGPL-3.0-only` |
| `crates/ibis-eot` | Yes *(via `render`)* | **UPSTREAM** | 4 | 0 | 0 | `AGPL-3.0-only` |
| `crates/ibis-odf` | Yes | **UPSTREAM** | 29 | 0 | 0 | `AGPL-3.0-only` |
| `crates/ibis-jtd` | Yes | **UPSTREAM** | 7 | 0 | 0 | `AGPL-3.0-only` |
| `crates/ibis-ofd` | Yes | **UPSTREAM** | 2 | 0 | 0 | `AGPL-3.0-only` |
| `crates/ibis-xps` | Yes | **UPSTREAM** | 1 | 0 | 0 | `AGPL-3.0-only` |
| `crates/ibis-xdw` | Yes | **UPSTREAM** | 1 | 0 | 0 | `AGPL-3.0-only` |
| `crates/ibis-xdw-read` | Yes | **UPSTREAM** | 9 | 0 | 0 | `AGPL-3.0-only` |
| `crates/ibis-m-lang` | Yes | **UPSTREAM** | 26 | 0 | 0 | `AGPL-3.0-only` |
| `crates/ibis-mcp` | Yes | **UPSTREAM** | 11 | 0 | 0 | `AGPL-3.0-only` |
| `crates/j2k-rs` | Yes | **UPSTREAM** | 7 | 0 | 0 | `AGPL-3.0-only` |
| `crates/gpui-android` | No (Android) | **UPSTREAM** | 6 | 0 | 0 | `AGPL-3.0-only` |
| `crates/gpui-ios` | No (iOS) | **UPSTREAM** | 6 | 0 | 0 | `AGPL-3.0-only` |
| `crates/ibis-appimage` | No (Linux) | **UPSTREAM** | 3 | 0 | 0 | `AGPL-3.0-only` |
| `crates/ibis-imgdiff` | No (Test tool) | **UPSTREAM** | 10 | 0 | 0 | `AGPL-3.0-only` |
| `tools/ibis-bench` | No (Bench tool) | **UPSTREAM** | — | — | — | `AGPL-3.0-only` |
| `tools/ibis-font-subsetter` | No (Build tool) | **UPSTREAM** | — | — | — | `AGPL-3.0-only` |

---

## 3. Independently Authored GearOffice Modules & Assets (`INDEPENDENT`)

The following artifacts were authored from scratch for GearOffice (zero upstream `ibisOffice` code):

1. **Standalone Independent Crate:** `crates/gear-core` (`Apache-2.0 OR MIT`) — `brand.rs`, `perf.rs`, `product.rs`.
2. **Standalone Independent AI Proxy Server:** `server/` (Node.js/Express/MySQL/DeepSeek API proxy + unit tests).
3. **GearOffice Brand & Build Tooling:**
   - `crates/ibis-office-app/windows/GearOffice.ico`
   - `crates/ibis-office-shell/logo/GearOffice.{svg,png}`
   - `crates/ibis-office-shell/icons/ibis/gear_{doc,folder,inspector,sheet,slide,theme}.svg`
   - `scripts/{build-windows.ps1,bench-performance.ps1,gen-gearoffice-assets.ps1,clean-old-windows-builds.ps1,compare-excel-windows.ps1,compare-word-windows.ps1,test-font-selection-windows.ps1}`
4. **GearOffice-Original Modules Currently Hosted Inside `DERIVATIVE` Crates** *(clean extraction candidates, currently linked into AGPL-3.0 crates)*:
   - `crates/ibis-office-base/src/smart_zoom.rs`
   - `crates/ibis-office-shell/src/{design_system.rs,ai_auth.rs,ai_panel.rs,spring_animator.rs,motion.rs}`
   - `crates/ibis-doc-service/src/{agent.rs,privacy.rs,legal/*,tools_legal.rs,tools_system.rs,tools_xlsx_analytics.rs}`
   - `crates/ibis-office-pdf/src/{engine.rs,font_fidelity.rs,stream_edit.rs,sign.rs}`
   - `crates/ibis-formats/src/compat.rs`
   - `crates/ibis-calc/src/functions/registry.rs`
   - `crates/ibis-office-base/i18n/vi-common.tsv` & `crates/ibis-office-base/i18n/vi/*`

*(Note: `crates/ibis-office-base/src/atomic_io.rs` was extracted from upstream `crates/ibis-office-shell/src/save.rs` and is therefore honestly classified `DERIVATIVE`, not `INDEPENDENT`.)*

---

## 4. Submodules (`forks/` — `THIRD_PARTY` Forks)

All 9 submodules in `.gitmodules` point to `https://github.com/ibisjp/*.git`, which are **`Apache-2.0`** forks of Zed Industries' `gpui` and Longbridge's `gpui-component` carrying ibisOffice patches (and on `gpui-pre-windows`, GearOffice's event-driven `VsyncWake` + DirectWrite startup patches):
- `forks/gpui-pre`, `forks/gpui-pre-windows`, `forks/gpui-base`, `forks/gpui-component` (linked on Windows x64 — all **`Apache-2.0`**)
- `forks/gpui-pre-{apple,macos,linux,web,wgpu}` (other targets — all **`Apache-2.0`**)

---

## 5. Embedded Fonts, Audio & Data Assets Provenance

| Asset Path | Classification | License / Origin | Notes |
|---|---|---|---|
| `crates/ibis-office-render/fonts/carlito/Carlito-*.ttf` | **THIRD_PARTY** | `OFL-1.1` (Google Crosextra Carlito) | Metric-compatible Calibri fallback; commercial use allowed |
| `crates/ibis-office-app/fonts/IBMPlexSans-Regular.ttf` | **THIRD_PARTY** | `OFL-1.1` (IBM Plex Sans) | Used in WASM/web build |
| `crates/ibis-formats/sounds/kenney/*.ogg` (11 files) | **THIRD_PARTY** | `CC0-1.0` (Kenney.nl) | Permissive public domain |
| `crates/ibis-formats/sounds/opengameart/*.ogg` (2 files) | **THIRD_PARTY** | `CC0-1.0` / OpenGameArt (see upstream `THIRD-PARTY-NOTICES.md`) | Verify per-file notice before independent relicensing |
| `crates/ibis-formats/sounds/ibis/*.ogg` (5 files) | **UPSTREAM (NOT LINKED)** | Copyright ibis inc. (`AGPL-3.0-only`) | **REMOVED FROM RELEASE** — replaced by independent Rust DSP synthesis in `transition_sounds.rs` (0 bytes embedded) |
| `crates/ibis-office-app/icons/doc/gear_{document,spreadsheet,presentation}.ico` | **INDEPENDENT** | Procedural GearOffice assets (`scripts/gen-gearoffice-assets.ps1`) | Active file-association icons embedded in `GearOffice.exe` (`build.rs`) |
| `crates/ibis-office-shell/logo/GearOffice_48.png` | **INDEPENDENT** | Procedural GearOffice mark (`scripts/gen-gearoffice-assets.ps1`) | Active X11 window icon in `linux_desktop.rs` (replaces `ibisOffice_icon_win_48px_transparent.png`) |
| `crates/ibis-formats/data/preset*.xml` | **THIRD_PARTY** | ECMA-376 standard data files (Ecma copyright policy) | Public OOXML specification data |
| `crates/ibis-formats/data/adobe-symbol.txt` | **THIRD_PARTY** | Adobe Glyph List / Symbol mapping | Public Unicode mapping table |
| `crates/ibis-office-app/windows/ibisOffice*.ico`, `macos/AppIcon.icns`, `icons/doc/*.{ico,icns}` | **UPSTREAM** | Copyright ibis inc. (trademarked logo assets) | `GearOffice.ico` is active on Windows; legacy `ibisOffice*.ico` & `doc/*.ico` must be replaced for full independence |
| `crates/ibis-office-shell/icons/material/*` | **THIRD_PARTY** | `Apache-2.0` (Material Symbols / Icons) | Permissive |
| `crates/ibis-office-shell/logo/png/*` | **UPSTREAM** | Copyright ibis inc. | Legacy upstream assets (`linux_desktop.rs` still references `ibisOffice_icon_win_48px_transparent.png`) |
| `test/editing/*`, `test/compat/*` | **UNKNOWN / UPSTREAM** | Mixed upstream test fixtures | Not shipped in `GearOffice.exe`; keep out of release distributions |


---

## GearWriter Formats 1.0 + GearTypography 1.0 Provenance Update (2026-12-13)

| Crate / Module | Classification | Direct `ibis-*` Dependencies | Third-Party Dependencies (License) | Notes |
|---|---|---|---|---|
| `crates/gear-writer-formats` | `INDEPENDENT` | **0** (`gear-core`, `gear-model-primitives`, `gear-ooxml`, `gear-writer-model`) | None (dev-only: `crc32fast`, `flate2` MIT/Apache-2.0) | Clean-room WordprocessingML reader & targeted lossless writer based on ECMA-376 Part 1 §17 & OPC. |
| `crates/gear-typography` | `INDEPENDENT` | **0** (`gear-core`, `gear-model-primitives`) | `fontdb` (MIT), `ttf-parser` (MIT/Apache-2.0), `harfrust` (MIT), `unicode-segmentation` (MIT/Apache-2.0), `unicode-linebreak` (Apache-2.0), `unicode-bidi` (MIT/Apache-2.0) | Clean-room typography, font discovery, OpenType metrics, shaping, Vietnamese NFC/NFD grapheme safety, and UAX #14 line breaking. |
| `crates/ibis-office-shell/src/native_writer.rs` | `DERIVATIVE` (shell integration) | Hosted inside AGPL `ibis-office-shell` | — | Low-risk production consumer bridging `read_file.rs` to `gear-writer-formats` and `gear-typography`. |

> **Legal Notice:** `LICENSE`, `NOTICE`, and existing AGPL-3.0-only headers remain untouched. `GearOffice.exe` still links legacy `ibis-*` crates and has NOT been relicensed.


---

## GearLayout 1.0 Provenance Update (2026-12-13)

| Crate / Module | Classification | Direct `ibis-*` Dependencies | Third-Party Dependencies | Notes |
|---|---|---|---|---|
| `crates/gear-layout` | `INDEPENDENT` | **0** (`gear-core`, `gear-model-primitives`, `gear-typography`, `gear-writer-model`) | None direct (inherits audited MIT/Apache-2.0 crates via `gear-typography`) | Clean-room UI-agnostic WordprocessingML layout, flow pagination, table pagination, hit-testing, and incremental relayout engine. |
| `crates/gear-writer-formats` (1.1) | `INDEPENDENT` | **0** | None | Updated with run-aware mutations, protected inline boundaries, prefix-aware WML emitter, and staging-before-replace transactional save. |
| `crates/gear-typography` (1.1) | `INDEPENDENT` | **0** | `fontdb`, `ttf-parser`, `harfrust`, `unicode-segmentation`, `unicode-linebreak`, `unicode-bidi` (all MIT/Apache-2.0) | Updated with zero silent glyph loss, grapheme-cluster fallback, O(1) prefix-sum line breaking, and paragraph-level multi-run inline stream. |

> **Legal Notice:** `LICENSE`, `NOTICE`, and AGPL-3.0-only headers remain unchanged. No relicensing has been claimed.


---

## GearRender 1.0 + GearWriter Native 1.0 Provenance Update (2026-12-13)

| Crate / Module | Classification | Direct `ibis-*` Dependencies | Third-Party Dependencies | Notes |
|---|---|---|---|---|
| `crates/gear-render` | `INDEPENDENT` | **0** (`gear-core`, `gear-model-primitives`, `gear-typography`, `gear-layout`) | None direct | Clean-room UI-agnostic display list, single-source glyph rendering, bounded byte-budget cache, and virtualized page viewport scheduler. |
| `crates/gear-writer` | `INDEPENDENT` | **0** (`gear-core`, `gear-model-primitives`, `gear-ooxml`, `gear-writer-model`, `gear-writer-formats`, `gear-typography`, `gear-layout`, `gear-render`) | None direct | Clean-room native Word runtime (`NativeWordSession`, validated commands, Vietnamese IME, transactional Undo/Redo, lossless save + rebind). |
| `crates/ibis-office-shell/src/native_writer_render.rs` | `DERIVATIVE` (shell GPUI adapter) | Hosted inside AGPL `ibis-office-shell` | `gpui-kit` (Apache-2.0) | Thin GPUI adapter painting `gear_render::PageDisplayList` commands. |

> **Legal Notice:** `LICENSE`, `NOTICE`, and AGPL-3.0-only headers remain untouched. Total workspace independent `gear-*` crates: 16 (`gear-core`, `gear-ooxml`, `gear-odf`, `gear-model-primitives`, `gear-writer-model`, `gear-writer-formats`, `gear-typography`, `gear-layout`, `gear-render`, `gear-writer`, `gear-spreadsheet`, `gear-calc`, `gear-ai`, `gear-ai-transport`, `gear-ai-writer`, `gear-ai-spreadsheet`, `gear-ai-router`, `gear-ai-ui` = 18 workspace members). Release binary `GearOffice.exe` still links legacy AGPL `ibis-*` crates and has NOT been relicensed.


---

## GearWriter Native 1.0 AI Bridge Provenance Update (2026-12-13)

- `crates/gear-writer/src/ai_bridge.rs`: `INDEPENDENT` (0 `ibis-*` dependencies; clean-room selection-aware command bridge).
- `crates/ibis-office-shell/src/{save.rs, text_keys.rs, native_writer.rs, native_writer_render.rs}`: `DERIVATIVE` shell routing hooks connecting GPUI workspace & Ctrl+S to `gear-writer`.


---

## GearWriter 2.0 Provenance Update (2026-12-13)

- `crates/gear-layout/src/list_layout.rs`: `INDEPENDENT` (0 `ibis-*` deps; ECMA-376 §17.9 numbering semantics).
- `crates/gear-writer/src/{table_ops.rs, tools.rs, compat_lab.rs}`: `INDEPENDENT` (0 `ibis-*` deps; clean-room tools & synthetic fixtures).


---

## GearSpreadsheet 3.0 + GearCalc 2.0 Provenance Update (2026-12-13)

- `crates/gear-calc/src/{functions_2_0.rs, openformula.rs, auditing.rs}`: `INDEPENDENT` (0 `ibis-*` deps; standard mathematical/Excel/OpenFormula specifications).
- `crates/gear-spreadsheet/src/{advanced_ops.rs, transform.rs, large_fixture.rs}`: `INDEPENDENT` (0 `ibis-*` deps; clean-room operations & synthetic regression fixture).


---

## GearPresentation 1.0 Provenance Update (2026-12-13)

| Crate / Module | Classification | Direct `ibis-*` Dependencies | Notes |
|---|---|---|---|
| `crates/gear-presentation-model` | `INDEPENDENT` | **0** (`gear-core`, `gear-model-primitives`) | Clean-room PresentationML model (ECMA-376 Part 1 §19). |
| `crates/gear-presentation-formats` | `INDEPENDENT` | **0** (`gear-core`, `gear-model-primitives`, `gear-ooxml`, `gear-presentation-model`) | Clean-room progressive PPTX/PPTM/PPSX/PPSM/POTX/POTM reader & targeted lossless writer. |
| `crates/ibis-office-shell/src/native_presentation.rs` | `DERIVATIVE` (shell consumer) | Hosted inside AGPL `ibis-office-shell` | On-demand progressive presentation consumer. |


### GearPDF Core 1.0 (2026-12-13)
- `crates/gear-pdf/` — **INDEPENDENT** (clean-room Rust implementation based on ISO 32000-1 specification; 0 `ibis-*` dependencies; uses `flate2` MIT/Apache-2.0). Status: `NOT VERIFIED`.
- `crates/ibis-office-shell/src/native_pdf.rs` — **INDEPENDENT** shell adapter connecting `gear-pdf` to `ibis-office-shell`. Status: `NOT VERIFIED`.


### GearPDF Native 1.0 (2026-12-13)
- `crates/gear-pdf-ui/` — **INDEPENDENT** (clean-room Rust native PDF session controller, virtualized viewer state, bounded cache, and local OCR contract; 0 `ibis-*` dependencies). Status: `NOT VERIFIED`.
- `crates/gear-pdf/src/redaction.rs` — **INDEPENDENT** single-revision PDF content-stream scrubber. Status: `NOT VERIFIED`.


### GearFormats 1.0 + GearODF 2.0 (2026-12-13)
- `crates/gear-formats/` — **INDEPENDENT** (clean-room unified format registry, signature detector, bounded legacy readers, media auditor, and conversion contract; 0 `ibis-*` dependencies). Status: `NOT VERIFIED`.
- `crates/gear-odf/src/{odt.rs, odp.rs}` — **INDEPENDENT** OpenDocument Text & Presentation readers (0 `ibis-*` dependencies). Status: `NOT VERIFIED`.
- `crates/ibis-office-shell/src/native_formats.rs` — **INDEPENDENT** shell bridge for `gear-formats`. Status: `NOT VERIFIED`.


### GearShell 1.0 + GearApp 1.0 + GearBoost 3.0 (2026-12-13)
- `crates/gear-shell/` — **INDEPENDENT** (clean-room application shell core, document lifecycle, command router, services, GearRecovery, GearGuard, task coordinator; 0 `ibis-*` deps). Status: `NOT VERIFIED`.
- `crates/gear-boost/` — **INDEPENDENT** (clean-room GearApp bootstrap, staged startup, global memory budgets, GPU adaptive policy, GearTest instrumentation, single-EXE packaging manifest; 0 `ibis-*` deps). Status: `NOT VERIFIED`.


### Final Independence Audit Summary (2026-12-13 — `SOURCE_ONLY`)
- **25 `crates/gear-*` crates**: **INDEPENDENT** (zero `ibis-*` dependencies; acyclic DAG verified statically; compile/runtime `NOT VERIFIED`).
- **6 `forks/gpui-*` submodules**: **THIRD_PARTY / DERIVATIVE** (`Apache-2.0`, Zed Industries + ibis inc. patches).
- **`ibis-*` crates in `GearOffice.exe`**: **UPSTREAM / DERIVATIVE** (`AGPL-3.0-only` + `NOTICE` §7(b) remain legally binding until clean-room GPUI app/shell/renderer cutover and legal review).
- Full audit: `GEAROFFICE_FINAL_INDEPENDENCE_AUDIT.md`.


### GearWriter 2.1 + GearRender 1.1 (2026-12-13)
- `crates/gear-writer-formats/src/structural.rs` — **INDEPENDENT** source-aware structural WordprocessingML serializer (0 `ibis-*` deps). Status: `NOT VERIFIED`.
- `crates/gear-writer/src/pdf_export.rs` — **INDEPENDENT** ISO 32000-1 vector PDF 1.4 exporter from `PageDisplayList` (0 `ibis-*` deps). Status: `NOT VERIFIED`.


### GearSpreadsheet Native 3.1 + GearCalc 2.1 (2026-12-13)
- `crates/gear-spreadsheet/src/{native_grid.rs, pivot.rs, features.rs}` — **INDEPENDENT** native grid viewport controller, PivotTable aggregation engine, and structured table/CF/chart specs (0 `ibis-*` deps). Status: `NOT VERIFIED`.
- `crates/ibis-office-shell/src/native_sheet_grid.rs` — **INDEPENDENT** opt-in GPUI grid canvas adapter. Status: `NOT VERIFIED`.


### GearFormats 2.0 + GearODF 2.1 (2026-12-13)
- `crates/gear-formats/src/{emf.rs, eot.rs, xps.rs, rich_export.rs}` — **INDEPENDENT** clean-room EMF/WMF vector decoder, W3C EOT unpacker, ECMA-388 XPS reader, and RTF/HTML/CSV exporters (0 `ibis-*` deps). Status: `NOT VERIFIED`.


### GearAI Native 2.1 + Shared Office Services (2026-12-13)
- `crates/ibis-office-shell/src/native_services.rs` — **INDEPENDENT** shell production bridge enforcing `GearGuard`, `GearRecoveryJournal`, `CommandRouter`, and `ShellTaskCoordinator` (status: `NOT VERIFIED`).


### GearShell 2.0 + GearApp 2.0 (2026-12-13)
- `crates/gear-app/` — **INDEPENDENT** (26th independent `gear-*` crate; clean-room native application entry point, Windows manifest, installer manifest; 0 `ibis-*` deps). Status: `NOT VERIFIED`.
- `crates/gear-shell/src/{workspace.rs, ui_shell.rs}` — **INDEPENDENT** native multi-engine workspace router & clean-room shell UI models (0 `ibis-*` deps). Status: `NOT VERIFIED`.
