// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice contributors.
//! Streaming, Zero-DOM OpenDocument Spreadsheet (`.ods`) -> `.xlsx` Converter.
//!
//! Powered by `gear_ooxml::PackageReader` + `gear_ooxml::XmlStreamReader::next_borrowed`:
//! - NEVER decompresses a 70+ MB `content.xml` into RAM as a `String`.
//! - NEVER builds a 500+ MB `roxmltree` DOM tree.
//! - Deduplicates cell text into `xl/sharedStrings.xml` (cutting Sheet XML size 4x-8x).
//! - Streams each worksheet directly into a DEFLATE-compressed `.xlsx` file on disk so
//!   `GearWorkbook` can open it lazily per-sheet with bounded RAM and instant sheet switching!

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufWriter, Seek, Write};
use std::path::Path;

use flate2::Compression;
use flate2::write::DeflateEncoder;
use gear_ooxml::{
    BorrowedEvent, PackageReader, XmlScratch, XmlStreamReader, escape_xml_attr, escape_xml_text,
    unescape_xml_entities_into,
};
use ibis_formats::Error;

const LFH_SIG: u32 = 0x0403_4b50;
const CD_SIG: u32 = 0x0201_4b50;
const EOCD_SIG: u32 = 0x0605_4b50;

struct ZipEntryMeta {
    name: String,
    crc32: u32,
    comp: u32,
    uncomp: u32,
    lfh_off: u32,
}

struct StreamingZipOut {
    file: BufWriter<File>,
    entries: Vec<ZipEntryMeta>,
}

impl StreamingZipOut {
    fn create(path: &Path) -> Result<Self, Error> {
        let f = File::create(path).map_err(|e| Error::new(e.to_string()))?;
        Ok(Self {
            file: BufWriter::with_capacity(256 * 1024, f),
            entries: Vec::new(),
        })
    }

    fn write_entry_bytes(&mut self, name: &str, data: &[u8]) -> Result<(), Error> {
        self.file.flush().map_err(|e| Error::new(e.to_string()))?;
        let lfh_off = self
            .file
            .stream_position()
            .map_err(|e| Error::new(e.to_string()))? as u32;
        let crc = crc32_ieee(data);
        let mut enc = DeflateEncoder::new(Vec::with_capacity(data.len() / 3 + 64), Compression::fast());
        enc.write_all(data).map_err(|e| Error::new(e.to_string()))?;
        let comp = enc.finish().map_err(|e| Error::new(e.to_string()))?;
        let nb = name.as_bytes();

        self.file.write_all(&LFH_SIG.to_le_bytes()).map_err(|e| Error::new(e.to_string()))?;
        self.file.write_all(&20u16.to_le_bytes()).map_err(|e| Error::new(e.to_string()))?;
        self.file.write_all(&0u16.to_le_bytes()).map_err(|e| Error::new(e.to_string()))?;
        self.file.write_all(&8u16.to_le_bytes()).map_err(|e| Error::new(e.to_string()))?;
        self.file.write_all(&0u16.to_le_bytes()).map_err(|e| Error::new(e.to_string()))?;
        self.file.write_all(&0u16.to_le_bytes()).map_err(|e| Error::new(e.to_string()))?;
        self.file.write_all(&crc.to_le_bytes()).map_err(|e| Error::new(e.to_string()))?;
        self.file.write_all(&(comp.len() as u32).to_le_bytes()).map_err(|e| Error::new(e.to_string()))?;
        self.file.write_all(&(data.len() as u32).to_le_bytes()).map_err(|e| Error::new(e.to_string()))?;
        self.file.write_all(&(nb.len() as u16).to_le_bytes()).map_err(|e| Error::new(e.to_string()))?;
        self.file.write_all(&0u16.to_le_bytes()).map_err(|e| Error::new(e.to_string()))?;
        self.file.write_all(nb).map_err(|e| Error::new(e.to_string()))?;
        self.file.write_all(&comp).map_err(|e| Error::new(e.to_string()))?;

        self.entries.push(ZipEntryMeta {
            name: name.to_string(),
            crc32: crc,
            comp: comp.len() as u32,
            uncomp: data.len() as u32,
            lfh_off,
        });
        Ok(())
    }

    fn finish(mut self) -> Result<(), Error> {
        self.file.flush().map_err(|e| Error::new(e.to_string()))?;
        let cd_off = self
            .file
            .stream_position()
            .map_err(|e| Error::new(e.to_string()))? as u32;
        let mut cd_size = 0u32;
        for e in &self.entries {
            let nb = e.name.as_bytes();
            self.file.write_all(&CD_SIG.to_le_bytes()).map_err(|err| Error::new(err.to_string()))?;
            self.file.write_all(&20u16.to_le_bytes()).map_err(|err| Error::new(err.to_string()))?;
            self.file.write_all(&20u16.to_le_bytes()).map_err(|err| Error::new(err.to_string()))?;
            self.file.write_all(&0u16.to_le_bytes()).map_err(|err| Error::new(err.to_string()))?;
            self.file.write_all(&8u16.to_le_bytes()).map_err(|err| Error::new(err.to_string()))?;
            self.file.write_all(&0u16.to_le_bytes()).map_err(|err| Error::new(err.to_string()))?;
            self.file.write_all(&0u16.to_le_bytes()).map_err(|err| Error::new(err.to_string()))?;
            self.file.write_all(&e.crc32.to_le_bytes()).map_err(|err| Error::new(err.to_string()))?;
            self.file.write_all(&e.comp.to_le_bytes()).map_err(|err| Error::new(err.to_string()))?;
            self.file.write_all(&e.uncomp.to_le_bytes()).map_err(|err| Error::new(err.to_string()))?;
            self.file.write_all(&(nb.len() as u16).to_le_bytes()).map_err(|err| Error::new(err.to_string()))?;
            self.file.write_all(&0u16.to_le_bytes()).map_err(|err| Error::new(err.to_string()))?;
            self.file.write_all(&0u16.to_le_bytes()).map_err(|err| Error::new(err.to_string()))?;
            self.file.write_all(&0u16.to_le_bytes()).map_err(|err| Error::new(err.to_string()))?;
            self.file.write_all(&0u16.to_le_bytes()).map_err(|err| Error::new(err.to_string()))?;
            self.file.write_all(&0u32.to_le_bytes()).map_err(|err| Error::new(err.to_string()))?;
            self.file.write_all(&e.lfh_off.to_le_bytes()).map_err(|err| Error::new(err.to_string()))?;
            self.file.write_all(nb).map_err(|err| Error::new(err.to_string()))?;
            cd_size += 46 + nb.len() as u32;
        }
        let cnt = self.entries.len() as u16;
        self.file.write_all(&EOCD_SIG.to_le_bytes()).map_err(|err| Error::new(err.to_string()))?;
        self.file.write_all(&0u16.to_le_bytes()).map_err(|err| Error::new(err.to_string()))?;
        self.file.write_all(&0u16.to_le_bytes()).map_err(|err| Error::new(err.to_string()))?;
        self.file.write_all(&cnt.to_le_bytes()).map_err(|err| Error::new(err.to_string()))?;
        self.file.write_all(&cnt.to_le_bytes()).map_err(|err| Error::new(err.to_string()))?;
        self.file.write_all(&cd_size.to_le_bytes()).map_err(|err| Error::new(err.to_string()))?;
        self.file.write_all(&cd_off.to_le_bytes()).map_err(|err| Error::new(err.to_string()))?;
        self.file.write_all(&0u16.to_le_bytes()).map_err(|err| Error::new(err.to_string()))?;
        self.file.flush().map_err(|err| Error::new(err.to_string()))?;
        Ok(())
    }
}

/// Fast table-driven IEEE 802.3 CRC32 (no extra crate dependency needed in `ibis-odf`).
fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn col_letters(mut n: u32, out: &mut String) {
    out.clear();
    let mut buf = [0u8; 4];
    let mut len = 0usize;
    loop {
        buf[len] = b'A' + (n % 26) as u8;
        len += 1;
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    for i in (0..len).rev() {
        out.push(buf[i] as char);
    }
}

/// Converts ISO-8601 `YYYY-MM-DD` (with optional `THH:MM:SS`) to Excel 1900 date serial.
fn iso_date_to_excel_serial(s: &str) -> Option<f64> {
    let (date_part, time_part) = match s.split_once('T') {
        Some((d, t)) => (d, Some(t)),
        None => (s, None),
    };
    let mut parts = date_part.split('-');
    let y: i32 = parts.next()?.parse().ok()?;
    let m: i32 = parts.next()?.parse().ok()?;
    let d: i32 = parts.next()?.parse().ok()?;
    let y_c = (y - if m <= 2 { 1 } else { 0 }) as i64;
    let era = if y_c >= 0 { y_c } else { y_c - 399 } / 400;
    let yoe = (y_c - era * 400) as u64;
    let m_u = m as u64;
    let doy = (153 * (if m_u > 2 { m_u - 3 } else { m_u + 9 }) + 2) / 5;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let unix_days = era * 146_097 + (doe as i64) - 719_468 + (d as i64 - 1);
    let mut serial = (unix_days + 25_569) as f64;
    if serial <= 60.0 {
        serial -= 1.0;
    }
    if let Some(tp) = time_part {
        let mut tp_it = tp.split(':');
        let hh: f64 = tp_it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
        let mm: f64 = tp_it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
        let ss: f64 = tp_it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
        serial += (hh * 3600.0 + mm * 60.0 + ss) / 86_400.0;
    }
    Some(serial)
}

fn clean_ods_formula(raw: &str) -> String {
    let s = raw
        .strip_prefix("of:=")
        .or_else(|| raw.strip_prefix("oooc:="))
        .or_else(|| raw.strip_prefix('='))
        .unwrap_or(raw);
    // Quote-aware OpenFormula `[.A1:.B2]` -> `A1:B2` and `;` -> `,` (NEVER mutates string literals!)
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    let mut in_string = false;
    while let Some(ch) = chars.next() {
        if ch == '"' {
            out.push(ch);
            if in_string && chars.peek() == Some(&'"') {
                // Escaped double quote inside string literal
                out.push(chars.next().unwrap());
            } else {
                in_string = !in_string;
            }
        } else if in_string {
            out.push(ch);
        } else if ch == '[' {
            let mut inner = String::new();
            for c2 in chars.by_ref() {
                if c2 == ']' {
                    break;
                }
                inner.push(c2);
            }
            let cleaned = inner.replace(".$", "$").replace(":.$", ":$").replace(":.", ":");
            let cleaned = cleaned.strip_prefix('.').unwrap_or(&cleaned);
            out.push_str(cleaned);
        } else if ch == ';' {
            out.push(',');
        } else {
            out.push(ch);
        }
    }
    out
}

/// Checks if `path` is a large `.ods` file whose `content.xml` exceeds `min_uncompressed_bytes`
/// (e.g. `4 MiB`), so we should route it through the zero-DOM streaming converter!
pub fn is_large_ods_file(path: &Path, min_uncompressed_bytes: u64) -> bool {
    let is_ods_ext = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("ods") || e.eq_ignore_ascii_case("ots"));
    if !is_ods_ext {
        return false;
    }
    let Ok(pkg) = PackageReader::open(path) else {
        return false;
    };
    pkg.entry("content.xml")
        .is_some_and(|e| e.uncompressed_size >= min_uncompressed_bytes)
}

/// Streams an `.ods` file directly into a compact `.xlsx` file on disk using `gear-ooxml`
/// (`XmlStreamReader::next_borrowed`) with deduplicated `xl/sharedStrings.xml` and ZERO DOM!
pub fn stream_ods_file_to_xlsx(ods_path: &Path, output_xlsx: &Path) -> Result<usize, Error> {
    let pkg = PackageReader::open(ods_path).map_err(|e| Error::new(e.to_string()))?;
    let stream = pkg
        .open_entry_stream("content.xml")
        .map_err(|e| Error::new(e.to_string()))?;

    let mut xml = XmlStreamReader::with_limits(stream, pkg.limits());
    let mut scratch = XmlScratch::new();
    let mut val_buf = String::with_capacity(128);
    let mut col_buf = String::with_capacity(4);

    let mut zip_out = StreamingZipOut::create(output_xlsx)?;

    // Deduplicated Shared Strings Table
    let mut ss_map: HashMap<String, u32> = HashMap::with_capacity(16_384);
    let mut ss_list: Vec<String> = Vec::with_capacity(16_384);
    let mut intern_ss = |s: &str| -> u32 {
        if let Some(&idx) = ss_map.get(s) {
            return idx;
        }
        let idx = ss_list.len() as u32;
        ss_map.insert(s.to_string(), idx);
        ss_list.push(s.to_string());
        idx
    };

    let mut sheet_metas: Vec<(String, bool)> = Vec::new(); // (name, hidden)
    let mut in_table = false;
    let mut cur_sheet_name = String::new();
    let mut cur_sheet_hidden = false;
    let mut sheet_buf: Vec<u8> = Vec::with_capacity(1024 * 1024);
    let mut merges: Vec<String> = Vec::new();

    let mut row_idx = 0u32;
    let mut row_repeat = 1u32;
    let mut in_row = false;
    let mut row_cells_buf: Vec<(u32, String)> = Vec::with_capacity(32);

    let mut col_idx = 0u32;
    let mut in_cell = false;
    let mut cell_repeat = 1u32;
    let mut cell_span_cols = 1u32;
    let mut cell_span_rows = 1u32;
    let mut cell_value_type = String::new();
    let mut cell_num_val = String::new();
    let mut cell_str_attr: Option<String> = None;
    let mut cell_date_attr: Option<String> = None;
    let mut cell_bool_attr: Option<String> = None;
    let mut cell_formula: Option<String> = None;
    let mut cell_text = String::with_capacity(64);
    let mut in_p = false;
    let mut p_count = 0usize;

    loop {
        let ev = xml
            .next_borrowed(&mut scratch)
            .map_err(|e| Error::new(e.to_string()))?;
        match ev {
            BorrowedEvent::Eof => break,
            BorrowedEvent::Start { .. } | BorrowedEvent::Empty { .. } => {
                let is_empty = matches!(ev, BorrowedEvent::Empty { .. });
                let loc = scratch.local_name();
                match loc {
                    "table" => {
                        in_table = true;
                        cur_sheet_name.clear();
                        cur_sheet_hidden = false;
                        row_idx = 0;
                        merges.clear();
                        for i in 0..scratch.attr_count() {
                            let an = gear_ooxml::local_name_str(scratch.attr_name(i));
                            if an == "name" {
                                cur_sheet_name = scratch
                                    .attr_value(i, &mut val_buf)
                                    .map_err(|e| Error::new(e.to_string()))?
                                    .to_string();
                            } else if an == "display" && scratch.attr_raw_value(i) == "false" {
                                cur_sheet_hidden = true;
                            }
                        }
                        if cur_sheet_name.is_empty() {
                            cur_sheet_name = format!("Sheet{}", sheet_metas.len() + 1);
                        }
                        sheet_buf.clear();
                        sheet_buf.extend_from_slice(
                            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetData>"#,
                        );
                        if is_empty {
                            sheet_buf.extend_from_slice(b"</sheetData></worksheet>");
                            let idx = sheet_metas.len() + 1;
                            zip_out.write_entry_bytes(
                                &format!("xl/worksheets/sheet{idx}.xml"),
                                &sheet_buf,
                            )?;
                            sheet_metas.push((std::mem::take(&mut cur_sheet_name), cur_sheet_hidden));
                            in_table = false;
                        }
                    }
                    "table-row" if in_table => {
                        row_repeat = 1;
                        for i in 0..scratch.attr_count() {
                            if gear_ooxml::local_name_str(scratch.attr_name(i)) == "number-rows-repeated" {
                                row_repeat = scratch.attr_raw_value(i).parse().unwrap_or(1);
                                break;
                            }
                        }
                        if is_empty {
                            row_idx = row_idx.saturating_add(row_repeat);
                        } else {
                            in_row = true;
                            col_idx = 0;
                            row_cells_buf.clear();
                        }
                    }
                    "covered-table-cell" if in_row => {
                        let mut rep = 1u32;
                        for i in 0..scratch.attr_count() {
                            if gear_ooxml::local_name_str(scratch.attr_name(i)) == "number-columns-repeated" {
                                rep = scratch.attr_raw_value(i).parse().unwrap_or(1);
                                break;
                            }
                        }
                        col_idx = col_idx.saturating_add(rep);
                    }
                    "table-cell" if in_row => {
                        cell_repeat = 1;
                        cell_span_cols = 1;
                        cell_span_rows = 1;
                        cell_value_type.clear();
                        cell_num_val.clear();
                        cell_str_attr = None;
                        cell_date_attr = None;
                        cell_bool_attr = None;
                        cell_formula = None;
                        cell_text.clear();
                        p_count = 0;

                        for i in 0..scratch.attr_count() {
                            let an = gear_ooxml::local_name_str(scratch.attr_name(i));
                            match an {
                                "number-columns-repeated" => {
                                    cell_repeat = scratch.attr_raw_value(i).parse().unwrap_or(1);
                                }
                                "number-columns-spanned" => {
                                    cell_span_cols = scratch.attr_raw_value(i).parse().unwrap_or(1);
                                }
                                "number-rows-spanned" => {
                                    cell_span_rows = scratch.attr_raw_value(i).parse().unwrap_or(1);
                                }
                                "value-type" => {
                                    cell_value_type.push_str(scratch.attr_raw_value(i));
                                }
                                "value" => {
                                    cell_num_val.push_str(scratch.attr_raw_value(i));
                                }
                                "string-value" => {
                                    cell_str_attr = Some(
                                        scratch
                                            .attr_value(i, &mut val_buf)
                                            .map_err(|e| Error::new(e.to_string()))?
                                            .to_string(),
                                    );
                                }
                                "date-value" => {
                                    cell_date_attr = Some(scratch.attr_raw_value(i).to_string());
                                }
                                "boolean-value" => {
                                    cell_bool_attr = Some(scratch.attr_raw_value(i).to_string());
                                }
                                "formula" => {
                                    cell_formula = Some(
                                        scratch
                                            .attr_value(i, &mut val_buf)
                                            .map_err(|e| Error::new(e.to_string()))?
                                            .to_string(),
                                    );
                                }
                                _ => {}
                            }
                        }

                        if is_empty {
                            // Empty `<table:table-cell .../>` — only emit if it has value/formula!
                            if !cell_value_type.is_empty() || cell_formula.is_some() {
                                let end_col = col_idx
                                    .checked_add(cell_repeat)
                                    .ok_or_else(|| Error::new("ODS column repeat overflow"))?;
                                if end_col > 16_384 {
                                    return Err(Error::new(format!(
                                        "ODS populated cell repeat ({cell_repeat} at col {col_idx}) exceeds 16,384-column limit"
                                    )));
                                }
                                emit_cell_to_row(
                                    col_idx,
                                    cell_repeat,
                                    &cell_value_type,
                                    &cell_num_val,
                                    cell_str_attr.as_deref(),
                                    cell_date_attr.as_deref(),
                                    cell_bool_attr.as_deref(),
                                    cell_formula.as_deref(),
                                    "",
                                    &mut intern_ss,
                                    &mut row_cells_buf,
                                );
                            }
                            col_idx = col_idx.saturating_add(cell_repeat);
                        } else {
                            in_cell = true;
                        }
                    }
                    "p" | "h" if in_cell => {
                        if p_count > 0 {
                            cell_text.push('\n');
                        }
                        p_count += 1;
                        if !is_empty {
                            in_p = true;
                        }
                    }
                    "s" if in_p => {
                        let mut cnt = 1usize;
                        for i in 0..scratch.attr_count() {
                            if gear_ooxml::local_name_str(scratch.attr_name(i)) == "c" {
                                cnt = scratch.attr_raw_value(i).parse().unwrap_or(1);
                                break;
                            }
                        }
                        if cell_text.len().saturating_add(cnt) > 32_767 {
                            return Err(Error::new(format!(
                                "ODS whitespace repeat ({cnt}) exceeds 32,767-character cell text limit"
                            )));
                        }
                        for _ in 0..cnt {
                            cell_text.push(' ');
                        }
                    }
                    "tab" if in_p => cell_text.push('\t'),
                    "line-break" if in_p => cell_text.push('\n'),
                    _ => {}
                }
            }
            BorrowedEvent::Text if in_p => {
                unescape_xml_entities_into(scratch.text_raw(), &mut cell_text)
                    .map_err(|e| Error::new(e.to_string()))?;
            }
            BorrowedEvent::End { .. } => {
                let loc = scratch.local_name();
                match loc {
                    "p" | "h" if in_p => in_p = false,
                    "table-cell" if in_cell => {
                        in_cell = false;
                        let has_content = !cell_value_type.is_empty()
                            || cell_formula.is_some()
                            || !cell_text.is_empty();
                        if has_content {
                            let end_col = col_idx
                                .checked_add(cell_repeat)
                                .ok_or_else(|| Error::new("ODS column repeat overflow"))?;
                            if end_col > 16_384 {
                                return Err(Error::new(format!(
                                    "ODS populated cell repeat ({cell_repeat} at col {col_idx}) exceeds 16,384-column limit"
                                )));
                            }
                            emit_cell_to_row(
                                col_idx,
                                cell_repeat,
                                &cell_value_type,
                                &cell_num_val,
                                cell_str_attr.as_deref(),
                                cell_date_attr.as_deref(),
                                cell_bool_attr.as_deref(),
                                cell_formula.as_deref(),
                                &cell_text,
                                &mut intern_ss,
                                &mut row_cells_buf,
                            );
                            if cell_span_cols > 1 || cell_span_rows > 1 {
                                let mut c1 = String::new();
                                let mut c2 = String::new();
                                col_letters(col_idx, &mut c1);
                                col_letters(col_idx + cell_span_cols - 1, &mut c2);
                                merges.push(format!(
                                    "{c1}{}:{c2}{}",
                                    row_idx + 1,
                                    row_idx + cell_span_rows
                                ));
                            }
                        }
                        col_idx = col_idx.saturating_add(cell_repeat);
                    }
                    "table-row" if in_row => {
                        in_row = false;
                        if !row_cells_buf.is_empty() {
                            let end_row = row_idx
                                .checked_add(row_repeat)
                                .ok_or_else(|| Error::new("ODS row repeat overflow"))?;
                            if end_row > 1_048_576 {
                                return Err(Error::new(format!(
                                    "ODS populated row repeat ({row_repeat} at row {row_idx}) exceeds 1,048,576-row limit"
                                )));
                            }
                            // Guard against pathological XML bomb expansion in XLSX fallback
                            const MAX_EXPANDED_CELLS_PER_ROW_REPEAT: u64 = 2_000_000;
                            let expanded = (row_repeat as u64).saturating_mul(row_cells_buf.len() as u64);
                            if expanded > MAX_EXPANDED_CELLS_PER_ROW_REPEAT {
                                return Err(Error::new(format!(
                                    "ODS populated row repeat ({row_repeat} x {} cells = {expanded}) exceeds safe streaming expansion limit; use native GearODF compressed storage",
                                    row_cells_buf.len()
                                )));
                            }
                            for k in 0..row_repeat {
                                let r1 = row_idx + k + 1;
                                let _ = write!(sheet_buf, "<row r=\"{r1}\">");
                                for (c_idx, body) in &row_cells_buf {
                                    col_letters(*c_idx, &mut col_buf);
                                    let _ = write!(sheet_buf, "<c r=\"{col_buf}{r1}\"{body}");
                                }
                                sheet_buf.extend_from_slice(b"</row>");
                            }
                        }
                        row_idx = row_idx.saturating_add(row_repeat);
                    }
                    "table" if in_table => {
                        in_table = false;
                        sheet_buf.extend_from_slice(b"</sheetData>");
                        if !merges.is_empty() {
                            let _ = write!(sheet_buf, "<mergeCells count=\"{}\">", merges.len());
                            for m in &merges {
                                let _ = write!(sheet_buf, "<mergeCell ref=\"{m}\"/>");
                            }
                            sheet_buf.extend_from_slice(b"</mergeCells>");
                        }
                        sheet_buf.extend_from_slice(b"</worksheet>");
                        let idx = sheet_metas.len() + 1;
                        zip_out.write_entry_bytes(
                            &format!("xl/worksheets/sheet{idx}.xml"),
                            &sheet_buf,
                        )?;
                        sheet_buf.clear();
                        sheet_metas.push((std::mem::take(&mut cur_sheet_name), cur_sheet_hidden));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    // Write deduplicated `xl/sharedStrings.xml`
    if !ss_list.is_empty() {
        let mut ss_xml = Vec::with_capacity(ss_list.len() * 24 + 256);
        let _ = write!(
            ss_xml,
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="{}" uniqueCount="{}">"#,
            ss_list.len(),
            ss_list.len()
        );
        for s in &ss_list {
            let _ = write!(
                ss_xml,
                "<si><t xml:space=\"preserve\">{}</t></si>",
                escape_xml_text(s)
            );
        }
        ss_xml.extend_from_slice(b"</sst>");
        zip_out.write_entry_bytes("xl/sharedStrings.xml", &ss_xml)?;
    }

    // Minimal valid styles.xml (index 0 = General, index 1 = yyyy-mm-dd)
    let styles_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="14" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/></cellXfs></styleSheet>"#;
    zip_out.write_entry_bytes("xl/styles.xml", styles_xml)?;

    // Write `[Content_Types].xml`, `_rels/.rels`, `xl/workbook.xml`, `xl/_rels/workbook.xml.rels`
    let mut ct = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>"#,
    );
    if !ss_list.is_empty() {
        ct.push_str(r#"<Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/>"#);
    }
    let mut wb = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets>"#,
    );
    let mut wb_rels = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
    );

    for (i, (name, hidden)) in sheet_metas.iter().enumerate() {
        let idx = i + 1;
        ct.push_str(&format!(
            r#"<Override PartName="/xl/worksheets/sheet{idx}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#
        ));
        let st = if *hidden { " state=\"hidden\"" } else { "" };
        wb.push_str(&format!(
            r#"<sheet name="{}" sheetId="{idx}"{st} r:id="rId{idx}"/>"#,
            escape_xml_attr(name)
        ));
        wb_rels.push_str(&format!(
            r#"<Relationship Id="rId{idx}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{idx}.xml"/>"#
        ));
    }
    let style_rid = sheet_metas.len() + 1;
    wb_rels.push_str(&format!(
        r#"<Relationship Id="rId{style_rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#
    ));
    if !ss_list.is_empty() {
        let ss_rid = sheet_metas.len() + 2;
        wb_rels.push_str(&format!(
            r#"<Relationship Id="rId{ss_rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/>"#
        ));
    }
    ct.push_str("</Types>");
    wb.push_str("</sheets></workbook>");
    wb_rels.push_str("</Relationships>");

    let root_rels = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;

    zip_out.write_entry_bytes("[Content_Types].xml", ct.as_bytes())?;
    zip_out.write_entry_bytes("_rels/.rels", root_rels)?;
    zip_out.write_entry_bytes("xl/workbook.xml", wb.as_bytes())?;
    zip_out.write_entry_bytes("xl/_rels/workbook.xml.rels", wb_rels.as_bytes())?;
    zip_out.finish()?;

    Ok(sheet_metas.len())
}

#[allow(clippy::too_many_arguments)]
fn emit_cell_to_row(
    start_col: u32,
    repeat: u32,
    value_type: &str,
    num_val: &str,
    str_attr: Option<&str>,
    date_attr: Option<&str>,
    bool_attr: Option<&str>,
    formula: Option<&str>,
    text_body: &str,
    intern_ss: &mut impl FnMut(&str) -> u32,
    out: &mut Vec<(u32, String)>,
) {
    let body = if let Some(f) = formula {
        let fx = escape_xml_text(&clean_ods_formula(f));
        match value_type {
            "string" => {
                let sv = str_attr.unwrap_or(text_body);
                format!(" t=\"str\"><f>{fx}</f><v>{}</v></c>", escape_xml_text(sv))
            }
            "boolean" => {
                let bv = if bool_attr == Some("true") { "1" } else { "0" };
                format!(" t=\"b\"><f>{fx}</f><v>{bv}</v></c>")
            }
            _ if !num_val.is_empty() => format!("><f>{fx}</f><v>{num_val}</v></c>"),
            _ => format!("><f>{fx}</f></c>"),
        }
    } else {
        match value_type {
            "float" | "percentage" | "currency" if !num_val.is_empty() => {
                format!("><v>{num_val}</v></c>")
            }
            "date" => {
                if let Some(ser) = date_attr.and_then(iso_date_to_excel_serial) {
                    format!(" s=\"1\"><v>{ser}</v></c>")
                } else if !text_body.is_empty() {
                    let idx = intern_ss(text_body);
                    format!(" t=\"s\"><v>{idx}</v></c>")
                } else {
                    return;
                }
            }
            "boolean" => {
                let bv = if bool_attr == Some("true") { "1" } else { "0" };
                format!(" t=\"b\"><v>{bv}</v></c>")
            }
            "string" => {
                let sv = str_attr.unwrap_or(text_body);
                let idx = intern_ss(sv);
                format!(" t=\"s\"><v>{idx}</v></c>")
            }
            _ if !text_body.is_empty() => {
                let idx = intern_ss(text_body);
                format!(" t=\"s\"><v>{idx}</v></c>")
            }
            _ => return,
        }
    };

    for k in 0..repeat {
        out.push((start_col + k, body.clone()));
    }
}
