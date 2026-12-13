// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Word Table Geometry & Pagination Foundation (`gear-layout` 1.0, §23, §24).
//!
//! Uses true WordprocessingML table semantics (`tblGrid`, preferred widths, `gridSpan`, `vMerge`,
//! cell margins, nested tables, `cantSplit`, `tblHeader` repeated headers) — NEVER forcing Word
//! tables into a uniform spreadsheet grid and NEVER duplicating source rows for repeated headers!

use gear_model_primitives::{Emu, RectEmu, StableNodeId, Twip};
use gear_typography::{FontDatabase, TextDirection};
use gear_writer_model::{Block, VerticalMerge, WordStyleSheet, WordTable};

use crate::paragraph_layout::{LaidOutParagraph, layout_paragraph};

/// Default Word cell margins (`108` twips left/right ≈ 0.075 in, `0` top/bottom).
const DEFAULT_CELL_MARGIN_LR_EMU: i64 = 108 * 635;
const DEFAULT_CELL_MARGIN_TB_EMU: i64 = 20 * 635;

#[derive(Clone, Debug)]
pub struct LaidOutTableCell {
    pub cell_id: StableNodeId,
    pub grid_col_start: usize,
    pub grid_span: u16,
    pub v_merge: Option<VerticalMerge>,
    pub rect_emu: RectEmu,
    pub paragraphs: Vec<LaidOutParagraph>,
    pub nested_tables: Vec<LaidOutTable>,
}

#[derive(Clone, Debug)]
pub struct LaidOutTableRow {
    pub row_id: StableNodeId,
    pub source_row_index: usize,
    pub is_header: bool,
    pub cant_split: bool,
    pub y_offset_emu: Emu,
    pub height_emu: Emu,
    pub cells: Vec<LaidOutTableCell>,
}

#[derive(Clone, Debug)]
pub struct LaidOutTable {
    pub table_id: StableNodeId,
    pub grid_col_widths_emu: Vec<Emu>,
    pub total_width_emu: Emu,
    pub total_height_emu: Emu,
    pub rows: Vec<LaidOutTableRow>,
}

/// Page-placed fragment of a `LaidOutTable` (repeated header rows reference source header rows
/// via `repeated_header_indices` without duplicating source model rows!).
#[derive(Clone, Debug)]
pub struct TableFragment {
    pub table_id: StableNodeId,
    pub rect_emu: RectEmu,
    pub repeated_header_row_indices: Vec<usize>,
    pub row_start: usize,
    pub row_end: usize,
    pub is_continuation: bool,
}

/// Lays out a `WordTable` (including nested tables) inside `available_width_emu`.
pub fn layout_table(
    table: &WordTable,
    styles: &WordStyleSheet,
    font_db: &FontDatabase,
    available_width_emu: Emu,
    direction: TextDirection,
    default_tab_stop_emu: Emu,
) -> LaidOutTable {
    // 1. Resolve column grid widths from `tblGrid` or infer from max row column span.
    let col_count = table
        .grid_cols
        .len()
        .max(
            table
                .rows
                .iter()
                .map(|r| r.cells.iter().map(|c| c.grid_span.max(1) as usize).sum())
                .max()
                .unwrap_or(1),
        )
        .max(1);

    let grid_col_widths_emu: Vec<Emu> = if !table.grid_cols.is_empty() {
        table
            .grid_cols
            .iter()
            .map(|tw| tw.to_emu().unwrap_or(Emu(available_width_emu.0 / col_count as i64)).max(Emu(635)))
            .collect()
    } else {
        let eq = (available_width_emu.0 / col_count as i64).max(635);
        vec![Emu(eq); col_count]
    };

    let total_width_emu = Emu(grid_col_widths_emu.iter().map(|w| w.0).sum());
    let mut rows = Vec::with_capacity(table.rows.len());
    let mut y_cursor: i64 = 0;

    for (source_row_index, row) in table.rows.iter().enumerate() {
        let mut laid_cells = Vec::with_capacity(row.cells.len());
        let mut col_cursor = 0usize;
        let mut x_cursor: i64 = 0;
        let mut row_h: i64 = Twip(240).to_emu().unwrap_or(Emu(152_400)).0; // min ~12pt row

        for cell in &row.cells {
            let span = cell.grid_span.max(1) as usize;
            let cell_w: i64 = if let Some(pref_w) = cell.width.and_then(Twip::to_emu) {
                pref_w.0.max(635)
            } else {
                let end = (col_cursor + span).min(grid_col_widths_emu.len());
                grid_col_widths_emu[col_cursor..end]
                    .iter()
                    .map(|w| w.0)
                    .sum::<i64>()
                    .max(635)
            };
            let inner_w = Emu((cell_w - 2 * DEFAULT_CELL_MARGIN_LR_EMU).max(635));

            let mut paragraphs = Vec::new();
            let mut nested_tables = Vec::new();
            let mut cell_content_h: i64 = 2 * DEFAULT_CELL_MARGIN_TB_EMU;

            for blk in &cell.blocks {
                match blk {
                    Block::Paragraph(p) => {
                        let lp = layout_paragraph(
                            p,
                            styles,
                            font_db,
                            inner_w,
                            direction,
                            default_tab_stop_emu,
                        );
                        cell_content_h = cell_content_h.saturating_add(lp.total_box_height_emu().0);
                        paragraphs.push(lp);
                    }
                    Block::Table(nested) => {
                        let lt = layout_table(
                            nested,
                            styles,
                            font_db,
                            inner_w,
                            direction,
                            default_tab_stop_emu,
                        );
                        cell_content_h = cell_content_h.saturating_add(lt.total_height_emu.0);
                        nested_tables.push(lt);
                    }
                    Block::PreservedUnknown(_) => {}
                }
            }

            if cell.v_merge != Some(VerticalMerge::Continue) {
                row_h = row_h.max(cell_content_h);
            }

            laid_cells.push(LaidOutTableCell {
                cell_id: cell.id,
                grid_col_start: col_cursor,
                grid_span: cell.grid_span.max(1),
                v_merge: cell.v_merge,
                rect_emu: RectEmu {
                    x: Emu(x_cursor),
                    y: Emu(0),
                    width: Emu(cell_w),
                    height: Emu(cell_content_h),
                },
                paragraphs,
                nested_tables,
            });
            col_cursor += span;
            x_cursor = x_cursor.saturating_add(cell_w);
        }

        // Normalize all cell heights in this row to `row_h`.
        for c in &mut laid_cells {
            c.rect_emu.height = Emu(row_h);
        }

        rows.push(LaidOutTableRow {
            row_id: row.id,
            source_row_index,
            is_header: row.is_header,
            cant_split: row.cant_split,
            y_offset_emu: Emu(y_cursor),
            height_emu: Emu(row_h),
            cells: laid_cells,
        });
        y_cursor = y_cursor.saturating_add(row_h);
    }

    LaidOutTable {
        table_id: table.id,
        grid_col_widths_emu,
        total_width_emu,
        total_height_emu: Emu(y_cursor),
        rows,
    }
}
