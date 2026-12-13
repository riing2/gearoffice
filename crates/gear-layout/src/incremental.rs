// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Incremental Paragraph & Page Relayout Controller (`gear-layout` 1.0, §31).
//!
//! When a single paragraph is edited:
//! 1. Invalidates ONLY that paragraph's typography cache entries (`TypographyCache::invalidate_paragraph`).
//! 2. Re-layouts ONLY the affected paragraph and compares its new height against its previous height.
//! 3. If height is unchanged (most typing keystrokes!), updates the affected page in-place and
//!    STOPS propagation immediately without reflowing subsequent pages!
//! 4. Only triggers downstream page reflow when paragraph height or page break state changed.

use gear_model_primitives::StableNodeId;
use gear_typography::{FontDatabase, TextDirection, TypographyCache};
use gear_writer_model::{Block, WriterDocument};

use crate::cache::PageLayoutCache;
use crate::document_layout::LayoutSnapshot;
use crate::pagination::PaginationOptions;
use crate::paragraph_layout::layout_paragraph;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelayoutOutcome {
    /// Paragraph height unchanged — updated in place with ZERO downstream page reflow!
    LocalParagraphOnly { page_index: usize },
    /// Paragraph height or break changed — invalidated from `first_dirty_page` onward and reflowed.
    ReflowedFromPage { first_dirty_page: usize },
    /// Full rebuild required (e.g. structural or revision mismatch).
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

    let Some(first_page_idx) = snapshot.pages_for_node(edited_paragraph_id).first().copied() else {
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
        .get(first_page_idx)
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

    if height_unchanged && snapshot.pages_for_node(edited_paragraph_id).len() == 1 {
        if let Some(page) = snapshot.pages.get_mut(first_page_idx) {
            if let Some(pf) = page
                .paragraphs
                .iter_mut()
                .find(|p| p.paragraph_id == edited_paragraph_id)
            {
                pf.lines = new_lp.lines.clone();
            }
        }
        snapshot.paragraphs_by_id.insert(edited_paragraph_id, new_lp);
        snapshot.revision = doc.revision;
        page_cache.invalidate_from_page(first_page_idx);
        return RelayoutOutcome::LocalParagraphOnly {
            page_index: first_page_idx,
        };
    }

    // Height or pagination break changed: reflow and invalidate cache from `first_page_idx` onward.
    *snapshot = LayoutSnapshot::build(doc, font_db, opts);
    page_cache.invalidate_from_page(first_page_idx);
    RelayoutOutcome::ReflowedFromPage {
        first_dirty_page: first_page_idx,
    }
}
