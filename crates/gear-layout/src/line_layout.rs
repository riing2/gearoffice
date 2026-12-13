// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Word Line Box Metrics, Line Height Rules, Alignment, and Tab Stops (§16, §17, §18).

use gear_model_primitives::{Emu, Twip};
use gear_typography::{BrokenLine, InlineStreamItem, LineAlign, ParagraphInlineStream};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineSpacingRule {
    Single,
    OneAndHalf,
    Double,
    /// Multiple in 240ths of a line (ECMA-376 `<w:spacing w:line="276" w:lineRule="auto"/>` = 1.15x).
    Multiple240(u32),
    Exactly(Twip),
    AtLeast(Twip),
}

impl Default for LineSpacingRule {
    fn default() -> Self {
        Self::Single
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabAlign {
    Left,
    Center,
    Right,
    Decimal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabLeader {
    None,
    Dot,
    Hyphen,
    Underscore,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabStop {
    pub position_emu: Emu,
    pub align: TabAlign,
    pub leader: TabLeader,
}

/// Positioned visual line fragment inside a paragraph (coordinates relative to paragraph top-left).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineFragment {
    pub line_index: usize,
    pub byte_start: usize,
    pub byte_end: usize,
    pub x_offset_emu: Emu,
    pub y_offset_emu: Emu,
    pub content_width_emu: Emu,
    pub line_width_emu: Emu,
    pub height_emu: Emu,
    pub baseline_emu: Emu,
    pub align: LineAlign,
    pub is_last_line: bool,
    pub justify_extra_per_space_emu: Emu,
}

/// Computes exact Word line height in EMU from actual inline content metrics and `LineSpacingRule` (§16).
pub fn resolve_line_height_emu(natural_line_height: Emu, rule: LineSpacingRule) -> Emu {
    let nat = natural_line_height.0.max(1);
    match rule {
        LineSpacingRule::Single => Emu(nat),
        LineSpacingRule::OneAndHalf => Emu((nat * 3) / 2),
        LineSpacingRule::Double => Emu(nat * 2),
        LineSpacingRule::Multiple240(mult) => Emu((nat * (mult.max(1) as i64)) / 240),
        LineSpacingRule::Exactly(tw) => tw.to_emu().unwrap_or(Emu(nat)).max(Emu(1)),
        LineSpacingRule::AtLeast(tw) => {
            let min_emu = tw.to_emu().unwrap_or(Emu(0));
            Emu(nat.max(min_emu.0))
        }
    }
}

/// Computes horizontal starting offset of a line based on Word alignment semantics (§17).
pub fn aligned_line_x_offset(
    line_box_width: Emu,
    content_width: Emu,
    align: LineAlign,
) -> Emu {
    let slack = (line_box_width.0 - content_width.0).max(0);
    match align {
        LineAlign::Left | LineAlign::Justify | LineAlign::Distribute => Emu::ZERO,
        LineAlign::Center => Emu(slack / 2),
        LineAlign::Right => Emu(slack),
    }
}

/// Computes exact line height & baseline for a single broken line inspecting ALL mixed-size runs
/// and inline objects overlapping `[byte_start..byte_end)` (§16).
pub fn compute_line_box_metrics(
    stream: &ParagraphInlineStream,
    broken: &BrokenLine,
    default_line_h: Emu,
    default_baseline: Emu,
    rule: LineSpacingRule,
) -> (Emu, Emu) {
    let mut nat_h = default_line_h.0;
    let mut base = default_baseline.0;
    for item in &stream.items {
        match item {
            InlineStreamItem::TextRun {
                byte_start,
                byte_end,
                shaped,
                ..
            } => {
                if *byte_end > broken.byte_start && *byte_start < broken.byte_end {
                    if let Some(m) = shaped.line_metrics {
                        nat_h = nat_h.max(m.single_line_height_emu.0);
                        base = base.max(m.baseline_emu.0);
                    }
                }
            }
            InlineStreamItem::InlineObject {
                byte_offset,
                height_emu,
                ..
            } => {
                if *byte_offset >= broken.byte_start && *byte_offset < broken.byte_end {
                    nat_h = nat_h.max(height_emu.0);
                    base = base.max(height_emu.0);
                }
            }
            _ => {}
        }
    }
    let resolved_h = resolve_line_height_emu(Emu(nat_h), rule);
    (resolved_h, Emu(base.min(resolved_h.0)))
}
