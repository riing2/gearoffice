// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Windows Vietnamese IME Composition State (`gear-writer` 1.0, §18).
//!
//! Strictly separates uncommitted IME preedit/composition text (e.g. Telex/VNI diacritic
//! assembly) from committed `WriterDocument` mutations and Undo history so:
//! - Composition updates NEVER duplicate text into the document.
//! - Final commit applies as a single atomic, undoable `InsertText` transaction.
//! - NFC/NFD source text is NEVER silently auto-normalized!

use crate::selection::DocumentPosition;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImeCompositionState {
    pub active: bool,
    pub anchor: DocumentPosition,
    /// Uncommitted preedit string currently being assembled by Windows IME.
    pub preedit_text: String,
    /// Highlighted cursor range inside `preedit_text` (UTF-8 byte offsets).
    pub cursor_range: Option<(usize, usize)>,
}

impl ImeCompositionState {
    pub fn update(
        &mut self,
        anchor: DocumentPosition,
        preedit_text: String,
        cursor_range: Option<(usize, usize)>,
    ) {
        self.active = !preedit_text.is_empty();
        self.anchor = anchor;
        self.preedit_text = preedit_text;
        self.cursor_range = cursor_range;
    }

    pub fn take_commit(&mut self) -> Option<(DocumentPosition, String)> {
        if !self.active && self.preedit_text.is_empty() {
            return None;
        }
        self.active = false;
        self.cursor_range = None;
        Some((self.anchor, std::mem::take(&mut self.preedit_text)))
    }

    pub fn cancel(&mut self) {
        self.active = false;
        self.preedit_text.clear();
        self.cursor_range = None;
    }
}
