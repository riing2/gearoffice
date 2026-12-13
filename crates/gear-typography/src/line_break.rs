// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Paragraph-Level Multi-Run Line Breaking & O(1) Prefix-Sum Measurement 1.1 (§10, §11, §19).
//!
//! Performance & Accuracy Guarantees:
//! - Uses precomputed cluster advance prefix sums (`O(N)` build, `O(1)` range query) —
//!   eliminating `O(N^2)` glyph scanning on long paragraphs!
//! - Supports paragraph-level inline streams (`ParagraphInlineStream`) mixing multiple fonts,
//!   sizes, styles, hyperlinks, tabs, and inline drawings seamlessly across run boundaries!
//! - Uses Unicode UAX #14 (`unicode-linebreak`) respecting NBSP, nonbreaking hyphen, soft hyphen,
//!   explicit breaks, and Word justify/distribute rules (NEVER stretching the last line!).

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

/// One laid-out visual line slice over a paragraph's unified text stream.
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

/// O(1) range-width prefix-sum table indexed by UTF-8 byte offset (`prefix_emu.len() == text.len() + 1`).
pub struct ByteAdvancePrefix {
    prefix_emu: Vec<i64>,
}

impl ByteAdvancePrefix {
    pub fn from_shaped_run(run: &ShapedRun) -> Self {
        let len = run.text.len();
        let mut per_byte = vec![0i64; len];
        for g in &run.glyphs {
            if g.cluster_byte_offset < len {
                per_byte[g.cluster_byte_offset] =
                    per_byte[g.cluster_byte_offset].saturating_add(g.x_advance_emu.0);
            }
        }
        Self::from_per_byte_advances(&per_byte)
    }

    pub fn from_per_byte_advances(per_byte: &[i64]) -> Self {
        let mut prefix_emu = Vec::with_capacity(per_byte.len() + 1);
        let mut acc = 0i64;
        prefix_emu.push(0);
        for &adv in per_byte {
            acc = acc.saturating_add(adv);
            prefix_emu.push(acc);
        }
        Self { prefix_emu }
    }

    /// Exact width in EMU for UTF-8 byte range `[byte_start..byte_end)` in O(1) time!
    #[inline]
    pub fn width_emu(&self, byte_start: usize, byte_end: usize) -> i64 {
        let s = byte_start.min(self.prefix_emu.len().saturating_sub(1));
        let e = byte_end.min(self.prefix_emu.len().saturating_sub(1));
        if e <= s {
            0
        } else {
            self.prefix_emu[e].saturating_sub(self.prefix_emu[s])
        }
    }
}

/// An inline element inside a multi-run paragraph stream (§10).
#[derive(Clone, Debug)]
pub enum InlineStreamItem {
    TextRun {
        run_index: usize,
        byte_start: usize,
        byte_end: usize,
        shaped: ShapedRun,
    },
    Tab {
        run_index: usize,
        byte_offset: usize,
        advance_emu: Emu,
    },
    InlineObject {
        run_index: usize,
        byte_offset: usize,
        width_emu: Emu,
        height_emu: Emu,
    },
    ExplicitBreak {
        run_index: usize,
        byte_offset: usize,
    },
}

/// Unified paragraph-level inline stream combining mixed-font runs, tabs, inline drawings, and breaks.
#[derive(Clone, Debug, Default)]
pub struct ParagraphInlineStream {
    pub full_text: String,
    pub items: Vec<InlineStreamItem>,
    per_byte_advances: Vec<i64>,
}

impl ParagraphInlineStream {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_shaped_run(&mut self, run_index: usize, shaped: ShapedRun) {
        let byte_start = self.full_text.len();
        let seg_len = shaped.text.len();
        self.full_text.push_str(&shaped.text);
        self.per_byte_advances.resize(self.full_text.len(), 0);
        for g in &shaped.glyphs {
            let abs = byte_start + g.cluster_byte_offset;
            if abs < self.per_byte_advances.len() {
                self.per_byte_advances[abs] =
                    self.per_byte_advances[abs].saturating_add(g.x_advance_emu.0);
            }
        }
        self.items.push(InlineStreamItem::TextRun {
            run_index,
            byte_start,
            byte_end: byte_start + seg_len,
            shaped,
        });
    }

    pub fn push_tab(&mut self, run_index: usize, advance_emu: Emu) {
        let off = self.full_text.len();
        self.full_text.push('\t');
        self.per_byte_advances.push(advance_emu.0);
        self.items.push(InlineStreamItem::Tab {
            run_index,
            byte_offset: off,
            advance_emu,
        });
    }

    pub fn push_inline_object(&mut self, run_index: usize, width_emu: Emu, height_emu: Emu) {
        let off = self.full_text.len();
        // U+FFFC Object Replacement Character gives UAX #14 standard inline-object break rules!
        self.full_text.push('\u{FFFC}');
        let utf8_len = '\u{FFFC}'.len_utf8();
        self.per_byte_advances.push(width_emu.0);
        for _ in 1..utf8_len {
            self.per_byte_advances.push(0);
        }
        self.items.push(InlineStreamItem::InlineObject {
            run_index,
            byte_offset: off,
            width_emu,
            height_emu,
        });
    }

    pub fn push_explicit_break(&mut self, run_index: usize) {
        let off = self.full_text.len();
        self.full_text.push('\n');
        self.per_byte_advances.push(0);
        self.items.push(InlineStreamItem::ExplicitBreak {
            run_index,
            byte_offset: off,
        });
    }

    /// Breaks the entire multi-run paragraph into visual lines in O(N) time using prefix sums!
    pub fn break_into_lines(&self, cfg: &LineBreakConfig) -> Vec<BrokenLine> {
        let prefix = ByteAdvancePrefix::from_per_byte_advances(&self.per_byte_advances);
        break_text_with_prefix(&self.full_text, &prefix, cfg)
    }
}

/// Finds all Unicode UAX #14 line-break opportunities in `text`, respecting nonbreaking characters
/// and optional soft hyphenation points (`U+00AD`).
pub fn find_break_opportunities(text: &str) -> Vec<BreakOpportunity> {
    let mut out = Vec::new();
    for (byte_offset, kind) in linebreaks(text) {
        if byte_offset == 0 {
            continue;
        }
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

/// Breaks a single shaped run into visual lines in O(N) time via [`ByteAdvancePrefix`].
pub fn break_shaped_run_into_lines(run: &ShapedRun, cfg: &LineBreakConfig) -> Vec<BrokenLine> {
    let prefix = ByteAdvancePrefix::from_shaped_run(run);
    break_text_with_prefix(&run.text, &prefix, cfg)
}

fn break_text_with_prefix(
    text: &str,
    prefix: &ByteAdvancePrefix,
    cfg: &LineBreakConfig,
) -> Vec<BrokenLine> {
    if text.is_empty() {
        return vec![BrokenLine {
            byte_start: 0,
            byte_end: 0,
            width_emu: Emu::ZERO,
            is_last_line: true,
            ended_by_mandatory_break: false,
            justify_extra_per_space_emu: Emu::ZERO,
        }];
    }

    let opportunities = find_break_opportunities(text);
    let max_w = cfg.max_width_emu.0.max(1);

    let mut lines: Vec<BrokenLine> = Vec::new();
    let mut line_start = 0usize;
    let mut last_fit_break: Option<BreakOpportunity> = None;

    for opp in opportunities {
        if opp.byte_offset <= line_start {
            continue;
        }
        let seg_width = prefix.width_emu(line_start, opp.byte_offset);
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
                let prev_w = prefix.width_emu(line_start, prev.byte_offset);
                lines.push(BrokenLine {
                    byte_start: line_start,
                    byte_end: prev.byte_offset,
                    width_emu: Emu(prev_w),
                    is_last_line: false,
                    ended_by_mandatory_break: false,
                    justify_extra_per_space_emu: Emu::ZERO,
                });
                line_start = prev.byte_offset;
                let rem_w = prefix.width_emu(line_start, opp.byte_offset);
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
            let prev_w = prefix.width_emu(line_start, prev.byte_offset);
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

    if line_start < text.len() {
        let w = prefix.width_emu(line_start, text.len());
        lines.push(BrokenLine {
            byte_start: line_start,
            byte_end: text.len(),
            width_emu: Emu(w),
            is_last_line: true,
            ended_by_mandatory_break: false,
            justify_extra_per_space_emu: Emu::ZERO,
        });
    }

    if let Some(last) = lines.last_mut() {
        last.is_last_line = true;
    }

    // Apply Word justify / distribute spacing semantics:
    // - Justify: NEVER stretches the last line or Shift+Enter line (when do_not_expand_shift_return).
    // - Distribute: distributes slack across all grapheme/word gaps including the last line.
    if matches!(cfg.align, LineAlign::Justify | LineAlign::Distribute) {
        for line in &mut lines {
            if cfg.align == LineAlign::Justify {
                if line.is_last_line {
                    continue;
                }
                if line.ended_by_mandatory_break && cfg.do_not_expand_shift_return {
                    continue;
                }
            }
            let slice = text[line.byte_start..line.byte_end].trim_end();
            let gaps = if cfg.align == LineAlign::Distribute {
                slice.chars().count().saturating_sub(1) as i64
            } else {
                slice.chars().filter(|&c| c == ' ').count() as i64
            };
            let slack = max_w - line.width_emu.0;
            if gaps > 0 && slack > 0 {
                line.justify_extra_per_space_emu = Emu(slack / gaps);
            }
        }
    }

    lines
}
