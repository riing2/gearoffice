// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Virtualized Native PDF Viewer Controller & Bounded Page Cache (`gear-pdf-ui` 1.0, §2).
//!
//! Supports continuous scrolling, single-page view, zoom, fit-width/fit-page, bounded thumbnails,
//! bookmarks, on-demand text search, text selection/copy, and print geometry without loading the
//! entire PDF into RAM.

use std::collections::{HashMap, VecDeque};
use std::ops::RangeInclusive;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use gear_pdf::{
    EditableTextObject, GearPdfPageDisplayList, PdfDocument, PdfError, PdfOutlineItem, PdfRect,
    extract_editable_text_objects,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdfViewMode {
    ContinuousScroll,
    SinglePage,
    FitWidth,
    FitPage,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PdfSearchHit {
    pub page_index: usize,
    pub object_index: usize,
    pub bounds_pt: PdfRect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PdfTextSelection {
    pub page_index: usize,
    pub selected_object_indices: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PdfPrintPageSpec {
    pub page_index: usize,
    pub width_pt: f64,
    pub height_pt: f64,
    pub rotate_degrees: i32,
}

#[derive(Clone, Debug)]
struct CachedPageEntry {
    revision: u64,
    text_objects: Vec<EditableTextObject>,
    estimated_bytes: usize,
}

/// Byte-budgeted LRU cache for rendered `GearPdfPageDisplayList` snapshots (GearPDF 3.0, §4).
#[derive(Debug)]
pub struct BoundedDisplayListCache {
    max_bytes: usize,
    current_bytes: usize,
    entries: HashMap<usize, (u64, Arc<GearPdfPageDisplayList>, usize)>,
    lru_order: VecDeque<usize>,
}

impl BoundedDisplayListCache {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            max_bytes: max_bytes.max(256 * 1024),
            current_bytes: 0,
            entries: HashMap::new(),
            lru_order: VecDeque::new(),
        }
    }

    pub fn current_bytes(&self) -> usize {
        self.current_bytes
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&mut self, page_index: usize, expected_revision: u64) -> Option<Arc<GearPdfPageDisplayList>> {
        let hit = self
            .entries
            .get(&page_index)
            .filter(|(rev, _, _)| *rev == expected_revision)
            .map(|(_, dl, _)| dl.clone())?;
        self.lru_order.retain(|&p| p != page_index);
        self.lru_order.push_back(page_index);
        Some(hit)
    }

    pub fn insert(&mut self, page_index: usize, revision: u64, dl: Arc<GearPdfPageDisplayList>) {
        self.invalidate_page(page_index);
        let est = dl.approx_memory_bytes.max(1024);
        while self.current_bytes + est > self.max_bytes {
            let Some(oldest) = self.lru_order.pop_front() else {
                break;
            };
            if let Some((_, _, bytes)) = self.entries.remove(&oldest) {
                self.current_bytes = self.current_bytes.saturating_sub(bytes);
            }
        }
        self.current_bytes += est;
        self.entries.insert(page_index, (revision, dl, est));
        self.lru_order.push_back(page_index);
    }

    pub fn invalidate_page(&mut self, page_index: usize) {
        if let Some((_, _, bytes)) = self.entries.remove(&page_index) {
            self.current_bytes = self.current_bytes.saturating_sub(bytes);
        }
        self.lru_order.retain(|&p| p != page_index);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.lru_order.clear();
        self.current_bytes = 0;
    }
}

/// Byte-budgeted LRU cache for decoded page text objects / render artifacts (§2).
/// Prevents unbounded RAM growth on 1,000+ page or scanned PDFs.
#[derive(Debug)]
pub struct BoundedPageCache {
    max_bytes: usize,
    current_bytes: usize,
    entries: HashMap<usize, CachedPageEntry>,
    lru_order: VecDeque<usize>,
}

impl BoundedPageCache {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            max_bytes: max_bytes.max(64 * 1024),
            current_bytes: 0,
            entries: HashMap::new(),
            lru_order: VecDeque::new(),
        }
    }

    pub fn current_bytes(&self) -> usize {
        self.current_bytes
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&mut self, page_index: usize, expected_revision: u64) -> Option<&[EditableTextObject]> {
        let valid = self
            .entries
            .get(&page_index)
            .is_some_and(|e| e.revision == expected_revision);
        if !valid {
            return None;
        }
        self.touch(page_index);
        self.entries
            .get(&page_index)
            .map(|e| e.text_objects.as_slice())
    }

    pub fn insert(
        &mut self,
        page_index: usize,
        revision: u64,
        text_objects: Vec<EditableTextObject>,
    ) {
        self.invalidate_page(page_index);
        let est = text_objects
            .iter()
            .map(|o| o.text.len() + 128)
            .sum::<usize>()
            .max(256);
        while self.current_bytes + est > self.max_bytes {
            let Some(oldest) = self.lru_order.pop_front() else {
                break;
            };
            if let Some(removed) = self.entries.remove(&oldest) {
                self.current_bytes = self.current_bytes.saturating_sub(removed.estimated_bytes);
            }
        }
        self.current_bytes += est;
        self.entries.insert(
            page_index,
            CachedPageEntry {
                revision,
                text_objects,
                estimated_bytes: est,
            },
        );
        self.lru_order.push_back(page_index);
    }

    pub fn invalidate_page(&mut self, page_index: usize) {
        if let Some(removed) = self.entries.remove(&page_index) {
            self.current_bytes = self.current_bytes.saturating_sub(removed.estimated_bytes);
        }
        self.lru_order.retain(|&p| p != page_index);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.lru_order.clear();
        self.current_bytes = 0;
    }

    fn touch(&mut self, page_index: usize) {
        self.lru_order.retain(|&p| p != page_index);
        self.lru_order.push_back(page_index);
    }
}

/// Virtualized PDF viewer controller managing scroll, zoom, visible page window, search,
/// selection/copy, thumbnails, bookmarks, and print specs (§2).
pub struct PdfViewerController {
    pub mode: PdfViewMode,
    pub zoom_percent: f64,
    pub scroll_y_pt: f64,
    pub viewport_width_pt: f64,
    pub viewport_height_pt: f64,
    pub page_gap_pt: f64,
    pub active_page_index: usize,
    pub selection: Option<PdfTextSelection>,
    pub cache: BoundedPageCache,
    /// Bounded LRU cache for lazily rendered native `GearPdfPageDisplayList` pages (GearPDF 3.0, §4).
    pub render_cache: BoundedDisplayListCache,
}

impl Default for PdfViewerController {
    fn default() -> Self {
        Self {
            mode: PdfViewMode::ContinuousScroll,
            zoom_percent: 100.0,
            scroll_y_pt: 0.0,
            viewport_width_pt: 1000.0,
            viewport_height_pt: 800.0,
            page_gap_pt: 16.0,
            active_page_index: 0,
            selection: None,
            cache: BoundedPageCache::new(32 * 1024 * 1024),
            render_cache: BoundedDisplayListCache::new(32 * 1024 * 1024),
        }
    }
}

impl PdfViewerController {
    /// Lazily renders and caches ONLY the requested page without altering `scroll_y_pt` (§4).
    pub fn render_page_cached(
        &mut self,
        doc: &PdfDocument,
        page_index: usize,
        revision: u64,
        cancel: Option<&AtomicBool>,
    ) -> Result<Arc<GearPdfPageDisplayList>, PdfError> {
        if let Some(hit) = self.render_cache.get(page_index, revision) {
            return Ok(hit);
        }
        let dl = Arc::new(doc.render_page_native(page_index, cancel)?);
        if !dl.cancelled {
            self.render_cache.insert(page_index, revision, dl.clone());
        }
        Ok(dl)
    }
    pub fn set_zoom_percent(&mut self, zoom: f64) {
        self.zoom_percent = zoom.clamp(25.0, 500.0);
    }

    pub fn fit_width(&mut self, doc: &PdfDocument) {
        self.mode = PdfViewMode::FitWidth;
        if let Some(p) = doc.pages.get(self.active_page_index) {
            let box_rect = p.crop_box.unwrap_or(p.media_box);
            let w = box_rect.width_pt().max(1.0);
            self.set_zoom_percent((self.viewport_width_pt * 0.92 / w) * 100.0);
        }
    }

    pub fn fit_page(&mut self, doc: &PdfDocument) {
        self.mode = PdfViewMode::FitPage;
        if let Some(p) = doc.pages.get(self.active_page_index) {
            let box_rect = p.crop_box.unwrap_or(p.media_box);
            let zw = (self.viewport_width_pt * 0.92 / box_rect.width_pt().max(1.0)) * 100.0;
            let zh = (self.viewport_height_pt * 0.92 / box_rect.height_pt().max(1.0)) * 100.0;
            self.set_zoom_percent(zw.min(zh));
        }
    }

    /// Computes exact visible page range + bounded overscan without decoding off-screen pages (§2).
    pub fn visible_page_range(
        &self,
        doc: &PdfDocument,
        overscan_pages: usize,
    ) -> Option<RangeInclusive<usize>> {
        if doc.pages.is_empty() {
            return None;
        }
        if self.mode == PdfViewMode::SinglePage {
            let idx = self.active_page_index.min(doc.pages.len() - 1);
            return Some(idx..=idx);
        }
        let scale = self.zoom_percent / 100.0;
        let view_top = self.scroll_y_pt.max(0.0);
        let view_bottom = view_top + self.viewport_height_pt.max(1.0);

        let mut y = 0.0;
        let mut first_vis = None;
        let mut last_vis = 0usize;
        for (idx, p) in doc.pages.iter().enumerate() {
            let h = p.crop_box.unwrap_or(p.media_box).height_pt() * scale;
            let page_top = y;
            let page_bottom = y + h;
            if page_bottom >= view_top && page_top <= view_bottom {
                if first_vis.is_none() {
                    first_vis = Some(idx);
                }
                last_vis = idx;
            }
            y = page_bottom + self.page_gap_pt;
            if page_top > view_bottom {
                break;
            }
        }
        let start = first_vis
            .unwrap_or(self.active_page_index.min(doc.pages.len() - 1))
            .saturating_sub(overscan_pages);
        let end = (last_vis + overscan_pages).min(doc.pages.len() - 1);
        Some(start..=end)
    }

    /// Bounded thumbnail window around `active_page_index` (§2).
    pub fn thumbnail_window(
        &self,
        doc: &PdfDocument,
        max_thumbnails: usize,
    ) -> Option<RangeInclusive<usize>> {
        if doc.pages.is_empty() {
            return None;
        }
        let half = max_thumbnails / 2;
        let start = self.active_page_index.saturating_sub(half);
        let end = (start + max_thumbnails.saturating_sub(1)).min(doc.pages.len() - 1);
        Some(start..=end)
    }

    /// Reads text objects for `page_index` using the bounded LRU cache.
    pub fn page_text_objects(
        &mut self,
        doc: &PdfDocument,
        page_index: usize,
        revision: u64,
    ) -> Result<Vec<EditableTextObject>, gear_pdf::PdfError> {
        if let Some(cached) = self.cache.get(page_index, revision) {
            return Ok(cached.to_vec());
        }
        let stream = doc.decode_page_content_stream(page_index)?;
        let objs = extract_editable_text_objects(&stream, None);
        self.cache.insert(page_index, revision, objs.clone());
        Ok(objs)
    }

    /// On-demand text search across pages with bounded result cap (never caches whole PDF).
    pub fn search_text(
        &self,
        doc: &PdfDocument,
        query: &str,
        case_sensitive: bool,
        max_hits: usize,
    ) -> Vec<PdfSearchHit> {
        if query.is_empty() || max_hits == 0 {
            return Vec::new();
        }
        let needle = if case_sensitive {
            query.to_string()
        } else {
            query.to_lowercase()
        };
        let mut hits = Vec::new();
        for p in &doc.pages {
            let Ok(stream) = doc.decode_page_content_stream(p.page_index) else {
                continue;
            };
            let objs = extract_editable_text_objects(&stream, None);
            for obj in objs {
                let matched = if case_sensitive {
                    obj.text.contains(&needle)
                } else {
                    obj.text.to_lowercase().contains(&needle)
                };
                if matched {
                    hits.push(PdfSearchHit {
                        page_index: p.page_index,
                        object_index: obj.object_index,
                        bounds_pt: obj.bounds,
                    });
                    if hits.len() >= max_hits {
                        return hits;
                    }
                }
            }
        }
        hits
    }

    /// Copies the currently selected text objects in visual order (§2).
    pub fn copy_selected_text(
        &mut self,
        doc: &PdfDocument,
        revision: u64,
    ) -> Option<String> {
        let sel = self.selection.clone()?;
        let objs = self.page_text_objects(doc, sel.page_index, revision).ok()?;
        let mut out = Vec::new();
        for idx in sel.selected_object_indices {
            if let Some(obj) = objs.get(idx) {
                out.push(obj.text.as_str());
            }
        }
        if out.is_empty() {
            None
        } else {
            Some(out.join(" "))
        }
    }

    /// Bookmarks / outline list (progressive placeholder until full `/Outlines` tree decode).
    pub fn bookmarks(&self, _doc: &PdfDocument) -> Vec<PdfOutlineItem> {
        Vec::new()
    }

    /// Builds exact per-page print specifications from authoritative PDF geometry (§2).
    pub fn print_plan(&self, doc: &PdfDocument) -> Vec<PdfPrintPageSpec> {
        doc.pages
            .iter()
            .map(|p| {
                let r = p.crop_box.unwrap_or(p.media_box);
                PdfPrintPageSpec {
                    page_index: p.page_index,
                    width_pt: r.width_pt(),
                    height_pt: r.height_pt(),
                    rotate_degrees: p.rotate_degrees,
                }
            })
            .collect()
    }
}
