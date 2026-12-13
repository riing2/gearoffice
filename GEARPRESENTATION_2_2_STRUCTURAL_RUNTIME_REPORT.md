# GEARPRESENTATION 2.2 – REAL TYPOGRAPHY, STRICT BUDGET & OOXML SCOPE REPORT

**Date:** 2026-12-13  
**Repository:** `https://github.com/riing2/gearoffice`  
**Baseline:** `1b3a6ee0366152180f439845ae056615a183ec50`

---

## 1. Real HarfRust Typography in PowerPoint Layout (§3)

- **[canvas.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-presentation/src/canvas.rs)** (`emit_text_body()`):
  - Removed the `character_count × font_size × 0.52` approximation completely.
  - Wired real `gear_typography::ShapingEngine::shape_run()` with lazy `OnceLock<FontDatabase>` (zero Home startup overhead!) producing exact HarfRust OpenType glyph advances, kerning, ligatures, Vietnamese combining marks, `baseline_emu`, `single_line_height_emu`, and positioned `Vec<ShapedGlyph>` on every `SlideCanvasCommand::DrawTextRun`.
  - Verified by `gear_presentation_2_2_real_typography_advance_and_strict_history_budget`: `"WWWWWWWW"` measures `> 2×` wider than `"iiiiiiii"` using real system Arial font metrics!

## 2. Strict Pre-Mutation History Budget & `<extLst>` Scope Guard (§4, §12)

- **[session.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-presentation/src/session.rs)**:
  - Added `check_history_budget()` BEFORE `apply_mutation_to_model()` so any transaction exceeding `max_history_bytes` (8 MiB default) is rejected cleanly without mutating the document.
- **[writer.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-presentation-formats/src/writer.rs)**:
  - Added `ext_lst_depth` scope tracking inside `patch_slide_xml()` so elements inside `<p:extLst>` / `<a:extLst>` extension lists are NEVER accidentally mutated even when sharing XML local names.

## 3. Verified Results (`cargo +1.95.0`)

- `gear-presentation`: **PASS 3/3 (`0.25 s`)**
- `gear-presentation-formats`: **PASS 1/1 (`0.01 s`)**
- `cargo +1.95.0 check -p ibis-office-app --bin GearOffice`: **PASS (`0 errors`)**

## 4. Remaining Blockers & `NOT VERIFIED` Items

- Full structural slide-level XML writer (add/delete/duplicate/reorder slides with `[Content_Types].xml` and `.rels` updates) remains pending before enabling slide structural commands.
- Live GPUI PowerPoint workspace canvas cutover and fullscreen slideshow window integration remain pending (`ibis-office-pptx` remains active fallback).
- Microsoft PowerPoint visual comparison & live GUI acceptance: **`NOT VERIFIED`**.
