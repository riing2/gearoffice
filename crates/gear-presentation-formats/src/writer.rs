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
    /// Run-aware rich text replacement: patches ONLY `(paragraph_index, run_index)` inside
    /// `xml_shape_id`, preserving all sibling runs, `<a:rPr>` formatting, and hyperlinks (§3).
    ReplaceRunText {
        slide_part: String,
        xml_shape_id: u32,
        paragraph_index: usize,
        run_index: usize,
        new_text: String,
    },
    /// Updates exact EMU `<a:off>` & `<a:ext>` of shape `xml_shape_id` on `slide_part`.
    UpdateShapeTransform {
        slide_part: String,
        xml_shape_id: u32,
        rect_emu: RectEmu,
    },
    /// Updates `rot="..."` (1/60,000th degree) on `<a:xfrm>` of `xml_shape_id` (§10).
    UpdateShapeRotation {
        slide_part: String,
        xml_shape_id: u32,
        rotation_60000ths: i32,
    },
    /// Reorders `<p:sldId id="..." r:id="..."/>` entries inside `ppt/presentation.xml` (`<p:sldIdLst>`).
    ReorderSlides {
        new_slide_id_order: Vec<u32>,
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

    // Group mutations by target part path (slide parts + presentation.xml for structural ops).
    let mut by_part: HashMap<String, Vec<(usize, &PresentationMutation)>> = HashMap::new();
    let mut reorder_ops: Vec<(usize, &[u32])> = Vec::new();
    for (idx, m) in changeset.mutations.iter().enumerate() {
        match m {
            PresentationMutation::ReplaceShapeText { slide_part, .. }
            | PresentationMutation::ReplaceRunText { slide_part, .. }
            | PresentationMutation::UpdateShapeTransform { slide_part, .. }
            | PresentationMutation::UpdateShapeRotation { slide_part, .. } => {
                by_part.entry(slide_part.clone()).or_default().push((idx, m));
            }
            PresentationMutation::ReorderSlides { new_slide_id_order } => {
                reorder_ops.push((idx, new_slide_id_order.as_slice()));
            }
        }
    }

    // Pre-patch and validate EVERY modified part BEFORE touching disk!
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
        validate_xml_well_formed(&*patched, pkg.limits()).map_err(|e| {
            PresentationFormatError::ValidationFailed(format!("patched {part} invalid XML: {e}"))
        })?;
        applied_all.extend(applied);
        patched_parts.insert(part.clone(), patched);
    }

    if !reorder_ops.is_empty() {
        let pres_part = index.main_part.clone();
        let raw = pkg.read_part_bytes(&pres_part)?;
        let (_, final_order) = *reorder_ops.last().unwrap();
        let patched = patch_presentation_slide_order(&raw, final_order, pkg.limits())?;
        validate_xml_well_formed(&*patched, pkg.limits()).map_err(|e| {
            PresentationFormatError::ValidationFailed(format!(
                "patched {pres_part} invalid XML: {e}"
            ))
        })?;
        for (idx, _) in &reorder_ops {
            applied_all.push(*idx);
        }
        patched_parts.insert(pres_part, patched);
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
            validate_xml_well_formed(&*rb, st_pkg.limits()).map_err(|e| {
                PresentationFormatError::ValidationFailed(format!(
                    "staging read-back XML invalid for {part}: {e}"
                ))
            })?;
        }
        let val = validate_package_level2(&st_pkg)?;
        if !val.dangling_relationships.is_empty() {
            return Err(PresentationFormatError::ValidationFailed(format!(
                "dangling relationships: {}",
                val.dangling_relationships.join("; ")
            )));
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
    // Coalesce multiple mutations targeting the same (shape, para, run) / transform / rotation
    // while recording all coalesced mutation IDs so completeness verification stays exact.
    let mut run_text_ops: HashMap<(u32, usize, usize), (Vec<usize>, &str)> = HashMap::new();
    let mut xfrm_ops: HashMap<u32, (Vec<usize>, RectEmu)> = HashMap::new();
    let mut rot_ops: HashMap<u32, (Vec<usize>, i32)> = HashMap::new();
    for &(mid, m) in ops {
        match m {
            PresentationMutation::ReplaceShapeText {
                xml_shape_id,
                new_text,
                ..
            } => {
                let entry = run_text_ops
                    .entry((*xml_shape_id, 0, 0))
                    .or_insert_with(|| (Vec::new(), new_text.as_str()));
                entry.0.push(mid);
                entry.1 = new_text.as_str();
            }
            PresentationMutation::ReplaceRunText {
                xml_shape_id,
                paragraph_index,
                run_index,
                new_text,
                ..
            } => {
                let entry = run_text_ops
                    .entry((*xml_shape_id, *paragraph_index, *run_index))
                    .or_insert_with(|| (Vec::new(), new_text.as_str()));
                entry.0.push(mid);
                entry.1 = new_text.as_str();
            }
            PresentationMutation::UpdateShapeTransform {
                xml_shape_id,
                rect_emu,
                ..
            } => {
                let entry = xfrm_ops
                    .entry(*xml_shape_id)
                    .or_insert_with(|| (Vec::new(), *rect_emu));
                entry.0.push(mid);
                entry.1 = *rect_emu;
            }
            PresentationMutation::UpdateShapeRotation {
                xml_shape_id,
                rotation_60000ths,
                ..
            } => {
                let entry = rot_ops
                    .entry(*xml_shape_id)
                    .or_insert_with(|| (Vec::new(), *rotation_60000ths));
                entry.0.push(mid);
                entry.1 = *rotation_60000ths;
            }
            PresentationMutation::ReorderSlides { .. } => {}
        }
    }

    let mut reader = XmlStreamReader::with_limits(std::io::Cursor::new(xml_bytes), limits);
    let mut out = Vec::with_capacity(xml_bytes.len() + 128);
    let mut cur_shape_id: Option<u32> = None;
    let mut in_tx_body = false;
    let mut ext_lst_depth: usize = 0;
    let mut para_idx: Option<usize> = None;
    let mut run_idx: Option<usize> = None;
    let mut in_t = false;
    let mut skip_t = false;
    let mut applied: HashSet<usize> = HashSet::new();

    loop {
        match reader.next_event()? {
            XmlEvent::Eof => break,
            XmlEvent::Raw(raw) => {
                out.extend_from_slice(&raw);
            }
            XmlEvent::CData { raw, .. } => {
                out.extend_from_slice(&raw);
            }
            XmlEvent::Start { qname, attrs, .. } => {
                let loc = local_name_str(&qname);
                // Scope guard (§12): NEVER mutate elements inside `<p:extLst>` / `<a:extLst>`!
                if loc == "extLst" {
                    ext_lst_depth += 1;
                    write_tag(&mut out, &qname, &attrs, false);
                    continue;
                }
                if ext_lst_depth > 0 {
                    write_tag(&mut out, &qname, &attrs, false);
                    continue;
                }
                if loc == "sp" || loc == "pic" {
                    cur_shape_id = None;
                    in_tx_body = false;
                    para_idx = None;
                    run_idx = None;
                } else if loc == "cNvPr" {
                    for a in &attrs {
                        if local_name_str(&a.name) == "id" {
                            cur_shape_id = a.value.parse::<u32>().ok();
                        }
                    }
                } else if loc == "txBody" {
                    in_tx_body = true;
                    para_idx = None;
                    run_idx = None;
                } else if in_tx_body && loc == "p" {
                    para_idx = Some(para_idx.map_or(0, |n| n + 1));
                    run_idx = None;
                } else if in_tx_body && loc == "r" {
                    run_idx = Some(run_idx.map_or(0, |n| n + 1));
                } else if loc == "xfrm" && cur_shape_id.is_some() {
                    if let Some((mids, rot)) = rot_ops.get(&cur_shape_id.unwrap()) {
                        out.push(b'<');
                        out.extend_from_slice(qname.as_bytes());
                        for a in &attrs {
                            if local_name_str(&a.name) != "rot" {
                                out.push(b' ');
                                out.extend_from_slice(a.name.as_bytes());
                                out.extend_from_slice(b"=\"");
                                out.extend_from_slice(escape_xml_text(&a.value).as_bytes());
                                out.push(b'"');
                            }
                        }
                        if *rot != 0 {
                            out.extend_from_slice(format!(" rot=\"{rot}\"").as_bytes());
                        }
                        out.push(b'>');
                        for &m in mids {
                            applied.insert(m);
                        }
                        continue;
                    }
                } else if in_tx_body && loc == "t" {
                    if let (Some(sid), Some(pi), Some(ri)) = (cur_shape_id, para_idx, run_idx) {
                        if let Some((mids, new_txt)) = run_text_ops.get(&(sid, pi, ri)) {
                            in_t = true;
                            write_tag(&mut out, &qname, &attrs, false);
                            out.extend_from_slice(escape_xml_text(new_txt).as_bytes());
                            for &m in mids {
                                applied.insert(m);
                            }
                            skip_t = true;
                            continue;
                        }
                    }
                }
                write_tag(&mut out, &qname, &attrs, false);
            }
            XmlEvent::Empty { qname, attrs, .. } => {
                if ext_lst_depth > 0 {
                    write_tag(&mut out, &qname, &attrs, true);
                    continue;
                }
                let loc = local_name_str(&qname);
                if loc == "cNvPr" {
                    for a in &attrs {
                        if local_name_str(&a.name) == "id" {
                            cur_shape_id = a.value.parse::<u32>().ok();
                        }
                    }
                    write_tag(&mut out, &qname, &attrs, true);
                } else if (loc == "off" || loc == "ext") && cur_shape_id.is_some() {
                    if let Some((mids, rect)) = xfrm_ops.get(&cur_shape_id.unwrap()) {
                        out.push(b'<');
                        out.extend_from_slice(qname.as_bytes());
                        if loc == "off" {
                            out.extend_from_slice(
                                format!(" x=\"{}\" y=\"{}\"/>", rect.x.0, rect.y.0).as_bytes(),
                            );
                        } else {
                            out.extend_from_slice(
                                format!(" cx=\"{}\" cy=\"{}\"/>", rect.width.0, rect.height.0)
                                    .as_bytes(),
                            );
                            for &m in mids {
                                applied.insert(m);
                            }
                        }
                        continue;
                    }
                    write_tag(&mut out, &qname, &attrs, true);
                } else {
                    write_tag(&mut out, &qname, &attrs, true);
                }
            }
            XmlEvent::Text { raw } => {
                if !(in_t && skip_t) {
                    out.extend_from_slice(&raw);
                }
            }
            XmlEvent::End { qname, .. } => {
                let loc = local_name_str(&qname);
                if loc == "extLst" {
                    ext_lst_depth = ext_lst_depth.saturating_sub(1);
                } else if ext_lst_depth == 0 {
                    if loc == "txBody" {
                        in_tx_body = false;
                    } else if loc == "t" && in_t {
                        in_t = false;
                        skip_t = false;
                    } else if loc == "sp" || loc == "pic" {
                        cur_shape_id = None;
                    }
                }
                out.extend_from_slice(b"</");
                out.extend_from_slice(qname.as_bytes());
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
        out.extend_from_slice(a.value.as_bytes());
        out.push(b'"');
    }
    if empty {
        out.extend_from_slice(b"/>");
    } else {
        out.push(b'>');
    }
}

/// Losslessly reorders `<p:sldId id="..." r:id="..."/>` elements inside `<p:sldIdLst>` of
/// `ppt/presentation.xml` while preserving every other element, namespace, and `<p:extLst>`.
fn patch_presentation_slide_order(
    raw: &[u8],
    new_slide_id_order: &[u32],
    limits: gear_ooxml::SecurityLimits,
) -> Result<Vec<u8>, PresentationFormatError> {
    let mut reader = XmlStreamReader::with_limits(raw, limits);
    let mut out = Vec::with_capacity(raw.len() + 128);
    let mut in_sld_id_lst = false;
    let mut captured: HashMap<u32, (String, Vec<gear_ooxml::XmlAttr>)> = HashMap::new();
    let mut found_list = false;

    loop {
        match reader.next_event()? {
            XmlEvent::Eof => break,
            XmlEvent::Start { qname, attrs, .. } => {
                let loc = local_name_str(&qname);
                if loc == "sldIdLst" {
                    in_sld_id_lst = true;
                    found_list = true;
                    write_tag(&mut out, &qname, &attrs, false);
                } else if in_sld_id_lst && loc == "sldId" {
                    let id_val = attrs
                        .iter()
                        .find(|a| local_name_str(&a.name) == "id")
                        .and_then(|a| a.value.parse::<u32>().ok())
                        .ok_or_else(|| {
                            PresentationFormatError::MutationOutOfRange(
                                "presentation.xml <p:sldId> missing numeric id".into(),
                            )
                        })?;
                    captured.insert(id_val, (qname, attrs));
                } else {
                    write_tag(&mut out, &qname, &attrs, false);
                }
            }
            XmlEvent::Empty { qname, attrs, .. } => {
                let loc = local_name_str(&qname);
                if in_sld_id_lst && loc == "sldId" {
                    let id_val = attrs
                        .iter()
                        .find(|a| local_name_str(&a.name) == "id")
                        .and_then(|a| a.value.parse::<u32>().ok())
                        .ok_or_else(|| {
                            PresentationFormatError::MutationOutOfRange(
                                "presentation.xml <p:sldId> missing numeric id".into(),
                            )
                        })?;
                    captured.insert(id_val, (qname, attrs));
                } else {
                    write_tag(&mut out, &qname, &attrs, true);
                }
            }
            XmlEvent::Text { raw } => {
                if !in_sld_id_lst {
                    out.extend_from_slice(&raw);
                }
            }
            XmlEvent::CData { raw, .. } => {
                if !in_sld_id_lst {
                    out.extend_from_slice(b"<![CDATA[");
                    out.extend_from_slice(&raw);
                    out.extend_from_slice(b"]]>");
                }
            }
            XmlEvent::Raw(raw) => {
                if !in_sld_id_lst {
                    out.extend_from_slice(&raw);
                }
            }
            XmlEvent::End { qname, .. } => {
                let loc = local_name_str(&qname);
                if in_sld_id_lst && loc == "sldId" {
                    // Handled when closing </p:sldIdLst>
                } else if in_sld_id_lst && loc == "sldIdLst" {
                    if captured.len() != new_slide_id_order.len() {
                        return Err(PresentationFormatError::MutationOutOfRange(format!(
                            "ReorderSlides count mismatch: package has {} slides, requested {}",
                            captured.len(),
                            new_slide_id_order.len()
                        )));
                    }
                    for &sid in new_slide_id_order {
                        let (qn, attrs) = captured.remove(&sid).ok_or_else(|| {
                            PresentationFormatError::MutationOutOfRange(format!(
                                "ReorderSlides unknown or duplicate slide id {sid}"
                            ))
                        })?;
                        write_tag(&mut out, &qn, &attrs, true);
                    }
                    in_sld_id_lst = false;
                    out.extend_from_slice(b"</");
                    out.extend_from_slice(qname.as_bytes());
                    out.push(b'>');
                } else {
                    out.extend_from_slice(b"</");
                    out.extend_from_slice(qname.as_bytes());
                    out.push(b'>');
                }
            }
        }
    }

    if !found_list {
        return Err(PresentationFormatError::MutationOutOfRange(
            "presentation.xml has no <p:sldIdLst>".into(),
        ));
    }
    Ok(out)
}
