// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Independent WordprocessingML Reader (`DOCX`, `DOCM`, `DOTX`, `DOTM`).
//!
//! Combines OPC package indexing (`WordPackageIndex`), semantic document model (`WriterDocument`),
//! auxiliary Word parts (numbering, settings, theme, headers, footers, footnotes, endnotes,
//! comments, bookmarks, content controls), and style cascade resolution with theme font/color
//! lookup — ZERO `ibis-*` dependencies.

use std::collections::HashMap;
use std::io::BufRead;
use std::path::Path;

use gear_model_primitives::ColorSpec;
use gear_ooxml::{
    BorrowedEvent, PackageError, PackageReader, SecurityLimits, XmlScratch, XmlStreamReader,
    local_name_str, unescape_xml_entities_into,
};
use gear_writer_model::{ParagraphProps, RunProps, WriterDocument, read_docx_from_package};

use crate::error::WriterFormatError;
use crate::package::WordPackageIndex;
use crate::parts::{
    BookmarkSpan, CommentEntry, ContentControlInfo, HeaderFooterPart, NoteEntry, NumberingTable,
    WordSettings, WordTheme, extract_part_plain_text, parse_comments_xml, parse_notes_xml,
    parse_numbering_xml, parse_settings_xml, parse_theme_xml,
};

/// Source-aware, lossless WordprocessingML package model.
#[derive(Clone, Debug)]
pub struct WordDocumentPackage {
    pub index: WordPackageIndex,
    pub document: WriterDocument,
    pub numbering: NumberingTable,
    pub settings: WordSettings,
    pub theme: WordTheme,
    pub headers: Vec<HeaderFooterPart>,
    pub footers: Vec<HeaderFooterPart>,
    pub footnotes: Vec<NoteEntry>,
    pub endnotes: Vec<NoteEntry>,
    pub comments: Vec<CommentEntry>,
    pub bookmarks: Vec<BookmarkSpan>,
    pub content_controls: Vec<ContentControlInfo>,
}

/// Property origin classification preserving Word style cascade semantics (§7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropertyOrigin {
    Explicit,
    ExplicitlyDisabled,
    Inherited,
    Unspecified,
}

/// Effective resolved run formatting with theme font/color resolution.
#[derive(Clone, Debug)]
pub struct ResolvedRunFormatting {
    pub effective: RunProps,
    pub resolved_latin_font: Option<String>,
    pub resolved_east_asia_font: Option<String>,
    pub resolved_cs_font: Option<String>,
    pub bold_origin: PropertyOrigin,
    pub italic_origin: PropertyOrigin,
}

impl WordDocumentPackage {
    /// Resolves effective run formatting following `docDefaults -> paragraph style -> run style -> direct`,
    /// preserving explicit vs inherited vs unspecified vs explicitly-disabled (`Some(false)`) semantics.
    pub fn resolve_run_formatting(
        &self,
        paragraph_style_id: Option<&str>,
        direct: &RunProps,
    ) -> ResolvedRunFormatting {
        let from_para = self
            .document
            .styles
            .resolve_run_props(paragraph_style_id, &RunProps::default());
        let from_char = if let Some(ref cid) = direct.style_id {
            let char_layer = self
                .document
                .styles
                .resolve_run_props(Some(cid.as_str()), &RunProps::default());
            from_para.merged_with(&char_layer)
        } else {
            from_para
        };
        let effective = from_char.merged_with(direct);

        let bold_origin = classify_bool_origin(direct.bold, from_char.bold);
        let italic_origin = classify_bool_origin(direct.italic, from_char.italic);

        let resolved_latin_font = effective
            .font_ascii
            .as_deref()
            .map(|f| self.theme.resolve_theme_font(f).to_string());
        let resolved_east_asia_font = effective
            .font_east_asia
            .as_deref()
            .map(|f| self.theme.resolve_theme_font(f).to_string());
        let resolved_cs_font = effective
            .font_cs
            .as_deref()
            .map(|f| self.theme.resolve_theme_font(f).to_string());

        ResolvedRunFormatting {
            effective,
            resolved_latin_font,
            resolved_east_asia_font,
            resolved_cs_font,
            bold_origin,
            italic_origin,
        }
    }

    /// Resolves a `ColorSpec` against the document's `WordTheme` without mutating the source spec.
    pub fn resolve_color_rgb(&self, spec: &ColorSpec) -> Option<gear_model_primitives::RgbColor> {
        match spec {
            ColorSpec::Auto => None,
            ColorSpec::Rgb(rgb) => Some(*rgb),
            ColorSpec::Theme { slot, .. } => self.theme.colors.get(slot).copied(),
        }
    }

    /// Resolves effective paragraph properties following `docDefaults -> style basedOn chain -> direct`.
    pub fn resolve_paragraph_props(&self, direct: &ParagraphProps) -> ParagraphProps {
        let mut chain = Vec::new();
        let mut visited = std::collections::HashSet::new();
        let mut cur = direct.style_id.as_deref();
        while let Some(id) = cur {
            if !visited.insert(id) {
                break;
            }
            if let Some(def) = self.document.styles.styles.get(id) {
                chain.push(&def.p_props);
                cur = def.based_on.as_deref();
            } else {
                break;
            }
        }
        let mut acc = self.document.styles.doc_defaults_p.clone();
        for layer in chain.into_iter().rev() {
            acc = merge_paragraph_props(&acc, layer);
        }
        merge_paragraph_props(&acc, direct)
    }

    /// Summary diagnostics for production inspection without exposing private document content.
    pub fn inspection_summary(&self) -> WordInspectionSummary {
        WordInspectionSummary {
            format_kind: self.index.format_kind,
            conformance: self.index.conformance,
            main_part: self.index.main_part.clone(),
            paragraph_count: self.document.paragraph_count(),
            table_count: self.document.table_count(),
            style_count: self.document.styles.styles.len(),
            header_count: self.headers.len(),
            footer_count: self.footers.len(),
            footnote_count: self.footnotes.len(),
            endnote_count: self.endnotes.len(),
            comment_count: self.comments.len(),
            bookmark_count: self.bookmarks.len(),
            content_control_count: self.content_controls.len(),
            media_count: self.index.media_parts.len(),
            has_vba: self.index.vba_part.is_some(),
            has_digital_signatures: self.index.has_digital_signatures,
            has_track_changes: self.document.has_track_changes || self.settings.track_revisions,
        }
    }
}

#[derive(Clone, Debug)]
pub struct WordInspectionSummary {
    pub format_kind: crate::package::WordFormatKind,
    pub conformance: crate::package::WordConformance,
    pub main_part: String,
    pub paragraph_count: usize,
    pub table_count: usize,
    pub style_count: usize,
    pub header_count: usize,
    pub footer_count: usize,
    pub footnote_count: usize,
    pub endnote_count: usize,
    pub comment_count: usize,
    pub bookmark_count: usize,
    pub content_control_count: usize,
    pub media_count: usize,
    pub has_vba: bool,
    pub has_digital_signatures: bool,
    pub has_track_changes: bool,
}

fn classify_bool_origin(direct: Option<bool>, inherited: Option<bool>) -> PropertyOrigin {
    match direct {
        Some(true) => PropertyOrigin::Explicit,
        Some(false) => PropertyOrigin::ExplicitlyDisabled,
        None => match inherited {
            Some(_) => PropertyOrigin::Inherited,
            None => PropertyOrigin::Unspecified,
        },
    }
}

fn merge_paragraph_props(base: &ParagraphProps, over: &ParagraphProps) -> ParagraphProps {
    ParagraphProps {
        style_id: over.style_id.clone().or_else(|| base.style_id.clone()),
        align: over.align.or(base.align),
        space_before: over.space_before.or(base.space_before),
        space_after: over.space_after.or(base.space_after),
        line_spacing: over.line_spacing.or(base.line_spacing),
        indent_left: over.indent_left.or(base.indent_left),
        indent_right: over.indent_right.or(base.indent_right),
        indent_first_line: over.indent_first_line.or(base.indent_first_line),
        indent_hanging: over.indent_hanging.or(base.indent_hanging),
        keep_with_next: over.keep_with_next.or(base.keep_with_next),
        keep_lines: over.keep_lines.or(base.keep_lines),
        page_break_before: over.page_break_before.or(base.page_break_before),
        widow_control: over.widow_control.or(base.widow_control),
        numbering: over.numbering.clone().or_else(|| base.numbering.clone()),
    }
}

/// Reads a DOCX/DOCM/DOTX/DOTM file into a full source-aware [`WordDocumentPackage`].
pub fn read_word_file(path: &Path) -> Result<WordDocumentPackage, WriterFormatError> {
    let pkg = PackageReader::open(path)?;
    read_word_package(&pkg)
}

/// Reads an already-opened [`PackageReader`] into a full source-aware [`WordDocumentPackage`].
pub fn read_word_package(pkg: &PackageReader) -> Result<WordDocumentPackage, WriterFormatError> {
    let index = WordPackageIndex::inspect(pkg)?;
    let document = read_docx_from_package(pkg)?;
    let limits = pkg.limits();

    let numbering = index
        .numbering_part
        .as_deref()
        .and_then(|p| pkg.open_entry_stream(p).ok())
        .and_then(|s| parse_numbering_xml(s, limits).ok())
        .unwrap_or_default();

    let settings = index
        .settings_part
        .as_deref()
        .and_then(|p| pkg.open_entry_stream(p).ok())
        .and_then(|s| parse_settings_xml(s, limits).ok())
        .unwrap_or_default();

    let theme = index
        .theme_part
        .as_deref()
        .and_then(|p| pkg.open_entry_stream(p).ok())
        .and_then(|s| parse_theme_xml(s, limits).ok())
        .unwrap_or_default();

    let mut headers = Vec::with_capacity(index.headers.len());
    for (rel_id, part_path) in &index.headers {
        let plain_text = pkg
            .open_entry_stream(part_path)
            .ok()
            .and_then(|s| extract_part_plain_text(s, limits).ok())
            .unwrap_or_default();
        headers.push(HeaderFooterPart {
            rel_id: rel_id.clone(),
            part_path: part_path.clone(),
            plain_text,
        });
    }

    let mut footers = Vec::with_capacity(index.footers.len());
    for (rel_id, part_path) in &index.footers {
        let plain_text = pkg
            .open_entry_stream(part_path)
            .ok()
            .and_then(|s| extract_part_plain_text(s, limits).ok())
            .unwrap_or_default();
        footers.push(HeaderFooterPart {
            rel_id: rel_id.clone(),
            part_path: part_path.clone(),
            plain_text,
        });
    }

    let footnotes = index
        .footnotes_part
        .as_deref()
        .and_then(|p| pkg.open_entry_stream(p).ok())
        .and_then(|s| parse_notes_xml(s, limits, "footnote").ok())
        .unwrap_or_default();

    let endnotes = index
        .endnotes_part
        .as_deref()
        .and_then(|p| pkg.open_entry_stream(p).ok())
        .and_then(|s| parse_notes_xml(s, limits, "endnote").ok())
        .unwrap_or_default();

    let comments = index
        .comments_part
        .as_deref()
        .and_then(|p| pkg.open_entry_stream(p).ok())
        .and_then(|s| parse_comments_xml(s, limits).ok())
        .unwrap_or_default();

    let (bookmarks, content_controls) = pkg
        .open_entry_stream(&index.main_part)
        .ok()
        .and_then(|s| scan_bookmarks_and_sdts(s, limits).ok())
        .unwrap_or_default();

    Ok(WordDocumentPackage {
        index,
        document,
        numbering,
        settings,
        theme,
        headers,
        footers,
        footnotes,
        endnotes,
        comments,
        bookmarks,
        content_controls,
    })
}

fn scan_bookmarks_and_sdts<R: BufRead>(
    reader: R,
    limits: SecurityLimits,
) -> Result<(Vec<BookmarkSpan>, Vec<ContentControlInfo>), PackageError> {
    let mut xml = XmlStreamReader::with_limits(reader, limits);
    let mut scratch = XmlScratch::new();
    let mut bookmarks: Vec<BookmarkSpan> = Vec::new();
    let mut open_bm: HashMap<String, usize> = HashMap::new();
    let mut sdts: Vec<ContentControlInfo> = Vec::new();
    let mut cur_sdt: Option<ContentControlInfo> = None;
    let mut para_idx = 0usize;
    let mut in_body = false;
    let mut val_buf = String::new();

    loop {
        let ev = xml.next_borrowed(&mut scratch)?;
        match ev {
            BorrowedEvent::Eof => break,
            BorrowedEvent::Start { .. } | BorrowedEvent::Empty { .. } => {
                let is_empty = matches!(ev, BorrowedEvent::Empty { .. });
                let loc = scratch.local_name();
                match loc {
                    "body" if !is_empty => in_body = true,
                    "p" if in_body && !is_empty => para_idx += 1,
                    "bookmarkStart" if in_body => {
                        let id = find_attr(&scratch, "id", &mut val_buf).unwrap_or_default();
                        let name = find_attr(&scratch, "name", &mut val_buf).unwrap_or_default();
                        let idx = bookmarks.len();
                        open_bm.insert(id.clone(), idx);
                        bookmarks.push(BookmarkSpan {
                            id,
                            name,
                            start_paragraph_index: para_idx.saturating_sub(1),
                            end_paragraph_index: None,
                        });
                    }
                    "bookmarkEnd" if in_body => {
                        if let Some(id) = find_attr(&scratch, "id", &mut val_buf) {
                            if let Some(&idx) = open_bm.get(&id) {
                                bookmarks[idx].end_paragraph_index =
                                    Some(para_idx.saturating_sub(1));
                            }
                        }
                    }
                    "sdtPr" if in_body && !is_empty => {
                        cur_sdt = Some(ContentControlInfo {
                            alias: None,
                            tag: None,
                            paragraph_index: para_idx,
                        });
                    }
                    "alias" if cur_sdt.is_some() => {
                        if let Some(v) = find_attr(&scratch, "val", &mut val_buf) {
                            if let Some(ref mut s) = cur_sdt {
                                s.alias = Some(v);
                            }
                        }
                    }
                    "tag" if cur_sdt.is_some() => {
                        if let Some(v) = find_attr(&scratch, "val", &mut val_buf) {
                            if let Some(ref mut s) = cur_sdt {
                                s.tag = Some(v);
                            }
                        }
                    }
                    _ => {}
                }
            }
            BorrowedEvent::End { .. } => {
                if scratch.local_name() == "sdtPr" {
                    if let Some(s) = cur_sdt.take() {
                        sdts.push(s);
                    }
                }
            }
            _ => {}
        }
    }
    Ok((bookmarks, sdts))
}

fn find_attr(scratch: &XmlScratch, name: &str, buf: &mut String) -> Option<String> {
    for i in 0..scratch.attr_count() {
        if local_name_str(scratch.attr_name(i)) == name {
            buf.clear();
            unescape_xml_entities_into(scratch.attr_raw_value(i), buf);
            return Some(buf.clone());
        }
    }
    None
}
