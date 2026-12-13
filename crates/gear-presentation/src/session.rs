// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Single Authoritative `NativePresentationSession` (GearPresentation 2.0, §14, §18, §22, §23).
//!
//! - Progressive loading: indexes all slides on open and lazily loads ONLY active/requested slides.
//! - Preserves Undo/Redo history across Save with exact saved-checkpoint dirty tracking.
//! - Serializes transactionally via `gear-presentation-formats` + `gear-ooxml` (preserving
//!   masters, layouts, themes, notes, animations, transitions, media, and `vbaProject.bin`).

use std::path::{Path, PathBuf};

use gear_model_primitives::RectEmu;
use gear_ooxml::{PackageReader, SourceIdentity};
use gear_presentation_formats::{
    PresentationChangeset, PresentationFormatError, PresentationFormatKind, PresentationMutation,
    PresentationSaveReport, load_slide_content, open_presentation_metadata,
    save_presentation_changeset_lossless,
};
use gear_presentation_model::{
    PresentationCapabilityGate, PresentationDocument, SlideNode, SlideShapeKind,
};

/// Validated interactive PowerPoint editing commands (§18).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PresentationCommand {
    /// Edit text of an existing shape (has lossless targeted XML serializer support).
    EditShapeText {
        slide_index: usize,
        xml_shape_id: u32,
        new_text: String,
    },
    /// Move or resize a shape in exact EMU coordinates (has lossless targeted XML serializer support).
    MoveOrResizeShape {
        slide_index: usize,
        xml_shape_id: u32,
        rect_emu: RectEmu,
    },
    /// Rotate a shape in 1/60,000ths of a degree.
    RotateShape {
        slide_index: usize,
        xml_shape_id: u32,
        rotation_60000ths: i32,
    },
    /// Reorder z-order of a shape on a slide.
    SetShapeZOrder {
        slide_index: usize,
        xml_shape_id: u32,
        new_z_index: usize,
    },
    /// Select one or more shapes (additive when Shift is held).
    SelectShapes {
        shape_ids: Vec<u32>,
        additive: bool,
    },
    ClearSelection,
}

#[derive(Clone, Debug)]
struct HistorySnapshot {
    slides: Vec<SlideNode>,
    pending_mutations: Vec<PresentationMutation>,
    unserializable_structural_edits: bool,
}

pub struct NativePresentationSession {
    pub path: PathBuf,
    pub format_kind: PresentationFormatKind,
    pub source_identity: SourceIdentity,
    pub doc: PresentationDocument,
    pub capabilities: PresentationCapabilityGate,
    pub active_slide_index: usize,
    pub selected_shape_ids: Vec<u32>,
    pub pending_changeset: PresentationChangeset,
    pub revision: u64,
    undo_stack: Vec<HistorySnapshot>,
    redo_stack: Vec<HistorySnapshot>,
    saved_undo_depth: Option<usize>,
    unserializable_structural_edits: bool,
}

impl NativePresentationSession {
    /// Opens a presentation progressively: parses OPC metadata + slide order ONLY, then lazily
    /// loads ONLY slide 0 (never decoding all 100+ slides or high-res media on open, §23).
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
            saved_undo_depth: Some(0),
            unserializable_structural_edits: false,
        })
    }

    /// Lazily loads `slide_index` on demand if not yet decoded (§23).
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

    fn push_undo_checkpoint(&mut self) {
        if let Some(d) = self.saved_undo_depth
            && self.undo_stack.len() < d
        {
            self.saved_undo_depth = None;
        }
        self.undo_stack.push(HistorySnapshot {
            slides: self.doc.slides.clone(),
            pending_mutations: self.pending_changeset.mutations.clone(),
            unserializable_structural_edits: self.unserializable_structural_edits,
        });
        if self.undo_stack.len() > 64 {
            self.undo_stack.remove(0);
            if let Some(d) = self.saved_undo_depth {
                self.saved_undo_depth = d.checked_sub(1);
            }
        }
        self.redo_stack.clear();
    }

    /// Executes a validated `PresentationCommand` atomically with Undo/Redo support (§18).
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
            } => {
                self.ensure_slide_loaded(slide_index)?;
                let slide_part = self.doc.slides[slide_index].part_path.clone();
                let exists = self.doc.slides[slide_index]
                    .shapes
                    .iter()
                    .any(|s| s.xml_shape_id == xml_shape_id);
                if !exists {
                    return Err(PresentationFormatError::MutationOutOfRange(format!(
                        "shape {xml_shape_id} not found on slide {slide_index}"
                    )));
                }
                self.push_undo_checkpoint();
                if let Some(shape) = self.doc.slides[slide_index]
                    .shapes
                    .iter_mut()
                    .find(|s| s.xml_shape_id == xml_shape_id)
                {
                    match &mut shape.kind {
                        SlideShapeKind::TextBox { text, .. } => {
                            if let Some(p) = text.paragraphs.first_mut()
                                && let Some(r) = p.runs.first_mut()
                            {
                                r.text = new_text.clone();
                            }
                        }
                        SlideShapeKind::Geometry {
                            text: Some(text), ..
                        } => {
                            if let Some(p) = text.paragraphs.first_mut()
                                && let Some(r) = p.runs.first_mut()
                            {
                                r.text = new_text.clone();
                            }
                        }
                        _ => {}
                    }
                }
                self.pending_changeset
                    .push(PresentationMutation::ReplaceShapeText {
                        slide_part,
                        xml_shape_id,
                        new_text,
                    });
                self.revision = self.revision.saturating_add(1);
                Ok(())
            }
            PresentationCommand::MoveOrResizeShape {
                slide_index,
                xml_shape_id,
                rect_emu,
            } => {
                self.ensure_slide_loaded(slide_index)?;
                let slide_part = self.doc.slides[slide_index].part_path.clone();
                let exists = self.doc.slides[slide_index]
                    .shapes
                    .iter()
                    .any(|s| s.xml_shape_id == xml_shape_id);
                if !exists {
                    return Err(PresentationFormatError::MutationOutOfRange(format!(
                        "shape {xml_shape_id} not found on slide {slide_index}"
                    )));
                }
                self.push_undo_checkpoint();
                if let Some(shape) = self.doc.slides[slide_index]
                    .shapes
                    .iter_mut()
                    .find(|s| s.xml_shape_id == xml_shape_id)
                {
                    shape.transform.rect_emu = rect_emu;
                }
                self.pending_changeset
                    .push(PresentationMutation::UpdateShapeTransform {
                        slide_part,
                        xml_shape_id,
                        rect_emu,
                    });
                self.revision = self.revision.saturating_add(1);
                Ok(())
            }
            PresentationCommand::RotateShape {
                slide_index,
                xml_shape_id,
                rotation_60000ths,
            } => {
                self.ensure_slide_loaded(slide_index)?;
                let exists = self.doc.slides[slide_index]
                    .shapes
                    .iter()
                    .any(|s| s.xml_shape_id == xml_shape_id);
                if !exists {
                    return Err(PresentationFormatError::MutationOutOfRange(format!(
                        "shape {xml_shape_id} not found on slide {slide_index}"
                    )));
                }
                self.push_undo_checkpoint();
                if let Some(shape) = self.doc.slides[slide_index]
                    .shapes
                    .iter_mut()
                    .find(|s| s.xml_shape_id == xml_shape_id)
                {
                    shape.transform.rotation_60000ths = rotation_60000ths;
                }
                self.unserializable_structural_edits = true;
                self.revision = self.revision.saturating_add(1);
                Ok(())
            }
            PresentationCommand::SetShapeZOrder {
                slide_index,
                xml_shape_id,
                new_z_index,
            } => {
                self.ensure_slide_loaded(slide_index)?;
                let Some(pos) = self.doc.slides[slide_index]
                    .shapes
                    .iter()
                    .position(|s| s.xml_shape_id == xml_shape_id)
                else {
                    return Err(PresentationFormatError::MutationOutOfRange(format!(
                        "shape {xml_shape_id} not found on slide {slide_index}"
                    )));
                };
                self.push_undo_checkpoint();
                let shape = self.doc.slides[slide_index].shapes.remove(pos);
                let target = new_z_index.min(self.doc.slides[slide_index].shapes.len());
                self.doc.slides[slide_index].shapes.insert(target, shape);
                self.unserializable_structural_edits = true;
                self.revision = self.revision.saturating_add(1);
                Ok(())
            }
        }
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        let cur = HistorySnapshot {
            slides: std::mem::replace(&mut self.doc.slides, prev.slides),
            pending_mutations: std::mem::replace(
                &mut self.pending_changeset.mutations,
                prev.pending_mutations,
            ),
            unserializable_structural_edits: std::mem::replace(
                &mut self.unserializable_structural_edits,
                prev.unserializable_structural_edits,
            ),
        };
        self.redo_stack.push(cur);
        self.revision = self.revision.saturating_add(1);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let cur = HistorySnapshot {
            slides: std::mem::replace(&mut self.doc.slides, next.slides),
            pending_mutations: std::mem::replace(
                &mut self.pending_changeset.mutations,
                next.pending_mutations,
            ),
            unserializable_structural_edits: std::mem::replace(
                &mut self.unserializable_structural_edits,
                next.unserializable_structural_edits,
            ),
        };
        self.undo_stack.push(cur);
        self.revision = self.revision.saturating_add(1);
        true
    }

    /// Transactional Lossless Save / Save As (§19 & §22):
    /// - Refuses to silently drop unserializable structural edits (zero silent data loss).
    /// - Preserves Undo/Redo history across Save (`saved_undo_depth` updated, stacks intact!).
    /// - Rebinds `source_identity` & `path` on success; leaves original & edits intact on failure.
    pub fn save_transactional(
        &mut self,
        dst_path: Option<&Path>,
    ) -> Result<PresentationSaveReport, PresentationFormatError> {
        if self.unserializable_structural_edits {
            return Err(PresentationFormatError::ValidationFailed(
                "presentation contains structural edits not yet supported by targeted XML serializer"
                    .to_string(),
            ));
        }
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
        // Preserve Undo/Redo stacks across Save (§19)!
        self.saved_undo_depth = Some(self.undo_stack.len());
        self.revision = self.revision.saturating_add(1);
        Ok(report)
    }
}
