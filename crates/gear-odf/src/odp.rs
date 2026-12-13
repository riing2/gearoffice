// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearODF 2.0 — Independent OpenDocument Presentation (ODP/OTP) Reader (§3).
//!
//! Preserves OpenDocument native identity and format — NEVER forces ODP -> PPTX conversion!

use std::path::{Path, PathBuf};

use gear_ooxml::{BorrowedEvent, PackageReader, XmlScratch, XmlStreamReader, local_name_str};

use crate::error::OdfError;
use crate::odt::parse_odf_metadata;
use crate::package::{MIMETYPE_ODP, MIMETYPE_OTP, ManifestEntry, OdfMetadata, OdfPackage};
use crate::writer::SourceFileStamp;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OdpFrame {
    pub name: Option<String>,
    pub x: Option<String>,
    pub y: Option<String>,
    pub width: Option<String>,
    pub height: Option<String>,
    pub paragraphs: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OdpSlide {
    pub index: usize,
    pub name: Option<String>,
    pub master_page_name: Option<String>,
    pub frames: Vec<OdpFrame>,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct OdpDocument {
    pub path: PathBuf,
    pub is_template: bool,
    pub metadata: OdfMetadata,
    pub slides: Vec<OdpSlide>,
    pub embedded_objects: Vec<String>,
    pub manifest: Vec<ManifestEntry>,
    pub has_encryption: bool,
    pub source_stamp: SourceFileStamp,
}

impl OdpDocument {
    pub fn open(path: &Path) -> Result<Self, OdfError> {
        let source_stamp = SourceFileStamp::capture(path)?;
        let pkg = OdfPackage::open_any(path)?;
        if pkg.has_encryption {
            return Err(OdfError::Encrypted("ODP package is encrypted".to_string()));
        }
        let is_template = pkg.mimetype.as_deref() == Some(MIMETYPE_OTP)
            || path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("otp"));
        if let Some(ref mt) = pkg.mimetype {
            if !mt.is_empty() && mt != MIMETYPE_ODP && mt != MIMETYPE_OTP {
                return Err(OdfError::InvalidFormat(format!(
                    "expected ODP/OTP mimetype, found '{mt}'"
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
        let slides = parse_odp_content_xml(&reader)?;

        Ok(Self {
            path: path.to_path_buf(),
            is_template,
            metadata,
            slides,
            embedded_objects,
            manifest: pkg.manifest,
            has_encryption: pkg.has_encryption,
            source_stamp,
        })
    }
}

fn parse_odp_content_xml(reader: &PackageReader) -> Result<Vec<OdpSlide>, OdfError> {
    let stream = reader
        .open_entry_stream("content.xml")
        .map_err(|e| OdfError::Package(e.to_string()))?;
    let mut xml = XmlStreamReader::with_limits(stream, reader.limits());
    let mut scratch = XmlScratch::new();
    let mut val_buf = String::new();

    let mut slides = Vec::new();
    let mut cur_slide: Option<OdpSlide> = None;
    let mut cur_frame: Option<OdpFrame> = None;
    let mut in_notes = false;
    let mut in_p = false;
    let mut cur_p = String::new();

    loop {
        let ev = xml
            .next_borrowed(&mut scratch)
            .map_err(|e| OdfError::Xml(e.to_string()))?;
        match ev {
            BorrowedEvent::Eof => break,
            BorrowedEvent::Start { .. } => match scratch.local_name() {
                "page" => {
                    let mut name = None;
                    let mut master = None;
                    for i in 0..scratch.attr_count() {
                        match local_name_str(scratch.attr_name(i)) {
                            "name" => {
                                if let Ok(v) = scratch.attr_value(i, &mut val_buf) {
                                    name = Some(v.to_string());
                                }
                            }
                            "master-page-name" => {
                                if let Ok(v) = scratch.attr_value(i, &mut val_buf) {
                                    master = Some(v.to_string());
                                }
                            }
                            _ => {}
                        }
                    }
                    cur_slide = Some(OdpSlide {
                        index: slides.len(),
                        name,
                        master_page_name: master,
                        frames: Vec::new(),
                        notes: Vec::new(),
                    });
                }
                "notes" if cur_slide.is_some() => in_notes = true,
                "frame" if cur_slide.is_some() && !in_notes => {
                    let mut f = OdpFrame {
                        name: None,
                        x: None,
                        y: None,
                        width: None,
                        height: None,
                        paragraphs: Vec::new(),
                    };
                    for i in 0..scratch.attr_count() {
                        match local_name_str(scratch.attr_name(i)) {
                            "name" => {
                                f.name = scratch
                                    .attr_value(i, &mut val_buf)
                                    .ok()
                                    .map(str::to_string);
                            }
                            "x" => {
                                f.x = scratch
                                    .attr_value(i, &mut val_buf)
                                    .ok()
                                    .map(str::to_string);
                            }
                            "y" => {
                                f.y = scratch
                                    .attr_value(i, &mut val_buf)
                                    .ok()
                                    .map(str::to_string);
                            }
                            "width" => {
                                f.width = scratch
                                    .attr_value(i, &mut val_buf)
                                    .ok()
                                    .map(str::to_string);
                            }
                            "height" => {
                                f.height = scratch
                                    .attr_value(i, &mut val_buf)
                                    .ok()
                                    .map(str::to_string);
                            }
                            _ => {}
                        }
                    }
                    cur_frame = Some(f);
                }
                "p" if cur_slide.is_some() => {
                    in_p = true;
                    cur_p.clear();
                }
                _ => {}
            },
            BorrowedEvent::Text => {
                if in_p {
                    cur_p.push_str(scratch.text_raw());
                }
            }
            BorrowedEvent::End { .. } => match scratch.local_name() {
                "p" if in_p => {
                    let text = std::mem::take(&mut cur_p);
                    if in_notes {
                        if let Some(s) = cur_slide.as_mut() {
                            s.notes.push(text);
                        }
                    } else if let Some(f) = cur_frame.as_mut() {
                        f.paragraphs.push(text);
                    }
                    in_p = false;
                }
                "frame" => {
                    if let (Some(s), Some(f)) = (cur_slide.as_mut(), cur_frame.take()) {
                        s.frames.push(f);
                    }
                }
                "notes" => in_notes = false,
                "page" => {
                    if let Some(s) = cur_slide.take() {
                        slides.push(s);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    Ok(slides)
}


/// Native transactional ODP/OTP slide text edit & save (`GearODF` 2.1, §2, §3).
/// Patches `content.xml` in place while preserving `mimetype`, `META-INF/manifest.xml`,
/// `styles.xml`, `meta.xml`, master pages, animations, and embedded media.
/// NEVER converts ODP to PPTX!
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OdpSlideTextEdit {
    pub slide_index: usize,
    pub paragraph_index_in_slide: usize,
    pub new_text: String,
}

pub fn save_odp_edits_transactional(
    src_path: &Path,
    dst_path: &Path,
    edits: &[OdpSlideTextEdit],
    expected_stamp: Option<&SourceFileStamp>,
) -> Result<usize, OdfError> {
    let current_stamp = SourceFileStamp::capture(src_path)?;
    if let Some(exp) = expected_stamp {
        if current_stamp != *exp {
            return Err(OdfError::Package(format!(
                "{} changed externally before ODP save",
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
        let Some((page_s, page_e)) = find_nth_tag_span(&xml, "<draw:page", "</draw:page>", edit.slide_index) else {
            return Err(OdfError::InvalidFormat(format!(
                "ODP slide {} out of range",
                edit.slide_index
            )));
        };
        let page_slice = &xml[page_s..page_e];
        let Some((p_rel_s, p_rel_e)) = find_nth_tag_span(page_slice, "<text:p", "</text:p>", edit.paragraph_index_in_slide) else {
            return Err(OdfError::InvalidFormat(format!(
                "ODP slide {} paragraph {} out of range",
                edit.slide_index, edit.paragraph_index_in_slide
            )));
        };
        let abs_s = page_s + p_rel_s;
        let abs_e = page_s + p_rel_e;
        let open_end = xml[abs_s..abs_e]
            .find('>')
            .map(|o| abs_s + o + 1)
            .ok_or_else(|| OdfError::Xml("malformed <text:p> in ODP".to_string()))?;
        let close_start = abs_e - "</text:p>".len();
        let esc = gear_ooxml::escape_xml_text(&edit.new_text);
        xml.replace_range(open_end..close_start, &esc);
        applied += 1;
    }

    let patched_bytes = xml.into_bytes();
    gear_ooxml::validate_xml_well_formed(&*patched_bytes, pkg.limits())
        .map_err(|e| OdfError::Xml(format!("patched ODP content.xml invalid: {e}")))?;

    let staging = dst_path.with_extension(format!("staging.gearodp.{}", std::process::id()));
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

    if let Err(e) = OdpDocument::open(&staging) {
        let _ = std::fs::remove_file(&staging);
        return Err(OdfError::Package(format!("staged ODP failed re-parse: {e}")));
    }
    if let Err(e) = gear_core::atomic_write::replace_file(&staging, dst_path) {
        let _ = std::fs::remove_file(&staging);
        return Err(OdfError::Io(e));
    }
    Ok(applied)
}

fn find_nth_tag_span(xml: &str, open_prefix: &str, close_tag: &str, idx: usize) -> Option<(usize, usize)> {
    let mut pos = 0usize;
    let mut count = 0usize;
    while let Some(rel) = xml[pos..].find(open_prefix) {
        let start = pos + rel;
        let after = start + open_prefix.len();
        if !matches!(xml.as_bytes().get(after), Some(b'>' | b' ')) {
            pos = after;
            continue;
        }
        let close_rel = xml[after..].find(close_tag)?;
        let end = after + close_rel + close_tag.len();
        if count == idx {
            return Some((start, end));
        }
        count += 1;
        pos = end;
    }
    None
}
