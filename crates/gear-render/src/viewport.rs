// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Virtualized Page Viewport Culling & Stale Render Cancellation (`gear-render` 1.0, §11).
//!
//! Computes ONLY visible pages + bounded overscan (e.g. ±1 page) so a 500-page document
//! paints at most 2–4 pages per frame with ZERO full-document texture allocation!

use std::sync::atomic::{AtomicU64, Ordering};

use gear_layout::{LayoutSnapshot, emu_to_px};

/// Visible + bounded overscan page index window `[render_start..render_end)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisiblePageWindow {
    pub first_visible: usize,
    pub last_visible: usize,
    pub render_start: usize,
    pub render_end: usize,
    pub generation: u64,
}

pub struct PageViewportScheduler {
    generation: AtomicU64,
    overscan_pages: usize,
}

impl Default for PageViewportScheduler {
    fn default() -> Self {
        Self::new(1)
    }
}

impl PageViewportScheduler {
    pub fn new(overscan_pages: usize) -> Self {
        Self {
            generation: AtomicU64::new(1),
            overscan_pages: overscan_pages.min(4),
        }
    }

    /// Cancels any older background page render work by advancing the monotonic generation.
    pub fn next_generation(&self) -> u64 {
        self.generation.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn current_generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    /// Computes which pages intersect `[scroll_y_px .. scroll_y_px + viewport_h_px]` in O(pages)
    /// without touching page content or glyphs.
    pub fn compute_visible_window(
        &self,
        snapshot: &LayoutSnapshot,
        scroll_y_px: f64,
        viewport_h_px: f64,
        page_gap_px: f64,
        dpi: f64,
        zoom: f64,
    ) -> Option<VisiblePageWindow> {
        if snapshot.pages.is_empty() {
            return None;
        }
        let view_top = scroll_y_px.max(0.0);
        let view_bot = view_top + viewport_h_px.max(1.0);

        let mut y = 0.0f64;
        let mut first_vis = None;
        let mut last_vis = 0usize;

        for (idx, page) in snapshot.pages.iter().enumerate() {
            let h = emu_to_px(page.geometry.page_size.height, dpi, zoom).max(1.0);
            let page_bot = y + h;
            if page_bot >= view_top && y <= view_bot {
                if first_vis.is_none() {
                    first_vis = Some(idx);
                }
                last_vis = idx;
            }
            y = page_bot + page_gap_px;
        }

        let first = first_vis.unwrap_or(0);
        let last = last_vis.max(first).min(snapshot.pages.len() - 1);
        let render_start = first.saturating_sub(self.overscan_pages);
        let render_end = (last + 1 + self.overscan_pages).min(snapshot.pages.len());

        Some(VisiblePageWindow {
            first_visible: first,
            last_visible: last,
            render_start,
            render_end,
            generation: self.current_generation(),
        })
    }
}
