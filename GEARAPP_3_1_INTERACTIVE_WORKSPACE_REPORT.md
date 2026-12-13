# GEARAPP 3.1 – INTERACTIVE WORKSPACE REPORT

- **Date:** 2026-12-13
- **Crate:** `crates/gear-app/` (`GearOffice-native`; ZERO direct or transitive `ibis-*` dependencies)
- **Production Root:** `ibis-office-app` (`GearOffice.exe`) remains the default production binary until all 4 native workspaces reach full interactive GUI & MS Office parity (Checkpoint 12 gate).

## 1. Interactive Workspaces Implemented (`crates/gear-app/src/main.rs`)

| Domain | Authoritative Backend | Interactive Capabilities Implemented | Exact Caller | Status |
|---|---|---|---|---|
| **Writer (DOCX/DOCM/DOTX/DOTM)** | `gear_writer::NativeWordSession` | Renders paragraphs from `session.document.body`, click-to-edit inline text via `WriterCommand::ReplaceRunRange`, Undo/Redo, lossless Save/Save As, exact `SourceFormat` badge | `GearAppShellView::render` / `commit_inline_edit` | Compiled (`cargo check PASS`); Live GUI `NOT VERIFIED` |
| **Spreadsheet (XLSX/XLSM/ODS/OTS)** | `GearWorkbook` (OOXML) / `OdfWorkbook` (ODS) | Virtualized 14×6 viewport grid (`query_viewport`), clickable cells, Formula Bar, inline cell edit (preserving leading-zero strings & formulas), clickable Sheet Tabs, Page Up / Page Down scroll, Undo/Redo, transactional Save/Save As | `GearAppShellView::render` / `commit_inline_edit` | Compiled (`cargo check PASS`); Engine & 45,917-row ODS round-trip **PASS**; Live GUI `NOT VERIFIED` |
| **Presentation (PPTX/PPTM/PPSX/POTX)** | `gear_presentation::NativePresentationSession` + `SlideshowSession` | Clickable Slide Thumbnails sidebar, `render_slide_to_display_list()` canvas, clickable text shape inline edit (`EditRunText`), Fullscreen Slideshow (`F5` / `Shift+F5` / `Right` / `Left` / `Space` / `Esc`) with `apply_slideshow_animation_to_display_list` | `GearAppShellView::render` / `start_slideshow` / `handle_key_down` | Compiled (`cargo check PASS`); Engine & Slide Reorder round-trip **PASS**; Live GUI `NOT VERIFIED` |
| **PDF** | `gear_pdf_ui::NativePdfSession` | Virtualized page navigation (`Prev`/`Next`), extracted page text objects (`inspect_page_text_objects`), digital signature protection badge, Undo/Redo, transactional Save | `GearAppShellView::render` / `run_command` | Compiled (`cargo check PASS`); PDF regression **10/10 PASS**; Live GUI `NOT VERIFIED` |

## 2. Shell Controls & Known Limitations

- **Implemented:** Actionable Ribbon buttons (`Open…`, `Save (Ctrl+S)`, `Save As…`, `Undo`, `Redo`, `Slideshow (F5)`, `Close Tab`) gated by `SessionCapabilities`, Unsaved Changes confirmation bar (`Save & Close` / `Discard` / `Cancel`), revision-guarded `Save As` path prompt `(doc_id, revision)`, local-only `GearRecovery` checkpoint on every committed inline edit, and first-paint startup instrumentation.
- **Known Limitations:**
  - Native Windows OS File Open/Save dialogs (`IFileOpenDialog` / `IFileSaveDialog`) and drag-and-drop are not yet wired into `GearAppShellView` (currently uses inline path bar + CLI args + Recent Documents).
  - Structural PowerPoint commands (`AddSlide`, `DeleteSlide`, `DuplicateSlide`, `InsertShape`, `Group`/`Ungroup`) remain disabled until their XML serializers are implemented.
  - Full GPU glyph/image canvas rendering for Word & PDF inside `GearAppShellView` is still staged behind `ibis-office-app` (`GearOffice.exe`).
