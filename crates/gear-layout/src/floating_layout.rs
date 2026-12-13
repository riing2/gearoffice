// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Floating Object Anchor & Text-Wrap Exclusion Geometry Foundation (§26).
//!
//! NEVER flattens floating drawings into inline objects! Computes horizontal text-flow
//! exclusion intervals for Square, Tight, Through, TopAndBottom, BehindText, and InFrontOfText.

use gear_model_primitives::{Emu, RectEmu, StableNodeId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WrapMode {
    Square,
    Tight,
    Through,
    TopAndBottom,
    BehindText,
    InFrontOfText,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FloatingObjectPlacement {
    pub node_id: StableNodeId,
    pub anchor_paragraph_id: StableNodeId,
    pub rect_emu: RectEmu,
    pub wrap_mode: WrapMode,
    pub z_order: i32,
}

/// Computes the usable horizontal `(left_x_emu, width_emu)` for a line band `[line_y..line_y+line_h]`
/// after subtracting any overlapping floating-object wrap exclusions.
pub fn available_line_band_emu(
    column_rect: RectEmu,
    line_y_emu: Emu,
    line_height_emu: Emu,
    floaters: &[FloatingObjectPlacement],
) -> (Emu, Emu) {
    let mut left = column_rect.x.0;
    let mut right = column_rect.x.0.saturating_add(column_rect.width.0);
    let line_bottom = line_y_emu.0.saturating_add(line_height_emu.0);

    for f in floaters {
        if matches!(f.wrap_mode, WrapMode::BehindText | WrapMode::InFrontOfText) {
            continue;
        }
        let fy0 = f.rect_emu.y.0;
        let fy1 = fy0.saturating_add(f.rect_emu.height.0);
        if fy1 <= line_y_emu.0 || fy0 >= line_bottom {
            continue;
        }
        match f.wrap_mode {
            WrapMode::TopAndBottom => {
                // Entire horizontal band excluded while overlapping vertically.
                return (Emu(left), Emu::ZERO);
            }
            WrapMode::Square | WrapMode::Tight | WrapMode::Through => {
                let fx0 = f.rect_emu.x.0;
                let fx1 = fx0.saturating_add(f.rect_emu.width.0);
                let mid_col = (left + right) / 2;
                let mid_obj = (fx0 + fx1) / 2;
                if mid_obj <= mid_col {
                    left = left.max(fx1);
                } else {
                    right = right.min(fx0);
                }
            }
            WrapMode::BehindText | WrapMode::InFrontOfText => {}
        }
    }

    (Emu(left), Emu((right - left).max(0)))
}
