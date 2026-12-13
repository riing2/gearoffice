// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Word Line-Breaking Foundation (UAX #14 + Microsoft Word Alignment & Justify Semantics, §19).
//!
//! Guarantees:
//! - Uses Unicode UAX #14 (`unicode-linebreak`) — NEVER hardcodes character counts!
//! - Respects nonbreaking spaces (`U+00A0`), nonbreaking hyphens (`U+2011`), soft hyphens,
//!   explicit line breaks (`\n`), and tab stops.
//! - Implements Word's justify semantics: NEVER stretches the last line of a paragraph
//!   (and respects `doNotExpandShiftReturn` for soft breaks).

use gear_model_primitives::Emu;
use unicode_linebreak::{BreakOpportunity as UaxBreak, linebreaks};

use crate::bidi::TextDirection;
use crate::shaping::ShapedRun;
use crate::spacing::{NONBREAKING_HYPHEN, NONBREAKING_SPACE, SOFT_HYPHEN};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LineAlign {
    Left,
    Center,
    Right,
    Justify,
    Distribute,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BreakKind {
    Allowed,
    Mandatory,
    Hyphenation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BreakOpportunity {
    pub byte_offset: usize,
    pub kind: BreakKind,
}

#[derive(Clone, Debug)]
pub struct LineBreakConfig {
    pub max_width_emu: Emu,
    pub align: LineAlign,
    pub direction: TextDirection,
    pub do_not_expand_shift_return: bool,
}

/// One laid-out visual line slice over a paragraph's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrokenLine {
    pub byte_start: usize,
    pub byte_end: usize,
    pub width_emu: Emu,
    pub is_last_line: bool,
    pub ended_by_mandatory_break: bool,
    /// Extra horizontal space per space/gap when `Justify` applies (ALWAYS `0` on last line!).
    pub justify_extra_per_space_emu: Emu,
}

/// Finds all Unicode UAX #14 line-break opportunities in `text`, respecting nonbreaking characters
/// and optional soft hyphenation points (`U+00AD`).
pub fn find_break_opportunities(text: &str) -> Vec<BreakOpportunity> {
    let mut out = Vec::new();
    for (byte_offset, kind) in linebreaks(text) {
        if byte_offset == 0 {
            continue;
        }
        // Guard against breaking immediately adjacent to U+00A0 / U+2011.
        let prev_ch = text[..byte_offset].chars().next_back();
        let next_ch = text[byte_offset..].chars().next();
        if matches!(prev_ch, Some(NONBREAKING_SPACE | NONBREAKING_HYPHEN))
            || matches!(next_ch, Some(NONBREAKING_SPACE | NONBREAKING_HYPHEN))
        {
            continue;
        }
        let mapped = match kind {
            UaxBreak::Mandatory => BreakKind::Mandatory,
            UaxBreak::Allowed => {
                if prev_ch == Some(SOFT_HYPHEN) {
                    BreakKind::Hyphenation
                } else {
                    BreakKind::Allowed
                }
            }
        };
        out.push(BreakOpportunity {
            byte_offset,
            kind: mapped,
        });
    }
    out
}

/// Breaks a shaped run into visual lines using real shaped glyph widths in EMU.
pub fn break_shaped_run_into_lines(run: &ShapedRun, cfg: &LineBreakConfig) -> Vec<BrokenLine> {
    if run.text.is_empty() {
        return vec![BrokenLine {
            byte_start: 0,
            byte_end: 0,
            width_emu: Emu::ZERO,
            is_last_line: true,
            ended_by_mandatory_break: false,
            justify_extra_per_space_emu: Emu::ZERO,
        }];
    }

    let opportunities = find_break_opportunities(&run.text);
    let max_w = cfg.max_width_emu.0.max(1);

    let mut lines: Vec<BrokenLine> = Vec::new();
    let mut line_start = 0usize;
    let mut last_fit_break: Option<BreakOpportunity> = None;

    for opp in opportunities {
        if opp.byte_offset <= line_start {
            continue;
        }
        let seg_width = measure_slice_width_emu(run, line_start, opp.byte_offset);
        if opp.kind == BreakKind::Mandatory {
            if seg_width <= max_w || last_fit_break.is_none() {
                lines.push(BrokenLine {
                    byte_start: line_start,
                    byte_end: opp.byte_offset,
                    width_emu: Emu(seg_width),
                    is_last_line: false,
                    ended_by_mandatory_break: true,
                    justify_extra_per_space_emu: Emu::ZERO,
                });
                line_start = opp.byte_offset;
                last_fit_break = None;
            } else if let Some(prev) = last_fit_break.take() {
                let prev_w = measure_slice_width_emu(run, line_start, prev.byte_offset);
                lines.push(BrokenLine {
                    byte_start: line_start,
                    byte_end: prev.byte_offset,
                    width_emu: Emu(prev_w),
                    is_last_line: false,
                    ended_by_mandatory_break: false,
                    justify_extra_per_space_emu: Emu::ZERO,
                });
                line_start = prev.byte_offset;
                let rem_w = measure_slice_width_emu(run, line_start, opp.byte_offset);
                lines.push(BrokenLine {
                    byte_start: line_start,
                    byte_end: opp.byte_offset,
                    width_emu: Emu(rem_w),
                    is_last_line: false,
                    ended_by_mandatory_break: true,
                    justify_extra_per_space_emu: Emu::ZERO,
                });
                line_start = opp.byte_offset;
            }
        } else if seg_width <= max_w {
            last_fit_break = Some(opp);
        } else if let Some(prev) = last_fit_break.take() {
            let prev_w = measure_slice_width_emu(run, line_start, prev.byte_offset);
            lines.push(BrokenLine {
                byte_start: line_start,
                byte_end: prev.byte_offset,
                width_emu: Emu(prev_w),
                is_last_line: false,
                ended_by_mandatory_break: false,
                justify_extra_per_space_emu: Emu::ZERO,
            });
            line_start = prev.byte_offset;
            last_fit_break = Some(opp);
        } else {
            // Single unbreakable word exceeds max_w: place at this break opportunity without infinite loop.
            lines.push(BrokenLine {
                byte_start: line_start,
                byte_end: opp.byte_offset,
                width_emu: Emu(seg_width),
                is_last_line: false,
                ended_by_mandatory_break: false,
                justify_extra_per_space_emu: Emu::ZERO,
            });
            line_start = opp.byte_offset;
        }
    }

    if line_start < run.text.len() {
        let w = measure_slice_width_emu(run, line_start, run.text.len());
        lines.push(BrokenLine {
            byte_start: line_start,
            byte_end: run.text.len(),
            width_emu: Emu(w),
            is_last_line: true,
            ended_by_mandatory_break: false,
            justify_extra_per_space_emu: Emu::ZERO,
        });
    }

    if let Some(last) = lines.last_mut() {
        last.is_last_line = true;
    }

    // Apply Word justify spacing: NEVER stretch the last line of a paragraph, and respect
    // `do_not_expand_shift_return` for mandatory soft breaks.
    if cfg.align == LineAlign::Justify {
        for line in &mut lines {
            if line.is_last_line {
                continue;
            }
            if line.ended_by_mandatory_break && cfg.do_not_expand_shift_return {
                continue;
            }
            let slice = run.text[line.byte_start..line.byte_end].trim_end();
            let spaces = slice.chars().filter(|&c| c == ' ').count() as i64;
            let slack = max_w - line.width_emu.0;
            if spaces > 0 && slack > 0 {
                line.justify_extra_per_space_emu = Emu(slack / spaces);
            }
        }
    }

    lines
}

fn measure_slice_width_emu(run: &ShapedRun, byte_start: usize, byte_end: usize) -> i64 {
    run.glyphs
        .iter()
        .filter(|g| g.cluster_byte_offset >= byte_start && g.cluster_byte_offset < byte_end)
        .map(|g| g.x_advance_emu.0)
        .sum()
}
