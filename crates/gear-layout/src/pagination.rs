// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Resumable Multi-Column Flow Pagination Engine (`gear-layout` 1.1, §1, §4, §6).
//!
//! Features:
//! - OOXML initial section selection (`section_props_for_block`).
//! - Multi-column flow (`0..column_count`) + continuous section break adoption on the same page.
//! - Keep-with-next lookahead, keep-lines-together, widow/orphan control, explicit inline breaks.
//! - Page-aware footnote area reservation on referencing pages.
//! - Resumable progressive pagination via `PaginationCursor` & `PageState`.

use gear_model_primitives::{Emu, RectEmu, StableNodeId};
use gear_typography::{FontDatabase, TextDirection};
use gear_writer_model::{Block, SectionProps, WriterDocument};

use crate::floating_layout::FloatingObjectPlacement;
use crate::footnote_layout::PageFootnoteArea;
use crate::geometry::PageGeometry;
use crate::header_footer::{HeaderFooterLayout, PageFieldValue, build_header_footer_layout};
use crate::line_layout::LineFragment;
use crate::paragraph_layout::{LaidOutParagraph, layout_paragraph};
use crate::section_layout::{page_geometry_from_section, pages_to_advance_for_section_break};
use crate::table_layout::{LaidOutTable, TableFragment, layout_table};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageState {
    Pending,
    Ready,
    Invalidated,
    Failed,
}

#[derive(Clone, Debug)]
pub struct ParagraphFragment {
    pub paragraph_id: StableNodeId,
    pub source_index: usize,
    pub rect_emu: RectEmu,
    pub column_index: u16,
    pub line_start: usize,
    pub line_end: usize,
    pub lines: Vec<LineFragment>,
}

/// Exact resumable pagination continuation cursor at the start of a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaginationCursor {
    pub next_block_index: usize,
    pub section_index: usize,
    pub page_number: u32,
    pub is_first_page_of_section: bool,
    pub prev_space_after_emu: i64,
}

/// Immutable layout snapshot of one physical page.
#[derive(Clone, Debug)]
pub struct PageSnapshot {
    pub page_number: u32,
    pub page_revision: u64,
    pub state: PageState,
    pub section_index: usize,
    pub geometry: PageGeometry,
    pub header_footer: HeaderFooterLayout,
    pub paragraphs: Vec<ParagraphFragment>,
    pub tables: Vec<TableFragment>,
    pub floating_objects: Vec<FloatingObjectPlacement>,
    pub footnotes: PageFootnoteArea,
    pub start_cursor: PaginationCursor,
}

impl PageSnapshot {
    pub fn estimated_memory_bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.paragraphs.len() * std::mem::size_of::<ParagraphFragment>()
            + self
                .paragraphs
                .iter()
                .map(|p| p.lines.len() * std::mem::size_of::<LineFragment>())
                .sum::<usize>()
            + self.tables.len() * std::mem::size_of::<TableFragment>()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PaginationOptions {
    pub max_pages: Option<u32>,
    pub mirror_margins: bool,
    pub default_tab_stop_emu: Emu,
}

impl Default for PaginationOptions {
    fn default() -> Self {
        Self {
            max_pages: None,
            mirror_margins: false,
            default_tab_stop_emu: Emu(457_200),
        }
    }
}

pub struct PaginationOutput {
    pub pages: Vec<PageSnapshot>,
    pub is_complete: bool,
    pub resume_cursor: Option<PaginationCursor>,
    pub laid_out_paragraphs: Vec<LaidOutParagraph>,
    pub laid_out_tables: Vec<LaidOutTable>,
}

/// Resolves the `SectionProps` governing `block_index` according to ECMA-376 Part 1 §17.6.17.
pub fn section_props_for_block(doc: &WriterDocument, block_index: usize) -> &SectionProps {
    for blk in doc.body.iter().skip(block_index) {
        if let Block::Paragraph(p) = blk {
            if let Some(ref sect) = p.section_break {
                return sect;
            }
        }
    }
    &doc.final_section
}

pub fn paginate_document(
    doc: &WriterDocument,
    font_db: &FontDatabase,
    opts: PaginationOptions,
) -> PaginationOutput {
    let start = PaginationCursor {
        next_block_index: 0,
        section_index: 0,
        page_number: 1,
        is_first_page_of_section: true,
        prev_space_after_emu: 0,
    };
    paginate_from_cursor(doc, font_db, start, opts, None)
}

pub fn paginate_from_cursor(
    doc: &WriterDocument,
    font_db: &FontDatabase,
    start_cursor: PaginationCursor,
    opts: PaginationOptions,
    convergence_targets: Option<&[PaginationCursor]>,
) -> PaginationOutput {
    let mut pages: Vec<PageSnapshot> = Vec::new();
    let mut laid_out_paragraphs: Vec<LaidOutParagraph> = Vec::new();
    let mut laid_out_tables: Vec<LaidOutTable> = Vec::new();

    let mut cur_sect = section_props_for_block(doc, start_cursor.next_block_index).clone();
    let mut section_index = start_cursor.section_index;
    let mut page_num = start_cursor.page_number;
    let mut is_first_page_of_section = start_cursor.is_first_page_of_section;
    let mut prev_space_after = start_cursor.prev_space_after_emu;

    let make_page = |page_num: u32,
                     sect_idx: usize,
                     sect: &SectionProps,
                     first_in_sect: bool,
                     cursor: PaginationCursor| {
        let geom = page_geometry_from_section(sect, page_num, opts.mirror_margins);
        let hf = build_header_footer_layout(
            sect,
            geom.header_rect,
            geom.footer_rect,
            page_num,
            first_in_sect,
            None,
        );
        PageSnapshot {
            page_number: page_num,
            page_revision: 1,
            state: PageState::Ready,
            section_index: sect_idx,
            geometry: geom,
            header_footer: hf,
            paragraphs: Vec::new(),
            tables: Vec::new(),
            floating_objects: Vec::new(),
            footnotes: PageFootnoteArea::default(),
            start_cursor: cursor,
        }
    };

    let mut cur_page = make_page(
        page_num,
        section_index,
        &cur_sect,
        is_first_page_of_section,
        start_cursor.clone(),
    );
    let mut col_idx: u16 = 0;
    let mut y_cursor = cur_page.geometry.content_rect.y.0;
    let mut is_complete = true;
    let mut resume_cursor: Option<PaginationCursor> = None;

    let body_len = doc.body.len();
    let mut blk_idx = start_cursor.next_block_index;

    let advance_column_or_page = |pages: &mut Vec<PageSnapshot>,
                                  cur_page: &mut PageSnapshot,
                                  col_idx: &mut u16,
                                  y_cursor: &mut i64,
                                  prev_space_after: &mut i64,
                                  page_num: &mut u32,
                                  is_first_page_of_section: &mut bool,
                                  section_index: usize,
                                  cur_sect: &SectionProps,
                                  next_blk: usize|
     -> Option<PaginationCursor> {
        if *col_idx + 1 < cur_page.geometry.column_count {
            *col_idx += 1;
            *y_cursor = cur_page.geometry.content_rect.y.0;
            *prev_space_after = 0;
            return None;
        }
        let finished = std::mem::replace(
            cur_page,
            make_page(
                *page_num + 1,
                section_index,
                cur_sect,
                false,
                PaginationCursor {
                    next_block_index: next_blk,
                    section_index,
                    page_number: *page_num + 1,
                    is_first_page_of_section: false,
                    prev_space_after_emu: 0,
                },
            ),
        );
        pages.push(finished);
        *page_num += 1;
        *is_first_page_of_section = false;
        *col_idx = 0;
        *y_cursor = cur_page.geometry.content_rect.y.0;
        *prev_space_after = 0;

        let new_cursor = cur_page.start_cursor.clone();
        if opts.max_pages.is_some_and(|m| pages.len() as u32 >= m) {
            return Some(new_cursor);
        }
        if let Some(targets) = convergence_targets {
            if targets.iter().any(|t| {
                t.next_block_index == new_cursor.next_block_index
                    && t.section_index == new_cursor.section_index
                    && t.prev_space_after_emu == new_cursor.prev_space_after_emu
            }) {
                return Some(new_cursor);
            }
        }
        None
    };

    while blk_idx < body_len {
        let block = &doc.body[blk_idx];
        let col_rect = cur_page.geometry.column_rect(col_idx);

        match block {
            Block::Paragraph(para) => {
                let lp = layout_paragraph(
                    para,
                    &doc.styles,
                    font_db,
                    col_rect.width,
                    TextDirection::Ltr,
                    opts.default_tab_stop_emu,
                );

                if lp.page_break_before
                    && (!cur_page.paragraphs.is_empty() || !cur_page.tables.is_empty())
                {
                    col_idx = cur_page.geometry.column_count.saturating_sub(1);
                    if let Some(rc) = advance_column_or_page(
                        &mut pages,
                        &mut cur_page,
                        &mut col_idx,
                        &mut y_cursor,
                        &mut prev_space_after,
                        &mut page_num,
                        &mut is_first_page_of_section,
                        section_index,
                        &cur_sect,
                        blk_idx,
                    ) {
                        is_complete = false;
                        resume_cursor = Some(rc);
                        laid_out_paragraphs.push(lp);
                        break;
                    }
                }

                let min_next_h = if lp.keep_with_next && blk_idx + 1 < body_len {
                    lp.inlines.default_line_height_emu.0
                } else {
                    0
                };

                let top_gap = if cur_page.paragraphs.is_empty() && cur_page.tables.is_empty() {
                    0
                } else {
                    prev_space_after.max(lp.space_before_emu.0)
                };

                if lp.keep_with_next
                    && (!cur_page.paragraphs.is_empty() || !cur_page.tables.is_empty())
                {
                    let cur_max_y = cur_page
                        .geometry
                        .content_rect
                        .y
                        .0
                        .saturating_add(cur_page.geometry.content_rect.height.0)
                        .saturating_sub(cur_page.footnotes.reserved_height_emu.0);
                    let needed = y_cursor
                        .saturating_add(top_gap)
                        .saturating_add(lp.total_lines_height_emu.0)
                        .saturating_add(min_next_h);
                    if needed > cur_max_y {
                        if let Some(rc) = advance_column_or_page(
                            &mut pages,
                            &mut cur_page,
                            &mut col_idx,
                            &mut y_cursor,
                            &mut prev_space_after,
                            &mut page_num,
                            &mut is_first_page_of_section,
                            section_index,
                            &cur_sect,
                            blk_idx,
                        ) {
                            is_complete = false;
                            resume_cursor = Some(rc);
                            laid_out_paragraphs.push(lp);
                            break;
                        }
                    }
                }

                let total_lines = lp.lines.len();
                let mut line_idx = 0usize;

                while line_idx < total_lines {
                    let active_col_rect = cur_page.geometry.column_rect(col_idx);
                    let cur_max_y = cur_page
                        .geometry
                        .content_rect
                        .y
                        .0
                        .saturating_add(cur_page.geometry.content_rect.height.0)
                        .saturating_sub(cur_page.footnotes.reserved_height_emu.0);
                    let start_y = if line_idx == 0 {
                        y_cursor.saturating_add(top_gap)
                    } else {
                        y_cursor
                    };
                    let remaining_h = cur_max_y.saturating_sub(start_y);

                    let mut fit_count = 0usize;
                    let mut fit_h: i64 = 0;
                    for l in &lp.lines[line_idx..] {
                        if fit_h.saturating_add(l.height_emu.0) <= remaining_h {
                            fit_h = fit_h.saturating_add(l.height_emu.0);
                            fit_count += 1;
                        } else {
                            break;
                        }
                    }

                    if lp.keep_lines
                        && line_idx == 0
                        && fit_count < total_lines
                        && (!cur_page.paragraphs.is_empty() || !cur_page.tables.is_empty())
                    {
                        fit_count = 0;
                    }

                    if lp.widow_control
                        && total_lines >= 4
                        && fit_count > 0
                        && line_idx + fit_count < total_lines
                    {
                        let lines_left_after = total_lines - (line_idx + fit_count);
                        if line_idx == 0 && fit_count == 1 {
                            fit_count = 0;
                        } else if lines_left_after == 1 && fit_count >= 2 {
                            fit_count -= 1;
                        }
                    }

                    if fit_count == 0 {
                        if !cur_page.paragraphs.is_empty() || !cur_page.tables.is_empty() {
                            if let Some(rc) = advance_column_or_page(
                                &mut pages,
                                &mut cur_page,
                                &mut col_idx,
                                &mut y_cursor,
                                &mut prev_space_after,
                                &mut page_num,
                                &mut is_first_page_of_section,
                                section_index,
                                &cur_sect,
                                blk_idx,
                            ) {
                                is_complete = false;
                                resume_cursor = Some(rc);
                                break;
                            }
                            continue;
                        } else {
                            fit_count = 1;
                            fit_h = lp.lines[line_idx].height_emu.0;
                        }
                    }

                    let end_idx = line_idx + fit_count;
                    let base_line_y = lp.lines[line_idx].y_offset_emu.0;
                    let frag_lines: Vec<LineFragment> = lp.lines[line_idx..end_idx]
                        .iter()
                        .map(|l| {
                            let mut c = l.clone();
                            c.y_offset_emu = Emu(l.y_offset_emu.0 - base_line_y);
                            c
                        })
                        .collect();

                    cur_page.paragraphs.push(ParagraphFragment {
                        paragraph_id: lp.paragraph_id,
                        source_index: lp.source_index,
                        rect_emu: RectEmu {
                            x: active_col_rect.x,
                            y: Emu(start_y),
                            width: active_col_rect.width,
                            height: Emu(fit_h),
                        },
                        column_index: col_idx,
                        line_start: line_idx,
                        line_end: end_idx,
                        lines: frag_lines,
                    });

                    y_cursor = start_y.saturating_add(fit_h);
                    line_idx = end_idx;

                    if line_idx < total_lines {
                        if let Some(rc) = advance_column_or_page(
                            &mut pages,
                            &mut cur_page,
                            &mut col_idx,
                            &mut y_cursor,
                            &mut prev_space_after,
                            &mut page_num,
                            &mut is_first_page_of_section,
                            section_index,
                            &cur_sect,
                            blk_idx,
                        ) {
                            is_complete = false;
                            resume_cursor = Some(rc);
                            break;
                        }
                    }
                }

                if !is_complete {
                    laid_out_paragraphs.push(lp);
                    break;
                }

                prev_space_after = lp.space_after_emu.0;
                let has_inline_pb = lp.has_inline_page_break;
                // Reserve page-aware footnote space on the referencing page (§1).
                if !lp.footnote_refs.is_empty() {
                    let est_note_h = lp.inlines.default_line_height_emu;
                    let cur_max_y = cur_page
                        .geometry
                        .content_rect
                        .y
                        .0
                        .saturating_add(cur_page.geometry.content_rect.height.0)
                        .saturating_sub(cur_page.footnotes.reserved_height_emu.0);
                    let remaining = cur_max_y.saturating_sub(y_cursor).max(0);
                    for &fn_id in &lp.footnote_refs {
                        let _ = cur_page.footnotes.try_reserve(
                            fn_id,
                            lp.paragraph_id,
                            est_note_h,
                            cur_page.geometry.content_rect,
                            Emu(remaining),
                        );
                    }
                }
                laid_out_paragraphs.push(lp);

                if has_inline_pb && blk_idx + 1 < body_len {
                    col_idx = cur_page.geometry.column_count.saturating_sub(1);
                    if let Some(rc) = advance_column_or_page(
                        &mut pages,
                        &mut cur_page,
                        &mut col_idx,
                        &mut y_cursor,
                        &mut prev_space_after,
                        &mut page_num,
                        &mut is_first_page_of_section,
                        section_index,
                        &cur_sect,
                        blk_idx + 1,
                    ) {
                        is_complete = false;
                        resume_cursor = Some(rc);
                        break;
                    }
                }

                if let Some(ref ended_sect) = para.section_break {
                    if blk_idx + 1 < body_len {
                        let next_sect = section_props_for_block(doc, blk_idx + 1).clone();
                        let advance =
                            pages_to_advance_for_section_break(ended_sect.break_type, page_num);
                        cur_sect = next_sect;
                        section_index += 1;
                        if advance > 0 {
                            pages.push(cur_page);
                            page_num += advance;
                            is_first_page_of_section = true;
                            col_idx = 0;
                            let next_cursor = PaginationCursor {
                                next_block_index: blk_idx + 1,
                                section_index,
                                page_number: page_num,
                                is_first_page_of_section: true,
                                prev_space_after_emu: 0,
                            };
                            if opts.max_pages.is_some_and(|m| pages.len() as u32 >= m) {
                                return PaginationOutput {
                                    pages,
                                    is_complete: false,
                                    resume_cursor: Some(next_cursor),
                                    laid_out_paragraphs,
                                    laid_out_tables,
                                };
                            }
                            cur_page = make_page(
                                page_num,
                                section_index,
                                &cur_sect,
                                true,
                                next_cursor,
                            );
                            y_cursor = cur_page.geometry.content_rect.y.0;
                            prev_space_after = 0;
                        } else {
                            // Continuous section break on same page: adopt new column geometry!
                            cur_page.geometry = page_geometry_from_section(
                                &cur_sect,
                                page_num,
                                opts.mirror_margins,
                            );
                            col_idx = 0;
                        }
                    }
                }
            }
            Block::Table(tbl) => {
                let lt = layout_table(
                    tbl,
                    &doc.styles,
                    font_db,
                    col_rect.width,
                    TextDirection::Ltr,
                    opts.default_tab_stop_emu,
                );
                let header_indices: Vec<usize> = lt
                    .rows
                    .iter()
                    .take_while(|r| r.is_header)
                    .map(|r| r.source_row_index)
                    .collect();
                let header_h: i64 = header_indices
                    .iter()
                    .map(|&i| lt.rows[i].height_emu.0)
                    .sum();

                let mut row_idx = 0usize;
                let mut is_cont = false;
                while row_idx < lt.rows.len() {
                    let active_col_rect = cur_page.geometry.column_rect(col_idx);
                    let cur_max_y = cur_page
                        .geometry
                        .content_rect
                        .y
                        .0
                        .saturating_add(cur_page.geometry.content_rect.height.0)
                        .saturating_sub(cur_page.footnotes.reserved_height_emu.0);
                    let start_y = if is_cont {
                        cur_page.geometry.content_rect.y.0
                    } else {
                        y_cursor.saturating_add(prev_space_after)
                    };
                    let avail = cur_max_y.saturating_sub(start_y);
                    let rep_h = if is_cont { header_h } else { 0 };

                    let mut fit_rows = 0usize;
                    let mut used_h = rep_h;
                    for r in &lt.rows[row_idx..] {
                        if used_h.saturating_add(r.height_emu.0) <= avail {
                            used_h = used_h.saturating_add(r.height_emu.0);
                            fit_rows += 1;
                        } else {
                            break;
                        }
                    }

                    if fit_rows == 0 {
                        if !cur_page.paragraphs.is_empty() || !cur_page.tables.is_empty() {
                            if let Some(rc) = advance_column_or_page(
                                &mut pages,
                                &mut cur_page,
                                &mut col_idx,
                                &mut y_cursor,
                                &mut prev_space_after,
                                &mut page_num,
                                &mut is_first_page_of_section,
                                section_index,
                                &cur_sect,
                                blk_idx,
                            ) {
                                is_complete = false;
                                resume_cursor = Some(rc);
                                break;
                            }
                            is_cont = row_idx > 0;
                            continue;
                        } else {
                            fit_rows = 1;
                            used_h = rep_h.saturating_add(lt.rows[row_idx].height_emu.0);
                        }
                    }

                    let end_row = row_idx + fit_rows;
                    cur_page.tables.push(TableFragment {
                        table_id: lt.table_id,
                        rect_emu: RectEmu {
                            x: active_col_rect.x,
                            y: Emu(start_y),
                            width: lt.total_width_emu,
                            height: Emu(used_h),
                        },
                        repeated_header_row_indices: if is_cont {
                            header_indices.clone()
                        } else {
                            Vec::new()
                        },
                        row_start: row_idx,
                        row_end: end_row,
                        is_continuation: is_cont,
                    });
                    y_cursor = start_y.saturating_add(used_h);
                    row_idx = end_row;
                    prev_space_after = 0;

                    if row_idx < lt.rows.len() {
                        if let Some(rc) = advance_column_or_page(
                            &mut pages,
                            &mut cur_page,
                            &mut col_idx,
                            &mut y_cursor,
                            &mut prev_space_after,
                            &mut page_num,
                            &mut is_first_page_of_section,
                            section_index,
                            &cur_sect,
                            blk_idx,
                        ) {
                            is_complete = false;
                            resume_cursor = Some(rc);
                            break;
                        }
                        is_cont = true;
                    }
                }
                laid_out_tables.push(lt);
                if !is_complete {
                    break;
                }
            }
            Block::PreservedUnknown(_) => {}
        }
        blk_idx += 1;
    }

    if is_complete || pages.is_empty() {
        pages.push(cur_page);
    }

    if is_complete {
        let total = pages.len() as u32;
        for p in &mut pages {
            p.header_footer.total_pages = PageFieldValue::Resolved(total.to_string());
        }
    }

    PaginationOutput {
        pages,
        is_complete,
        resume_cursor,
        laid_out_paragraphs,
        laid_out_tables,
    }
}
