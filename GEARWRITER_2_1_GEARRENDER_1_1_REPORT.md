# GEARWRITER 2.1 + GEARRENDER 1.1 REPORT

**Date:** 2026-12-13  
**Mode:** `SOURCE_ONLY` (DO NOT BUILD, DO NOT COMPILE, DO NOT TEST)  
**Verification Status:** `NOT VERIFIED`

---

## 1. Source-Aware Structural WordprocessingML Serialization (`crates/gear-writer-formats/`)

Added `crates/gear-writer-formats/src/structural.rs` and wired `WordMutation::Structural(StructuralWordMutation)` directly into the transactional multi-part save pipeline (`save_word_changeset_transactional` in `crates/gear-writer-formats/src/writer.rs`):

- **Paragraph structural edits:** `SplitParagraph`, `MergeParagraph`, `InsertParagraph`, `DeleteParagraph` (preserving document XML prefix `w:` or default namespace, `xml:space="preserve"`, and sibling runs/nodes).
- **Table structural edits:** `InsertTableRow`, `DeleteTableRow`, `InsertTableColumn`, `DeleteTableColumn`, `MergeTableCells` (emits `<w:gridSpan>` + `<w:vMerge w:val="restart"/>` / `<w:vMerge/>`), `SplitTableCell`, with `nested_table_path` addressing for nested tables.
- **Section & Page Setup:** `UpdateSectionProps` (patches `<w:sectPr>` / `<w:pgSz>` / `<w:pgMar>` / `<w:cols>` — including A4 `11906 x 16838` twips for Vietnamese administrative documents).
- **Multi-part XML mutations:** `MutateStylesXml` (`word/styles.xml`), `MutateNumberingXml` (`word/numbering.xml`), and `MutateHeaderFooterXml` (`word/header*.xml` / `word/footer*.xml`).
- **Transactional Integrity:** Every patched part (`document.xml`, `styles.xml`, `numbering.xml`, `header*.xml`, `footer*.xml`) is validated with `validate_xml_well_formed` before writing the staging ZIP, while preserving untouched parts, `word/vbaProject.bin` (DOCM), relationships, and unknown parts.

---

## 2. GearRender 1.1 & GPUI GPU Adapter (`crates/gear-render/` & `crates/ibis-office-shell/src/native_writer_render.rs`)

- **Zero empty match branches:** Replaced the previous empty `RenderCommand::DrawImage { .. } | RenderCommand::Transform { .. } => {}` branch in `native_writer_render.rs` with full implementations:
  - **`DrawImage` GPU texture adapter:** Added bounded `GPUI_IMAGE_TEXTURES` cache (`MAX_GPUI_IMAGE_TEXTURE_CACHE = 64`, `register_native_word_image_texture`), DrawingML `ImageCropMilli` clipping via `window.with_content_mask` + `window.paint_image`, `ImageWrapMode` (`Inline`, `Square`, `Tight`, `Through`, `TopAndBottom`, `BehindText`, `InFrontOfText`), `DrawingAnchorKind`, `z_order`, and `rotation_milli_deg`, plus explicit missing-media placeholder frame.
  - **`Transform` rendering:** Applies `translate_x_emu`, `translate_y_emu`, and `scale_milli` to `origin` and `zoom` for all subsequent commands in the slice.
  - **Text decorations:** Extended `TextDecorationKind` with `Underline`, `DoubleUnderline`, `WavyUnderline`, and `Strikethrough`.
  - **Single typography truth:** Continues painting exact pre-shaped `(FontFaceId, glyph_id, x_emu, y_emu)` via `window.paint_glyph` + `GPUI_FONT_IDS` glyph atlas binding without re-shaping.

---

## 3. Actual Vector PDF Export & Word-Compatible Mail Merge (`crates/gear-writer/`)

- **`crates/gear-writer/src/pdf_export.rs`:** Implemented actual ISO 32000-1 vector PDF 1.4 output (`export_session_to_vector_pdf_bytes` & atomic `export_session_to_vector_pdf_file`) directly from `PageDisplayList` commands (`re f`, `m l S`, `q..W n..Q`, `cm`, `BT..ET`, valid `xref` + `trailer` + `startxref` + `%%EOF`) — no longer stopping at an export plan!
- **`crates/gear-writer/src/tools.rs`:** Upgraded `apply_mail_merge_record` to support Word-compatible `«field_name»` and `MERGEFIELD field_name` fields in addition to `{{field_name}}`, routed through undoable `WriterCommand::ReplaceRunRange`.

---

## 4. Compatibility & Rollout Guardrails

- Native Word backend remains **opt-in** (`GEAROFFICE_NATIVE_WORD=preview|edit`, default `Legacy`) until full build, unit test, and Microsoft Word reference verification are executed.
- All changes were authored in `SOURCE_ONLY` mode — compile, unit tests, and visual verification remain **`NOT VERIFIED`**.
