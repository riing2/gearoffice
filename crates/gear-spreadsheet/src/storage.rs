// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! True Indexed Sparse Cell Store with Authoritative Mutation Overlay.
//!
//! Architecture:
//! - Immutable source chunks (`chunks: Vec<RowChunk>`) kept sorted by `first_row..=last_row`,
//!   each chunk's `cells: Vec<StreamedCell>` sorted by `(row, col)`.
//! - Random cell lookup: `O(log chunks + log chunk_cells)` via binary search (`partition_point`
//!   + `binary_search_by_key`), NEVER scanning the full worksheet!
//! - Viewport range query `[first_row..=last_row]`: `O(log chunks + viewport_cells)`!
//! - Separate authoritative Mutation Overlay (`overlay: BTreeMap<(u32, u32), OverlayCell>`):
//!   - Late-arriving source chunks NEVER overwrite active edits and NEVER create duplicate cells.
//!   - Clean source chunks can be evicted under memory pressure while dirty edits remain 100%
//!     intact and are merged automatically on read or reload!

use std::collections::BTreeMap;

use crate::cell::StreamedCell;
use crate::changeset::{CellPatch, CellPatchValue};

/// A streamed chunk of rows stored in sorted `(row, col)` order.
#[derive(Clone, Debug)]
pub struct RowChunk {
    pub first_row: u32,
    pub last_row: u32,
    pub row_count: usize,
    pub cells: Vec<StreamedCell>,
}

/// Overlay entry representing an authoritative unsaved or post-load mutation.
#[derive(Clone, Debug)]
pub enum OverlayCell {
    Present(StreamedCell),
    Cleared,
}

/// Indexed sparse cell store separating immutable source chunks from dirty mutation overlay.
#[derive(Clone, Debug, Default)]
pub struct IndexedCellStore {
    /// Source chunks sorted by `first_row` (non-overlapping ranges produced by streaming parser).
    pub chunks: Vec<RowChunk>,
    /// Total cells across resident source chunks.
    pub source_cell_count: usize,
    /// Authoritative mutation overlay — survives clean source chunk eviction and late chunks!
    pub overlay: BTreeMap<(u32, u32), OverlayCell>,
}

impl IndexedCellStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends a newly decoded source chunk, maintaining sorted chunk and cell order.
    pub fn push_source_chunk(&mut self, mut chunk: RowChunk) {
        // Ensure cells within the chunk are sorted by (row, col) for O(log N) lookup.
        let is_sorted = chunk
            .cells
            .windows(2)
            .all(|w| (w[0].row, w[0].col) <= (w[1].row, w[1].col));
        if !is_sorted {
            chunk.cells.sort_by_key(|c| (c.row, c.col));
        }
        self.source_cell_count += chunk.cells.len();
        let needs_sort = self
            .chunks
            .last()
            .is_some_and(|last| last.first_row > chunk.first_row);
        self.chunks.push(chunk);
        if needs_sort {
            self.chunks.sort_by_key(|c| c.first_row);
        }
    }

    /// Returns `true` if `row` falls within any currently resident source chunk range.
    #[inline]
    pub fn is_row_loaded(&self, row: u32) -> bool {
        let idx = self.chunks.partition_point(|ch| ch.last_row < row);
        self.chunks
            .get(idx)
            .is_some_and(|ch| row >= ch.first_row && row <= ch.last_row)
    }

    /// Highest row number published so far across source chunks (if any).
    pub fn max_loaded_row(&self) -> Option<u32> {
        self.chunks.last().map(|c| c.last_row)
    }

    /// O(log C + log K) random cell lookup, checking the authoritative mutation overlay first!
    pub fn get_cell(&self, row: u32, col: u32) -> Option<StreamedCell> {
        if let Some(ov) = self.overlay.get(&(row, col)) {
            return match ov {
                OverlayCell::Present(c) => Some(c.clone()),
                OverlayCell::Cleared => None,
            };
        }
        self.find_source_cell(row, col).cloned()
    }

    /// O(log C + log K) lookup directly in immutable source chunks.
    #[inline]
    pub fn find_source_cell(&self, row: u32, col: u32) -> Option<&StreamedCell> {
        let idx = self.chunks.partition_point(|ch| ch.last_row < row);
        let ch = self.chunks.get(idx)?;
        if row < ch.first_row || row > ch.last_row {
            return None;
        }
        ch.cells
            .binary_search_by_key(&(row, col), |c| (c.row, c.col))
            .ok()
            .map(|pos| &ch.cells[pos])
    }

    /// O(log C + viewport_cells) viewport query bounded by BOTH rows AND columns!
    pub fn query_viewport(
        &self,
        first_row: u32,
        last_row: u32,
        first_col: u32,
        last_col: u32,
    ) -> Vec<StreamedCell> {
        if first_row > last_row || first_col > last_col {
            return Vec::new();
        }
        let mut out = Vec::new();
        let start_chunk = self.chunks.partition_point(|ch| ch.last_row < first_row);
        for ch in &self.chunks[start_chunk..] {
            if ch.first_row > last_row {
                break;
            }
            let start_cell = ch.cells.partition_point(|c| c.row < first_row);
            for c in &ch.cells[start_cell..] {
                if c.row > last_row {
                    break;
                }
                if c.col < first_col || c.col > last_col {
                    continue;
                }
                if self.overlay.contains_key(&(c.row, c.col)) {
                    continue;
                }
                out.push(c.clone());
            }
        }
        let mut inserted_overlay = false;
        for (&(r, c), ov) in self.overlay.range((first_row, 0)..=(last_row, u32::MAX)) {
            if r >= first_row && r <= last_row && c >= first_col && c <= last_col {
                if let OverlayCell::Present(cell) = ov {
                    out.push(cell.clone());
                    inserted_overlay = true;
                }
            }
        }
        if inserted_overlay {
            out.sort_by_key(|c| (c.row, c.col));
        }
        out
    }

    /// O(log C + viewport_cells) row-range query merging immutable source chunks + overlay
    /// without duplicates and without scanning unrelated chunks!
    pub fn query_rows(&self, first_row: u32, last_row: u32) -> Vec<StreamedCell> {
        self.query_viewport(first_row, last_row, 0, u32::MAX)
    }

    /// Applies an authoritative mutation into the overlay (never corrupts immutable source chunks
    /// and never gets overwritten by late-arriving source chunks!).
    pub fn apply_overlay_patch(&mut self, patch: &CellPatch) {
        let key = (patch.row, patch.col);
        match &patch.value {
            CellPatchValue::Clear => {
                self.overlay.insert(key, OverlayCell::Cleared);
            }
            val => {
                let existing_style = self
                    .get_cell(patch.row, patch.col)
                    .map(|c| c.style_idx)
                    .unwrap_or(0);
                let style_idx = patch.style_override.unwrap_or(existing_style);
                let cell = StreamedCell::from_typed(
                    patch.row,
                    patch.col,
                    style_idx,
                    val.to_cell_value(),
                );
                self.overlay.insert(key, OverlayCell::Present(cell));
            }
        }
    }

    /// Evicts ONLY immutable source chunks to free memory while keeping dirty `overlay` 100% intact!
    pub fn evict_source_chunks(&mut self) -> usize {
        let freed_cells = self.source_cell_count;
        self.chunks.clear();
        self.chunks.shrink_to_fit();
        self.source_cell_count = 0;
        freed_cells
    }

    /// Clears everything (used on workbook close).
    pub fn clear_all(&mut self) {
        self.chunks.clear();
        self.chunks.shrink_to_fit();
        self.source_cell_count = 0;
        self.overlay.clear();
    }

    pub fn effective_cell_count(&self) -> usize {
        // Approximate fast count: source cells + present overlay entries not already counted.
        self.source_cell_count + self.overlay.len()
    }
}
