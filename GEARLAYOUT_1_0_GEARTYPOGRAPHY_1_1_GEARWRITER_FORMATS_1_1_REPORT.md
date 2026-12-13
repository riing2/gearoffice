# GEARLAYOUT 1.0 + GEARTYPOGRAPHY 1.1 + GEARWRITER FORMATS 1.1 REPORT

- **Date:** 2026-12-13
- **Repository:** https://github.com/riing2/gearoffice
- **Baseline Commit:** `3218658a5cff5517965a4e7c14b31eef4c5d91e3`
- **Execution Mode:** Source-Code Only (**NO** build, **NO** compile, **NO** `cargo check`, **NO** `cargo test`, **NO** benchmark, **NO** EXE/installer)
- **Verification Status:** `NOT VERIFIED`

---

## 1. Fixed P0 Data Integrity & Performance Issues

1. **Destructive Paragraph Text Mutations (`crates/gear-writer-formats/src/writer.rs`)**:
   - Replaced destructive whole-paragraph flattening with **run-aware text mutations**: `ReplaceRunText`, `InsertTextInRun`, `DeleteTextRangeInRun`.
   - Invalid byte offsets or non-char-boundary offsets now return `Err(WriterFormatError::MutationOutOfRange)` — NEVER silently clamped.
   - `ReplaceParagraphText` now inspects paragraph structure and returns `Err(WriterFormatError::ProtectedInlineBoundary)` if a paragraph contains multiple runs or protected inline content (`hyperlink`, `fldChar`, `instrText`, `fldSimple`, `ins`, `del`, `drawing`, `pict`, `oMath`, `footnoteReference`, `endnoteReference`, `sdt`, `commentReference`).
   - Detects actual WordprocessingML prefix (`detect_wml_prefix`) for both Strict and Transitional namespaces instead of hardcoding `w:`, and prevents duplicate `<pPr>` / `<rPr>`.
2. **Transactional Word Save (`crates/gear-writer-formats/src/writer.rs`)**:
   - Writes to an isolated staging package (`*.staging.gearwriter.<pid>`) FIRST.
   - Runs ZIP/CRC read-back, `validate_xml_well_formed`, `validate_package_level2`, mutation completeness verification (`applied_mutation_indices.len() == changeset.mutations.len()`), and `pkg.verify_source_unchanged()` **BEFORE** calling `gear_core::atomic_write::replace_file(&staging_path, dst_path)`.
   - Zero-change same-file saves preserve exact bytes on disk (`noop_byte_preserved = true`).
   - Production save wrapper `apply_targeted_word_changeset()` now mandates explicit `&SourceIdentity`.
3. **Zero Silent Glyph Loss (`crates/gear-typography/src/shaping.rs` & `fallback.rs`)**:
   - Eliminated silent `continue` drops on font/metrics/shaper failure; emits explicit `.notdef` (`glyph_id: 0`, `is_missing: true`) cluster glyphs + structured `ShapingWarning`.
   - Upgraded `FallbackResolver` to **extended grapheme-cluster coverage** so Vietnamese NFD diacritics are never split across two fonts.
   - Upgraded `line_break.rs` with **O(1) `ByteAdvancePrefix`** (eliminating quadratic glyph scans) and **`ParagraphInlineStream`** for multi-run paragraph line breaking.
4. **Removed Unconditional Double Parsing (`crates/ibis-office-shell/src/read_file.rs`)**:
   - Removed unconditional `inspect_word_document_native(path)` on every legacy Word open; replaced with bounded, cached, on-demand `inspect_or_layout_word_on_demand()`.

---

## 2. GearLayout 1.0 Architecture (`crates/gear-layout/`)

- **Zero `ibis-*` or GPUI dependencies** (`gear-layout -> gear-writer-model + gear-typography + gear-model-primitives + gear-core`).
- **16 implemented modules:**
  - `geometry.rs`: Exact integer EMU `PageGeometry`, `MarginsEmu`, `column_rect`, rendering-boundary `emu_to_px` / `px_to_emu`.
  - `inline_layout.rs`: Single-source `PreparedParagraphInlines` shaped via `gear-typography::ShapingEngine`.
  - `line_layout.rs`: Word `LineSpacingRule` (`Single`, `OneAndHalf`, `Double`, `Multiple240`, `Exactly`, `AtLeast`), `TabStop` (`Left`/`Center`/`Right`/`Decimal` + leaders), multi-font line box metrics.
  - `paragraph_layout.rs`: Left/right/first-line/hanging indents, spacing before/after, `keep_with_next`, `keep_lines`, `widow_control`, `page_break_before`.
  - `section_layout.rs`: A4/Letter/custom, Portrait/Landscape, mirror margins, `Continuous`/`NextPage`/`OddPage`/`EvenPage` breaks.
  - `table_layout.rs`: Word `tblGrid`, preferred widths, `gridSpan`, `vMerge`, cell margins, nested tables, `cantSplit`, `tblHeader`.
  - `header_footer.rs`, `footnote_layout.rs`, `floating_layout.rs`: Non-overlapping header/footer slots + `PageFieldValue::Pending/Resolved`, page-aware footnote area reservation, floating wrap exclusion bands.
  - `pagination.rs`: True flow pagination with widow/orphan control, table row pagination with repeated header indices (no duplicated source rows), and progressive `max_pages` cap.
  - `document_layout.rs`: Immutable `LayoutSnapshot` with `node_to_pages`, `paragraphs_by_id`, `tables_by_id`.
  - `hit_test.rs`: `hit_test_page`, `caret_geometry`, `selection_rects_for_paragraph`.
  - `cache.rs` & `incremental.rs`: Bounded `PageLayoutCache` + `relayout_after_paragraph_edit()` (stops propagation on same-height keystrokes!).
  - `diagnostics.rs` & `tests.rs`: `LayoutCapabilityGate`, `LayoutDiagnostics`, `WordReferenceComparison`, and synthetic Vietnamese A4 administrative & repeated-header table tests.

---

## 3. Production Consumer & Remaining Legacy Dependencies

- **First real production consumer:** `crates/ibis-office-shell/src/native_writer.rs` exposes `inspect_or_layout_word_on_demand(path, progressive_first_page)` backed by a bounded 8-document `(PathBuf, SourceIdentity)` cache and `LayoutCapabilityGate`.
- **Remaining legacy Word dependencies:** `ibis-office-docx`, `ibis-office-render`, `ibis-doc-model` remain active for interactive Word UI rendering/editing until `GearRender` 1.0 and native Word Editor cutover.
- **ODS & existing modules:** Untouched and preserved intact.

---

## 4. Pending Verification (`NOT VERIFIED`)

1. `cargo +1.95.0 test -p gear-writer-formats -p gear-typography -p gear-layout`
2. `cargo +1.95.0 check -p ibis-office-app`
3. Microsoft Word interoperability & reference metric/page-count comparison on synthetic Vietnamese A4, mixed-run, nested-table, and DOCM fixtures.
