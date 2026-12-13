# GEAROFFICE FINAL INDEPENDENCE AUDIT

**Date:** 2026-12-13  
**Mode:** `SOURCE_ONLY` (Static manifest & source audit ONLY; no `cargo build`, `cargo check`, `cargo tree`, or release binary resolution executed)  
**Dependency Resolution / Release Link Graph Status:** `NOT VERIFIED`  
**Overall Independence Verdict:** **NOT 100% INDEPENDENT YET** — Independent `gear-*` engine foundation (25 crates, `0` `ibis-*` deps, acyclic DAG) is authored in source, **but the shipped `GearOffice.exe` binary (`crates/ibis-office-app`) still directly links legacy AGPL-3.0-only `ibis-*` UI, rendering, and fallback crates.** `LICENSE` (AGPL-3.0-only), `NOTICE` (AGPL-3.0 §7(b)), and upstream copyright headers remain legally required.

---

## 1. Complete Workspace Surface Audit

- **Root Manifest:** `Cargo.toml` (workspace resolver v3, edition 2024, `exclude = ["forks"]`).
- **Git Submodules (`.gitmodules`):** 6 GPUI forks under `forks/` (`gpui-base`, `gpui-pre-apple`, `gpui-pre-macos`, `gpui-pre-web`, `gpui-pre-linux`, `gpui-pre-wgpu` — `Apache-2.0`, upstream Zed Industries + ibis inc. patches).
- **Build Scripts (`build.rs`):** 6 scripts, all currently inside legacy `ibis-*` crates:
  - `crates/ibis-office-app/build.rs` (Windows resources/manifest/icon)
  - `crates/ibis-office-shell/build.rs`
  - `crates/ibis-office-render/build.rs`
  - `crates/ibis-office-xlsx/build.rs`
  - `crates/ibis-mcp/build.rs`
  - `crates/ibis-office-updater/build.rs` (optional)
- **Embedded Assets & Fonts:** `Carlito` (`OFL-1.1`), `IBM Plex Sans` (`OFL-1.1`), `Material Symbols` (`Apache-2.0`), `Kenney` (`CC0-1.0`) & `OpenGameArt` sounds, `ECMA-376` preset XML (`crates/ibis-formats/data/`), `Adobe Symbol` map.
- **Packaging / Installer Scripts:** `scripts/bundle-windows.ps1`, `scripts/gen-gearoffice-assets.ps1`, `scripts/dist-profile.sh`, `scripts/bundle-macos.sh`.

---

## 2. Dependency Inventory (Static Source Classification — Release Graph `NOT VERIFIED`)

### A. Independent Gear Implementation (`25` crates — `0` `ibis-*` dependencies, Acyclic DAG)
`gear-core`, `gear-model-primitives`, `gear-ooxml`, `gear-odf`, `gear-spreadsheet`, `gear-calc`, `gear-writer-model`, `gear-writer-formats`, `gear-typography`, `gear-layout`, `gear-render`, `gear-writer`, `gear-presentation-model`, `gear-presentation-formats`, `gear-pdf`, `gear-pdf-ui`, `gear-formats`, `gear-shell`, `gear-boost`, `gear-ai`, `gear-ai-transport`, `gear-ai-writer`, `gear-ai-spreadsheet`, `gear-ai-router`, `gear-ai-ui`.

### B. Independent Third-Party Dependencies
Permissive & weak-copyleft Rust crates in `Cargo.lock` (`MIT`, `Apache-2.0`, `BSD`, `Zlib`, `CC0-1.0`, file-level `MPL-2.0`: `option-ext`, `usvg`, `resvg`; plus Apache-2.0 `hayro-syntax 0.7.2`, `hayro-interpret 0.7.0`, `krilla 0.8.2`, `j2k-rs 0.8.0`, `flate2 1.1.10`, `ttf-parser 0.25.1`, `harfrust`, `image 0.25.10`, `tiff 0.11.3`, `windows`). Zero third-party GPL/LGPL/AGPL crates detected in prior lockfile audit (re-verification pending build: `NOT VERIFIED`).

### C. Remaining `ibis-*` Crates (Upstream / Derivative — `AGPL-3.0-only`)

| Crate | Category | Direct Consumers in `GearOffice.exe` | Responsibility | Gear Replacement | Elimination Blocker |
|---|---|---|---|---|---|
| `ibis-office-app` | Derivative (Runtime) | Binary root (`GearOffice.exe`) | GPUI app entry, window wiring, format registration | `gear-boost` (`GearAppBootstrap`) | Needs native GPUI entry cutover & compile/runtime verification |
| `ibis-office-shell` | Derivative (Runtime) | `ibis-office-app` | Ribbon, tabs, Liquid Glass UI, `SlideEditor`, dialogs | `gear-shell` + `native_*.rs` | Existing GPUI UI/ribbon views still live here; cannot delete without UI regression |
| `ibis-doc-model` | Upstream/Derivative | `ibis-office-app`, `ibis-office-shell`, format drivers | Legacy universal `Presentation` model | `gear-writer-model`, `gear-spreadsheet`, `gear-presentation-model`, `gear-pdf` | Required by legacy UI/render fallbacks until full native cutover |
| `ibis-office-render` | Derivative (Runtime) | `ibis-office-app`, `ibis-office-shell` | Legacy GPUI page/slide/shape renderer | `gear-render` + `native_writer_render.rs` | Presentation, complex Word DrawingML, and PDF visual rendering still depend on it |
| `ibis-office-docx` | Derivative (Runtime) | `ibis-office-app` | Legacy Word editor driver | `gear-writer` + `gear-layout` + `gear-typography` | Native Word editor is opt-in (`GEAROFFICE_NATIVE_WORD`) and `NOT VERIFIED` |
| `ibis-office-xlsx` | Derivative (Runtime) | `ibis-office-app` | Spreadsheet GPUI grid/sheet view | `gear-spreadsheet` + `gear-odf` + `gear-calc` | `sheet_view.rs` GPUI grid still renders through `ibis-office-xlsx` |
| `ibis-office-pptx` | Derivative (Runtime) | `ibis-office-app` | Legacy PowerPoint editor driver | `gear-presentation-model` + `gear-presentation-formats` | Native Presentation GPU renderer not yet wired |
| `ibis-office-pdf` / `ibis-pdf` | Derivative (Runtime) | `ibis-office-app`, `ibis-office-shell` | Legacy PDF viewer & XRef-stream/encrypted PDF fallback | `gear-pdf` + `gear-pdf-ui` | Needs `hayro-interpret` GPU renderer & `hayro-syntax` PDF 1.5+ XRef stream support |
| `ibis-formats` / `ibis-ooxml` / `ibis-odf` | Derivative (Runtime) | `ibis-office-app`, `ibis-office-shell` | Legacy OOXML/ODF/RTF/CSV I/O & fallback save | `gear-formats`, `gear-ooxml`, `gear-odf` | Required by legacy fallback paths until native save parity is verified |
| `ibis-calc` / `ibis-m-lang` | Upstream/Derivative | `ibis-office-app`, `ibis-office-shell` | Legacy formula fallback & M-language parser | `gear-calc` | Full Excel formula parity test suite pending execution |
| `ibis-office-base` / `ibis-office-macros` | Upstream/Derivative | `ibis-office-app`, `ibis-office-shell` | Shared legacy shell primitives & `#[editor_ext]` macros | `gear-core` + `gear-shell` | Coupled to `ibis-office-shell` / `ibis-office-*` |
| `ibis-doc-service` / `ibis-mcp` | Upstream/Derivative | `ibis-office-shell`, `ibis-office-app` | Document service / `--mcp` CLI mode | `gear-shell` + `gear-ai-router` | Keep until replaced or explicitly retired |
| `ibis-emf` / `ibis-eot` / `ibis-xps` | Upstream (Runtime) | `ibis-office-shell` | EMF/WMF vector drawing, EOT embedded fonts, XPS viewer | `gear-formats::media` (auditor only) | Retained to avoid losing EMF/WMF drawing & EOT font fidelity |
| `ibis-jtd`, `ibis-ofd`, `ibis-xdw`, `ibis-xdw-read`, `ibis-office-updater` | Optional Legacy | Optional Cargo features | Ichitaro, OFD, DocuWorks, legacy updater | Disabled/optional | Optional features; not needed in default GearOffice release |
| `ibis-bench`, `ibis-imgdiff`, `ibis-font-subsetter`, `ibis-appimage` | Dev/Tool/Build | Non-Windows-EXE workspace tools | Benchmarking, visual diff, font subsetting, Linux AppImage | `gear-boost::instrumentation` | Not linked into `GearOffice.exe` |

---

## 3. Target Architecture Verification (Static DAG Check)

Verified zero dependency cycles across all 25 `gear-*` crates:

```text
gear-boost (GearApp 1.0 + GearBoost 3.0)
  └── gear-shell (Lifecycle, Commands, Services, GearRecovery, GearGuard, Scheduler)
        ├── gear-writer ──► gear-render ──► gear-layout ──► gear-typography ──► gear-writer-model ──► gear-ooxml ──► gear-core
        │                 └── gear-writer-formats ──► gear-writer-model
        ├── gear-spreadsheet ──► gear-ooxml ──► gear-core  (+ gear-calc ──► gear-core)
        ├── gear-presentation-model ──► gear-model-primitives ──► gear-core  (+ gear-presentation-formats)
        ├── gear-pdf-ui ──► gear-pdf + gear-render ──► gear-core
        ├── gear-formats ──► gear-ooxml + gear-odf + gear-pdf + gear-writer-formats + gear-presentation-formats
        └── gear-ai-router ──► gear-ai-writer (isolated) + gear-ai-spreadsheet (isolated) + gear-ai-transport
```

- `gear-ai-writer` and `gear-ai-spreadsheet` have **ZERO dependency on each other** and **ZERO dependency on `ibis-doc-model`**.

---

## 4. Final Independence Metrics (Reported Separately — No Crate-Count Percentage)

- **A. Remaining `ibis-*` Dependencies in `GearOffice.exe`:** 18 mandatory workspace `ibis-*` crates directly/transitively linked via `ibis-office-app` + `ibis-office-shell` (plus 5 optional feature-gated legacy crates). Exact transitive release graph: **`NOT VERIFIED`** (`SOURCE_ONLY`).
- **B. Remaining Legacy Source Consumers:** `crates/ibis-office-app` (app entry & window bootstrap), `crates/ibis-office-shell` (GPUI ribbon/tabs/editor shell & fallback routes), and the 4 legacy format UI crates (`ibis-office-docx`, `ibis-office-xlsx`, `ibis-office-pptx`, `ibis-office-pdf`).
- **C. Remaining Derivative Code:** All modified `ibis-*` crates (`ibis-office-app`, `ibis-office-shell`, `ibis-office-xlsx`, `ibis-office-docx`, `ibis-office-render`, `ibis-formats`, etc.) remain legally derivative of upstream ibisOffice (`AGPL-3.0-only`).
- **D. Independent Native Production Responsibilities Implemented (Source Complete; `NOT VERIFIED` in `SOURCE_ONLY`):**
  - Core foundation & atomic I/O (`gear-core`, `gear-model-primitives`)
  - OOXML streaming & lossless patching (`gear-ooxml`)
  - OpenDocument ODS/OTS streaming + transactional save, plus ODT/OTT/ODP/OTP readers (`gear-odf`)
  - Native Spreadsheet store, virtualized runtime, Fill Handle, AutoFilter, formula engine (`gear-spreadsheet`, `gear-calc`)
  - Native Word model, run-aware DOCX/DOCM writer, HarfRust typography, paginated layout, display-list renderer, interactive `NativeWordSession` (`gear-writer-*`, `gear-typography`, `gear-layout`, `gear-render`, `gear-writer`)
  - Native Presentation model & progressive PPTX reader/targeted writer (`gear-presentation-*`)
  - Native PDF COS parser, object-level editor, single-revision redaction, virtualized viewer & transactional save (`gear-pdf`, `gear-pdf-ui`)
  - Unified content-first format registry & legacy offline extractors (`gear-formats`)
  - Isolated Multi-Engine AI (Writer AI, Spreadsheet AI, 7-stage typed contracts, prompt-injection & privacy guards) (`gear-ai-*`)
  - Independent shell core, GearRecovery, GearGuard, GearApp bootstrap, GearBoost 3.0 budgets & GearTest instrumentation (`gear-shell`, `gear-boost`)
- **E. Functional Compatibility Coverage:** Production-verified ONLY for prior built ODS/XLSX/AI paths before `SOURCE_ONLY` mode; all newly authored Gear engines (`gear-render`, `gear-writer`, `gear-presentation-*`, `gear-pdf*`, `gear-formats`, `gear-shell`, `gear-boost`, `gear-ai` 2.0 contracts) are **`NOT VERIFIED`**.
- **F. License Obligations:**
  - `LICENSE` (`AGPL-3.0-only`) and `NOTICE` (*"Powered by ibisOffice"*, AGPL-3.0 §7(b)) **REMAIN ACTIVE AND MANDATORY** for any distribution of `GearOffice.exe` built from the current repository.
  - `forks/gpui-*` (`Apache-2.0`), `option-ext`/`usvg`/`resvg` (`MPL-2.0`), bundled fonts (`OFL-1.1`), icons (`Apache-2.0`), and sounds (`CC0-1.0`/OpenGameArt) retain their respective attribution notices in `THIRD_PARTY_NOTICES.md`.
  - **No automatic relicensing** is permitted until: (1) all `ibis-*` crates and upstream derivative UI/render code are replaced by verified independent implementations, (2) a clean `cargo tree` / SBOM confirms zero `ibis-*` or AGPL crates in `GearOffice.exe`, and (3) project owner + legal counsel approve the target license.

---

## 5. Exact Remaining Blockers to True Zero-`ibis` Independence

1. **Build & Test Verification Gate:** Run `cargo +1.95.0 check --workspace` and `cargo +1.95.0 test` across all 25 `gear-*` crates and fix any compile/edge-case issues.
2. **Native GPUI Presentation & PDF Renderers:** Implement `hayro-interpret` → `gear-render` GPU PDF renderer + `hayro-syntax` PDF 1.5+ XRef streams, and PresentationML → `gear-render` GPU slide renderer.
3. **Native GPUI Shell UI Cutover:** Migrate GPUI window, ribbon, tabs, Spreadsheet grid (`sheet_view.rs`), and Word/Presentation/PDF canvases off `ibis-office-shell` / `ibis-office-app` onto a clean-room `gear-app` binary using `gear-shell` + `gear-boost`.
4. **Vector Metafile & EOT Replacement:** Replace `ibis-emf` and `ibis-eot` with fidelity-verified clean-room or permissive equivalents.
5. **Final Clean-Room Provenance & Legal Sign-Off:** Verify zero `ibis-*` crates in `cargo tree -p gear-app`, verify all embedded assets, and complete legal review before changing `LICENSE` or `NOTICE`.
