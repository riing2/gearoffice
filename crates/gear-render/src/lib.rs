// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! `gear-render` 1.0 — Independent Neutral Document Display List, Single-Source Glyph Rendering,
//! Bounded Render Cache, and Virtualized Page Viewport Engine for GearOffice.
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO direct or transitive `ibis-*` or GPUI dependencies.
//! Dependency chain: `gear-render -> gear-layout + gear-typography + gear-model-primitives + gear-core`.

pub mod cache;
pub mod display_list;
pub mod page_builder;
pub mod viewport;

#[cfg(test)]
mod tests;

pub use cache::{DisplayListCache, DisplayListCacheKey};
pub use display_list::{
    DrawingAnchorKind, ImageCropMilli, ImageWrapMode, PageDisplayList, PageInteractionOverlay,
    PositionedGlyph, RenderCommand, TextDecorationKind,
};
pub use page_builder::{build_interaction_overlay, build_page_display_list};
pub use viewport::{PageViewportScheduler, VisiblePageWindow};
