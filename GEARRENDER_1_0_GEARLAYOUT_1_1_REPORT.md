# GEARRENDER 1.0 + GEARLAYOUT 1.1 REPORT

- **Date:** 2026-12-13
- **Repository:** https://github.com/riing2/gearoffice
- **Policy:** `GEAROFFICE_ENGINE_POLICY.md` (`SOURCE_ONLY`)
- **Verification Status:** `NOT VERIFIED` (NO build, NO compile, NO `cargo check`, NO `cargo test`, NO runtime GPU verification executed)

---

## 1. Layout Fixes Completed (`crates/gear-layout/`)

- **Completeness-aware, byte-budgeted cache** (`crates/ibis-office-shell/src/native_writer.rs`): `LayoutCompleteness::{FirstPagePreview, PartialPages(u32), Complete}` + `font_env_version` + `16 MiB` memory ceiling; partial preview NEVER satisfies a `Complete` request.
- **Recursive capability gate** (`crates/gear-layout/src/diagnostics.rs`): separates `native_read_supported`, `native_render_supported`, `native_edit_supported`, `native_save_supported` across body, nested tables, fields, drawings, footnotes, continuous section breaks, Track Changes, comments, and VBA.
- **Section, multi-column, continuous break, footnote & resumable pagination** (`crates/gear-layout/src/pagination.rs`):
  - OOXML initial section resolution (`section_props_for_block`).
  - Multi-column flow (`0..column_count`) + continuous section break column adoption on the same page.
  - Keep-with-next lookahead, keep-lines-together, widow/orphan control, inline page breaks, and page-aware footnote area reservation (`cur_page.footnotes.try_reserve`).
  - Resumable progressive pagination via `PaginationCursor` & `PageState::{Pending, Ready, Invalidated, Failed}`.
- **True incremental convergence relayout** (`crates/gear-layout/src/incremental.rs`): preserves clean prefix pages `0..first_dirty_page`, resumes from `start_cursor`, and stops on downstream convergence (`IncrementalConverged`).

---

## 2. Neutral Display List & Single Typography Truth (`crates/gear-render/`)

- **Zero `ibis-*` or GPUI dependencies** (`gear-render -> gear-layout + gear-typography + gear-model-primitives + gear-core`).
- `display_list.rs`: Platform-agnostic EMU commands (`DrawGlyphRun`, `DrawRectangle`, `DrawBorder`, `DrawPath`, `DrawImage`, `PushClip`, `PopClip`, `Transform`, `DrawTextDecoration`, `SelectionHighlight`, `Caret`) with `DocumentId`, `RevisionId`, `page_revision`, and `StableNodeId`.
- `page_builder.rs`: Builds `PageDisplayList` directly from `GearTypography` `ShapedGlyph` positions (ZERO re-shaping) + separates transient `PageInteractionOverlay` so caret moves never rebuild page display lists.
- `cache.rs`: Bounded `DisplayListCache` (`32 pages` / `32 MiB`) keyed by `(DocumentId, RevisionId, page_index, page_revision, font_env_version)`.
- `viewport.rs`: Virtualized `PageViewportScheduler` computing visible pages + `±1` overscan with monotonic stale-render cancellation.

---

## 3. Actual GPUI GPU Adapter & Virtualized Production Consumer

- **GPUI Adapter (`crates/ibis-office-shell/src/native_writer_render.rs`)**:
  - `paint_gear_page_display_list()` & `paint_command_slice()`:
    - Maps `gear_typography::FontFaceId -> gpui_kit::FontId` through a bounded 128-entry thread-local cache (`resolve_gpui_font_id`).
    - Paints pre-shaped glyph IDs directly via GPUI's `window.paint_glyph(point, font_id, GlyphId(g.glyph_id), px(font_px), color)` (reusing GPUI's GPU glyph atlas without re-shaping) and renders explicit `.notdef` boxes for `g.is_missing`.
    - Implements `PushClip`/`PopClip` via `window.with_content_mask(Some(ContentMask { bounds }), ...)`.
    - Implements `DrawPath` via `PathBuilder::stroke` + `window.paint_path(...)`.
    - Paints rectangles, borders, text decorations, selections, and carets via `window.paint_quad(fill(...))`.
  - `render_native_word_preview_element()`:
    - Real virtualized GPUI `canvas` element using `PageViewportScheduler` to paint ONLY `[render_start..render_end)`.
    - Resumes progressive pagination (`sess.resume_pagination(db, Some(4))`) on demand when scrolling near the end of partially loaded pages.
    - NEVER resets `workspace_scroll` offset.
- **Actual Production Call Path (Opt-In, Default Legacy)**:
  - `editor.rs::open_read()` (`StandardLegacy` branch for `.docx`/`.docm`/`.dotx`/`.dotm`) → `native_writer::open_native_word_session_opt_in(&path, true)` (returns `Ok(None)` in O(1) when `GEAROFFICE_NATIVE_WORD` is unset) → attaches `SlideEditor::native_word_session` → `workspace.rs::render_workspace()` invokes `native_writer_render::render_native_word_preview_element(...)`.

---

## 4. Memory Architecture & Unsupported Features

- **Bounded Memory:**
  - `FontDatabase`: lazy `OnceLock`, `64`-face bytes cache.
  - `TypographyCache`: `256` font metrics, `16,384` glyph metrics, `4,096` shaped runs.
  - `DisplayListCache`: `32` pages / `32 MiB` ceiling.
  - `WordPreviewCache`: `8` docs / `16 MiB` ceiling.
  - `GPUI_FONT_IDS`: `128`-entry thread-local cache.
  - Zero full-document bitmap rasterization.
- **Unsupported Features (guarded by `LayoutCapabilityGate`, falling back to legacy Word):**
  - `DrawImage` GPU texture upload/cache binding (command defined, GPUI image texture adapter pending).
  - Track Changes visual rendering, floating DrawingML wrap integration, margin comments, complex dynamic fields, and structural paragraph split/merge editing.

---

## 5. Pending Verification (`NOT VERIFIED`)

> **Disclaimer:** GPU acceleration, visual parity with Microsoft Word, and compilation have **NOT** been verified because `SOURCE_ONLY` mode prohibits running `cargo check`, `cargo build`, `cargo test`, or GUI execution.

1. `cargo +1.95.0 check -p gear-layout -p gear-render -p gear-writer -p ibis-office-app`
2. `cargo +1.95.0 test -p gear-layout -p gear-render -p gear-writer`
3. Opt-in GUI runtime verification with `GEAROFFICE_NATIVE_WORD=preview` on synthetic A4 Vietnamese Times New Roman DOCX and multi-page documents (verifying glyph rendering, scroll smoothness, zoom invariance, and progressive pagination).
