# GEARFORMATS 1.0 + GEARODF 2.0 REPORT

**Date:** 2026-12-13  
**Mode:** `SOURCE_ONLY` (No `cargo build`, `cargo check`, `cargo test`, or benchmarks executed)  
**Verification Status:** `NOT VERIFIED`

---

## 1. Unified Format Registry (`crates/gear-formats/`)

Created independent crate `crates/gear-formats/` (`0` `ibis-*` dependencies) connecting `gear-ooxml`, `gear-odf`, `gear-pdf`, `gear-writer-formats`, and `gear-presentation-formats` without duplicating existing Gear parsers:

- **`src/registry.rs`**: Content-first signature detection (`detect_format_from_file`, `detect_format_from_bytes`) inspecting actual magic bytes, ZIP `mimetype` (ODF checked **before** OOXML so ODS is NEVER misidentified as XLSX even if renamed), OPC part layout + `vbaProject.bin` macro detection, PDF `%PDF-` + `/Encrypt`, OLE/CFB directory streams, RTF `{\rtf`, and HTML headers.
- **`src/contract.rs`**: Explicit `OpenDisposition` (`NativeOpen`, `ImportAsNew`, `ExplicitConversion`, `Export`) + `plan_format_conversion()` enforcing:
  - Format conversion ONLY when explicitly confirmed by the user (`requires_user_confirmation`).
  - Explicit feature-loss warnings (`MACRO_STRIP`, `LOSSY_TEXT_GRID`, `LOSSY_PLAIN_TEXT`, `ODF_TO_OOXML`).
  - `overwrites_source_allowed = false` for any format conversion.
- **`src/legacy.rs`**: Bounded, zero-Office-runtime legacy readers (`FormatSecurityLimits`: 128 MiB max, 1,048,576 rows, 16,384 cols, nesting depth 128, zero external network fetch):
  - `[MS-CFB]` OLE container header & UTF-16LE directory stream inspector (`DOC`, `XLS`, `PPT`, `EncryptedPackage`, `VBA`).
  - RFC 4180 CSV/TSV parser.
  - RTF 1.x group-stack text extractor (`\par`, `\tab`, `\uN` Unicode escapes, destination skipping).
  - Safe offline HTML text extractor (strips `<script>`/`<style>`, decodes entities, never fetches external resources).
  - UTF-8 BOM-aware TXT reader.
- **`src/media.rs`**: Image, metafile, and embedded font auditor (`EMF`, `WMF`, `SVG`, `JPEG2000`, `TIFF`, `PNG`, `JPEG`, `WebP`, `TrueType`, `OpenType`, `WOFF`, `WOFF2`, `EOT`) mapping each to audited permissive crates (`resvg`/`usvg 0.46`, `image 0.25`, `tiff 0.11`, `j2k-rs 0.8`, `ttf-parser 0.25`, `flate2`, `brotli`) while retaining `ibis-emf` and `ibis-eot` fallbacks where clean-room replacements are not yet fidelity-verified.

---

## 2. GearODF 2.0 Expansion (`crates/gear-odf/`)

Expanded `crates/gear-odf/` (`0` `ibis-*` dependencies) while keeping all existing ODS/OTS streaming & transactional save paths untouched:

- **`src/package.rs`**: Added `MIMETYPE_ODT`, `MIMETYPE_OTT`, `MIMETYPE_ODP`, `MIMETYPE_OTP`, `OdfDocumentKind`, `OdfMetadata`, and `OdfPackage::open_any()` with manifest & `encryption-data` inspection.
- **`src/odt.rs`**: Independent OpenDocument Text (`ODT`/`OTT`) reader (`OdtDocument`, `OdtParagraph`, `OdtTable`, `OdfMetadata`, embedded objects inventory) — never forces `ODT -> DOCX`.
- **`src/odp.rs`**: Independent OpenDocument Presentation (`ODP`/`OTP`) reader (`OdpDocument`, `OdpSlide`, `OdpFrame`, speaker notes, embedded objects inventory) — never forces `ODP -> PPTX`.

---

## 3. Full Format Capability Matrix (`SOURCE_ONLY` — `NOT VERIFIED`)

| Format | Domain | Preferred Backend | Read | Render | Edit | Save | Import | Export | Unsupported / Fallback Notes |
|---|---|---|---|---|---|---|---|---|---|
| `DOCX` / `DOCM` | Writer | `GearWriter` | Yes | Yes (opt-in) | Yes (opt-in) | Yes | Yes | Yes | Complex DrawingML/SmartArt/Track Changes fall back to legacy Word engine; VBA preserved, never auto-executed |
| `DOTX` / `DOTM` | Writer | `GearWriter` | Yes | Yes (opt-in) | Yes (opt-in) | No (Template) | Yes | Yes | Opens as new document (`ImportAsNew`) |
| `XLSX` / `XLSM` | Spreadsheet | `GearSpreadsheet` | Yes | Yes | Yes | Yes | Yes | Yes | PivotTables/Charts/VBA preserved losslessly; VBA never auto-executed |
| `XLTX` / `XLTM` | Spreadsheet | `GearSpreadsheet` | Yes | Yes | Yes | No (Template) | Yes | Yes | Opens as new workbook (`ImportAsNew`) |
| `PPTX` / `PPTM` / `PPSX` / `PPSM` | Presentation | `GearPresentation` | Yes | No (fallback) | Yes (model) | Yes (targeted) | Yes | No | Visual slide rendering remains on legacy renderer until GPU adapter |
| `POTX` / `POTM` | Presentation | `GearPresentation` | Yes | No (fallback) | Yes (model) | No (Template) | Yes | No | Opens as new presentation |
| `PDF` | PDF | `GearPdf` | Yes | No (fallback) | Yes (object) | Yes (tx) | Yes | Yes | PDF 1.5+ XRef streams, encrypted PDFs, and GPU rendering fall back to `ibis-pdf` |
| `ODS` / `OTS` | Spreadsheet | `GearOdf` | Yes | Yes | Yes | Yes (`ODS`) | Yes | Yes | Native streaming + transactional save; NEVER implicitly converted to XLSX |
| `ODT` / `OTT` | Writer | `GearOdf` | Yes | No (fallback) | No (fallback) | No (fallback) | Yes | No | GearODF 2.0 native reader; visual edit/save fall back safely without forcing DOCX |
| `ODP` / `OTP` | Presentation | `GearOdf` | Yes | No (fallback) | No (fallback) | No (fallback) | Yes | No | GearODF 2.0 native reader; visual edit/save fall back safely without forcing PPTX |
| `DOC` / `XLS` / `PPT` | Legacy Office | `LegacyFallback` | Inspect | No | No | No | Yes | No | OLE/CFB binary import-only; no legacy binary writer (explicit Save As to modern format required) |
| `RTF` / `HTML` | Writer | `GearLegacyImport` | Yes | No | No | No | Yes | Yes | Bounded offline extractors; zero remote resource fetching or script execution |
| `TXT` | Writer | `GearLegacyImport` | Yes | No | No | Yes | Yes | Yes | Plain text only (warns on lossy conversion from rich formats) |
| `CSV` / `TSV` | Spreadsheet | `GearLegacyImport` | Yes | Yes | Yes | Yes | Yes | Yes | Single-sheet raw values; warns on formula/style/multi-sheet loss |

---

## 4. Media & Metafile Audit Summary

| Media / Font Format | Audited Permissive Crate | Independent of `ibis-*` | Notes |
|---|---|---|---|
| PNG / JPEG / WebP | `image 0.25` / `zune-jpeg` (MIT/Apache-2.0) | Yes | Ready |
| TIFF | `tiff 0.11` (MIT/Apache-2.0) | Yes | Ready |
| JPEG 2000 (JP2 / J2K) | `j2k-rs 0.8` (Apache-2.0) | Yes | Ready |
| SVG | `usvg` / `resvg 0.46` (MPL-2.0) | Yes | Ready |
| TrueType / OpenType / WOFF / WOFF2 | `ttf-parser 0.25` + `flate2` + `brotli` | Yes | Ready via `gear-typography` |
| EMF / WMF | `ibis-emf` (fallback) | No | Retained to protect vector drawing fidelity |
| EOT (`odttf`) | `ibis-eot` (fallback) | No | Retained until clean-room EOT unpacker |

---

## 5. Production Shell Integration & Remaining Legacy Fallbacks

- Registered `crates/gear-formats` in root `Cargo.toml` and `crates/ibis-office-shell/Cargo.toml`.
- Added `crates/ibis-office-shell/src/native_formats.rs` (`pub mod native_formats;` in `lib.rs`) bridging content-first detection, conversion contracts, and media auditing.
- Retained `ibis-formats`, `ibis-ooxml`, `ibis-odf`, `ibis-emf`, and `ibis-eot` strictly for capabilities not yet verified in native Gear backends.
- **Verification Status:** `NOT VERIFIED` (`SOURCE_ONLY` mode).
