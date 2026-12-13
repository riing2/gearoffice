# GEARWRITER FORMATS 1.0 + GEARTYPOGRAPHY 1.0 REPORT

- **Date:** 2026-12-13
- **Repository:** https://github.com/riing2/gearoffice
- **Execution Mode:** Source-Code Only (**NO** `cargo build`, **NO** `cargo check`, **NO** `cargo test`, **NO** benchmark, **NO** packaging)
- **Verification Status:** `NOT VERIFIED` (pending next authorized build & test pass)

---

## 1. Phase 0 – Upward Scroll Lock Hotfix (Root Cause & Files Changed)

### Verified Root Causes
1. **Bottom-of-sheet sliver window + per-frame no-op refresh loop (`crates/ibis-office-shell/src/editor.rs::sync_native_viewport_on_scroll`)**:
   - Previously `target_r0 = vis_top_row.saturating_sub(128).min(max_pop_row)` was not clamped to `max_pop_row.saturating_sub(NATIVE_VIEWPORT_WINDOW_ROWS - 1)`, creating a narrow window near the bottom where `near_top` triggered immediately upon scrolling up.
   - There was no early exit when `(target_r0, target_r1, target_c0, target_c1) == (win_r0, win_r1, win_c0, win_c1)`, causing `bounds_observer` to rebuild the `Sheet` and trigger `window.refresh()` every frame.
2. **Unconditional `self.workspace_scroll.set_offset(cur_scroll)` during viewport swap**:
   - Because logical `shape.frame` is invariant across viewport swaps, calling `workspace_scroll.set_offset(cur_scroll)` inside `sync_native_viewport_on_scroll()` fought active scrollbar drags and upward wheel deltas.
3. **Spring animator fighting external scrollbar / keyboard scroll (`crates/ibis-office-shell/src/editor.rs::render_window` + `spring_animator.rs`)**:
   - When `smooth_scroll` was still animating downward and the user dragged the scrollbar thumb upward or used Home/End/PageUp/PageDown, `smooth_scroll.tick()` overwrote `workspace_scroll` back toward the stale downward spring position.

### Files Modified
- `crates/ibis-office-shell/src/spring_animator.rs`: Added `SmoothScrollState::current_offset()`.
- `crates/ibis-office-shell/src/editor.rs`:
  - Clamped `target_r0` / `target_c0` to `max_pop_row.saturating_sub(NATIVE_VIEWPORT_WINDOW_ROWS - 1)` / `max_pop_col.saturating_sub(NATIVE_VIEWPORT_WINDOW_COLS - 1)`.
  - Added exact no-op guard `if (target_r0, target_r1, target_c0, target_c1) == (win_r0, win_r1, win_c0, win_c1) { return false; }`.
  - Removed unconditional `self.workspace_scroll.set_offset(cur_scroll)` on viewport swap.
  - Added external scroll-divergence detection (`> 2.0px`) in `render_window()` to cancel `smooth_scroll` immediately when scrollbar drag or keyboard navigation takes control.
- **Preserved intact:** Working ODS open, large sheet virtualization, and transactional ODS Save (`ReplaceFileW`).

---

## 2. Phase 2 – GearWriter Formats 1.0 (`crates/gear-writer-formats/`)

- **Dependency chain:** `gear-writer-formats -> gear-writer-model -> gear-ooxml -> gear-model-primitives -> gear-core` (**ZERO `ibis-*` dependencies**).
- **Modules implemented:**
  - `src/package.rs`: `WordPackageIndex` resolving `main_part`, `styles`, `numbering`, `settings`, `theme`, `headers`, `footers`, `footnotes`, `endnotes`, `comments`, `media`, `vbaProject.bin`, digital signatures (`_xmlsignatures/`), `WordFormatKind` (`Docx`, `Docm`, `Dotx`, `Dotm`), and `WordConformance` (`Transitional`, `Strict`) strictly via OPC relationships (never hardcoding `word/document.xml`).
  - `src/parts.rs`: Streaming parsers for `NumberingTable`, `WordSettings` (including `<w:compat>` flags), `WordTheme` (major/minor Latin/EA/CS fonts + color scheme), headers/footers, footnotes/endnotes, comments, bookmarks, and content controls (`sdtPr`).
  - `src/reader.rs`: `WordDocumentPackage`, `read_word_file()`, `read_word_package()`, style cascade resolver distinguishing `PropertyOrigin::{Explicit, ExplicitlyDisabled, Inherited, Unspecified}` with theme font (`+mj-lt`, `+mn-lt`, etc.) and theme color resolution, plus `WordInspectionSummary`.
  - `src/writer.rs`: `WordMutation` (`ReplaceParagraphText`, `InsertTextInParagraph`, `DeleteTextRangeInParagraph`, `SetParagraphAlignment`, `SetRunFormatting`, `ReplaceTableCellParagraphText`), `WordChangeset`, and `save_word_changeset_lossless()`:
    - Verifies source file unchanged (`SourceIdentity`).
    - Blocks silent mutation of digitally signed documents unless `allow_invalidate_signatures == true`.
    - Stream-patches ONLY `main_part` while preserving unknown XML elements, attributes, namespaces, headers/footers, styles, media, custom XML, and `vbaProject.bin` byte-for-byte.
    - Validates patched XML (`validate_xml_well_formed`), streams via `StreamingPackageWriter`, runs Level-2 OPC validation (`validate_package_level2`), and replaces atomically via `gear_core::atomic_write::replace_file`.
  - `src/tests.rs`: Synthetic Vietnamese DOCM round-trip (custom main part + VBA + unknown XML preservation + style origin) and signed-document block tests (not yet executed).

---

## 3. Phase 3 & 4 – GearTypography 1.0 (`crates/gear-typography/`)

- **Dependency chain:** `gear-typography -> gear-model-primitives + gear-core` + already-audited MIT/Apache-2.0 crates in `Cargo.lock` (`fontdb 0.23`, `ttf-parser 0.25`, `harfrust 0.5`, `unicode-segmentation 1.13`, `unicode-linebreak 0.1`, `unicode-bidi 0.3`). **ZERO `ibis-*` dependencies.**
- **Modules implemented:**
  - `src/font.rs` & `src/font_database.rs`: Lazy `OnceLock` OS font discovery (`FontDatabase::global()`), exact Word font family matching (`Times New Roman`, `Arial`, `Calibri`, `Cambria`, `Aptos`), bounded on-demand face-bytes cache (`MAX_CACHED_FACE_BYTES_ENTRIES = 64`), zero startup overhead when opening Spreadsheet/PDF.
  - `src/font_metrics.rs`: Exact OpenType/TrueType `FontMetrics`, `ScaledFontMetrics`, `GlyphMetrics` via `ttf-parser` (`OS/2` `usWinAscent`/`usWinDescent`/`sTypoAscender`/`sTypoDescender`, `hhea`, `cap_height`, `x_height`, EMU conversion without early rounding).
  - `src/fallback.rs`: Per-character glyph-coverage `FallbackResolver` keeping supported characters in the primary font and recording `FontSubstitutionRecord`s.
  - `src/grapheme.rs`: Strict separation of UTF-8 byte offsets, UTF-16 code units, Unicode scalars, and extended grapheme clusters; Vietnamese NFC/NFD caret, Backspace, and Delete safety without auto-normalizing source text.
  - `src/bidi.rs`: UAX #9 bidirectional analysis via `unicode-bidi`.
  - `src/spacing.rs`: Word spacing semantics (`char_spacing` Twips, `kern_threshold`, `baseline_shift`, superscript/subscript ~65% scaling, horizontal scale %, small caps, tab stops, `doNotExpandShiftReturn`, NBSP/nonbreaking hyphen).
  - `src/shaping.rs`: HarfRust OpenType shaping (`kern`, `liga`, `mark`, `mkmk`) preserving Vietnamese diacritic anchor positioning and cluster UTF-8 offsets.
  - `src/line_break.rs`: UAX #14 line-breaking (`unicode-linebreak`) respecting NBSP/nonbreaking hyphen/soft hyphen/explicit breaks and Word justify semantics (never stretching the last line of a paragraph).
  - `src/text_measurement.rs`: Unified `TextMeasurementEngine` (`shape_run`, `measure_run`, `measure_line`, `baseline_metrics`, `glyph_positions`, `measure_clusters`, `caret_position_emu`, `hit_test_x_emu`).
  - `src/cache.rs`: Bounded `TypographyCache` with composite `ShapedRunKey` and `invalidate_paragraph(StableNodeId)` incremental invalidation.
  - `src/tests.rs`: Synthetic tests for Vietnamese NFC/NFD grapheme & Backspace safety, Word justify last-line & NBSP rules, and bounded cache invalidation (not yet executed).

---

## 4. Phase 5 – Production Integration

- Registered `crates/gear-writer-formats` and `crates/gear-typography` in root `Cargo.toml` (`members`, `[workspace.dependencies]`, and `opt-level = 3` release overrides).
- Added both crates to `crates/ibis-office-shell/Cargo.toml`.
- Created `crates/ibis-office-shell/src/native_writer.rs` and wired `inspect_word_document_native(path)` in `crates/ibis-office-shell/src/read_file.rs` for `.docx`/`.docm`/`.dotx`/`.dotm` files (read-only semantic + lazy typography inspection; legacy Word rendering & pagination untouched).

---

## 5. Remaining `ibis-*` Consumers & Compatibility Limitations

- Full Word visual rendering, pagination, tables, floating drawings, and interactive editing still run on legacy `ibis-office-docx` / `ibis-office-render` / `ibis-doc-model` until the upcoming `GearLayout` milestone.
- Complex table structural edits (merge/split/insert-row) and styles.xml / numbering.xml write-back are not yet in `gear-writer-formats` targeted writer (currently read & preserved byte-for-byte).
- Full Microsoft Word reference visual/metric diff harness requires running on a test host with Microsoft Word installed (optional test-only harness, never a runtime dependency).

---

## 6. Pending Verification (`NOT VERIFIED`)

Because build/compile/test commands were explicitly prohibited in this session, the following remain pending:
1. `cargo +1.95.0 test -p gear-writer-formats -p gear-typography`
2. `cargo +1.95.0 check -p ibis-office-app`
3. Manual runtime test of upward scroll on large `.ods` Sheet 3 (mouse wheel up/down, scrollbar thumb drag up/down, Home/End, Page Up/Down, Ctrl+Home/Ctrl+End).
4. Microsoft Word interoperability verification of round-tripped DOCX/DOCM outputs.
