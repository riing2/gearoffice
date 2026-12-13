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
            return Err(OdfError::Encrypted);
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
                    if let Ok(t) = scratch.text_str() {
                        cur_p.push_str(t);
                    }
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
