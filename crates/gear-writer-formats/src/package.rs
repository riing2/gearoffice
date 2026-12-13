// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! OPC Package Indexing for WordprocessingML (DOCX/DOCM/DOTX/DOTM).
//!
//! Resolves ALL parts strictly through OPC relationships (`_rels/.rels` and main part `.rels`)
//! and `[Content_Types].xml` — NEVER hardcoding `word/document.xml`!

use gear_ooxml::{
    ContentTypes, PackageReader, SourceIdentity, read_relationships, resolve_main_document_part,
};

use crate::error::WriterFormatError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WordFormatKind {
    Docx,
    Docm,
    Dotx,
    Dotm,
}

impl WordFormatKind {
    pub fn is_macro_enabled(self) -> bool {
        matches!(self, Self::Docm | Self::Dotm)
    }

    pub fn is_template(self) -> bool {
        matches!(self, Self::Dotx | Self::Dotm)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WordConformance {
    Transitional,
    Strict,
}

#[derive(Clone, Debug)]
pub struct WordPackageIndex {
    pub main_part: String,
    pub format_kind: WordFormatKind,
    pub conformance: WordConformance,
    pub source_identity: SourceIdentity,
    pub styles_part: Option<String>,
    pub numbering_part: Option<String>,
    pub settings_part: Option<String>,
    pub theme_part: Option<String>,
    pub footnotes_part: Option<String>,
    pub endnotes_part: Option<String>,
    pub comments_part: Option<String>,
    /// `(rel_id, resolved_part_path)` for all header parts.
    pub headers: Vec<(String, String)>,
    /// `(rel_id, resolved_part_path)` for all footer parts.
    pub footers: Vec<(String, String)>,
    /// Media parts referenced by relationships or present under `word/media/`.
    pub media_parts: Vec<String>,
    pub vba_part: Option<String>,
    pub has_digital_signatures: bool,
    pub total_entries: usize,
}

impl WordPackageIndex {
    /// Inspects an opened `PackageReader` via OPC relationships and `[Content_Types].xml`.
    pub fn inspect(pkg: &PackageReader) -> Result<Self, WriterFormatError> {
        let main_part = resolve_main_document_part(pkg)?.ok_or_else(|| {
            WriterFormatError::InvalidDocument(
                "missing officeDocument relationship in _rels/.rels".to_string(),
            )
        })?;
        if !pkg.contains(&main_part) {
            return Err(WriterFormatError::InvalidDocument(format!(
                "resolved main document part '{main_part}' not found in package"
            )));
        }

        let content_types = ContentTypes::parse(pkg)?;
        let main_ct = content_types.content_type_for(&main_part).unwrap_or("");
        let format_kind = classify_word_format(main_ct, pkg);
        let conformance = detect_conformance(pkg);

        let mut styles_part = None;
        let mut numbering_part = None;
        let mut settings_part = None;
        let mut theme_part = None;
        let mut footnotes_part = None;
        let mut endnotes_part = None;
        let mut comments_part = None;
        let mut headers = Vec::new();
        let mut footers = Vec::new();
        let mut media_parts = Vec::new();
        let mut vba_part = None;

        if let Ok(rels) = read_relationships(pkg, &main_part) {
            for r in rels {
                if r.target_mode.as_deref() == Some("External") {
                    continue;
                }
                let Some(target) = r.resolve_target(&main_part) else {
                    continue;
                };
                if r.rel_type.ends_with("/styles") {
                    styles_part = Some(target);
                } else if r.rel_type.ends_with("/numbering") {
                    numbering_part = Some(target);
                } else if r.rel_type.ends_with("/settings") {
                    settings_part = Some(target);
                } else if r.rel_type.ends_with("/theme") {
                    theme_part = Some(target);
                } else if r.rel_type.ends_with("/footnotes") {
                    footnotes_part = Some(target);
                } else if r.rel_type.ends_with("/endnotes") {
                    endnotes_part = Some(target);
                } else if r.rel_type.ends_with("/comments") {
                    comments_part = Some(target);
                } else if r.rel_type.ends_with("/header") {
                    headers.push((r.id, target));
                } else if r.rel_type.ends_with("/footer") {
                    footers.push((r.id, target));
                } else if r.rel_type.ends_with("/image") || r.rel_type.ends_with("/media") {
                    if !media_parts.contains(&target) {
                        media_parts.push(target);
                    }
                } else if r.rel_type.ends_with("/vbaProject") {
                    vba_part = Some(target);
                }
            }
        }

        // Also detect VBA or digital signatures present anywhere in the OPC package.
        let mut has_digital_signatures = false;
        for entry in pkg.entries() {
            if vba_part.is_none() && entry.name.ends_with("vbaProject.bin") {
                vba_part = Some(entry.name.clone());
            }
            if entry.name.starts_with("_xmlsignatures/") {
                has_digital_signatures = true;
            }
        }

        Ok(Self {
            main_part,
            format_kind,
            conformance,
            source_identity: pkg.identity(),
            styles_part,
            numbering_part,
            settings_part,
            theme_part,
            footnotes_part,
            endnotes_part,
            comments_part,
            headers,
            footers,
            media_parts,
            vba_part,
            has_digital_signatures,
            total_entries: pkg.entry_count(),
        })
    }
}

fn classify_word_format(main_ct: &str, pkg: &PackageReader) -> WordFormatKind {
    if main_ct.contains("document.macroEnabled") {
        WordFormatKind::Docm
    } else if main_ct.contains("template.macroEnabled") {
        WordFormatKind::Dotm
    } else if main_ct.contains("wordprocessingml.template") {
        WordFormatKind::Dotx
    } else if pkg.entries().iter().any(|e| e.name.ends_with("vbaProject.bin")) {
        WordFormatKind::Docm
    } else {
        WordFormatKind::Docx
    }
}

fn detect_conformance(pkg: &PackageReader) -> WordConformance {
    if let Ok(rels) = read_relationships(pkg, "") {
        for r in rels {
            if r.rel_type.starts_with("http://purl.oclc.org/ooxml/") {
                return WordConformance::Strict;
            }
        }
    }
    WordConformance::Transitional
}
