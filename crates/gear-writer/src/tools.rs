// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Professional Word Tools Built Over Native `NativeWordSession` Commands (`gear-writer` 2.0, §4).
//!
//! Includes:
//! - Find & Replace (run-aware, undoable via `WriterCommand::ReplaceRunRange`).
//! - Navigation Pane / Heading Outline (mapped to exact page numbers via `LayoutSnapshot`).
//! - Word Count & Document Statistics (Vietnamese Unicode-safe).
//! - Format Painter (captures `RunProps` + `ParagraphAlign` and applies via native commands).
//! - Print Preview & Vector PDF Export Plan (page-by-page `PageDisplayList` descriptors).
//! - Mail Merge Foundation (local CSV / key-value records ONLY — zero external execution!).

use std::collections::HashMap;
use std::sync::Arc;

use gear_model_primitives::Emu;
use gear_render::PageDisplayList;
use gear_typography::FontDatabase;
use gear_writer_model::{Block, InlineContent, ParagraphAlign, RunProps};

use crate::commands::{WriterCommand, WriterError};
use crate::session::NativeWordSession;

/// Single search hit inside a body paragraph's run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindMatch {
    pub body_paragraph_index: usize,
    pub run_index: usize,
    pub start_byte: usize,
    pub end_byte: usize,
    pub page_index: Option<usize>,
}

/// Searches all top-level body paragraph runs for `needle` (case-sensitive or case-insensitive).
pub fn find_all(session: &NativeWordSession, needle: &str, case_sensitive: bool) -> Vec<FindMatch> {
    let mut matches = Vec::new();
    if needle.is_empty() {
        return matches;
    }
    let needle_cmp = if case_sensitive {
        needle.to_string()
    } else {
        needle.to_lowercase()
    };

    let mut para_idx = 0usize;
    for blk in &session.document.body {
        if let Block::Paragraph(p) = blk {
            let page_index = session.layout.pages_for_node(p.id).first().copied();
            for (run_idx, r) in p.runs.iter().enumerate() {
                if let Some(txt) = r.content.iter().find_map(|c| match c {
                    InlineContent::Text { text, .. } => Some(text.as_str()),
                    _ => None,
                }) {
                    if case_sensitive {
                        let mut offset = 0usize;
                        while let Some(pos) = txt[offset..].find(&needle_cmp) {
                            let s = offset + pos;
                            let e = s + needle_cmp.len();
                            matches.push(FindMatch {
                                body_paragraph_index: para_idx,
                                run_index: run_idx,
                                start_byte: s,
                                end_byte: e,
                                page_index,
                            });
                            offset = e;
                        }
                    } else {
                        // Case-insensitive match preserving exact UTF-8 byte offsets of original `txt`
                        // for matching-length Unicode slices.
                        let lower = txt.to_lowercase();
                        if lower.len() == txt.len() {
                            let mut offset = 0usize;
                            while let Some(pos) = lower[offset..].find(&needle_cmp) {
                                let s = offset + pos;
                                let e = s + needle_cmp.len();
                                if txt.is_char_boundary(s) && txt.is_char_boundary(e) {
                                    matches.push(FindMatch {
                                        body_paragraph_index: para_idx,
                                        run_index: run_idx,
                                        start_byte: s,
                                        end_byte: e,
                                        page_index,
                                    });
                                }
                                offset = e;
                            }
                        }
                    }
                }
            }
            para_idx += 1;
        }
    }
    matches
}

/// Replaces all occurrences of `needle` with `replacement` via validated, undoable native commands.
/// Iterates in reverse offset order so earlier byte offsets stay valid!
pub fn replace_all_via_commands(
    session: &mut NativeWordSession,
    needle: &str,
    replacement: &str,
    case_sensitive: bool,
    font_db: &FontDatabase,
) -> Result<usize, WriterError> {
    let mut hits = find_all(session, needle, case_sensitive);
    hits.reverse();
    let mut count = 0usize;
    for h in hits {
        session.execute(
            WriterCommand::ReplaceRunRange {
                body_paragraph_index: h.body_paragraph_index,
                run_index: h.run_index,
                start_byte: h.start_byte,
                end_byte: h.end_byte,
                replacement: replacement.to_string(),
            },
            font_db,
        )?;
        count += 1;
    }
    Ok(count)
}

/// Navigation pane heading item mapped to its exact layout page number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavigationHeading {
    pub body_paragraph_index: usize,
    pub level: u8,
    pub title: String,
    pub page_number_1based: Option<u32>,
}

/// Extracts document heading outline (`Heading1`..`Heading6`, `Title`) for the Navigation Pane.
pub fn extract_navigation_outline(session: &NativeWordSession) -> Vec<NavigationHeading> {
    let mut out = Vec::new();
    let mut para_idx = 0usize;
    for blk in &session.document.body {
        if let Block::Paragraph(p) = blk {
            if let Some(ref sid) = p.props.style_id {
                let lvl = match sid.as_str() {
                    "Title" => Some(0),
                    "Heading1" | "Heading 1" => Some(1),
                    "Heading2" | "Heading 2" => Some(2),
                    "Heading3" | "Heading 3" => Some(3),
                    "Heading4" | "Heading 4" => Some(4),
                    "Heading5" | "Heading 5" => Some(5),
                    "Heading6" | "Heading 6" => Some(6),
                    _ => None,
                };
                if let Some(level) = lvl {
                    let title = p.plain_text().trim().to_string();
                    if !title.is_empty() {
                        let page_number_1based = session
                            .layout
                            .pages_for_node(p.id)
                            .first()
                            .and_then(|&pi| session.layout.pages.get(pi))
                            .map(|pg| pg.page_number);
                        out.push(NavigationHeading {
                            body_paragraph_index: para_idx,
                            level,
                            title,
                            page_number_1based,
                        });
                    }
                }
            }
            para_idx += 1;
        }
    }
    out
}

/// Unicode / Vietnamese-safe document statistics (Word Count dialog & status bar).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DocumentStatistics {
    pub pages: usize,
    pub paragraphs: usize,
    pub tables: usize,
    pub words: usize,
    pub chars_with_spaces: usize,
    pub chars_no_spaces: usize,
}

pub fn compute_word_statistics(session: &NativeWordSession) -> DocumentStatistics {
    let mut stats = DocumentStatistics {
        pages: session.layout.page_count(),
        paragraphs: session.document.paragraph_count(),
        tables: session.document.table_count(),
        ..Default::default()
    };
    for blk in &session.document.body {
        accumulate_block_stats(blk, &mut stats);
    }
    stats
}

fn accumulate_block_stats(blk: &Block, stats: &mut DocumentStatistics) {
    match blk {
        Block::Paragraph(p) => {
            let txt = p.plain_text();
            stats.words += txt.split_whitespace().count();
            stats.chars_with_spaces += txt.chars().count();
            stats.chars_no_spaces += txt.chars().filter(|c| !c.is_whitespace()).count();
        }
        Block::Table(t) => {
            for r in &t.rows {
                for c in &r.cells {
                    for inner in &c.blocks {
                        accumulate_block_stats(inner, stats);
                    }
                }
            }
        }
        Block::PreservedUnknown(_) => {}
    }
}

/// Format Painter clipboard capturing run formatting + paragraph alignment (§4).
#[derive(Clone, Debug, Default)]
pub struct FormatPainterState {
    pub active: bool,
    pub run_props: Option<RunProps>,
    pub para_align: Option<ParagraphAlign>,
}

impl FormatPainterState {
    pub fn pick_from_active(&mut self, session: &NativeWordSession) -> bool {
        let pos = session.selection.focus;
        let mut idx = 0usize;
        for blk in &session.document.body {
            if let Block::Paragraph(p) = blk {
                if idx == pos.body_paragraph_index {
                    self.para_align = p.props.align;
                    self.run_props = p.runs.get(pos.run_index).map(|r| r.props.clone());
                    self.active = self.run_props.is_some() || self.para_align.is_some();
                    return self.active;
                }
                idx += 1;
            }
        }
        false
    }

    pub fn apply_to_active(
        &mut self,
        session: &mut NativeWordSession,
        font_db: &FontDatabase,
        keep_active: bool,
    ) -> Result<(), WriterError> {
        if !self.active {
            return Ok(());
        }
        let pos = session.selection.focus;
        if let Some(ref rp) = self.run_props {
            session.execute(
                WriterCommand::SetRunFormatting {
                    body_paragraph_index: pos.body_paragraph_index,
                    run_index: pos.run_index,
                    bold: rp.bold,
                    italic: rp.italic,
                    font_size: rp.font_size,
                    font_ascii: rp.font_ascii.clone(),
                    color: rp.color.clone(),
                },
                font_db,
            )?;
        }
        if let Some(align) = self.para_align {
            session.execute(
                WriterCommand::SetParagraphAlignment {
                    body_paragraph_index: pos.body_paragraph_index,
                    align,
                },
                font_db,
            )?;
        }
        if !keep_active {
            self.active = false;
        }
        Ok(())
    }
}

/// Neutral print-preview & vector PDF page descriptor derived from `PageDisplayList` (§4).
#[derive(Clone, Debug)]
pub struct PdfExportPagePlan {
    pub page_number: u32,
    pub width_pt: f64,
    pub height_pt: f64,
    pub display_list: Arc<PageDisplayList>,
}

/// Builds complete print preview / vector PDF export page plans directly from `NativeWordSession`.
pub fn build_print_preview_and_pdf_plan(
    session: &mut NativeWordSession,
    font_db: &FontDatabase,
) -> Vec<PdfExportPagePlan> {
    if !session.layout.is_complete {
        session.resume_pagination(font_db, None);
    }
    let page_count = session.layout.page_count();
    let mut plans = Vec::with_capacity(page_count);
    for idx in 0..page_count {
        if let Some(dl) = session.page_display_list(idx) {
            plans.push(PdfExportPagePlan {
                page_number: dl.page_number,
                width_pt: Emu(dl.page_width_emu.0).to_points_f64(),
                height_pt: Emu(dl.page_height_emu.0).to_points_f64(),
                display_list: dl,
            });
        }
    }
    plans
}

/// Local-only Mail Merge dataset (CSV/key-value records; ZERO external network/macro execution!).
#[derive(Clone, Debug, Default)]
pub struct MailMergeDataset {
    pub headers: Vec<String>,
    pub records: Vec<HashMap<String, String>>,
}

impl MailMergeDataset {
    /// Parses a local UTF-8 CSV string (header row + data rows).
    pub fn from_csv_local(csv: &str) -> Self {
        let mut lines = csv.lines().filter(|l| !l.trim().is_empty());
        let Some(header_line) = lines.next() else {
            return Self::default();
        };
        let headers: Vec<String> = header_line
            .split(',')
            .map(|h| h.trim().trim_matches('"').to_string())
            .collect();
        let mut records = Vec::new();
        for line in lines {
            let mut row = HashMap::new();
            for (i, val) in line.split(',').enumerate() {
                if let Some(h) = headers.get(i) {
                    row.insert(h.clone(), val.trim().trim_matches('"').to_string());
                }
            }
            records.push(row);
        }
        Self { headers, records }
    }
}

/// Applies one local Mail Merge record by replacing Word-compatible `«field_name»`,
/// `MERGEFIELD field_name`, and `{{field_name}}` placeholders through validated, undoable native
/// `WriterCommand::ReplaceRunRange` calls (`gear-writer` 2.1)!
pub fn apply_mail_merge_record(
    session: &mut NativeWordSession,
    record: &HashMap<String, String>,
    font_db: &FontDatabase,
) -> Result<usize, WriterError> {
    let mut total_replaced = 0usize;
    for (field, value) in record {
        for token in [
            format!("«{field}»"),
            format!("MERGEFIELD {field}"),
            format!("{{{{{field}}}}}"),
        ] {
            total_replaced += replace_all_via_commands(session, &token, value, true, font_db)?;
        }
    }
    Ok(total_replaced)
}
