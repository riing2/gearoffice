// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Bounded Typography Caches & Incremental Paragraph Invalidation (§20, §22).
//!
//! Guarantees:
//! - Every cache has an explicit upper bound (ZERO unbounded memory growth!).
//! - Keys include every property affecting shaping/measurement (text, font descriptor, font size,
//!   direction, spacing properties).
//! - Editing a single paragraph invalidates ONLY that paragraph's cached runs (`invalidate_paragraph`),
//!   preserving all unrelated cached runs in a 500-page document!

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use gear_model_primitives::{HalfPoint, StableNodeId};

use crate::bidi::TextDirection;
use crate::font::{FontDescriptor, FontFaceId};
use crate::font_metrics::{FontMetrics, GlyphMetrics};
use crate::shaping::ShapedRun;
use crate::spacing::WordSpacingProps;

/// Composite cache key containing every attribute that affects run shaping and measurement.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ShapedRunKey {
    pub paragraph_id: Option<StableNodeId>,
    pub text: String,
    pub font: FontDescriptor,
    pub font_size: HalfPoint,
    pub direction: TextDirection,
    pub spacing: WordSpacingProps,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GlyphMetricsKey {
    pub face_id: FontFaceId,
    pub glyph_id: u16,
}

#[derive(Clone, Copy, Debug)]
pub struct TypographyCacheLimits {
    pub max_font_metrics: usize,
    pub max_glyph_metrics: usize,
    pub max_shaped_runs: usize,
}

impl Default for TypographyCacheLimits {
    fn default() -> Self {
        Self {
            max_font_metrics: 256,
            max_glyph_metrics: 16_384,
            max_shaped_runs: 4_096,
        }
    }
}

/// Bounded FIFO/LRU-evicting cache container for typography hot paths.
pub struct TypographyCache {
    limits: TypographyCacheLimits,
    font_metrics: HashMap<FontFaceId, FontMetrics>,
    font_metrics_order: VecDeque<FontFaceId>,
    glyph_metrics: HashMap<GlyphMetricsKey, GlyphMetrics>,
    glyph_metrics_order: VecDeque<GlyphMetricsKey>,
    shaped_runs: HashMap<ShapedRunKey, Arc<ShapedRun>>,
    shaped_runs_order: VecDeque<ShapedRunKey>,
}

impl Default for TypographyCache {
    fn default() -> Self {
        Self::new(TypographyCacheLimits::default())
    }
}

impl TypographyCache {
    pub fn new(limits: TypographyCacheLimits) -> Self {
        Self {
            limits,
            font_metrics: HashMap::new(),
            font_metrics_order: VecDeque::new(),
            glyph_metrics: HashMap::new(),
            glyph_metrics_order: VecDeque::new(),
            shaped_runs: HashMap::new(),
            shaped_runs_order: VecDeque::new(),
        }
    }

    pub fn get_font_metrics(&self, face_id: FontFaceId) -> Option<FontMetrics> {
        self.font_metrics.get(&face_id).copied()
    }

    pub fn insert_font_metrics(&mut self, face_id: FontFaceId, metrics: FontMetrics) {
        if !self.font_metrics.contains_key(&face_id) {
            while self.font_metrics.len() >= self.limits.max_font_metrics.max(1) {
                if let Some(old) = self.font_metrics_order.pop_front() {
                    self.font_metrics.remove(&old);
                } else {
                    break;
                }
            }
            self.font_metrics_order.push_back(face_id);
        }
        self.font_metrics.insert(face_id, metrics);
    }

    pub fn get_glyph_metrics(&self, key: GlyphMetricsKey) -> Option<GlyphMetrics> {
        self.glyph_metrics.get(&key).copied()
    }

    pub fn insert_glyph_metrics(&mut self, key: GlyphMetricsKey, metrics: GlyphMetrics) {
        if !self.glyph_metrics.contains_key(&key) {
            while self.glyph_metrics.len() >= self.limits.max_glyph_metrics.max(1) {
                if let Some(old) = self.glyph_metrics_order.pop_front() {
                    self.glyph_metrics.remove(&old);
                } else {
                    break;
                }
            }
            self.glyph_metrics_order.push_back(key);
        }
        self.glyph_metrics.insert(key, metrics);
    }

    pub fn get_shaped_run(&self, key: &ShapedRunKey) -> Option<Arc<ShapedRun>> {
        self.shaped_runs.get(key).cloned()
    }

    pub fn insert_shaped_run(&mut self, key: ShapedRunKey, run: Arc<ShapedRun>) {
        if !self.shaped_runs.contains_key(&key) {
            while self.shaped_runs.len() >= self.limits.max_shaped_runs.max(1) {
                if let Some(old) = self.shaped_runs_order.pop_front() {
                    self.shaped_runs.remove(&old);
                } else {
                    break;
                }
            }
            self.shaped_runs_order.push_back(key.clone());
        }
        self.shaped_runs.insert(key, run);
    }

    /// Incremental invalidation (§22): drops ONLY cached shaped runs belonging to `paragraph_id`,
    /// preserving all other paragraphs and font/glyph caches!
    pub fn invalidate_paragraph(&mut self, paragraph_id: StableNodeId) -> usize {
        let before = self.shaped_runs.len();
        self.shaped_runs
            .retain(|k, _| k.paragraph_id != Some(paragraph_id));
        self.shaped_runs_order
            .retain(|k| k.paragraph_id != Some(paragraph_id));
        before.saturating_sub(self.shaped_runs.len())
    }

    pub fn shaped_run_count(&self) -> usize {
        self.shaped_runs.len()
    }

    pub fn clear_all(&mut self) {
        self.font_metrics.clear();
        self.font_metrics_order.clear();
        self.glyph_metrics.clear();
        self.glyph_metrics_order.clear();
        self.shaped_runs.clear();
        self.shaped_runs_order.clear();
    }
}
