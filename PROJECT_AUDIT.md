# GearOffice — Existing Source Code Audit (`PROJECT_AUDIT.md`)

**Date:** 2026-12-08  
**Workspace:** `c:\Users\Admin\Desktop\office`  
**Toolchain:** Rust `1.95.0`, Cargo workspace (`resolver = "3"`, `edition = "2024"`, offline `--locked` build)  
**Target Binary:** Unified All-in-One Windows desktop executable `GearOffice.exe` (`crates/ibis-office-app`)

---

## 1. Real Workspace & Crate Architecture

GearOffice is built on a unified Rust + GPUI All-in-One desktop workspace derived from `ibisOffice 0.8.10` (retaining AGPL-3.0-only `LICENSE`, `NOTICE`, and `about.rs` attribution) with vendored GPUI forks under `forks/`:

| Layer | Actual Workspace Crates | Responsibility |
|---|---|---|
| **GPU UI Framework (vendored forks)** | `forks/gpui-pre`, `forks/gpui-pre-windows`, `forks/gpui-component`, `forks/gpui-base`, `forks/gpui-pre-macos`, `forks/gpui-pre-linux`, `forks/gpui-pre-wgpu`, `forks/gpui-pre-web`, `forks/gpui-pre-apple` | Native DirectX 11 + DirectComposition rendering on Windows (including custom HLSL Apple Liquid Glass Dual-Kawase backdrop blur + SDF optical refraction + Fresnel specular rim), DWM Acrylic/MicaAlt backdrop, text shaping, layout, popovers/menus. |
| **Application Shell & Entrypoint** | `crates/ibis-office-app`, `crates/ibis-office-shell`, `crates/ibis-office-base`, `crates/ibis-office-render`, `crates/ibis-office-updater`, `crates/ibis-office-macros` | Single `GearOffice.exe` shell, Liquid Glass Design System (`design_system.rs`), single-row toolbar (`chrome.rs`), menu bar (`menu_bar.rs`), status bar (`status_bar.rs`), file open/save/atomic replace (`save.rs`), AutoRecover (`autorecover.rs`), backup copy (`backup_save.rs`), integrated `GearOffice AI` sidebar (`ai_panel.rs`, `ai_auth.rs`), localization (`vi-VN`, `en`, `ja`). |
| **Document Modules (integrated)** | `crates/ibis-office-docx`, `crates/ibis-office-xlsx`, `crates/ibis-office-pptx`, `crates/ibis-office-pdf` | Writer (DOCX layout, pagination, floating/inline images, tables, rulers, print panel, interactive `10×8` table picker & borders dropdown), Spreadsheet (virtualized sheet view, formula editing, charts, pivots, slicers, timelines), Presentation (slides, masters, animations, transitions, slideshow), PDF viewer/editor. |
| **Document & Calculation Engines** | `crates/ibis-ooxml`, `crates/ibis-formats`, `crates/ibis-doc-model`, `crates/ibis-calc`, `crates/ibis-m-lang`, `crates/ibis-odf`, `crates/ibis-jtd`, `crates/ibis-pdf`, `crates/ibis-emf`, `crates/ibis-eot`, `crates/ibis-xps`, `crates/ibis-xdw`, `crates/ibis-xdw-read`, `crates/ibis-ofd` | Lossless OPC ZIP & XML arena DOM (`ibis-ooxml`), differential baseline-to-current OOXML serializer (`ibis-formats/src/save/`), binary converters (`.doc`, `.xls`, `.xlsb`, `.ppt`), Excel calculation engine (`ibis-calc`), Power Query M parser (`ibis-m-lang`), ODF/PDF/EMF engines. |
| **Services, Automation & Tooling** | `crates/ibis-doc-service`, `crates/ibis-mcp`, `crates/ibis-imgdiff`, `tools/ibis-bench`, `tools/office-compat`, `scripts/build-windows.ps1` | Local MCP document service, visual diff helper, Office compatibility comparison scripts, Windows release packaging (`GearOffice.exe` + `.zip` + SHA-256). |

---

## 2. Component Readiness Audit

### Completed & Working Well (Preserve — Do Not Regress)
- **Unified All-in-One Architecture:** Single `GearOffice.exe` binary integrating Writer, Spreadsheet, Presentation, PDF, and GearOffice AI.
- **Lossless XML Tree (`crates/ibis-ooxml/src/xml.rs`):** Arena-based XML parser/writer preserving exact source bytes of untouched tags, attribute order, prefixes, unknown namespaces, `mc:AlternateContent`, `extLst`, comments, CDATA, processing instructions, and BOM.
- **Verbatim ZIP Part Preservation (`crates/ibis-ooxml/src/package.rs`, `zip.rs`):** Untouched ZIP entries are copied raw (compressed payload + local header extra fields + data descriptors) byte-for-byte. Verified against corpus (`corpus_roundtrip::untouched_save_is_identical` and `regenerated_save_means_the_same`).
- **Differential OOXML Save Architecture (`crates/ibis-formats/src/save/`):** Keeps original `Package` + baseline `Presentation` + `SourceMap`, mutating only changed XML nodes and refusing unsupported structural mutations explicitly instead of silently dropping data.
- **Native DirectX 11 Apple Liquid Glass UI & Chrome (`forks/gpui-pre-windows`, `ibis-office-shell`, `ibis-office-docx`):** Dual-Kawase GPU backdrop blur, SDF edge refraction, Fresnel specular rim, `Performance / Balanced / Ultra` live switching, single-row Word toolbar, clean single-brand header, interactive `10×8` Insert Table grid, full Borders dropdown, `Ctrl+P` print panel priority, UTF-8 byte-buffered SSE streaming for GearOffice AI, Windows 11 DWM MicaAlt/Acrylic + rounded window corners.
- **AutoRecover & Optional Backup Copy (`autorecover.rs`, `backup_save.rs`):** Periodic recovery snapshots and configurable `.xlk`/`.xlsx` pre-write backups.

### Partially Implemented / Active Gaps
- **P0 — Pre-Save OPC Structural Validation:** `ibis_ooxml::Package::save` previously wrote ZIP output without validating well-formedness of modified XML parts, dangling internal relationships, duplicate relationship IDs, missing Content-Types, or entry path safety prior to replacing the destination file.
- **P0 — ZIP Reader Security & Integrity (`ibis-ooxml/src/zip.rs`, `ibis-formats/src/zip.rs`):** Previously lacked path traversal rejection (`..`, absolute `/`, `\0`, drive prefixes), lacked ZIP bomb decompression limits (trusted 32-bit `entry.size` up to 4 GiB with no total uncompressed cap or bomb-ratio check), lacked `checked_add` offset guards, and did not verify CRC-32 checksums on `Archive::read`.
- **P0 — Crash-Proof Atomic Save Durability (`crates/ibis-office-shell/src/save.rs`):** `write_replacing` used bare `std::fs::write` without `File::sync_all()` (`FlushFileBuffers`) prior to `rename`, lacked transient Windows antivirus/indexer retry on rename, and had no pre-write OOXML validation gate before overwriting disk files.
- **P0 — Macro-Enabled → Macro-Free Save-As Consistency (`ibis-office-xlsx`, `ibis-office-pptx`, `ibis-office-docx`):** `.docm → .docx` cleanly called `save_without_macros`, whereas `.xlsm → .xlsx` / `.xltx` and `.pptm → .pptx` / `.potx` / `.ppsx` did not strip `vbaProject.bin` and `macroEnabled` Content-Types when explicitly saved to a macro-free extension (which causes Microsoft Office to reject the file as mismatched/corrupt).
- **P1 — Spreadsheet Engine (`ibis-calc`, `ibis-office-xlsx`):** Broad formula coverage exists in `ibis-calc` (`recalc.rs`), plus stale-formula `fullCalcOnLoad` detection in `save/xlsx.rs`, but requires systematic differential verification against Excel 2024/365 across edge cases, dynamic arrays, volatile functions, and large-workbook benchmarks.
- **P2 — Writer Layout Engine (`ibis-office-docx`):** Strong flow layout, tables, headers/footers, and print layout exist; Vietnamese diacritics/font-fallback preservation and complex administrative DOCX visual parity require systematic differential fixtures.
- **P3 — Presentation Engine (`ibis-office-pptx`):** Slide/master/chart/animation/transition round-trip exists; advanced transitions (e.g., Morph) and SmartArt/EMF fidelity need expanded test fixtures.
- **P4 — Future-Proof Compatibility:** XML/OPC preservation handles unknown parts/extensions well; formal Compatibility Profiles, Capability Detection UI warnings, and an explicit Extensible Formula/Handler Registry remain to be structured cleanly.
- **P6 — Unified Multi-Document Tabs:** Currently uses multi-window document hosting; unified in-window tab bar with drag-reorder, pin, and session restore is planned for P6.
- **P8 — VBA Execution:** `vbaProject.bin` is preserved intact (never executed unsafely); sandboxed VBA runtime/editor is not yet implemented.

---

## 3. Baseline Verification Results (Before P0 Edits)

Executed offline with `cargo +1.95.0 test --offline --locked`:

| Suite | Result | Notes |
|---|---|---|
| `ibis-ooxml` unit tests (`--lib`) | **PASS (42 / 42)** | Covers XML lossless round-trip, ZIP copy, OPC package, CFB, encryption, XML-DSIG c14n. |
| `ibis-ooxml` `corpus_roundtrip` | **PASS (2 / 2)** | All `.docx`, `.xlsx`, `.pptx` files in `test/benchmark` and `test/editing` pass byte-identical untouched save and semantic regenerated save. |
| `ibis-ooxml` `office_encrypted` | **PRE-EXISTING FAIL (0 / 2)** | Missing external Office fixture `xlsx-encrypted.xlsx` (`os error 3`, not checked into workspace). Marked `NOT VERIFIED`. |
| `ibis-formats` `--lib zip` | **PASS (3 / 3)** | Baseline reader tests (`reads_stored_entry`, `rejects_non_zip`, etc.). |

---

## 4. Immediate P0 Implementation Plan

Following `AGENTS.md` Section 26 (Priority P0 first, zero regressions to existing UI/features):
1. Harden `ibis-ooxml/src/zip.rs` and `ibis-formats/src/zip.rs` against Path Traversal, ZIP Bombs, integer overflow, and CRC-32 corruption.
2. Implement `Package::validate()` in `ibis-ooxml/src/package.rs` (well-formed XML, Content-Types coverage, internal relationship integrity, duplicate `rId` detection, entry name safety) and enforce it before saving in `ibis-formats::Source::save` and `ibis-office-shell::save_to`.
3. Upgrade `write_replacing` / `write_in_place` in `ibis-office-shell/src/save.rs` with `File::sync_all()` durability and safe transient Windows rename retry.
4. Generalize `Source::has_macros()` and cleanly strip macros ONLY when explicitly saving macro-enabled files (`.xlsm`, `.pptm`, `.docm`) to macro-free extensions (`.xlsx`, `.xltx`, `.pptx`, `.potx`, `.ppsx`, `.docx`, `.dotx`), while preserving `vbaProject.bin` verbatim when saving in macro-enabled extensions.
5. Add automated P0 regression tests covering ZIP security, OPC validation failures, unknown parts / `customXml` / `mc:AlternateContent` / `extLst` / embedded binaries / media / VBA round-trip across DOCX, XLSX, PPTX, and unsupported `_xlfn.*` Excel formula cached-value preservation.
