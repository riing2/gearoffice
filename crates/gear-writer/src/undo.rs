// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Revision-Aware Transactional Undo / Redo Stack (`gear-writer` 1.0, §20).

use gear_model_primitives::RevisionId;
use gear_writer_model::{ParagraphAlign, RunProps};

use crate::selection::Selection;

const MAX_UNDO_ENTRIES: usize = 512;

/// Atomic reversible edit record.
#[derive(Clone, Debug)]
pub enum UndoAction {
    RunTextChanged {
        body_paragraph_index: usize,
        run_index: usize,
        before_text: String,
        after_text: String,
    },
    RunFormattingChanged {
        body_paragraph_index: usize,
        run_index: usize,
        before_props: RunProps,
        after_props: RunProps,
    },
    ParagraphAlignmentChanged {
        body_paragraph_index: usize,
        before_align: Option<ParagraphAlign>,
        after_align: Option<ParagraphAlign>,
    },
}

#[derive(Clone, Debug)]
pub struct UndoTransaction {
    pub label: String,
    pub revision_before: RevisionId,
    pub revision_after: RevisionId,
    pub selection_before: Selection,
    pub selection_after: Selection,
    pub actions: Vec<UndoAction>,
    pub coalesce_typing: bool,
}

#[derive(Clone, Debug, Default)]
pub struct UndoHistory {
    undo_stack: Vec<UndoTransaction>,
    redo_stack: Vec<UndoTransaction>,
}

impl UndoHistory {
    pub fn push(&mut self, tx: UndoTransaction) {
        self.redo_stack.clear();

        // Coalesce consecutive single-run typing edits into one logical undo step (§20).
        if tx.coalesce_typing && tx.actions.len() == 1 {
            if let Some(prev) = self.undo_stack.last_mut() {
                if prev.coalesce_typing && prev.actions.len() == 1 {
                    if let (
                        UndoAction::RunTextChanged {
                            body_paragraph_index: p0,
                            run_index: r0,
                            after_text: prev_after,
                            ..
                        },
                        UndoAction::RunTextChanged {
                            body_paragraph_index: p1,
                            run_index: r1,
                            after_text: new_after,
                            ..
                        },
                    ) = (&mut prev.actions[0], &tx.actions[0])
                    {
                        if *p0 == *p1 && *r0 == *r1 {
                            *prev_after = new_after.clone();
                            prev.revision_after = tx.revision_after;
                            prev.selection_after = tx.selection_after;
                            return;
                        }
                    }
                }
            }
        }

        if self.undo_stack.len() >= MAX_UNDO_ENTRIES {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(tx);
    }

    pub fn pop_undo(&mut self) -> Option<UndoTransaction> {
        self.undo_stack.pop()
    }

    pub fn push_redo(&mut self, tx: UndoTransaction) {
        self.redo_stack.push(tx);
    }

    pub fn pop_redo(&mut self) -> Option<UndoTransaction> {
        self.redo_stack.pop()
    }

    pub fn push_undo_direct(&mut self, tx: UndoTransaction) {
        self.undo_stack.push(tx);
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }
}
