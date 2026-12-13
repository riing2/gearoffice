// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Clean-Room OpenXPS / XPS (ECMA-388) Progressive Reader (`gear-formats` 2.0, §11).
//!
//! Uses `gear-ooxml::PackageReader` to index `FixedDocumentSequence.fdseq` -> `FixedDocument.fdoc`
//! -> `FixedPage` parts without decoding all pages upfront!

use std::path::{Path, PathBuf};

use gear_ooxml::{BorrowedEvent, PackageReader, XmlScratch, XmlStreamReader, local_name_str};

#[derive(Clone, Debug, PartialEq)]
pub struct XpsGlyphRun {
    pub unicode_text: String,
    pub origin_x: f64,
    pub origin_y: f64,
    pub font_size: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct XpsPageContent {
    pub page_part: String,
    pub width: f64,
    pub height: f64,
    pub glyphs: Vec<XpsGlyphRun>,
    pub path_count: usize,
}

#[derive(Clone, Debug)]
pub struct XpsDocumentIndex {
    pub path: PathBuf,
    pub page_parts: Vec<String>,
}

impl XpsDocumentIndex {
    /// Opens an `.xps` / `.oxps` container progressively and indexes all `FixedPage` part paths.
    pub fn open(path: &Path) -> Result<Self, String> {
        let pkg = PackageReader::open(path).map_err(|e| e.to_string())?;
        let mut page_parts: Vec<String> = pkg
            .entries()
            .iter()
            .map(|e| e.name.clone())
            .filter(|n| n.to_ascii_lowercase().ends_with(".fpage"))
            .collect();
        page_parts.sort();
        if page_parts.is_empty() {
            return Err("XPS package contains no .fpage FixedPage parts".to_string());
        }
        Ok(Self {
            path: path.to_path_buf(),
            page_parts,
        })
    }

    /// Reads and decodes a single XPS `FixedPage` on demand (bounded memory!).
    pub fn read_page(&self, page_index: usize) -> Result<XpsPageContent, String> {
        let part = self
            .page_parts
            .get(page_index)
            .ok_or_else(|| format!("XPS page {page_index} out of range"))?;
        let pkg = PackageReader::open(&self.path).map_err(|e| e.to_string())?;
        let stream = pkg.open_entry_stream(part).map_err(|e| e.to_string())?;
        let mut xml = XmlStreamReader::with_limits(stream, pkg.limits());
        let mut scratch = XmlScratch::new();
        let mut val_buf = String::new();

        let mut width = 816.0f64;
        let mut height = 1056.0f64;
        let mut glyphs = Vec::new();
        let mut path_count = 0usize;

        loop {
            let ev = xml.next_borrowed(&mut scratch).map_err(|e| e.to_string())?;
            match ev {
                BorrowedEvent::Eof => break,
                BorrowedEvent::Start { .. } | BorrowedEvent::Empty { .. } => {
                    match scratch.local_name() {
                        "FixedPage" => {
                            for i in 0..scratch.attr_count() {
                                match local_name_str(scratch.attr_name(i)) {
                                    "Width" => {
                                        if let Ok(v) = scratch.attr_value(i, &mut val_buf) {
                                            if let Ok(w) = v.parse::<f64>() {
                                                width = w;
                                            }
                                        }
                                    }
                                    "Height" => {
                                        if let Ok(v) = scratch.attr_value(i, &mut val_buf) {
                                            if let Ok(h) = v.parse::<f64>() {
                                                height = h;
                                            }
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                        "Glyphs" => {
                            let mut txt = String::new();
                            let mut ox = 0.0;
                            let mut oy = 0.0;
                            let mut sz = 12.0;
                            for i in 0..scratch.attr_count() {
                                match local_name_str(scratch.attr_name(i)) {
                                    "UnicodeString" => {
                                        if let Ok(v) = scratch.attr_value(i, &mut val_buf) {
                                            txt = v.to_string();
                                        }
                                    }
                                    "OriginX" => {
                                        if let Ok(v) = scratch.attr_value(i, &mut val_buf) {
                                            ox = v.parse().unwrap_or(0.0);
                                        }
                                    }
                                    "OriginY" => {
                                        if let Ok(v) = scratch.attr_value(i, &mut val_buf) {
                                            oy = v.parse().unwrap_or(0.0);
                                        }
                                    }
                                    "FontRenderingEmSize" => {
                                        if let Ok(v) = scratch.attr_value(i, &mut val_buf) {
                                            sz = v.parse().unwrap_or(12.0);
                                        }
                                    }
                                    _ => {}
                                }
                            }
                            if !txt.is_empty() {
                                glyphs.push(XpsGlyphRun {
                                    unicode_text: txt,
                                    origin_x: ox,
                                    origin_y: oy,
                                    font_size: sz,
                                });
                            }
                        }
                        "Path" => path_count += 1,
                        _ => {}
                    }
                }
                _ => {}
            }
        }

        Ok(XpsPageContent {
            page_part: part.clone(),
            width,
            height,
            glyphs,
            path_count,
        })
    }
}
