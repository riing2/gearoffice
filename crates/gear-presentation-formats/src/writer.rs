// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Transactional Lossless Targeted PresentationML Writer (`PPTX`/`PPTM`/`PPSX`/`PPSM`/`POTX`/`POTM`, §5, §6).
//!
//! Pipeline:
//! Source identity snapshot -> `PresentationChangeset` -> Targeted per-slide XML patch
//! -> Staging temporary package -> ZIP/CRC read-back -> XML well-formed check
//! -> Level-2 OPC validation -> Mutation completeness check -> Source conflict recheck
//! -> Atomic replacement (`gear_core::atomic_write::replace_file`).
//!
//! Preserves untouched slides, masters, layouts, themes, animations, transitions, notes,
//! embedded media, and `vbaProject.bin` byte-for-byte!

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::Path;

use gear_model_primitives::RectEmu;
use gear_ooxml::{
    PackageReader, SourceIdentity, StreamingPackageWriter, StreamingSaveStats, XmlEvent,
    XmlStreamReader, escape_xml_text, local_name_str, validate_package_level2,
    validate_xml_well_formed,
};

use crate::error::PresentationFormatError;
use crate::package::PresentationPackageIndex;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PresentationMutation {
    /// Replaces text of the first `<a:t>` inside shape `xml_shape_id` on `slide_part`.
    ReplaceShapeText {
        slide_part: String,
        xml_shape_id: u32,
        new_text: String,
    },
    /// Updates exact EMU `<a:off>` & `<a:ext>` of shape `xml_shape_id` on `slide_part`.
    UpdateShapeTransform {
        slide_part: String,
        xml_shape_id: u32,
        rect_emu: RectEmu,
    },
}

#[derive(Clone, Debug, Default)]
pub struct PresentationChangeset {
    pub mutations: Vec<PresentationMutation>,
    pub allow_invalidate_signatures: bool,
}

impl PresentationChangeset {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, m: PresentationMutation) {
        self.mutations.push(m);
    }

    pub fn is_empty(&self) -> bool {
        self.mutations.is_empty()
    }
}

#[derive(Clone, Debug)]
pub struct PresentationSaveReport {
    pub stats: StreamingSaveStats,
    pub applied_mutation_indices: Vec<usize>,
    pub modified_slide_parts: Vec<String>,
    pub preserved_vba: bool,
}

/// Applies `changeset` transactionally to `src_path` and atomically replaces `dst_path`
/// ONLY after staging ZIP/CRC + XML + Level-2 OPC + completeness + source conflict checks pass!
pub fn save_presentation_changeset_lossless(
    src_path: &Path,
    dst_path: &Path,
    changeset: &PresentationChangeset,
    expected_identity: Option<&SourceIdentity>,
) -> Result<PresentationSaveReport, PresentationFormatError> {
    let pkg = PackageReader::open(src_path)?;
    if let Some(expected) = expected_identity {
        if pkg.identity() != *expected {
            return Err(PresentationFormatError::SourceConflict(format!(
                "{} was modified externally",
                src_path.display()
            )));
        }
    }
    let index = PresentationPackageIndex::inspect(&pkg)?;
    if index.has_digital_signatures
        && !changeset.is_empty()
        && !changeset.allow_invalidate_signatures
    {
        return Err(PresentationFormatError::SignedPresentationBlocked);
    }

    // Group mutations by target slide part path.
    let mut by_part: HashMap<String, Vec<(usize, &PresentationMutation)>> = HashMap::new();
    for (idx, m) in changeset.mutations.iter().enumerate() {
        let part = match m {
            PresentationMutation::ReplaceShapeText { slide_part, .. }
            | PresentationMutation::UpdateShapeTransform { slide_part, .. } => slide_part.clone(),
        };
        by_part.entry(part).or_default().push((idx, m));
    }

    // Pre-patch and validate EVERY modified slide part BEFORE touching disk!
    let mut patched_parts: HashMap<String, Vec<u8>> = HashMap::new();
    let mut applied_all: Vec<usize> = Vec::new();
    for (part, ops) in &by_part {
        if !pkg.contains(part) {
            return Err(PresentationFormatError::MutationOutOfRange(format!(
                "slide part '{part}' not found in package"
            )));
        }
        let raw = pkg.read_part_bytes(part)?;
        let (patched, applied) = patch_slide_xml(&raw, ops, pkg.limits())?;
        validate_xml_well_formed(&patched, pkg.limits()).map_err(|e| {
            PresentationFormatError::ValidationFailed(format!("patched {part} invalid XML: {e}"))
        })?;
        applied_all.extend(applied);
        patched_parts.insert(part.clone(), patched);
    }

    applied_all.sort_unstable();
    if applied_all.len() != changeset.mutations.len() {
        return Err(PresentationFormatError::MutationOutOfRange(format!(
            "mutation completeness failed: applied {}/{}",
            applied_all.len(),
            changeset.mutations.len()
        )));
    }

    let staging_path = dst_path.with_extension(format!("staging.gearppt.{}", std::process::id()));
    let stats = match StreamingPackageWriter::write_from_package(
        &pkg,
        &staging_path,
        |name| patched_parts.contains_key(name),
        |name, _reader, out| {
            if let Some(bytes) = patched_parts.get(name) {
                out.write_all(bytes)?;
            }
            Ok(())
        },
    ) {
        Ok(s) => s,
        Err(e) => {
            let _ = std::fs::remove_file(&staging_path);
            return Err(e.into());
        }
    };

    // Validate staging package BEFORE atomic replacement!
    let val_res: Result<(), PresentationFormatError> = (|| {
        let st_pkg = PackageReader::open(&staging_path)?;
        for part in patched_parts.keys() {
            let rb = st_pkg.read_part_bytes(part)?;
            validate_xml_well_formed(&rb, st_pkg.limits()).map_err(|e| {
                PresentationFormatError::ValidationFailed(format!(
                    "staging read-back XML invalid for {part}: {e}"
                ))
            })?;
        }
        let val = validate_package_level2(&st_pkg)?;
        if !val.errors.is_empty() {
            return Err(PresentationFormatError::ValidationFailed(
                val.errors.join("; "),
            ));
        }
        pkg.verify_source_unchanged().map_err(|e| {
            PresentationFormatError::SourceConflict(format!("source changed during save: {e}"))
        })?;
        Ok(())
    })();

    if let Err(err) = val_res {
        let _ = std::fs::remove_file(&staging_path);
        return Err(err);
    }

    if let Err(err) = gear_core::atomic_write::replace_file(&staging_path, dst_path) {
        let _ = std::fs::remove_file(&staging_path);
        return Err(PresentationFormatError::Io(err));
    }

    Ok(PresentationSaveReport {
        stats,
        applied_mutation_indices: applied_all,
        modified_slide_parts: patched_parts.into_keys().collect(),
        preserved_vba: index.vba_part.is_some(),
    })
}

fn patch_slide_xml(
    xml_bytes: &[u8],
    ops: &[(usize, &PresentationMutation)],
    limits: gear_ooxml::SecurityLimits,
) -> Result<(Vec<u8>, Vec<usize>), PresentationFormatError> {
    let mut text_ops: HashMap<u32, (usize, &str)> = HashMap::new();
    let mut xfrm_ops: HashMap<u32, (usize, RectEmu)> = HashMap::new();
    for &(mid, m) in ops {
        match m {
            PresentationMutation::ReplaceShapeText {
                xml_shape_id,
                new_text,
                ..
            } => {
                text_ops.insert(*xml_shape_id, (mid, new_text.as_str()));
            }
            PresentationMutation::UpdateShapeTransform {
                xml_shape_id,
                rect_emu,
                ..
            } => {
                xfrm_ops.insert(*xml_shape_id, (mid, *rect_emu));
            }
        }
    }

    let mut reader = XmlStreamReader::with_limits(std::io::Cursor::new(xml_bytes), limits);
    let mut out = Vec::with_capacity(xml_bytes.len() + 128);
    let mut cur_shape_id: Option<u32> = None;
    let mut text_emitted = false;
    let mut in_t = false;
    let mut skip_t = false;
    let mut applied: HashSet<usize> = HashSet::new();

    loop {
        match reader.next_event()? {
            XmlEvent::Eof => break,
            XmlEvent::Decl(raw) => {
                out.extend_from_slice(b"<?");
                out.extend_from_slice(raw.as_bytes());
                out.extend_from_slice(b"?>");
            }
            XmlEvent::Comment(raw) => {
                out.extend_from_slice(b"<!--");
                out.extend_from_slice(raw.as_bytes());
                out.extend_from_slice(b"-->");
            }
            XmlEvent::CData(raw) => {
                out.extend_from_slice(b"<![CDATA[");
                out.extend_from_slice(raw.as_bytes());
                out.extend_from_slice(b"]]>");
            }
            XmlEvent::Start { name, attrs, .. } => {
                let loc = local_name_str(&name);
                if loc == "sp" || loc == "pic" {
                    cur_shape_id = None;
                    text_emitted = false;
                } else if loc == "cNvPr" {
                    for a in &attrs {
                        if local_name_str(&a.name) == "id" {
                            cur_shape_id = a.raw_value.parse::<u32>().ok();
                        }
                    }
                } else if loc == "t" {
                    if let Some(sid) = cur_shape_id {
                        if let Some(&(mid, new_txt)) = text_ops.get(&sid) {
                            in_t = true;
                            write_tag(&mut out, &name, &attrs, false);
                            if !text_emitted {
                                out.extend_from_slice(escape_xml_text(new_txt).as_bytes());
                                text_emitted = true;
                                applied.insert(mid);
                            }
                            skip_t = true;
                            continue;
                        }
                    }
                }
                write_tag(&mut out, &name, &attrs, false);
            }
            XmlEvent::Empty { name, attrs, .. } => {
                let loc = local_name_str(&name);
                if loc == "cNvPr" {
                    for a in &attrs {
                        if local_name_str(&a.name) == "id" {
                            cur_shape_id = a.raw_value.parse::<u32>().ok();
                        }
                    }
                    write_tag(&mut out, &name, &attrs, true);
                } else if (loc == "off" || loc == "ext") && cur_shape_id.is_some() {
                    if let Some(&(mid, rect)) = xfrm_ops.get(&cur_shape_id.unwrap()) {
                        out.push(b'<');
                        out.extend_from_slice(name.as_bytes());
                        if loc == "off" {
                            out.extend_from_slice(
                                format!(" x=\"{}\" y=\"{}\"/>", rect.x.0, rect.y.0).as_bytes(),
                            );
                        } else {
                            out.extend_from_slice(
                                format!(" cx=\"{}\" cy=\"{}\"/>", rect.width.0, rect.height.0)
                                    .as_bytes(),
                            );
                            applied.insert(mid);
                        }
                        continue;
                    }
                    write_tag(&mut out, &name, &attrs, true);
                } else {
                    write_tag(&mut out, &name, &attrs, true);
                }
            }
            XmlEvent::Text(raw) => {
                if !(in_t && skip_t) {
                    out.extend_from_slice(raw.as_bytes());
                }
            }
            XmlEvent::End { name } => {
                let loc = local_name_str(&name);
                if loc == "t" && in_t {
                    in_t = false;
                    skip_t = false;
                } else if loc == "sp" || loc == "pic" {
                    cur_shape_id = None;
                }
                out.extend_from_slice(b"</");
                out.extend_from_slice(name.as_bytes());
                out.push(b'>');
            }
        }
    }

    Ok((out, applied.into_iter().collect()))
}

fn write_tag(out: &mut Vec<u8>, name: &str, attrs: &[gear_ooxml::XmlAttr], empty: bool) {
    out.push(b'<');
    out.extend_from_slice(name.as_bytes());
    for a in attrs {
        out.push(b' ');
        out.extend_from_slice(a.name.as_bytes());
        out.extend_from_slice(b"=\"");
        out.extend_from_slice(a.raw_value.as_bytes());
        out.push(b'"');
    }
    if empty {
        out.extend_from_slice(b"/>");
    } else {
        out.push(b'>');
    }
}
