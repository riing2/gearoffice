// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Exact Office Geometry Primitives for `gear-layout` 1.0 (§14, §19).
//!
//! All internal layout coordinates use exact integer EMU (`1 in = 914,400 EMU = 1,440 twips`).
//! Conversion to screen pixels happens ONLY at the rendering boundary (`emu_to_px`) so zoom
//! NEVER alters page count or logical document layout!

use gear_model_primitives::{EMU_PER_INCH, Emu, RectEmu, SizeEmu, Twip};

pub const LETTER_WIDTH_TWIP: Twip = Twip(12_240); // 8.5 in
pub const LETTER_HEIGHT_TWIP: Twip = Twip(15_840); // 11.0 in

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MarginsEmu {
    pub top: Emu,
    pub bottom: Emu,
    pub left: Emu,
    pub right: Emu,
    pub gutter: Emu,
    pub header_dist: Emu,
    pub footer_dist: Emu,
}

impl Default for MarginsEmu {
    fn default() -> Self {
        let one_in = Emu(EMU_PER_INCH);
        Self {
            top: one_in,
            bottom: one_in,
            left: one_in,
            right: one_in,
            gutter: Emu::ZERO,
            header_dist: Emu(457_200), // 0.5 in
            footer_dist: Emu(457_200), // 0.5 in
        }
    }
}

/// Physical page dimensions and usable body content rectangle in exact EMU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageGeometry {
    pub page_size: SizeEmu,
    pub margins: MarginsEmu,
    pub content_rect: RectEmu,
    pub header_rect: RectEmu,
    pub footer_rect: RectEmu,
    pub column_count: u16,
    pub column_spacing: Emu,
}

impl PageGeometry {
    pub fn new(
        page_size: SizeEmu,
        margins: MarginsEmu,
        column_count: u16,
        column_spacing: Emu,
        is_even_page: bool,
        mirror_margins: bool,
    ) -> Self {
        let (eff_left, eff_right) = if mirror_margins && is_even_page {
            (margins.right, margins.left)
        } else {
            (margins.left, margins.right)
        };
        let left_x = eff_left.0.saturating_add(margins.gutter.0);
        let content_w = page_size
            .width
            .0
            .saturating_sub(left_x)
            .saturating_sub(eff_right.0)
            .max(1);
        let content_h = page_size
            .height
            .0
            .saturating_sub(margins.top.0)
            .saturating_sub(margins.bottom.0)
            .max(1);

        let content_rect = RectEmu {
            x: Emu(left_x),
            y: margins.top,
            width: Emu(content_w),
            height: Emu(content_h),
        };
        let header_h = margins.top.0.saturating_sub(margins.header_dist.0).max(0);
        let header_rect = RectEmu {
            x: Emu(left_x),
            y: margins.header_dist,
            width: Emu(content_w),
            height: Emu(header_h),
        };
        let footer_h = margins.bottom.0.saturating_sub(margins.footer_dist.0).max(0);
        let footer_rect = RectEmu {
            x: Emu(left_x),
            y: Emu(page_size.height.0.saturating_sub(margins.bottom.0)),
            width: Emu(content_w),
            height: Emu(footer_h),
        };

        Self {
            page_size,
            margins,
            content_rect,
            header_rect,
            footer_rect,
            column_count: column_count.max(1),
            column_spacing,
        }
    }

    /// Computes exact EMU rectangle for 0-based column index `col_idx`.
    pub fn column_rect(&self, col_idx: u16) -> RectEmu {
        let cols = self.column_count.max(1) as i64;
        let idx = (col_idx as i64).min(cols - 1);
        let total_gaps = (cols - 1) * self.column_spacing.0;
        let col_w = (self.content_rect.width.0.saturating_sub(total_gaps) / cols).max(1);
        let x = self.content_rect.x.0 + idx * (col_w + self.column_spacing.0);
        RectEmu {
            x: Emu(x),
            y: self.content_rect.y,
            width: Emu(col_w),
            height: self.content_rect.height,
        }
    }
}

/// Converts exact EMU to screen pixels at a given DPI and zoom (rendering boundary ONLY!).
#[inline]
pub fn emu_to_px(emu: Emu, dpi: f64, zoom: f64) -> f64 {
    (emu.0 as f64) * dpi * zoom / (EMU_PER_INCH as f64)
}

/// Converts screen pixels back to exact EMU for hit-testing.
#[inline]
pub fn px_to_emu(px: f64, dpi: f64, zoom: f64) -> Emu {
    let denom = (dpi * zoom).max(1e-6);
    Emu(((px * (EMU_PER_INCH as f64)) / denom).round() as i64)
}
