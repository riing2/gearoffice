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
            return Err(OdfError::Encrypted("ODT package is encrypted".to_string()));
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
                    let t = scratch.text_raw();
                    text_buf.push_str(t);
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
                let t = scratch.text_raw();
                if in_cell {
                    cur_cell_text.push_str(t);
                } else if in_para {
                    cur_text.push_str(t);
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


/// Native transactional ODT/OTT paragraph edit & save (`GearODF` 2.1, §1, §3).
/// Patches `content.xml` in place while preserving `mimetype`, `META-INF/manifest.xml`,
/// `styles.xml`, `meta.xml`, `settings.xml`, and all embedded `Pictures/`/`Object*` parts!
/// NEVER converts ODT to DOCX!
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OdtParagraphEdit {
    pub paragraph_index: usize,
    pub new_text: String,
}

pub fn save_odt_edits_transactional(
    src_path: &Path,
    dst_path: &Path,
    edits: &[OdtParagraphEdit],
    expected_stamp: Option<&SourceFileStamp>,
) -> Result<usize, OdfError> {
    let current_stamp = SourceFileStamp::capture(src_path)?;
    if let Some(exp) = expected_stamp {
        if current_stamp != *exp {
            return Err(OdfError::Package(format!(
                "{} changed externally before ODT save",
                src_path.display()
            )));
        }
    }
    let pkg = PackageReader::open(src_path).map_err(|e| OdfError::Package(e.to_string()))?;
    let raw_content = pkg
        .read_part_bytes("content.xml")
        .map_err(|e| OdfError::Package(e.to_string()))?;
    let mut xml = String::from_utf8_lossy(&raw_content).into_owned();

    let mut applied = 0usize;
    for edit in edits {
        if let Some((start, end)) = find_nth_odf_text_p(&xml, edit.paragraph_index) {
            let open_end = xml[start..end]
                .find('>')
                .map(|o| start + o + 1)
                .ok_or_else(|| OdfError::Xml("malformed <text:p>".to_string()))?;
            let close_start = end - "</text:p>".len();
            let esc = gear_ooxml::escape_xml_text(&edit.new_text);
            xml.replace_range(open_end..close_start, &esc);
            applied += 1;
        } else {
            return Err(OdfError::InvalidFormat(format!(
                "ODT paragraph {} out of range",
                edit.paragraph_index
            )));
        }
    }

    let patched_bytes = xml.into_bytes();
    gear_ooxml::validate_xml_well_formed(&*patched_bytes, pkg.limits())
        .map_err(|e| OdfError::Xml(format!("patched ODT content.xml invalid: {e}")))?;

    let staging = dst_path.with_extension(format!("staging.gearodt.{}", std::process::id()));
    use std::io::Write as _;
    if let Err(e) = gear_ooxml::StreamingPackageWriter::write_from_package(
        &pkg,
        &staging,
        |name| name == "content.xml",
        |_name, _r, out| {
            out.write_all(&patched_bytes)?;
            Ok(())
        },
    ) {
        let _ = std::fs::remove_file(&staging);
        return Err(OdfError::Package(e.to_string()));
    }

    if let Err(e) = OdtDocument::open(&staging) {
        let _ = std::fs::remove_file(&staging);
        return Err(OdfError::Package(format!("staged ODT failed re-parse: {e}")));
    }
    if let Err(e) = gear_core::atomic_write::replace_file(&staging, dst_path) {
        let _ = std::fs::remove_file(&staging);
        return Err(OdfError::Io(e));
    }
    Ok(applied)
}

fn find_nth_odf_text_p(xml: &str, target_index: usize) -> Option<(usize, usize)> {
    let mut pos = 0usize;
    let mut count = 0usize;
    while let Some(rel) = xml[pos..].find("<text:p") {
        let start = pos + rel;
        let after = start + "<text:p".len();
        if !matches!(xml.as_bytes().get(after), Some(b'>' | b' ')) {
            pos = after;
            continue;
        }
        let close_rel = xml[after..].find("</text:p>")?;
        let end = after + close_rel + "</text:p>".len();
        if count == target_index {
            return Some((start, end));
        }
        count += 1;
        pos = end;
    }
    None
}
