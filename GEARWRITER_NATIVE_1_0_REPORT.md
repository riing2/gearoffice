# GEARWRITER NATIVE 1.0 REPORT

- **Date:** 2026-12-13
- **Repository:** https://github.com/riing2/gearoffice
- **Policy:** `GEAROFFICE_ENGINE_POLICY.md` (`SOURCE_ONLY`)
- **Verification Status:** `NOT VERIFIED` (NO build, NO compile, NO `cargo check`, NO `cargo test`, NO runtime verification)

---

## 1. Independent Native Runtime (`crates/gear-writer/`)

- **Zero `ibis-*` or GPUI dependencies** (`gear-writer -> gear-writer-model + gear-writer-formats + gear-typography + gear-layout + gear-render + gear-ooxml + gear-model-primitives + gear-core`).
- **Single Source of Truth (`NativeWordSession` in `session.rs`)**: owns `WriterDocument`, `SourceIdentity`, `WordFormatKind`, `PathBuf`, `RevisionId`, `saved_revision`, `LayoutCapabilityGate`, `LayoutSnapshot`, `Selection`, `ImeCompositionState`, `UndoHistory`, pending run/paragraph changesets, and `DisplayListCache`.

---

## 2. Implemented vs Unsupported Editor Commands (`commands.rs` & `session.rs`)

- **Implemented & Saveable (connected to `gear-writer-formats` 1.1 transactional writer):**
  - `InsertText` (with typing coalescing), `Backspace`, `DeleteForward` (grapheme-safe for Vietnamese NFC/NFD).
  - `ReplaceRunRange` (run-aware, validated UTF-8 boundaries, preserves sibling runs & mixed formatting).
  - `SetRunFormatting` (`bold`, `italic`, `font_size`, `font_ascii`, `color`).
  - `SetParagraphAlignment` (`Left`, `Center`, `Right`, `Justify`, `Distribute`).
  - `SetSelection`, `Navigate` (`Left`, `Right`, `Home`, `End`, `DocumentStart`, `DocumentEnd`), `hit_test_and_select_point()`, `interaction_overlay()`.
  - `ImeUpdateComposition`, `ImeCommitComposition`, `ImeCancelComposition` (Windows Telex/VNI preedit isolated from committed document & undo stack).
  - `PastePlainText`, `copy_selected_text()`.
  - `Undo`, `Redo` (full transaction rollback of model + changeset + layout + selection + dirty state).
- **Explicitly Blocked Until Serializer Supports Them (`WriterError::UnsupportedStructuralEdit`):**
  - `SplitParagraph`, `MergeParagraph` (and structural table row/cell merge edits).

---

## 3. Production End-to-End Vertical Slice (Opt-In `GEAROFFICE_NATIVE_WORD=edit`)

1. **Open:** `editor.rs::open_read()` (`StandardLegacy` branch for `.docx`/`.docm`/`.dotx`/`.dotm`) → `native_writer::open_native_word_session_opt_in(&path, true)` → attaches `SlideEditor::native_word_session` (default `Legacy` returns `Ok(None)` in O(1)).
2. **Display:** `workspace.rs::render_workspace()` → `native_writer_render::render_native_word_preview_element()` paints virtualized `PageDisplayList` + transient `PageInteractionOverlay` (caret + selection) via `window.paint_glyph`, `window.paint_quad`, `window.paint_path`, and `window.with_content_mask`.
3. **Edit:** `text_keys.rs::on_text_key()` → `native_writer::dispatch_native_word_keydown()` → `NativeWordSession::execute()` (and `dispatch_native_word_ribbon_format()` for Ribbon formatting).
4. **Save:** `save.rs::save_to()` → `NativeWordSession::save_lossless(Some(&path))` → `gear_writer_formats::save_word_changeset_lossless()` (staging ZIP/CRC + XML + Level-2 OPC + completeness + `SourceIdentity` recheck + atomic `ReplaceFileW`) → rebinds `source_identity` & `saved_revision`, marking clean ONLY when `!sess.is_dirty()`.

---

## 4. GearAI Writer Selection-Aware Bridge (`crates/gear-writer/src/ai_bridge.rs`)

- `capture_ai_context(&NativeWordSession)` exposes minimal selection & active paragraph text without sending the entire document.
- `execute_ai_word_action(&mut NativeWordSession, AiWordAction, &FontDatabase)` routes `ReplaceSelectionText`, `ReplaceRunText`, `FormatActiveRun`, and `AlignActiveParagraph` through `NativeWordSession::execute()` as undoable transactions and NEVER reports success if a mutation fails or is blocked by `LayoutCapabilityGate`.

---

## 5. Remaining Legacy Consumers & Pending Verification (`NOT VERIFIED`)

- **Default production Word path:** Remains `ibis-office-docx` / `ibis-office-render` / `ibis-doc-model` when `GEAROFFICE_NATIVE_WORD` is unset.
- **Pending verification:** Compile check (`cargo +1.95.0 check`), unit tests (`cargo +1.95.0 test -p gear-writer -p gear-writer-formats -p gear-layout -p gear-render`), and live GUI end-to-end test (`open -> render -> edit -> Ctrl+S -> reopen` in GearOffice and Microsoft Word).
