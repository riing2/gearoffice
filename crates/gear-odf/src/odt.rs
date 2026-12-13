// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearODF 2.0 — Independent OpenDocument Text (ODT/OTT) Reader & Native Lossless Saver (§3).
//!
//! Preserves OpenDocument native identity and format — NEVER forces ODT -> DOCX conversion!

use std::path::{Path, PathBuf};

use gear_ooxml::{BorrowedEvent, PackageReader, XmlScratch, XmlStreamReader, local_name_str};

use crate::error::OdfError;
use crate::package::{MIMETYPE_ODT, MIMETYPE_OTT, ManifestEntry, OdfMetadata, OdfPackage};
use crate::writer::SourceFileStamp;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OdtParagraph {
    pub index: usize,
    pub style_name: Option<String>,
    pub outline_level: Option<u8>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OdtTable {
    pub name: Option<String>,
    pub rows: Vec<Vec<String>>,
}

#[derive(Clone, Debug)]
pub struct OdtDocument {
    pub path: PathBuf,
    pub is_template: bool,
    pub metadata: OdfMetadata,
    pub paragraphs: Vec<OdtParagraph>,
    pub tables: Vec<OdtTable>,
    pub embedded_objects: Vec<String>,
    pub manifest: Vec<ManifestEntry>,
    pub has_encryption: bool,
    pub source_stamp: SourceFileStamp,
}

impl OdtDocument {
    pub fn open(path: &Path) -> Result<Self, OdfError> {
        let source_stamp = SourceFileStamp::capture(path)?;
        let pkg = OdfPackage::open_any(path)?;
        if pkg.has_encryption {
            return Err(OdfError::Encrypted);
        }
        let is_template = pkg.mimetype.as_deref() == Some(MIMETYPE_OTT)
            || path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("ott"));
        if let Some(ref mt) = pkg.mimetype {
            if !mt.is_empty() && mt != MIMETYPE_ODT && mt != MIMETYPE_OTT {
                return Err(OdfError::InvalidFormat(format!(
                    "expected ODT/OTT mimetype, found '{mt}'"
                )));
            }
        }

        let embedded_objects: Vec<String> = pkg
            .manifest
            .iter()
            .filter(|e| e.full_path.starts_with("Object ") || e.full_path.starts_with("Pictures/"))
            .map(|e| e.full_path.clone())
            .collect();

        let reader = PackageReader::open(path).map_err(|e| OdfError::Package(e.to_string()))?;
        let metadata = parse_odf_metadata(&reader);
        let (paragraphs, tables) = parse_odt_content_xml(&reader)?;

        Ok(Self {
            path: path.to_path_buf(),
            is_template,
            metadata,
            paragraphs,
            tables,
            embedded_objects,
            manifest: pkg.manifest,
            has_encryption: pkg.has_encryption,
            source_stamp,
        })
    }
}

pub(crate) fn parse_odf_metadata(reader: &PackageReader) -> OdfMetadata {
    let mut meta = OdfMetadata::default();
    let Ok(stream) = reader.open_entry_stream("meta.xml") else {
        return meta;
    };
    let mut xml = XmlStreamReader::with_limits(stream, reader.limits());
    let mut scratch = XmlScratch::new();
    let mut cur_field: Option<&'static str> = None;
    let mut text_buf = String::new();
    while let Ok(ev) = xml.next_borrowed(&mut scratch) {
        match ev {
            BorrowedEvent::Eof => break,
            BorrowedEvent::Start { .. } => {
                text_buf.clear();
                cur_field = match scratch.local_name() {
                    "title" => Some("title"),
                    "creator" => Some("creator"),
                    "subject" => Some("subject"),
                    "generator" => Some("generator"),
                    "date" => Some("date"),
                    _ => None,
                };
            }
            BorrowedEvent::Text => {
                if cur_field.is_some() {
                    if let Ok(t) = scratch.text_str() {
                        text_buf.push_str(t);
                    }
                }
            }
            BorrowedEvent::End { .. } => {
                if let Some(f) = cur_field.take() {
                    let v = text_buf.trim().to_string();
                    if !v.is_empty() {
                        match f {
                            "title" => meta.title = Some(v),
                            "creator" => meta.creator = Some(v),
                            "subject" => meta.subject = Some(v),
                            "generator" => meta.generator = Some(v),
                            "date" => meta.date = Some(v),
                            _ => {}
                        }
                    }
                }
            }
            _ => {}
        }
    }
    meta
}

fn parse_odt_content_xml(
    reader: &PackageReader,
) -> Result<(Vec<OdtParagraph>, Vec<OdtTable>), OdfError> {
    let stream = reader
        .open_entry_stream("content.xml")
        .map_err(|e| OdfError::Package(e.to_string()))?;
    let mut xml = XmlStreamReader::with_limits(stream, reader.limits());
    let mut scratch = XmlScratch::new();
    let mut val_buf = String::new();

    let mut paragraphs = Vec::new();
    let mut tables = Vec::new();
    let mut in_para = false;
    let mut cur_style: Option<String> = None;
    let mut cur_level: Option<u8> = None;
    let mut cur_text = String::new();

    let mut in_table = false;
    let mut cur_table = OdtTable {
        name: None,
        rows: Vec::new(),
    };
    let mut cur_row: Vec<String> = Vec::new();
    let mut in_cell = false;
    let mut cur_cell_text = String::new();

    loop {
        let ev = xml
            .next_borrowed(&mut scratch)
            .map_err(|e| OdfError::Xml(e.to_string()))?;
        match ev {
            BorrowedEvent::Eof => break,
            BorrowedEvent::Start { .. } => match scratch.local_name() {
                "table" => {
                    in_table = true;
                    cur_table = OdtTable {
                        name: None,
                        rows: Vec::new(),
                    };
                    for i in 0..scratch.attr_count() {
                        if local_name_str(scratch.attr_name(i)) == "name" {
                            if let Ok(v) = scratch.attr_value(i, &mut val_buf) {
                                cur_table.name = Some(v.to_string());
                            }
                        }
                    }
                }
                "table-row" if in_table => cur_row.clear(),
                "table-cell" if in_table => {
                    in_cell = true;
                    cur_cell_text.clear();
                }
                "p" | "h" if !in_table => {
                    in_para = true;
                    cur_text.clear();
                    cur_style = None;
                    cur_level = None;
                    for i in 0..scratch.attr_count() {
                        match local_name_str(scratch.attr_name(i)) {
                            "style-name" => {
                                if let Ok(v) = scratch.attr_value(i, &mut val_buf) {
                                    cur_style = Some(v.to_string());
                                }
                            }
                            "outline-level" => {
                                if let Ok(v) = scratch.attr_value(i, &mut val_buf) {
                                    cur_level = v.parse::<u8>().ok();
                                }
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            },
            BorrowedEvent::Text => {
                if let Ok(t) = scratch.text_str() {
                    if in_cell {
                        cur_cell_text.push_str(t);
                    } else if in_para {
                        cur_text.push_str(t);
                    }
                }
            }
            BorrowedEvent::End { .. } => match scratch.local_name() {
                "p" | "h" if !in_table && in_para => {
                    paragraphs.push(OdtParagraph {
                        index: paragraphs.len(),
                        style_name: cur_style.take(),
                        outline_level: cur_level.take(),
                        text: std::mem::take(&mut cur_text),
                    });
                    in_para = false;
                }
                "table-cell" if in_table && in_cell => {
                    cur_row.push(std::mem::take(&mut cur_cell_text));
                    in_cell = false;
                }
                "table-row" if in_table => {
                    cur_table.rows.push(std::mem::take(&mut cur_row));
                }
                "table" if in_table => {
                    tables.push(std::mem::replace(
                        &mut cur_table,
                        OdtTable {
                            name: None,
                            rows: Vec::new(),
                        },
                    ));
                    in_table = false;
                }
                _ => {}
            },
            _ => {}
        }
    }

    Ok((paragraphs, tables))
}
