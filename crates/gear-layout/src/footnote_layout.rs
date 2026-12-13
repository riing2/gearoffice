// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Page-Aware Footnote & Endnote Area Reservation (§27).
//!
//! Footnotes are NEVER treated as ordinary trailing body paragraphs; they reserve bottom
//! body space on the referencing page with bounded convergence (max 3 iterations).

use gear_model_primitives::{Emu, RectEmu, StableNodeId};

pub const FOOTNOTE_SEPARATOR_HEIGHT_EMU: i64 = 152_400; // ~12pt separator gap

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FootnotePlacement {
    pub footnote_id: u32,
    pub referencing_paragraph_id: StableNodeId,
    pub rect_emu: RectEmu,
}

#[derive(Clone, Debug, Default)]
pub struct PageFootnoteArea {
    pub reserved_height_emu: Emu,
    pub placements: Vec<FootnotePlacement>,
}

impl PageFootnoteArea {
    /// Reserves space at the bottom of `content_rect` for a footnote referenced on this page,
    /// returning `true` if it fits within `max_fraction_height_emu`.
    pub fn try_reserve(
        &mut self,
        footnote_id: u32,
        referencing_paragraph_id: StableNodeId,
        note_height_emu: Emu,
        content_rect: RectEmu,
        available_body_remaining_emu: Emu,
    ) -> bool {
        let extra = if self.placements.is_empty() {
            FOOTNOTE_SEPARATOR_HEIGHT_EMU.saturating_add(note_height_emu.0)
        } else {
            note_height_emu.0
        };
        if extra > available_body_remaining_emu.0 {
            return false;
        }
        let y = content_rect
            .y
            .0
            .saturating_add(content_rect.height.0)
            .saturating_sub(self.reserved_height_emu.0)
            .saturating_sub(note_height_emu.0);
        self.reserved_height_emu = Emu(self.reserved_height_emu.0.saturating_add(extra));
        self.placements.push(FootnotePlacement {
            footnote_id,
            referencing_paragraph_id,
            rect_emu: RectEmu {
                x: content_rect.x,
                y: Emu(y),
                width: content_rect.width,
                height: note_height_emu,
            },
        });
        true
    }
}
