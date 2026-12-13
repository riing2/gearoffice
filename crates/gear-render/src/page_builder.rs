// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Single-Source Page Display List Builder (`gear-render` 1.0, §9, §12).
//!
//! Translates `gear_layout::PageSnapshot` + `gear_typography::ShapedRun` directly into
//! `PageDisplayList` commands using the EXACT shaped glyph positions computed during layout
//! (ZERO re-shaping in the renderer!).

use gear_layout::{CaretGeometry, LayoutSnapshot};
use gear_model_primitives::{Emu, RectEmu, RgbColor};
use gear_typography::InlineStreamItem;

use crate::display_list::{
    PageDisplayList, PageInteractionOverlay, PositionedGlyph, RenderCommand,
};

/// Builds a neutral, platform-independent `PageDisplayList` for `page_index` directly from `snapshot`.
pub fn build_page_display_list(
    snapshot: &LayoutSnapshot,
    page_index: usize,
) -> Option<PageDisplayList> {
    let page = snapshot.pages.get(page_index)?;
    let mut commands = Vec::with_capacity(page.paragraphs.len() * 4 + 8);

    // 1. Page paper background
    let page_rect = RectEmu {
        x: Emu::ZERO,
        y: Emu::ZERO,
        width: page.geometry.page_size.width,
        height: page.geometry.page_size.height,
    };
    commands.push(RenderCommand::DrawRectangle {
        source_node: None,
        rect_emu: page_rect,
        fill_color: RgbColor::WHITE,
        alpha_u8: 255,
    });

    // 2. Clip to printable content area (prevents overflow outside page bounds)
    commands.push(RenderCommand::PushClip {
        rect_emu: page_rect,
    });

    // 3. Paragraphs: emit exact shaped glyph runs directly from `LaidOutParagraph::inlines`
    for pf in &page.paragraphs {
        let Some(lp) = snapshot.paragraphs_by_id.get(&pf.paragraph_id) else {
            continue;
        };
        for line in &pf.lines {
            let line_origin_x = pf.rect_emu.x.0.saturating_add(line.x_offset_emu.0);
            let line_baseline_y = pf
                .rect_emu
                .y
                .0
                .saturating_add(line.y_offset_emu.0)
                .saturating_add(line.baseline_emu.0);

            let mut pen_x = line_origin_x;
            for item in &lp.inlines.stream.items {
                match item {
                    InlineStreamItem::TextRun {
                        byte_start,
                        byte_end,
                        shaped,
                        ..
                    } => {
                        if *byte_end <= line.byte_start || *byte_start >= line.byte_end {
                            continue;
                        }
                        let mut positioned = Vec::new();
                        let mut active_face = None;

                        for g in &shaped.glyphs {
                            let abs_byte = byte_start.saturating_add(g.cluster_byte_offset);
                            if abs_byte < line.byte_start || abs_byte >= line.byte_end {
                                continue;
                            }
                            if active_face.is_none() {
                                active_face = Some(g.face_id);
                            }
                            // Apply justify extra space on space glyphs when line is justified.
                            let is_space = lp
                                .inlines
                                .stream
                                .full_text
                                .as_bytes()
                                .get(abs_byte)
                                .copied()
                                == Some(b' ');
                            let adv = if is_space && line.justify_extra_per_space_emu.0 > 0 {
                                g.x_advance_emu
                                    .0
                                    .saturating_add(line.justify_extra_per_space_emu.0)
                            } else {
                                g.x_advance_emu.0
                            };
                            positioned.push(PositionedGlyph {
                                glyph_id: g.glyph_id,
                                cluster_byte_offset: abs_byte,
                                x_emu: Emu(pen_x.saturating_add(g.x_offset_emu.0)),
                                y_emu: Emu(line_baseline_y.saturating_sub(g.y_offset_emu.0)),
                                advance_emu: Emu(adv),
                                is_missing: g.is_missing,
                            });
                            pen_x = pen_x.saturating_add(adv);
                        }

                        if let Some(face_id) = active_face {
                            if !positioned.is_empty() {
                                commands.push(RenderCommand::DrawGlyphRun {
                                    source_node: pf.paragraph_id,
                                    face_id,
                                    font_size: shaped.font_size,
                                    direction: shaped.direction,
                                    color: RgbColor::BLACK,
                                    baseline_y_emu: Emu(line_baseline_y),
                                    glyphs: positioned,
                                });
                            }
                        }
                    }
                    InlineStreamItem::Tab {
                        byte_offset,
                        advance_emu,
                        ..
                    } => {
                        if *byte_offset >= line.byte_start && *byte_offset < line.byte_end {
                            pen_x = pen_x.saturating_add(advance_emu.0);
                        }
                    }
                    InlineStreamItem::InlineObject {
                        byte_offset,
                        width_emu,
                        height_emu,
                        ..
                    } => {
                        if *byte_offset >= line.byte_start && *byte_offset < line.byte_end {
                            commands.push(RenderCommand::DrawRectangle {
                                source_node: Some(pf.paragraph_id),
                                rect_emu: RectEmu {
                                    x: Emu(pen_x),
                                    y: Emu(line_baseline_y.saturating_sub(height_emu.0)),
                                    width: *width_emu,
                                    height: *height_emu,
                                },
                                fill_color: RgbColor(0xE2E8F0),
                                alpha_u8: 255,
                            });
                            pen_x = pen_x.saturating_add(width_emu.0);
                        }
                    }
                    InlineStreamItem::ExplicitBreak { .. } => {}
                }
            }
        }
    }

    // 4. Tables: cell borders + table cell paragraphs
    for tf in &page.tables {
        let Some(lt) = snapshot.tables_by_id.get(&tf.table_id) else {
            continue;
        };
        let mut row_y = tf.rect_emu.y.0;
        let row_indices = tf
            .repeated_header_row_indices
            .iter()
            .copied()
            .chain(tf.row_start..tf.row_end);
        for r_idx in row_indices {
            let Some(row) = lt.rows.get(r_idx) else {
                continue;
            };
            for cell in &row.cells {
                let cx0 = tf.rect_emu.x.0.saturating_add(cell.rect_emu.x.0);
                let cx1 = cx0.saturating_add(cell.rect_emu.width.0);
                let cy0 = row_y;
                let cy1 = row_y.saturating_add(row.height_emu.0);
                let border_color = RgbColor(0xCBD5E1);
                let bw = Emu(6_350); // 0.5pt border
                commands.push(RenderCommand::DrawBorder {
                    source_node: Some(cell.cell_id),
                    x0_emu: Emu(cx0),
                    y0_emu: Emu(cy0),
                    x1_emu: Emu(cx1),
                    y1_emu: Emu(cy0),
                    thickness_emu: bw,
                    color: border_color,
                });
                commands.push(RenderCommand::DrawBorder {
                    source_node: Some(cell.cell_id),
                    x0_emu: Emu(cx0),
                    y0_emu: Emu(cy1),
                    x1_emu: Emu(cx1),
                    y1_emu: Emu(cy1),
                    thickness_emu: bw,
                    color: border_color,
                });
                commands.push(RenderCommand::DrawBorder {
                    source_node: Some(cell.cell_id),
                    x0_emu: Emu(cx0),
                    y0_emu: Emu(cy0),
                    x1_emu: Emu(cx0),
                    y1_emu: Emu(cy1),
                    thickness_emu: bw,
                    color: border_color,
                });
                commands.push(RenderCommand::DrawBorder {
                    source_node: Some(cell.cell_id),
                    x0_emu: Emu(cx1),
                    y0_emu: Emu(cy0),
                    x1_emu: Emu(cx1),
                    y1_emu: Emu(cy1),
                    thickness_emu: bw,
                    color: border_color,
                });
            }
            row_y = row_y.saturating_add(row.height_emu.0);
        }
    }

    commands.push(RenderCommand::PopClip);

    let mut list = PageDisplayList {
        document_id: snapshot.document_id,
        document_revision: snapshot.revision,
        page_index,
        page_number: page.page_number,
        page_revision: page.page_revision,
        page_width_emu: page.geometry.page_size.width,
        page_height_emu: page.geometry.page_size.height,
        commands,
        estimated_bytes: 0,
    };
    list.recompute_estimated_bytes();
    Some(list)
}

/// Builds a lightweight caret + selection overlay for `page_index` WITHOUT touching `PageDisplayList`!
pub fn build_interaction_overlay(
    page_index: usize,
    caret: Option<CaretGeometry>,
    selection_rects: &[(usize, RectEmu)],
) -> PageInteractionOverlay {
    let mut commands = Vec::new();
    for &(pidx, rect) in selection_rects {
        if pidx == page_index {
            commands.push(RenderCommand::SelectionHighlight {
                rect_emu: rect,
                color: RgbColor(0x3B82F6),
                alpha_u8: 72,
            });
        }
    }
    if let Some(c) = caret {
        if c.page_index == page_index {
            commands.push(RenderCommand::Caret {
                rect_emu: c.rect_emu,
                color: RgbColor(0x14243D),
            });
        }
    }
    PageInteractionOverlay {
        page_index,
        commands,
    }
}
