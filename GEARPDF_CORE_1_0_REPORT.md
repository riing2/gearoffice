# GEARPDF CORE 1.0 REPORT

**Date:** 2026-12-13  
**Mode:** `SOURCE_ONLY` (No `cargo check`, `cargo build`, `cargo test`, or benchmarks executed)  
**Verification Status:** `NOT VERIFIED` (compile, unit tests, and runtime behavior pending next build/verification phase)

---

## 1. Audited PDF Libraries & Licensing (`Cargo.lock`)

Existing workspace dependencies in `Cargo.lock` were audited for permissiveness, Rust purity, and suitability across parsing, rendering, decompression, and serialization:

| Crate | Version | License | Role | Audit Verdict |
|---|---|---|---|---|
| `hayro-syntax` | `0.7.2` | Apache-2.0 | Low-level PDF syntax & object parsing | **APPROVED** (permissive, pure Rust; candidate for PDF 1.5+ XRef/Object streams & decryption extensions) |
| `hayro-interpret` | `0.7.0` | Apache-2.0 | PDF content-stream interpreter & graphics state | **APPROVED** (permissive, pure Rust; planned adapter target for `gear-render` GPU PDF rendering) |
| `krilla` | `0.8.2` | MIT OR Apache-2.0 | High-level PDF generation / export | **APPROVED** (permissive; suitable for PDF export from Writer/Spreadsheet/Presentation) |
| `flate2` | `1.1.10` | MIT OR Apache-2.0 | FlateDecode (zlib/deflate) stream decompression/compression | **USED IN `gear-pdf` 1.0** |
| `weezl` | `0.1.12` | MIT OR Apache-2.0 | LZWDecode decompression | **APPROVED** (available for Phase 1.1 filter expansion) |
| `miniz_oxide` | `0.8.9` | MIT OR Zlib OR Apache-2.0 | Pure-Rust deflate backend | **APPROVED** |
| `j2k-rs` | `0.8.0` | Apache-2.0 | JPXDecode (JPEG 2000) | **APPROVED** (available for Phase 1.1 image decode) |

- **Zero `ibis-*` dependencies** in `crates/gear-pdf`.
- **Zero GPL / LGPL / AGPL** dependencies introduced.
- `LICENSE`, `NOTICE`, and existing attribution remain untouched.

---

## 2. Independent Crate Architecture (`crates/gear-pdf/`)

Created `crates/gear-pdf` depending strictly on `gear-core`, `gear-model-primitives`, and `flate2`:

- **`src/error.rs`**: Explicit typed error taxonomy (`PdfError`) covering malformed headers/xrefs, cyclic page/object references, security bound violations, encrypted document rejection, signed document modification blocks, unsupported filters, and transactional save/validation failures.
- **`src/limits.rs`**: `PdfSecurityLimits` enforcing strict resource & attack-surface budgets on every open:
  - `max_file_bytes`: 256 MiB
  - `max_object_count`: 500,000 objects
  - `max_recursion_depth`: 64
  - `max_decompressed_stream_bytes`: 32 MiB
  - `max_decompression_ratio`: 100x (zip-bomb guard)
  - `max_page_count`: 50,000 pages
- **`src/cos.rs`**: ISO 32000-1 COS object model (`ObjRef`, `CosValue`, `CosDict`, `CosStream`, `PdfRect`, `PdfSecurityFlags`, `PdfCapabilityReport`, `PdfPageInfo`, `PdfMetadata`) — completely independent of Word flow models.
- **`src/reader.rs`**: Progressive, hardened PDF reader (`PdfDocument`):
  - Validates `%PDF-` header, `startxref`, classic cross-reference tables + `/Prev` incremental revision chains, and trailer dictionary.
  - Detects `/Encrypt` (blocks opening without valid credentials; never bypasses permissions), `/Sig` / `/SigFlags` (flags signed PDFs), and `/JavaScript` / `/JS` / `/OpenAction` (flagged & never auto-executed).
  - Traverses `/Pages` tree with cycle detection (`HashSet<ObjRef>`) and recursion depth guard, resolving inherited `/MediaBox`, `/CropBox`, `/Rotate`, and `/Resources`.
  - Progressive page access: `open_bytes()` / `open_file()` builds metadata + lightweight page index only; `read_page_content_streams(page_idx)` decodes visible page streams on demand with bounded `flate2` decompression.
  - Produces separated capability gate (`can_native_read`, `can_native_render`, `can_native_edit`, `can_native_save`, plus human-readable `unsupported_reasons`).
- **`src/text.rs`**: Explicit text extraction (`ToUnicodeMap`, `extract_page_text`):
  - Parses CMap `beginbfchar`/`endbfchar` and `beginbfrange`/`endbfrange` mappings into `ToUnicodeMap`.
  - Tracks PDF text state (`BT`/`ET`, `Tf`, `Tm`, `Td`, `TD`, `T*`, `Tj`, `TJ`) and extracts positioned `ExtractedTextSpan`s distinguishing visual coordinates from reading order.
  - **Zero silent guessing**: glyphs without an explicit `ToUnicode` or standard PDF encoding mapping are reported as unmapped rather than fabricated. OCR remains strictly out-of-band.
- **`src/writer.rs`**: Object-aware incremental PDF mutation & transactional save:
  - `PdfMutation` commands: `RotatePage`, `ReorderPages`, `DeletePage`, `InsertBlankPage`, `AddTextAnnotation`, `SetFormFieldValue`, `SetMetadata`, `AppendPageTextOverlay`.
  - Blocks silent modification of digitally signed documents (`SignedDocumentModificationBlocked`).
  - Preserves original PDF bytes verbatim and appends valid ISO 32000 incremental update sections (new/updated indirect objects, incremental `xref` subsection, updated `trailer` with `/Prev`, `startxref`, `%%EOF`).
  - Transactional save (`save_incremental_transactional`): writes to staging temp file in target directory, re-parses staged bytes with `PdfDocument::open_bytes` to validate structural integrity before commit, and atomically replaces target (`ReplaceFileW` on Windows / atomic rename fallback). Never overwrites original file on validation failure.
- **`src/tests.rs`**: Synthetic unit tests covering valid multi-page open, security limit enforcement (cycle detection, decompression bomb, encrypted rejection, JS flag), `ToUnicode` extraction, incremental rotation/annotation/metadata mutation + reload verification, and signed-document write protection. (**`NOT VERIFIED`** in `SOURCE_ONLY` mode.)

---

## 3. Production Shell Integration

- Registered `crates/gear-pdf` in root `Cargo.toml` (`members`, `[workspace.dependencies]`, `[profile.release.package.gear-pdf] opt-level = 3`) and `crates/ibis-office-shell/Cargo.toml`.
- Added `crates/ibis-office-shell/src/native_pdf.rs` (`pub mod native_pdf;` in `crates/ibis-office-shell/src/lib.rs`):
  - `open_pdf_progressive_on_demand(path)`: progressive metadata/page-index open with explicit capability reporting (`NativePdfInspectResult`).
  - `save_native_pdf_changeset(path, mutations)`: transactional incremental save routed through `gear-pdf`.
- Existing PDF rendering/editing UI (`ibis-pdf` / `ibis-office-pdf`) remains intact as the active visual fallback until `hayro-interpret` → `gear-render` GPU rendering adapter is implemented and verified.

---

## 4. Known Limitations & Unsupported Features (Safe Fallback / Rejection)

1. **PDF 1.5+ Cross-Reference Streams (`/Type /XRef`) & Object Streams (`/ObjStm`)**: Not yet parsed natively by `gear-pdf` 1.0 reader; explicitly rejected with `PdfError::UnsupportedFeature` so callers safely fall back to legacy PDF engine. Planned for GearPDF 1.1 (or via `hayro-syntax`).
2. **Stream Filters**: `FlateDecode` supported with bounded decompression; `LZWDecode`, `ASCII85Decode`, `CCITTFaxDecode`, `JBIG2Decode`, `DCTDecode`, `JPXDecode` return `UnsupportedFilter` cleanly.
3. **Encrypted PDFs**: Detected via `/Encrypt` and rejected (`PdfError::EncryptedDocument`) until credentialed Standard Security Handler decryption is implemented.
4. **Visual GPU Rendering**: `can_native_render` is explicitly `false` in GearPDF 1.0; full visual page rendering continues via existing PDF renderer until `hayro-interpret` → `gear-render` integration.
5. **Verification**: All code written in `SOURCE_ONLY` mode — `cargo check`, `cargo test -p gear-pdf`, and runtime testing are **`NOT VERIFIED`**.
