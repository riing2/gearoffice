// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Grapheme-Safe Caret, Selection & Navigation Model (`gear-writer` 1.0, §17).
//!
//! Strictly addresses source text by `(body_paragraph_index, run_index, utf8_byte_offset)` —
//! NEVER confusing glyph index or UTF-16 code unit with UTF-8 byte offsets!

use gear_typography::{next_grapheme_boundary, prev_grapheme_boundary};

/// Exact logical caret position inside a body paragraph's run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct DocumentPosition {
    pub body_paragraph_index: usize,
    pub run_index: usize,
    /// Valid UTF-8 byte offset within the target run's text.
    pub byte_offset: usize,
}

/// Ordered or collapsed selection (`anchor` -> `focus`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub anchor: DocumentPosition,
    pub focus: DocumentPosition,
}

impl Selection {
    pub fn collapsed(pos: DocumentPosition) -> Self {
        Self {
            anchor: pos,
            focus: pos,
        }
    }

    pub fn is_collapsed(&self) -> bool {
        self.anchor == self.focus
    }

    pub fn ordered(&self) -> (DocumentPosition, DocumentPosition) {
        if self.anchor <= self.focus {
            (self.anchor, self.focus)
        } else {
            (self.focus, self.anchor)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavigationKind {
    Left,
    Right,
    Home,
    End,
    DocumentStart,
    DocumentEnd,
}

/// Computes next grapheme-safe byte offset inside `run_text` for `nav`.
pub fn navigate_within_run(run_text: &str, current_byte: usize, nav: NavigationKind) -> usize {
    match nav {
        NavigationKind::Left => prev_grapheme_boundary(run_text, current_byte),
        NavigationKind::Right => next_grapheme_boundary(run_text, current_byte),
        NavigationKind::Home | NavigationKind::DocumentStart => 0,
        NavigationKind::End | NavigationKind::DocumentEnd => run_text.len(),
    }
}
