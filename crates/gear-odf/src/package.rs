// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! OASIS OpenDocument Format (ISO/IEC 26300) Package Reader & Validation.
//!
//! Unlike OPC/OOXML (`[Content_Types].xml` + `_rels/.rels`), ODF packages use:
//! - Optional uncompressed first ZIP entry `mimetype`
//! - `META-INF/manifest.xml` (`manifest:file-entry`, `manifest:encryption-data`)
//! - `content.xml`, `styles.xml`, `meta.xml`, `settings.xml`

use std::path::{Path, PathBuf};

use gear_ooxml::{BorrowedEvent, PackageReader, XmlScratch, XmlStreamReader, local_name_str};

use crate::error::OdfError;

pub const MIMETYPE_ODS: &str = "application/vnd.oasis.opendocument.spreadsheet";
pub const MIMETYPE_OTS: &str = "application/vnd.oasis.opendocument.spreadsheet-template";
pub const MIMETYPE_ODT: &str = "application/vnd.oasis.opendocument.text";
pub const MIMETYPE_OTT: &str = "application/vnd.oasis.opendocument.text-template";
pub const MIMETYPE_ODP: &str = "application/vnd.oasis.opendocument.presentation";
pub const MIMETYPE_OTP: &str = "application/vnd.oasis.opendocument.presentation-template";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OdfDocumentKind {
    Spreadsheet { is_template: bool },
    Text { is_template: bool },
    Presentation { is_template: bool },
}

impl OdfDocumentKind {
    pub fn from_mimetype(mt: &str) -> Option<Self> {
        match mt.trim() {
            MIMETYPE_ODS => Some(Self::Spreadsheet { is_template: false }),
            MIMETYPE_OTS => Some(Self::Spreadsheet { is_template: true }),
            MIMETYPE_ODT => Some(Self::Text { is_template: false }),
            MIMETYPE_OTT => Some(Self::Text { is_template: true }),
            MIMETYPE_ODP => Some(Self::Presentation { is_template: false }),
            MIMETYPE_OTP => Some(Self::Presentation { is_template: true }),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OdfMetadata {
    pub title: Option<String>,
    pub creator: Option<String>,
    pub subject: Option<String>,
    pub generator: Option<String>,
    pub date: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ManifestEntry {
    pub full_path: String,
    pub media_type: String,
    pub encrypted: bool,
}

pub struct OdfPackage {
    path: PathBuf,
    reader: PackageReader,
    pub mimetype: Option<String>,
    pub manifest: Vec<ManifestEntry>,
    pub has_encryption: bool,
}

impl OdfPackage {
    pub fn open(path: &Path) -> Result<Self, OdfError> {
        let pkg = Self::open_any(path)?;
        if let Some(ref mt) = pkg.mimetype {
            if !mt.is_empty() && mt != MIMETYPE_ODS && mt != MIMETYPE_OTS {
                return Err(OdfError::InvalidFormat(format!(
                    "Unsupported ODF mimetype '{mt}' (expected ODS/OTS spreadsheet)"
                )));
            }
        }
        Ok(pkg)
    }

    /// Opens any supported OpenDocument package (ODS/OTS, ODT/OTT, ODP/OTP) with manifest &
    /// encryption inspection (GearODF 2.0, §3).
    pub fn open_any(path: &Path) -> Result<Self, OdfError> {
        let reader = PackageReader::open(path).map_err(|e| OdfError::Package(e.to_string()))?;

        let mimetype = if reader.entry("mimetype").is_some() {
            let bytes = reader
                .read_part_bytes("mimetype")
                .map_err(|e| OdfError::Package(e.to_string()))?;
            Some(String::from_utf8_lossy(&bytes).trim().to_string())
        } else {
            None
        };

        if let Some(ref mt) = mimetype {
            if !mt.is_empty() && OdfDocumentKind::from_mimetype(mt).is_none() {
                return Err(OdfError::InvalidFormat(format!(
                    "Unsupported ODF mimetype '{mt}'"
                )));
            }
        }

        let mut manifest = Vec::new();
        let mut has_encryption = false;
        if reader.entry("META-INF/manifest.xml").is_some() {
            let stream = reader
                .open_entry_stream("META-INF/manifest.xml")
                .map_err(|e| OdfError::Package(e.to_string()))?;
            let mut xml = XmlStreamReader::with_limits(stream, reader.limits());
            let mut scratch = XmlScratch::new();
            let mut val_buf = String::new();
            let mut cur_entry: Option<ManifestEntry> = None;

            loop {
                let ev = xml
                    .next_borrowed(&mut scratch)
                    .map_err(|e| OdfError::Xml(e.to_string()))?;
                match ev {
                    BorrowedEvent::Eof => break,
                    BorrowedEvent::Start { .. } | BorrowedEvent::Empty { .. } => {
                        let is_empty = matches!(ev, BorrowedEvent::Empty { .. });
                        match scratch.local_name() {
                            "file-entry" => {
                                let mut full_path = String::new();
                                let mut media_type = String::new();
                                for i in 0..scratch.attr_count() {
                                    match local_name_str(scratch.attr_name(i)) {
                                        "full-path" => {
                                            full_path = scratch
                                                .attr_value(i, &mut val_buf)
                                                .map_err(|e| OdfError::Xml(e.to_string()))?
                                                .to_string();
                                        }
                                        "media-type" => {
                                            media_type = scratch
                                                .attr_value(i, &mut val_buf)
                                                .map_err(|e| OdfError::Xml(e.to_string()))?
                                                .to_string();
                                        }
                                        _ => {}
                                    }
                                }
                                let entry = ManifestEntry {
                                    full_path,
                                    media_type,
                                    encrypted: false,
                                };
                                if is_empty {
                                    manifest.push(entry);
                                } else {
                                    cur_entry = Some(entry);
                                }
                            }
                            "encryption-data" => {
                                has_encryption = true;
                                if let Some(ref mut e) = cur_entry {
                                    e.encrypted = true;
                                }
                            }
                            _ => {}
                        }
                    }
                    BorrowedEvent::End { .. } => {
                        if scratch.local_name() == "file-entry" {
                            if let Some(e) = cur_entry.take() {
                                manifest.push(e);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        if has_encryption {
            return Err(OdfError::Encrypted(
                "Password-protected/encrypted ODS packages require legacy decryption".to_string(),
            ));
        }

        if reader.entry("content.xml").is_none() {
            return Err(OdfError::InvalidFormat(
                "Missing required 'content.xml' in ODF package".to_string(),
            ));
        }

        Ok(Self {
            path: path.to_path_buf(),
            reader,
            mimetype,
            manifest,
            has_encryption,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn reader(&self) -> &PackageReader {
        &self.reader
    }

    pub fn content_xml_uncompressed_size(&self) -> u64 {
        self.reader
            .entry("content.xml")
            .map(|e| e.uncompressed_size)
            .unwrap_or(0)
    }
}
