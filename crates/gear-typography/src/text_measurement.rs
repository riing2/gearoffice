// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Exact Unified Text Measurement, Hit-Testing & Caret Positioning API (§17).
//!
//! Guarantees that measurement results come from the exact same HarfRust-shaped glyph positions
//! used by rendering (ZERO dual-metric divergence!).

use gear_model_primitives::{Emu, HalfPoint};

use crate::bidi::TextDirection;
use crate::font::FontDescriptor;
use crate::font_database::FontDatabase;
use crate::font_metrics::ScaledFontMetrics;
use crate::grapheme::{grapheme_clusters, snap_to_char_boundary};
use crate::shaping::{ShapedGlyph, ShapedRun, ShapingEngine};
use crate::spacing::WordSpacingProps;

/// Summary metrics for a measured run (`MeasureRun`).
#[derive(Clone, Debug, PartialEq)]
pub struct RunMeasurement {
    pub advance_width_emu: Emu,
    pub baseline_metrics: Option<ScaledFontMetrics>,
    pub glyph_count: usize,
    pub used_fallback: bool,
}

/// Summary metrics for a single grapheme cluster (`MeasureCluster`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClusterMeasurement {
    pub byte_start: usize,
    pub byte_end: usize,
    pub x_start_emu: Emu,
    pub width_emu: Emu,
}

/// Result of hit-testing a visual X coordinate against a shaped run (`TextHitTesting`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HitTestResult {
    /// UTF-8 byte offset of the nearest grapheme cluster boundary.
    pub byte_offset: usize,
    /// Caret X coordinate in EMU for that boundary.
    pub caret_x_emu: Emu,
    pub trailing: bool,
}

/// Unified typography measurement API backed directly by `ShapingEngine`.
pub struct TextMeasurementEngine<'a> {
    shaper: ShapingEngine<'a>,
}

impl<'a> TextMeasurementEngine<'a> {
    pub fn new(db: &'a FontDatabase) -> Self {
        Self {
            shaper: ShapingEngine::new(db),
        }
    }

    /// Shapes a run (`ShapeRun`).
    pub fn shape_run(
        &self,
        text: &str,
        font: &FontDescriptor,
        font_size: HalfPoint,
        direction: TextDirection,
        spacing: &WordSpacingProps,
    ) -> ShapedRun {
        self.shaper
            .shape_run(text, font, font_size, direction, spacing)
    }

    /// Measures a run (`MeasureRun`) directly from its shaped glyphs.
    pub fn measure_run(
        &self,
        text: &str,
        font: &FontDescriptor,
        font_size: HalfPoint,
        direction: TextDirection,
        spacing: &WordSpacingProps,
    ) -> RunMeasurement {
        let shaped = self.shape_run(text, font, font_size, direction, spacing);
        RunMeasurement {
            advance_width_emu: shaped.total_advance_emu,
            baseline_metrics: shaped.line_metrics,
            glyph_count: shaped.glyphs.len(),
            used_fallback: !shaped.substitutions.is_empty(),
        }
    }

    /// Measures a line composed of multiple shaped runs (`MeasureLine`).
    pub fn measure_line(&self, runs: &[&ShapedRun]) -> (Emu, Option<ScaledFontMetrics>) {
        let mut total_w: i64 = 0;
        let mut max_metrics: Option<ScaledFontMetrics> = None;
        for run in runs {
            total_w = total_w.saturating_add(run.total_advance_emu.0);
            if let Some(m) = run.line_metrics {
                max_metrics = Some(match max_metrics {
                    None => m,
                    Some(prev) => {
                        if m.single_line_height_emu > prev.single_line_height_emu {
                            m
                        } else {
                            prev
                        }
                    }
                });
            }
        }
        (Emu(total_w), max_metrics)
    }
}

/// Returns baseline metrics of a shaped run (`BaselineMetrics`).
pub fn baseline_metrics(run: &ShapedRun) -> Option<ScaledFontMetrics> {
    run.line_metrics
}

/// Returns positioned glyphs of a shaped run (`GlyphPositions`).
pub fn glyph_positions(run: &ShapedRun) -> &[ShapedGlyph] {
    &run.glyphs
}

/// Measures every grapheme cluster in a shaped run (`MeasureCluster`), keeping Vietnamese
/// combining-mark clusters intact as single visual advances.
pub fn measure_clusters(run: &ShapedRun) -> Vec<ClusterMeasurement> {
    let clusters = grapheme_clusters(&run.text);
    let mut out = Vec::with_capacity(clusters.len());
    for c in clusters {
        let mut x_start: Option<i64> = None;
        let mut width: i64 = 0;
        for g in &run.glyphs {
            if g.cluster_byte_offset >= c.byte_start && g.cluster_byte_offset < c.byte_end {
                if x_start.is_none() {
                    x_start = Some(g.pen_x_emu.0);
                }
                width = width.saturating_add(g.x_advance_emu.0);
            }
        }
        let x0 = x_start.unwrap_or_else(|| {
            out.last()
                .map(|prev: &ClusterMeasurement| prev.x_start_emu.0 + prev.width_emu.0)
                .unwrap_or(0)
        });
        out.push(ClusterMeasurement {
            byte_start: c.byte_start,
            byte_end: c.byte_end,
            x_start_emu: Emu(x0),
            width_emu: Emu(width),
        });
    }
    out
}

/// Computes the exact caret X position in EMU for a UTF-8 `byte_offset` (`CaretPosition`).
pub fn caret_position_emu(run: &ShapedRun, byte_offset: usize) -> Emu {
    let clamped = snap_to_char_boundary(&run.text, byte_offset);
    if clamped == 0 {
        return Emu::ZERO;
    }
    if clamped >= run.text.len() {
        return run.total_advance_emu;
    }
    for c in measure_clusters(run) {
        if clamped <= c.byte_start {
            return c.x_start_emu;
        }
        if clamped < c.byte_end {
            return c.x_start_emu;
        }
    }
    run.total_advance_emu
}

/// Hit-tests visual coordinate `x_emu` against a shaped run (`TextHitTesting`), snapping to
/// valid grapheme boundaries so carets NEVER land inside a Vietnamese combining mark sequence!
pub fn hit_test_x_emu(run: &ShapedRun, x_emu: Emu) -> HitTestResult {
    if x_emu.0 <= 0 || run.text.is_empty() {
        return HitTestResult {
            byte_offset: 0,
            caret_x_emu: Emu::ZERO,
            trailing: false,
        };
    }
    let clusters = measure_clusters(run);
    for c in &clusters {
        let mid = c.x_start_emu.0 + (c.width_emu.0 / 2);
        if x_emu.0 < mid {
            return HitTestResult {
                byte_offset: c.byte_start,
                caret_x_emu: c.x_start_emu,
                trailing: false,
            };
        }
        if x_emu.0 <= c.x_start_emu.0 + c.width_emu.0 {
            return HitTestResult {
                byte_offset: c.byte_end,
                caret_x_emu: Emu(c.x_start_emu.0 + c.width_emu.0),
                trailing: true,
            };
        }
    }
    HitTestResult {
        byte_offset: run.text.len(),
        caret_x_emu: run.total_advance_emu,
        trailing: true,
    }
}
