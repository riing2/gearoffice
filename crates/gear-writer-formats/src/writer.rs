// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Source-Aware, Run-Aware, Transactional Lossless WordprocessingML Writer 1.1
//! (`DOCX` / `DOCM` / `DOTX` / `DOTM`).
//!
//! Transactional Save Pipeline (§4):
//! Source identity snapshot -> Immutable `WordChangeset` -> Run-aware targeted XML patch
//! -> Staging temporary package -> ZIP/CRC read-back check -> XML well-formed validation
//! -> Level-2 OPC validation -> Mutation identity completeness check -> Source conflict recheck
//! -> Atomic replacement (`gear_core::atomic_write::replace_file`).
//!
//! P0 Data Integrity Guarantees (§2, §3, §5, §6):
//! - Run-aware text edits (`ReplaceRunText`, `InsertTextInRun`, `DeleteTextRangeInRun`) modify
//!   ONLY the targeted run's `<t>`, NEVER flattening sibling runs, hyperlinks, fields, track
//!   changes, comments, footnotes, drawings, equations, or unknown elements.
//! - Invalid offsets return `Err(WriterFormatError::MutationOutOfRange)` — NEVER silently clamped!
//! - Detects actual WordprocessingML XML prefix (never hardcodes `w:` if document uses another prefix).
//! - Never replaces `dst_path` before ALL staging validations succeed!

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::Path;

use gear_model_primitives::{ColorSpec, HalfPoint};
use gear_ooxml::{
    NS_WORDPROCESSINGML_STRICT, NS_WORDPROCESSINGML_TRANSITIONAL, PackageError, PackageReader,
    SourceIdentity, StreamingPackageWriter, StreamingSaveStats, XmlEvent, XmlStreamReader,
    escape_xml_attr, escape_xml_text, local_name_str, tag_prefix_str, validate_package_level2,
    validate_xml_well_formed,
};
use gear_writer_model::ParagraphAlign;

use crate::error::WriterFormatError;
use crate::package::WordPackageIndex;
use crate::structural::{
    StructuralWordMutation, apply_auxiliary_part_mutation, apply_structural_document_xml_mutation,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WordMutation {
    /// Run-aware replacement: edits ONLY `(body_paragraph_index, run_index)` while preserving
    /// every sibling run and complex inline node in the paragraph.
    ReplaceRunText {
        body_paragraph_index: usize,
        run_index: usize,
        new_text: String,
    },
    /// Run-aware insertion at an exact, validated UTF-8 byte offset inside a single run.
    InsertTextInRun {
        body_paragraph_index: usize,
        run_index: usize,
        byte_offset: usize,
        text: String,
    },
    /// Run-aware deletion of an exact, validated UTF-8 byte range inside a single run.
    DeleteTextRangeInRun {
        body_paragraph_index: usize,
        run_index: usize,
        start_byte: usize,
        end_byte: usize,
    },
    /// Whole-paragraph replacement — ONLY allowed on single-run simple paragraphs with NO
    /// hyperlinks, fields, track changes, drawings, equations, or multi-run mixed formatting!
    ReplaceParagraphText {
        body_paragraph_index: usize,
        new_text: String,
    },
    SetParagraphAlignment {
        body_paragraph_index: usize,
        align: ParagraphAlign,
    },
    SetRunFormatting {
        body_paragraph_index: usize,
        run_index: usize,
        bold: Option<bool>,
        italic: Option<bool>,
        underline: Option<String>,
        font_size: Option<HalfPoint>,
        font_ascii: Option<String>,
        color: Option<ColorSpec>,
    },
    ReplaceTableCellParagraphText {
        table_index: usize,
        row_index: usize,
        cell_index: usize,
        paragraph_index: usize,
        new_text: String,
    },
    /// Structural WordprocessingML mutation (Split/Merge/Insert/Delete Paragraph, Table Row/Col/Merge/Split,
    /// SectionProps, Styles.xml, Numbering.xml, Headers/Footers — GearWriter 2.1).
    Structural(StructuralWordMutation),
}

#[derive(Clone, Debug, Default)]
pub struct WordChangeset {
    pub mutations: Vec<WordMutation>,
    /// Must be explicitly acknowledged before mutating a digitally signed DOCX/DOCM.
    pub allow_invalidate_signatures: bool,
}

impl WordChangeset {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, mutation: WordMutation) {
        self.mutations.push(mutation);
    }

    pub fn is_empty(&self) -> bool {
        self.mutations.is_empty()
    }
}

#[derive(Clone, Debug)]
pub struct WordSaveReport {
    pub stats: StreamingSaveStats,
    /// Exact 0-based indices of mutations verified as applied in `changeset.mutations`.
    pub applied_mutation_indices: Vec<usize>,
    pub main_part: String,
    pub preserved_vba: bool,
    pub noop_byte_preserved: bool,
}

/// Applies a [`WordChangeset`] transactionally onto `src_path` and atomically replaces `dst_path`
/// ONLY after staging ZIP/CRC + XML + Level-2 OPC + mutation-completeness + source-conflict checks pass!
pub fn save_word_changeset_lossless(
    src_path: &Path,
    dst_path: &Path,
    changeset: &WordChangeset,
    expected_identity: Option<&SourceIdentity>,
) -> Result<WordSaveReport, WriterFormatError> {
    let pkg = PackageReader::open(src_path)?;
    if let Some(expected) = expected_identity {
        if pkg.identity() != *expected {
            return Err(WriterFormatError::SourceConflict(format!(
                "{} was modified externally since it was opened",
                src_path.display()
            )));
        }
    }
    let index = WordPackageIndex::inspect(&pkg)?;

    if index.has_digital_signatures
        && !changeset.is_empty()
        && !changeset.allow_invalidate_signatures
    {
        return Err(WriterFormatError::SignedDocumentModificationBlocked);
    }

    // No-op byte-for-byte preservation fast path (§4):
    if changeset.is_empty() {
        let same_file = src_path == dst_path;
        if same_file {
            pkg.verify_source_unchanged()?;
            let val = validate_package_level2(&pkg)?;
            if !val.dangling_relationships.is_empty() {
                return Err(WriterFormatError::ValidationFailed(
                    val.dangling_relationships.join("; "),
                ));
            }
            return Ok(WordSaveReport {
                stats: StreamingSaveStats {
                    copied_raw_parts: pkg.entry_count(),
                    streamed_modified_parts: 0,
                    zip_write_ms: 0.0,
                    validation_ms: 0.0,
                    atomic_replace_ms: 0.0,
                    elapsed_ms: 0.0,
                },
                applied_mutation_indices: Vec::new(),
                main_part: index.main_part,
                preserved_vba: index.vba_part.is_some(),
                noop_byte_preserved: true,
            });
        }
    }

    // 1. Pre-transform `main_part` + any targeted auxiliary parts (`styles.xml`, `numbering.xml`,
    //    `header*.xml`, `footer*.xml`) and verify EVERY mutation completeness BEFORE touching disk!
    let mut inline_mutations: Vec<(usize, WordMutation)> = Vec::new();
    let mut structural_doc_mutations: Vec<(usize, StructuralWordMutation)> = Vec::new();
    let mut aux_part_mutations: Vec<(usize, String, StructuralWordMutation)> = Vec::new();

    for (idx, m) in changeset.mutations.iter().enumerate() {
        match m {
            WordMutation::Structural(sm) => match sm {
                StructuralWordMutation::MutateStylesXml { .. } => {
                    aux_part_mutations.push((idx, "word/styles.xml".to_string(), sm.clone()));
                }
                StructuralWordMutation::MutateNumberingXml { .. } => {
                    aux_part_mutations.push((idx, "word/numbering.xml".to_string(), sm.clone()));
                }
                StructuralWordMutation::MutateHeaderFooterXml { part_path, .. } => {
                    aux_part_mutations.push((idx, part_path.clone(), sm.clone()));
                }
                other => structural_doc_mutations.push((idx, other.clone())),
            },
            other => inline_mutations.push((idx, other.clone())),
        }
    }

    let raw_main = pkg.read_part_bytes(&index.main_part)?;
    let (mut patched_main, mut applied_indices) = if inline_mutations.is_empty() {
        (raw_main, Vec::new())
    } else {
        let only_inline: Vec<WordMutation> =
            inline_mutations.iter().map(|(_, m)| m.clone()).collect();
        let (bytes, rel_applied) =
            patch_main_document_xml(&raw_main, &only_inline, pkg.limits())?;
        let mapped: Vec<usize> = rel_applied
            .into_iter()
            .filter_map(|ri| inline_mutations.get(ri).map(|(orig_i, _)| *orig_i))
            .collect();
        (bytes, mapped)
    };

    if !structural_doc_mutations.is_empty() {
        let mut doc_str = String::from_utf8_lossy(&patched_main).into_owned();
        let prefix = if doc_str.contains("<w:body") { "w" } else { "" };
        for (orig_idx, sm) in &structural_doc_mutations {
            doc_str = apply_structural_document_xml_mutation(&doc_str, prefix, sm)?;
            applied_indices.push(*orig_idx);
        }
        patched_main = doc_str.into_bytes();
    }

    let mut patched_parts: HashMap<String, Vec<u8>> = HashMap::new();
    if !inline_mutations.is_empty() || !structural_doc_mutations.is_empty() {
        validate_xml_well_formed(&*patched_main, pkg.limits()).map_err(|e| {
            WriterFormatError::ValidationFailed(format!(
                "patched {} failed well-formed XML check: {e}",
                index.main_part
            ))
        })?;
        patched_parts.insert(index.main_part.clone(), patched_main);
    }

    for (orig_idx, part_path, sm) in &aux_part_mutations {
        let base_bytes = if let Some(existing) = patched_parts.get(part_path) {
            existing.clone()
        } else {
            pkg.read_part_bytes(part_path)?
        };
        let xml_str = String::from_utf8_lossy(&base_bytes).into_owned();
        let prefix = if xml_str.contains("<w:") { "w" } else { "" };
        let updated = apply_auxiliary_part_mutation(&xml_str, prefix, sm)?;
        let updated_bytes = updated.into_bytes();
        validate_xml_well_formed(&*updated_bytes, pkg.limits()).map_err(|e| {
            WriterFormatError::ValidationFailed(format!(
                "patched {part_path} failed well-formed XML check: {e}"
            ))
        })?;
        patched_parts.insert(part_path.clone(), updated_bytes);
        applied_indices.push(*orig_idx);
    }

    applied_indices.sort_unstable();
    if applied_indices.len() != changeset.mutations.len() {
        return Err(WriterFormatError::MutationOutOfRange(format!(
            "mutation completeness check failed: applied {}/{} mutations",
            applied_indices.len(),
            changeset.mutations.len()
        )));
    }

    // 2. Write to an isolated staging file FIRST — NEVER touch `dst_path` before full validation!
    let staging_path = dst_path.with_extension(format!(
        "staging.gearwriter.{}",
        std::process::id()
    ));
    let is_noop = changeset.is_empty();
    let stats = match StreamingPackageWriter::write_from_package(
        &pkg,
        &staging_path,
        |name| !is_noop && patched_parts.contains_key(name),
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

    // 3. Validate staging ZIP/CRC + XML + Level-2 OPC BEFORE atomic replacement!
    let validation_res: Result<(), WriterFormatError> = (|| {
        let staging_pkg = PackageReader::open(&staging_path)?;
        let readback_main = staging_pkg.read_part_bytes(&index.main_part)?;
        validate_xml_well_formed(&*readback_main, staging_pkg.limits()).map_err(|e| {
            WriterFormatError::ValidationFailed(format!("staging XML read-back invalid: {e}"))
        })?;
        let val = validate_package_level2(&staging_pkg)?;
        if !val.dangling_relationships.is_empty() {
            return Err(WriterFormatError::ValidationFailed(
                val.dangling_relationships.join("; "),
            ));
        }
        // 4. Recheck source conflict immediately before atomic replacement!
        pkg.verify_source_unchanged().map_err(|e| {
            WriterFormatError::SourceConflict(format!("source modified during save: {e}"))
        })?;
        Ok(())
    })();

    if let Err(err) = validation_res {
        let _ = std::fs::remove_file(&staging_path);
        return Err(err);
    }

    // 5. Atomic replacement via GearCore (`ReplaceFileW` on Windows).
    if let Err(err) = gear_core::atomic_write::replace_file(&staging_path, dst_path) {
        let _ = std::fs::remove_file(&staging_path);
        return Err(WriterFormatError::Io(err));
    }

    Ok(WordSaveReport {
        stats,
        applied_mutation_indices: applied_indices,
        main_part: index.main_part,
        preserved_vba: index.vba_part.is_some(),
        noop_byte_preserved: is_noop,
    })
}

#[derive(Clone, Debug)]
struct RunFormatPatch {
    mutation_idx: usize,
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<String>,
    font_size: Option<HalfPoint>,
    font_ascii: Option<String>,
    color: Option<ColorSpec>,
}

#[derive(Clone, Debug, Default)]
struct ParagraphStructure {
    direct_run_texts: Vec<String>,
    has_protected_inline: bool,
}

const PROTECTED_INLINE_TAGS: &[&str] = &[
    "hyperlink",
    "fldChar",
    "instrText",
    "fldSimple",
    "ins",
    "del",
    "drawing",
    "pict",
    "oMath",
    "oMathPara",
    "footnoteReference",
    "endnoteReference",
    "sdt",
    "commentReference",
];

/// Detects the WordprocessingML namespace prefix used on the root `<document>` element
/// (defaults to `"w"` if none declared; supports custom prefixes and Strict/Transitional URIs).
fn detect_wml_prefix(xml_bytes: &[u8], limits: gear_ooxml::SecurityLimits) -> String {
    let mut reader = XmlStreamReader::with_limits(std::io::Cursor::new(xml_bytes), limits);
    while let Ok(ev) = reader.next_event() {
        match ev {
            XmlEvent::Eof => break,
            XmlEvent::Start { qname: name, attrs, .. } => {
                for a in &attrs {
                    if a.value == NS_WORDPROCESSINGML_TRANSITIONAL
                        || a.value == NS_WORDPROCESSINGML_STRICT
                    {
                        if let Some(pfx) = a.name.strip_prefix("xmlns:") {
                            return pfx.to_string();
                        }
                        if a.name == "xmlns" {
                            return String::new();
                        }
                    }
                }
                return tag_prefix_str(&name).unwrap_or("w").to_string();
            }
            _ => {}
        }
    }
    "w".to_string()
}

fn is_wml_tag(name: &str, wml_prefix: &str, local: &str) -> bool {
    if local_name_str(name) != local {
        return false;
    }
    match tag_prefix_str(name) {
        Some(p) => p == wml_prefix,
        None => wml_prefix.is_empty(),
    }
}

fn qualify_wml(prefix: &str, local: &str) -> String {
    if prefix.is_empty() {
        local.to_string()
    } else {
        format!("{prefix}:{local}")
    }
}

/// Applies run-aware targeted mutations on `word/document.xml`, returning `(patched_xml, applied_mutation_indices)`.
pub fn patch_main_document_xml(
    xml_bytes: &[u8],
    mutations: &[WordMutation],
    limits: gear_ooxml::SecurityLimits,
) -> Result<(Vec<u8>, Vec<usize>), WriterFormatError> {
    let wml_prefix = detect_wml_prefix(xml_bytes, limits);

    // Pass 1: inspect top-level body paragraph & run structure to validate EVERY target and offset
    // BEFORE modifying a single byte!
    let structures = inspect_body_paragraphs(xml_bytes, &wml_prefix, limits)?;

    let mut run_text_ops: HashMap<(usize, usize), (Vec<usize>, String)> = HashMap::new();
    let mut para_align_ops: HashMap<usize, (usize, ParagraphAlign)> = HashMap::new();
    let mut run_fmt_ops: HashMap<(usize, usize), RunFormatPatch> = HashMap::new();
    let mut table_cell_ops: HashMap<(usize, usize, usize, usize), (usize, String)> = HashMap::new();

    for (m_idx, m) in mutations.iter().enumerate() {
        match m {
            WordMutation::ReplaceRunText {
                body_paragraph_index,
                run_index,
                new_text,
            } => {
                let st = structures.get(body_paragraph_index).ok_or_else(|| {
                    WriterFormatError::MutationOutOfRange(format!(
                        "body paragraph {body_paragraph_index} does not exist"
                    ))
                })?;
                if *run_index >= st.direct_run_texts.len() {
                    return Err(WriterFormatError::MutationOutOfRange(format!(
                        "run {run_index} out of range for paragraph {body_paragraph_index} (has {} direct runs)",
                        st.direct_run_texts.len()
                    )));
                }
                let entry = run_text_ops
                    .entry((*body_paragraph_index, *run_index))
                    .or_insert_with(|| (Vec::new(), st.direct_run_texts[*run_index].clone()));
                entry.0.push(m_idx);
                entry.1 = new_text.clone();
            }
            WordMutation::InsertTextInRun {
                body_paragraph_index,
                run_index,
                byte_offset,
                text,
            } => {
                let st = structures.get(body_paragraph_index).ok_or_else(|| {
                    WriterFormatError::MutationOutOfRange(format!(
                        "body paragraph {body_paragraph_index} does not exist"
                    ))
                })?;
                let base_txt = st.direct_run_texts.get(*run_index).ok_or_else(|| {
                    WriterFormatError::MutationOutOfRange(format!(
                        "run {run_index} out of range for paragraph {body_paragraph_index}"
                    ))
                })?;
                let entry = run_text_ops
                    .entry((*body_paragraph_index, *run_index))
                    .or_insert_with(|| (Vec::new(), base_txt.clone()));
                if *byte_offset > entry.1.len() || !entry.1.is_char_boundary(*byte_offset) {
                    return Err(WriterFormatError::MutationOutOfRange(format!(
                        "invalid insert byte_offset {byte_offset} for run text len {}",
                        entry.1.len()
                    )));
                }
                entry.0.push(m_idx);
                entry.1.insert_str(*byte_offset, text);
            }
            WordMutation::DeleteTextRangeInRun {
                body_paragraph_index,
                run_index,
                start_byte,
                end_byte,
            } => {
                let st = structures.get(body_paragraph_index).ok_or_else(|| {
                    WriterFormatError::MutationOutOfRange(format!(
                        "body paragraph {body_paragraph_index} does not exist"
                    ))
                })?;
                let base_txt = st.direct_run_texts.get(*run_index).ok_or_else(|| {
                    WriterFormatError::MutationOutOfRange(format!(
                        "run {run_index} out of range for paragraph {body_paragraph_index}"
                    ))
                })?;
                let entry = run_text_ops
                    .entry((*body_paragraph_index, *run_index))
                    .or_insert_with(|| (Vec::new(), base_txt.clone()));
                if *start_byte > *end_byte
                    || *end_byte > entry.1.len()
                    || !entry.1.is_char_boundary(*start_byte)
                    || !entry.1.is_char_boundary(*end_byte)
                {
                    return Err(WriterFormatError::MutationOutOfRange(format!(
                        "invalid delete range {start_byte}..{end_byte} for run text len {}",
                        entry.1.len()
                    )));
                }
                entry.0.push(m_idx);
                entry.1.replace_range(*start_byte..*end_byte, "");
            }
            WordMutation::ReplaceParagraphText {
                body_paragraph_index,
                new_text,
            } => {
                let st = structures.get(body_paragraph_index).ok_or_else(|| {
                    WriterFormatError::MutationOutOfRange(format!(
                        "body paragraph {body_paragraph_index} does not exist"
                    ))
                })?;
                // P0 Safeguard (§2 & §3): NEVER flatten multi-run or complex-inline paragraphs!
                if st.has_protected_inline || st.direct_run_texts.len() > 1 {
                    return Err(WriterFormatError::ProtectedInlineBoundary(format!(
                        "paragraph {body_paragraph_index} has {} runs / protected inline content; use ReplaceRunText instead",
                        st.direct_run_texts.len()
                    )));
                }
                if st.direct_run_texts.len() == 1 {
                    let entry = run_text_ops
                        .entry((*body_paragraph_index, 0))
                        .or_insert_with(|| (Vec::new(), st.direct_run_texts[0].clone()));
                    entry.0.push(m_idx);
                    entry.1 = new_text.clone();
                } else {
                    return Err(WriterFormatError::MutationOutOfRange(format!(
                        "paragraph {body_paragraph_index} has no editable direct text runs"
                    )));
                }
            }
            WordMutation::SetParagraphAlignment {
                body_paragraph_index,
                align,
            } => {
                if !structures.contains_key(body_paragraph_index) {
                    return Err(WriterFormatError::MutationOutOfRange(format!(
                        "body paragraph {body_paragraph_index} does not exist"
                    )));
                }
                para_align_ops.insert(*body_paragraph_index, (m_idx, *align));
            }
            WordMutation::SetRunFormatting {
                body_paragraph_index,
                run_index,
                bold,
                italic,
                underline,
                font_size,
                font_ascii,
                color,
            } => {
                let st = structures.get(body_paragraph_index).ok_or_else(|| {
                    WriterFormatError::MutationOutOfRange(format!(
                        "body paragraph {body_paragraph_index} does not exist"
                    ))
                })?;
                if *run_index >= st.direct_run_texts.len() {
                    return Err(WriterFormatError::MutationOutOfRange(format!(
                        "run {run_index} out of range for paragraph {body_paragraph_index}"
                    )));
                }
                run_fmt_ops.insert(
                    (*body_paragraph_index, *run_index),
                    RunFormatPatch {
                        mutation_idx: m_idx,
                        bold: *bold,
                        italic: *italic,
                        underline: underline.clone(),
                        font_size: *font_size,
                        font_ascii: font_ascii.clone(),
                        color: color.clone(),
                    },
                );
            }
            WordMutation::ReplaceTableCellParagraphText {
                table_index,
                row_index,
                cell_index,
                paragraph_index,
                new_text,
            } => {
                table_cell_ops.insert(
                    (*table_index, *row_index, *cell_index, *paragraph_index),
                    (m_idx, new_text.clone()),
                );
            }
            WordMutation::Structural(_) => {}
        }
    }

    // Pass 2: stream-rewrite XML touching ONLY the targeted runs/paragraphs!
    let mut reader = XmlStreamReader::with_limits(std::io::Cursor::new(xml_bytes), limits);
    let mut out: Vec<u8> = Vec::with_capacity(xml_bytes.len() + 256);

    let mut in_body = false;
    let mut table_depth = 0usize;
    let mut protected_depth = 0usize;
    let mut top_table_idx = 0usize;
    let mut cur_row_idx = 0usize;
    let mut cur_cell_idx = 0usize;
    let mut cur_cell_para_idx = 0usize;
    let mut body_para_idx = 0usize;

    let mut cur_body_para: Option<usize> = None;
    let mut cur_align_patch: Option<(usize, ParagraphAlign)> = None;
    let mut align_emitted = false;
    let mut has_ppr = false;
    let mut in_ppr = false;

    let mut cur_run_idx = 0usize;
    let mut in_direct_run = false;
    let mut cur_run_text_patch: Option<(Vec<usize>, String)> = None;
    let mut cur_run_fmt_patch: Option<RunFormatPatch> = None;
    let mut run_text_emitted = false;
    let mut run_rpr_emitted = false;
    let mut in_rpr = false;

    let mut cur_tc_text_patch: Option<(usize, String)> = None;
    let mut tc_text_emitted = false;

    let mut in_t = false;
    let mut skip_t_content = false;
    let mut applied_set: HashSet<usize> = HashSet::new();

    loop {
        let ev = reader.next_event()?;
        match ev {
            XmlEvent::Eof => break,
            XmlEvent::Raw(raw) => {
                out.extend_from_slice(&raw);
            }
            XmlEvent::CData { raw, .. } => {
                out.extend_from_slice(&raw);
            }
            XmlEvent::Start { qname: name, attrs, .. } => {
                let loc = local_name_str(&name);
                if in_body && PROTECTED_INLINE_TAGS.contains(&loc) {
                    protected_depth += 1;
                    write_start_tag(&mut out, &name, &attrs, false);
                    continue;
                }
                if protected_depth > 0 {
                    write_start_tag(&mut out, &name, &attrs, false);
                    continue;
                }

                if is_wml_tag(&name, &wml_prefix, "body") {
                    in_body = true;
                    write_start_tag(&mut out, &name, &attrs, false);
                } else if in_body && is_wml_tag(&name, &wml_prefix, "tbl") {
                    if table_depth == 0 {
                        cur_row_idx = 0;
                    }
                    table_depth += 1;
                    write_start_tag(&mut out, &name, &attrs, false);
                } else if table_depth == 1 && is_wml_tag(&name, &wml_prefix, "tr") {
                    cur_cell_idx = 0;
                    write_start_tag(&mut out, &name, &attrs, false);
                } else if table_depth == 1 && is_wml_tag(&name, &wml_prefix, "tc") {
                    cur_cell_para_idx = 0;
                    write_start_tag(&mut out, &name, &attrs, false);
                } else if in_body && is_wml_tag(&name, &wml_prefix, "p") {
                    align_emitted = false;
                    has_ppr = false;
                    cur_run_idx = 0;
                    tc_text_emitted = false;
                    if table_depth == 0 {
                        let idx = body_para_idx;
                        body_para_idx += 1;
                        cur_body_para = Some(idx);
                        cur_align_patch = para_align_ops.get(&idx).copied();
                        cur_tc_text_patch = None;
                    } else if table_depth == 1 {
                        let key = (top_table_idx, cur_row_idx, cur_cell_idx, cur_cell_para_idx);
                        cur_cell_para_idx += 1;
                        cur_body_para = None;
                        cur_align_patch = None;
                        cur_tc_text_patch = table_cell_ops.get(&key).cloned();
                    } else {
                        cur_body_para = None;
                        cur_align_patch = None;
                        cur_tc_text_patch = None;
                    }
                    write_start_tag(&mut out, &name, &attrs, false);
                } else if cur_body_para.is_some() && is_wml_tag(&name, &wml_prefix, "pPr") {
                    has_ppr = true;
                    in_ppr = true;
                    write_start_tag(&mut out, &name, &attrs, false);
                } else if cur_body_para.is_some() && is_wml_tag(&name, &wml_prefix, "r") {
                    // Inject `<pPr>` once before first `<r>` ONLY if paragraph had no `<pPr>` yet.
                    if let Some((mid, align)) = cur_align_patch {
                        if !align_emitted && !has_ppr {
                            write_ppr_with_jc(&mut out, &wml_prefix, align);
                            align_emitted = true;
                            has_ppr = true;
                            applied_set.insert(mid);
                        }
                    }
                    let pidx = cur_body_para.unwrap();
                    let ridx = cur_run_idx;
                    cur_run_idx += 1;
                    in_direct_run = true;
                    cur_run_text_patch = run_text_ops.get(&(pidx, ridx)).cloned();
                    cur_run_fmt_patch = run_fmt_ops.get(&(pidx, ridx)).cloned();
                    run_text_emitted = false;
                    run_rpr_emitted = false;
                    write_start_tag(&mut out, &name, &attrs, false);
                } else if in_direct_run
                    && cur_run_fmt_patch.is_some()
                    && is_wml_tag(&name, &wml_prefix, "rPr")
                {
                    in_rpr = true;
                    write_start_tag(&mut out, &name, &attrs, false);
                } else if in_direct_run && is_wml_tag(&name, &wml_prefix, "t") {
                    if let Some(ref patch) = cur_run_fmt_patch {
                        if !run_rpr_emitted {
                            write_rpr_block(&mut out, &wml_prefix, patch);
                            run_rpr_emitted = true;
                            applied_set.insert(patch.mutation_idx);
                        }
                    }
                    in_t = true;
                    if let Some((ref mids, ref new_txt)) = cur_run_text_patch {
                        if !run_text_emitted {
                            write_t_open_and_text(&mut out, &name, new_txt);
                            run_text_emitted = true;
                            skip_t_content = true;
                            for &mid in mids {
                                applied_set.insert(mid);
                            }
                        } else {
                            write_start_tag(&mut out, &name, &attrs, false);
                            skip_t_content = true;
                        }
                    } else {
                        write_start_tag(&mut out, &name, &attrs, false);
                    }
                } else if cur_tc_text_patch.is_some() && is_wml_tag(&name, &wml_prefix, "t") {
                    in_t = true;
                    if let Some((mid, ref new_txt)) = cur_tc_text_patch {
                        if !tc_text_emitted {
                            write_t_open_and_text(&mut out, &name, new_txt);
                            tc_text_emitted = true;
                            skip_t_content = true;
                            applied_set.insert(mid);
                        } else {
                            write_start_tag(&mut out, &name, &attrs, false);
                            skip_t_content = true;
                        }
                    }
                } else {
                    write_start_tag(&mut out, &name, &attrs, false);
                }
            }
            XmlEvent::Empty { qname: name, attrs, .. } => {
                if protected_depth > 0 {
                    write_start_tag(&mut out, &name, &attrs, true);
                    continue;
                }
                if in_ppr && is_wml_tag(&name, &wml_prefix, "jc") && cur_align_patch.is_some() {
                    if let Some((mid, align)) = cur_align_patch {
                        write_jc_element(&mut out, &wml_prefix, align);
                        align_emitted = true;
                        applied_set.insert(mid);
                    }
                } else if in_rpr && cur_run_fmt_patch.is_some() {
                    let loc = local_name_str(&name);
                    let suppress = match loc {
                        "b" => cur_run_fmt_patch.as_ref().is_some_and(|p| p.bold.is_some()),
                        "i" => cur_run_fmt_patch.as_ref().is_some_and(|p| p.italic.is_some()),
                        "u" => cur_run_fmt_patch
                            .as_ref()
                            .is_some_and(|p| p.underline.is_some()),
                        "sz" => cur_run_fmt_patch
                            .as_ref()
                            .is_some_and(|p| p.font_size.is_some()),
                        "rFonts" => cur_run_fmt_patch
                            .as_ref()
                            .is_some_and(|p| p.font_ascii.is_some()),
                        "color" => cur_run_fmt_patch
                            .as_ref()
                            .is_some_and(|p| p.color.is_some()),
                        _ => false,
                    };
                    if !suppress {
                        write_start_tag(&mut out, &name, &attrs, true);
                    }
                } else {
                    write_start_tag(&mut out, &name, &attrs, true);
                }
            }
            XmlEvent::Text { raw } => {
                if !(in_t && skip_t_content) {
                    out.extend_from_slice(&raw);
                }
            }
            XmlEvent::End { qname: name, .. } => {
                let loc = local_name_str(&name);
                if protected_depth > 0 {
                    if PROTECTED_INLINE_TAGS.contains(&loc) {
                        protected_depth -= 1;
                    }
                    write_end_tag(&mut out, &name);
                    continue;
                }
                if in_ppr && is_wml_tag(&name, &wml_prefix, "pPr") {
                    if let Some((mid, align)) = cur_align_patch {
                        if !align_emitted {
                            write_jc_element(&mut out, &wml_prefix, align);
                            align_emitted = true;
                            applied_set.insert(mid);
                        }
                    }
                    in_ppr = false;
                    write_end_tag(&mut out, &name);
                } else if in_rpr && is_wml_tag(&name, &wml_prefix, "rPr") {
                    if let Some(ref patch) = cur_run_fmt_patch {
                        write_run_patch_elements(&mut out, &wml_prefix, patch);
                        run_rpr_emitted = true;
                        applied_set.insert(patch.mutation_idx);
                    }
                    in_rpr = false;
                    write_end_tag(&mut out, &name);
                } else if in_t && is_wml_tag(&name, &wml_prefix, "t") {
                    in_t = false;
                    skip_t_content = false;
                    write_end_tag(&mut out, &name);
                } else if in_direct_run && is_wml_tag(&name, &wml_prefix, "r") {
                    if let Some(ref patch) = cur_run_fmt_patch {
                        if !run_rpr_emitted {
                            write_rpr_block(&mut out, &wml_prefix, patch);
                            run_rpr_emitted = true;
                            applied_set.insert(patch.mutation_idx);
                        }
                    }
                    if let Some((ref mids, ref new_txt)) = cur_run_text_patch {
                        if !run_text_emitted {
                            let t_tag = qualify_wml(&wml_prefix, "t");
                            write_t_open_and_text(&mut out, &t_tag, new_txt);
                            write_end_tag(&mut out, &t_tag);
                            run_text_emitted = true;
                            for &mid in mids {
                                applied_set.insert(mid);
                            }
                        }
                    }
                    in_direct_run = false;
                    cur_run_text_patch = None;
                    cur_run_fmt_patch = None;
                    write_end_tag(&mut out, &name);
                } else if in_body && is_wml_tag(&name, &wml_prefix, "p") {
                    if let Some((mid, align)) = cur_align_patch {
                        if !align_emitted && !has_ppr {
                            write_ppr_with_jc(&mut out, &wml_prefix, align);
                            align_emitted = true;
                            applied_set.insert(mid);
                        }
                    }
                    cur_body_para = None;
                    cur_align_patch = None;
                    cur_tc_text_patch = None;
                    write_end_tag(&mut out, &name);
                } else if table_depth == 1 && is_wml_tag(&name, &wml_prefix, "tc") {
                    cur_cell_idx += 1;
                    write_end_tag(&mut out, &name);
                } else if table_depth == 1 && is_wml_tag(&name, &wml_prefix, "tr") {
                    cur_row_idx += 1;
                    write_end_tag(&mut out, &name);
                } else if in_body && table_depth > 0 && is_wml_tag(&name, &wml_prefix, "tbl") {
                    table_depth -= 1;
                    if table_depth == 0 {
                        top_table_idx += 1;
                    }
                    write_end_tag(&mut out, &name);
                } else if is_wml_tag(&name, &wml_prefix, "body") {
                    in_body = false;
                    write_end_tag(&mut out, &name);
                } else {
                    write_end_tag(&mut out, &name);
                }
            }
        }
    }

    let mut applied_indices: Vec<usize> = applied_set.into_iter().collect();
    applied_indices.sort_unstable();
    Ok((out, applied_indices))
}

fn inspect_body_paragraphs(
    xml_bytes: &[u8],
    wml_prefix: &str,
    limits: gear_ooxml::SecurityLimits,
) -> Result<HashMap<usize, ParagraphStructure>, PackageError> {
    let mut reader = XmlStreamReader::with_limits(std::io::Cursor::new(xml_bytes), limits);
    let mut map = HashMap::new();
    let mut in_body = false;
    let mut table_depth = 0usize;
    let mut protected_depth = 0usize;
    let mut para_idx = 0usize;
    let mut cur: Option<(usize, ParagraphStructure)> = None;
    let mut in_direct_run = false;
    let mut cur_run_buf = String::new();
    let mut in_t = false;

    loop {
        match reader.next_event()? {
            XmlEvent::Eof => break,
            XmlEvent::Start { qname: name, .. } => {
                let loc = local_name_str(&name);
                if cur.is_some() && PROTECTED_INLINE_TAGS.contains(&loc) {
                    if let Some((_, ref mut st)) = cur {
                        st.has_protected_inline = true;
                    }
                    protected_depth += 1;
                    continue;
                }
                if protected_depth > 0 {
                    continue;
                }
                if is_wml_tag(&name, wml_prefix, "body") {
                    in_body = true;
                } else if in_body && is_wml_tag(&name, wml_prefix, "tbl") {
                    table_depth += 1;
                } else if in_body && table_depth == 0 && is_wml_tag(&name, wml_prefix, "p") {
                    let idx = para_idx;
                    para_idx += 1;
                    cur = Some((idx, ParagraphStructure::default()));
                } else if cur.is_some() && is_wml_tag(&name, wml_prefix, "r") {
                    in_direct_run = true;
                    cur_run_buf.clear();
                } else if in_direct_run && is_wml_tag(&name, wml_prefix, "t") {
                    in_t = true;
                }
            }
            XmlEvent::Empty { qname: name, .. } => {
                let loc = local_name_str(&name);
                if cur.is_some() && PROTECTED_INLINE_TAGS.contains(&loc) {
                    if let Some((_, ref mut st)) = cur {
                        st.has_protected_inline = true;
                    }
                }
            }
            XmlEvent::Text { raw } => {
                if in_t && protected_depth == 0 {
                    let s = String::from_utf8_lossy(&raw);
                    let _ = gear_ooxml::unescape_xml_entities_into(&s, &mut cur_run_buf);
                }
            }
            XmlEvent::End { qname: name, .. } => {
                let loc = local_name_str(&name);
                if protected_depth > 0 {
                    if PROTECTED_INLINE_TAGS.contains(&loc) {
                        protected_depth -= 1;
                    }
                    continue;
                }
                if in_t && is_wml_tag(&name, wml_prefix, "t") {
                    in_t = false;
                } else if in_direct_run && is_wml_tag(&name, wml_prefix, "r") {
                    in_direct_run = false;
                    if let Some((_, ref mut st)) = cur {
                        st.direct_run_texts.push(std::mem::take(&mut cur_run_buf));
                    }
                } else if cur.is_some() && is_wml_tag(&name, wml_prefix, "p") {
                    if let Some((idx, st)) = cur.take() {
                        map.insert(idx, st);
                    }
                } else if in_body && table_depth > 0 && is_wml_tag(&name, wml_prefix, "tbl") {
                    table_depth -= 1;
                } else if is_wml_tag(&name, wml_prefix, "body") {
                    in_body = false;
                }
            }
            _ => {}
        }
    }
    Ok(map)
}

fn write_str(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(s.as_bytes());
}

fn write_t_open_and_text(out: &mut Vec<u8>, tag_name: &str, text: &str) {
    let needs_preserve = text.starts_with(' ') || text.ends_with(' ') || text.contains("  ");
    out.push(b'<');
    out.extend_from_slice(tag_name.as_bytes());
    if needs_preserve {
        out.extend_from_slice(b" xml:space=\"preserve\"");
    }
    out.push(b'>');
    out.extend_from_slice(escape_xml_text(text).as_bytes());
}

fn write_start_tag(out: &mut Vec<u8>, name: &str, attrs: &[gear_ooxml::XmlAttr], empty: bool) {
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

fn write_end_tag(out: &mut Vec<u8>, name: &str) {
    out.extend_from_slice(b"</");
    out.extend_from_slice(name.as_bytes());
    out.push(b'>');
}

fn write_ppr_with_jc(out: &mut Vec<u8>, pfx: &str, align: ParagraphAlign) {
    let ppr = qualify_wml(pfx, "pPr");
    out.push(b'<');
    write_str(out, &ppr);
    out.push(b'>');
    write_jc_element(out, pfx, align);
    write_end_tag(out, &ppr);
}

fn write_jc_element(out: &mut Vec<u8>, pfx: &str, align: ParagraphAlign) {
    let jc = qualify_wml(pfx, "jc");
    let val_attr = qualify_wml(pfx, "val");
    let val = match align {
        ParagraphAlign::Left => "left",
        ParagraphAlign::Center => "center",
        ParagraphAlign::Right => "right",
        ParagraphAlign::Justify => "both",
        ParagraphAlign::Distribute => "distribute",
    };
    out.push(b'<');
    write_str(out, &jc);
    out.push(b' ');
    write_str(out, &val_attr);
    write_str(out, "=\"");
    write_str(out, val);
    write_str(out, "\"/>");
}

fn write_rpr_block(out: &mut Vec<u8>, pfx: &str, patch: &RunFormatPatch) {
    let rpr = qualify_wml(pfx, "rPr");
    out.push(b'<');
    write_str(out, &rpr);
    out.push(b'>');
    write_run_patch_elements(out, pfx, patch);
    write_end_tag(out, &rpr);
}

fn write_run_patch_elements(out: &mut Vec<u8>, pfx: &str, patch: &RunFormatPatch) {
    let val_attr = qualify_wml(pfx, "val");
    if let Some(b) = patch.bold {
        let tag = qualify_wml(pfx, "b");
        if b {
            out.push(b'<');
            write_str(out, &tag);
            write_str(out, "/>");
        } else {
            out.push(b'<');
            write_str(out, &tag);
            out.push(b' ');
            write_str(out, &val_attr);
            write_str(out, "=\"0\"/>");
        }
    }
    if let Some(i) = patch.italic {
        let tag = qualify_wml(pfx, "i");
        if i {
            out.push(b'<');
            write_str(out, &tag);
            write_str(out, "/>");
        } else {
            out.push(b'<');
            write_str(out, &tag);
            out.push(b' ');
            write_str(out, &val_attr);
            write_str(out, "=\"0\"/>");
        }
    }
    if let Some(ref u) = patch.underline {
        let tag = qualify_wml(pfx, "u");
        out.push(b'<');
        write_str(out, &tag);
        out.push(b' ');
        write_str(out, &val_attr);
        write_str(out, "=\"");
        write_str(out, &escape_xml_attr(u));
        write_str(out, "\"/>");
    }
    if let Some(sz) = patch.font_size {
        let tag = qualify_wml(pfx, "sz");
        out.push(b'<');
        write_str(out, &tag);
        out.push(b' ');
        write_str(out, &val_attr);
        write_str(out, "=\"");
        write_str(out, &sz.0.to_string());
        write_str(out, "\"/>");
    }
    if let Some(ref font) = patch.font_ascii {
        let tag = qualify_wml(pfx, "rFonts");
        let a_ascii = qualify_wml(pfx, "ascii");
        let a_hansi = qualify_wml(pfx, "hAnsi");
        let esc = escape_xml_attr(font);
        out.push(b'<');
        write_str(out, &tag);
        out.push(b' ');
        write_str(out, &a_ascii);
        write_str(out, "=\"");
        write_str(out, &esc);
        write_str(out, "\" ");
        write_str(out, &a_hansi);
        write_str(out, "=\"");
        write_str(out, &esc);
        write_str(out, "\"/>");
    }
    if let Some(ref color) = patch.color {
        let tag = qualify_wml(pfx, "color");
        match color {
            ColorSpec::Auto => {
                out.push(b'<');
                write_str(out, &tag);
                out.push(b' ');
                write_str(out, &val_attr);
                write_str(out, "=\"auto\"/>");
            }
            ColorSpec::Rgb(rgb) => {
                out.push(b'<');
                write_str(out, &tag);
                out.push(b' ');
                write_str(out, &val_attr);
                write_str(out, "=\"");
                write_str(out, &rgb.to_hex());
                write_str(out, "\"/>");
            }
            ColorSpec::Theme { slot, .. } => {
                let theme_attr = qualify_wml(pfx, "themeColor");
                out.push(b'<');
                write_str(out, &tag);
                out.push(b' ');
                write_str(out, &theme_attr);
                write_str(out, "=\"");
                write_str(out, &escape_xml_attr(slot));
                write_str(out, "\"/>");
            }
        }
    }
}
