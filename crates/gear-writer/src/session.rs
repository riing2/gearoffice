// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! `NativeWordSession` — Authoritative Single-Source-of-Truth Native Word Runtime (`gear-writer` 1.0).
//!
//! Connects:
//! `GearWriter Model` (authoritative semantics)
//! + `GearWriter Formats 1.1` (run-aware lossless DOCX/DOCM save)
//! + `GearTypography 1.1` (grapheme-safe editing & shaping)
//! + `GearLayout 1.1` (resumable pagination & incremental relayout)
//! + `GearRender 1.0` (single-source neutral display lists & virtualized viewport)
//!
//! Guarantees:
//! - Single source of truth: NEVER maintains two editable document models.
//! - Every UI or GearAI mutation passes through `execute(WriterCommand)` with capability gating,
//!   validated UTF-8/grapheme offsets, transactional Undo/Redo, and incremental relayout.
//! - Transactional Save rebinds `source_identity` & `saved_revision` on success while keeping
//!   undo history and any newer concurrent edits intact!

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gear_layout::{
    LayoutCapabilityGate, LayoutSnapshot, PageLayoutCache, PaginationOptions, TextPosition,
    caret_geometry, hit_test_page, relayout_after_paragraph_edit, selection_rects_for_paragraph,
};
use gear_model_primitives::{DocumentId, Emu, RevisionId, StableNodeId};
use gear_ooxml::SourceIdentity;
use gear_render::{
    DisplayListCache, DisplayListCacheKey, PageDisplayList, PageInteractionOverlay,
    build_interaction_overlay, build_page_display_list,
};
use gear_typography::{FontDatabase, TypographyCache, backspace_range, delete_range};
use gear_writer_formats::{
    WordChangeset, WordFormatKind, WordMutation, WordSaveReport, read_word_file,
    save_word_changeset_lossless,
};
use gear_writer_model::{Block, InlineContent, Paragraph, Run, WriterDocument};

use crate::commands::{WriterCommand, WriterError};
use crate::ime::ImeCompositionState;
use crate::selection::{DocumentPosition, Selection, navigate_within_run};
use crate::undo::{UndoAction, UndoHistory, UndoTransaction};

/// Authoritative native Word editing session (§15, §22, §23, §28).
pub struct NativeWordSession {
    pub document_id: DocumentId,
    pub path: PathBuf,
    pub format_kind: WordFormatKind,
    pub source_identity: SourceIdentity,
    pub document: WriterDocument,
    pub saved_revision: RevisionId,
    pub capability_gate: LayoutCapabilityGate,
    pub layout: LayoutSnapshot,
    pub selection: Selection,
    pub ime: ImeCompositionState,
    pub undo: UndoHistory,
    /// Accumulated explicit run-level & paragraph-level mutations since last save.
    pending_run_text: HashMap<(usize, usize), String>,
    pending_run_fmt: HashMap<(usize, usize), WordMutation>,
    pending_para_align: HashMap<usize, WordMutation>,
    pub allow_invalidate_signatures: bool,
    typo_cache: TypographyCache,
    page_cache: PageLayoutCache,
    display_cache: DisplayListCache,
    pagination_opts: PaginationOptions,
    font_env_version: u64,
}

impl NativeWordSession {
    /// Opens a DOCX/DOCM/DOTX/DOTM file directly into a native session (progressive page 1
    /// if `progressive_first_page` is true, or full pagination otherwise).
    pub fn open(
        path: &Path,
        font_db: &FontDatabase,
        progressive_first_page: bool,
    ) -> Result<Self, WriterError> {
        let pkg = read_word_file(path)?;
        let pagination_opts = PaginationOptions {
            max_pages: if progressive_first_page { Some(1) } else { None },
            mirror_margins: pkg.settings.mirror_margins,
            default_tab_stop_emu: pkg
                .settings
                .default_tab_stop
                .and_then(|t| t.to_emu())
                .unwrap_or(gear_model_primitives::Emu(457_200)),
        };
        let capability_gate = LayoutCapabilityGate::evaluate(&pkg.document);
        let layout = LayoutSnapshot::build(&pkg.document, font_db, pagination_opts);
        let doc_id = pkg.document.id;
        let rev = pkg.document.revision;

        Ok(Self {
            document_id: doc_id,
            path: path.to_path_buf(),
            format_kind: pkg.index.format_kind,
            source_identity: pkg.index.source_identity,
            document: pkg.document,
            saved_revision: rev,
            capability_gate,
            layout,
            selection: Selection::default(),
            ime: ImeCompositionState::default(),
            undo: UndoHistory::default(),
            pending_run_text: HashMap::new(),
            pending_run_fmt: HashMap::new(),
            pending_para_align: HashMap::new(),
            allow_invalidate_signatures: false,
            typo_cache: TypographyCache::default(),
            page_cache: PageLayoutCache::default(),
            display_cache: DisplayListCache::default(),
            pagination_opts,
            font_env_version: 1,
        })
    }

    pub fn is_dirty(&self) -> bool {
        self.document.revision != self.saved_revision
            || !self.pending_run_text.is_empty()
            || !self.pending_run_fmt.is_empty()
            || !self.pending_para_align.is_empty()
    }

    pub fn can_edit_natively(&self) -> bool {
        self.capability_gate.native_edit_supported && self.capability_gate.native_save_supported
    }

    /// Resumes progressive pagination for additional pages without restarting from page 0 (§6).
    pub fn resume_pagination(&mut self, font_db: &FontDatabase, max_pages: Option<u32>) -> usize {
        let opts = PaginationOptions {
            max_pages,
            ..self.pagination_opts
        };
        self.layout.resume_pagination(&self.document, font_db, opts)
    }

    /// Returns cached or freshly built `PageDisplayList` for `page_index` (§9, §13).
    pub fn page_display_list(&mut self, page_index: usize) -> Option<Arc<PageDisplayList>> {
        let page = self.layout.pages.get(page_index)?;
        let key = DisplayListCacheKey {
            document_id: self.document_id,
            document_revision: self.document.revision,
            page_index,
            page_revision: page.page_revision,
            font_env_version: self.font_env_version,
        };
        if let Some(hit) = self.display_cache.get(&key) {
            return Some(hit);
        }
        let built = Arc::new(build_page_display_list(&self.layout, page_index)?);
        self.display_cache.insert(key, Arc::clone(&built));
        Some(built)
    }

    /// Computes transient caret & selection highlight overlay for `page_index` WITHOUT rebuilding
    /// `PageDisplayList`!
    pub fn interaction_overlay(&self, page_index: usize) -> Option<PageInteractionOverlay> {
        let focus = self.selection.focus;
        let para = self.get_paragraph(focus.body_paragraph_index)?;
        let caret = caret_geometry(
            &self.layout,
            TextPosition {
                page_index,
                paragraph_id: para.id,
                byte_offset: focus.byte_offset,
            },
        );
        let sel_rects = if !self.selection.is_collapsed() {
            let (s, e) = self.selection.ordered();
            if s.body_paragraph_index == e.body_paragraph_index {
                selection_rects_for_paragraph(&self.layout, para.id, s.byte_offset, e.byte_offset)
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };
        Some(build_interaction_overlay(page_index, caret, &sel_rects))
    }

    /// Mouse click / drag hit-testing into `LayoutSnapshot` -> updates `self.selection` (§3).
    pub fn hit_test_and_select_point(
        &mut self,
        page_index: usize,
        x_emu: Emu,
        y_emu: Emu,
        extend_selection: bool,
    ) -> bool {
        let Some(hit) = hit_test_page(&self.layout, page_index, x_emu, y_emu) else {
            return false;
        };
        // Resolve `StableNodeId` -> `body_paragraph_index`.
        let mut body_para_idx = None;
        let mut idx = 0usize;
        for b in &self.document.body {
            if let Block::Paragraph(p) = b {
                if p.id == hit.paragraph_id {
                    body_para_idx = Some(idx);
                    break;
                }
                idx += 1;
            }
        }
        let Some(pidx) = body_para_idx else {
            return false;
        };
        let next_pos = DocumentPosition {
            body_paragraph_index: pidx,
            run_index: 0,
            byte_offset: hit.byte_offset,
        };
        self.selection.focus = next_pos;
        if !extend_selection {
            self.selection.anchor = next_pos;
        }
        true
    }

    /// Plain text of a single body paragraph (for GearAI Writer selection context).
    pub fn paragraph_plain_text(&self, body_para_idx: usize) -> Option<String> {
        self.get_paragraph(body_para_idx).map(|p| p.plain_text())
    }

    /// Copies the currently selected plain Unicode text within a single run (§21).
    pub fn copy_selected_text(&self) -> Option<String> {
        let (start, end) = self.selection.ordered();
        if start == end || start.body_paragraph_index != end.body_paragraph_index {
            return None;
        }
        let run = self.get_run(start.body_paragraph_index, start.run_index)?;
        let text = run_first_text(run)?;
        if start.run_index == end.run_index
            && end.byte_offset <= text.len()
            && text.is_char_boundary(start.byte_offset)
            && text.is_char_boundary(end.byte_offset)
        {
            Some(text[start.byte_offset..end.byte_offset].to_string())
        } else {
            None
        }
    }

    /// Executes a validated native `WriterCommand` (shared by UI and GearAI Writer, §16, §28).
    pub fn execute(
        &mut self,
        cmd: WriterCommand,
        font_db: &FontDatabase,
    ) -> Result<(), WriterError> {
        match cmd {
            WriterCommand::SetSelection(sel) => {
                self.selection = sel;
                Ok(())
            }
            WriterCommand::Navigate {
                kind,
                extend_selection,
            } => {
                let focus = self.selection.focus;
                if let Some(run) = self.get_run(focus.body_paragraph_index, focus.run_index) {
                    if let Some(txt) = run_first_text(run) {
                        let next_byte = navigate_within_run(txt, focus.byte_offset, kind);
                        let next_pos = DocumentPosition {
                            byte_offset: next_byte,
                            ..focus
                        };
                        self.selection.focus = next_pos;
                        if !extend_selection {
                            self.selection.anchor = next_pos;
                        }
                    }
                }
                Ok(())
            }
            WriterCommand::ImeUpdateComposition {
                anchor,
                preedit,
                cursor_range,
            } => {
                // Composition state stays strictly outside committed document & undo stack (§18)!
                self.ime.update(anchor, preedit, cursor_range);
                Ok(())
            }
            WriterCommand::ImeCancelComposition => {
                self.ime.cancel();
                Ok(())
            }
            WriterCommand::ImeCommitComposition => {
                if let Some((anchor, committed)) = self.ime.take_commit() {
                    if !committed.is_empty() {
                        self.selection = Selection::collapsed(anchor);
                        return self.execute(
                            WriterCommand::InsertText {
                                text: committed,
                                coalesce: false,
                            },
                            font_db,
                        );
                    }
                }
                Ok(())
            }
            WriterCommand::SplitParagraph | WriterCommand::MergeParagraph => {
                Err(WriterError::UnsupportedStructuralEdit(
                    "SplitParagraph/MergeParagraph require structural DOCX serializer support"
                        .to_string(),
                ))
            }
            WriterCommand::PastePlainText(text) => self.execute(
                WriterCommand::InsertText {
                    text,
                    coalesce: false,
                },
                font_db,
            ),
            WriterCommand::InsertText { text, coalesce } => {
                self.require_editable()?;
                let pos = self.selection.focus;
                self.apply_run_text_edit(
                    pos.body_paragraph_index,
                    pos.run_index,
                    pos.byte_offset,
                    pos.byte_offset,
                    &text,
                    "Insert Text",
                    coalesce,
                    font_db,
                )
            }
            WriterCommand::Backspace => {
                self.require_editable()?;
                let pos = self.selection.focus;
                let range = {
                    let run = self
                        .get_run(pos.body_paragraph_index, pos.run_index)
                        .ok_or_else(|| WriterError::InvalidTarget("run not found".to_string()))?;
                    let txt = run_first_text(run)
                        .ok_or_else(|| WriterError::InvalidTarget("run has no text".to_string()))?;
                    backspace_range(txt, pos.byte_offset)
                };
                if range.is_empty() {
                    return Ok(());
                }
                self.apply_run_text_edit(
                    pos.body_paragraph_index,
                    pos.run_index,
                    range.start,
                    range.end,
                    "",
                    "Backspace",
                    false,
                    font_db,
                )
            }
            WriterCommand::DeleteForward => {
                self.require_editable()?;
                let pos = self.selection.focus;
                let range = {
                    let run = self
                        .get_run(pos.body_paragraph_index, pos.run_index)
                        .ok_or_else(|| WriterError::InvalidTarget("run not found".to_string()))?;
                    let txt = run_first_text(run)
                        .ok_or_else(|| WriterError::InvalidTarget("run has no text".to_string()))?;
                    delete_range(txt, pos.byte_offset)
                };
                if range.is_empty() {
                    return Ok(());
                }
                self.apply_run_text_edit(
                    pos.body_paragraph_index,
                    pos.run_index,
                    range.start,
                    range.end,
                    "",
                    "Delete",
                    false,
                    font_db,
                )
            }
            WriterCommand::ReplaceRunRange {
                body_paragraph_index,
                run_index,
                start_byte,
                end_byte,
                replacement,
            } => {
                self.require_editable()?;
                self.apply_run_text_edit(
                    body_paragraph_index,
                    run_index,
                    start_byte,
                    end_byte,
                    &replacement,
                    "Replace Text",
                    false,
                    font_db,
                )
            }
            WriterCommand::SetRunFormatting {
                body_paragraph_index,
                run_index,
                bold,
                italic,
                font_size,
                font_ascii,
                color,
            } => {
                self.require_editable()?;
                let rev_before = self.document.revision;
                let sel_before = self.selection;
                let (para_id, before_props, after_props) = {
                    let para = self
                        .get_paragraph_mut(body_paragraph_index)
                        .ok_or_else(|| {
                            WriterError::InvalidTarget(format!(
                                "paragraph {body_paragraph_index} not found"
                            ))
                        })?;
                    let pid = para.id;
                    let run = para.runs.get_mut(run_index).ok_or_else(|| {
                        WriterError::InvalidTarget(format!("run {run_index} not found"))
                    })?;
                    let before = run.props.clone();
                    if let Some(b) = bold {
                        run.props.bold = Some(b);
                    }
                    if let Some(i) = italic {
                        run.props.italic = Some(i);
                    }
                    if let Some(sz) = font_size {
                        run.props.font_size = Some(sz);
                    }
                    if let Some(ref f) = font_ascii {
                        run.props.font_ascii = Some(f.clone());
                    }
                    if let Some(ref c) = color {
                        run.props.color = Some(c.clone());
                    }
                    (pid, before, run.props.clone())
                };
                self.document.revision = self.document.revision.bump();
                self.pending_run_fmt.insert(
                    (body_paragraph_index, run_index),
                    WordMutation::SetRunFormatting {
                        body_paragraph_index,
                        run_index,
                        bold,
                        italic,
                        underline: None,
                        font_size,
                        font_ascii,
                        color,
                    },
                );
                self.undo.push(UndoTransaction {
                    label: "Format Run".to_string(),
                    revision_before: rev_before,
                    revision_after: self.document.revision,
                    selection_before: sel_before,
                    selection_after: self.selection,
                    actions: vec![UndoAction::RunFormattingChanged {
                        body_paragraph_index,
                        run_index,
                        before_props,
                        after_props,
                    }],
                    coalesce_typing: false,
                });
                self.relayout_paragraph(para_id, font_db);
                Ok(())
            }
            WriterCommand::SetParagraphAlignment {
                body_paragraph_index,
                align,
            } => {
                self.require_editable()?;
                let rev_before = self.document.revision;
                let sel_before = self.selection;
                let (para_id, before_align) = {
                    let para = self
                        .get_paragraph_mut(body_paragraph_index)
                        .ok_or_else(|| {
                            WriterError::InvalidTarget(format!(
                                "paragraph {body_paragraph_index} not found"
                            ))
                        })?;
                    let prev = para.props.align;
                    para.props.align = Some(align);
                    (para.id, prev)
                };
                self.document.revision = self.document.revision.bump();
                self.pending_para_align.insert(
                    body_paragraph_index,
                    WordMutation::SetParagraphAlignment {
                        body_paragraph_index,
                        align,
                    },
                );
                self.undo.push(UndoTransaction {
                    label: "Paragraph Alignment".to_string(),
                    revision_before: rev_before,
                    revision_after: self.document.revision,
                    selection_before: sel_before,
                    selection_after: self.selection,
                    actions: vec![UndoAction::ParagraphAlignmentChanged {
                        body_paragraph_index,
                        before_align,
                        after_align: Some(align),
                    }],
                    coalesce_typing: false,
                });
                self.relayout_paragraph(para_id, font_db);
                Ok(())
            }
            WriterCommand::Undo => {
                let Some(tx) = self.undo.pop_undo() else {
                    return Ok(());
                };
                let mut touched_paras = Vec::new();
                for act in tx.actions.iter().rev() {
                    if let Some(pid) = self.apply_undo_action(act, true) {
                        touched_paras.push(pid);
                    }
                }
                self.document.revision = tx.revision_before;
                self.selection = tx.selection_before;
                self.undo.push_redo(tx);
                for pid in touched_paras {
                    self.relayout_paragraph(pid, font_db);
                }
                Ok(())
            }
            WriterCommand::Redo => {
                let Some(tx) = self.undo.pop_redo() else {
                    return Ok(());
                };
                let mut touched_paras = Vec::new();
                for act in &tx.actions {
                    if let Some(pid) = self.apply_undo_action(act, false) {
                        touched_paras.push(pid);
                    }
                }
                self.document.revision = tx.revision_after;
                self.selection = tx.selection_after;
                self.undo.push_undo_direct(tx);
                for pid in touched_paras {
                    self.relayout_paragraph(pid, font_db);
                }
                Ok(())
            }
        }
    }

    /// Builds an immutable `WordChangeset` from pending edits and executes transactional lossless
    /// save, rebinding `source_identity` & `saved_revision` ONLY on full success (§22, §23)!
    pub fn save_lossless(&mut self, dst_path: Option<&Path>) -> Result<WordSaveReport, WriterError> {
        let target = dst_path.unwrap_or(&self.path).to_path_buf();
        let save_rev = self.document.revision;
        let mut cs = WordChangeset {
            mutations: Vec::new(),
            allow_invalidate_signatures: self.allow_invalidate_signatures,
        };

        let saved_text_keys: Vec<((usize, usize), String)> = self
            .pending_run_text
            .iter()
            .map(|(&k, v)| (k, v.clone()))
            .collect();
        for &((pidx, ridx), ref txt) in &saved_text_keys {
            cs.push(WordMutation::ReplaceRunText {
                body_paragraph_index: pidx,
                run_index: ridx,
                new_text: txt.clone(),
            });
        }
        let saved_fmt_keys: Vec<(usize, usize)> = self.pending_run_fmt.keys().copied().collect();
        for key in &saved_fmt_keys {
            if let Some(m) = self.pending_run_fmt.get(key) {
                cs.push(m.clone());
            }
        }
        let saved_align_keys: Vec<usize> = self.pending_para_align.keys().copied().collect();
        for key in &saved_align_keys {
            if let Some(m) = self.pending_para_align.get(key) {
                cs.push(m.clone());
            }
        }

        let report =
            save_word_changeset_lossless(&self.path, &target, &cs, Some(&self.source_identity))?;

        // Rebind source identity + path + saved revision ONLY after atomic save succeeded!
        // Preserves undo history and any newer concurrent edits!
        self.path = target.clone();
        self.source_identity = SourceIdentity::capture(&target)
            .map_err(|e| WriterError::Format(e.into()))?;
        for (k, saved_val) in saved_text_keys {
            if self.pending_run_text.get(&k) == Some(&saved_val) {
                self.pending_run_text.remove(&k);
            }
        }
        for k in saved_fmt_keys {
            self.pending_run_fmt.remove(&k);
        }
        for k in saved_align_keys {
            self.pending_para_align.remove(&k);
        }
        if self.pending_run_text.is_empty()
            && self.pending_run_fmt.is_empty()
            && self.pending_para_align.is_empty()
        {
            self.saved_revision = save_rev;
        }
        Ok(report)
    }

    fn require_editable(&self) -> Result<(), WriterError> {
        if !self.can_edit_natively() {
            return Err(WriterError::ReadOnlyCapabilityBlocked(
                self.capability_gate.unsupported_reasons.clone(),
            ));
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_run_text_edit(
        &mut self,
        body_paragraph_index: usize,
        run_index: usize,
        start_byte: usize,
        end_byte: usize,
        replacement: &str,
        label: &str,
        coalesce: bool,
        font_db: &FontDatabase,
    ) -> Result<(), WriterError> {
        let rev_before = self.document.revision;
        let sel_before = self.selection;

        let (para_id, before_text, after_text) = {
            let para = self
                .get_paragraph_mut(body_paragraph_index)
                .ok_or_else(|| {
                    WriterError::InvalidTarget(format!(
                        "body paragraph {body_paragraph_index} not found"
                    ))
                })?;
            let pid = para.id;
            let run = para.runs.get_mut(run_index).ok_or_else(|| {
                WriterError::InvalidTarget(format!("run {run_index} not found"))
            })?;
            let txt = run_first_text_mut(run)
                .ok_or_else(|| WriterError::InvalidTarget("run has no text node".to_string()))?;
            if start_byte > end_byte
                || end_byte > txt.len()
                || !txt.is_char_boundary(start_byte)
                || !txt.is_char_boundary(end_byte)
            {
                return Err(WriterError::InvalidTarget(format!(
                    "invalid byte range {start_byte}..{end_byte} for run text len {}",
                    txt.len()
                )));
            }
            let before = txt.clone();
            txt.replace_range(start_byte..end_byte, replacement);
            (pid, before, txt.clone())
        };

        let new_caret = DocumentPosition {
            body_paragraph_index,
            run_index,
            byte_offset: start_byte + replacement.len(),
        };
        self.selection = Selection::collapsed(new_caret);
        self.document.revision = self.document.revision.bump();
        self.pending_run_text
            .insert((body_paragraph_index, run_index), after_text.clone());

        self.undo.push(UndoTransaction {
            label: label.to_string(),
            revision_before: rev_before,
            revision_after: self.document.revision,
            selection_before: sel_before,
            selection_after: self.selection,
            actions: vec![UndoAction::RunTextChanged {
                body_paragraph_index,
                run_index,
                before_text,
                after_text,
            }],
            coalesce_typing: coalesce,
        });

        self.relayout_paragraph(para_id, font_db);
        Ok(())
    }

    fn apply_undo_action(&mut self, action: &UndoAction, is_undo: bool) -> Option<StableNodeId> {
        match action {
            UndoAction::RunTextChanged {
                body_paragraph_index,
                run_index,
                before_text,
                after_text,
            } => {
                let target_txt = if is_undo { before_text } else { after_text };
                let para = self.get_paragraph_mut(*body_paragraph_index)?;
                let pid = para.id;
                let run = para.runs.get_mut(*run_index)?;
                if let Some(t) = run_first_text_mut(run) {
                    *t = target_txt.clone();
                }
                self.pending_run_text
                    .insert((*body_paragraph_index, *run_index), target_txt.clone());
                Some(pid)
            }
            UndoAction::RunFormattingChanged {
                body_paragraph_index,
                run_index,
                before_props,
                after_props,
            } => {
                let props = if is_undo { before_props } else { after_props };
                let para = self.get_paragraph_mut(*body_paragraph_index)?;
                let pid = para.id;
                let run = para.runs.get_mut(*run_index)?;
                run.props = props.clone();
                self.pending_run_fmt.insert(
                    (*body_paragraph_index, *run_index),
                    WordMutation::SetRunFormatting {
                        body_paragraph_index: *body_paragraph_index,
                        run_index: *run_index,
                        bold: props.bold,
                        italic: props.italic,
                        underline: props.underline.clone(),
                        font_size: props.font_size,
                        font_ascii: props.font_ascii.clone(),
                        color: props.color.clone(),
                    },
                );
                Some(pid)
            }
            UndoAction::ParagraphAlignmentChanged {
                body_paragraph_index,
                before_align,
                after_align,
            } => {
                let align = if is_undo { *before_align } else { *after_align };
                let para = self.get_paragraph_mut(*body_paragraph_index)?;
                let pid = para.id;
                para.props.align = align;
                if let Some(a) = align {
                    self.pending_para_align.insert(
                        *body_paragraph_index,
                        WordMutation::SetParagraphAlignment {
                            body_paragraph_index: *body_paragraph_index,
                            align: a,
                        },
                    );
                }
                Some(pid)
            }
        }
    }

    fn relayout_paragraph(&mut self, para_id: StableNodeId, font_db: &FontDatabase) {
        let _ = relayout_after_paragraph_edit(
            &mut self.layout,
            &self.document,
            para_id,
            font_db,
            &mut self.typo_cache,
            &mut self.page_cache,
            self.pagination_opts,
        );
        self.display_cache.invalidate_document(self.document_id);
    }

    fn get_paragraph(&self, body_para_idx: usize) -> Option<&Paragraph> {
        let mut idx = 0usize;
        for b in &self.document.body {
            if let Block::Paragraph(p) = b {
                if idx == body_para_idx {
                    return Some(p);
                }
                idx += 1;
            }
        }
        None
    }

    fn get_paragraph_mut(&mut self, body_para_idx: usize) -> Option<&mut Paragraph> {
        let mut idx = 0usize;
        for b in &mut self.document.body {
            if let Block::Paragraph(p) = b {
                if idx == body_para_idx {
                    return Some(p);
                }
                idx += 1;
            }
        }
        None
    }

    fn get_run(&self, body_para_idx: usize, run_index: usize) -> Option<&Run> {
        self.get_paragraph(body_para_idx)?.runs.get(run_index)
    }
}

fn run_first_text(run: &Run) -> Option<&str> {
    run.content.iter().find_map(|c| match c {
        InlineContent::Text { text, .. } => Some(text.as_str()),
        _ => None,
    })
}

fn run_first_text_mut(run: &mut Run) -> Option<&mut String> {
    run.content.iter_mut().find_map(|c| match c {
        InlineContent::Text { text, .. } => Some(text),
        _ => None,
    })
}
