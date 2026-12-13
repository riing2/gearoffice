// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! True Section-Aware Incremental Relayout with Convergence Detection (`gear-layout` 1.1, §5).
//!
//! NEVER rebuilds all 500 pages after a single-paragraph height change!
//! 1. If paragraph height is unchanged -> updates ONLY that paragraph in place (`LocalParagraphOnly`).
//! 2. If paragraph height changed -> keeps clean pages `0..first_dirty_page` verbatim, resumes
//!    pagination strictly from `pages[first_dirty_page].start_cursor`, and STOPS propagation as
//!    soon as a new page's `start_cursor` converges with an existing downstream page's `start_cursor`,
//!    reusing all converged tail pages untouched!

use gear_model_primitives::StableNodeId;
use gear_typography::{FontDatabase, TextDirection, TypographyCache};
use gear_writer_model::{Block, WriterDocument};

use crate::cache::PageLayoutCache;
use crate::document_layout::LayoutSnapshot;
use crate::pagination::{PaginationCursor, PaginationOptions, paginate_from_cursor};
use crate::paragraph_layout::layout_paragraph;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelayoutOutcome {
    /// Paragraph height unchanged — updated in place with ZERO page reflow!
    LocalParagraphOnly { page_index: usize },
    /// Height changed — reflowed `reflowed_pages` starting at `first_dirty_page` and converged,
    /// reusing `reused_tail_pages` untouched!
    IncrementalConverged {
        first_dirty_page: usize,
        reflowed_pages: usize,
        reused_tail_pages: usize,
    },
    /// Reflowed from `first_dirty_page` to end of document while reusing clean prefix pages `0..first_dirty_page`.
    ReflowedTailFromPage {
        first_dirty_page: usize,
        reused_prefix_pages: usize,
    },
    /// Full rebuild required (e.g. unknown node ID or structural mismatch).
    FullRebuild,
}

/// Incrementally updates `snapshot` after `edited_paragraph_id` changed in `doc`.
pub fn relayout_after_paragraph_edit(
    snapshot: &mut LayoutSnapshot,
    doc: &WriterDocument,
    edited_paragraph_id: StableNodeId,
    font_db: &FontDatabase,
    typo_cache: &mut TypographyCache,
    page_cache: &mut PageLayoutCache,
    opts: PaginationOptions,
) -> RelayoutOutcome {
    typo_cache.invalidate_paragraph(edited_paragraph_id);

    let Some(first_dirty_page) = snapshot.pages_for_node(edited_paragraph_id).first().copied() else {
        *snapshot = LayoutSnapshot::build(doc, font_db, opts);
        page_cache.sync_revision(doc.id, doc.revision);
        return RelayoutOutcome::FullRebuild;
    };

    let Some(para) = doc.body.iter().find_map(|b| match b {
        Block::Paragraph(p) if p.id == edited_paragraph_id => Some(p),
        _ => None,
    }) else {
        *snapshot = LayoutSnapshot::build(doc, font_db, opts);
        page_cache.sync_revision(doc.id, doc.revision);
        return RelayoutOutcome::FullRebuild;
    };

    let col_w = snapshot
        .pages
        .get(first_dirty_page)
        .map(|p| p.geometry.column_rect(0).width)
        .unwrap_or(gear_model_primitives::Emu::A4_WIDTH);

    let new_lp = layout_paragraph(
        para,
        &doc.styles,
        font_db,
        col_w,
        TextDirection::Ltr,
        opts.default_tab_stop_emu,
    );

    let height_unchanged = snapshot
        .paragraphs_by_id
        .get(&edited_paragraph_id)
        .is_some_and(|old| {
            old.total_box_height_emu() == new_lp.total_box_height_emu()
                && old.lines.len() == new_lp.lines.len()
                && !new_lp.has_inline_page_break
        });

    // Fast path 1: same height -> O(1) in-place paragraph update!
    if height_unchanged && snapshot.pages_for_node(edited_paragraph_id).len() == 1 {
        if let Some(page) = snapshot.pages.get_mut(first_dirty_page) {
            if let Some(pf) = page
                .paragraphs
                .iter_mut()
                .find(|p| p.paragraph_id == edited_paragraph_id)
            {
                pf.lines = new_lp.lines.clone();
            }
            page.page_revision = page.page_revision.saturating_add(1);
        }
        snapshot.paragraphs_by_id.insert(edited_paragraph_id, new_lp);
        snapshot.revision = doc.revision;
        page_cache.invalidate_from_page(first_dirty_page);
        return RelayoutOutcome::LocalParagraphOnly {
            page_index: first_dirty_page,
        };
    }

    // Fast path 2: height changed -> preserve prefix `0..first_dirty_page` and resume from
    // `start_cursor` with downstream convergence targets!
    let start_cursor = snapshot.pages[first_dirty_page].start_cursor.clone();
    let old_tail_cursors: Vec<PaginationCursor> = snapshot
        .pages
        .iter()
        .skip(first_dirty_page + 1)
        .map(|p| p.start_cursor.clone())
        .collect();

    let resumed = paginate_from_cursor(
        doc,
        font_db,
        start_cursor,
        opts,
        if old_tail_cursors.is_empty() {
            None
        } else {
            Some(&old_tail_cursors)
        },
    );

    // Update laid-out paragraph/table maps with newly computed entries.
    for lp in resumed.laid_out_paragraphs {
        snapshot.paragraphs_by_id.insert(lp.paragraph_id, lp);
    }
    for lt in resumed.laid_out_tables {
        snapshot.tables_by_id.insert(lt.table_id, lt);
    }

    let reflowed_count = resumed.pages.len();
    let mut converged_tail: Vec<crate::pagination::PageSnapshot> = Vec::new();
    if let Some(ref rc) = resumed.resume_cursor {
        if let Some(match_rel) = old_tail_cursors.iter().position(|t| {
            t.next_block_index == rc.next_block_index
                && t.section_index == rc.section_index
                && t.prev_space_after_emu == rc.prev_space_after_emu
        }) {
            let abs_tail_start = first_dirty_page + 1 + match_rel;
            converged_tail = snapshot.pages[abs_tail_start..].to_vec();
        }
    }

    let reused_tail_pages = converged_tail.len();
    snapshot.pages.truncate(first_dirty_page);
    snapshot.pages.extend(resumed.pages);
    if reused_tail_pages > 0 {
        let mut next_page_num = snapshot.pages.len() as u32 + 1;
        for mut p in converged_tail {
            p.page_number = next_page_num;
            p.header_footer.page_number = next_page_num;
            next_page_num += 1;
            snapshot.pages.push(p);
        }
    }

    // Refresh `node_to_pages` index & revision.
    snapshot.rebuild_node_index();
    snapshot.revision = doc.revision;
    page_cache.invalidate_from_page(first_dirty_page);

    if reused_tail_pages > 0 {
        RelayoutOutcome::IncrementalConverged {
            first_dirty_page,
            reflowed_pages: reflowed_count,
            reused_tail_pages,
        }
    } else {
        RelayoutOutcome::ReflowedTailFromPage {
            first_dirty_page,
            reused_prefix_pages: first_dirty_page,
        }
    }
}
