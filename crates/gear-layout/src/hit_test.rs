// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Hit-Testing, Caret Geometry, and Selection Rectangles (`gear-layout` 1.0, §28).
//!
//! Strictly maps visual page coordinates (EMU) to `(StableNodeId, utf8_byte_offset)` using
//! grapheme-safe `gear-typography` boundaries — NEVER confusing glyph index with source text index!

use gear_model_primitives::{Emu, RectEmu, StableNodeId};
use gear_typography::{InlineStreamItem, caret_position_emu, hit_test_x_emu};

use crate::document_layout::LayoutSnapshot;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextPosition {
    pub page_index: usize,
    pub paragraph_id: StableNodeId,
    pub byte_offset: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaretGeometry {
    pub page_index: usize,
    pub rect_emu: RectEmu,
}

/// Maps a point `(x_emu, y_emu)` on `page_index` to the nearest grapheme-safe [`TextPosition`].
pub fn hit_test_page(
    snapshot: &LayoutSnapshot,
    page_index: usize,
    x_emu: Emu,
    y_emu: Emu,
) -> Option<TextPosition> {
    let page = snapshot.pages.get(page_index)?;
    let mut best_para = None;
    let mut best_dist = i64::MAX;

    for pf in &page.paragraphs {
        let top = pf.rect_emu.y.0;
        let bot = top.saturating_add(pf.rect_emu.height.0);
        let dist = if y_emu.0 < top {
            top - y_emu.0
        } else if y_emu.0 > bot {
            y_emu.0 - bot
        } else {
            0
        };
        if dist < best_dist {
            best_dist = dist;
            best_para = Some(pf);
        }
    }

    let pf = best_para?;
    let rel_y = y_emu.0.saturating_sub(pf.rect_emu.y.0);
    let line = pf
        .lines
        .iter()
        .min_by_key(|l| {
            let ltop = l.y_offset_emu.0;
            let lbot = ltop.saturating_add(l.height_emu.0);
            if rel_y < ltop {
                ltop - rel_y
            } else if rel_y > lbot {
                rel_y - lbot
            } else {
                0
            }
        })?;

    let rel_x = x_emu
        .0
        .saturating_sub(pf.rect_emu.x.0)
        .saturating_sub(line.x_offset_emu.0);

    // Resolve exact grapheme boundary inside the matching shaped run of this line.
    let mut byte_offset = line.byte_start;
    if let Some(lp) = snapshot.paragraphs_by_id.get(&pf.paragraph_id) {
        let mut x_acc = 0i64;
        for item in &lp.inlines.stream.items {
            if let InlineStreamItem::TextRun {
                byte_start,
                byte_end,
                shaped,
                ..
            } = item
            {
                if *byte_end <= line.byte_start || *byte_start >= line.byte_end {
                    continue;
                }
                let run_w = shaped.total_advance_emu.0;
                if rel_x <= x_acc.saturating_add(run_w) {
                    let hit = hit_test_x_emu(shaped, Emu((rel_x - x_acc).max(0)));
                    byte_offset = (*byte_start + hit.byte_offset).clamp(line.byte_start, line.byte_end);
                    break;
                }
                x_acc = x_acc.saturating_add(run_w);
                byte_offset = (*byte_end).min(line.byte_end);
            }
        }
    }

    Some(TextPosition {
        page_index,
        paragraph_id: pf.paragraph_id,
        byte_offset,
    })
}

/// Computes exact caret rectangle in page EMU coordinates for `pos`.
pub fn caret_geometry(snapshot: &LayoutSnapshot, pos: TextPosition) -> Option<CaretGeometry> {
    let page = snapshot.pages.get(pos.page_index)?;
    let pf = page
        .paragraphs
        .iter()
        .find(|p| p.paragraph_id == pos.paragraph_id)?;
    let line = pf
        .lines
        .iter()
        .find(|l| pos.byte_offset >= l.byte_start && pos.byte_offset <= l.byte_end)
        .or_else(|| pf.lines.last())?;

    let mut caret_x = pf.rect_emu.x.0.saturating_add(line.x_offset_emu.0);
    if let Some(lp) = snapshot.paragraphs_by_id.get(&pf.paragraph_id) {
        for item in &lp.inlines.stream.items {
            if let InlineStreamItem::TextRun {
                byte_start,
                byte_end,
                shaped,
                ..
            } = item
            {
                if *byte_end <= line.byte_start || *byte_start >= line.byte_end {
                    continue;
                }
                if pos.byte_offset <= *byte_end {
                    let local_off = pos.byte_offset.saturating_sub(*byte_start);
                    caret_x = caret_x.saturating_add(caret_position_emu(shaped, local_off).0);
                    break;
                }
                caret_x = caret_x.saturating_add(shaped.total_advance_emu.0);
            }
        }
    }

    Some(CaretGeometry {
        page_index: pos.page_index,
        rect_emu: RectEmu {
            x: Emu(caret_x),
            y: Emu(pf.rect_emu.y.0.saturating_add(line.y_offset_emu.0)),
            width: Emu(12_700), // 1pt caret width
            height: line.height_emu,
        },
    })
}

/// Computes selection highlight rectangles (in page EMU) for a byte range within one paragraph.
pub fn selection_rects_for_paragraph(
    snapshot: &LayoutSnapshot,
    paragraph_id: StableNodeId,
    start_byte: usize,
    end_byte: usize,
) -> Vec<(usize, RectEmu)> {
    let (s, e) = if start_byte <= end_byte {
        (start_byte, end_byte)
    } else {
        (end_byte, start_byte)
    };
    let mut rects = Vec::new();
    for &page_idx in snapshot.pages_for_node(paragraph_id) {
        let Some(page) = snapshot.pages.get(page_idx) else {
            continue;
        };
        for pf in page
            .paragraphs
            .iter()
            .filter(|p| p.paragraph_id == paragraph_id)
        {
            for line in &pf.lines {
                if line.byte_end <= s || line.byte_start >= e {
                    continue;
                }
                let seg_s = s.max(line.byte_start);
                let seg_e = e.min(line.byte_end);
                let c0 = caret_geometry(
                    snapshot,
                    TextPosition {
                        page_index: page_idx,
                        paragraph_id,
                        byte_offset: seg_s,
                    },
                );
                let c1 = caret_geometry(
                    snapshot,
                    TextPosition {
                        page_index: page_idx,
                        paragraph_id,
                        byte_offset: seg_e,
                    },
                );
                if let (Some(a), Some(b)) = (c0, c1) {
                    let x0 = a.rect_emu.x.0.min(b.rect_emu.x.0);
                    let w = (b.rect_emu.x.0 - a.rect_emu.x.0).abs().max(12_700);
                    rects.push((
                        page_idx,
                        RectEmu {
                            x: Emu(x0),
                            y: Emu(pf.rect_emu.y.0.saturating_add(line.y_offset_emu.0)),
                            width: Emu(w),
                            height: line.height_emu,
                        },
                    ));
                }
            }
        }
    }
    rects
}
