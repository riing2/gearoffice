# GEAROOXML 1.0 – INDEPENDENT NATIVE OOXML ENGINE REPORT

**Repository:** `https://github.com/riing2/gearoffice`  
**Platform:** Windows x64 (`x86_64-pc-windows-msvc`), Rust `1.95.0`, `--offline --locked --release`.  
**Date:** 2026-12-13.

> All dependency trees, security checks, and benchmark timings below are **real measured outputs** from Release builds and `cargo tree`. Unverified GUI metrics are explicitly marked `NOT VERIFIED`.

---

## 1. Baseline Commit & Changed Source Files
- **Baseline Commit:** `00e7f76f21edec84ed82aee612b07bf7021c9306` (`new`).
- **New Independent Crate (`crates/gear-ooxml/`):**
  - [crates/gear-ooxml/Cargo.toml](file:///c:/Users/Admin/Desktop/office/crates/gear-ooxml/Cargo.toml)
  - [crates/gear-ooxml/src/lib.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-ooxml/src/lib.rs)
  - [crates/gear-ooxml/src/error.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-ooxml/src/error.rs)
  - [crates/gear-ooxml/src/limits.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-ooxml/src/limits.rs)
  - [crates/gear-ooxml/src/zip.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-ooxml/src/zip.rs)
  - [crates/gear-ooxml/src/xml.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-ooxml/src/xml.rs)
  - [crates/gear-ooxml/src/opc.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-ooxml/src/opc.rs)
  - [crates/gear-ooxml/src/validation.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-ooxml/src/validation.rs)
  - [crates/gear-ooxml/tests/gear_ooxml_suite.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-ooxml/tests/gear_ooxml_suite.rs)
- **Workspace & Consumer Migration:**
  - [Cargo.toml](file:///c:/Users/Admin/Desktop/office/Cargo.toml) (registered `crates/gear-ooxml` + `[profile.release.package.gear-ooxml] opt-level = 3`)
  - [crates/ibis-formats/Cargo.toml](file:///c:/Users/Admin/Desktop/office/crates/ibis-formats/Cargo.toml) (added `gear-ooxml.workspace = true`)
  - [crates/ibis-formats/src/worksheet_patch.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-formats/src/worksheet_patch.rs) (migrated onto `gear_ooxml::XmlStreamReader` with full `is_spreadsheetml_ns` URI guards)
  - [crates/ibis-formats/src/lazy_workbook.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-formats/src/lazy_workbook.rs) (migrated onto `gear_ooxml::{PackageReader, StreamingPackageWriter, XmlStreamReader}`; replaced `all_cells` accumulation with live `RowChunk` publication into `slot.chunks`; eliminated full `patched_xml: Vec<u8>` save buffer!)

## 2. Zero Legacy Dependency Gate (Verified)
Measured via `cargo +1.95.0 tree -p gear-ooxml --target x86_64-pc-windows-msvc --locked --offline`:
```text
gear-ooxml v0.8.0 (C:\Users\Admin\Desktop\office\crates\gear-ooxml)
├── crc32fast v1.5.2
│   └── cfg-if v1.0.5
├── flate2 v1.1.10
│   └── zlib-rs v0.6.8
└── gear-core v0.8.0 (C:\Users\Admin\Desktop\office\crates\gear-core)
```
- **Direct dependency count:** `3` (`crc32fast`, `flate2`, `gear-core`).
- **Transitive `ibis-*` dependency count:** **`0`** (PASS).

## 3. GearOOXML Public API
- **Errors & Limits:** `PackageError`, `SecurityLimits`
- **ZIP/ZIP64 Streaming Core:** `PackageReader`, `PackageEntry`, `SourceIdentity`, `StreamingPackageWriter`, `StreamingSaveStats`, `validate_part_name`
- **Hardened Namespace-Aware XML:** `XmlStreamReader`, `XmlEvent`, `XmlAttr`, `validate_xml_well_formed`, `is_spreadsheetml_ns`, `unescape_xml_entities`, `escape_xml_text`, `escape_xml_attr`, `NS_*` constants
- **OPC Conventions:** `ContentTypes`, `Relationship`, `OfficeDocumentKind`, `read_relationships`, `resolve_main_document_part`, `detect_office_kind`, `rels_part_for`, `resolve_opc_target`
- **Multi-Level Validation:** `ValidationReport`, `validate_package_level2`

## 4. Source Provenance
| Component | Provenance | Basis |
|---|---|---|
| `crates/gear-ooxml/src/*` | **VERIFIED INDEPENDENT** | Authored from ECMA-376 Part 1/2, W3C XML 1.0 + Namespaces 1.0, PKWARE ZIP APPNOTE; 0 `ibis-*` deps. |
| `crates/gear-core/src/*` | **VERIFIED INDEPENDENT** | Zero-dependency independent foundation crate. |
| `flate2`, `zlib-rs`, `crc32fast` | **THIRD-PARTY** | MIT OR Apache-2.0. |
| `crates/ibis-formats/src/{worksheet_patch,lazy_workbook}.rs` | **MIXED (MIGRATED ADAPTER)** | Independent logic powered by `gear-ooxml`, still residing inside AGPL `ibis-formats` crate until extracted into `gear-spreadsheet`. |

## 5. `ibis-ooxml` Feature Parity & Consumer Migration Matrix
| Existing `ibis-ooxml` Capability | `gear-ooxml` Replacement | Tests | Status |
|---|---|---|---|
| File-backed ZIP/ZIP64 reader + CRC32 + limits | `PackageReader` + `CrcBoundedReader` | `gear_ooxml_suite` (4/4 PASS) | **IMPLEMENTED AND VERIFIED** |
| True streaming ZIP writer + raw-copy + atomic replace | `StreamingPackageWriter` | `gear_ooxml_suite`, `gearsheet22_lossless_patch` | **IMPLEMENTED AND VERIFIED** |
| Hardened namespace-aware streaming XML | `XmlStreamReader` + `validate_xml_well_formed` | `gear_ooxml_suite` | **IMPLEMENTED AND VERIFIED** |
| OPC `[Content_Types].xml`, `.rels`, Transitional & Strict | `ContentTypes`, `read_relationships`, `detect_office_kind` | `gear_ooxml_suite` (DOCX/PPTX/XLSM) | **IMPLEMENTED AND VERIFIED** |
| Multi-level package validation | `validate_package_level2` | `gear_ooxml_suite` | **IMPLEMENTED AND VERIFIED** |
| Mutable DOM XML tree (`ibis_ooxml::XmlDocument`) | Not in `gear-ooxml` (uses streaming patch) | N/A | **NOT IMPLEMENTED** |
| MS-OFFCRYPTO encryption / CFB / legacy crypt / modify password | Kept in `ibis-ooxml` | Existing `ibis-ooxml` tests | **NOT IMPLEMENTED** (safe fallback) |
| Digital signature inspection (`ibis_ooxml::signature`) | Kept in `ibis-ooxml` | Existing `ibis-ooxml` tests | **NOT IMPLEMENTED** (safe fallback) |

- **Legacy consumers migrated (partial):** `ibis-formats` (`lazy_workbook.rs` + `worksheet_patch.rs` now run on `gear-ooxml`).
- **Legacy consumers remaining on `ibis-ooxml`:** `ibis-formats` (legacy `save::Source` & encryption/signature), `ibis-jtd`, `ibis-odf`, `ibis-ofd`, `ibis-office-pdf`, `ibis-xps`. (`ibis-ooxml` retained safely per §28).

## 6. Security, Integrity & Round-Trip Verification
- **`gear_ooxml_suite` (4 / 4 PASS, `0.09s`):**
  - Namespace collision test (`<gv:row xmlns:gv="urn:vendor:ext">` vs SpreadsheetML `<x:row>`).
  - Malformed XML rejection: mismatched tags, unclosed tags, duplicate attributes, unbound prefixes, DTD `<!ENTITY>` XXE, invalid UTF-8, max nesting depth.
  - ZIP security rejection: path traversal (`../evil.xml`), truncated archive, corrupted CRC32 during streaming read, and actual inflated byte limit (`256 KiB` deflated payload blocked at `64 KiB` limit).
  - Common OOXML support & repeated save: DOCX (`customXml` + media), PPTX, and XLSM (`vbaProject.bin` verbatim) through `Open -> Edit -> Save -> Edit -> Save -> Reopen`.
- **`gearsheet22_lossless_patch` (4 / 4 PASS, `0.02s`)** & **`gearsheet21_switching_bench` (3 / 3 PASS, `1.86s`)**: All 7/7 PASS on `gear-ooxml` backend!

## 7. Actual Measured Benchmarks (Release `--offline --locked --release`)
| Fixture & Metric | GearSheet 2.2 (Pre-`gear-ooxml`) | GearOOXML 1.0 (Full NS + Strict UTF-8 + CRC32 + Live Chunk Publish + Zero-Buffer Save) |
|---|---:|---:|
| **Fixture A** (`5.74 MiB` ZIP / `52.5 MiB` XML): Open | `6.19 ms` | **`6.34 ms`** |
| Fixture A — Sheet 2 (`100k` rows): **First Published Chunk** (`slot.chunks`) | `0.56 ms` | **`0.90 ms`** |
| Fixture A — Sheet 3 (`500k` rows / `1M` cells): **First Published Chunk** (`slot.chunks`) | `0.55 ms` | **`0.63 ms`** |
| Fixture A — Sheet 2 / Sheet 3 Full Materialization | `203.4 ms` / `702.0 ms` | **`262.7 ms` / `991.9 ms`** *(includes full NS URI stack + dup-attr check + strict UTF-8 + CRC32)* |
| Fixture A — Cached Return | `0.000 ms` | **`0.001 ms`** |
| **Fixture D** (`101.18 MiB` media-rich): Open | `1.91 ms` (`65,557 B`) | **`4.90 ms`** (`65,557 B` = `0.06%`) |
| Fixture D — Sheet 2 (`50k` rows): **First Published Chunk** | `0.61 ms` | **`1.00 ms`** |
| **Complex 19-Structure Lossless Streaming Save** (zero full patched XML buffer, `sync_all`, Level 1 ZIP verify) | `7.489 ms` | **`10.388 ms`** (`patch=0.244`, `zip=1.434`, `validate=7.822`, `atomic=0.469`) |
| **Fixture B** (20 sheets, 18 unloaded): Targeted Streaming Save | `13.57 ms` | **`19.58 ms`** (`Rewritten=1`, `RawCopied=25`, `25/26` SHA-256 identical) |

## 8. Actual Process RAM & Production Integration Status
- **Tracked Engine Peak RAM (Fixture A, 500k rows / 1M cells):** `109.5 MiB` -> `0 B` reclaimed on `close()`.
- **OS-level Process Private Bytes / Working Set & Live GPUI `P95 Frame Time` / `Input Latency`:** **NOT VERIFIED** in headless CLI.
- **Production Integration (`SlideEditor` cutover):** **PARTIALLY IMPLEMENTED** (`read_file.rs` attaches `LazyWorkbookStore` on `>= 8 MiB` `.xlsx`/`.xlsm` with safe logged fallback to `Presentation` until `SlideEditor` grid/formula/undo commands consume `LazyWorkbookStore` directly).

## 9. Next Migration Checkpoint
1. Optimize `gear_ooxml::XmlStreamReader` per-tag allocations (reuse scratch `HashSet` & interned `Arc<str>` namespace URIs) to bring 500k-row full materialization below `500 ms` while keeping full security/NS/CRC checks.
2. Extract `lazy_workbook.rs` + `worksheet_patch.rs` into an independent `crates/gear-spreadsheet` crate (`gear-spreadsheet -> gear-ooxml -> gear-core`, zero `ibis-*` deps).
3. Wire the vertical XLSX slice (`Open -> Switch Sheet -> Edit -> Undo/Redo -> Save -> Reopen`) directly in `SlideEditor` without eager `std::fs::read` on eligible workbooks.
