// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! OPC Package Indexing for PresentationML (`PPTX`/`PPTM`/`PPSX`/`PPSM`/`POTX`/`POTM`, §3, §7).
//!
//! Resolves ALL parts via real OPC relationships and `<p:sldIdLst>` — NEVER hardcoding
//! `ppt/presentation.xml` or `ppt/slides/slide1.xml`, and NEVER decoding media on open!

use std::collections::HashMap;

use gear_ooxml::{
    BorrowedEvent, ContentTypes, PackageReader, SourceIdentity, XmlScratch, XmlStreamReader,
    local_name_str, read_relationships, resolve_main_document_part,
};

use crate::error::PresentationFormatError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentationFormatKind {
    Pptx,
    Pptm,
    Ppsx,
    Ppsm,
    Potx,
    Potm,
}

impl PresentationFormatKind {
    pub fn is_macro_enabled(self) -> bool {
        matches!(self, Self::Pptm | Self::Ppsm | Self::Potm)
    }

    pub fn is_slideshow(self) -> bool {
        matches!(self, Self::Ppsx | Self::Ppsm)
    }

    pub fn is_template(self) -> bool {
        matches!(self, Self::Potx | Self::Potm)
    }
}

#[derive(Clone, Debug)]
pub struct SlideOrderEntry {
    pub xml_slide_id: u32,
    pub rel_id: String,
    pub part_path: String,
}

#[derive(Clone, Debug)]
pub struct PresentationPackageIndex {
    pub main_part: String,
    pub format_kind: PresentationFormatKind,
    pub source_identity: SourceIdentity,
    pub slide_entries: Vec<SlideOrderEntry>,
    pub master_parts: Vec<(String, String)>,
    pub theme_parts: Vec<String>,
    pub media_parts: Vec<String>,
    pub vba_part: Option<String>,
    pub has_digital_signatures: bool,
    pub slide_width_emu: i64,
    pub slide_height_emu: i64,
}

impl PresentationPackageIndex {
    pub fn inspect(pkg: &PackageReader) -> Result<Self, PresentationFormatError> {
        let main_part = resolve_main_document_part(pkg)?.ok_or_else(|| {
            PresentationFormatError::InvalidPresentation(
                "missing officeDocument relationship in _rels/.rels".to_string(),
            )
        })?;
        if !pkg.contains(&main_part) {
            return Err(PresentationFormatError::InvalidPresentation(format!(
                "resolved main presentation part '{main_part}' not found"
            )));
        }

        let ct = ContentTypes::parse(pkg)?;
        let main_ct = ct.content_type_for(&main_part).unwrap_or("");
        let format_kind = classify_presentation_format(main_ct, pkg);

        let mut rel_targets: HashMap<String, String> = HashMap::new();
        let mut master_parts = Vec::new();
        let mut theme_parts = Vec::new();
        let mut vba_part = None;

        if let Ok(rels) = read_relationships(pkg, &main_part) {
            for r in rels {
                if r.target_mode.as_deref() == Some("External") {
                    continue;
                }
                if let Some(target) = r.resolve_target(&main_part) {
                    if r.rel_type.ends_with("/slideMaster") {
                        master_parts.push((r.id.clone(), target.clone()));
                    } else if r.rel_type.ends_with("/theme") {
                        theme_parts.push(target.clone());
                    } else if r.rel_type.ends_with("/vbaProject") {
                        vba_part = Some(target.clone());
                    }
                    rel_targets.insert(r.id, target);
                }
            }
        }

        let mut media_parts = Vec::new();
        let mut has_digital_signatures = false;
        for e in pkg.entries() {
            if e.name.starts_with("ppt/media/") {
                media_parts.push(e.name.clone());
            }
            if vba_part.is_none() && e.name.ends_with("vbaProject.bin") {
                vba_part = Some(e.name.clone());
            }
            if e.name.starts_with("_xmlsignatures/") {
                has_digital_signatures = true;
            }
        }

        // Parse `<p:sldIdLst>` & `<p:sldSz>` from `main_part` (O(metadata) streaming read!).
        let (slide_entries, slide_width_emu, slide_height_emu) =
            parse_presentation_xml_header(pkg, &main_part, &rel_targets)?;

        Ok(Self {
            main_part,
            format_kind,
            source_identity: pkg.identity(),
            slide_entries,
            master_parts,
            theme_parts,
            media_parts,
            vba_part,
            has_digital_signatures,
            slide_width_emu,
            slide_height_emu,
        })
    }
}

fn parse_presentation_xml_header(
    pkg: &PackageReader,
    main_part: &str,
    rel_targets: &HashMap<String, String>,
) -> Result<(Vec<SlideOrderEntry>, i64, i64), PresentationFormatError> {
    let stream = pkg.open_entry_stream(main_part)?;
    let mut xml = XmlStreamReader::with_limits(stream, pkg.limits());
    let mut scratch = XmlScratch::new();
    let mut slides = Vec::new();
    // Standard 16:9 widescreen default (`12,192,000 x 6,858,000` EMU) if `<p:sldSz>` omitted.
    let mut width_emu: i64 = 12_192_000;
    let mut height_emu: i64 = 6_858_000;

    loop {
        match xml.next_borrowed(&mut scratch)? {
            BorrowedEvent::Eof => break,
            BorrowedEvent::Start { .. } | BorrowedEvent::Empty { .. } => {
                match scratch.local_name() {
                    "sldSz" => {
                        for i in 0..scratch.attr_count() {
                            match local_name_str(scratch.attr_name(i)) {
                                "cx" => {
                                    if let Ok(v) = scratch.attr_raw_value(i).parse::<i64>() {
                                        width_emu = v;
                                    }
                                }
                                "cy" => {
                                    if let Ok(v) = scratch.attr_raw_value(i).parse::<i64>() {
                                        height_emu = v;
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    "sldId" => {
                        let mut id_num = 0u32;
                        let mut rel_id = String::new();
                        for i in 0..scratch.attr_count() {
                            let an = local_name_str(scratch.attr_name(i));
                            if an == "id" && !scratch.attr_name(i).contains(':') {
                                id_num = scratch.attr_raw_value(i).parse::<u32>().unwrap_or(0);
                            } else if an == "id" && scratch.attr_name(i).contains(':') {
                                rel_id = scratch.attr_raw_value(i).to_string();
                            }
                        }
                        if let Some(part_path) = rel_targets.get(&rel_id) {
                            slides.push(SlideOrderEntry {
                                xml_slide_id: id_num,
                                rel_id,
                                part_path: part_path.clone(),
                            });
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    Ok((slides, width_emu, height_emu))
}

fn classify_presentation_format(main_ct: &str, pkg: &PackageReader) -> PresentationFormatKind {
    if main_ct.contains("presentation.macroEnabled") {
        PresentationFormatKind::Pptm
    } else if main_ct.contains("slideshow.macroEnabled") {
        PresentationFormatKind::Ppsm
    } else if main_ct.contains("slideshow.main") {
        PresentationFormatKind::Ppsx
    } else if main_ct.contains("template.macroEnabled") {
        PresentationFormatKind::Potm
    } else if main_ct.contains("template.main") {
        PresentationFormatKind::Potx
    } else if pkg.entries().iter().any(|e| e.name.ends_with("vbaProject.bin")) {
        PresentationFormatKind::Pptm
    } else {
        PresentationFormatKind::Pptx
    }
}
