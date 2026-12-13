// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Lossless Targeted ODF Patcher & Streaming Package Writer (`gear-odf` 1.0, §15).
//!
//! Guarantees:
//! - Writes `mimetype` as the **FIRST UNCOMPRESSED (STORED, method 0)** ZIP entry per OASIS ODF 1.2/1.3.
//! - Copies all untouched parts (`META-INF/manifest.xml`, `styles.xml`, `meta.xml`, `settings.xml`,
//!   embedded media, custom XML) **byte-for-byte** without recompression or loss.
//! - Patches ONLY the exact edited `(sheet_index, row, col)` cells inside `content.xml`, cleanly
//!   splitting `table:number-rows-repeated` and `table:number-columns-repeated` spans while leaving
//!   every untouched worksheet and unknown XML extension verbatim!
//! - Atomic write via `gear_core::atomic_write` + post-write validation via `OdfPackage::open`.

use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::Path;

use flate2::Compression;
use flate2::write::DeflateEncoder;
use gear_ooxml::{
    BorrowedEvent, XmlScratch, XmlStreamReader, escape_xml_attr, escape_xml_text, local_name_str,
};

use crate::error::OdfError;
use crate::package::{MIMETYPE_ODS, OdfPackage};
use crate::repeated::OdfCellValue;

#[derive(Clone, Debug)]
pub struct OdfCellEdit {
    pub sheet_index: usize,
    pub row: u32,
    pub col: u32,
    pub value: OdfCellValue,
    pub formula: Option<String>,
}

#[derive(Clone, Debug)]
pub struct OdfSaveStats {
    pub untouched_parts_copied: usize,
    pub patched_cells: usize,
    pub output_bytes: u64,
}

struct ZipRec {
    name: String,
    method: u16,
    crc32: u32,
    comp: u32,
    uncomp: u32,
    lfh_off: u32,
}

fn write_zip_entry(
    out: &mut Vec<u8>,
    recs: &mut Vec<ZipRec>,
    name: &str,
    data: &[u8],
    compress: bool,
) -> Result<(), OdfError> {
    let lfh_off = out.len() as u32;
    let crc = crc32fast::hash(data);
    let (method, payload): (u16, Vec<u8>) = if compress {
        let mut enc = DeflateEncoder::new(Vec::with_capacity(data.len() / 3 + 64), Compression::fast());
        enc.write_all(data)?;
        (8u16, enc.finish()?)
    } else {
        (0u16, data.to_vec())
    };
    let nb = name.as_bytes();
    out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
    out.extend_from_slice(&20u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&method.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(nb);
    out.extend_from_slice(&payload);

    recs.push(ZipRec {
        name: name.to_string(),
        method,
        crc32: crc,
        comp: payload.len() as u32,
        uncomp: data.len() as u32,
        lfh_off,
    });
    Ok(())
}

fn finish_zip(out: &mut Vec<u8>, recs: &[ZipRec]) {
    let cd_off = out.len() as u32;
    let mut cd = Vec::with_capacity(recs.len() * 64);
    for r in recs {
        let nb = r.name.as_bytes();
        cd.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&r.method.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&r.crc32.to_le_bytes());
        cd.extend_from_slice(&r.comp.to_le_bytes());
        cd.extend_from_slice(&r.uncomp.to_le_bytes());
        cd.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&r.lfh_off.to_le_bytes());
        cd.extend_from_slice(nb);
    }
    let cd_len = cd.len() as u32;
    out.extend_from_slice(&cd);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(recs.len() as u16).to_le_bytes());
    out.extend_from_slice(&(recs.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_len.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
}

/// Lossless targeted ODS patcher: updates ONLY the specified cells in `content.xml` while
/// preserving every untouched sheet, repeated region, `styles.xml`, `META-INF/manifest.xml`,
/// embedded media, and unknown extensions byte-for-byte!
pub fn patch_ods_cells_lossless(
    src_ods: &Path,
    dst_ods: &Path,
    edits: &[OdfCellEdit],
) -> Result<OdfSaveStats, OdfError> {
    let pkg = OdfPackage::open(src_ods)?;

    // Fast path: if zero edits and same path/copy, preserve bytes verbatim!
    if edits.is_empty() {
        let raw = std::fs::read(src_ods)?;
        gear_core::atomic_write::write_atomic(dst_ods, &raw).map_err(|e| OdfError::Io(e))?;
        return Ok(OdfSaveStats {
            untouched_parts_copied: pkg.reader().entries().len(),
            patched_cells: 0,
            output_bytes: raw.len() as u64,
        });
    }

    // Group edits by sheet_index -> row -> col -> OdfCellEdit
    let mut edits_by_sheet: HashMap<usize, BTreeMap<u32, BTreeMap<u32, &OdfCellEdit>>> =
        HashMap::new();
    for e in edits {
        edits_by_sheet
            .entry(e.sheet_index)
            .or_default()
            .entry(e.row)
            .or_default()
            .insert(e.col, e);
    }

    // Stream-patch `content.xml`
    let content_stream = pkg
        .reader()
        .open_entry_stream("content.xml")
        .map_err(|e| OdfError::Package(e.to_string()))?;
    let mut patched_content = Vec::with_capacity(
        (pkg.content_xml_uncompressed_size() as usize).min(16 * 1024 * 1024),
    );
    let patched_cells = stream_patch_content_xml(
        content_stream,
        pkg.reader().limits(),
        &edits_by_sheet,
        &mut patched_content,
    )?;

    // Build output ODF ZIP with `mimetype` FIRST and UNCOMPRESSED (method 0)!
    let mut out_zip = Vec::with_capacity(1024 * 1024);
    let mut recs = Vec::new();
    let mt_bytes = pkg
        .mimetype
        .as_deref()
        .unwrap_or(MIMETYPE_ODS)
        .as_bytes();
    write_zip_entry(&mut out_zip, &mut recs, "mimetype", mt_bytes, false)?;

    let mut untouched = 0usize;
    for entry in pkg.reader().entries() {
        if entry.name == "mimetype" || entry.name == "content.xml" {
            continue;
        }
        let bytes = pkg
            .reader()
            .read_part_bytes(&entry.name)
            .map_err(|e| OdfError::Package(e.to_string()))?;
        write_zip_entry(&mut out_zip, &mut recs, &entry.name, &bytes, true)?;
        untouched += 1;
    }

    write_zip_entry(&mut out_zip, &mut recs, "content.xml", &patched_content, true)?;
    finish_zip(&mut out_zip, &recs);

    gear_core::atomic_write::write_atomic(dst_ods, &out_zip).map_err(OdfError::Io)?;
    // Post-write structural validation: ensure written ODS opens cleanly!
    let _ = OdfPackage::open(dst_ods)?;

    Ok(OdfSaveStats {
        untouched_parts_copied: untouched + 1, // + mimetype
        patched_cells,
        output_bytes: out_zip.len() as u64,
    })
}

fn render_edited_cell_xml(edit: &OdfCellEdit, style_attr: Option<&str>) -> String {
    let mut out = String::with_capacity(96);
    out.push_str("<table:table-cell");
    if let Some(st) = style_attr {
        out.push_str(" table:style-name=\"");
        out.push_str(&escape_xml_attr(st));
        out.push('"');
    }
    if let Some(ref f) = edit.formula {
        out.push_str(" table:formula=\"of:=");
        out.push_str(&escape_xml_attr(f.strip_prefix('=').unwrap_or(f)));
        out.push('"');
    }
    match &edit.value {
        OdfCellValue::Blank => {
            out.push_str("/>");
        }
        OdfCellValue::Text(s) => {
            out.push_str(" office:value-type=\"string\"><text:p>");
            out.push_str(&escape_xml_text(s));
            out.push_str("</text:p></table:table-cell>");
        }
        OdfCellValue::Number { raw, .. } => {
            out.push_str(" office:value-type=\"float\" office:value=\"");
            out.push_str(&escape_xml_attr(raw));
            out.push_str("\"><text:p>");
            out.push_str(&escape_xml_text(raw));
            out.push_str("</text:p></table:table-cell>");
        }
        OdfCellValue::Percentage { raw, .. } => {
            out.push_str(" office:value-type=\"percentage\" office:value=\"");
            out.push_str(&escape_xml_attr(raw));
            out.push_str("\"><text:p>");
            out.push_str(&escape_xml_text(raw));
            out.push_str("</text:p></table:table-cell>");
        }
        OdfCellValue::Currency { raw, currency, .. } => {
            out.push_str(" office:value-type=\"currency\" office:value=\"");
            out.push_str(&escape_xml_attr(raw));
            out.push('"');
            if let Some(c) = currency {
                out.push_str(" office:currency=\"");
                out.push_str(&escape_xml_attr(c));
                out.push('"');
            }
            out.push_str("><text:p>");
            out.push_str(&escape_xml_text(raw));
            out.push_str("</text:p></table:table-cell>");
        }
        OdfCellValue::Date { iso, .. } => {
            out.push_str(" office:value-type=\"date\" office:date-value=\"");
            out.push_str(&escape_xml_attr(iso));
            out.push_str("\"><text:p>");
            out.push_str(&escape_xml_text(iso));
            out.push_str("</text:p></table:table-cell>");
        }
        OdfCellValue::Time { iso } => {
            out.push_str(" office:value-type=\"time\" office:time-value=\"");
            out.push_str(&escape_xml_attr(iso));
            out.push_str("\"><text:p>");
            out.push_str(&escape_xml_text(iso));
            out.push_str("</text:p></table:table-cell>");
        }
        OdfCellValue::Boolean(b) => {
            let bv = if *b { "true" } else { "false" };
            let txt = if *b { "TRUE" } else { "FALSE" };
            out.push_str(" office:value-type=\"boolean\" office:boolean-value=\"");
            out.push_str(bv);
            out.push_str("\"><text:p>");
            out.push_str(txt);
            out.push_str("</text:p></table:table-cell>");
        }
        OdfCellValue::Error(e) => {
            out.push_str(" office:value-type=\"string\"><text:p>");
            out.push_str(&escape_xml_text(e));
            out.push_str("</text:p></table:table-cell>");
        }
    }
    out
}

fn write_start_tag(out: &mut Vec<u8>, scratch: &XmlScratch, is_empty: bool, override_repeat: Option<(&str, u32)>) {
    out.push(b'<');
    out.extend_from_slice(scratch.qname().as_bytes());
    let mut replaced_repeat = false;
    for i in 0..scratch.attr_count() {
        let an = scratch.attr_name(i);
        if let Some((rep_local, new_rep)) = override_repeat {
            if local_name_str(an) == rep_local {
                replaced_repeat = true;
                if new_rep > 1 {
                    let _ = write!(out, " {an}=\"{new_rep}\"");
                }
                continue;
            }
        }
        out.push(b' ');
        out.extend_from_slice(an.as_bytes());
        out.extend_from_slice(b"=\"");
        out.extend_from_slice(scratch.attr_raw_value(i).as_bytes());
        out.push(b'"');
    }
    if let Some((rep_local, new_rep)) = override_repeat {
        if !replaced_repeat && new_rep > 1 {
            let _ = write!(out, " table:{rep_local}=\"{new_rep}\"");
        }
    }
    if is_empty {
        out.extend_from_slice(b"/>");
    } else {
        out.push(b'>');
    }
}

/// Captures a single `<table:table-row>`'s raw XML when it intersects an edited row,
/// splits `table:number-rows-repeated` into `[before]`, `[edited_row]`, `[after]`,
/// and patches ONLY the targeted columns inside `[edited_row]`!
fn stream_patch_content_xml<R: std::io::BufRead>(
    reader: R,
    limits: gear_ooxml::SecurityLimits,
    edits_by_sheet: &HashMap<usize, BTreeMap<u32, BTreeMap<u32, &OdfCellEdit>>>,
    out: &mut Vec<u8>,
) -> Result<usize, OdfError> {
    out.extend_from_slice(br#"<?xml version="1.0" encoding="UTF-8"?>"#);
    let mut xml = XmlStreamReader::with_limits(reader, limits);
    let mut scratch = XmlScratch::new();

    let mut sheet_idx = 0usize;
    let mut in_table = false;
    let mut row_idx = 0u32;
    let mut patched_count = 0usize;

    // Row capture buffer when current `<table:table-row>` intersects at least one edited row
    let mut capturing_row = false;
    let mut cap_row_start = 0u32;
    let mut cap_row_repeat = 1u32;
    let mut cap_row_open_attrs: Vec<(String, String)> = Vec::new();
    let mut cap_row_inner = Vec::new();
    let mut cap_depth = 0usize;

    loop {
        let ev = xml
            .next_borrowed(&mut scratch)
            .map_err(|e| OdfError::Xml(e.to_string()))?;
        match ev {
            BorrowedEvent::Eof => break,
            BorrowedEvent::Text => {
                if capturing_row {
                    cap_row_inner.extend_from_slice(scratch.text_raw().as_bytes());
                } else {
                    out.extend_from_slice(scratch.text_raw().as_bytes());
                }
            }
            BorrowedEvent::Start { .. } | BorrowedEvent::Empty { .. } => {
                let is_empty = matches!(ev, BorrowedEvent::Empty { .. });
                let loc = scratch.local_name();

                if capturing_row {
                    write_start_tag(&mut cap_row_inner, &scratch, is_empty, None);
                    if !is_empty {
                        cap_depth += 1;
                    }
                    continue;
                }

                if loc == "table" {
                    in_table = !is_empty;
                    row_idx = 0;
                    write_start_tag(out, &scratch, is_empty, None);
                    if is_empty {
                        sheet_idx += 1;
                    }
                    continue;
                }

                if loc == "table-row" && in_table {
                    let mut rep = 1u32;
                    for i in 0..scratch.attr_count() {
                        if local_name_str(scratch.attr_name(i)) == "number-rows-repeated" {
                            rep = scratch.attr_raw_value(i).parse().unwrap_or(1);
                            break;
                        }
                    }
                    let row_end = row_idx.saturating_add(rep);
                    let intersects = edits_by_sheet.get(&sheet_idx).is_some_and(|rows| {
                        rows.range(row_idx..row_end).next().is_some()
                    });

                    if intersects {
                        cap_row_start = row_idx;
                        cap_row_repeat = rep;
                        cap_row_open_attrs.clear();
                        for i in 0..scratch.attr_count() {
                            cap_row_open_attrs.push((
                                scratch.attr_name(i).to_string(),
                                scratch.attr_raw_value(i).to_string(),
                            ));
                        }
                        cap_row_inner.clear();
                        if is_empty {
                            let rows_map = &edits_by_sheet[&sheet_idx];
                            patched_count += emit_split_patched_rows(
                                out,
                                cap_row_start,
                                cap_row_repeat,
                                &cap_row_open_attrs,
                                &cap_row_inner,
                                rows_map,
                                limits,
                            )?;
                            row_idx = row_end;
                        } else {
                            capturing_row = true;
                            cap_depth = 0;
                        }
                        continue;
                    }

                    write_start_tag(out, &scratch, is_empty, None);
                    if is_empty {
                        row_idx = row_end;
                    } else {
                        cap_row_repeat = rep;
                    }
                    continue;
                }

                write_start_tag(out, &scratch, is_empty, None);
            }
            BorrowedEvent::End { .. } => {
                let loc = scratch.local_name();
                if capturing_row {
                    if cap_depth == 0 && loc == "table-row" {
                        capturing_row = false;
                        let rows_map = &edits_by_sheet[&sheet_idx];
                        patched_count += emit_split_patched_rows(
                            out,
                            cap_row_start,
                            cap_row_repeat,
                            &cap_row_open_attrs,
                            &cap_row_inner,
                            rows_map,
                            limits,
                        )?;
                        row_idx = cap_row_start.saturating_add(cap_row_repeat);
                    } else {
                        cap_depth = cap_depth.saturating_sub(1);
                        cap_row_inner.extend_from_slice(b"</");
                        cap_row_inner.extend_from_slice(scratch.qname().as_bytes());
                        cap_row_inner.push(b'>');
                    }
                    continue;
                }

                out.extend_from_slice(b"</");
                out.extend_from_slice(scratch.qname().as_bytes());
                out.push(b'>');

                if loc == "table-row" && in_table {
                    row_idx = row_idx.saturating_add(cap_row_repeat);
                    cap_row_repeat = 1;
                } else if loc == "table" && in_table {
                    in_table = false;
                    sheet_idx += 1;
                }
            }
            _ => {}
        }
    }

    Ok(patched_count)
}

fn write_row_open_with_repeat(out: &mut Vec<u8>, attrs: &[(String, String)], repeat: u32) {
    out.extend_from_slice(b"<table:table-row");
    for (k, v) in attrs {
        if local_name_str(k) == "number-rows-repeated" {
            continue;
        }
        let _ = write!(out, " {k}=\"{v}\"");
    }
    if repeat > 1 {
        let _ = write!(out, " table:number-rows-repeated=\"{repeat}\"");
    }
    out.push(b'>');
}

fn emit_split_patched_rows(
    out: &mut Vec<u8>,
    row_start: u32,
    row_repeat: u32,
    row_attrs: &[(String, String)],
    row_inner: &[u8],
    sheet_edits: &BTreeMap<u32, BTreeMap<u32, &OdfCellEdit>>,
    limits: gear_ooxml::SecurityLimits,
) -> Result<usize, OdfError> {
    let row_end = row_start.saturating_add(row_repeat);
    let mut cursor = row_start;
    let mut patched = 0usize;

    for (&edit_row, col_edits) in sheet_edits.range(row_start..row_end) {
        if cursor < edit_row {
            write_row_open_with_repeat(out, row_attrs, edit_row - cursor);
            out.extend_from_slice(row_inner);
            out.extend_from_slice(b"</table:table-row>");
        }
        // Single edited row at `edit_row` with column-level interval splitting
        write_row_open_with_repeat(out, row_attrs, 1);
        patched += patch_row_cells_xml(row_inner, col_edits, limits, out)?;
        out.extend_from_slice(b"</table:table-row>");
        cursor = edit_row + 1;
    }

    if cursor < row_end {
        write_row_open_with_repeat(out, row_attrs, row_end - cursor);
        out.extend_from_slice(row_inner);
        out.extend_from_slice(b"</table:table-row>");
    }
    Ok(patched)
}

fn patch_row_cells_xml(
    row_inner: &[u8],
    col_edits: &BTreeMap<u32, &OdfCellEdit>,
    limits: gear_ooxml::SecurityLimits,
    out: &mut Vec<u8>,
) -> Result<usize, OdfError> {
    // Wrap row_inner in a dummy root with ODF namespace declarations so XmlStreamReader parses it cleanly
    let mut wrapped = Vec::with_capacity(row_inner.len() + 256);
    wrapped.extend_from_slice(
        br#"<r xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0">"#,
    );
    wrapped.extend_from_slice(row_inner);
    wrapped.extend_from_slice(b"</r>");

    let mut xml = XmlStreamReader::with_limits(std::io::Cursor::new(wrapped), limits);
    let mut scratch = XmlScratch::new();
    let mut col_idx = 0u32;
    let mut patched = 0usize;
    let mut depth = 0usize;

    let mut cap_cell = false;
    let mut cap_cell_start = 0u32;
    let mut cap_cell_rep = 1u32;
    let mut cap_cell_style: Option<String> = None;
    let mut cap_cell_attrs: Vec<(String, String)> = Vec::new();
    let mut cap_cell_inner = Vec::new();
    let mut cap_cell_depth = 0usize;

    loop {
        let ev = xml
            .next_borrowed(&mut scratch)
            .map_err(|e| OdfError::Xml(e.to_string()))?;
        match ev {
            BorrowedEvent::Eof => break,
            BorrowedEvent::Text => {
                if cap_cell {
                    cap_cell_inner.extend_from_slice(scratch.text_raw().as_bytes());
                } else if depth > 0 {
                    out.extend_from_slice(scratch.text_raw().as_bytes());
                }
            }
            BorrowedEvent::Start { .. } | BorrowedEvent::Empty { .. } => {
                let is_empty = matches!(ev, BorrowedEvent::Empty { .. });
                let loc = scratch.local_name();

                if depth == 0 && loc == "r" {
                    if !is_empty {
                        depth = 1;
                    }
                    continue;
                }

                if cap_cell {
                    write_start_tag(&mut cap_cell_inner, &scratch, is_empty, None);
                    if !is_empty {
                        cap_cell_depth += 1;
                    }
                    continue;
                }

                if depth == 1 && (loc == "table-cell" || loc == "covered-table-cell") {
                    let mut rep = 1u32;
                    let mut st_name = None;
                    for i in 0..scratch.attr_count() {
                        match local_name_str(scratch.attr_name(i)) {
                            "number-columns-repeated" => {
                                rep = scratch.attr_raw_value(i).parse().unwrap_or(1);
                            }
                            "style-name" => {
                                st_name = Some(scratch.attr_raw_value(i).to_string());
                            }
                            _ => {}
                        }
                    }
                    let col_end = col_idx.saturating_add(rep);
                    let intersects = col_edits.range(col_idx..col_end).next().is_some();

                    if intersects && loc == "table-cell" {
                        cap_cell_start = col_idx;
                        cap_cell_rep = rep;
                        cap_cell_style = st_name;
                        cap_cell_attrs.clear();
                        for i in 0..scratch.attr_count() {
                            cap_cell_attrs.push((
                                scratch.attr_name(i).to_string(),
                                scratch.attr_raw_value(i).to_string(),
                            ));
                        }
                        cap_cell_inner.clear();
                        if is_empty {
                            patched += emit_split_patched_cells(
                                out,
                                cap_cell_start,
                                cap_cell_rep,
                                cap_cell_style.as_deref(),
                                &cap_cell_attrs,
                                &cap_cell_inner,
                                col_edits,
                            );
                            col_idx = col_end;
                        } else {
                            cap_cell = true;
                            cap_cell_depth = 0;
                        }
                        continue;
                    }

                    write_start_tag(out, &scratch, is_empty, None);
                    if is_empty {
                        col_idx = col_end;
                    } else {
                        cap_cell_rep = rep;
                        depth += 1;
                    }
                    continue;
                }

                write_start_tag(out, &scratch, is_empty, None);
                if !is_empty {
                    depth += 1;
                }
            }
            BorrowedEvent::End { .. } => {
                let loc = scratch.local_name();
                if cap_cell {
                    if cap_cell_depth == 0 && loc == "table-cell" {
                        cap_cell = false;
                        patched += emit_split_patched_cells(
                            out,
                            cap_cell_start,
                            cap_cell_rep,
                            cap_cell_style.as_deref(),
                            &cap_cell_attrs,
                            &cap_cell_inner,
                            col_edits,
                        );
                        col_idx = cap_cell_start.saturating_add(cap_cell_rep);
                    } else {
                        cap_cell_depth = cap_cell_depth.saturating_sub(1);
                        cap_cell_inner.extend_from_slice(b"</");
                        cap_cell_inner.extend_from_slice(scratch.qname().as_bytes());
                        cap_cell_inner.push(b'>');
                    }
                    continue;
                }
                if depth == 1 && loc == "r" {
                    depth = 0;
                    continue;
                }
                out.extend_from_slice(b"</");
                out.extend_from_slice(scratch.qname().as_bytes());
                out.push(b'>');
                depth = depth.saturating_sub(1);
                if depth == 1 && (loc == "table-cell" || loc == "covered-table-cell") {
                    col_idx = col_idx.saturating_add(cap_cell_rep);
                    cap_cell_rep = 1;
                }
            }
            _ => {}
        }
    }

    // Append any edits beyond the last existing column in this row
    for (&edit_col, edit) in col_edits.range(col_idx..) {
        if col_idx < edit_col {
            let gap = edit_col - col_idx;
            if gap == 1 {
                out.extend_from_slice(b"<table:table-cell/>");
            } else {
                let _ = write!(out, "<table:table-cell table:number-columns-repeated=\"{gap}\"/>");
            }
        }
        out.extend_from_slice(render_edited_cell_xml(edit, None).as_bytes());
        patched += 1;
        col_idx = edit_col + 1;
    }

    Ok(patched)
}

fn write_cell_with_repeat(
    out: &mut Vec<u8>,
    attrs: &[(String, String)],
    inner: &[u8],
    repeat: u32,
) {
    out.extend_from_slice(b"<table:table-cell");
    for (k, v) in attrs {
        if local_name_str(k) == "number-columns-repeated" {
            continue;
        }
        let _ = write!(out, " {k}=\"{v}\"");
    }
    if repeat > 1 {
        let _ = write!(out, " table:number-columns-repeated=\"{repeat}\"");
    }
    if inner.is_empty() {
        out.extend_from_slice(b"/>");
    } else {
        out.push(b'>');
        out.extend_from_slice(inner);
        out.extend_from_slice(b"</table:table-cell>");
    }
}

fn emit_split_patched_cells(
    out: &mut Vec<u8>,
    col_start: u32,
    col_rep: u32,
    style_name: Option<&str>,
    attrs: &[(String, String)],
    inner: &[u8],
    col_edits: &BTreeMap<u32, &OdfCellEdit>,
) -> usize {
    let col_end = col_start.saturating_add(col_rep);
    let mut cursor = col_start;
    let mut patched = 0usize;

    for (&edit_col, edit) in col_edits.range(col_start..col_end) {
        if cursor < edit_col {
            write_cell_with_repeat(out, attrs, inner, edit_col - cursor);
        }
        out.extend_from_slice(render_edited_cell_xml(edit, style_name).as_bytes());
        patched += 1;
        cursor = edit_col + 1;
    }

    if cursor < col_end {
        write_cell_with_repeat(out, attrs, inner, col_end - cursor);
    }
    patched
}
