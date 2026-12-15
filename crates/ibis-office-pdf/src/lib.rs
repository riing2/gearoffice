// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc. and masanork (contributed under the ibisOffice CLA, https://github.com/ibisjp/ibis-office/issues/235)
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! GPUI PDF viewer state and rendering bridge over [`ibis_pdf`].

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};

use gpui_kit::{App, Bounds, Pixels, Point, RenderImage, Window, px, size};
#[cfg(feature = "legacy-ofd")]
use ibis_ofd::OfdContainer;
use ibis_xps::XpsContainer;
use ibis_pdf::interpret::interpret_page_scene;
use ibis_pdf::scene::{PageInfo, PageScene, collect_pages};
use ibis_pdf::signature::{SignatureRecord, inspect_signatures};
use ibis_pdf::{PdfContainer, Result};

pub mod editor;
pub mod engine;
pub mod font_fidelity;
pub mod intelligence;
pub mod native_canvas;
pub mod render;
pub mod sign;
pub mod stream_edit;
pub mod markdown;
pub mod text;
pub use editor::PdfDocument;
/// How a page's text is laid out by the Markdown and text exports (`--text-layout`).
pub use ibis_pdf::text_layout::TextLayout;

#[derive(Clone)]
pub(crate) enum ViewerSource {
    Empty,
    Pdf(Arc<Mutex<PdfContainer>>),
    #[cfg(feature = "legacy-ofd")]
    Ofd(Arc<OfdContainer>),
    Xps(Arc<XpsContainer>),
    #[cfg(feature = "legacy-xdw")]
    Xdw(Arc<ibis_xdw::XdwContainer>),
}

/// A character of the document: the page and its place in the page's text (the order the text is in the file).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    pub page: usize,
    pub index: usize,
}

/// The text picked with the pointer: from where the press was to where the pointer is (either may come first).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: Pos,
    pub focus: Pos,
}

impl Selection {
    pub fn ordered(self) -> (Pos, Pos) {
        (self.anchor.min(self.focus), self.anchor.max(self.focus))
    }
}

/// A place the search found: the page and the characters `[start, end)` of its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FindMatch {
    pub page: usize,
    pub start: usize,
    pub end: usize,
}

/// Maximum interpreted PDF page scenes kept resident in RAM (count + byte budget).
const MAX_CACHED_PDF_SCENES: usize = 24;
/// Tighter scene budget for scanned DocuWorks (XDW) pages which hold large raster bitmaps.
const MAX_CACHED_XDW_SCENES: usize = 4;
/// Byte budget for cached `PageScene` display lists + embedded RGBA buffers (64 MB).
const MAX_SCENE_CACHE_BYTES: usize = 64 * 1024 * 1024;
/// Byte budget for rasterized GPU page bitmaps (96 MB RAM/VRAM).
const MAX_BITMAP_CACHE_BYTES: usize = 96 * 1024 * 1024;

/// Per-page off-thread rasterization lifecycle scoped to `(document_id, page_index, revision)`.
///
/// Prevents infinite raster re-enqueueing for `Unsupported` pages (uses exact vector fallback)
/// and applies bounded exponential backoff for transient `Failed` errors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageRenderStatus {
    Pending {
        generation: u64,
    },
    Ready,
    Unsupported {
        revision: u64,
    },
    Failed {
        revision: u64,
        attempts: u32,
        next_retry_at: std::time::Instant,
    },
}

const MAX_RENDER_RETRIES: u32 = 3;

/// Outcome of attempting to paint a cached page bitmap on the UI thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BitmapPaintResult {
    /// Painted exact-resolution GPU bitmap for `(page, revision, scale, dpi)`.
    Exact,
    /// Painted a previous-resolution bitmap smoothly scaled to avoid white flash;
    /// caller should schedule an async re-rasterization at the new `(scale, dpi)`.
    StaleScaleNeedsRender,
    /// No bitmap cached yet; caller should schedule async decode+rasterization.
    Miss,
}

fn estimate_scene_bytes(scene: &PageScene) -> usize {
    let mut total = std::mem::size_of::<PageScene>()
        + scene.display_list.len() * std::mem::size_of::<ibis_pdf::DisplayCmd>();
    for cmd in &scene.display_list {
        match cmd {
            ibis_pdf::DisplayCmd::DrawImage { rgba, .. } => total += rgba.len(),
            ibis_pdf::DisplayCmd::DrawPath { commands, .. } => {
                total += commands.len() * std::mem::size_of::<ibis_pdf::scene::PathCmd>();
            }
            ibis_pdf::DisplayCmd::DrawGlyphRun { text, .. }
            | ibis_pdf::DisplayCmd::DrawStyledGlyphRun { text, .. } => total += text.len(),
            _ => {}
        }
    }
    total
}

/// Viewer state for an open PDF or OFD document (byte-budgeted LRU page scene & GPU bitmap cache).
pub struct PdfViewerState {
    source: ViewerSource,
    pub pages: Vec<PageInfo>,
    pub signatures: Vec<SignatureRecord>,
    ofd_signature_status: Option<String>,
    /// Stable monotonic document identity used to reject stale background worker results.
    pub document_id: u64,
    /// Monotonic document revision bumped on live reload/edit invalidation.
    pub revision: u64,
    /// Live viewport zoom bucket (`scale * 100`), DPI bucket (`dpi * 100`), and monotonic generation.
    pub active_scale_pct: u32,
    pub active_dpi_pct: u32,
    pub viewport_generation: u64,
    page_render_status: HashMap<usize, PageRenderStatus>,
    scene_cache: HashMap<usize, (Arc<PageScene>, usize)>,
    scene_lru: VecDeque<usize>,
    scene_bytes: usize,
    bitmap_cache: HashMap<usize, render::RasterizedPageBitmap>,
    bitmap_lru: VecDeque<usize>,
    bitmap_bytes: usize,
    /// Cached cumulative page top offsets (relative to origin `0.0`) for `O(1)` lookup & `O(log N)` culling.
    cached_page_tops: Vec<f32>,
    cached_page_tops_scale: f32,
    cached_page_tops_gap: f32,
    image_cache: HashMap<(usize, usize), Option<Arc<RenderImage>>>,
    last_edited_pages: HashSet<usize>,
    pub zoom: f32,
    pub current_page: usize,
    /// The text picked, if any (it is looked at and copied; the file is not changed).
    pub selection: Option<Selection>,
    /// The places the last search found, and the one shown.
    pub find_matches: Vec<FindMatch>,
    pub find_current: Option<usize>,
    /// The text the places were looked for by.
    pub find_query: String,
    /// Whether some page has text (a picked, copied, searched document): found by reading the pages once, and remembered (`has_text`).
    text_found: Option<bool>,
}

impl PdfViewerState {
    /// Empty viewer state used as a non-panicking placeholder while loading.
    pub fn empty() -> Self {
        static NEXT_VIEWER_DOC_ID: std::sync::atomic::AtomicU64 =
            std::sync::atomic::AtomicU64::new(1);
        Self {
            source: ViewerSource::Empty,
            pages: Vec::new(),
            signatures: Vec::new(),
            ofd_signature_status: None,
            document_id: NEXT_VIEWER_DOC_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            revision: 0,
            active_scale_pct: 100,
            active_dpi_pct: 100,
            viewport_generation: 1,
            page_render_status: HashMap::new(),
            scene_cache: HashMap::new(),
            scene_lru: VecDeque::new(),
            scene_bytes: 0,
            bitmap_cache: HashMap::new(),
            bitmap_lru: VecDeque::new(),
            bitmap_bytes: 0,
            cached_page_tops: Vec::new(),
            cached_page_tops_scale: -1.0,
            cached_page_tops_gap: -1.0,
            image_cache: HashMap::new(),
            last_edited_pages: HashSet::new(),
            zoom: 1.0,
            current_page: 0,
            selection: None,
            find_matches: Vec::new(),
            find_current: None,
            find_query: String::new(),
            text_found: None,
        }
    }

    /// Open a PDF or OFD container, resolving page metadata and signature counts
    /// without eagerly interpreting page content streams.
    pub fn open(bytes: impl Into<Arc<[u8]>>) -> Result<Self> {
        Self::open_with_password(bytes, None)
    }

    /// Same as [`Self::open`], decrypting password-protected PDFs when `password` is provided.
    pub fn open_with_password(bytes: impl Into<Arc<[u8]>>, password: Option<&str>) -> Result<Self> {
        let raw: Arc<[u8]> = bytes.into();
        #[cfg(feature = "legacy-xdw")]
        if ibis_xdw::is_xdw(&raw) {
            let xdw = ibis_xdw::XdwContainer::from_bytes(raw.clone())?;
            return Ok(Self {
                pages: xdw.page_infos(),
                source: ViewerSource::Xdw(Arc::new(xdw)),
                ..Self::empty()
            });
        }
        #[cfg(feature = "legacy-ofd")]
        if ibis_ofd::is_ofd(&raw) {
            let ofd = OfdContainer::from_bytes(raw).map_err(|e| ibis_pdf::Error::new(e.to_string()))?;
            let pages = ofd.page_infos();
            let ofd_signature_status = ofd.signature_summary().map(|(n, outcome)| signature_text(n, Some(outcome)));
            return Ok(Self {
                source: ViewerSource::Ofd(Arc::new(ofd)),
                pages,
                ofd_signature_status,
                ..Self::empty()
            });
        }
        if ibis_xps::is_xps(&raw) {
            let xps = XpsContainer::from_bytes(raw).map_err(|e| ibis_pdf::Error::new(e.to_string()))?;
            let pages = xps.page_infos();
            let sigs = xps.signature_count();
            let ofd_signature_status = (sigs > 0).then(|| signature_count_text(sigs));
            return Ok(Self {
                source: ViewerSource::Xps(Arc::new(xps)),
                pages,
                ofd_signature_status,
                ..Self::empty()
            });
        }
        let mut container = PdfContainer::from_bytes_with_password(raw, password)?;
        let pages = collect_pages(&mut container)?;
        let signatures = inspect_signatures(&mut container)?;
        Ok(Self {
            source: ViewerSource::Pdf(Arc::new(Mutex::new(container))),
            pages,
            signatures,
            ..Self::empty()
        })
    }

    pub fn is_xdw(&self) -> bool {
        #[cfg(feature = "legacy-xdw")]
        {
            matches!(self.source, ViewerSource::Xdw(_))
        }
        #[cfg(not(feature = "legacy-xdw"))]
        {
            false
        }
    }

    pub fn is_pdf(&self) -> bool {
        matches!(self.source, ViewerSource::Pdf(_))
    }

    /// Atomically reload the live PDF bytes after a native content-stream edit,
    /// invalidating all page scenes, GPU image caches, and text/search indices so
    /// GPUI immediately renders the real modified PDF with zero stale overlays.
    pub fn reload_pdf_bytes(&mut self, bytes: impl Into<Arc<[u8]>>) -> Result<()> {
        self.reload_pdf_bytes_dirty_pages(bytes, None)
    }

    /// Reload live PDF bytes while invalidating ONLY modified pages when page count is unchanged.
    /// Also invalidates any pages that were edited on the previous live sync (so Undo/Redo
    /// always refreshes the reverted page while keeping all untouched pages cached in RAM/VRAM).
    pub fn reload_pdf_bytes_dirty_pages(
        &mut self,
        bytes: impl Into<Arc<[u8]>>,
        dirty_pages: Option<&[usize]>,
    ) -> Result<()> {
        let raw: Arc<[u8]> = bytes.into();
        let mut container = PdfContainer::from_bytes(raw)?;
        let pages = collect_pages(&mut container)?;
        let signatures = inspect_signatures(&mut container)?;
        let same_page_count = pages.len() == self.pages.len();
        self.source = ViewerSource::Pdf(Arc::new(Mutex::new(container)));
        self.pages = pages;
        self.signatures = signatures;
        self.revision = self.revision.wrapping_add(1);
        if let Some(dirty) = dirty_pages.filter(|_| same_page_count) {
            let next_dirty: HashSet<usize> = dirty.iter().copied().collect();
            let to_invalidate: Vec<usize> = self
                .last_edited_pages
                .union(&next_dirty)
                .copied()
                .collect();
            for page_idx in to_invalidate {
                if let Some((_, bytes)) = self.scene_cache.remove(&page_idx) {
                    self.scene_bytes = self.scene_bytes.saturating_sub(bytes);
                }
                self.scene_lru.retain(|&p| p != page_idx);
                if let Some(bm) = self.bitmap_cache.remove(&page_idx) {
                    self.bitmap_bytes = self.bitmap_bytes.saturating_sub(bm.byte_size);
                }
                self.bitmap_lru.retain(|&p| p != page_idx);
                self.page_render_status.remove(&page_idx);
                self.image_cache.retain(|&(p, _), _| p != page_idx);
            }
            self.last_edited_pages = next_dirty;
        } else {
            self.scene_cache.clear();
            self.scene_lru.clear();
            self.scene_bytes = 0;
            self.bitmap_cache.clear();
            self.bitmap_lru.clear();
            self.bitmap_bytes = 0;
            self.page_render_status.clear();
            self.cached_page_tops.clear();
            self.cached_page_tops_scale = -1.0;
            self.scene_lru.clear();
            self.image_cache.clear();
            self.last_edited_pages.clear();
        }
        self.selection = None;
        self.text_found = None;
        if self.current_page >= self.pages.len() && !self.pages.is_empty() {
            self.current_page = self.pages.len() - 1;
        }
        let active_query = self.find_query.clone();
        if !active_query.is_empty() {
            self.run_find(&active_query);
        } else {
            self.find_matches.clear();
            self.find_current = None;
        }
        Ok(())
    }

    /// Number of page scenes currently resident in the bounded LRU cache.
    pub fn cached_scene_count(&self) -> usize {
        self.scene_cache.len()
    }

    /// Inspect content-stream spans and image placements for `page_index` on the active PDF.
    pub fn page_stream_info(&self, page_index: usize) -> Option<engine::PageStreamInfo> {
        let ViewerSource::Pdf(container) = &self.source else {
            return None;
        };
        let info = self.pages.get(page_index)?.clone();
        let mut guard = container.lock().expect("pdf container lock poisoned");
        stream_edit::extract_page_stream_info(&mut guard, &info).ok()
    }

    /// Inspect digital signature, DocMDP, and encryption permissions of the active PDF.
    pub fn protection_status(&self) -> engine::PdfProtectionStatus {
        let ViewerSource::Pdf(container) = &self.source else {
            return engine::PdfProtectionStatus::default();
        };
        let mut guard = container.lock().expect("pdf container lock poisoned");
        stream_edit::inspect_protection(&mut guard).unwrap_or_default()
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// Whether any page has a character that can be picked: the pages are read in order until one is found, and the answer is remembered (a
    /// scanned document of images has none: its Select all and Find stay grey).
    pub fn has_text(&mut self) -> bool {
        if let Some(found) = self.text_found {
            return found;
        }
        let found = (0..self.pages.len()).any(|page| !self.text_index(page).text_index.chars.is_empty());
        self.text_found = Some(found);
        found
    }

    /// The report of the signatures, in the words and the shape of the document screens' (`shell/signature.rs`): one block to a signature, then what was and was not looked at.
    /// A PDF's are compared by structure (the byte range against the revisions), an OFD's by SM3 digests and the SM2 value, an XPS's only counted.
    pub fn signature_report_text(&self) -> Option<String> {
        use ibis_office_shell::i18n::{format, text};
        let mut lines: Vec<String> = Vec::new();
        match &self.source {
            ViewerSource::Pdf(_) if !self.signatures.is_empty() => {
                for (i, record) in self.signatures.iter().enumerate() {
                    let result = match &record.status {
                        ibis_pdf::signature::ByteRangeStatus::CoversWholeFile => text("shell.signature.result.pdf-whole").to_string(),
                        ibis_pdf::signature::ByteRangeStatus::CoversRevisionWithSubsequentUpdates { revision, changed_objects } => {
                            format("shell.signature.result.pdf-later", &[("revision", revision), ("count", &changed_objects.len())])
                        }
                        ibis_pdf::signature::ByteRangeStatus::InvalidOrUnaligned => text("shell.signature.result.pdf-invalid").to_string(),
                    };
                    lines.push(format("shell.signature.report.head", &[("n", &(i + 1)), ("part", &record.field_name), ("result", &result)]));
                    if let Some(name) = &record.signer_name {
                        lines.push(format("shell.signature.report.pdf-signer", &[("name", name)]));
                    }
                    if let Some(reason) = &record.reason {
                        lines.push(format("shell.signature.report.pdf-reason", &[("reason", reason)]));
                    }
                    if let Some(filter) = &record.sub_filter {
                        let name = match filter {
                            ibis_pdf::signature::SubFilter::AdbePkcs7Detached => "adbe.pkcs7.detached".to_string(),
                            ibis_pdf::signature::SubFilter::AdbePkcs7Sha1 => "adbe.pkcs7.sha1".to_string(),
                            ibis_pdf::signature::SubFilter::EtsiCadesDetached => "ETSI.CAdES.detached".to_string(),
                            ibis_pdf::signature::SubFilter::EtsiRfc3161 => "ETSI.RFC3161".to_string(),
                            ibis_pdf::signature::SubFilter::Other(other) => other.clone(),
                        };
                        lines.push(format("shell.signature.report.pdf-format", &[("name", &name)]));
                    }
                }
                lines.push(String::new());
                lines.push(text("shell.signature.report.pdf-notice").to_string());
            }
            #[cfg(feature = "legacy-ofd")]
            ViewerSource::Ofd(ofd) if !ofd.signature_verifications().is_empty() => {
                use ibis_ofd::OfdSignatureCryptoResult as Crypto;
                for (i, v) in ofd.signature_verifications().iter().enumerate() {
                    let result = if !v.all_references_ok() || v.crypto == Crypto::Invalid {
                        text("shell.signature.result.mismatch")
                    } else if v.crypto == Crypto::Valid {
                        text("shell.signature.result.consistent")
                    } else {
                        text("shell.signature.result.uninspectable")
                    };
                    lines.push(format("shell.signature.report.head", &[("n", &(i + 1)), ("part", &v.id), ("result", &result)]));
                    if let Some(signer) = &v.subject_cn {
                        lines.push(format("shell.signature.report.signer", &[("name", signer)]));
                    }
                    let value = match &v.crypto {
                        Crypto::Valid => text("shell.signature.check.match").to_string(),
                        Crypto::Invalid => text("shell.signature.check.mismatch").to_string(),
                        Crypto::NoPublicKey => format("shell.signature.check.uninspectable", &[("reason", &text("shell.signature.reason.no-key"))]),
                        Crypto::Malformed(_) => format("shell.signature.check.uninspectable", &[("reason", &text("shell.signature.reason.bad-key"))]),
                        Crypto::Unsupported(what) => format("shell.signature.check.unsupported", &[("what", what)]),
                    };
                    lines.push(format("shell.signature.report.value", &[("state", &value)]));
                    lines.push(format("shell.signature.report.digests", &[("matched", &v.references_ok), ("total", &v.references_total)]));
                    lines.push(format("shell.signature.report.ofd-algorithms", &[("sig", &v.sig_algorithm), ("check", &v.check_algorithm)]));
                }
                lines.push(String::new());
                lines.push(text("shell.signature.report.notice").to_string());
            }
            ViewerSource::Xps(xps) if xps.signature_count() > 0 => {
                lines.push(format("shell.signature.report.xps-count", &[("count", &xps.signature_count())]));
                lines.push(String::new());
                lines.push(text("shell.signature.report.notice").to_string());
            }
            _ => return None,
        }
        Some(lines.join("\n"))
    }

    pub fn signature_status_text(&self) -> Option<String> {
        if let Some(status) = &self.ofd_signature_status {
            return Some(status.clone());
        }
        if self.signatures.is_empty() {
            None
        } else {
            Some(signature_count_text(self.signatures.len()))
        }
    }

    /// Lazily interpret and cache `page_index` with bounded LRU eviction so large
    /// multi-hundred-page PDFs stay within a predictable RAM/VRAM footprint.
    pub fn page_scene(&mut self, page_index: usize) -> Result<Arc<PageScene>> {
        if let Some((scene, _)) = self.scene_cache.get(&page_index) {
            if self.scene_lru.back() != Some(&page_index) {
                self.scene_lru.retain(|&p| p != page_index);
                self.scene_lru.push_back(page_index);
            }
            return Ok(scene.clone());
        }
        let scene = match &self.source {
            ViewerSource::Empty => return Err(ibis_pdf::Error::new("empty pdf viewer")),
            ViewerSource::Pdf(container) => {
                let mut guard = container.lock().unwrap_or_else(|e| {
                    log::error!("pdf container lock poisoned; recovering");
                    e.into_inner()
                });
                Arc::new(interpret_page_scene(&mut guard, page_index)?)
            }
            #[cfg(feature = "legacy-ofd")]
            ViewerSource::Ofd(ofd) => Arc::new(
                ofd.interpret_page_scene(page_index)
                    .map_err(|e| ibis_pdf::Error::new(e.to_string()))?,
            ),
            #[cfg(feature = "legacy-xdw")]
            ViewerSource::Xdw(xdw) => match xdw.interpret_page_scene(page_index) {
                Ok(scene) => Arc::new(scene),
                Err(error) => {
                    let info = self.pages.get(page_index).cloned().ok_or_else(|| error.clone())?;
                    let title = ibis_office_shell::i18n::text("xdw.page-error").to_string();
                    let display_list = [(title, 40.0), (error.to_string(), 60.0)]
                        .into_iter()
                        .map(|(text, y)| ibis_pdf::DisplayCmd::DrawGlyphRun {
                            text, origin: (24.0, y), font_size: 12.0, rgba: [80, 80, 80, 255],
                        }).collect();
                    Arc::new(PageScene { info, display_list, text_index: Default::default() })
                }
            },
            ViewerSource::Xps(xps) => Arc::new(
                xps.interpret_page_scene(page_index)
                    .map_err(|e| ibis_pdf::Error::new(e.to_string()))?,
            ),
        };
        self.insert_cached_scene(page_index, scene.clone());
        Ok(scene)
    }

    /// The page's text with the place of each character (empty when a page cannot be read).
    fn text_index(&mut self, page: usize) -> Arc<PageScene> {
        self.page_scene(page).unwrap_or_else(|_| {
            let info = self.pages.get(page).cloned().expect("a page of the document");
            Arc::new(PageScene { info, display_list: Vec::new(), text_index: Default::default() })
        })
    }

    /// The character at the point of a page (in page points), the nearest when none is under it.
    pub fn hit(&mut self, page: usize, x: f32, y: f32) -> Option<Pos> {
        if page >= self.pages.len() {
            return None;
        }
        let scene = self.text_index(page);
        scene.text_index.hit(x, y).map(|index| Pos { page, index })
    }

    /// The characters of the selection on `page`: the first and the last (both picked).
    pub fn selected_range(&mut self, page: usize) -> Option<(usize, usize)> {
        let (a, b) = self.selection?.ordered();
        if page < a.page || page > b.page {
            return None;
        }
        let len = self.text_index(page).text_index.chars.len();
        if len == 0 {
            return None;
        }
        let first = if page == a.page { a.index } else { 0 };
        let last = if page == b.page { b.index } else { len - 1 };
        Some((first.min(len - 1), last.min(len - 1)))
    }

    /// The text of the selection, a line break between lines and a blank line between pages.
    pub fn selected_text(&mut self) -> String {
        let Some(sel) = self.selection else { return String::new() };
        let (a, b) = sel.ordered();
        let mut parts = Vec::new();
        for page in a.page..=b.page.min(self.pages.len().saturating_sub(1)) {
            if let Some((first, last)) = self.selected_range(page) {
                parts.push(self.text_index(page).text_index.text_between(first, last));
            }
        }
        parts.join("\n\n")
    }

    /// Everything on the pages is picked.
    pub fn select_all(&mut self) {
        let (mut first, mut last) = (None, None);
        for page in 0..self.pages.len() {
            let n = self.text_index(page).text_index.chars.len();
            if n > 0 {
                first.get_or_insert(Pos { page, index: 0 });
                last = Some(Pos { page, index: n - 1 });
            }
        }
        self.selection = first.zip(last).map(|(anchor, focus)| Selection { anchor, focus });
    }

    /// Look for `query` on every page (without regard to case): the places are kept in the order of the pages. No place is the current one.
    pub fn run_find(&mut self, query: &str) {
        self.find_matches.clear();
        self.find_current = None;
        if query.is_empty() {
            return;
        }
        for page in 0..self.pages.len() {
            let found = self.text_index(page).text_index.find(query, false);
            self.find_matches.extend(found.into_iter().map(|(start, end)| FindMatch { page, start, end }));
        }
    }

    /// The next (or the previous) place the search found, round the end; the index of it.
    pub fn step_find(&mut self, forward: bool) -> Option<usize> {
        let n = self.find_matches.len();
        if n == 0 {
            return None;
        }
        let next = match (self.find_current, forward) {
            (None, true) => 0,
            (None, false) => n - 1,
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
        };
        self.find_current = Some(next);
        Some(next)
    }

    /// The box of a character of a page, in page points.
    pub fn char_rect(&mut self, page: usize, index: usize) -> Option<ibis_pdf::PdfRect> {
        self.text_index(page).text_index.chars.get(index).map(|c| c.rect_pt)
    }

    /// Paint a single page at `origin` using `scale` (pixels per PDF point).
    pub fn paint_page(
        &mut self,
        page_index: usize,
        origin: Point<Pixels>,
        scale: f32,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<()> {
        let scene = self.page_scene(page_index)?;
        let (rw, rh) = scene.info.render_dimensions();
        let bounds = Bounds::new(origin, size(px(rw * scale), px(rh * scale)));
        render::paint_page_scene(
            page_index,
            &scene,
            bounds,
            scale,
            &mut self.image_cache,
            window,
            cx,
        );
        Ok(())
    }

    /// Clones the thread-safe `ViewerSource` handle so `GearScheduler` workers can interpret
    /// PDF pages completely off the UI paint thread without holding `PdfViewerState`'s lock.
    pub(crate) fn source_handle(&self) -> ViewerSource {
        self.source.clone()
    }

    /// Returns `true` if `page_index` already has a decoded `PageScene` resident in LRU cache.
    pub fn has_cached_scene(&self, page_index: usize) -> bool {
        self.scene_cache.contains_key(&page_index)
    }

    /// Returns cached prefix-sum page top offsets (relative to `0.0`), recomputing ONLY
    /// when `scale`, `gap_px`, or `pages.len()` changes (`O(1)` on scroll frames!).
    pub fn ensure_page_tops(&mut self, scale: f32, gap_px: f32) -> &[f32] {
        let n = self.pages.len();
        let needs_rebuild = self.cached_page_tops.len() != n + 1
            || (self.cached_page_tops_scale - scale).abs() > 1e-4
            || (self.cached_page_tops_gap - gap_px).abs() > 1e-4;
        if needs_rebuild {
            self.cached_page_tops.clear();
            self.cached_page_tops.reserve(n + 1);
            let mut acc = 0.0f32;
            self.cached_page_tops.push(acc);
            for p in &self.pages {
                let (_, rh) = p.render_dimensions();
                acc += rh * scale + gap_px;
                self.cached_page_tops.push(acc);
            }
            self.cached_page_tops_scale = scale;
            self.cached_page_tops_gap = gap_px;
        }
        &self.cached_page_tops
    }

    /// Reuses the already-open [`PdfContainer`] inside `source` and already-resolved [`PageInfo`]
    /// to extract content-stream metadata off the UI thread with **zero** PDF byte copying!
    pub(crate) fn extract_stream_info_from_source(
        source: &ViewerSource,
        page_info: &PageInfo,
    ) -> Result<crate::engine::PageStreamInfo> {
        match source {
            ViewerSource::Pdf(container) => {
                let mut guard = container.lock().unwrap_or_else(|e| {
                    log::error!("pdf container lock poisoned during stream extraction; recovering");
                    e.into_inner()
                });
                stream_edit::extract_page_stream_info(&mut guard, page_info)
            }
            _ => Ok(crate::engine::PageStreamInfo::default()),
        }
    }

    /// Interprets a page scene purely from a cloned `ViewerSource` (safe to run on a background thread!).
    pub(crate) fn interpret_scene_from_source(
        source: &ViewerSource,
        page_index: usize,
        fallback_info: Option<PageInfo>,
    ) -> Result<Arc<PageScene>> {
        match source {
            ViewerSource::Empty => Err(ibis_pdf::Error::new("empty pdf viewer")),
            ViewerSource::Pdf(container) => {
                let mut guard = container.lock().unwrap_or_else(|e| {
                    log::error!("pdf container lock poisoned during scene interpret; recovering");
                    e.into_inner()
                });
                Ok(Arc::new(interpret_page_scene(&mut guard, page_index)?))
            }
            #[cfg(feature = "legacy-ofd")]
            ViewerSource::Ofd(ofd) => Ok(Arc::new(
                ofd.interpret_page_scene(page_index)
                    .map_err(|e| ibis_pdf::Error::new(e.to_string()))?,
            )),
            #[cfg(feature = "legacy-xdw")]
            ViewerSource::Xdw(xdw) => match xdw.interpret_page_scene(page_index) {
                Ok(scene) => Ok(Arc::new(scene)),
                Err(error) => {
                    let info = fallback_info.ok_or_else(|| error.clone())?;
                    let title = ibis_office_shell::i18n::text("xdw.page-error").to_string();
                    let display_list = [(title, 40.0), (error.to_string(), 60.0)]
                        .into_iter()
                        .map(|(text, y)| ibis_pdf::DisplayCmd::DrawGlyphRun {
                            text, origin: (24.0, y), font_size: 12.0, rgba: [80, 80, 80, 255],
                        }).collect();
                    Ok(Arc::new(PageScene { info, display_list, text_index: Default::default() }))
                }
            },
            ViewerSource::Xps(xps) => Ok(Arc::new(
                xps.interpret_page_scene(page_index)
                    .map_err(|e| ibis_pdf::Error::new(e.to_string()))?,
            )),
        }
    }

    /// Inserts a background-decoded `PageScene` ONLY if `(document_id, revision)` still match
    /// and `page_index < self.pages.len()`. Prevents stale workers from polluting the cache.
    pub fn insert_cached_scene_checked(
        &mut self,
        expected_doc_id: u64,
        expected_revision: u64,
        page_index: usize,
        scene: Arc<PageScene>,
    ) -> bool {
        if expected_doc_id != self.document_id
            || expected_revision != self.revision
            || page_index >= self.pages.len()
        {
            return false;
        }
        self.insert_cached_scene(page_index, scene);
        true
    }

    /// Inserts a background-decoded `PageScene` into the count + byte-budgeted LRU cache.
    pub fn insert_cached_scene(&mut self, page_index: usize, scene: Arc<PageScene>) {
        let entry_bytes = estimate_scene_bytes(&scene);
        if let Some((_, old_bytes)) = self.scene_cache.remove(&page_index) {
            self.scene_bytes = self.scene_bytes.saturating_sub(old_bytes);
            self.scene_lru.retain(|&p| p != page_index);
        }
        let max_scenes = if self.is_xdw() { MAX_CACHED_XDW_SCENES } else { MAX_CACHED_PDF_SCENES };
        while !self.scene_cache.is_empty()
            && (self.scene_cache.len() >= max_scenes
                || self.scene_bytes.saturating_add(entry_bytes) > MAX_SCENE_CACHE_BYTES)
        {
            if let Some(evicted) = self.scene_lru.pop_front() {
                if let Some((_, b)) = self.scene_cache.remove(&evicted) {
                    self.scene_bytes = self.scene_bytes.saturating_sub(b);
                }
                self.image_cache.retain(|&(p, _), _| p != evicted);
            } else {
                self.scene_cache.clear();
                self.scene_bytes = 0;
                self.image_cache.clear();
                break;
            }
        }
        self.scene_lru.push_back(page_index);
        self.scene_bytes = self.scene_bytes.saturating_add(entry_bytes);
        self.scene_cache.insert(page_index, (scene, entry_bytes));
    }

    /// Synchronizes the live viewport zoom/DPI target and increments `viewport_generation`
    /// whenever the zoom or DPI bucket changes (cancelling/superseding stale zoom requests
    /// while preserving `Unsupported { revision }` status so fallback pages never loop).
    pub fn sync_viewport_target(&mut self, scale: f32, dpi_scale: f32) -> u64 {
        let s_pct = (scale * 100.0).round().max(10.0) as u32;
        let d_pct = (dpi_scale * 100.0).round().max(50.0) as u32;
        if s_pct != self.active_scale_pct || d_pct != self.active_dpi_pct {
            self.active_scale_pct = s_pct;
            self.active_dpi_pct = d_pct;
            self.viewport_generation = self.viewport_generation.wrapping_add(1).max(1);
            // Clear stale Pending/Ready markers on zoom change, keeping Unsupported & active Failed intact.
            self.page_render_status.retain(|_, st| {
                matches!(
                    st,
                    PageRenderStatus::Unsupported { .. } | PageRenderStatus::Failed { .. }
                )
            });
        }
        self.viewport_generation
    }

    /// Returns the current per-page render status (for diagnostics & tests).
    pub fn page_render_status(&self, page_index: usize) -> Option<&PageRenderStatus> {
        self.page_render_status.get(&page_index)
    }

    /// Returns `true` if `page_index` should enqueue a background decode/raster worker now.
    ///
    /// - `Unsupported` pages NEVER re-enqueue rasterization once their `PageScene` is cached
    ///   (painted directly via the exact vector renderer until `revision` changes).
    /// - `Failed` pages respect exponential backoff and stop retrying after `MAX_RENDER_RETRIES`.
    /// - `Pending` pages for the current `viewport_generation` are deduplicated.
    pub fn should_enqueue_page_render(
        &self,
        page_index: usize,
        scale: f32,
        dpi_scale: f32,
        now: std::time::Instant,
    ) -> bool {
        if page_index >= self.pages.len() {
            return false;
        }
        if let Some(status) = self.page_render_status.get(&page_index) {
            match status {
                PageRenderStatus::Unsupported { revision } if *revision == self.revision => {
                    // Only allow a one-time scene decode if scene_cache evicted this fallback page.
                    return !self.has_cached_scene(page_index);
                }
                PageRenderStatus::Failed {
                    revision,
                    attempts,
                    next_retry_at,
                } if *revision == self.revision => {
                    if *attempts >= MAX_RENDER_RETRIES || now < *next_retry_at {
                        return false;
                    }
                }
                PageRenderStatus::Pending { generation }
                    if *generation == self.viewport_generation =>
                {
                    return false;
                }
                _ => {}
            }
        }
        !self.has_exact_bitmap(page_index, scale, dpi_scale)
    }

    /// Marks `page_index` as `Pending` for `generation` (unless permanently `Unsupported` for this revision).
    pub fn mark_page_render_pending(&mut self, page_index: usize, generation: u64) {
        if matches!(
            self.page_render_status.get(&page_index),
            Some(PageRenderStatus::Unsupported { revision }) if *revision == self.revision
        ) {
            return;
        }
        self.page_render_status
            .insert(page_index, PageRenderStatus::Pending { generation });
    }

    /// Marks `page_index` as `Unsupported` for rasterization at `(doc_id, rev)`, preventing any
    /// further raster tasks until `revision` changes. Returns `true` ONLY on state transition.
    pub fn mark_page_render_unsupported(
        &mut self,
        expected_doc_id: u64,
        expected_revision: u64,
        page_index: usize,
    ) -> bool {
        if expected_doc_id != self.document_id
            || expected_revision != self.revision
            || page_index >= self.pages.len()
        {
            return false;
        }
        let already = matches!(
            self.page_render_status.get(&page_index),
            Some(PageRenderStatus::Unsupported { revision }) if *revision == expected_revision
        );
        if already {
            return false;
        }
        self.page_render_status.insert(
            page_index,
            PageRenderStatus::Unsupported {
                revision: expected_revision,
            },
        );
        true
    }

    /// Records a transient render failure with bounded exponential backoff (`250ms, 500ms, 1000ms`).
    pub fn mark_page_render_failed(
        &mut self,
        expected_doc_id: u64,
        expected_revision: u64,
        page_index: usize,
        now: std::time::Instant,
    ) -> bool {
        if expected_doc_id != self.document_id
            || expected_revision != self.revision
            || page_index >= self.pages.len()
        {
            return false;
        }
        let prev_attempts = match self.page_render_status.get(&page_index) {
            Some(PageRenderStatus::Failed {
                revision,
                attempts,
                ..
            }) if *revision == expected_revision => *attempts,
            _ => 0,
        };
        let attempts = prev_attempts.saturating_add(1);
        let backoff_ms = 250u64.saturating_mul(1u64 << (attempts.saturating_sub(1)).min(3));
        self.page_render_status.insert(
            page_index,
            PageRenderStatus::Failed {
                revision: expected_revision,
                attempts,
                next_retry_at: now + std::time::Duration::from_millis(backoff_ms),
            },
        );
        true
    }

    /// Inserts a background-rasterized [`render::RasterizedPageBitmap`] ONLY if
    /// `(document_id, page_index, revision)` still match AND it will NEVER overwrite a
    /// newer-generation or exact-resolution bitmap for the **LIVE** viewport `(active_scale_pct, active_dpi_pct)`.
    pub fn insert_cached_bitmap_checked(
        &mut self,
        expected_doc_id: u64,
        expected_revision: u64,
        expected_viewport_gen: u64,
        page_index: usize,
        bitmap: render::RasterizedPageBitmap,
    ) -> bool {
        if expected_doc_id != self.document_id
            || expected_revision != self.revision
            || bitmap.document_id != self.document_id
            || bitmap.revision != self.revision
            || page_index >= self.pages.len()
        {
            return false;
        }
        let target_s_pct = self.active_scale_pct;
        let target_d_pct = self.active_dpi_pct;
        let incoming_is_exact =
            bitmap.scale_bucket_pct == target_s_pct && bitmap.dpi_bucket_pct == target_d_pct;
        let incoming_is_current_gen = expected_viewport_gen == self.viewport_generation
            && bitmap.viewport_generation == self.viewport_generation;

        if let Some(existing) = self.bitmap_cache.get(&page_index)
            && existing.document_id == self.document_id
            && existing.revision == self.revision
        {
            let existing_is_exact = existing.scale_bucket_pct == target_s_pct
                && existing.dpi_bucket_pct == target_d_pct;
            // Never overwrite an exact live-zoom texture with a stale-zoom worker!
            if existing_is_exact && !incoming_is_exact {
                return false;
            }
            // Never overwrite a newer viewport generation's texture with an older generation!
            if existing.viewport_generation > bitmap.viewport_generation && !incoming_is_exact {
                return false;
            }
            // If incoming is from an older generation and we already have a preview, reject it!
            if !incoming_is_current_gen && !incoming_is_exact {
                return false;
            }
        }
        self.insert_cached_bitmap(page_index, bitmap);
        if incoming_is_exact {
            self.page_render_status
                .insert(page_index, PageRenderStatus::Ready);
        }
        true
    }

    /// Inserts a background-rasterized [`render::RasterizedPageBitmap`] into the byte-budgeted LRU cache.
    pub fn insert_cached_bitmap(&mut self, page_index: usize, bitmap: render::RasterizedPageBitmap) {
        if bitmap.document_id != self.document_id || bitmap.revision != self.revision {
            return; // Discard stale worker result after reload/edit/doc switch.
        }
        let entry_bytes = bitmap.byte_size;
        if let Some(old) = self.bitmap_cache.remove(&page_index) {
            self.bitmap_bytes = self.bitmap_bytes.saturating_sub(old.byte_size);
            self.bitmap_lru.retain(|&p| p != page_index);
        }
        while !self.bitmap_cache.is_empty()
            && self.bitmap_bytes.saturating_add(entry_bytes) > MAX_BITMAP_CACHE_BYTES
        {
            if let Some(evicted) = self.bitmap_lru.pop_front() {
                if let Some(old) = self.bitmap_cache.remove(&evicted) {
                    self.bitmap_bytes = self.bitmap_bytes.saturating_sub(old.byte_size);
                }
            } else {
                self.bitmap_cache.clear();
                self.bitmap_bytes = 0;
                break;
            }
        }
        self.bitmap_lru.push_back(page_index);
        self.bitmap_bytes = self.bitmap_bytes.saturating_add(entry_bytes);
        self.bitmap_cache.insert(page_index, bitmap);
    }

    /// Current resident RAM/VRAM bytes used by `scene_cache` and `bitmap_cache`.
    pub fn cache_memory_bytes(&self) -> (usize, usize) {
        (self.scene_bytes, self.bitmap_bytes)
    }

    /// Returns `true` if `page_index` already has an exact-resolution bitmap for `(revision, scale, dpi)`.
    pub fn has_exact_bitmap(&self, page_index: usize, scale: f32, dpi_scale: f32) -> bool {
        let s_pct = (scale * 100.0).round().max(10.0) as u32;
        let d_pct = (dpi_scale * 100.0).round().max(50.0) as u32;
        self.bitmap_cache.get(&page_index).is_some_and(|bm| {
            bm.document_id == self.document_id
                && bm.revision == self.revision
                && bm.scale_bucket_pct == s_pct
                && bm.dpi_bucket_pct == d_pct
        })
    }

    /// **Viewer Render Layer (Fast Path):** Paints `page_index` as a SINGLE GPU textured quad
    /// from the off-thread rasterized bitmap cache!
    ///
    /// - Zero vector path tessellation or RGBA->BGRA conversion on the UI thread during scrolling!
    /// - Retained `fallback_text_runs` live on the bitmap itself so evicting `scene_cache`
    ///   can NEVER drop text from the page!
    /// - If the user zoomed to a new scale, keeps painting the previous bitmap scaled smoothly
    ///   (zero white flash!) while returning [`BitmapPaintResult::StaleScaleNeedsRender`].
    pub fn paint_cached_bitmap_fast(
        &mut self,
        page_index: usize,
        bounds: Bounds<Pixels>,
        scale: f32,
        dpi_scale: f32,
        window: &mut Window,
        cx: &mut gpui_kit::App,
    ) -> BitmapPaintResult {
        let Some(bm) = self.bitmap_cache.get(&page_index).cloned() else {
            return BitmapPaintResult::Miss;
        };
        if bm.document_id != self.document_id || bm.revision != self.revision {
            return BitmapPaintResult::Miss;
        }
        if self.bitmap_lru.back() != Some(&page_index) {
            self.bitmap_lru.retain(|&p| p != page_index);
            self.bitmap_lru.push_back(page_index);
        }
        let _ = window.paint_image(
            bounds,
            bounds,
            gpui_kit::Corners::default(),
            bm.image.clone(),
            0,
            false,
        );
        if !bm.fallback_text_runs.is_empty() {
            render::paint_fallback_text_runs_slice(&bm.fallback_text_runs, bounds, scale, window, cx);
        }
        let s_pct = (scale * 100.0).round().max(10.0) as u32;
        let d_pct = (dpi_scale * 100.0).round().max(50.0) as u32;
        if bm.scale_bucket_pct == s_pct && bm.dpi_bucket_pct == d_pct {
            BitmapPaintResult::Exact
        } else {
            BitmapPaintResult::StaleScaleNeedsRender
        }
    }

    /// **Non-blocking cache-only paint**: paints `page_index` ONLY if its `PageScene` is
    /// already resident in cache (returns `true`). On a cache miss, returns `false`
    /// immediately (<1µs) so the UI paint thread is NEVER blocked by PDF parsing/decoding!
    pub fn paint_cached_page_with_offsets(
        &mut self,
        page_index: usize,
        origin: Point<Pixels>,
        scale: f32,
        stamp_offsets: &HashMap<usize, (f32, f32)>,
        window: &mut Window,
        cx: &mut gpui_kit::App,
    ) -> bool {
        let Some((scene, _)) = self.scene_cache.get(&page_index).cloned() else {
            return false;
        };
        if self.scene_lru.back() != Some(&page_index) {
            self.scene_lru.retain(|&p| p != page_index);
            self.scene_lru.push_back(page_index);
        }
        let (rw, rh) = scene.info.render_dimensions();
        let bounds = Bounds::new(origin, size(px(rw * scale), px(rh * scale)));
        render::paint_page_scene_with_offsets(
            page_index,
            &scene,
            bounds,
            scale,
            stamp_offsets,
            &mut self.image_cache,
            window,
            cx,
        );
        true
    }

    /// Paint a page applying independent `(dx, dy)` offsets to moved floating stamp layers.
    pub fn paint_page_with_offsets(
        &mut self,
        page_index: usize,
        origin: Point<Pixels>,
        scale: f32,
        stamp_offsets: &HashMap<usize, (f32, f32)>,
        window: &mut Window,
        cx: &mut gpui_kit::App,
    ) -> Result<()> {
        let scene = self.page_scene(page_index)?;
        let (rw, rh) = scene.info.render_dimensions();
        let bounds = Bounds::new(origin, size(px(rw * scale), px(rh * scale)));
        render::paint_page_scene_with_offsets(
            page_index,
            &scene,
            bounds,
            scale,
            stamp_offsets,
            &mut self.image_cache,
            window,
            cx,
        );
        Ok(())
    }
}

/// The status bar's words for `n` signatures.
fn signature_count_text(n: usize) -> String {
    ibis_office_shell::i18n::format("shell.pdf.signatures", &[("count", &n)])
}

/// The status bar's words for `n` signatures (and for an OFD's, what they were found to be).
#[cfg(feature = "legacy-ofd")]
fn signature_text(n: usize, outcome: Option<ibis_ofd::SignatureOutcome>) -> String {
    use ibis_ofd::SignatureOutcome;
    use ibis_office_shell::i18n::format;
    let id = match outcome {
        None => "shell.pdf.signatures",
        Some(SignatureOutcome::Mismatch) => "shell.pdf.signatures-mismatch",
        Some(SignatureOutcome::Verified) => "shell.pdf.signatures-verified",
        Some(SignatureOutcome::DigestsMatch) => "shell.pdf.signatures-digests",
    };
    format(id, &[("count", &n)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_formats::ibis_ooxml::zip::{EntryMeta, Writer};

    /// The characters of a run of an XPS each have a box of their own along it (a drag picks the ones it passes).
    #[test]
    fn the_characters_of_an_xps_run_are_apart() {
        let mut w = Writer::new();
        let meta = EntryMeta::default();
        w.add("FixedDocSeq.fdseq", meta, br#"<?xml version="1.0" encoding="utf-8"?><FixedDocumentSequence xmlns="http://schemas.microsoft.com/xps/2005/06"><DocumentReference Source="Documents/1/FixedDoc.fdoc"/></FixedDocumentSequence>"#).unwrap();
        w.add("Documents/1/FixedDoc.fdoc", meta, br#"<?xml version="1.0" encoding="utf-8"?><FixedDocument xmlns="http://schemas.microsoft.com/xps/2005/06"><PageContent Source="Pages/1.fpage"/></FixedDocument>"#).unwrap();
        w.add("Documents/1/Pages/1.fpage", meta, r##"<?xml version="1.0" encoding="utf-8"?><FixedPage Width="793.7" Height="1122.5" xmlns="http://schemas.microsoft.com/xps/2005/06"><Glyphs OriginX="50" OriginY="80" FontRenderingEmSize="16" Fill="#FF112233" UnicodeString="XPSテスト"/></FixedPage>"##.as_bytes()).unwrap();
        let mut viewer = PdfViewerState::open(w.finish().unwrap()).unwrap();
        let xs: Vec<f32> = (0..6).filter_map(|i| viewer.char_rect(0, i)).map(|r| r.x0).collect();
        assert_eq!(xs.len(), 6);
        assert!(xs.windows(2).all(|p| p[1] > p[0]), "{xs:?}");
    }

    fn build_multipage_test_pdf(page_count: usize, page0_text: &str) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"%PDF-1.4\n");
        let mut offsets = vec![0usize];
        let push_obj = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, id: usize, body: &str| {
            offsets.push(out.len());
            out.extend_from_slice(format!("{id} 0 obj\n{body}\nendobj\n").as_bytes());
        };
        push_obj(&mut out, &mut offsets, 1, "<< /Type /Catalog /Pages 2 0 R >>");
        let kids: String = (0..page_count)
            .map(|i| format!("{} 0 R", 4 + i * 2))
            .collect::<Vec<_>>()
            .join(" ");
        push_obj(
            &mut out,
            &mut offsets,
            2,
            &format!("<< /Type /Pages /Kids [{kids}] /Count {page_count} >>"),
        );
        push_obj(
            &mut out,
            &mut offsets,
            3,
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        );
        for i in 0..page_count {
            let page_id = 4 + i * 2;
            let content_id = 5 + i * 2;
            push_obj(
                &mut out,
                &mut offsets,
                page_id,
                &format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {content_id} 0 R >>"
                ),
            );
            let label = if i == 0 {
                page0_text.to_string()
            } else {
                format!("Page {i}")
            };
            let stream = format!("BT /F1 14 Tf 72 720 Td ({label}) Tj ET");
            push_obj(
                &mut out,
                &mut offsets,
                content_id,
                &format!("<< /Length {} >>\nstream\n{stream}\nendstream", stream.len()),
            );
        }
        let xref_offset = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len()).as_bytes());
        for off in offsets.iter().skip(1) {
            out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n", offsets.len())
                .as_bytes(),
        );
        out
    }

    #[test]
    fn pdf_scene_cache_enforces_bounded_lru_and_surgical_dirty_page_invalidation() {
        let pdf_v1 = build_multipage_test_pdf(20, "Original Page Zero");
        let mut viewer = PdfViewerState::open(pdf_v1.clone()).expect("open 20-page pdf");
        assert_eq!(viewer.pages.len(), 20);

        // Accessing all 20 pages must evict oldest entries and stay strictly <= MAX_CACHED_PDF_SCENES.
        for p in 0..20 {
            let _ = viewer.page_scene(p).expect("interpret page");
        }
        assert!(
            viewer.cached_scene_count() <= MAX_CACHED_PDF_SCENES,
            "scene cache exceeded bound: {} > {}",
            viewer.cached_scene_count(),
            MAX_CACHED_PDF_SCENES
        );

        // Warm pages 0..4 in cache, then surgically reload only page 0.
        for p in 0..4 {
            let _ = viewer.page_scene(p).expect("warm page");
        }
        let cached_before = viewer.cached_scene_count();
        let pdf_v2 = build_multipage_test_pdf(20, "Edited Page Zero");
        viewer
            .reload_pdf_bytes_dirty_pages(pdf_v2, Some(&[0]))
            .expect("dirty reload page 0");
        // Untouched pages remain cached (only page 0 was evicted).
        assert_eq!(viewer.cached_scene_count(), cached_before - 1);
        let p0_v2 = viewer.page_scene(0).expect("page 0 v2");
        let p0_v2_text = p0_v2.text_index.text_between(0, p0_v2.text_index.chars.len());
        assert!(p0_v2_text.contains("Edited Page Zero"), "got: {p0_v2_text:?}");

        // Reverting back (dirty_pages = empty) invalidates previously-edited page 0 automatically.
        viewer
            .reload_pdf_bytes_dirty_pages(pdf_v1, Some(&[]))
            .expect("revert reload");
        let p0_reverted = viewer.page_scene(0).expect("page 0 reverted");
        let p0_reverted_text = p0_reverted.text_index.text_between(0, p0_reverted.text_index.chars.len());
        assert!(p0_reverted_text.contains("Original Page Zero"), "got: {p0_reverted_text:?}");
    }
}
