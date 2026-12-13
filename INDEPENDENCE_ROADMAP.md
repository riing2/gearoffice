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


---

## Independence Roadmap Update — Word Native Stack (2026-12-13)

- [x] `gear-layout` 1.1 (recursive capability gate, OOXML initial section, multi-column flow, resumable pagination, convergence incremental relayout) — implemented (`NOT VERIFIED`)
- [x] `gear-render` 1.0 (neutral display list, single-source glyphs, byte-budgeted cache, virtualized viewport) — implemented (`NOT VERIFIED`)
- [x] `gear-writer` 1.0 (`NativeWordSession`, validated commands, Vietnamese IME, coalescing Undo/Redo, transactional save + rebind) — implemented (`NOT VERIFIED`)
- [x] Opt-in GPUI adapter (`native_writer.rs` + `native_writer_render.rs`, gated behind `GEAROFFICE_NATIVE_WORD`) — implemented (`NOT VERIFIED`)
- [ ] Compile, unit test, and verify GPU glyph atlas rasterization in `native_writer_render.rs`
- [ ] Structural paragraph split/merge DOCX serializer & MS Word Compatibility Lab verification before enabling native Word by default


---

## Independence Roadmap Update — GearWriter 2.0 (2026-12-13)

- [x] `gear-layout` multilevel list tracker (`list_layout.rs`) — implemented (`NOT VERIFIED`)
- [x] `gear-writer` 2.0 professional tools (`Find/Replace`, `Navigation Outline`, `Word Count`, `Format Painter`, `Print Preview/PDF Plan`, local `Mail Merge`) + `TableOp` + `Word Compatibility Lab` fixtures — implemented (`NOT VERIFIED`)
- [ ] Structural DOCX serializer for `TableOp`, `SplitParagraph`/`MergeParagraph`, and `SectionProps`
- [ ] Verification Mode (`cargo check` / `cargo test` / MS Word reference comparison) upon project owner approval


---

## Independence Roadmap Update — Presentation Track (2026-12-13)

- [x] `gear-presentation-model` 1.0 (authoritative slide/master/layout/theme/shape/transition/animation model) — implemented (`NOT VERIFIED`)
- [x] `gear-presentation-formats` 1.0 (progressive reader + transactional targeted PPTX/PPTM writer) — implemented (`NOT VERIFIED`)
- [ ] Native `GearPresentation` GPU slide renderer, slide editor & slideshow playback


### Phase Update — GearPDF Core 1.0 (2026-12-13 — `SOURCE_ONLY`, `NOT VERIFIED`)
- Established independent `crates/gear-pdf/` foundation for PDF parsing, security hardening, progressive page access, `ToUnicode` text extraction, and transactional incremental save.
- Next PDF milestones before removing `ibis-pdf` / `ibis-office-pdf`:
  1. Integrate `hayro-syntax` (Apache-2.0) for PDF 1.5+ XRef/Object streams & encrypted PDF credentialed opening.
  2. Build `hayro-interpret` (Apache-2.0) → `gear-render` GPU display-list adapter for native PDF visual rendering.
  3. Run full build, unit tests, malformed-PDF fuzzing, and real-world PDF visual parity verification.


### Phase Update — GearPDF Native 1.0 (2026-12-13 — `SOURCE_ONLY`, `NOT VERIFIED`)
- Added independent `crates/gear-pdf-ui/` and wired `NativePdfSession` into `ibis-office-shell` open & transactional Ctrl+S/Save As paths with automatic fallback to `ibis-pdf` for unsupported PDFs.
- Remaining blockers before removing `ibis-pdf` / `ibis-office-pdf`:
  1. `hayro-interpret` → `gear-render` GPU page rendering adapter.
  2. `hayro-syntax` integration for PDF 1.5+ XRef/Object streams & encrypted PDFs.
  3. Full compile, test, and visual parity verification.


### Phase Update — GearFormats 1.0 + GearODF 2.0 (2026-12-13 — `SOURCE_ONLY`, `NOT VERIFIED`)
- Unified content-first format registry (`crates/gear-formats/`) and expanded `gear-odf` 2.0 (`ODT`/`OTT`, `ODP`/`OTP`) established.
- Remaining format migration blockers before removing `ibis-formats`, `ibis-odf`, `ibis-emf`, `ibis-eot`:
  1. Full compile & unit test verification of `gear-formats` and `gear-odf` 2.0.
  2. Clean-room EMF/WMF renderer and EOT unpacker (or verified permissive equivalents) to match legacy vector/font fidelity.
  3. Native ODT/ODP visual editing & lossless ODT/ODP writer cutover.


### Phase Update — GearShell 1.0 + GearApp 1.0 + GearBoost 3.0 (2026-12-13 — `SOURCE_ONLY`, `NOT VERIFIED`)
- Completed source implementation of independent `crates/gear-shell/` and `crates/gear-boost/` foundations.
- Next mandatory phase when build/verification is permitted:
  1. Run `cargo +1.95.0 check --workspace` and `cargo +1.95.0 test` across all independent `gear-*` crates.
  2. Wire live GPUI windows/ribbon actions from `ibis-office-shell` to `GearAppBootstrap` and `gear-shell::CommandRouter` incrementally.
  3. Execute `GearTestMetrics` cold/warm startup, RAM, frame-time, and real-world Office compatibility verification before retiring legacy `ibis-*` crates.


### Final Independence Audit Checkpoint (2026-12-13 — `SOURCE_ONLY`)
- All 25 independent `gear-*` engine, format, AI, shell, and boost foundation crates are authored in source with zero `ibis-*` dependencies and zero cycles.
- Exact 5 remaining blockers before zero-`ibis` release cutover and relicensing review are recorded in `GEAROFFICE_FINAL_INDEPENDENCE_AUDIT.md` §5.


### Phase Update — GearShell 2.0 + GearApp 2.0 (2026-12-13 — `SOURCE_ONLY`, `NOT VERIFIED`)
- Independent `crates/gear-app/` (`GearOffice-native`) and `crates/gear-shell/` (`NativeWorkspaceRouter` + `ShellWindowState`) established (now **26 independent `gear-*` crates** with 0 `ibis-*` deps).
- Remaining cutover steps after verification build: bind GPUI window/canvas host directly inside `crates/gear-app/`, verify all 4 domains end-to-end, then promote `gear-app` to the sole `GearOffice.exe` target.
