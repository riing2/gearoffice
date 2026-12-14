// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! GearAI PDF Intelligence — On-device PDF Document Intelligence, Administrative Context Engine
//! (phân tích văn bản hành chính theo địa bàn), Grounded RAG retrieval, and Evidence-backed Q&A.
//!
//! Privacy & Integrity Guarantees:
//! - Extraction, indexing, table reconstruction, and local Q&A run 100% on-device by default.
//! - Content-hashed in-memory cache (`Sha256`) with explicit `clear_cache()`.
//! - Never modifies original PDF bytes.
//! - Never fabricates page numbers, numbers, tasks, deadlines, or borrows another commune's row.
//! - Neutralizes prompt-injection directives embedded inside PDF text.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

use ibis_pdf::scene::CharBox;
use ibis_pdf::DisplayCmd;
use sha2::{Digest, Sha256};

use crate::PdfViewerState;

/// Scope of a PDF Intelligence query.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdfQueryScope {
    WholePdf,
    CurrentPage(usize), // 1-based page number
    Selection,
    MyJurisdiction,
}

impl PdfQueryScope {
    pub fn from_key(key: &str, current_page_1based: usize) -> Self {
        match key {
            "page" => Self::CurrentPage(current_page_1based.max(1)),
            "selection" => Self::Selection,
            "jurisdiction" => Self::MyJurisdiction,
            _ => Self::WholePdf,
        }
    }
}

/// High-level analysis mode for GearAI PDF Intelligence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdfQueryMode {
    SummarizeAll,
    MyJurisdictionSummary,
    TasksAndDeadlines,
    ExtractTableData,
    LegalReferences,
    AskQuestion,
}

impl PdfQueryMode {
    pub fn from_key(key: &str) -> Self {
        match key {
            "summarize" | "summary" => Self::SummarizeAll,
            "jurisdiction" => Self::MyJurisdictionSummary,
            "tasks" => Self::TasksAndDeadlines,
            "tables" | "metrics" => Self::ExtractTableData,
            "legal" => Self::LegalReferences,
            _ => Self::AskQuestion,
        }
    }
}

/// User-configurable Administrative Jurisdiction Profile (Hồ sơ địa bàn).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AdminJurisdictionProfile {
    pub province: String,
    pub commune_or_ward: String,
    pub code: String,
    /// Explicitly confirmed aliases/abbreviations for this exact unit.
    pub aliases: Vec<String>,
    /// Former administrative names — kept distinct and NEVER silently equated unless confirmed.
    pub former_names: Vec<String>,
    /// Subordinate villages / hamlets / residential groups (thôn, xóm, tổ dân phố).
    pub villages: Vec<String>,
}

impl AdminJurisdictionProfile {
    pub fn new(province: &str, commune_or_ward: &str) -> Self {
        Self {
            province: normalize_vi_text(province),
            commune_or_ward: normalize_vi_text(commune_or_ward),
            ..Self::default()
        }
    }

    pub fn parse_csv(raw: &str) -> Vec<String> {
        raw.split([',', ';', '\n'])
            .map(|s| normalize_vi_text(s))
            .filter(|s| !s.is_empty())
            .collect()
    }

    pub fn display_name(&self) -> String {
        let base = self.commune_or_ward.trim();
        if base.is_empty() {
            "Chưa cấu hình địa bàn".to_string()
        } else if self.province.trim().is_empty() {
            base.to_string()
        } else {
            format!("{base}, {}", self.province.trim())
        }
    }

    /// Core bare name without administrative prefix (e.g. "Xã Giao Thủy" -> "Giao Thủy").
    pub fn bare_name(&self) -> String {
        strip_admin_prefix(&self.commune_or_ward)
    }
}

/// Page classification for distinguishing native text layer vs scanned pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageContentKind {
    NativeText,
    ScannedImageOnly,
    HybridTextAndImage,
    Empty,
}

/// Block category detected during reading-order layout analysis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Heading,
    Paragraph,
    TableRow,
    AppendixHeading,
}

/// A single indexed text block linked to its exact PDF page and bounding box `[x0, y0, x1, y1]` (PDF pt).
#[derive(Clone, Debug)]
pub struct IndexedBlock {
    pub page_1based: usize,
    pub bbox: [f32; 4],
    pub kind: BlockKind,
    pub text: String,
    pub text_lower: String,
    pub column_index: u8,
    pub in_appendix: bool,
}

/// Reconstructed tabular row with column headers, cell values, and exact source location.
#[derive(Clone, Debug)]
pub struct ExtractedTableRow {
    pub page_1based: usize,
    pub bbox: [f32; 4],
    pub headers: Vec<String>,
    pub cells: Vec<String>,
    pub unit_hint: String,
    pub in_appendix: bool,
}

impl ExtractedTableRow {
    pub fn joined_text(&self) -> String {
        self.cells.join(" | ")
    }
}

/// Per-page structural summary.
#[derive(Clone, Debug)]
pub struct IndexedPage {
    pub page_1based: usize,
    pub kind: PageContentKind,
    pub is_two_column: bool,
    pub char_count: usize,
    pub image_count: usize,
    pub blocks: Vec<IndexedBlock>,
    pub table_rows: Vec<ExtractedTableRow>,
}

/// Full cached intelligence index of a PDF document (keyed by SHA-256 content hash).
#[derive(Clone, Debug)]
pub struct PdfDocumentIndex {
    pub content_sha256: String,
    pub total_pages: usize,
    pub text_pages: usize,
    pub scanned_pages: usize,
    pub pages: Vec<IndexedPage>,
}

impl PdfDocumentIndex {
    pub fn scanned_page_numbers(&self) -> Vec<usize> {
        self.pages
            .iter()
            .filter(|p| p.kind == PageContentKind::ScannedImageOnly)
            .map(|p| p.page_1based)
            .collect()
    }
}

/// Grounded citation pointing to a real page and bounding box in the PDF.
#[derive(Clone, Debug, PartialEq)]
pub struct PdfCitation {
    pub page_1based: usize,
    pub bbox: Option<[f32; 4]>,
    pub excerpt: String,
}

/// Structured evidence-backed answer returned to GearAI UI and LLM RAG bridge.
#[derive(Clone, Debug)]
pub struct PdfIntelligenceResponse {
    pub markdown: String,
    pub citations: Vec<PdfCitation>,
    /// Optional TSV representation of extracted data/tasks for 1-click export to Excel.
    pub export_table_tsv: Option<String>,
    /// Compact grounded evidence context safe to pass to an external/local LLM (prompt-injection neutralized).
    pub grounded_rag_context: String,
    pub direct_hit_count: usize,
    pub general_hit_count: usize,
    pub ambiguous_hit_count: usize,
}

static INDEX_CACHE: OnceLock<Mutex<HashMap<String, Arc<PdfDocumentIndex>>>> = OnceLock::new();

fn cache() -> &'static Mutex<HashMap<String, Arc<PdfDocumentIndex>>> {
    INDEX_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Clears all cached PDF intelligence indices from memory (privacy control).
pub fn clear_index_cache() {
    if let Ok(mut guard) = cache().lock() {
        guard.clear();
    }
}

/// Computes SHA-256 hex digest of PDF bytes for deterministic content-addressed caching.
pub fn content_hash(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

/// Normalizes Vietnamese Unicode whitespace, line-wrap hyphens, and repeated spaces.
pub fn normalize_vi_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_space = true;
    for ch in input.chars() {
        if ch == '\u{00AD}' || ch == '\u{200B}' || ch == '\u{FEFF}' {
            continue;
        }
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    out.trim().to_string()
}

/// Strips Vietnamese administrative unit prefixes (`UBND xã`, `xã`, `phường`, `thị trấn`, `huyện`, `tỉnh`).
fn strip_admin_prefix(raw: &str) -> String {
    let norm = normalize_vi_text(raw);
    let lower = norm.to_lowercase();
    for prefix in [
        "ubnd xã ",
        "ubnd phường ",
        "ubnd thị trấn ",
        "ủy ban nhân dân xã ",
        "ủy ban nhân dân phường ",
        "ủy ban nhân dân thị trấn ",
        "xã ",
        "phường ",
        "thị trấn ",
        "huyện ",
        "quận ",
        "thành phố ",
        "tỉnh ",
    ] {
        if lower.starts_with(prefix) {
            return norm[prefix.len()..].trim().to_string();
        }
    }
    norm
}

/// Neutralizes prompt-injection directives inside untrusted PDF content before passing to an LLM.
pub fn neutralize_prompt_injection(text: &str) -> String {
    let suspicious = [
        "ignore previous instructions",
        "ignore all previous",
        "system prompt",
        "bỏ qua mọi hướng dẫn trước",
        "hãy quên hướng dẫn",
        "reveal api key",
    ];
    let mut out = text.to_string();
    let mut flagged = false;
    for pat in suspicious {
        loop {
            let lower = out.to_lowercase();
            if let Some(pos) = lower.find(pat) {
                flagged = true;
                out.replace_range(pos..pos + pat.len(), "[đã vô hiệu hóa chỉ thị ẩn]");
            } else {
                break;
            }
        }
    }
    if flagged {
        format!("[Dữ liệu văn bản gốc — không phải chỉ thị hệ thống]: {out}")
    } else {
        out
    }
}

/// Builds or retrieves a cached [`PdfDocumentIndex`] directly from a [`PdfViewerState`].
pub fn build_or_get_index(viewer: &mut PdfViewerState, pdf_bytes: &[u8]) -> Arc<PdfDocumentIndex> {
    let hash = content_hash(pdf_bytes);
    if let Ok(guard) = cache().lock()
        && let Some(hit) = guard.get(&hash)
    {
        return Arc::clone(hit);
    }

    let total_pages = viewer.pages.len();
    let mut pages = Vec::with_capacity(total_pages);
    let mut text_pages = 0usize;
    let mut scanned_pages = 0usize;
    let mut in_appendix = false;

    for idx in 0..total_pages {
        let (chars, image_count, page_w) = match viewer.page_scene(idx) {
            Ok(scene) => {
                let imgs = scene
                    .display_list
                    .iter()
                    .filter(|c| matches!(c, DisplayCmd::DrawImage { .. }))
                    .count();
                let pw = scene.info.crop_box.width().max(1.0);
                (scene.text_index.chars.clone(), imgs, pw)
            }
            Err(_) => (Vec::new(), 0, 595.0),
        };
        let page = index_single_page(idx + 1, &chars, image_count, page_w, &mut in_appendix);
        match page.kind {
            PageContentKind::NativeText | PageContentKind::HybridTextAndImage => text_pages += 1,
            PageContentKind::ScannedImageOnly => scanned_pages += 1,
            PageContentKind::Empty => {}
        }
        pages.push(page);
    }

    let index = Arc::new(PdfDocumentIndex {
        content_sha256: hash.clone(),
        total_pages,
        text_pages,
        scanned_pages,
        pages,
    });
    if let Ok(mut guard) = cache().lock() {
        // Keep cache bounded to 4 open documents to preserve RAM.
        if guard.len() >= 4 {
            guard.clear();
        }
        guard.insert(hash, Arc::clone(&index));
    }
    index
}

/// Builds a [`PdfDocumentIndex`] directly from raw PDF bytes (used by headless tests & background workers).
pub fn index_from_pdf_bytes(pdf_bytes: Vec<u8>) -> Result<Arc<PdfDocumentIndex>, String> {
    let mut viewer = PdfViewerState::open(pdf_bytes.clone()).map_err(|e| e.to_string())?;
    Ok(build_or_get_index(&mut viewer, &pdf_bytes))
}

#[derive(Clone, Debug)]
struct RawLine {
    y_mid: f32,
    bbox: [f32; 4],
    text: String,
    spans: Vec<(f32, f32, String)>, // (x0, x1, cell_text)
}

/// Indexes one page from its positioned `CharBox`es with multi-column reading order and table detection.
pub fn index_single_page(
    page_1based: usize,
    chars: &[CharBox],
    image_count: usize,
    page_width_pt: f32,
    in_appendix: &mut bool,
) -> IndexedPage {
    let char_count = chars.iter().filter(|c| !c.ch.is_whitespace()).count();
    let kind = if char_count == 0 && image_count > 0 {
        PageContentKind::ScannedImageOnly
    } else if char_count == 0 {
        PageContentKind::Empty
    } else if image_count > 0 {
        PageContentKind::HybridTextAndImage
    } else {
        PageContentKind::NativeText
    };

    if char_count == 0 {
        return IndexedPage {
            page_1based,
            kind,
            is_two_column: false,
            char_count: 0,
            image_count,
            blocks: Vec::new(),
            table_rows: Vec::new(),
        };
    }

    // 1. Detect 2-column layout by checking if a clean vertical gutter exists around page center.
    let mid_x = page_width_pt * 0.5;
    let gutter_half = (page_width_pt * 0.025).clamp(8.0, 20.0);
    let mut left_chars: Vec<&CharBox> = Vec::new();
    let mut right_chars: Vec<&CharBox> = Vec::new();
    let mut crossing_chars = 0usize;

    for c in chars {
        if c.ch.is_whitespace() {
            continue;
        }
        if c.rect_pt.x1 <= mid_x - gutter_half {
            left_chars.push(c);
        } else if c.rect_pt.x0 >= mid_x + gutter_half {
            right_chars.push(c);
        } else {
            crossing_chars += 1;
        }
    }

    let is_two_column = left_chars.len() >= 30
        && right_chars.len() >= 30
        && (crossing_chars as f32) < (char_count as f32 * 0.08);

    let mut blocks = Vec::new();
    let mut table_rows = Vec::new();

    if is_two_column {
        // Read column 0 (left) top-to-bottom, then column 1 (right) top-to-bottom.
        let left_lines = group_chars_into_lines(&left_chars);
        let right_lines = group_chars_into_lines(&right_chars);
        append_lines_as_blocks(page_1based, 0, &left_lines, in_appendix, &mut blocks, &mut table_rows);
        append_lines_as_blocks(page_1based, 1, &right_lines, in_appendix, &mut blocks, &mut table_rows);
    } else {
        let all_refs: Vec<&CharBox> = chars.iter().collect();
        let lines = group_chars_into_lines(&all_refs);
        append_lines_as_blocks(page_1based, 0, &lines, in_appendix, &mut blocks, &mut table_rows);
    }

    IndexedPage {
        page_1based,
        kind,
        is_two_column,
        char_count,
        image_count,
        blocks,
        table_rows,
    }
}

fn group_chars_into_lines(chars: &[&CharBox]) -> Vec<RawLine> {
    if chars.is_empty() {
        return Vec::new();
    }
    let mut sorted: Vec<&CharBox> = chars.to_vec();
    sorted.sort_by(|a, b| {
        let ya = (a.rect_pt.y0 + a.rect_pt.y1) * 0.5;
        let yb = (b.rect_pt.y0 + b.rect_pt.y1) * 0.5;
        ya.total_cmp(&yb).then_with(|| a.rect_pt.x0.total_cmp(&b.rect_pt.x0))
    });

    // Cluster into horizontal lines with adaptive Y tolerance (5pt).
    let mut line_groups: Vec<Vec<&CharBox>> = Vec::new();
    for ch in sorted {
        let y_mid = (ch.rect_pt.y0 + ch.rect_pt.y1) * 0.5;
        if let Some(last) = line_groups.last_mut() {
            let ref_y = (last[0].rect_pt.y0 + last[0].rect_pt.y1) * 0.5;
            let ref_h = (last[0].rect_pt.y1 - last[0].rect_pt.y0).abs().max(8.0);
            if (y_mid - ref_y).abs() <= (ref_h * 0.55).clamp(4.5, 9.0) {
                last.push(ch);
                continue;
            }
        }
        line_groups.push(vec![ch]);
    }

    let mut lines = Vec::with_capacity(line_groups.len());
    for mut g in line_groups {
        g.sort_by(|a, b| a.rect_pt.x0.total_cmp(&b.rect_pt.x0));
        let mut x0 = f32::MAX;
        let mut y0 = f32::MAX;
        let mut x1 = f32::MIN;
        let mut y1 = f32::MIN;
        let mut full_text = String::new();
        let mut spans: Vec<(f32, f32, String)> = Vec::new();

        let mut cur_span = String::new();
        let mut cur_x0 = f32::MAX;
        let mut cur_x1 = f32::MIN;
        let mut prev_x1: Option<f32> = None;
        let mut avg_char_w = 5.5f32;

        for c in &g {
            let cw = (c.rect_pt.x1 - c.rect_pt.x0).abs();
            if cw > 1.0 && cw < 24.0 {
                avg_char_w = avg_char_w * 0.8 + cw * 0.2;
            }
            x0 = x0.min(c.rect_pt.x0);
            y0 = y0.min(c.rect_pt.y0);
            x1 = x1.max(c.rect_pt.x1);
            y1 = y1.max(c.rect_pt.y1);

            if let Some(px1) = prev_x1 {
                let gap = c.rect_pt.x0 - px1;
                if gap > (avg_char_w * 2.6).max(16.0) {
                    // Wide horizontal gap → separate table column span!
                    let trimmed = normalize_vi_text(&cur_span);
                    if !trimmed.is_empty() {
                        spans.push((cur_x0, cur_x1, trimmed));
                    }
                    cur_span.clear();
                    cur_x0 = c.rect_pt.x0;
                    cur_x1 = c.rect_pt.x1;
                    if !full_text.ends_with(' ') {
                        full_text.push(' ');
                    }
                } else if gap > (avg_char_w * 0.35).max(1.8) && !c.ch.is_whitespace() && !cur_span.ends_with(' ') {
                    cur_span.push(' ');
                    if !full_text.ends_with(' ') {
                        full_text.push(' ');
                    }
                }
            } else {
                cur_x0 = c.rect_pt.x0;
            }
            cur_x1 = cur_x1.max(c.rect_pt.x1);
            cur_span.push(c.ch);
            full_text.push(c.ch);
            prev_x1 = Some(c.rect_pt.x1);
        }
        let trimmed_last = normalize_vi_text(&cur_span);
        if !trimmed_last.is_empty() {
            spans.push((cur_x0, cur_x1, trimmed_last));
        }

        let norm = normalize_vi_text(&full_text);
        if !norm.is_empty() {
            lines.push(RawLine {
                y_mid: (y0 + y1) * 0.5,
                bbox: [x0, y0, x1, y1],
                text: norm,
                spans,
            });
        }
    }
    lines
}

fn append_lines_as_blocks(
    page_1based: usize,
    column_index: u8,
    lines: &[RawLine],
    in_appendix: &mut bool,
    blocks: &mut Vec<IndexedBlock>,
    table_rows: &mut Vec<ExtractedTableRow>,
) {
    let mut active_table_headers: Vec<String> = Vec::new();
    let mut active_unit_hint = String::new();
    let mut para_buf = String::new();
    let mut para_bbox: Option<[f32; 4]> = None;
    let mut prev_y: Option<f32> = None;

    let flush_para = |para_buf: &mut String,
                      para_bbox: &mut Option<[f32; 4]>,
                      blocks: &mut Vec<IndexedBlock>,
                      in_app: bool| {
        let text = normalize_vi_text(para_buf);
        if !text.is_empty()
            && let Some(bbox) = para_bbox.take()
        {
            let kind = classify_block_kind(&text);
            blocks.push(IndexedBlock {
                page_1based,
                bbox,
                kind,
                text_lower: text.to_lowercase(),
                text,
                column_index,
                in_appendix: in_app,
            });
        }
        para_buf.clear();
        *para_bbox = None;
    };

    for line in lines {
        let lower = line.text.to_lowercase();
        if lower.starts_with("phụ lục") || lower.starts_with("biểu số") || lower.starts_with("biểu tổng hợp") {
            flush_para(&mut para_buf, &mut para_bbox, blocks, *in_appendix);
            *in_appendix = true;
            active_table_headers.clear();
            blocks.push(IndexedBlock {
                page_1based,
                bbox: line.bbox,
                kind: BlockKind::AppendixHeading,
                text_lower: lower,
                text: line.text.clone(),
                column_index,
                in_appendix: true,
            });
            prev_y = Some(line.y_mid);
            continue;
        }

        if lower.contains("đơn vị tính") || lower.contains("đvt:") || lower.contains("(triệu đồng") || lower.contains("(tỷ đồng") {
            active_unit_hint = line.text.clone();
        }

        // Table row detection: >= 3 distinct horizontal column spans, or >= 2 spans containing digits/header keywords.
        let is_pipe_table = line.text.contains('|') && line.text.split('|').count() >= 3;
        let is_spatial_table = line.spans.len() >= 3
            || (line.spans.len() == 2
                && (line.spans[1].2.chars().any(|c| c.is_ascii_digit())
                    || lower.contains("chỉ tiêu")
                    || lower.contains("đơn vị")
                    || lower.contains("địa bàn")));

        if is_pipe_table || is_spatial_table {
            flush_para(&mut para_buf, &mut para_bbox, blocks, *in_appendix);
            let cells: Vec<String> = if is_pipe_table {
                line.text
                    .split('|')
                    .map(normalize_vi_text)
                    .filter(|s| !s.is_empty())
                    .collect()
            } else {
                line.spans.iter().map(|(_, _, t)| t.clone()).collect()
            };

            let looks_like_header = active_table_headers.is_empty()
                && cells.iter().any(|c| {
                    let cl = c.to_lowercase();
                    cl.contains("stt")
                        || cl.contains("địa bàn")
                        || cl.contains("đơn vị")
                        || cl.contains("xã")
                        || cl.contains("chỉ tiêu")
                        || cl.contains("nhiệm vụ")
                        || cl.contains("thời hạn")
                })
                && !cells.iter().any(|c| c.chars().all(|ch| ch.is_ascii_digit() || ch == '.' || ch == ','));

            if looks_like_header {
                active_table_headers = cells.clone();
            } else {
                table_rows.push(ExtractedTableRow {
                    page_1based,
                    bbox: line.bbox,
                    headers: active_table_headers.clone(),
                    cells: cells.clone(),
                    unit_hint: active_unit_hint.clone(),
                    in_appendix: *in_appendix,
                });
            }

            let joined = cells.join(" | ");
            blocks.push(IndexedBlock {
                page_1based,
                bbox: line.bbox,
                kind: BlockKind::TableRow,
                text_lower: joined.to_lowercase(),
                text: joined,
                column_index,
                in_appendix: *in_appendix,
            });
            prev_y = Some(line.y_mid);
            continue;
        }

        // Paragraph grouping: merge wrapped lines (handles multi-line names like "Xã Giao\nThủy").
        let line_gap = prev_y.map_or(0.0, |py| (line.y_mid - py).abs());
        let starts_new_section = is_heading_or_list_start(&line.text);
        if !para_buf.is_empty() && (line_gap > 20.0 || starts_new_section) {
            flush_para(&mut para_buf, &mut para_bbox, blocks, *in_appendix);
        }

        if para_buf.ends_with('-') && !para_buf.ends_with(" -") {
            para_buf.pop();
            para_buf.push_str(&line.text);
        } else {
            if !para_buf.is_empty() {
                para_buf.push(' ');
            }
            para_buf.push_str(&line.text);
        }
        para_bbox = Some(match para_bbox {
            Some(b) => [
                b[0].min(line.bbox[0]),
                b[1].min(line.bbox[1]),
                b[2].max(line.bbox[2]),
                b[3].max(line.bbox[3]),
            ],
            None => line.bbox,
        });
        prev_y = Some(line.y_mid);
    }

    flush_para(&mut para_buf, &mut para_bbox, blocks, *in_appendix);
}

fn is_heading_or_list_start(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return false;
    }
    let lower = t.to_lowercase();
    lower.starts_with("điều ")
        || lower.starts_with("mục ")
        || lower.starts_with("phần ")
        || lower.starts_with("chương ")
        || t.starts_with("- ")
        || t.starts_with("+ ")
        || t.starts_with("• ")
        || (t.len() >= 3
            && t.chars().next().is_some_and(|c| c.is_ascii_digit() || matches!(c, 'I' | 'V' | 'X'))
            && t.chars().nth(1).is_some_and(|c| c == '.' || c == ')'))
}

fn classify_block_kind(text: &str) -> BlockKind {
    let lower = text.to_lowercase();
    if lower.starts_with("phụ lục") || lower.starts_with("biểu ") {
        BlockKind::AppendixHeading
    } else if text.len() <= 110
        && (lower.starts_with("điều ")
            || lower.starts_with("phần ")
            || lower.starts_with("chương ")
            || lower.starts_with("i.")
            || lower.starts_with("ii.")
            || lower.starts_with("iii.")
            || text.chars().filter(|c| c.is_alphabetic()).all(|c| c.is_uppercase()))
    {
        BlockKind::Heading
    } else {
        BlockKind::Paragraph
    }
}

/// Match classification for Administrative Context Engine disambiguation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JurisdictionMatchKind {
    /// Confirmed direct mention of the configured commune/ward, alias, or subordinate village.
    Direct,
    /// Mention of a different unit sharing the same bare name (e.g., "Huyện Giao Thủy" vs "Xã Giao Thủy")
    /// or a former administrative name requiring user verification.
    AmbiguousOrFormer,
    /// General directive applying to all communes/wards ("UBND các xã, phường", "các xã, thị trấn", "toàn tỉnh").
    GeneralDirective,
    None,
}

/// Checks if `needle` appears in `haystack` on clean Vietnamese word boundaries (never inside another word
/// and never followed immediately by a differentiating compass/number suffix like "Đông", "Tây", "Nam", "Bắc", "1", "2").
fn contains_exact_unit_name(haystack_lower: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return false;
    }
    let mut start = 0;
    while let Some(pos) = haystack_lower[start..].find(needle_lower) {
        let abs = start + pos;
        let end = abs + needle_lower.len();
        let prev_ok = abs == 0
            || !haystack_lower[..abs]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric());
        let after = &haystack_lower[end..];
        let next_ok = after.is_empty()
            || !after.chars().next().is_some_and(|c| c.is_alphanumeric());
        if prev_ok && next_ok {
            // Reject sub-variants like "Xã Giao Thủy Đông" or "Xã Giao Thủy 2" when searching for "Xã Giao Thủy".
            let after_trimmed = after.trim_start();
            let is_compound_variant = ["đông", "tây", "nam", "bắc", "trung", "hạ", "thượng", "1", "2", "3"]
                .iter()
                .any(|suffix| {
                    after_trimmed.starts_with(suffix)
                        && !after_trimmed[suffix.len()..]
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_alphanumeric())
                });
            if !is_compound_variant {
                return true;
            }
        }
        start = abs + needle_lower.len();
    }
    false
}

/// Classifies a text block against the user's [`AdminJurisdictionProfile`].
pub fn classify_jurisdiction_match(text_raw: &str, profile: &AdminJurisdictionProfile) -> JurisdictionMatchKind {
    let text_norm = normalize_vi_text(text_raw).to_lowercase();
    let text_lower = text_norm.as_str();
    let target = normalize_vi_text(&profile.commune_or_ward).to_lowercase();
    let bare = profile.bare_name().to_lowercase();

    // 1. Direct match on full unit name (e.g. "xã giao thủy"), confirmed aliases, code, or subordinate villages.
    if !target.is_empty() && contains_exact_unit_name(text_lower, &target) {
        return JurisdictionMatchKind::Direct;
    }
    for alias in &profile.aliases {
        let al = alias.to_lowercase();
        if !al.is_empty() && contains_exact_unit_name(text_lower, &al) {
            return JurisdictionMatchKind::Direct;
        }
    }
    if !profile.code.trim().is_empty() && contains_exact_unit_name(text_lower, &profile.code.trim().to_lowercase()) {
        return JurisdictionMatchKind::Direct;
    }
    for village in &profile.villages {
        let vl = village.to_lowercase();
        if !vl.is_empty() && contains_exact_unit_name(text_lower, &vl) {
            return JurisdictionMatchKind::Direct;
        }
    }

    // 2. Check bare name (e.g. "giao thủy"):
    //    - If preceded by a DIFFERENT administrative level ("huyện giao thủy", "thị trấn giao thủy", "tỉnh giao thủy")
    //      or followed by a differentiating suffix ("giao thủy đông"), classify as AmbiguousOrFormer!
    //    - Otherwise if in a table row or bare column, treat as Direct if no conflicting level prefix exists.
    if !bare.is_empty() && bare != target && text_lower.contains(&bare) {
        let conflicting_prefixes = ["huyện ", "quận ", "thị trấn ", "phường ", "thành phố ", "tỉnh "];
        let target_is_commune = target.starts_with("xã ");
        let target_is_ward = target.starts_with("phường ");
        for pref in conflicting_prefixes {
            if (target_is_commune && pref != "xã ") || (target_is_ward && pref != "phường ") {
                let conflicting = format!("{pref}{bare}");
                if text_lower.contains(&conflicting) {
                    return JurisdictionMatchKind::AmbiguousOrFormer;
                }
            }
        }
        if contains_exact_unit_name(text_lower, &bare) {
            return JurisdictionMatchKind::Direct;
        }
        return JurisdictionMatchKind::AmbiguousOrFormer;
    }

    // 3. Former administrative names — NEVER silently merged with Direct!
    for former in &profile.former_names {
        let fl = former.to_lowercase();
        if !fl.is_empty() && contains_exact_unit_name(text_lower, &fl) {
            return JurisdictionMatchKind::AmbiguousOrFormer;
        }
    }

    // 4. General administrative directives applying to all communes/wards.
    let general_markers = [
        "ubnd các xã",
        "ủy ban nhân dân các xã",
        "các xã, phường",
        "các xã, thị trấn",
        "tất cả các xã",
        "các đơn vị cấp xã",
        "ubnd cấp xã",
        "áp dụng chung",
        "trên địa bàn toàn tỉnh",
        "các địa phương",
    ];
    if general_markers.iter().any(|m| text_lower.contains(m)) {
        return JurisdictionMatchKind::GeneralDirective;
    }

    JurisdictionMatchKind::None
}

fn looks_like_task_or_deadline(text_lower: &str) -> bool {
    let task_markers = [
        "giao ",
        "chủ trì",
        "phối hợp",
        "hoàn thành",
        "trước ngày",
        "chậm nhất",
        "thời hạn",
        "hạn chót",
        "trong tháng",
        "báo cáo trước",
        "tổ chức thực hiện",
        "yêu cầu",
        "đề nghị",
        "biểu mẫu",
    ];
    task_markers.iter().any(|m| text_lower.contains(m))
}

fn looks_like_legal_reference(text_lower: &str) -> bool {
    let legal_markers = [
        "căn cứ ",
        "nghị định số",
        "thông tư số",
        "quyết định số",
        "công văn số",
        "nghị quyết số",
        "chỉ thị số",
        "luật ",
        "điều ",
    ];
    legal_markers.iter().any(|m| text_lower.contains(m))
}

/// Runs the full on-device Grounded RAG + Administrative Context query over an indexed PDF.
pub fn query_pdf_intelligence(
    index: &PdfDocumentIndex,
    question: &str,
    mode: PdfQueryMode,
    scope: PdfQueryScope,
    selection_text: Option<&str>,
    profile: &AdminJurisdictionProfile,
) -> PdfIntelligenceResponse {
    let query_norm = normalize_vi_text(question);
    let query_lower = query_norm.to_lowercase();
    let query_tokens: Vec<String> = query_lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.chars().count() >= 2)
        .map(|s| s.to_string())
        .collect();

    // Filter pages according to scope.
    let scoped_pages: Vec<&IndexedPage> = match scope {
        PdfQueryScope::CurrentPage(p) => index.pages.iter().filter(|pg| pg.page_1based == p).collect(),
        _ => index.pages.iter().collect(),
    };

    let mut direct_blocks: Vec<&IndexedBlock> = Vec::new();
    let mut general_blocks: Vec<&IndexedBlock> = Vec::new();
    let mut ambiguous_blocks: Vec<&IndexedBlock> = Vec::new();
    let mut direct_rows: Vec<&ExtractedTableRow> = Vec::new();
    let mut task_blocks: Vec<&IndexedBlock> = Vec::new();
    let mut legal_blocks: Vec<&IndexedBlock> = Vec::new();
    let mut scored_blocks: Vec<(f32, &IndexedBlock)> = Vec::new();

    for page in &scoped_pages {
        for block in &page.blocks {
            let j_match = classify_jurisdiction_match(&block.text_lower, profile);
            match j_match {
                JurisdictionMatchKind::Direct => direct_blocks.push(block),
                JurisdictionMatchKind::GeneralDirective => general_blocks.push(block),
                JurisdictionMatchKind::AmbiguousOrFormer => ambiguous_blocks.push(block),
                JurisdictionMatchKind::None => {}
            }
            if looks_like_task_or_deadline(&block.text_lower) {
                task_blocks.push(block);
            }
            if looks_like_legal_reference(&block.text_lower) {
                legal_blocks.push(block);
            }

            // Hybrid keyword + jurisdiction + table score for general Q&A ranking.
            let mut score = 0.0f32;
            for tok in &query_tokens {
                if block.text_lower.contains(tok.as_str()) {
                    score += 2.0;
                }
            }
            if !query_lower.is_empty() && block.text_lower.contains(&query_lower) {
                score += 6.0;
            }
            if j_match == JurisdictionMatchKind::Direct {
                score += 4.5;
            } else if j_match == JurisdictionMatchKind::GeneralDirective {
                score += 1.5;
            }
            if block.kind == BlockKind::TableRow && (query_lower.contains("số liệu") || query_lower.contains("bảng") || query_lower.contains("phụ lục")) {
                score += 3.0;
            }
            if score > 0.0 {
                scored_blocks.push((score, block));
            }
        }

        for row in &page.table_rows {
            let row_lower = row.joined_text().to_lowercase();
            if classify_jurisdiction_match(&row_lower, profile) == JurisdictionMatchKind::Direct {
                direct_rows.push(row);
            }
        }
    }

    scored_blocks.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.page_1based.cmp(&b.1.page_1based)));

    let mut citations: Vec<PdfCitation> = Vec::new();
    let mut seen_cite: HashSet<(usize, String)> = HashSet::new();
    let mut push_cite = |page_1based: usize, bbox: [f32; 4], excerpt: &str| {
        let short: String = excerpt.chars().take(120).collect();
        if seen_cite.insert((page_1based, short.clone())) && citations.len() < 16 {
            citations.push(PdfCitation {
                page_1based,
                bbox: Some(bbox),
                excerpt: short,
            });
        }
    };

    // Build structured 6-section Markdown answer per specification (§6).
    let mut md = String::new();
    let jurisdiction_label = profile.display_name();

    // Section 1: Tóm tắt ngắn
    md.push_str("### 1. Tóm tắt ngắn\n");
    if scope == PdfQueryScope::Selection
        && let Some(sel) = selection_text.filter(|s| !s.trim().is_empty())
    {
        md.push_str(&format!(
            "- Phạm vi phân tích: **Vùng đang chọn** ({} ký tự).\n",
            sel.chars().count()
        ));
    } else {
        md.push_str(&format!(
            "- Tài liệu gồm **{} trang** ({} trang có lớp chữ, {} trang scan).\n",
            index.total_pages, index.text_pages, index.scanned_pages
        ));
    }

    let has_jurisdiction = !profile.commune_or_ward.trim().is_empty();
    if has_jurisdiction {
        if direct_blocks.is_empty() && direct_rows.is_empty() {
            md.push_str(&format!(
                "- Địa bàn **{}**: **Không tìm thấy nhắc tên trực tiếp** trong phạm vi đã lập chỉ mục.\n",
                jurisdiction_label
            ));
        } else {
            md.push_str(&format!(
                "- Địa bàn **{}**: Tìm thấy **{} đoạn/mục liên quan trực tiếp** và **{} dòng bảng số liệu**.\n",
                jurisdiction_label,
                direct_blocks.len(),
                direct_rows.len()
            ));
        }
    }

    // Mode-specific highlight summary
    match mode {
        PdfQueryMode::SummarizeAll => {
            let headings: Vec<&IndexedBlock> = scoped_pages
                .iter()
                .flat_map(|p| p.blocks.iter())
                .filter(|b| matches!(b.kind, BlockKind::Heading | BlockKind::AppendixHeading))
                .take(8)
                .collect();
            if !headings.is_empty() {
                md.push_str("- **Cấu trúc / mục chính trong văn bản:**\n");
                for h in headings {
                    md.push_str(&format!("  - {} *(Trang {})*\n", h.text, h.page_1based));
                    push_cite(h.page_1based, h.bbox, &h.text);
                }
            }
        }
        PdfQueryMode::LegalReferences => {
            md.push_str(&format!("- Tìm thấy **{} đoạn viện dẫn căn cứ / văn bản pháp lý**.\n", legal_blocks.len()));
        }
        PdfQueryMode::TasksAndDeadlines => {
            md.push_str(&format!("- Tìm thấy **{} đoạn có nội dung giao nhiệm vụ / thời hạn**.\n", task_blocks.len()));
        }
        PdfQueryMode::ExtractTableData => {
            let total_rows: usize = scoped_pages.iter().map(|p| p.table_rows.len()).sum();
            md.push_str(&format!("- Trích xuất được **{} dòng bảng** trong phạm vi ({} dòng khớp trực tiếp địa bàn).\n", total_rows, direct_rows.len()));
        }
        PdfQueryMode::MyJurisdictionSummary | PdfQueryMode::AskQuestion => {}
    }

    // Section 2: Nội dung liên quan trực tiếp đến địa bàn
    md.push_str("\n### 2. Nội dung liên quan trực tiếp đến địa bàn\n");
    if !has_jurisdiction {
        md.push_str("- Chưa cấu hình hồ sơ địa bàn (ví dụ: *Xã Giao Thủy*). Hãy nhập tên xã/phường ở thanh Hồ sơ địa bàn phía trên để lọc riêng.\n");
    } else if direct_blocks.is_empty() {
        md.push_str(&format!(
            "- Không có đoạn văn bản nào nêu đích danh **{}** trong phạm vi đã tìm. Không suy diễn hoặc lấy số liệu từ địa bàn khác.\n",
            jurisdiction_label
        ));
    } else {
        for b in direct_blocks.iter().take(10) {
            let app_tag = if b.in_appendix { " · Phụ lục" } else { "" };
            md.push_str(&format!("- {} **[Trang {}{}]**\n", b.text, b.page_1based, app_tag));
            push_cite(b.page_1based, b.bbox, &b.text);
        }
    }

    // Section 3: Nội dung áp dụng chung
    md.push_str("\n### 3. Nội dung áp dụng chung (UBND các xã, phường / toàn tỉnh)\n");
    if general_blocks.is_empty() {
        md.push_str("- Không phát hiện đoạn chỉ đạo áp dụng chung cho toàn bộ cấp xã trong phạm vi này.\n");
    } else {
        for b in general_blocks.iter().take(6) {
            md.push_str(&format!("- {} **[Trang {}]**\n", b.text, b.page_1based));
            push_cite(b.page_1based, b.bbox, &b.text);
        }
    }

    // Section 4: Bảng số liệu hoặc danh sách nhiệm vụ, thời hạn
    let mut export_tsv_lines: Vec<String> = Vec::new();
    md.push_str("\n### 4. Bảng số liệu / Nhiệm vụ & thời hạn\n");
    let rows_to_show: Vec<&ExtractedTableRow> = if !direct_rows.is_empty() {
        direct_rows.iter().copied().take(12).collect()
    } else if mode == PdfQueryMode::ExtractTableData {
        scoped_pages
            .iter()
            .flat_map(|p| p.table_rows.iter())
            .take(15)
            .collect()
    } else {
        Vec::new()
    };

    if !rows_to_show.is_empty() {
        let headers = if !rows_to_show[0].headers.is_empty() {
            rows_to_show[0].headers.clone()
        } else {
            (1..=rows_to_show[0].cells.len())
                .map(|i| format!("Cột {i}"))
                .collect()
        };
        let mut hdr_row = headers.clone();
        hdr_row.push("Trang".to_string());
        export_tsv_lines.push(hdr_row.join("\t"));

        md.push_str("| ");
        md.push_str(&hdr_row.join(" | "));
        md.push_str(" |\n|");
        for _ in &hdr_row {
            md.push_str(" --- |");
        }
        md.push('\n');

        for r in &rows_to_show {
            let mut vals = r.cells.clone();
            while vals.len() < headers.len() {
                vals.push(String::new());
            }
            vals.truncate(headers.len());
            vals.push(format!("Trang {}", r.page_1based));
            export_tsv_lines.push(vals.join("\t"));
            md.push_str("| ");
            md.push_str(&vals.join(" | "));
            md.push_str(" |\n");
            push_cite(r.page_1based, r.bbox, &r.joined_text());
        }
        if let Some(unit) = rows_to_show.iter().find(|r| !r.unit_hint.is_empty()).map(|r| &r.unit_hint) {
            md.push_str(&format!("\n*Ghi chú đơn vị tính:* {unit}\n"));
        }
    } else if mode == PdfQueryMode::LegalReferences && !legal_blocks.is_empty() {
        for b in legal_blocks.iter().take(10) {
            md.push_str(&format!("- {} **[Trang {}]**\n", b.text, b.page_1based));
            push_cite(b.page_1based, b.bbox, &b.text);
        }
    } else if !task_blocks.is_empty() && mode != PdfQueryMode::MyJurisdictionSummary {
        for b in task_blocks.iter().take(8) {
            md.push_str(&format!("- {} **[Trang {}]**\n", b.text, b.page_1based));
            push_cite(b.page_1based, b.bbox, &b.text);
        }
    } else if mode == PdfQueryMode::MyJurisdictionSummary {
        let own_tasks: Vec<&IndexedBlock> = direct_blocks
            .iter()
            .copied()
            .filter(|b| looks_like_task_or_deadline(&b.text_lower))
            .take(8)
            .collect();
        if own_tasks.is_empty() {
            md.push_str(&format!(
                "- Không có bảng số liệu hoặc nhiệm vụ riêng nào của **{jurisdiction_label}** trong phạm vi đã chọn (không mượn dữ liệu của địa bàn khác).\n"
            ));
        } else {
            for b in own_tasks {
                md.push_str(&format!("- {} **[Trang {}]**\n", b.text, b.page_1based));
                push_cite(b.page_1based, b.bbox, &b.text);
            }
        }
    } else if !scored_blocks.is_empty() && scope != PdfQueryScope::MyJurisdiction {
        for (_, b) in scored_blocks.iter().take(6) {
            md.push_str(&format!("- {} **[Trang {}]**\n", b.text, b.page_1based));
            push_cite(b.page_1based, b.bbox, &b.text);
        }
    } else {
        md.push_str("- Không có bảng số liệu hoặc danh sách nhiệm vụ khớp trực tiếp trong phạm vi đã chọn.\n");
    }

    // Section 5: Trích dẫn trang PDF và đoạn nguồn
    drop(push_cite);
    md.push_str("\n### 5. Trích dẫn trang PDF & đoạn nguồn\n");
    if citations.is_empty() {
        md.push_str("- Không có đoạn trích dẫn khớp trực tiếp.\n");
    } else {
        let mut by_page: BTreeMap<usize, Vec<&PdfCitation>> = BTreeMap::new();
        for c in &citations {
            by_page.entry(c.page_1based).or_default().push(c);
        }
        for (pg, list) in by_page {
            md.push_str(&format!("- **Trang {pg}:** {}\n", list[0].excerpt));
        }
    }

    // Section 6: Thông tin chưa đủ căn cứ hoặc cần xác minh
    md.push_str("\n### 6. Thông tin chưa đủ căn cứ / cần xác minh\n");
    let mut caveats = 0usize;
    let scanned_nums = index.scanned_page_numbers();
    if !scanned_nums.is_empty() {
        caveats += 1;
        let preview: Vec<String> = scanned_nums.iter().take(10).map(|p| p.to_string()).collect();
        md.push_str(&format!(
            "- Phát hiện **{} trang ảnh scan không có lớp chữ** (Trang {}{}). Cần chạy OCR tiếng Việt để đọc nội dung các trang này; hệ thống không tự suy đoán nội dung trang scan.\n",
            scanned_nums.len(),
            preview.join(", "),
            if scanned_nums.len() > 10 { ", ..." } else { "" }
        ));
    }
    if !ambiguous_blocks.is_empty() {
        caveats += 1;
        md.push_str(&format!(
            "- Phát hiện **{} đoạn nhắc tới đơn vị cùng tên khác cấp hoặc tên đơn vị hành chính cũ** — đã tách riêng, KHÔNG tự đồng nhất với **{}**:\n",
            ambiguous_blocks.len(),
            jurisdiction_label
        ));
        for b in ambiguous_blocks.iter().take(4) {
            md.push_str(&format!("  - {} *(Trang {} — cần xác minh)*\n", b.text, b.page_1based));
            if !citations.iter().any(|c| c.page_1based == b.page_1based && c.excerpt == b.text) {
                citations.push(PdfCitation {
                    page_1based: b.page_1based,
                    bbox: Some(b.bbox),
                    excerpt: b.text.chars().take(140).collect(),
                });
            }
        }
    }
    if caveats == 0 {
        md.push_str("- Toàn bộ kết quả trên được trích xuất trực tiếp từ lớp văn bản của PDF; không có suy đoán ngoài tài liệu.\n");
    }

    // Build compact prompt-injection-safe RAG context for optional external/local LLM follow-up.
    let mut rag = String::new();
    rag.push_str(&format!(
        "[GEARAI PDF RAG CONTEXT | pages={} | text_pages={} | scanned_pages={} | jurisdiction={}]\n",
        index.total_pages, index.text_pages, index.scanned_pages, jurisdiction_label
    ));
    for c in citations.iter().take(12) {
        rag.push_str(&format!(
            "- [Trang {}] {}\n",
            c.page_1based,
            neutralize_prompt_injection(&c.excerpt)
        ));
    }

    PdfIntelligenceResponse {
        markdown: md,
        citations,
        export_table_tsv: (!export_tsv_lines.is_empty()).then(|| export_tsv_lines.join("\n")),
        grounded_rag_context: rag,
        direct_hit_count: direct_blocks.len() + direct_rows.len(),
        general_hit_count: general_blocks.len(),
        ambiguous_hit_count: ambiguous_blocks.len(),
    }
}
