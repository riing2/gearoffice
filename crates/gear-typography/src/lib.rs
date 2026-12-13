// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! `gear-typography` 1.0 — Independent Precision Typography, Font Discovery, Exact OpenType
//! Metrics, HarfRust Shaping, Vietnamese Unicode Handling, and Word Line-Breaking Foundation.
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO direct or transitive `ibis-*` dependencies.
//! Dependency chain: `gear-typography -> gear-model-primitives + gear-core` + audited MIT/Apache-2.0
//! third-party typography crates (`fontdb`, `ttf-parser`, `harfrust`, `unicode-segmentation`,
//! `unicode-linebreak`, `unicode-bidi`).

pub mod bidi;
pub mod cache;
pub mod fallback;
pub mod font;
pub mod font_database;
pub mod font_metrics;
pub mod grapheme;
pub mod line_break;
pub mod shaping;
pub mod spacing;
pub mod text_measurement;

#[cfg(test)]
mod tests;

pub use bidi::{BidiParagraph, BidiRun, TextDirection};
pub use cache::{GlyphMetricsKey, ShapedRunKey, TypographyCache, TypographyCacheLimits};
pub use fallback::{FallbackResolver, FallbackSegment, FontSubstitutionRecord};
pub use font::{
    FontDescriptor, FontFaceId, FontFaceInfo, FontResolution, FontStretch, FontStyle, FontWeight,
};
pub use font_database::FontDatabase;
pub use font_metrics::{FontMetrics, GlyphMetrics, ScaledFontMetrics, face_has_glyph, glyph_metrics_from_bytes};
pub use grapheme::{
    GraphemeCluster, backspace_range, delete_range, grapheme_clusters, next_grapheme_boundary,
    prev_grapheme_boundary, snap_to_char_boundary, utf8_byte_to_utf16_offset,
    utf16_offset_to_utf8_byte,
};
pub use line_break::{
    BreakKind, BreakOpportunity, BrokenLine, ByteAdvancePrefix, InlineStreamItem, LineAlign,
    LineBreakConfig, ParagraphInlineStream, break_shaped_run_into_lines, find_break_opportunities,
};
pub use shaping::{ShapedGlyph, ShapedRun, ShapingEngine, ShapingWarning};
pub use spacing::{
    NONBREAKING_HYPHEN, NONBREAKING_SPACE, SOFT_HYPHEN, VerticalAlignScript, WordSpacingProps,
};
pub use text_measurement::{
    ClusterMeasurement, HitTestResult, RunMeasurement, TextMeasurementEngine, baseline_metrics,
    caret_position_emu, glyph_positions, hit_test_x_emu, measure_clusters,
};
