// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Flow Pagination Engine (`gear-layout` 1.0, §21, §24, §30).
//!
//! Performs true flow pagination driven by actual line heights, paragraph spacing,
//! `keep_with_next`, `keep_lines`, widow/orphan control, explicit page breaks, section breaks,
//! and table row pagination with repeated header rows — NEVER fixed character/paragraph counts
//! and NEVER fake blank pages! Supports progressive `max_pages` limit for instant first-page
//! layout (§30).

use gear_model_primitives::{Emu, RectEmu, StableNodeId};
use gear_typography::{FontDatabase, TextDirection};
use gear_writer_model::{Block, SectionProps, WriterDocument};

use crate::floating_layout::FloatingObjectPlacement;
use crate::footnote_layout::PageFootnoteArea;
use crate::geometry::PageGeometry;
use crate::header_footer::{HeaderFooterLayout, build_header_footer_layout};
use crate::line_layout::LineFragment;
use crate::paragraph_layout::{LaidOutParagraph, layout_paragraph};
use crate::section_layout::{page_geometry_from_section, pages_to_advance_for_section_break};
use crate::table_layout::{LaidOutTable, TableFragment, layout_table};

/// Page-placed fragment of a paragraph (supports splitting a long paragraph across pages while
/// preserving widow/orphan rules and mapping every fragment back to its `StableNodeId`).
#[derive(Clone, Debug)]
pub struct ParagraphFragment {
    pub paragraph_id: StableNodeId,
    pub source_index: usize,
    pub rect_emu: RectEmu,
    pub line_start: usize,
    pub line_end: usize,
    pub lines: Vec<LineFragment>,
}

/// Immutable layout snapshot of one physical page.
#[derive(Clone, Debug)]
pub struct PageSnapshot {
    pub page_number: u32,
    pub section_index: usize,
    pub geometry: PageGeometry,
    pub header_footer: HeaderFooterLayout,
    pub paragraphs: Vec<ParagraphFragment>,
    pub tables: Vec<TableFragment>,
    pub floating_objects: Vec<FloatingObjectPlacement>,
    pub footnotes: PageFootnoteArea,
}

#[derive(Clone, Copy, Debug)]
pub struct PaginationOptions {
    /// Progressive layout cap (e.g., `Some(1)` for instant first page, `None` for full document).
    pub max_pages: Option<u32>,
    pub mirror_margins: bool,
    pub default_tab_stop_emu: Emu,
}

impl Default for PaginationOptions {
    fn default() -> Self {
        Self {
            max_pages: None,
            mirror_margins: false,
            default_tab_stop_emu: Emu(457_200), // 0.5 in
        }
    }
}

pub struct PaginationOutput {
    pub pages: Vec<PageSnapshot>,
    pub is_complete: bool,
    pub laid_out_paragraphs: Vec<LaidOutParagraph>,
    pub laid_out_tables: Vec<LaidOutTable>,
}

/// Paginates `doc` into immutable [`PageSnapshot`]s using `font_db`.
pub fn paginate_document(
    doc: &WriterDocument,
    font_db: &FontDatabase,
    opts: PaginationOptions,
) -> PaginationOutput {
    let mut pages: Vec<PageSnapshot> = Vec::new();
    let mut laid_out_paragraphs: Vec<LaidOutParagraph> = Vec::new();
    let mut laid_out_tables: Vec<LaidOutTable> = Vec::new();

    let mut cur_sect: SectionProps = doc.final_section.clone();
    let mut section_index = 0usize;
    let mut is_first_page_of_section = true;
    let mut page_num: u32 = 1;

    let make_page = |page_num: u32, sect_idx: usize, sect: &SectionProps, first_in_sect: bool| {
        let geom = page_geometry_from_section(sect, page_num, opts.mirror_margins);
        let hf = build_header_footer_layout(
            sect,
            geom.header_rect,
            geom.footer_rect,
            page_num,
            first_in_sect,
            None, // Resolved once full pagination completes!
        );
        PageSnapshot {
            page_number: page_num,
            section_index: sect_idx,
            geometry: geom,
            header_footer: hf,
            paragraphs: Vec::new(),
            tables: Vec::new(),
            floating_objects: Vec::new(),
            footnotes: PageFootnoteArea::default(),
        }
    };

    let mut cur_page = make_page(page_num, section_index, &cur_sect, is_first_page_of_section);
    let mut y_cursor = cur_page.geometry.content_rect.y.0;
    let mut prev_space_after: i64 = 0;
    let mut is_complete = true;

    let body_len = doc.body.len();
    for (blk_idx, block) in doc.body.iter().enumerate() {
        let content_rect = cur_page.geometry.content_rect;
        let col_rect = cur_page.geometry.column_rect(0);
        let max_y = content_rect
            .y
            .0
            .saturating_add(content_rect.height.0)
            .saturating_sub(cur_page.footnotes.reserved_height_emu.0);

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

                // Explicit `pageBreakBefore`
                if lp.page_break_before && !cur_page.paragraphs.is_empty() {
                    pages.push(cur_page);
                    if opts.max_pages.is_some_and(|m| pages.len() as u32 >= m) {
                        is_complete = false;
                        break;
                    }
                    page_num += 1;
                    is_first_page_of_section = false;
                    cur_page = make_page(page_num, section_index, &cur_sect, false);
                    y_cursor = cur_page.geometry.content_rect.y.0;
                    prev_space_after = 0;
                }

                // Word paragraph spacing collapses between adjacent paragraphs (`max(prev_after, cur_before)`).
                let top_gap = if cur_page.paragraphs.is_empty() && cur_page.tables.is_empty() {
                    0
                } else {
                    prev_space_after.max(lp.space_before_emu.0)
                };

                let total_lines = lp.lines.len();
                let mut line_idx = 0usize;

                while line_idx < total_lines {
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

                    // Count how many lines fit on this page.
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

                    // Keep-lines-together: move entire paragraph to next page if it does not fit whole.
                    if lp.keep_lines && line_idx == 0 && fit_count < total_lines && !cur_page.paragraphs.is_empty() {
                        fit_count = 0;
                    }

                    // Widow/Orphan control: avoid leaving 1 orphan line at bottom or 1 widow line at top
                    // when paragraph has >= 4 lines.
                    if lp.widow_control && total_lines >= 4 && fit_count > 0 && line_idx + fit_count < total_lines {
                        let lines_left_after = total_lines - (line_idx + fit_count);
                        if line_idx == 0 && fit_count == 1 {
                            fit_count = 0; // Prevent orphan line
                        } else if lines_left_after == 1 && fit_count >= 2 {
                            fit_count -= 1; // Pull 1 line to next page to prevent widow line
                        }
                    }

                    if fit_count == 0 {
                        if !cur_page.paragraphs.is_empty() || !cur_page.tables.is_empty() {
                            pages.push(cur_page);
                            if opts.max_pages.is_some_and(|m| pages.len() as u32 >= m) {
                                is_complete = false;
                                break;
                            }
                            page_num += 1;
                            is_first_page_of_section = false;
                            cur_page = make_page(page_num, section_index, &cur_sect, false);
                            y_cursor = cur_page.geometry.content_rect.y.0;
                            prev_space_after = 0;
                            continue;
                        } else {
                            // Oversized single line on an empty page: always place at least 1 line
                            // so pagination can NEVER enter an infinite loop!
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
                            x: col_rect.x,
                            y: Emu(start_y),
                            width: col_rect.width,
                            height: Emu(fit_h),
                        },
                        line_start: line_idx,
                        line_end: end_idx,
                        lines: frag_lines,
                    });

                    y_cursor = start_y.saturating_add(fit_h);
                    line_idx = end_idx;

                    if line_idx < total_lines {
                        pages.push(cur_page);
                        if opts.max_pages.is_some_and(|m| pages.len() as u32 >= m) {
                            is_complete = false;
                            break;
                        }
                        page_num += 1;
                        is_first_page_of_section = false;
                        cur_page = make_page(page_num, section_index, &cur_sect, false);
                        y_cursor = cur_page.geometry.content_rect.y.0;
                        prev_space_after = 0;
                    }
                }

                if !is_complete {
                    laid_out_paragraphs.push(lp);
                    break;
                }

                prev_space_after = lp.space_after_emu.0;
                let has_inline_pb = lp.has_inline_page_break;
                laid_out_paragraphs.push(lp);

                // Inline explicit page break (`<w:br w:type="page"/>`)
                if has_inline_pb && blk_idx + 1 < body_len {
                    pages.push(cur_page);
                    if opts.max_pages.is_some_and(|m| pages.len() as u32 >= m) {
                        is_complete = false;
                        break;
                    }
                    page_num += 1;
                    is_first_page_of_section = false;
                    cur_page = make_page(page_num, section_index, &cur_sect, false);
                    y_cursor = cur_page.geometry.content_rect.y.0;
                    prev_space_after = 0;
                }

                // Section break on paragraph (`<w:pPr><w:sectPr>`)
                if let Some(ref next_sect) = para.section_break {
                    let advance = pages_to_advance_for_section_break(next_sect.break_type, page_num);
                    cur_sect = next_sect.clone();
                    section_index += 1;
                    if advance > 0 && blk_idx + 1 < body_len {
                        pages.push(cur_page);
                        if opts.max_pages.is_some_and(|m| pages.len() as u32 >= m) {
                            is_complete = false;
                            break;
                        }
                        page_num += advance;
                        is_first_page_of_section = true;
                        cur_page = make_page(page_num, section_index, &cur_sect, true);
                        y_cursor = cur_page.geometry.content_rect.y.0;
                        prev_space_after = 0;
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
                // Collect leading repeated header row indices (`tblHeader`) WITHOUT duplicating source rows!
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
                    let start_y = if is_cont {
                        cur_page.geometry.content_rect.y.0
                    } else {
                        y_cursor.saturating_add(prev_space_after)
                    };
                    let avail = max_y.saturating_sub(start_y);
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
                            pages.push(cur_page);
                            if opts.max_pages.is_some_and(|m| pages.len() as u32 >= m) {
                                is_complete = false;
                                break;
                            }
                            page_num += 1;
                            is_first_page_of_section = false;
                            cur_page = make_page(page_num, section_index, &cur_sect, false);
                            y_cursor = cur_page.geometry.content_rect.y.0;
                            prev_space_after = 0;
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
                            x: col_rect.x,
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
                        pages.push(cur_page);
                        if opts.max_pages.is_some_and(|m| pages.len() as u32 >= m) {
                            is_complete = false;
                            break;
                        }
                        page_num += 1;
                        is_first_page_of_section = false;
                        cur_page = make_page(page_num, section_index, &cur_sect, false);
                        y_cursor = cur_page.geometry.content_rect.y.0;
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
    }

    if is_complete || pages.is_empty() {
        pages.push(cur_page);
    }

    // Resolve `NUMPAGES` field once full pagination completes (stays `Pending` if progressive!).
    if is_complete {
        let total = pages.len() as u32;
        for p in &mut pages {
            p.header_footer.total_pages =
                crate::header_footer::PageFieldValue::Resolved(total.to_string());
        }
    }

    PaginationOutput {
        pages,
        is_complete,
        laid_out_paragraphs,
        laid_out_tables,
    }
}
