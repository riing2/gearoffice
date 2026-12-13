// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Single Authoritative `NativePresentationSession` (GearPresentation 2.1, §1, §2, §3, §15).
//!
//! - **Reversible Inverse Transactions (§1 & §2):** NEVER clones all 100 slides per edit!
//!   Each edit records a compact `(forward, inverse)` `PresentationMutation` pair under a strict
//!   byte budget (`max_history_bytes = 8 MiB`).
//! - **Exact Post-Save Undo/Redo Integrity (§1):**
//!   `Original A -> Edit B -> Save -> Undo A -> Save -> Reopen (actual A) -> Redo B -> Save -> Reopen (actual B)`.
//! - **Run-Aware Rich Text (§3):** Refuses text edits on non-text shapes; patches exact `(paragraph, run)`
//!   preserving sibling runs, `<a:rPr>` formatting, and hyperlinks.
//! - **Source Conflict Guard on Lazy Load (§15):** Verifies `SourceIdentity` before lazy-loading
//!   unopened slides so externally modified packages never mix revisions.

use std::path::{Path, PathBuf};

use gear_model_primitives::RectEmu;
use gear_ooxml::{PackageReader, SourceIdentity};
use gear_presentation_formats::{
    PresentationChangeset, PresentationFormatError, PresentationFormatKind, PresentationMutation,
    PresentationSaveReport, load_slide_content, open_presentation_metadata,
    save_presentation_changeset_lossless,
};
use gear_presentation_model::{
    PresentationCapabilityGate, PresentationDocument, SlideShapeKind,
};

/// Validated interactive PowerPoint editing commands (§3 & §10).
/// Every enabled command has an exact lossless serializer AND inverse transaction!
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PresentationCommand {
    /// Edit text of paragraph 0, run 0 (convenience wrapper over `EditRunText`).
    EditShapeText {
        slide_index: usize,
        xml_shape_id: u32,
        new_text: String,
    },
    /// Run-aware rich text edit preserving sibling runs, mixed formatting, and hyperlinks (§3).
    EditRunText {
        slide_index: usize,
        xml_shape_id: u32,
        paragraph_index: usize,
        run_index: usize,
        new_text: String,
    },
    /// Move or resize a shape in exact EMU coordinates.
    MoveOrResizeShape {
        slide_index: usize,
        xml_shape_id: u32,
        rect_emu: RectEmu,
    },
    /// Rotate a shape in 1/60,000ths of a degree (serialized via `<a:xfrm rot="...">`).
    RotateShape {
        slide_index: usize,
        xml_shape_id: u32,
        rotation_60000ths: i32,
    },
    /// Structurally reorders a slide from `from_index` to `to_index` (serialized via `<p:sldIdLst>`).
    ReorderSlides {
        from_index: usize,
        to_index: usize,
    },
    /// Select one or more shapes (additive when Shift is held).
    SelectShapes {
        shape_ids: Vec<u32>,
        additive: bool,
    },
    ClearSelection,
}

/// Compact reversible delta entry (ZERO full-presentation cloning, §2!).
#[derive(Clone, Debug)]
struct ReversibleTransaction {
    slide_index: usize,
    forward: PresentationMutation,
    inverse: PresentationMutation,
    estimated_bytes: usize,
}

impl ReversibleTransaction {
    fn estimate(forward: &PresentationMutation, inverse: &PresentationMutation) -> usize {
        fn mut_bytes(m: &PresentationMutation) -> usize {
            match m {
                PresentationMutation::ReplaceShapeText {
                    slide_part,
                    new_text,
                    ..
                }
                | PresentationMutation::ReplaceRunText {
                    slide_part,
                    new_text,
                    ..
                } => slide_part.len() + new_text.len() + 64,
                PresentationMutation::UpdateShapeTransform { slide_part, .. }
                | PresentationMutation::UpdateShapeRotation { slide_part, .. } => {
                    slide_part.len() + 64
                }
                PresentationMutation::ReorderSlides { new_slide_id_order } => {
                    new_slide_id_order.len() * 4 + 32
                }
            }
        }
        mut_bytes(forward) + mut_bytes(inverse) + 32
    }
}

pub struct NativePresentationSession {
    pub path: PathBuf,
    pub format_kind: PresentationFormatKind,
    pub source_identity: SourceIdentity,
    pub doc: PresentationDocument,
    pub capabilities: PresentationCapabilityGate,
    pub active_slide_index: usize,
    pub selected_shape_ids: Vec<u32>,
    /// Mutations pending since the last successful Save (applied on next `save_transactional`).
    pub pending_changeset: PresentationChangeset,
    pub revision: u64,
    undo_stack: Vec<ReversibleTransaction>,
    redo_stack: Vec<ReversibleTransaction>,
    history_bytes: usize,
    max_history_bytes: usize,
    saved_undo_depth: Option<usize>,
}

impl NativePresentationSession {
    /// Opens a presentation progressively: parses OPC metadata + slide order ONLY, then lazily
    /// loads ONLY slide 0 (never decoding all 100+ slides or high-res media on open, §15).
    pub fn open(path: &Path) -> Result<Self, PresentationFormatError> {
        let (index, mut doc) = open_presentation_metadata(path)?;
        if !doc.slides.is_empty() {
            let pkg = PackageReader::open(path)?;
            let _ = load_slide_content(&pkg, &mut doc.slides[0]);
        }
        let capabilities = PresentationCapabilityGate::evaluate(&doc);
        Ok(Self {
            path: path.to_path_buf(),
            format_kind: index.format_kind,
            source_identity: index.source_identity,
            doc,
            capabilities,
            active_slide_index: 0,
            selected_shape_ids: Vec::new(),
            pending_changeset: PresentationChangeset::new(),
            revision: 0,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            history_bytes: 0,
            max_history_bytes: 8 * 1024 * 1024,
            saved_undo_depth: Some(0),
        })
    }

    /// Lazily loads `slide_index` on demand after verifying `SourceIdentity` (§15).
    pub fn ensure_slide_loaded(&mut self, slide_index: usize) -> Result<(), PresentationFormatError> {
        if slide_index >= self.doc.slides.len() {
            return Err(PresentationFormatError::MutationOutOfRange(format!(
                "slide index {slide_index} out of range ({})",
                self.doc.slides.len()
            )));
        }
        if self.doc.slides[slide_index].loaded {
            return Ok(());
        }
        let pkg = PackageReader::open(&self.path)?;
        if pkg.identity() != self.source_identity {
            return Err(PresentationFormatError::SourceConflict(format!(
                "{} changed externally before lazy slide load",
                self.path.display()
            )));
        }
        load_slide_content(&pkg, &mut self.doc.slides[slide_index])?;
        Ok(())
    }

    pub fn select_slide(&mut self, slide_index: usize) -> Result<(), PresentationFormatError> {
        self.ensure_slide_loaded(slide_index)?;
        self.active_slide_index = slide_index;
        self.selected_shape_ids.clear();
        Ok(())
    }

    pub fn is_dirty(&self) -> bool {
        self.saved_undo_depth != Some(self.undo_stack.len())
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn history_memory_bytes(&self) -> usize {
        self.history_bytes
    }

    fn apply_mutation_to_model(
        &mut self,
        slide_index: usize,
        mutation: &PresentationMutation,
    ) -> Result<(), PresentationFormatError> {
        if let PresentationMutation::ReorderSlides { new_slide_id_order } = mutation {
            let mut by_id: std::collections::HashMap<u32, _> = self
                .doc
                .slides
                .drain(..)
                .map(|s| (s.xml_slide_id, s))
                .collect();
            let mut reordered = Vec::with_capacity(new_slide_id_order.len());
            for (new_idx, &sid) in new_slide_id_order.iter().enumerate() {
                let mut s = by_id.remove(&sid).ok_or_else(|| {
                    PresentationFormatError::MutationOutOfRange(format!(
                        "slide id {sid} not found during reorder"
                    ))
                })?;
                s.slide_index = new_idx;
                reordered.push(s);
            }
            self.doc.slides = reordered;
            return Ok(());
        }
        let slide = self.doc.slides.get_mut(slide_index).ok_or_else(|| {
            PresentationFormatError::MutationOutOfRange(format!("slide {slide_index} out of range"))
        })?;
        match mutation {
            PresentationMutation::ReplaceShapeText {
                xml_shape_id,
                new_text,
                ..
            } => {
                let shape = slide
                    .shapes
                    .iter_mut()
                    .find(|s| s.xml_shape_id == *xml_shape_id)
                    .ok_or_else(|| {
                        PresentationFormatError::MutationOutOfRange(format!(
                            "shape {xml_shape_id} not found"
                        ))
                    })?;
                let body = match &mut shape.kind {
                    SlideShapeKind::TextBox { text, .. }
                    | SlideShapeKind::Geometry {
                        text: Some(text), ..
                    } => text,
                    _ => {
                        return Err(PresentationFormatError::MutationOutOfRange(format!(
                            "shape {xml_shape_id} does not contain editable text"
                        )));
                    }
                };
                let run = body
                    .paragraphs
                    .first_mut()
                    .and_then(|p| p.runs.first_mut())
                    .ok_or_else(|| {
                        PresentationFormatError::MutationOutOfRange(format!(
                            "shape {xml_shape_id} has no editable text run"
                        ))
                    })?;
                run.text = new_text.clone();
                Ok(())
            }
            PresentationMutation::ReplaceRunText {
                xml_shape_id,
                paragraph_index,
                run_index,
                new_text,
                ..
            } => {
                let shape = slide
                    .shapes
                    .iter_mut()
                    .find(|s| s.xml_shape_id == *xml_shape_id)
                    .ok_or_else(|| {
                        PresentationFormatError::MutationOutOfRange(format!(
                            "shape {xml_shape_id} not found"
                        ))
                    })?;
                let body = match &mut shape.kind {
                    SlideShapeKind::TextBox { text, .. }
                    | SlideShapeKind::Geometry {
                        text: Some(text), ..
                    } => text,
                    _ => {
                        return Err(PresentationFormatError::MutationOutOfRange(format!(
                            "shape {xml_shape_id} is not a text shape"
                        )));
                    }
                };
                let run = body
                    .paragraphs
                    .get_mut(*paragraph_index)
                    .and_then(|p| p.runs.get_mut(*run_index))
                    .ok_or_else(|| {
                        PresentationFormatError::MutationOutOfRange(format!(
                            "paragraph {paragraph_index} run {run_index} out of range on shape {xml_shape_id}"
                        ))
                    })?;
                run.text = new_text.clone();
                Ok(())
            }
            PresentationMutation::UpdateShapeTransform {
                xml_shape_id,
                rect_emu,
                ..
            } => {
                let shape = slide
                    .shapes
                    .iter_mut()
                    .find(|s| s.xml_shape_id == *xml_shape_id)
                    .ok_or_else(|| {
                        PresentationFormatError::MutationOutOfRange(format!(
                            "shape {xml_shape_id} not found"
                        ))
                    })?;
                shape.transform.rect_emu = *rect_emu;
                Ok(())
            }
            PresentationMutation::UpdateShapeRotation {
                xml_shape_id,
                rotation_60000ths,
                ..
            } => {
                let shape = slide
                    .shapes
                    .iter_mut()
                    .find(|s| s.xml_shape_id == *xml_shape_id)
                    .ok_or_else(|| {
                        PresentationFormatError::MutationOutOfRange(format!(
                            "shape {xml_shape_id} not found"
                        ))
                    })?;
                shape.transform.rotation_60000ths = *rotation_60000ths;
                Ok(())
            }
            PresentationMutation::ReorderSlides { .. } => unreachable!(),
        }
    }

    /// Strict pre-allocation budget check (§4): rejects any single transaction exceeding the
    /// total history byte budget BEFORE mutating the model so the document never diverges from history.
    fn check_history_budget(&self, estimated_bytes: usize) -> Result<(), PresentationFormatError> {
        if estimated_bytes > self.max_history_bytes {
            return Err(PresentationFormatError::ValidationFailed(format!(
                "transaction size ({estimated_bytes} bytes) exceeds history memory budget ({} bytes)",
                self.max_history_bytes
            )));
        }
        Ok(())
    }

    pub fn set_max_history_bytes(&mut self, max_bytes: usize) {
        self.max_history_bytes = max_bytes.max(1024);
    }

    fn record_transaction(&mut self, tx: ReversibleTransaction) {
        if let Some(d) = self.saved_undo_depth
            && self.undo_stack.len() < d
        {
            self.saved_undo_depth = None;
        }
        // Evict oldest transactions if byte budget exceeded (§2).
        while self.history_bytes + tx.estimated_bytes > self.max_history_bytes
            && !self.undo_stack.is_empty()
        {
            let evicted = self.undo_stack.remove(0);
            self.history_bytes = self.history_bytes.saturating_sub(evicted.estimated_bytes);
            if let Some(d) = self.saved_undo_depth {
                self.saved_undo_depth = d.checked_sub(1);
            }
        }
        for r in self.redo_stack.drain(..) {
            self.history_bytes = self.history_bytes.saturating_sub(r.estimated_bytes);
        }
        self.history_bytes += tx.estimated_bytes;
        self.pending_changeset.push(tx.forward.clone());
        self.undo_stack.push(tx);
        self.revision = self.revision.saturating_add(1);
    }

    /// Executes a validated `PresentationCommand` atomically with exact inverse transaction (§1–§3).
    pub fn execute(&mut self, cmd: PresentationCommand) -> Result<(), PresentationFormatError> {
        match cmd {
            PresentationCommand::SelectShapes {
                shape_ids,
                additive,
            } => {
                if !additive {
                    self.selected_shape_ids.clear();
                }
                for id in shape_ids {
                    if !self.selected_shape_ids.contains(&id) {
                        self.selected_shape_ids.push(id);
                    }
                }
                Ok(())
            }
            PresentationCommand::ClearSelection => {
                self.selected_shape_ids.clear();
                Ok(())
            }
            PresentationCommand::EditShapeText {
                slide_index,
                xml_shape_id,
                new_text,
            } => self.execute(PresentationCommand::EditRunText {
                slide_index,
                xml_shape_id,
                paragraph_index: 0,
                run_index: 0,
                new_text,
            }),
            PresentationCommand::EditRunText {
                slide_index,
                xml_shape_id,
                paragraph_index,
                run_index,
                new_text,
            } => {
                self.ensure_slide_loaded(slide_index)?;
                let slide_part = self.doc.slides[slide_index].part_path.clone();
                let old_text = {
                    let shape = self.doc.slides[slide_index]
                        .shapes
                        .iter()
                        .find(|s| s.xml_shape_id == xml_shape_id)
                        .ok_or_else(|| {
                            PresentationFormatError::MutationOutOfRange(format!(
                                "shape {xml_shape_id} not found on slide {slide_index}"
                            ))
                        })?;
                    let body = match &shape.kind {
                        SlideShapeKind::TextBox { text, .. }
                        | SlideShapeKind::Geometry {
                            text: Some(text), ..
                        } => text,
                        _ => {
                            return Err(PresentationFormatError::MutationOutOfRange(format!(
                                "shape {xml_shape_id} is not a text shape (text edit rejected)"
                            )));
                        }
                    };
                    body.paragraphs
                        .get(paragraph_index)
                        .and_then(|p| p.runs.get(run_index))
                        .map(|r| r.text.clone())
                        .ok_or_else(|| {
                            PresentationFormatError::MutationOutOfRange(format!(
                                "paragraph {paragraph_index} run {run_index} out of range on shape {xml_shape_id}"
                            ))
                        })?
                };
                if old_text == new_text {
                    return Ok(());
                }
                let forward = PresentationMutation::ReplaceRunText {
                    slide_part: slide_part.clone(),
                    xml_shape_id,
                    paragraph_index,
                    run_index,
                    new_text,
                };
                let inverse = PresentationMutation::ReplaceRunText {
                    slide_part,
                    xml_shape_id,
                    paragraph_index,
                    run_index,
                    new_text: old_text,
                };
                let estimated_bytes = ReversibleTransaction::estimate(&forward, &inverse);
                self.check_history_budget(estimated_bytes)?;
                self.apply_mutation_to_model(slide_index, &forward)?;
                self.record_transaction(ReversibleTransaction {
                    slide_index,
                    forward,
                    inverse,
                    estimated_bytes,
                });
                Ok(())
            }
            PresentationCommand::MoveOrResizeShape {
                slide_index,
                xml_shape_id,
                rect_emu,
            } => {
                self.ensure_slide_loaded(slide_index)?;
                let slide_part = self.doc.slides[slide_index].part_path.clone();
                let old_rect = self.doc.slides[slide_index]
                    .shapes
                    .iter()
                    .find(|s| s.xml_shape_id == xml_shape_id)
                    .map(|s| s.transform.rect_emu)
                    .ok_or_else(|| {
                        PresentationFormatError::MutationOutOfRange(format!(
                            "shape {xml_shape_id} not found on slide {slide_index}"
                        ))
                    })?;
                if old_rect == rect_emu {
                    return Ok(());
                }
                let forward = PresentationMutation::UpdateShapeTransform {
                    slide_part: slide_part.clone(),
                    xml_shape_id,
                    rect_emu,
                };
                let inverse = PresentationMutation::UpdateShapeTransform {
                    slide_part,
                    xml_shape_id,
                    rect_emu: old_rect,
                };
                let estimated_bytes = ReversibleTransaction::estimate(&forward, &inverse);
                self.check_history_budget(estimated_bytes)?;
                self.apply_mutation_to_model(slide_index, &forward)?;
                self.record_transaction(ReversibleTransaction {
                    slide_index,
                    forward,
                    inverse,
                    estimated_bytes,
                });
                Ok(())
            }
            PresentationCommand::RotateShape {
                slide_index,
                xml_shape_id,
                rotation_60000ths,
            } => {
                self.ensure_slide_loaded(slide_index)?;
                let slide_part = self.doc.slides[slide_index].part_path.clone();
                let old_rot = self.doc.slides[slide_index]
                    .shapes
                    .iter()
                    .find(|s| s.xml_shape_id == xml_shape_id)
                    .map(|s| s.transform.rotation_60000ths)
                    .ok_or_else(|| {
                        PresentationFormatError::MutationOutOfRange(format!(
                            "shape {xml_shape_id} not found on slide {slide_index}"
                        ))
                    })?;
                if old_rot == rotation_60000ths {
                    return Ok(());
                }
                let forward = PresentationMutation::UpdateShapeRotation {
                    slide_part: slide_part.clone(),
                    xml_shape_id,
                    rotation_60000ths,
                };
                let inverse = PresentationMutation::UpdateShapeRotation {
                    slide_part,
                    xml_shape_id,
                    rotation_60000ths: old_rot,
                };
                let estimated_bytes = ReversibleTransaction::estimate(&forward, &inverse);
                self.check_history_budget(estimated_bytes)?;
                self.apply_mutation_to_model(slide_index, &forward)?;
                self.record_transaction(ReversibleTransaction {
                    slide_index,
                    forward,
                    inverse,
                    estimated_bytes,
                });
                Ok(())
            }
            PresentationCommand::ReorderSlides {
                from_index,
                to_index,
            } => {
                let len = self.doc.slides.len();
                if from_index >= len || to_index >= len {
                    return Err(PresentationFormatError::MutationOutOfRange(format!(
                        "ReorderSlides({from_index} -> {to_index}) out of range (len {len})"
                    )));
                }
                if from_index == to_index {
                    return Ok(());
                }
                let old_order: Vec<u32> = self.doc.slides.iter().map(|s| s.xml_slide_id).collect();
                let mut new_order = old_order.clone();
                let moved = new_order.remove(from_index);
                new_order.insert(to_index, moved);
                let forward = PresentationMutation::ReorderSlides {
                    new_slide_id_order: new_order,
                };
                let inverse = PresentationMutation::ReorderSlides {
                    new_slide_id_order: old_order,
                };
                let estimated_bytes = ReversibleTransaction::estimate(&forward, &inverse);
                self.check_history_budget(estimated_bytes)?;
                self.apply_mutation_to_model(0, &forward)?;
                self.active_slide_index = to_index;
                self.record_transaction(ReversibleTransaction {
                    slide_index: 0,
                    forward,
                    inverse,
                    estimated_bytes,
                });
                Ok(())
            }
        }
    }

    /// Undoes the latest transaction by applying its exact `inverse` mutation to BOTH
    /// the authoritative model AND `pending_changeset` so Save after Undo writes the restored state (§1)!
    pub fn undo(&mut self) -> bool {
        let Some(tx) = self.undo_stack.pop() else {
            return false;
        };
        if self.apply_mutation_to_model(tx.slide_index, &tx.inverse).is_err() {
            self.undo_stack.push(tx);
            return false;
        }
        self.pending_changeset.push(tx.inverse.clone());
        self.redo_stack.push(tx);
        self.revision = self.revision.saturating_add(1);
        true
    }

    /// Redoes the latest undone transaction by applying its exact `forward` mutation to BOTH
    /// the authoritative model AND `pending_changeset` so Save after Redo persists it cleanly (§1)!
    pub fn redo(&mut self) -> bool {
        let Some(tx) = self.redo_stack.pop() else {
            return false;
        };
        if self.apply_mutation_to_model(tx.slide_index, &tx.forward).is_err() {
            self.redo_stack.push(tx);
            return false;
        }
        self.pending_changeset.push(tx.forward.clone());
        self.undo_stack.push(tx);
        self.revision = self.revision.saturating_add(1);
        true
    }

    /// Transactional Lossless Save / Save As (§1 & §10):
    /// - Writes `pending_changeset` atomically to `target`.
    /// - Clears `pending_changeset` on success so saved mutations are NEVER re-applied.
    /// - Preserves `undo_stack` & `redo_stack` intact and advances `saved_undo_depth`!
    /// - On failure: leaves original file, `pending_changeset`, and Undo/Redo history untouched!
    pub fn save_transactional(
        &mut self,
        dst_path: Option<&Path>,
    ) -> Result<PresentationSaveReport, PresentationFormatError> {
        let target = dst_path.unwrap_or(self.path.as_path()).to_path_buf();
        let report = save_presentation_changeset_lossless(
            &self.path,
            &target,
            &self.pending_changeset,
            Some(&self.source_identity),
        )?;
        let refreshed = PackageReader::open(&target)?;
        self.source_identity = refreshed.identity();
        self.path = target;
        self.pending_changeset.mutations.clear();
        self.saved_undo_depth = Some(self.undo_stack.len());
        self.revision = self.revision.saturating_add(1);
        Ok(report)
    }
}
