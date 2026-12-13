// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Streaming WordprocessingML Auxiliary Part Readers (Numbering, Settings, Theme,
//! Headers/Footers, Footnotes/Endnotes, Comments, Bookmarks, Content Controls).
//!
//! Built strictly on `gear-ooxml::XmlStreamReader` (ZERO `ibis-*` dependencies).

use std::collections::HashMap;
use std::io::BufRead;

use gear_model_primitives::{RgbColor, Twip};
use gear_ooxml::{
    BorrowedEvent, PackageError, SecurityLimits, XmlScratch, XmlStreamReader, local_name_str,
    unescape_xml_entities_into,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NumberingLevel {
    pub ilvl: u8,
    pub start: u32,
    pub num_fmt: String,
    pub lvl_text: String,
}

#[derive(Clone, Debug, Default)]
pub struct AbstractNumbering {
    pub abstract_num_id: u32,
    pub levels: HashMap<u8, NumberingLevel>,
}

#[derive(Clone, Debug, Default)]
pub struct NumberingTable {
    pub abstract_nums: HashMap<u32, AbstractNumbering>,
    /// Maps `w:num/@w:numId` -> `w:abstractNumId/@w:val`.
    pub num_to_abstract: HashMap<u32, u32>,
}

impl NumberingTable {
    pub fn resolve_level(&self, num_id: u32, ilvl: u8) -> Option<&NumberingLevel> {
        let abs_id = self.num_to_abstract.get(&num_id)?;
        self.abstract_nums.get(abs_id)?.levels.get(&ilvl)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WordSettings {
    pub default_tab_stop: Option<Twip>,
    pub even_and_odd_headers: bool,
    pub mirror_margins: bool,
    pub track_revisions: bool,
    pub zoom_percent: Option<u32>,
    /// Preserved `<w:compat>` child element local names and optional `val` attributes.
    pub compat_flags: Vec<(String, Option<String>)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WordTheme {
    pub major_latin: Option<String>,
    pub minor_latin: Option<String>,
    pub major_east_asia: Option<String>,
    pub minor_east_asia: Option<String>,
    pub major_cs: Option<String>,
    pub minor_cs: Option<String>,
    pub colors: HashMap<String, RgbColor>,
}

impl WordTheme {
    /// Resolves Word theme font aliases (`+mj-lt`, `+mn-lt`, `+mj-ea`, `+mn-ea`, `+mj-cs`, `+mn-cs`).
    pub fn resolve_theme_font<'a>(&'a self, requested: &'a str) -> &'a str {
        match requested {
            "+mj-lt" => self.major_latin.as_deref().unwrap_or(requested),
            "+mn-lt" => self.minor_latin.as_deref().unwrap_or(requested),
            "+mj-ea" => self.major_east_asia.as_deref().unwrap_or(requested),
            "+mn-ea" => self.minor_east_asia.as_deref().unwrap_or(requested),
            "+mj-cs" => self.major_cs.as_deref().unwrap_or(requested),
            "+mn-cs" => self.minor_cs.as_deref().unwrap_or(requested),
            other => other,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeaderFooterPart {
    pub rel_id: String,
    pub part_path: String,
    pub plain_text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteEntry {
    pub id: i64,
    pub note_type: Option<String>,
    pub plain_text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommentEntry {
    pub id: u32,
    pub author: String,
    pub date: Option<String>,
    pub plain_text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookmarkSpan {
    pub id: String,
    pub name: String,
    pub start_paragraph_index: usize,
    pub end_paragraph_index: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentControlInfo {
    pub alias: Option<String>,
    pub tag: Option<String>,
    pub paragraph_index: usize,
}

pub fn parse_numbering_xml<R: BufRead>(
    reader: R,
    limits: SecurityLimits,
) -> Result<NumberingTable, PackageError> {
    let mut xml = XmlStreamReader::with_limits(reader, limits);
    let mut scratch = XmlScratch::new();
    let mut table = NumberingTable::default();
    let mut cur_abs: Option<AbstractNumbering> = None;
    let mut cur_lvl: Option<NumberingLevel> = None;
    let mut cur_num_id: Option<u32> = None;
    let mut val_buf = String::new();

    loop {
        let ev = xml.next_borrowed(&mut scratch)?;
        match ev {
            BorrowedEvent::Eof => break,
            BorrowedEvent::Start { .. } | BorrowedEvent::Empty { .. } => {
                let is_empty = matches!(ev, BorrowedEvent::Empty { .. });
                let loc = scratch.local_name();
                match loc {
                    "abstractNum" if !is_empty => {
                        let id = find_attr_u32(&scratch, "abstractNumId").unwrap_or(0);
                        cur_abs = Some(AbstractNumbering {
                            abstract_num_id: id,
                            levels: HashMap::new(),
                        });
                    }
                    "lvl" if cur_abs.is_some() && !is_empty => {
                        let ilvl = find_attr_u32(&scratch, "ilvl").unwrap_or(0) as u8;
                        cur_lvl = Some(NumberingLevel {
                            ilvl,
                            start: 1,
                            num_fmt: String::new(),
                            lvl_text: String::new(),
                        });
                    }
                    "start" if cur_lvl.is_some() => {
                        if let Some(v) = find_attr_u32(&scratch, "val") {
                            if let Some(ref mut lvl) = cur_lvl {
                                lvl.start = v;
                            }
                        }
                    }
                    "numFmt" if cur_lvl.is_some() => {
                        if let Some(v) = find_attr_unescaped(&scratch, "val", &mut val_buf) {
                            if let Some(ref mut lvl) = cur_lvl {
                                lvl.num_fmt = v;
                            }
                        }
                    }
                    "lvlText" if cur_lvl.is_some() => {
                        if let Some(v) = find_attr_unescaped(&scratch, "val", &mut val_buf) {
                            if let Some(ref mut lvl) = cur_lvl {
                                lvl.lvl_text = v;
                            }
                        }
                    }
                    "num" if !is_empty => {
                        cur_num_id = find_attr_u32(&scratch, "numId");
                    }
                    "abstractNumId" if cur_num_id.is_some() => {
                        if let (Some(num_id), Some(abs_id)) =
                            (cur_num_id, find_attr_u32(&scratch, "val"))
                        {
                            table.num_to_abstract.insert(num_id, abs_id);
                        }
                    }
                    _ => {}
                }
            }
            BorrowedEvent::End { .. } => match scratch.local_name() {
                "lvl" => {
                    if let (Some(abs), Some(lvl)) = (cur_abs.as_mut(), cur_lvl.take()) {
                        abs.levels.insert(lvl.ilvl, lvl);
                    }
                }
                "abstractNum" => {
                    if let Some(abs) = cur_abs.take() {
                        table.abstract_nums.insert(abs.abstract_num_id, abs);
                    }
                }
                "num" => {
                    cur_num_id = None;
                }
                _ => {}
            },
            _ => {}
        }
    }
    Ok(table)
}

pub fn parse_settings_xml<R: BufRead>(
    reader: R,
    limits: SecurityLimits,
) -> Result<WordSettings, PackageError> {
    let mut xml = XmlStreamReader::with_limits(reader, limits);
    let mut scratch = XmlScratch::new();
    let mut out = WordSettings::default();
    let mut in_compat = false;
    let mut val_buf = String::new();

    loop {
        let ev = xml.next_borrowed(&mut scratch)?;
        match ev {
            BorrowedEvent::Eof => break,
            BorrowedEvent::Start { .. } | BorrowedEvent::Empty { .. } => {
                let is_empty = matches!(ev, BorrowedEvent::Empty { .. });
                let loc = scratch.local_name();
                if in_compat {
                    let v = find_attr_unescaped(&scratch, "val", &mut val_buf);
                    out.compat_flags.push((loc.to_string(), v));
                    continue;
                }
                match loc {
                    "compat" if !is_empty => in_compat = true,
                    "defaultTabStop" => {
                        if let Some(v) = find_attr_i64(&scratch, "val") {
                            out.default_tab_stop = Some(Twip(v));
                        }
                    }
                    "evenAndOddHeaders" => out.even_and_odd_headers = attr_bool_default_true(&scratch),
                    "mirrorMargins" => out.mirror_margins = attr_bool_default_true(&scratch),
                    "trackRevisions" => out.track_revisions = attr_bool_default_true(&scratch),
                    "zoom" => {
                        out.zoom_percent = find_attr_u32(&scratch, "percent");
                    }
                    _ => {}
                }
            }
            BorrowedEvent::End { .. } => {
                if scratch.local_name() == "compat" {
                    in_compat = false;
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

pub fn parse_theme_xml<R: BufRead>(
    reader: R,
    limits: SecurityLimits,
) -> Result<WordTheme, PackageError> {
    let mut xml = XmlStreamReader::with_limits(reader, limits);
    let mut scratch = XmlScratch::new();
    let mut theme = WordTheme::default();
    let mut in_major = false;
    let mut in_minor = false;
    let mut in_clr_scheme = false;
    let mut cur_clr_slot: Option<String> = None;
    let mut val_buf = String::new();

    loop {
        let ev = xml.next_borrowed(&mut scratch)?;
        match ev {
            BorrowedEvent::Eof => break,
            BorrowedEvent::Start { .. } | BorrowedEvent::Empty { .. } => {
                let is_empty = matches!(ev, BorrowedEvent::Empty { .. });
                let loc = scratch.local_name();
                match loc {
                    "majorFont" if !is_empty => in_major = true,
                    "minorFont" if !is_empty => in_minor = true,
                    "clrScheme" if !is_empty => in_clr_scheme = true,
                    "latin" if in_major || in_minor => {
                        if let Some(tf) = find_attr_unescaped(&scratch, "typeface", &mut val_buf) {
                            if !tf.is_empty() {
                                if in_major {
                                    theme.major_latin = Some(tf);
                                } else {
                                    theme.minor_latin = Some(tf);
                                }
                            }
                        }
                    }
                    "ea" if in_major || in_minor => {
                        if let Some(tf) = find_attr_unescaped(&scratch, "typeface", &mut val_buf) {
                            if !tf.is_empty() {
                                if in_major {
                                    theme.major_east_asia = Some(tf);
                                } else {
                                    theme.minor_east_asia = Some(tf);
                                }
                            }
                        }
                    }
                    "cs" if in_major || in_minor => {
                        if let Some(tf) = find_attr_unescaped(&scratch, "typeface", &mut val_buf) {
                            if !tf.is_empty() {
                                if in_major {
                                    theme.major_cs = Some(tf);
                                } else {
                                    theme.minor_cs = Some(tf);
                                }
                            }
                        }
                    }
                    "srgbClr" | "sysClr" if in_clr_scheme => {
                        if let Some(ref slot) = cur_clr_slot {
                            let hex = find_attr_unescaped(&scratch, "lastClr", &mut val_buf)
                                .or_else(|| find_attr_unescaped(&scratch, "val", &mut val_buf));
                            if let Some(rgb) = hex.as_deref().and_then(RgbColor::from_hex) {
                                theme.colors.insert(slot.clone(), rgb);
                            }
                        }
                    }
                    other if in_clr_scheme && cur_clr_slot.is_none() && !is_empty => {
                        cur_clr_slot = Some(other.to_string());
                    }
                    _ => {}
                }
            }
            BorrowedEvent::End { .. } => match scratch.local_name() {
                "majorFont" => in_major = false,
                "minorFont" => in_minor = false,
                "clrScheme" => {
                    in_clr_scheme = false;
                    cur_clr_slot = None;
                }
                other if cur_clr_slot.as_deref() == Some(other) => {
                    cur_clr_slot = None;
                }
                _ => {}
            },
            _ => {}
        }
    }
    Ok(theme)
}

pub fn extract_part_plain_text<R: BufRead>(
    reader: R,
    limits: SecurityLimits,
) -> Result<String, PackageError> {
    let mut xml = XmlStreamReader::with_limits(reader, limits);
    let mut scratch = XmlScratch::new();
    let mut out = String::new();
    let mut in_t = false;
    let mut first_p = true;

    loop {
        let ev = xml.next_borrowed(&mut scratch)?;
        match ev {
            BorrowedEvent::Eof => break,
            BorrowedEvent::Start { .. } | BorrowedEvent::Empty { .. } => {
                let is_empty = matches!(ev, BorrowedEvent::Empty { .. });
                match scratch.local_name() {
                    "p" if !is_empty => {
                        if !first_p {
                            out.push('\n');
                        }
                        first_p = false;
                    }
                    "t" if !is_empty => in_t = true,
                    "tab" => out.push('\t'),
                    "br" => out.push('\n'),
                    _ => {}
                }
            }
            BorrowedEvent::Text => {
                if in_t {
                    unescape_xml_entities_into(scratch.text_raw(), &mut out);
                }
            }
            BorrowedEvent::End { .. } => {
                if scratch.local_name() == "t" {
                    in_t = false;
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

pub fn parse_notes_xml<R: BufRead>(
    reader: R,
    limits: SecurityLimits,
    entry_tag: &str,
) -> Result<Vec<NoteEntry>, PackageError> {
    let mut xml = XmlStreamReader::with_limits(reader, limits);
    let mut scratch = XmlScratch::new();
    let mut notes = Vec::new();
    let mut cur: Option<NoteEntry> = None;
    let mut in_t = false;
    let mut val_buf = String::new();

    loop {
        let ev = xml.next_borrowed(&mut scratch)?;
        match ev {
            BorrowedEvent::Eof => break,
            BorrowedEvent::Start { .. } | BorrowedEvent::Empty { .. } => {
                let is_empty = matches!(ev, BorrowedEvent::Empty { .. });
                let loc = scratch.local_name();
                if loc == entry_tag && !is_empty {
                    let id = find_attr_i64(&scratch, "id").unwrap_or(0);
                    let note_type = find_attr_unescaped(&scratch, "type", &mut val_buf);
                    cur = Some(NoteEntry {
                        id,
                        note_type,
                        plain_text: String::new(),
                    });
                } else if cur.is_some() && loc == "t" && !is_empty {
                    in_t = true;
                }
            }
            BorrowedEvent::Text => {
                if in_t {
                    if let Some(ref mut n) = cur {
                        unescape_xml_entities_into(scratch.text_raw(), &mut n.plain_text);
                    }
                }
            }
            BorrowedEvent::End { .. } => {
                let loc = scratch.local_name();
                if loc == "t" {
                    in_t = false;
                } else if loc == entry_tag {
                    if let Some(n) = cur.take() {
                        notes.push(n);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(notes)
}

pub fn parse_comments_xml<R: BufRead>(
    reader: R,
    limits: SecurityLimits,
) -> Result<Vec<CommentEntry>, PackageError> {
    let mut xml = XmlStreamReader::with_limits(reader, limits);
    let mut scratch = XmlScratch::new();
    let mut comments = Vec::new();
    let mut cur: Option<CommentEntry> = None;
    let mut in_t = false;
    let mut val_buf = String::new();

    loop {
        let ev = xml.next_borrowed(&mut scratch)?;
        match ev {
            BorrowedEvent::Eof => break,
            BorrowedEvent::Start { .. } | BorrowedEvent::Empty { .. } => {
                let is_empty = matches!(ev, BorrowedEvent::Empty { .. });
                let loc = scratch.local_name();
                if loc == "comment" && !is_empty {
                    let id = find_attr_u32(&scratch, "id").unwrap_or(0);
                    let author = find_attr_unescaped(&scratch, "author", &mut val_buf)
                        .unwrap_or_default();
                    let date = find_attr_unescaped(&scratch, "date", &mut val_buf);
                    cur = Some(CommentEntry {
                        id,
                        author,
                        date,
                        plain_text: String::new(),
                    });
                } else if cur.is_some() && loc == "t" && !is_empty {
                    in_t = true;
                }
            }
            BorrowedEvent::Text => {
                if in_t {
                    if let Some(ref mut c) = cur {
                        unescape_xml_entities_into(scratch.text_raw(), &mut c.plain_text);
                    }
                }
            }
            BorrowedEvent::End { .. } => {
                let loc = scratch.local_name();
                if loc == "t" {
                    in_t = false;
                } else if loc == "comment" {
                    if let Some(c) = cur.take() {
                        comments.push(c);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(comments)
}

fn find_attr_u32(scratch: &XmlScratch, name: &str) -> Option<u32> {
    for i in 0..scratch.attr_count() {
        if local_name_str(scratch.attr_name(i)) == name {
            return scratch.attr_raw_value(i).parse::<u32>().ok();
        }
    }
    None
}

fn find_attr_i64(scratch: &XmlScratch, name: &str) -> Option<i64> {
    for i in 0..scratch.attr_count() {
        if local_name_str(scratch.attr_name(i)) == name {
            return scratch.attr_raw_value(i).parse::<i64>().ok();
        }
    }
    None
}

fn find_attr_unescaped(scratch: &XmlScratch, name: &str, buf: &mut String) -> Option<String> {
    for i in 0..scratch.attr_count() {
        if local_name_str(scratch.attr_name(i)) == name {
            buf.clear();
            unescape_xml_entities_into(scratch.attr_raw_value(i), buf);
            return Some(buf.clone());
        }
    }
    None
}

fn attr_bool_default_true(scratch: &XmlScratch) -> bool {
    for i in 0..scratch.attr_count() {
        if local_name_str(scratch.attr_name(i)) == "val" {
            let v = scratch.attr_raw_value(i);
            return !(v == "0" || v.eq_ignore_ascii_case("false") || v.eq_ignore_ascii_case("off"));
        }
    }
    true
}
