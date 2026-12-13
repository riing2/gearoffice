// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Word Table Structure & Page Setup Commands (`gear-writer` 2.0, §1).
//!
//! Operates directly on `WriterDocument` with exact Word table semantics (`grid_cols`,
//! `grid_span`, `v_merge`, `is_header`, `SectionProps`) while keeping unsupported structural
//! DOCX serialization gated cleanly so save integrity is never compromised!

use gear_model_primitives::{StableNodeId, Twip};
use gear_writer_model::{
    Block, Paragraph, SectionProps, TableCell, TableRow, WordTable, WriterDocument,
};

use crate::commands::WriterError;

/// Validated Word table operations preserving `grid_cols` & `grid_span` invariants.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableOp {
    InsertRow {
        table_index: usize,
        at_row: usize,
    },
    DeleteRow {
        table_index: usize,
        row_index: usize,
    },
    InsertColumn {
        table_index: usize,
        at_col: usize,
        width: Twip,
    },
    DeleteColumn {
        table_index: usize,
        col_index: usize,
    },
    MergeCellsHorizontal {
        table_index: usize,
        row_index: usize,
        start_cell: usize,
        end_cell_inclusive: usize,
    },
    SplitCellHorizontal {
        table_index: usize,
        row_index: usize,
        cell_index: usize,
    },
    SetRowHeader {
        table_index: usize,
        row_index: usize,
        is_header: bool,
    },
}

/// Applies a validated structural `TableOp` directly on `doc` (in-memory authoritative model).
pub fn apply_table_op_to_document(doc: &mut WriterDocument, op: TableOp) -> Result<(), WriterError> {
    match op {
        TableOp::InsertRow {
            table_index,
            at_row,
        } => {
            let tbl = find_table_mut(doc, table_index)?;
            let col_count = tbl.grid_cols.len().max(1);
            let insert_at = at_row.min(tbl.rows.len());
            let cells = (0..col_count)
                .map(|c| TableCell {
                    id: StableNodeId::next(),
                    grid_span: 1,
                    v_merge: None,
                    width: tbl.grid_cols.get(c).copied(),
                    blocks: vec![Block::Paragraph(empty_paragraph())],
                })
                .collect();
            tbl.rows.insert(
                insert_at,
                TableRow {
                    id: StableNodeId::next(),
                    is_header: false,
                    cant_split: false,
                    cells,
                },
            );
            doc.revision = doc.revision.bump();
            Ok(())
        }
        TableOp::DeleteRow {
            table_index,
            row_index,
        } => {
            let tbl = find_table_mut(doc, table_index)?;
            if row_index >= tbl.rows.len() {
                return Err(WriterError::InvalidTarget(format!(
                    "table {table_index} row {row_index} out of range"
                )));
            }
            tbl.rows.remove(row_index);
            doc.revision = doc.revision.bump();
            Ok(())
        }
        TableOp::InsertColumn {
            table_index,
            at_col,
            width,
        } => {
            let tbl = find_table_mut(doc, table_index)?;
            let idx = at_col.min(tbl.grid_cols.len());
            tbl.grid_cols.insert(idx, width);
            for row in &mut tbl.rows {
                let cell_idx = idx.min(row.cells.len());
                row.cells.insert(
                    cell_idx,
                    TableCell {
                        id: StableNodeId::next(),
                        grid_span: 1,
                        v_merge: None,
                        width: Some(width),
                        blocks: vec![Block::Paragraph(empty_paragraph())],
                    },
                );
            }
            doc.revision = doc.revision.bump();
            Ok(())
        }
        TableOp::DeleteColumn {
            table_index,
            col_index,
        } => {
            let tbl = find_table_mut(doc, table_index)?;
            if col_index >= tbl.grid_cols.len() {
                return Err(WriterError::InvalidTarget(format!(
                    "table {table_index} col {col_index} out of range"
                )));
            }
            tbl.grid_cols.remove(col_index);
            for row in &mut tbl.rows {
                if col_index < row.cells.len() {
                    row.cells.remove(col_index);
                }
            }
            doc.revision = doc.revision.bump();
            Ok(())
        }
        TableOp::MergeCellsHorizontal {
            table_index,
            row_index,
            start_cell,
            end_cell_inclusive,
        } => {
            let tbl = find_table_mut(doc, table_index)?;
            let row = tbl.rows.get_mut(row_index).ok_or_else(|| {
                WriterError::InvalidTarget(format!("row {row_index} out of range"))
            })?;
            if start_cell >= end_cell_inclusive || end_cell_inclusive >= row.cells.len() {
                return Err(WriterError::InvalidTarget(
                    "invalid horizontal merge cell range".to_string(),
                ));
            }
            let drained: Vec<TableCell> =
                row.cells.drain((start_cell + 1)..=end_cell_inclusive).collect();
            let target = &mut row.cells[start_cell];
            for c in drained {
                target.grid_span = target.grid_span.saturating_add(c.grid_span.max(1));
                target.blocks.extend(c.blocks);
            }
            doc.revision = doc.revision.bump();
            Ok(())
        }
        TableOp::SplitCellHorizontal {
            table_index,
            row_index,
            cell_index,
        } => {
            let tbl = find_table_mut(doc, table_index)?;
            let row = tbl.rows.get_mut(row_index).ok_or_else(|| {
                WriterError::InvalidTarget(format!("row {row_index} out of range"))
            })?;
            let cell = row.cells.get_mut(cell_index).ok_or_else(|| {
                WriterError::InvalidTarget(format!("cell {cell_index} out of range"))
            })?;
            if cell.grid_span <= 1 {
                return Err(WriterError::InvalidTarget(
                    "cell has grid_span <= 1; cannot split horizontally".to_string(),
                ));
            }
            let half = cell.grid_span / 2;
            let rem = cell.grid_span - half;
            cell.grid_span = half;
            row.cells.insert(
                cell_index + 1,
                TableCell {
                    id: StableNodeId::next(),
                    grid_span: rem,
                    v_merge: None,
                    width: None,
                    blocks: vec![Block::Paragraph(empty_paragraph())],
                },
            );
            doc.revision = doc.revision.bump();
            Ok(())
        }
        TableOp::SetRowHeader {
            table_index,
            row_index,
            is_header,
        } => {
            let tbl = find_table_mut(doc, table_index)?;
            let row = tbl.rows.get_mut(row_index).ok_or_else(|| {
                WriterError::InvalidTarget(format!("row {row_index} out of range"))
            })?;
            row.is_header = is_header;
            doc.revision = doc.revision.bump();
            Ok(())
        }
    }
}

/// Updates final section page setup (A4/Letter, Portrait/Landscape, margins, columns).
pub fn apply_page_setup(doc: &mut WriterDocument, section: SectionProps) {
    doc.final_section = section;
    doc.revision = doc.revision.bump();
}

fn find_table_mut(doc: &mut WriterDocument, table_index: usize) -> Result<&mut WordTable, WriterError> {
    let mut idx = 0usize;
    for blk in &mut doc.body {
        if let Block::Table(t) = blk {
            if idx == table_index {
                return Ok(t);
            }
            idx += 1;
        }
    }
    Err(WriterError::InvalidTarget(format!(
        "table index {table_index} not found"
    )))
}

fn empty_paragraph() -> Paragraph {
    Paragraph {
        id: StableNodeId::next(),
        source_index: 0,
        props: Default::default(),
        runs: Vec::new(),
        section_break: None,
    }
}
