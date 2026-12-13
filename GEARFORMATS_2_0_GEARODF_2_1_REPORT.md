# GEARFORMATS 2.0 + GEARODF 2.1 REPORT

**Date:** 2026-12-13  
**Mode:** `SOURCE_ONLY` (DO NOT BUILD, DO NOT COMPILE, DO NOT TEST)  
**Verification Status:** `NOT VERIFIED`

---

## 1. GearODF 2.1 — Native ODT & ODP Transactional Save (`crates/gear-odf/`)

- **`src/odt.rs` (`OdtParagraphEdit`, `save_odt_edits_transactional`)**: Native transactional ODT/OTT paragraph patching in `content.xml` preserving `mimetype`, `META-INF/manifest.xml`, `styles.xml`, `meta.xml`, `settings.xml`, and embedded `Pictures/`/`Object*` parts; validates XML well-formedness + full `OdtDocument::open(&staging)` re-parse before atomic `ReplaceFileW`. **NEVER converts ODT to DOCX.**
- **`src/odp.rs` (`OdpSlideTextEdit`, `save_odp_edits_transactional`)**: Native transactional ODP/OTP slide text patching in `content.xml` preserving master pages, animations, styles, and media; validates XML + `OdpDocument::open(&staging)` before atomic `ReplaceFileW`. **NEVER converts ODP to PPTX.**

---

## 2. Clean-Room Vector Metafile, Embedded Font & XPS Implementations (`crates/gear-formats/`)

Replaced auditor-only placeholders with actual spec-based clean-room decoders (while keeping legacy fallbacks intact until verified):

- **`src/emf.rs` (`decode_emf`, `decode_wmf`)**: Clean-room `[MS-EMF]` & `[MS-WMF]` binary record decoders producing neutral `VectorMetafileScene` (`MoveTo`, `LineTo`, `Rectangle`, `Ellipse`, `Polygon`) with `MAX_METAFILE_RECORDS = 250,000` limit and `skipped_records` tracking for complex GDI+ fallback.
- **`src/eot.rs` (`unpack_eot_font`)**: Clean-room W3C Embedded OpenType (`EOT`) unpacker validating `MagicNumber == 0x504C`, versions `v1.0`/`v2.1`/`v2.2`, UTF-16LE name records, and `TTEMBED_XORENCRYPTDATA` (`0x50`) decryption into raw `sfnt` (TTF/OTF) bytes; explicitly rejects `TTEMBED_TTCOMPRESSED` (MTX) to route safely to fallback.
- **`src/xps.rs` (`XpsDocumentIndex`)**: Clean-room ECMA-388 OpenXPS/XPS progressive reader via `gear-ooxml::PackageReader` indexing `.fpage` parts and decoding `<FixedPage>`, `<Glyphs>`, and `<Path>` on demand.
- **`src/rich_export.rs`**: Rich RTF 1.x exporter (Vietnamese `\uN?` Unicode + bold/italic/headings), self-contained offline HTML5 exporter (zero external URLs/scripts), and RFC 4180 CSV/TSV exporter with UTF-8 BOM & leading-zero preservation.

---

## 3. Unified Registry & Shell Integration

- Updated `crates/gear-formats/src/{registry.rs, media.rs, lib.rs}` with `SourceFormat::Xps`, updated `Odt`/`Odp` native edit/save capabilities, and updated `MediaAuditInfo` decoder bindings.
- Wired `decode_metafile_native`, `unpack_embedded_eot_native`, and `open_xps_progressive_native` into `crates/ibis-office-shell/src/native_formats.rs`.
- Retained `ibis-emf`, `ibis-eot`, `ibis-xps`, `ibis-odf`, and `ibis-formats` as active fallbacks until full build/test verification passes.
- **Verification Status:** `NOT VERIFIED` (`SOURCE_ONLY` mode).
