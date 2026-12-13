// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Open Packaging Conventions (ECMA-376 Part 2): `[Content_Types].xml`, `.rels`,
//! Transitional & Strict OOXML URI resolution, and Office document kind detection.

use std::collections::HashMap;

use crate::error::PackageError;
use crate::xml::{XmlEvent, XmlStreamReader, local_name_str};
use crate::zip::PackageReader;

pub const REL_OFFICE_DOC_TRANSITIONAL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
pub const REL_OFFICE_DOC_STRICT: &str =
    "http://purl.oclc.org/ooxml/officeDocument/relationships/officeDocument";

/// High-level OOXML document kind resolved from OPC relationships + content types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfficeDocumentKind {
    Docx,
    Docm,
    Xlsx,
    Xlsm,
    Pptx,
    Pptm,
    Unknown,
}

/// Parsed `[Content_Types].xml` mapping extensions (`Default`) and part URIs (`Override`).
#[derive(Clone, Debug, Default)]
pub struct ContentTypes {
    pub defaults: HashMap<String, String>,
    pub overrides: HashMap<String, String>,
}

impl ContentTypes {
    pub fn parse(pkg: &PackageReader) -> Result<Self, PackageError> {
        let stream = pkg.open_entry_stream("[Content_Types].xml")?;
        let mut xml = XmlStreamReader::with_limits(stream, pkg.limits());
        let mut ct = Self::default();
        loop {
            match xml.next_event()? {
                XmlEvent::Eof => break,
                XmlEvent::Start { qname, attrs, .. } | XmlEvent::Empty { qname, attrs, .. } => {
                    match local_name_str(&qname) {
                        "Default" => {
                            let ext = attrs.iter().find(|a| a.name == "Extension").map(|a| a.value.to_ascii_lowercase());
                            let ty = attrs.iter().find(|a| a.name == "ContentType").map(|a| a.value.clone());
                            if let (Some(e), Some(t)) = (ext, ty) {
                                ct.defaults.insert(e, t);
                            }
                        }
                        "Override" => {
                            let part = attrs.iter().find(|a| a.name == "PartName").map(|a| a.value.trim_start_matches('/').to_string());
                            let ty = attrs.iter().find(|a| a.name == "ContentType").map(|a| a.value.clone());
                            if let (Some(p), Some(t)) = (part, ty) {
                                ct.overrides.insert(p, t);
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        Ok(ct)
    }

    pub fn content_type_for(&self, part_name: &str) -> Option<&str> {
        let normalized = part_name.trim_start_matches('/');
        if let Some(ov) = self.overrides.get(normalized) {
            return Some(ov.as_str());
        }
        let ext = normalized.rsplit('.').next()?.to_ascii_lowercase();
        self.defaults.get(&ext).map(|s| s.as_str())
    }
}

/// One OPC relationship record from `_rels/.rels` or `<dir>/_rels/<file>.rels`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relationship {
    pub id: String,
    pub rel_type: String,
    pub target: String,
    pub external: bool,
}

impl Relationship {
    /// Resolves an internal relationship target relative to `source_part` ("" for root).
    pub fn resolve_target(&self, source_part: &str) -> Option<String> {
        if self.external {
            return None;
        }
        let base_dir = source_part.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
        Some(resolve_opc_target(base_dir, &self.target))
    }
}

pub fn resolve_opc_target(base_dir: &str, target: &str) -> String {
    if let Some(stripped) = target.strip_prefix('/') {
        return stripped.to_string();
    }
    let mut parts: Vec<&str> = base_dir.split('/').filter(|s| !s.is_empty()).collect();
    for seg in target.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

/// Computes the OPC relationships part URI for `source_part` ("" -> `"_rels/.rels"`).
pub fn rels_part_for(source_part: &str) -> String {
    if source_part.is_empty() {
        return "_rels/.rels".to_string();
    }
    match source_part.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{source_part}.rels"),
    }
}

/// Reads and parses all relationships for `source_part` ("" for package root).
pub fn read_relationships(
    pkg: &PackageReader,
    source_part: &str,
) -> Result<Vec<Relationship>, PackageError> {
    let rels_part = rels_part_for(source_part);
    if !pkg.contains(&rels_part) {
        return Ok(Vec::new());
    }
    let stream = pkg.open_entry_stream(&rels_part)?;
    let mut xml = XmlStreamReader::with_limits(stream, pkg.limits());
    let mut out = Vec::new();
    loop {
        match xml.next_event()? {
            XmlEvent::Eof => break,
            XmlEvent::Start { qname, attrs, .. } | XmlEvent::Empty { qname, attrs, .. }
                if local_name_str(&qname) == "Relationship" =>
            {
                let id = attrs.iter().find(|a| a.name == "Id").map(|a| a.value.clone()).unwrap_or_default();
                let rel_type = attrs.iter().find(|a| a.name == "Type").map(|a| a.value.clone()).unwrap_or_default();
                let target = attrs.iter().find(|a| a.name == "Target").map(|a| a.value.clone()).unwrap_or_default();
                let external = attrs
                    .iter()
                    .find(|a| a.name == "TargetMode")
                    .is_some_and(|a| a.value.eq_ignore_ascii_case("External"));
                out.push(Relationship {
                    id,
                    rel_type,
                    target,
                    external,
                });
            }
            _ => {}
        }
    }
    Ok(out)
}

/// Finds the main Office document part (`word/document.xml`, `xl/workbook.xml`, `ppt/presentation.xml`)
/// strictly via `_rels/.rels` (supports both Transitional and Strict OOXML).
pub fn resolve_main_document_part(pkg: &PackageReader) -> Result<Option<String>, PackageError> {
    let rels = read_relationships(pkg, "")?;
    for r in &rels {
        if r.rel_type == REL_OFFICE_DOC_TRANSITIONAL || r.rel_type == REL_OFFICE_DOC_STRICT {
            if let Some(target) = r.resolve_target("") {
                return Ok(Some(target));
            }
        }
    }
    Ok(None)
}

/// Detects [`OfficeDocumentKind`] (DOCX/DOCM/XLSX/XLSM/PPTX/PPTM) from OPC relationships & macro presence.
pub fn detect_office_kind(pkg: &PackageReader) -> Result<OfficeDocumentKind, PackageError> {
    let has_vba = pkg
        .entries()
        .iter()
        .any(|e| e.name.to_ascii_lowercase().ends_with("vbaproject.bin"));
    let main = resolve_main_document_part(pkg)?;
    let kind = match main.as_deref() {
        Some(p) if p.ends_with("workbook.xml") || p.starts_with("xl/") => {
            if has_vba {
                OfficeDocumentKind::Xlsm
            } else {
                OfficeDocumentKind::Xlsx
            }
        }
        Some(p) if p.ends_with("document.xml") || p.starts_with("word/") => {
            if has_vba {
                OfficeDocumentKind::Docm
            } else {
                OfficeDocumentKind::Docx
            }
        }
        Some(p) if p.ends_with("presentation.xml") || p.starts_with("ppt/") => {
            if has_vba {
                OfficeDocumentKind::Pptm
            } else {
                OfficeDocumentKind::Pptx
            }
        }
        _ => OfficeDocumentKind::Unknown,
    };
    Ok(kind)
}
