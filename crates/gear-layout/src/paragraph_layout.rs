// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Paragraph Geometry, Indentation, Spacing, and Multi-Run Line Layout (§15–§18).

use gear_model_primitives::{Emu, StableNodeId, Twip};
use gear_typography::{FontDatabase, LineAlign, LineBreakConfig, TextDirection};
use gear_writer_model::{Paragraph, ParagraphAlign, WordStyleSheet};

use crate::inline_layout::{PreparedParagraphInlines, prepare_paragraph_inlines};
use crate::line_layout::{
    LineFragment, LineSpacingRule, aligned_line_x_offset, compute_line_box_metrics,
};

/// Immutable laid-out paragraph before page assignment (coordinates relative to paragraph origin).
#[derive(Clone, Debug)]
pub struct LaidOutParagraph {
    pub paragraph_id: StableNodeId,
    pub source_index: usize,
    pub space_before_emu: Emu,
    pub space_after_emu: Emu,
    pub indent_left_emu: Emu,
    pub indent_right_emu: Emu,
    pub indent_first_line_emu: Emu,
    pub total_lines_height_emu: Emu,
    pub keep_with_next: bool,
    pub keep_lines: bool,
    pub page_break_before: bool,
    pub widow_control: bool,
    pub has_inline_page_break: bool,
    pub footnote_refs: Vec<u32>,
    pub lines: Vec<LineFragment>,
    pub inlines: PreparedParagraphInlines,
}

impl LaidOutParagraph {
    pub fn total_box_height_emu(&self) -> Emu {
        Emu(self
            .space_before_emu
            .0
            .saturating_add(self.total_lines_height_emu.0)
            .saturating_add(self.space_after_emu.0))
    }
}

/// Lays out a single `Paragraph` within `available_width_emu` using `gear-typography`.
pub fn layout_paragraph(
    paragraph: &Paragraph,
    styles: &WordStyleSheet,
    font_db: &FontDatabase,
    available_width_emu: Emu,
    direction: TextDirection,
    default_tab_stop_emu: Emu,
) -> LaidOutParagraph {
    let p = &paragraph.props;
    let indent_left = p.indent_left.and_then(Twip::to_emu).unwrap_or(Emu::ZERO);
    let indent_right = p.indent_right.and_then(Twip::to_emu).unwrap_or(Emu::ZERO);
    let indent_first = if let Some(fl) = p.indent_first_line {
        fl.to_emu().unwrap_or(Emu::ZERO)
    } else if let Some(hg) = p.indent_hanging {
        Emu(-hg.to_emu().unwrap_or(Emu::ZERO).0)
    } else {
        Emu::ZERO
    };
    let space_before = p.space_before.and_then(Twip::to_emu).unwrap_or(Emu::ZERO);
    let space_after = p.space_after.and_then(Twip::to_emu).unwrap_or(Emu::ZERO);
    let line_rule = match p.line_spacing {
        Some(tw) if tw.0 > 0 => LineSpacingRule::Multiple240(tw.0 as u32),
        _ => LineSpacingRule::Single,
    };

    let align = match p.align.unwrap_or(ParagraphAlign::Left) {
        ParagraphAlign::Left => LineAlign::Left,
        ParagraphAlign::Center => LineAlign::Center,
        ParagraphAlign::Right => LineAlign::Right,
        ParagraphAlign::Justify => LineAlign::Justify,
        ParagraphAlign::Distribute => LineAlign::Distribute,
    };

    let content_width = Emu(available_width_emu
        .0
        .saturating_sub(indent_left.0)
        .saturating_sub(indent_right.0)
        .max(1));

    let inlines =
        prepare_paragraph_inlines(paragraph, styles, font_db, direction, default_tab_stop_emu);

    let broken = inlines.stream.break_into_lines(&LineBreakConfig {
        max_width_emu: content_width,
        align,
        direction,
        do_not_expand_shift_return: true,
    });

    let mut lines = Vec::with_capacity(broken.len());
    let mut y_cursor: i64 = 0;

    for (line_index, b) in broken.iter().enumerate() {
        let (h, baseline) = compute_line_box_metrics(
            &inlines.stream,
            b,
            inlines.default_line_height_emu,
            inlines.default_baseline_emu,
            line_rule,
        );
        let line_indent = if line_index == 0 {
            indent_left.0.saturating_add(indent_first.0)
        } else {
            indent_left.0
        };
        let line_avail = Emu(available_width_emu
            .0
            .saturating_sub(line_indent)
            .saturating_sub(indent_right.0)
            .max(1));
        let align_x = aligned_line_x_offset(line_avail, b.width_emu, align);

        lines.push(LineFragment {
            line_index,
            byte_start: b.byte_start,
            byte_end: b.byte_end,
            x_offset_emu: Emu(line_indent.saturating_add(align_x.0)),
            y_offset_emu: Emu(y_cursor),
            content_width_emu: b.width_emu,
            line_width_emu: line_avail,
            height_emu: h,
            baseline_emu: baseline,
            align,
            is_last_line: b.is_last_line,
            justify_extra_per_space_emu: b.justify_extra_per_space_emu,
        });
        y_cursor = y_cursor.saturating_add(h.0);
    }

    LaidOutParagraph {
        paragraph_id: paragraph.id,
        source_index: paragraph.source_index,
        space_before_emu: space_before,
        space_after_emu: space_after,
        indent_left_emu: indent_left,
        indent_right_emu: indent_right,
        indent_first_line_emu: indent_first,
        total_lines_height_emu: Emu(y_cursor),
        keep_with_next: p.keep_with_next.unwrap_or(false),
        keep_lines: p.keep_lines.unwrap_or(false),
        page_break_before: p.page_break_before.unwrap_or(false),
        widow_control: p.widow_control.unwrap_or(true),
        has_inline_page_break: inlines.has_page_break,
        footnote_refs: inlines.footnote_refs.clone(),
        lines,
        inlines,
    }
}
