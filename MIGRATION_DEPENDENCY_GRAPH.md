# GEAROFFICE – AGPL MIGRATION DEPENDENCY GRAPH (`MIGRATION_DEPENDENCY_GRAPH.md`)

**Generated:** 2026-12-09  
**Source of Truth:** `cargo +1.95.0 tree --offline --locked --target x86_64-pc-windows-msvc -e normal,build -p ibis-office-app`  
**Baseline Count:** **27** `AGPL-3.0-only` workspace crates linked into `GearOffice.exe` (out of 602 normal+build linked crates on Windows x64; **0 dependency cycles**).

---

## 1. Exact Dependency Graph (All 27 Linked AGPL Crates)

| # | Crate | Origin | Direct AGPL Deps | Reverse AGPL Deps (`rdeps`) | Compile / Runtime Usage | Complexity | Replacement Phase |
|---:|---|---|---|---|---|---|---|
| 1 | `ibis-office-updater` | DERIVATIVE | `[]` | `ibis-office-shell` | Disabled (`UPSTREAM_UPDATES=false`) | Trivial | **Phase A (Remove)** |
| 2 | `ibis-jtd` | UPSTREAM | `ibis-doc-model`, `ibis-formats`, `ibis-ooxml` | `ibis-office-app`, `ibis-office-shell` | Niche Japanese Ichitaro `.jtd` reader | Low | **Phase A (Feature-gate out of default Release)** |
| 3 | `ibis-xdw` | UPSTREAM | `ibis-pdf`, `ibis-xdw-read` | `ibis-office-pdf`, `ibis-office-shell` | Niche Japanese DocuWorks `.xdw` reader | Low | **Phase A (Feature-gate out of default Release)** |
| 4 | `ibis-xdw-read` | UPSTREAM | `ibis-pdf` | `ibis-xdw` | Helper for `ibis-xdw` | Low | **Phase A (Feature-gate out of default Release)** |
| 5 | `ibis-ofd` | UPSTREAM | `ibis-ooxml`, `ibis-pdf` | `ibis-office-pdf`, `ibis-office-shell` | Niche Chinese `.ofd` reader | Low | **Phase A (Feature-gate out of default Release)** |
| 6 | `ibis-office-macros` | UPSTREAM | `[]` | `app`, `docx`, `pptx`, `xlsx` | Compile-time proc-macro (`#[derive(...)]`) | Low | **Phase C (`gear-macros`)** |
| 7 | `ibis-office-base` | DERIVATIVE | `ibis-doc-model`, `ibis-formats` | `app`, `docx`, `pdf`, `pptx`, `render`, `shell`, `xlsx` | Settings, i18n, smart zoom, atomic IO, clock, app_data | Medium | **Phase C (`gear-core`)** |
| 8 | `ibis-doc-service` | DERIVATIVE | `ibis-calc`, `ibis-doc-model`, `ibis-formats`, `ibis-odf` | `ibis-mcp`, `ibis-office-shell` | Headless doc tools + GearOffice AI Agent/Legal/StructuredDoc | Medium | **Phase D (`gear-ai` + `gear-doc-service`)** |
| 9 | `ibis-mcp` | UPSTREAM | `ibis-doc-service` | `ibis-office-app` | Optional headless MCP CLI bridge | Low | **Phase D (Optional feature / `gear-mcp`)** |
| 10 | `ibis-xps` | UPSTREAM | `ibis-ooxml`, `ibis-pdf` | `ibis-office-pdf`, `ibis-office-shell` | Windows XPS/OXPS fixed-layout reader | Low | **Phase E (Optional / `gear-pdf`)** |
| 11 | `ibis-pdf` | DERIVATIVE | `[]` | `ofd`, `office-pdf`, `shell`, `xdw`, `xdw-read`, `xps` | PDF container, xref, COS, crypt, scene interpreter | High | **Phase E (`gear-pdf` via permissive PDFium / `hayro` + `krilla`)** |
| 12 | `ibis-office-pdf` | DERIVATIVE | `doc-model`, `formats`, `ofd`, `base`, `docx`, `shell`, `pdf`, `xdw`, `xps` | `ibis-office-app` | PDF GPUI viewer + GearOffice native stream editing | High | **Phase E (`gear-pdf-ui`)** |
| 13 | `ibis-ooxml` | DERIVATIVE | `[]` | `formats`, `jtd`, `odf`, `ofd`, `xps` | ZIP/OPC package + lossless XML DOM | Medium-High | **Phase F (`gear-ooxml`)** |
| 14 | `j2k-rs` | UPSTREAM | `[]` | `ibis-formats` | JPEG2000 decoder | Low | **Phase F (Permissive `hayro-jpeg2000` / third-party)** |
| 15 | `ibis-m-lang` | UPSTREAM | `[]` | `ibis-doc-model` | Power Query M formula parser | Medium | **Phase F (Optional / `gear-calc`)** |
| 16 | `ibis-calc` | DERIVATIVE | `[]` | `doc-model`, `doc-service`, `formats`, `odf`, `app`, `render`, `shell`, `xlsx` | Spreadsheet formula lexer/parser/evaluator/dependency graph | High | **Phase F (`gear-calc`)** |
| 17 | `ibis-doc-model` | DERIVATIVE | `ibis-calc`, `ibis-m-lang` | 12 crates (core hub) | Unified Flow/Sheet/Slide document model + Undo commands | Very High | **Phase F (`gear-model`)** |
| 18 | `ibis-formats` | DERIVATIVE | `calc`, `doc-model`, `ooxml`, `j2k-rs` | 11 crates (I/O hub) | OOXML/DOC/XLS/PPT readers & surgical lossless writers | Very High | **Phase F–G (`gear-formats`)** |
| 19 | `ibis-odf` | UPSTREAM | `calc`, `doc-model`, `formats`, `ooxml` | `doc-service`, `app`, `docx`, `pptx`, `shell`, `xlsx` | ODT/ODS/ODP reader & writer | Medium | **Phase G (Optional / `gear-odf`)** |
| 20 | `ibis-emf` | UPSTREAM | `[]` | `docx`, `render`, `shell` | Windows EMF/WMF metafile decoder | Medium | **Phase G (`gear-metafile`)** |
| 21 | `ibis-eot` | UPSTREAM | `[]` | `ibis-office-render` | Legacy Embedded OpenType font unpacker | Low | **Phase G (Clean-room W3C EOT)** |
| 22 | `ibis-office-render` | DERIVATIVE | `calc`, `doc-model`, `emf`, `eot`, `formats`, `base` | `app`, `docx`, `pptx`, `shell`, `xlsx` | Shapes, charts, text shaping, line break, math render | Very High | **Phase G (`gear-render`)** |
| 23 | `ibis-office-xlsx` | DERIVATIVE | `calc`, `doc-model`, `formats`, `odf`, `base`, `macros`, `render`, `shell` | `ibis-office-app` | Spreadsheet GPUI grid, formula bar, fill handle, tabs | Very High | **Phase F (`gear-sheet`)** |
| 24 | `ibis-office-docx` | DERIVATIVE | `doc-model`, `emf`, `formats`, `odf`, `base`, `macros`, `render`, `shell` | `ibis-office-app`, `ibis-office-pdf` | Writer GPUI pagination, layout, tables, text editing | Very High | **Phase G (`gear-writer`)** |
| 25 | `ibis-office-pptx` | DERIVATIVE | `doc-model`, `formats`, `odf`, `base`, `macros`, `render`, `shell` | `ibis-office-app` | Presentation GPUI slide canvas, transitions, slideshow | Very High | **Phase G (`gear-slides`)** |
| 26 | `ibis-office-shell` | DERIVATIVE | 14 crates | `app`, `docx`, `pdf`, `pptx`, `xlsx` | Window chrome, tabs, ribbon, Liquid Glass, AI sidebar | Very High | **Phase G (`gear-shell`)** |
| 27 | `ibis-office-app` | DERIVATIVE | 14 crates | `[]` (top-level binary) | `GearOffice.exe` entry point, routing, packaging | Medium | **Phase G (`gear-app`)** |

---

## 2. Dependency Cycles & Co-Replacement Groups

- **Workspace dependency cycles:** **0** (strict DAG verified via Cargo).
- **Coupled Co-Replacement Groups (must swap together via trait/model boundary):**
  1. **Leaf Removals (Phase A — Independent):** `ibis-office-updater`; `ibis-jtd`; `(ibis-xdw + ibis-xdw-read)`; `ibis-ofd`.
  2. **Foundation & AI Extraction (Phases C–D):** `gear-core` (decoupled from `ibis-doc-model`) and `gear-ai` (OS clock, privacy sanitizer, Vietnamese Legal KB, structured document schema).
  3. **PDF Cluster (Phase E):** `ibis-pdf` + `ibis-office-pdf` (+ optional `ibis-xps`).
  4. **Data Model Hub (Phase F):** `ibis-ooxml` + `ibis-calc` + `ibis-doc-model` + `ibis-formats` (must bridge cleanly via adapter traits or swap as a coordinated core layer before switching `ibis-office-xlsx`).
  5. **Rendering & Shell Cluster (Phase G):** `ibis-office-render` + `ibis-office-docx` + `ibis-office-pptx` + `ibis-office-shell` + `ibis-office-app`.

---

## 3. Strictly Enforced Topological Replacement Order

1. **Phase A (Immediate):** Remove `ibis-office-updater` & feature-gate `ibis-jtd`, `ibis-xdw`, `ibis-xdw-read`, `ibis-ofd` out of default `GearOffice.exe` (`27 -> 22` AGPL crates).
2. **Phase B (Immediate):** Replace remaining `UPSTREAM` audio (`sounds/ibis/*.ogg`) and legacy `ibisOffice` icons/logos in release paths with independent/CC0 assets.
3. **Phase C (Immediate):** Expand independent `gear-core` (zero upstream code, `publish = false`, no unapproved license claim) with clean-room `smart_zoom`, `atomic_io`, `clock`, `kv_config`.
4. **Phase D (Immediate):** Audit AI modules and extract verified 100%-independent AI subsystems into `crates/gear-ai` (zero `ibis-*` deps: `clock`, `privacy`, `legal::kb`, provider sanitizer).
5. **Phase E (Next):** Clean-room `gear-pdf` (evaluating permissive `hayro`/`krilla`/PDFium bindings) while keeping all 21/21 PDF acceptance & native-edit tests green.
6. **Phase F (Next):** Clean-room `gear-ooxml`, `gear-calc`, `gear-model`, `gear-sheet` (ECMA-376 / ISO 29500) preserving all 5/5 multi-sheet + 16/16 fill + 5/5 compat + 100k-row perf gates.
7. **Phase G (Final):** Clean-room `gear-render`, `gear-writer`, `gear-slides`, `gear-shell`, `gear-app` -> Legal Review Gate -> Final License Transition.
