# GEAROFFICE – ENGINE MIGRATION PROGRESS TRACKER (`MIGRATION_PROGRESS.md`)

**Last Updated:** 2026-12-13  
**Release Target Verified:** `x86_64-pc-windows-msvc` (`ibis-office-app` / `GearOffice.exe`)  
**AGPL-3.0-only Crates Linked into Default Release `GearOffice.exe`:** **22** *(reduced from **27** baseline; **-5** AGPL crates removed from Release binary; **-21** total crates linked: `602 -> 581` normal+build / `681 -> 660` deduplicated SBOM)*  
**Independent GearOffice Workspace Crates:** **8** (`crates/gear-core`, `crates/gear-ai`, `crates/gear-ooxml` 1.1, `crates/gear-odf` 1.0, `crates/gear-spreadsheet` 2.0, `crates/gear-calc` 1.2, `crates/gear-model-primitives` 1.0, `crates/gear-writer-model` 1.0 — all `publish = false`, **0 `ibis-*` direct/transitive dependencies**, zero unapproved license claims) + standalone `server/` (100% independent).

---

## Per-Crate Migration Status Matrix (All 27 Baseline AGPL Crates)

| Original Crate | Replacement Component | Origin | Current Status | Functional Parity | Regression Results | License Status | Remaining Blockers |
|---|---|---|---|---|---|---|---|
| `ibis-office-updater` | `update_disabled.rs` (no-op + OS SHA-256) | DERIVATIVE | **REMOVED FROM RELEASE** | 100% (`UPSTREAM_UPDATES=false`) | PASS | Not linked in default Release (optional feature `upstream-updater`; still in workspace) | Delete workspace folder when ready |
| `ibis-jtd` | Optional feature `legacy-jtd` (off by default) | UPSTREAM | **REMOVED FROM RELEASE** | N/A (niche JP Ichitaro) | PASS | Not linked in default Release (still in workspace) | Delete workspace folder if permanently dropped |
| `ibis-xdw` | Optional feature `legacy-xdw` (off by default) | UPSTREAM | **REMOVED FROM RELEASE** | N/A (niche JP DocuWorks) | PASS | Not linked in default Release (still in workspace) | Delete workspace folder if permanently dropped |
| `ibis-xdw-read` | Optional feature `legacy-xdw` (off by default) | UPSTREAM | **REMOVED FROM RELEASE** | N/A (helper for `ibis-xdw`) | PASS | Not linked in default Release (still in workspace) | Delete workspace folder if permanently dropped |
| `ibis-ofd` | Optional feature `legacy-ofd` (off by default) | UPSTREAM | **REMOVED FROM RELEASE** | N/A (niche CN OFD) | PASS | Not linked in default Release (still in workspace) | Delete workspace folder if permanently dropped |
| `ibis-office-base` | `crates/gear-core` (`brand`, `perf`, `product`, `smart_zoom`, `atomic_write`) | DERIVATIVE | **IMPLEMENTING** | Partial (`smart_zoom`, `brand`, `perf`, `product`, `atomic_write` migrated) | `gear-core` **9/9 PASS** | `AGPL-3.0-only` (remaining: `app_data`, `settings`, `i18n`, `cmyk`, `clock`, `plain_path`) | Clean-room settings/i18n/cmyk/clock |
| `ibis-doc-service` | `crates/gear-ai` (`privacy`, `legal::kb`, `legal::workspace`, `legal::templates`) | DERIVATIVE | **IMPLEMENTING** | Partial (zero-coupling AI/Legal/Privacy migrated; tool handlers & `structured_doc` awaiting `gear-model`) | `ai_regression_suite` **8/8 PASS**, `structured_doc_suite` **6/6 PASS** | `AGPL-3.0-only` | Decouple `agent.rs` / `structured_doc.rs` from `ibis-doc-model` |
| `ibis-office-macros` | `gear-macros` | UPSTREAM | **NOT STARTED** | — | — | `AGPL-3.0-only` | Phase C2 clean-room proc-macro |
| `ibis-mcp` | `gear-mcp` / optional feature | UPSTREAM | **NOT STARTED** | — | — | `AGPL-3.0-only` | Phase D2 optional feature gate |
| `ibis-pdf` | `gear-pdf` (permissive PDFium / `hayro` + `krilla`) | DERIVATIVE | **SPECIFICATION READY** | Active PDF open/recover/password/native edit passing | `pdf_open_and_edit_acceptance` **5/5 PASS**, `pdf_native_edit_suite` **16/16 PASS** | `AGPL-3.0-only` | Phase E clean-room COS + parser replacement |
| `ibis-office-pdf` | `gear-pdf-ui` | DERIVATIVE | **NOT STARTED** | — | PASS | `AGPL-3.0-only` | Depends on `gear-pdf` + `gear-shell` |
| `ibis-xps` | Optional feature / `gear-xps` | UPSTREAM | **NOT STARTED** | — | PASS | `AGPL-3.0-only` | Phase E |
| `ibis-ooxml` | `gear-ooxml` 1.1 | DERIVATIVE | **IMPLEMENTING (PROD XLSX)** | Streaming ZIP/XML/OPC + CRC32 + lossless save | `gear_ooxml_suite` **4/4 PASS** (0 `ibis-*`) | `AGPL-3.0-only` | Expand to full DOCX/PPTX production paths |
| `j2k-rs` | Permissive third-party (`hayro-jpeg2000`) | UPSTREAM | **NOT STARTED** | — | — | `AGPL-3.0-only` | Phase F swap in `ibis-formats` |
| `ibis-m-lang` | Optional feature / `gear-calc` | UPSTREAM | **NOT STARTED** | — | — | `AGPL-3.0-only` | Phase F |
| `ibis-calc` | `gear-calc` 1.2 (`CalculationSession`) | DERIVATIVE | **IMPLEMENTING (PROD XLSX)** | Live cross-sheet `CalculationSession`, binary `XLOOKUP`, `NA()`, 48+ fns | `gear_calc_accuracy_lab` **4/4 PASS** (0 `ibis-*`) | `AGPL-3.0-only` | Expand function coverage + dynamic arrays |
| `ibis-doc-model` | `gear-model-primitives` 1.0 + `gear-writer-model` 1.0 | DERIVATIVE | **IMPLEMENTING** | Exact EMU/Twip/HalfPoint + flow-based Word model + lossless `.docm` slice | `gear_writer_model_suite` **3/3 PASS** (0 `ibis-*`) | `AGPL-3.0-only` | Layout/renderer integration + PPTX model |
| `ibis-formats` | `gear-formats` | DERIVATIVE | **IMPLEMENTING** *(Phase B: 5 upstream `sounds/ibis/*.ogg` replaced by independent DSP synthesis)* | All 18 transition WAVs PASS | `transition_sounds` **1/1 PASS**, `spreadsheet_multisheet_fill_suite` **5/5 PASS** | `AGPL-3.0-only` | Phase F–G clean-room OOXML readers/writers |
| `ibis-odf` | `gear-odf` 1.0 (direct ODS/OTS native engine) | UPSTREAM | **IMPLEMENTING (PROD ODS)** | Direct streaming ODS open (`246 ms` / 508k cells), compressed repeated spans, lossless ODS save | `gear_odf_suite` **2/2 PASS** (0 `ibis-*`) | `AGPL-3.0-only` | Retain `ibis-odf` for ODT/ODP & encrypted ODS fallback |
| `ibis-emf` | `gear-metafile` | UPSTREAM | **NOT STARTED** | — | — | `AGPL-3.0-only` | Phase G |
| `ibis-eot` | Clean-room W3C EOT unpacker | UPSTREAM | **NOT STARTED** | — | — | `AGPL-3.0-only` | Phase G |
| `ibis-office-render` | `gear-render` | DERIVATIVE | **NOT STARTED** | Vietnamese NFD line-break fixed | `line_break` **5/5 PASS** | `AGPL-3.0-only` | Phase G |
| `ibis-office-xlsx` | `gear-sheet` | DERIVATIVE | **NOT STARTED** | Multi-sheet + Fill Handle passing | `fill::tests` **16/16 PASS** | `AGPL-3.0-only` | Phase F |
| `ibis-office-docx` | `gear-writer` | DERIVATIVE | **NOT STARTED** | Justify/Distribute/Vietnamese typography fixed | `ibis-office-docx` **70/70 PASS** | `AGPL-3.0-only` | Phase G |
| `ibis-office-pptx` | `gear-slides` | DERIVATIVE | **NOT STARTED** | — | — | `AGPL-3.0-only` | Phase G |
| `ibis-office-shell` | `gear-shell` | DERIVATIVE | **IMPLEMENTING** *(Phase A/B: updater & legacy jtd/xdw/ofd decoupled; `GearOffice_48.png` replaces upstream Linux icon)* | — | PASS | `AGPL-3.0-only` | Phase G |
| `ibis-office-app` | `gear-app` | DERIVATIVE | **IMPLEMENTING** *(Phase A/B: `ibis-jtd` optional; 3 independent `gear_{document,spreadsheet,presentation}.ico` replace upstream `.ico` resources)* | — | PASS | `AGPL-3.0-only` | Phase G |

---

## Independent Assets Replacement Record (Phase B — VERIFIED)

| Replaced Upstream Asset | Independent Replacement | Origin / License | Status |
|---|---|---|---|
| `crates/ibis-formats/sounds/ibis/{arrow,breeze,cash-register,drum-roll,wind}.ogg` (5 files) | Procedural 22,050 Hz PCM DSP synthesis in `crates/ibis-formats/src/transition_sounds.rs` (`synthesize_gear_sound`) | **INDEPENDENT** (authored from scratch in Rust) | **MIGRATED & VERIFIED** (`transition_sounds` PASS; 0 `sounds/ibis/*.ogg` bytes embedded) |
| `crates/ibis-office-app/icons/doc/{document,spreadsheet,presentation}.ico` (3 files) | `crates/ibis-office-app/icons/doc/gear_{document,spreadsheet,presentation}.ico` generated by `scripts/gen-gearoffice-assets.ps1` | **INDEPENDENT** (procedural vector/GDI+ generation) | **MIGRATED & VERIFIED** (embedded by `build.rs` into `GearOffice.exe`) |
| `crates/ibis-office-shell/logo/png/ico/ibisOffice_icon_win_48px_transparent.png` | `crates/ibis-office-shell/logo/GearOffice_48.png` generated by `scripts/gen-gearoffice-assets.ps1` | **INDEPENDENT** (procedural GearOffice mark) | **MIGRATED & VERIFIED** (referenced by `linux_desktop.rs`) |

---

## Final License Transition Gate Status

- **Eligible for Proprietary Relicensing Today?** **NO (`LEGAL REVIEW REQUIRED` + 22 `AGPL-3.0-only` crates still linked into `GearOffice.exe`).**
- `LICENSE`, `NOTICE`, upstream copyright headers, and About dialog `"Powered by ibisOffice"` remain **100% preserved and compliant**.


---

## GearLayout 1.0 + GearTypography 1.1 + GearWriter Formats 1.1 (2026-12-13 — `NOT VERIFIED`)

- **New independent crate:** `crates/gear-layout` (16 modules, zero `ibis-*` or GPUI dependencies).
- **Upgraded independent crates:** `crates/gear-writer-formats` 1.1 (run-aware mutations, protected inline boundaries, staging-before-replace transactional save, prefix/namespace safety) and `crates/gear-typography` 1.1 (zero silent glyph loss, grapheme-cluster fallback, O(1) prefix-sum line breaking, paragraph-level multi-run inline stream).
- **Production consumer updated:** `crates/ibis-office-shell/src/read_file.rs` (removed unconditional double-parsing P1) & `crates/ibis-office-shell/src/native_writer.rs` (on-demand cached capability-gated `GearLayout` preview + mandatory `SourceIdentity` on targeted save).
- **Remaining legacy Word consumers:** Interactive Word editing & GPU painting remain on `ibis-office-docx` / `ibis-office-render` / `ibis-doc-model` until `GearRender` + native Word Editor milestones.
