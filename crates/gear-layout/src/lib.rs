// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! `gear-layout` 1.0 — Independent UI-Agnostic WordprocessingML Layout, Pagination,
//! Table Geometry, Hit-Testing, and Incremental Relayout Engine for GearOffice.
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO direct or transitive `ibis-*` or GPUI dependencies.
//! Dependency chain: `gear-layout -> gear-writer-model + gear-typography + gear-model-primitives + gear-core`.

pub mod cache;
pub mod diagnostics;
pub mod document_layout;
pub mod floating_layout;
pub mod footnote_layout;
pub mod geometry;
pub mod header_footer;
pub mod hit_test;
pub mod incremental;
pub mod inline_layout;
pub mod line_layout;
pub mod list_layout;
pub mod pagination;
pub mod paragraph_layout;
pub mod section_layout;
pub mod table_layout;

#[cfg(test)]
mod tests;

pub use cache::{PageCacheLimits, PageLayoutCache};
pub use diagnostics::{LayoutCapabilityGate, LayoutDiagnostics, WordReferenceComparison};
pub use document_layout::LayoutSnapshot;
pub use floating_layout::{FloatingObjectPlacement, WrapMode, available_line_band_emu};
pub use footnote_layout::{FootnotePlacement, PageFootnoteArea};
pub use geometry::{
    LETTER_HEIGHT_TWIP, LETTER_WIDTH_TWIP, MarginsEmu, PageGeometry, emu_to_px, px_to_emu,
};
pub use header_footer::{
    HeaderFooterLayout, HeaderFooterSlot, PageFieldValue, build_header_footer_layout,
    select_header_footer_slot,
};
pub use hit_test::{
    CaretGeometry, TextPosition, caret_geometry, hit_test_page, selection_rects_for_paragraph,
};
pub use incremental::{RelayoutOutcome, relayout_after_paragraph_edit};
pub use inline_layout::{InlineRunMap, PreparedParagraphInlines, prepare_paragraph_inlines};
pub use line_layout::{
    LineFragment, LineSpacingRule, TabAlign, TabLeader, TabStop, aligned_line_x_offset,
    compute_line_box_metrics, resolve_line_height_emu,
};
pub use list_layout::{ListLevelFormat, MultilevelListTracker};
pub use pagination::{
    PageSnapshot, PageState, PaginationCursor, PaginationOptions, PaginationOutput,
    ParagraphFragment, paginate_document, paginate_from_cursor, section_props_for_block,
};
pub use paragraph_layout::{LaidOutParagraph, layout_paragraph};
pub use section_layout::{page_geometry_from_section, pages_to_advance_for_section_break};
pub use table_layout::{
    LaidOutTable, LaidOutTableCell, LaidOutTableRow, TableFragment, layout_table,
};
