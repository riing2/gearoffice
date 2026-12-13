// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Source-Aware Lossless Targeted WordprocessingML Writer (`DOCX`/`DOCM`/`DOTX`/`DOTM`).
//!
//! Pipeline (§10):
//! Immutable package snapshot -> Native `WordChangeset` -> Targeted XML stream patch
//! -> Well-formed XML validation -> `StreamingPackageWriter` temporary package + Level-2 OPC
//! validation + `sync_all()` -> Atomic replacement (`gear_core::atomic_write::replace_file`).
//!
//! Guarantees:
//! - Untouched parts (styles, numbering, headers/footers, media, custom XML, relationships,
//!   `vbaProject.bin` in DOCM/DOTM) are copied byte-for-byte with ZERO re-serialization.
//! - Unknown XML elements, attributes, and extension namespaces in `word/document.xml` are
//!   preserved verbatim.
//! - Digitally signed documents refuse silent mutation unless `allow_invalidate_signatures` is set.

use std::collections::HashMap;
use std::io::Write;
use std::path::Path;

use gear_model_primitives::{ColorSpec, HalfPoint};
use gear_ooxml::{
    PackageError, PackageReader, SourceIdentity, StreamingPackageWriter, StreamingSaveStats,
    XmlEvent, XmlStreamReader, escape_xml_attr, escape_xml_text, local_name_str,
    validate_package_level2, validate_xml_well_formed,
};
use gear_writer_model::ParagraphAlign;

use crate::error::WriterFormatError;
use crate::package::WordPackageIndex;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WordMutation {
    ReplaceParagraphText {
        body_paragraph_index: usize,
        new_text: String,
    },
    InsertTextInParagraph {
        body_paragraph_index: usize,
        byte_offset: usize,
        text: String,
    },
    DeleteTextRangeInParagraph {
        body_paragraph_index: usize,
        start_byte: usize,
        end_byte: usize,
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
}

#[derive(Clone, Debug, Default)]
pub struct WordChangeset {
    pub mutations: Vec<WordMutation>,
    /// Must be explicitly acknowledged before mutating a digitally signed DOCX/DOCM!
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
    pub applied_mutations: usize,
    pub main_part: String,
    pub preserved_vba: bool,
}

/// Applies a [`WordChangeset`] losslessly onto `src_path` and writes atomically to `dst_path`.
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

    if changeset.is_empty() {
        // Zero-change fast path: preserve exact package bytes without touching XML!
        let stats = StreamingPackageWriter::write_from_package(
            &pkg,
            dst_path,
            |_| false,
            |_, _, _| Ok(()),
        )?;
        let out_pkg = PackageReader::open(dst_path)?;
        let val = validate_package_level2(&out_pkg)?;
        if !val.errors.is_empty() {
            return Err(WriterFormatError::ValidationFailed(val.errors.join("; ")));
        }
        return Ok(WordSaveReport {
            stats,
            applied_mutations: 0,
            main_part: index.main_part,
            preserved_vba: index.vba_part.is_some(),
        });
    }

    // Pre-transform `main_part` into a validated buffer BEFORE opening the output ZIP
    // so an out-of-range mutation or malformed XML NEVER touches `dst_path`!
    let raw_main = pkg.read_part_bytes(&index.main_part)?;
    let (patched_main, applied_count) =
        patch_main_document_xml(&raw_main, &changeset.mutations, pkg.limits())?;

    validate_xml_well_formed(&patched_main, pkg.limits()).map_err(|e| {
        WriterFormatError::ValidationFailed(format!(
            "patched {} failed well-formed XML check: {e}",
            index.main_part
        ))
    })?;

    let target_part = index.main_part.clone();
    let stats = StreamingPackageWriter::write_from_package(
        &pkg,
        dst_path,
        |name| name == target_part,
        |_name, _reader, out| {
            out.write_all(&patched_main)?;
            Ok(())
        },
    )?;

    // Post-write Level-2 OPC verification on the output file.
    let out_pkg = PackageReader::open(dst_path)?;
    let val = validate_package_level2(&out_pkg)?;
    if !val.errors.is_empty() {
        return Err(WriterFormatError::ValidationFailed(val.errors.join("; ")));
    }

    Ok(WordSaveReport {
        stats,
        applied_mutations: applied_count,
        main_part: index.main_part,
        preserved_vba: index.vba_part.is_some(),
    })
}

#[derive(Clone, Debug)]
struct RunFormatPatch {
    bold: Option<bool>,
    italic: Option<bool>,
    font_size: Option<HalfPoint>,
    font_ascii: Option<String>,
    color: Option<ColorSpec>,
}

/// Applies targeted XML mutations on `word/document.xml` while preserving all unknown elements,
/// attributes, namespaces, tables, images, fields, and untouched paragraphs verbatim.
pub fn patch_main_document_xml(
    xml_bytes: &[u8],
    mutations: &[WordMutation],
    limits: gear_ooxml::SecurityLimits,
) -> Result<(Vec<u8>, usize), WriterFormatError> {
    // Collect per-paragraph text replacements, alignment updates, run formatting updates,
    // and table-cell paragraph replacements.
    let mut para_text_ops: HashMap<usize, Vec<&WordMutation>> = HashMap::new();
    let mut para_align_ops: HashMap<usize, ParagraphAlign> = HashMap::new();
    let mut run_fmt_ops: HashMap<(usize, usize), RunFormatPatch> = HashMap::new();
    let mut table_cell_ops: HashMap<(usize, usize, usize, usize), String> = HashMap::new();

    for m in mutations {
        match m {
            WordMutation::ReplaceParagraphText { body_paragraph_index, .. }
            | WordMutation::InsertTextInParagraph { body_paragraph_index, .. }
            | WordMutation::DeleteTextRangeInParagraph { body_paragraph_index, .. } => {
                para_text_ops.entry(*body_paragraph_index).or_default().push(m);
            }
            WordMutation::SetParagraphAlignment { body_paragraph_index, align } => {
                para_align_ops.insert(*body_paragraph_index, *align);
            }
            WordMutation::SetRunFormatting {
                body_paragraph_index,
                run_index,
                bold,
                italic,
                font_size,
                font_ascii,
                color,
            } => {
                run_fmt_ops.insert(
                    (*body_paragraph_index, *run_index),
                    RunFormatPatch {
                        bold: *bold,
                        italic: *italic,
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
                    new_text.clone(),
                );
            }
        }
    }

    // Pass 1: if any Insert/Delete byte-offset mutations exist, extract the current text of those
    // paragraphs so we compute the exact final string deterministically.
    let mut resolved_para_text: HashMap<usize, String> = HashMap::new();
    if !para_text_ops.is_empty() {
        let existing = extract_body_paragraph_texts(xml_bytes, limits)?;
        for (pidx, ops) in &para_text_ops {
            let mut text = existing.get(pidx).cloned().ok_or_else(|| {
                WriterFormatError::MutationOutOfRange(format!(
                    "body paragraph index {pidx} not found"
                ))
            })?;
            for op in ops {
                match op {
                    WordMutation::ReplaceParagraphText { new_text, .. } => {
                        text = new_text.clone();
                    }
                    WordMutation::InsertTextInParagraph { byte_offset, text: ins, .. } => {
                        let off = (*byte_offset).min(text.len());
                        let safe_off = clamp_char_boundary(&text, off);
                        text.insert_str(safe_off, ins);
                    }
                    WordMutation::DeleteTextRangeInParagraph { start_byte, end_byte, .. } => {
                        let s = clamp_char_boundary(&text, (*start_byte).min(text.len()));
                        let e = clamp_char_boundary(&text, (*end_byte).min(text.len()));
                        if s <= e {
                            text.replace_range(s..e, "");
                        }
                    }
                    _ => {}
                }
            }
            resolved_para_text.insert(*pidx, text);
        }
    }

    // Pass 2: stream-rewrite XML applying ONLY targeted edits!
    let mut reader = XmlStreamReader::with_limits(std::io::Cursor::new(xml_bytes), limits);
    let mut out: Vec<u8> = Vec::with_capacity(xml_bytes.len() + 256);

    let mut in_body = false;
    let mut table_depth = 0usize;
    let mut top_table_idx = 0usize;
    let mut cur_row_idx = 0usize;
    let mut cur_cell_idx = 0usize;
    let mut cur_cell_para_idx = 0usize;
    let mut body_para_idx = 0usize;

    // Active paragraph tracking
    let mut cur_body_para: Option<usize> = None;
    let mut cur_text_replacement: Option<String> = None;
    let mut text_emitted_for_para = false;
    let mut cur_align_patch: Option<ParagraphAlign> = None;
    let mut align_emitted_for_para = false;
    let mut in_ppr = false;

    // Active run tracking (for top-level body paragraphs)
    let mut cur_run_idx = 0usize;
    let mut cur_run_patch: Option<RunFormatPatch> = None;
    let mut run_rpr_emitted = false;
    let mut in_rpr = false;

    let mut in_t = false;
    let mut skip_t_content = false;
    let mut applied_count = 0usize;

    loop {
        let ev = reader.next_event()?;
        match ev {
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
                match loc {
                    "body" => {
                        in_body = true;
                        write_start_tag(&mut out, &name, &attrs, false);
                    }
                    "tbl" if in_body => {
                        if table_depth == 0 {
                            cur_row_idx = 0;
                        }
                        table_depth += 1;
                        write_start_tag(&mut out, &name, &attrs, false);
                    }
                    "tr" if table_depth == 1 => {
                        cur_cell_idx = 0;
                        write_start_tag(&mut out, &name, &attrs, false);
                    }
                    "tc" if table_depth == 1 => {
                        cur_cell_para_idx = 0;
                        write_start_tag(&mut out, &name, &attrs, false);
                    }
                    "p" if in_body => {
                        text_emitted_for_para = false;
                        align_emitted_for_para = false;
                        cur_run_idx = 0;
                        if table_depth == 0 {
                            let idx = body_para_idx;
                            body_para_idx += 1;
                            cur_body_para = Some(idx);
                            cur_text_replacement = resolved_para_text.get(&idx).cloned();
                            cur_align_patch = para_align_ops.get(&idx).copied();
                        } else if table_depth == 1 {
                            let key = (top_table_idx, cur_row_idx, cur_cell_idx, cur_cell_para_idx);
                            cur_cell_para_idx += 1;
                            cur_body_para = None;
                            cur_text_replacement = table_cell_ops.get(&key).cloned();
                            cur_align_patch = None;
                        } else {
                            cur_body_para = None;
                            cur_text_replacement = None;
                            cur_align_patch = None;
                        }
                        write_start_tag(&mut out, &name, &attrs, false);
                    }
                    "pPr" if cur_body_para.is_some() => {
                        in_ppr = true;
                        write_start_tag(&mut out, &name, &attrs, false);
                    }
                    "r" if cur_body_para.is_some() => {
                        // If alignment patch was requested and paragraph had no `<w:pPr>`, inject it before first `<w:r>`!
                        if let Some(align) = cur_align_patch {
                            if !align_emitted_for_para {
                                write_str(&mut out, "<w:pPr>");
                                write_jc_element(&mut out, align);
                                write_str(&mut out, "</w:pPr>");
                                align_emitted_for_para = true;
                                applied_count += 1;
                            }
                        }
                        let pidx = cur_body_para.unwrap();
                        cur_run_patch = run_fmt_ops.get(&(pidx, cur_run_idx)).cloned();
                        cur_run_idx += 1;
                        run_rpr_emitted = false;
                        write_start_tag(&mut out, &name, &attrs, false);
                    }
                    "rPr" if cur_run_patch.is_some() => {
                        in_rpr = true;
                        write_start_tag(&mut out, &name, &attrs, false);
                    }
                    "t" if cur_text_replacement.is_some() => {
                        if let Some(ref patch) = cur_run_patch {
                            if !run_rpr_emitted {
                                write_str(&mut out, "<w:rPr>");
                                write_run_patch_elements(&mut out, patch);
                                write_str(&mut out, "</w:rPr>");
                                run_rpr_emitted = true;
                                applied_count += 1;
                            }
                        }
                        in_t = true;
                        if !text_emitted_for_para {
                            let new_txt = cur_text_replacement.as_deref().unwrap_or("");
                            let needs_preserve = new_txt.starts_with(' ')
                                || new_txt.ends_with(' ')
                                || new_txt.contains("  ");
                            out.extend_from_slice(b"<");
                            out.extend_from_slice(name.as_bytes());
                            if needs_preserve {
                                out.extend_from_slice(b" xml:space=\"preserve\"");
                            }
                            out.extend_from_slice(b">");
                            out.extend_from_slice(escape_xml_text(new_txt).as_bytes());
                            text_emitted_for_para = true;
                            skip_t_content = true;
                            applied_count += 1;
                        } else {
                            // Clear subsequent `<w:t>` runs in the replaced paragraph to avoid duplicated old text.
                            write_start_tag(&mut out, &name, &attrs, false);
                            skip_t_content = true;
                        }
                    }
                    "t" => {
                        if let Some(ref patch) = cur_run_patch {
                            if !run_rpr_emitted {
                                write_str(&mut out, "<w:rPr>");
                                write_run_patch_elements(&mut out, patch);
                                write_str(&mut out, "</w:rPr>");
                                run_rpr_emitted = true;
                                applied_count += 1;
                            }
                        }
                        write_start_tag(&mut out, &name, &attrs, false);
                    }
                    _ => {
                        write_start_tag(&mut out, &name, &attrs, false);
                    }
                }
            }
            XmlEvent::Empty { name, attrs, .. } => {
                let loc = local_name_str(&name);
                if in_ppr && loc == "jc" && cur_align_patch.is_some() {
                    if let Some(align) = cur_align_patch {
                        write_jc_element(&mut out, align);
                        align_emitted_for_para = true;
                        applied_count += 1;
                    }
                } else if in_rpr && cur_run_patch.is_some() {
                    // Replace matching formatting element inside `<w:rPr>` when patched.
                    let suppress = match loc {
                        "b" => cur_run_patch.as_ref().is_some_and(|p| p.bold.is_some()),
                        "i" => cur_run_patch.as_ref().is_some_and(|p| p.italic.is_some()),
                        "sz" => cur_run_patch.as_ref().is_some_and(|p| p.font_size.is_some()),
                        "rFonts" => cur_run_patch.as_ref().is_some_and(|p| p.font_ascii.is_some()),
                        "color" => cur_run_patch.as_ref().is_some_and(|p| p.color.is_some()),
                        _ => false,
                    };
                    if !suppress {
                        write_start_tag(&mut out, &name, &attrs, true);
                    }
                } else {
                    write_start_tag(&mut out, &name, &attrs, true);
                }
            }
            XmlEvent::Text(raw) => {
                if !(in_t && skip_t_content) {
                    out.extend_from_slice(raw.as_bytes());
                }
            }
            XmlEvent::End { name } => {
                let loc = local_name_str(&name);
                match loc {
                    "pPr" if in_ppr => {
                        if let Some(align) = cur_align_patch {
                            if !align_emitted_for_para {
                                write_jc_element(&mut out, align);
                                align_emitted_for_para = true;
                                applied_count += 1;
                            }
                        }
                        in_ppr = false;
                        write_end_tag(&mut out, &name);
                    }
                    "rPr" if in_rpr => {
                        if let Some(ref patch) = cur_run_patch {
                            write_run_patch_elements(&mut out, patch);
                            run_rpr_emitted = true;
                            applied_count += 1;
                        }
                        in_rpr = false;
                        write_end_tag(&mut out, &name);
                    }
                    "t" if in_t => {
                        in_t = false;
                        skip_t_content = false;
                        write_end_tag(&mut out, &name);
                    }
                    "r" => {
                        cur_run_patch = None;
                        run_rpr_emitted = false;
                        write_end_tag(&mut out, &name);
                    }
                    "p" if in_body => {
                        if let Some(align) = cur_align_patch {
                            if !align_emitted_for_para {
                                write_str(&mut out, "<w:pPr>");
                                write_jc_element(&mut out, align);
                                write_str(&mut out, "</w:pPr>");
                                align_emitted_for_para = true;
                                applied_count += 1;
                            }
                        }
                        // If paragraph had no `<w:t>` at all, emit a clean `<w:r><w:t>` before `</w:p>`!
                        if let Some(ref new_txt) = cur_text_replacement {
                            if !text_emitted_for_para && !new_txt.is_empty() {
                                let preserve = new_txt.starts_with(' ')
                                    || new_txt.ends_with(' ')
                                    || new_txt.contains("  ");
                                write_str(&mut out, "<w:r><w:t");
                                if preserve {
                                    write_str(&mut out, " xml:space=\"preserve\"");
                                }
                                write_str(&mut out, ">");
                                out.extend_from_slice(escape_xml_text(new_txt).as_bytes());
                                write_str(&mut out, "</w:t></w:r>");
                                applied_count += 1;
                            }
                        }
                        cur_body_para = None;
                        cur_text_replacement = None;
                        cur_align_patch = None;
                        write_end_tag(&mut out, &name);
                    }
                    "tc" if table_depth == 1 => {
                        cur_cell_idx += 1;
                        write_end_tag(&mut out, &name);
                    }
                    "tr" if table_depth == 1 => {
                        cur_row_idx += 1;
                        write_end_tag(&mut out, &name);
                    }
                    "tbl" if in_body && table_depth > 0 => {
                        table_depth -= 1;
                        if table_depth == 0 {
                            top_table_idx += 1;
                        }
                        write_end_tag(&mut out, &name);
                    }
                    "body" => {
                        in_body = false;
                        write_end_tag(&mut out, &name);
                    }
                    _ => write_end_tag(&mut out, &name),
                }
            }
        }
    }

    Ok((out, applied_count))
}

fn extract_body_paragraph_texts(
    xml_bytes: &[u8],
    limits: gear_ooxml::SecurityLimits,
) -> Result<HashMap<usize, String>, PackageError> {
    let mut reader = XmlStreamReader::with_limits(std::io::Cursor::new(xml_bytes), limits);
    let mut map = HashMap::new();
    let mut in_body = false;
    let mut table_depth = 0usize;
    let mut para_idx = 0usize;
    let mut cur_para: Option<(usize, String)> = None;
    let mut in_t = false;

    loop {
        match reader.next_event()? {
            XmlEvent::Eof => break,
            XmlEvent::Start { name, .. } => match local_name_str(&name) {
                "body" => in_body = true,
                "tbl" if in_body => table_depth += 1,
                "p" if in_body && table_depth == 0 => {
                    let idx = para_idx;
                    para_idx += 1;
                    cur_para = Some((idx, String::new()));
                }
                "t" if cur_para.is_some() => in_t = true,
                _ => {}
            },
            XmlEvent::Text(raw) => {
                if in_t {
                    if let Some((_, ref mut buf)) = cur_para {
                        gear_ooxml::unescape_xml_entities_into(&raw, buf);
                    }
                }
            }
            XmlEvent::End { name } => match local_name_str(&name) {
                "t" => in_t = false,
                "p" if cur_para.is_some() => {
                    if let Some((idx, txt)) = cur_para.take() {
                        map.insert(idx, txt);
                    }
                }
                "tbl" if in_body && table_depth > 0 => table_depth -= 1,
                "body" => in_body = false,
                _ => {}
            },
            _ => {}
        }
    }
    Ok(map)
}

fn clamp_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn write_str(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(s.as_bytes());
}

fn write_start_tag(out: &mut Vec<u8>, name: &str, attrs: &[gear_ooxml::XmlAttr], empty: bool) {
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

fn write_end_tag(out: &mut Vec<u8>, name: &str) {
    out.extend_from_slice(b"</");
    out.extend_from_slice(name.as_bytes());
    out.push(b'>');
}

fn write_jc_element(out: &mut Vec<u8>, align: ParagraphAlign) {
    let val = match align {
        ParagraphAlign::Left => "left",
        ParagraphAlign::Center => "center",
        ParagraphAlign::Right => "right",
        ParagraphAlign::Justify => "both",
        ParagraphAlign::Distribute => "distribute",
    };
    write_str(out, "<w:jc w:val=\"");
    write_str(out, val);
    write_str(out, "\"/>");
}

fn write_run_patch_elements(out: &mut Vec<u8>, patch: &RunFormatPatch) {
    if let Some(b) = patch.bold {
        if b {
            write_str(out, "<w:b/>");
        } else {
            write_str(out, "<w:b w:val=\"0\"/>");
        }
    }
    if let Some(i) = patch.italic {
        if i {
            write_str(out, "<w:i/>");
        } else {
            write_str(out, "<w:i w:val=\"0\"/>");
        }
    }
    if let Some(sz) = patch.font_size {
        write_str(out, "<w:sz w:val=\"");
        write_str(out, &sz.0.to_string());
        write_str(out, "\"/>");
    }
    if let Some(ref font) = patch.font_ascii {
        let esc = escape_xml_attr(font);
        write_str(out, "<w:rFonts w:ascii=\"");
        write_str(out, &esc);
        write_str(out, "\" w:hAnsi=\"");
        write_str(out, &esc);
        write_str(out, "\"/>");
    }
    if let Some(ref color) = patch.color {
        match color {
            ColorSpec::Auto => write_str(out, "<w:color w:val=\"auto\"/>"),
            ColorSpec::Rgb(rgb) => {
                write_str(out, "<w:color w:val=\"");
                write_str(out, &rgb.to_hex());
                write_str(out, "\"/>");
            }
            ColorSpec::Theme { slot, .. } => {
                write_str(out, "<w:color w:themeColor=\"");
                write_str(out, &escape_xml_attr(slot));
                write_str(out, "\"/>");
            }
        }
    }
}
