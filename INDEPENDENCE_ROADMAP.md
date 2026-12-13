# GEAROFFICE – INDEPENDENCE ROADMAP (`INDEPENDENCE_ROADMAP.md`)

**Objective:** Incrementally transition GearOffice from an `AGPL-3.0-only` derivative of `ibisOffice v0.8.10` to an independently engineered, permissively licensed core (`GearEngine` + `GearShell` on `Apache-2.0` GPUI) with **zero regressions** and **zero performance degradation**.

---

## Guiding Clean-Room & Incremental Replacement Protocol

1. **Never copy, translate, or paraphrase `ibis-*` implementations** when creating clean-room `gear-*` replacements.
2. **Specification/Implementation Split:**
   - **Spec Author:** writes functional specifications strictly from public standards (**ECMA-376**, **ISO/IEC 29500**, **ISO 32000-2**, **OpenType 1.9**, **Unicode 16**, **Rust/GPUI docs**) + black-box Compatibility Lab test fixtures.
   - **Clean-Room Implementer:** receives ONLY the public specification and black-box test suite (NEVER upstream `ibis-*` source files) and writes the new `gear-*` crate from scratch under `Apache-2.0 OR MIT` (or GearOffice license).
3. **Quality Gate Per Replaced Crate:** Every replacement crate must pass `GearTest` compatibility tests, `PERFORMANCE_REGRESSION.md` budgets (TTFF `<= 200 ms`, Idle CPU `<= 0.5%`, 100k-row calc `<= 100 ms`), and lossless round-trip verification before switching the wiring and deleting the upstream crate.

---

## 9-Stage Incremental Replacement Sequence

### Stage 1 — Unused Dependencies & Dead Upstream Coupling (**DONE — Phase 1**)
- Remove proven-unused direct dependencies from `crates/ibis-office-app/Cargo.toml` (`ibis-emf`, `ibis-eot`, `ibis-office-updater`, `unicode-vo`, `unicode-width`, `lyon_tessellation`, `harfrust`, `zune-jpeg`, `zune-core`, `usvg`).
- **Next in Stage 1:** Remove `ibis-office-updater` from `ibis-office-shell` (gated behind `UPSTREAM_UPDATES = false`) and remove optional legacy Japanese-only formats (`ibis-jtd`, `ibis-xdw`, `ibis-xdw-read`, `ibis-ofd`) behind optional Cargo features if not required by GearOffice's target users, shrinking binary size and AGPL footprint immediately.

### Stage 2 — Independent Core Foundation Utilities (**IN PROGRESS — `gear-core` Created**)
- **Done:** Created `crates/gear-core` (`Apache-2.0 OR MIT`, 0 deps): `product`, `brand`, `perf` (`PerformanceBudget`, `BoundedLruCache`, `FramePacingTracker`).
- **Next:** Move GearOffice-original `smart_zoom`, clean-room `atomic_io`, clean-room `settings` store, clean-room `i18n` table loader, and clean-room `clock` into `gear-core`, retiring `ibis-office-base`.

### Stage 3 — Application Infrastructure, AI & Brand Assets
- Extract 100% GearOffice-original AI modules (`agent.rs`, `privacy.rs`, `legal/`, `tools_legal.rs`, `tools_system.rs`, `tools_xlsx_analytics.rs`, `ai_auth.rs`, `ai_panel.rs`) into independent `crates/gear-ai` (defining clean trait boundaries over documents instead of coupling to `ibis-doc-model`).
- Replace the 5 `crates/ibis-formats/sounds/ibis/*.ogg` files with CC0/original audio and replace remaining `ibisOffice*.ico` / `icons/doc/*` / `logo/png/*` assets with original GearOffice assets.
- Migrate `forks/gpui-*` remotes from `github.com/ibisjp/*` to GearOffice's own `Apache-2.0` fork (preserving upstream `Apache-2.0` notices).

### Stage 4 — Clean-Room OPC & Lossless OOXML Package Engine (`gear-ooxml`, replaces `ibis-ooxml`)
- **Public Spec:** ECMA-376 Part 2 (OPC) + ISO/IEC 29500-2 + ZIP APPNOTE 6.3.10 + XML 1.0.
- **Requirements:** Lossless byte-preserving ZIP passthrough for untouched entries, security hardening (ZIP bomb, path traversal, CRC-32), lossless XML token/DOM preservation for unknown tags/namespaces/`mc:AlternateContent`/`extLst`, pre-save OPC validation.
- **Gate:** Must pass all `p0_data_integrity` and `p4_future_compat` black-box tests.

### Stage 5 — Clean-Room Unified Document Model & Calculation Engine (`gear-model`, `gear-calc`)
- **Public Spec:** ECMA-376 Part 1 & 4 (WordprocessingML, SpreadsheetML, PresentationML) + OpenFormula / Excel function specification.
- **Requirements:** Sparse sheet storage, dependency graph + incremental/parallel recalc, 51+ priority Excel functions, dynamic arrays, `_xlfn.` preservation, extensible formula registry.
- **Gate:** Must pass `p1_excel_compat` + `core_foundation_perf` (100k rows `< 80 ms`).

### Stage 6 — Clean-Room Native PDF Engine (`gear-pdf`, replaces `ibis-pdf` + `ibis-office-pdf` shell glue)
- **Public Spec:** ISO 32000-1 / ISO 32000-2 (PDF 1.7/2.0), leveraging permissive `hayro-interpret` / `hayro-syntax` (`Apache-2.0/MIT`) and `krilla` (`Apache-2.0/MIT`).
- **Requirements:** Extract GearOffice-original `engine.rs`, `font_fidelity.rs`, `stream_edit.rs`, `sign.rs` on top of a clean-room COS parser/serializer (replacing `ibis-pdf`'s container/xref).
- **Gate:** Must pass all 16 `pdf_native_edit_suite` + bounded LRU tests.

### Stage 7 — Clean-Room OOXML Parsers & Lossless Serializers (`gear-formats`, replaces `ibis-formats`)
- Implement clean-room DOCX, XLSX, PPTX readers and surgical lossless writers against ECMA-376 using `gear-ooxml` + `gear-model`.
- Optional separate plugins/crates for ODF (`ODT/ODS/ODP`) and legacy binary formats (`DOC/XLS/PPT` via MS-DOC/MS-XLS/MS-PPT Open Specifications).

### Stage 8 — Clean-Room Rendering & Layout Engine (`gear-render`, `gear-writer`, `gear-sheet`, `gear-slides`)
- Built directly on `Apache-2.0` GPUI + `harfrust` / `skrifa` / `ttf-parser` / `kurbo` / `lyon_tessellation` / `resvg`.
- Incorporate incremental viewport-first pagination for Writer (solving the remaining `1,101 ms` large DOCX open bottleneck simultaneously!).

### Stage 9 — Clean-Room Unified Application Shell (`gear-shell`, `gear-app`) & Legal Sign-Off
- Move GearOffice-original `design_system.rs`, `spring_animator.rs`, `motion.rs`, unified Liquid Glass toolbar/inspector/tabs onto `gear-shell` + `gear-app`.
- Once `cargo tree -p gear-app` shows **0 `AGPL-3.0-only` crates** and **0 upstream assets**, conduct independent IP legal audit before adopting GearOffice's target license.

---

## Alternative Accelerated Commercial Path

If immediate proprietary distribution is required before completing Stages 4–9 (which represent a multi-quarter clean-room engineering effort for full Office parity), **ibis inc.** explicitly offers a paid **Commercial License** (`COMMERCIAL-LICENSE.md`) covering all `ibis inc.` copyrights, while all 649 third-party crates and 9 `forks/gpui-*` crates are already commercially compatible (`MIT`/`Apache-2.0`/`BSD`/`OFL-1.1`/`MPL-2.0`).


---

## Independence Roadmap Update — Word Engine Track (2026-12-13)

- [x] `gear-writer-model` 1.0 (flow-based Word model) — implemented (`INDEPENDENT`)
- [x] `gear-writer-formats` 1.1 (OPC reader + run-aware transactional lossless writer) — implemented (`NOT VERIFIED`)
- [x] `gear-typography` 1.1 (lazy OS fonts, OpenType metrics, HarfRust shaping, Vietnamese NFC/NFD, UAX #14 O(N) multi-run line breaking) — implemented (`NOT VERIFIED`)
- [x] `gear-layout` 1.0 (UI-agnostic geometry, paragraph/line/section/table layout, flow pagination, hit-testing, incremental relayout, bounded page cache) — implemented (`NOT VERIFIED`)
- [ ] `GearRender` 1.0 (GPU/GPUI renderer consuming `LayoutSnapshot` directly with zero dual-metrics)
- [ ] Native `GearWriter` interactive editor cutover (retiring `ibis-office-docx` once MS Word Compatibility Lab passes)
