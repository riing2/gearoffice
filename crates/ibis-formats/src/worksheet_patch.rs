// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice contributors.
//! GearSheet 2.2 — True Streaming Lossless OOXML Worksheet Patch Engine.
//!
//! Provenance: VERIFIED INDEPENDENT (authored from ECMA-376 Part 1 §18.3.1
//! SpreadsheetML specification using [`crate::xml_stream::XmlStreamReader`]).
//!
//! Replaces full worksheet XML regeneration with an event-level streaming XML
//! patcher: every untouched XML element (`<sheetPr>`, `<sheetViews>`, freeze panes,
//! `<cols>`, `<row>` height/hidden attributes, `<mergeCells>`, `<conditionalFormatting>`,
//! `<dataValidations>`, `<autoFilter>`, `<hyperlinks>`, `<pageMargins>`, `<pageSetup>`,
//! `<drawing>`, `<tableParts>`, `<sheetProtection>`, `<extLst>`, unknown namespaces,
//! comments, and untouched cells) is copied **byte-for-byte verbatim** through bounded buffers.

use std::collections::BTreeMap;
use std::io::{BufRead, Write};

use crate::Error;
use crate::xml_stream::{
    XmlEvent, XmlStreamReader, escape_xml_attr, escape_xml_text, local_name_str, tag_prefix_str,
};

/// Exact OOXML cell value types preserved without silent coercion (GearSheet 2.2 §18).
#[derive(Clone, Debug, PartialEq)]
pub enum CellPatchValue {
    /// Numeric value (`<v>123.45</v>`, no `t` attribute).
    Numeric(String),
    /// Inline string (`t="inlineStr"`, preserves leading zeros like CCCD `"001095012345"` and Vietnamese UTF-8).
    InlineString(String),
    /// Existing shared string index (`t="s"`).
    SharedStringIndex(u32),
    /// Boolean (`t="b"`, `<v>0</v>` or `<v>1</v>`).
    Boolean(bool),
    /// Excel error (`t="e"`, e.g. `#DIV/0!`, `#N/A`, `#REF!`).
    Error(String),
    /// Formula with optional cached value (`<f>...</f>` + optional `<v>...</v>`).
    Formula {
        formula: String,
        cached_value: Option<String>,
        cached_is_string: bool,
    },
    /// Clear cell contents while keeping cell style if present.
    Clear,
}

/// Typed mutation operation for a worksheet cell (Level 1 & Level 2 safe mutations, §17).
#[derive(Clone, Debug, PartialEq)]
pub struct CellPatch {
    pub row: u32,
    pub col: u32,
    pub value: CellPatchValue,
    /// `Some(idx)` overrides `s="..."`; `None` preserves the existing cell's `s="..."` attribute!
    pub style_override: Option<u32>,
}

/// Ordered change set for a single worksheet (`BTreeMap<(row, col), CellPatch>`).
#[derive(Clone, Debug, Default)]
pub struct WorksheetChangeSet {
    pub cells: BTreeMap<(u32, u32), CellPatch>,
}

impl WorksheetChangeSet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    pub fn set_cell(&mut self, patch: CellPatch) {
        self.cells.insert((patch.row, patch.col), patch);
    }

    pub fn len(&self) -> usize {
        self.cells.len()
    }
}

/// Telemetry returned by [`patch_worksheet_xml_streaming`].
#[derive(Clone, Debug, Default)]
pub struct WorksheetPatchStats {
    pub cells_patched_in_place: usize,
    pub cells_inserted: usize,
    pub rows_inserted: usize,
    pub passthrough_events: usize,
}

fn col_to_letters(mut col: u32) -> String {
    let mut out = Vec::new();
    loop {
        out.push((b'A' + (col % 26) as u8) as char);
        if col < 26 {
            break;
        }
        col = col / 26 - 1;
    }
    out.into_iter().rev().collect()
}

fn parse_cell_ref(r_attr: &str) -> (u32, u32) {
    let mut col = 0u32;
    let mut row = 0u32;
    for b in r_attr.bytes() {
        if b.is_ascii_alphabetic() {
            col = col * 26 + ((b.to_ascii_uppercase() - b'A') as u32 + 1);
        } else if b.is_ascii_digit() {
            row = row * 10 + (b - b'0') as u32;
        }
    }
    (row.saturating_sub(1), col.saturating_sub(1))
}

fn prefixed(prefix: Option<&str>, local: &str) -> String {
    match prefix {
        Some(p) if !p.is_empty() => format!("{p}:{local}"),
        _ => local.to_string(),
    }
}

fn write_patched_cell<W: Write>(
    out: &mut W,
    prefix: Option<&str>,
    patch: &CellPatch,
    preserved_style: Option<&str>,
) -> Result<(), Error> {
    let c_tag = prefixed(prefix, "c");
    let cell_ref = format!("{}{}", col_to_letters(patch.col), patch.row + 1);
    let style_owned;
    let style_str = match patch.style_override {
        Some(s) => {
            style_owned = s.to_string();
            Some(style_owned.as_str())
        }
        None => preserved_style,
    };
    let s_attr = match style_str {
        Some(s) => format!(r#" s="{}""#, escape_xml_attr(s)),
        None => String::new(),
    };

    let xml = match &patch.value {
        CellPatchValue::Clear => format!(r#"<{c_tag} r="{cell_ref}"{s_attr}/>"#),
        CellPatchValue::Numeric(num) => {
            let v_tag = prefixed(prefix, "v");
            format!(
                r#"<{c_tag} r="{cell_ref}"{s_attr}><{v_tag}>{}</{v_tag}></{c_tag}>"#,
                escape_xml_text(num)
            )
        }
        CellPatchValue::SharedStringIndex(idx) => {
            let v_tag = prefixed(prefix, "v");
            format!(
                r#"<{c_tag} r="{cell_ref}"{s_attr} t="s"><{v_tag}>{idx}</{v_tag}></{c_tag}>"#
            )
        }
        CellPatchValue::InlineString(text) => {
            let is_tag = prefixed(prefix, "is");
            let t_tag = prefixed(prefix, "t");
            let space_attr = if text.starts_with(' ') || text.ends_with(' ') || text.contains('\n') {
                r#" xml:space="preserve""#
            } else {
                ""
            };
            format!(
                r#"<{c_tag} r="{cell_ref}"{s_attr} t="inlineStr"><{is_tag}><{t_tag}{space_attr}>{}</{t_tag}></{is_tag}></{c_tag}>"#,
                escape_xml_text(text)
            )
        }
        CellPatchValue::Boolean(b) => {
            let v_tag = prefixed(prefix, "v");
            let bv = if *b { "1" } else { "0" };
            format!(
                r#"<{c_tag} r="{cell_ref}"{s_attr} t="b"><{v_tag}>{bv}</{v_tag}></{c_tag}>"#
            )
        }
        CellPatchValue::Error(code) => {
            let v_tag = prefixed(prefix, "v");
            format!(
                r#"<{c_tag} r="{cell_ref}"{s_attr} t="e"><{v_tag}>{}</{v_tag}></{c_tag}>"#,
                escape_xml_text(code)
            )
        }
        CellPatchValue::Formula {
            formula,
            cached_value,
            cached_is_string,
        } => {
            let f_tag = prefixed(prefix, "f");
            let v_tag = prefixed(prefix, "v");
            let t_attr = if *cached_is_string { r#" t="str""# } else { "" };
            let v_part = match cached_value {
                Some(cv) => format!("<{v_tag}>{}</{v_tag}>", escape_xml_text(cv)),
                None => String::new(),
            };
            format!(
                r#"<{c_tag} r="{cell_ref}"{s_attr}{t_attr}><{f_tag}>{}</{f_tag}>{v_part}</{c_tag}>"#,
                escape_xml_text(formula)
            )
        }
    };

    out.write_all(xml.as_bytes())
        .map_err(|e| Error::new(format!("XML patch write error: {e}")))
}

fn write_new_row<W: Write>(
    out: &mut W,
    prefix: Option<&str>,
    row: u32,
    patches: &[&CellPatch],
) -> Result<(), Error> {
    let row_tag = prefixed(prefix, "row");
    let open = format!(r#"<{row_tag} r="{}">"#, row + 1);
    out.write_all(open.as_bytes())
        .map_err(|e| Error::new(format!("XML patch write error: {e}")))?;
    for p in patches {
        write_patched_cell(out, prefix, p, None)?;
    }
    let close = format!("</{row_tag}>");
    out.write_all(close.as_bytes())
        .map_err(|e| Error::new(format!("XML patch write error: {e}")))
}

/// Streams `input` worksheet XML through [`XmlStreamReader`], applying ONLY `change_set`
/// cell mutations while writing every untouched XML structure **byte-for-byte verbatim**!
pub fn patch_worksheet_xml_streaming<R: BufRead, W: Write>(
    input: R,
    mut output: W,
    change_set: &WorksheetChangeSet,
) -> Result<WorksheetPatchStats, Error> {
    let mut reader = XmlStreamReader::new(input);
    let mut stats = WorksheetPatchStats::default();

    let mut pending_by_row: BTreeMap<u32, BTreeMap<u32, &CellPatch>> = BTreeMap::new();
    for patch in change_set.cells.values() {
        pending_by_row
            .entry(patch.row)
            .or_default()
            .insert(patch.col, patch);
    }

    let mut in_sheet_data = false;
    let mut current_row: Option<u32> = None;
    let mut sheet_prefix: Option<String> = None;
    let mut skip_cell_depth: usize = 0;

    loop {
        let event = reader.next_event()?;
        match event {
            XmlEvent::Eof => break,
            ev if skip_cell_depth > 0 => {
                match ev {
                    XmlEvent::Start { .. } => skip_cell_depth += 1,
                    XmlEvent::End { .. } => skip_cell_depth -= 1,
                    _ => {}
                }
                continue;
            }
            XmlEvent::Empty {
                ref qname,
                ref raw,
                ..
            } if local_name_str(qname) == "sheetData" => {
                if pending_by_row.is_empty() {
                    output.write_all(raw).map_err(|e| Error::new(e.to_string()))?;
                    stats.passthrough_events += 1;
                } else {
                    let pfx = tag_prefix_str(qname).map(str::to_string);
                    let open_tag = format!("<{qname}>");
                    output
                        .write_all(open_tag.as_bytes())
                        .map_err(|e| Error::new(e.to_string()))?;
                    for (r, cols) in std::mem::take(&mut pending_by_row) {
                        let list: Vec<&CellPatch> = cols.into_values().collect();
                        stats.cells_inserted += list.len();
                        stats.rows_inserted += 1;
                        write_new_row(&mut output, pfx.as_deref(), r, &list)?;
                    }
                    let close_tag = format!("</{qname}>");
                    output
                        .write_all(close_tag.as_bytes())
                        .map_err(|e| Error::new(e.to_string()))?;
                }
            }
            XmlEvent::Start {
                ref qname,
                ref raw,
                ..
            } if local_name_str(qname) == "sheetData" => {
                in_sheet_data = true;
                sheet_prefix = tag_prefix_str(qname).map(str::to_string);
                output.write_all(raw).map_err(|e| Error::new(e.to_string()))?;
                stats.passthrough_events += 1;
            }
            XmlEvent::End {
                ref qname,
                ref raw,
            } if in_sheet_data && local_name_str(qname) == "sheetData" => {
                for (r, cols) in std::mem::take(&mut pending_by_row) {
                    let list: Vec<&CellPatch> = cols.into_values().collect();
                    stats.cells_inserted += list.len();
                    stats.rows_inserted += 1;
                    write_new_row(&mut output, sheet_prefix.as_deref(), r, &list)?;
                }
                in_sheet_data = false;
                output.write_all(raw).map_err(|e| Error::new(e.to_string()))?;
                stats.passthrough_events += 1;
            }
            XmlEvent::Start {
                ref qname,
                ref attrs,
                ref raw,
            } if in_sheet_data && local_name_str(qname) == "row" => {
                let row_idx = attrs
                    .iter()
                    .find(|a| a.name == "r")
                    .and_then(|a| a.value.parse::<u32>().ok())
                    .map(|r| r.saturating_sub(1));

                if let Some(r) = row_idx {
                    let earlier: Vec<u32> = pending_by_row.range(..r).map(|(&k, _)| k).collect();
                    for er in earlier {
                        if let Some(cols) = pending_by_row.remove(&er) {
                            let list: Vec<&CellPatch> = cols.into_values().collect();
                            stats.cells_inserted += list.len();
                            stats.rows_inserted += 1;
                            write_new_row(&mut output, sheet_prefix.as_deref(), er, &list)?;
                        }
                    }
                }
                current_row = row_idx;
                output.write_all(raw).map_err(|e| Error::new(e.to_string()))?;
                stats.passthrough_events += 1;
            }
            XmlEvent::End {
                ref qname,
                ref raw,
            } if in_sheet_data && local_name_str(qname) == "row" => {
                if let Some(r) = current_row.take() {
                    if let Some(cols) = pending_by_row.remove(&r) {
                        for patch in cols.into_values() {
                            write_patched_cell(&mut output, sheet_prefix.as_deref(), patch, None)?;
                            stats.cells_inserted += 1;
                        }
                    }
                }
                output.write_all(raw).map_err(|e| Error::new(e.to_string()))?;
                stats.passthrough_events += 1;
            }
            XmlEvent::Start {
                ref qname,
                ref attrs,
                ref raw,
            }
            | XmlEvent::Empty {
                ref qname,
                ref attrs,
                ref raw,
            } if in_sheet_data && current_row.is_some() && local_name_str(qname) == "c" => {
                let is_empty_elem = matches!(event, XmlEvent::Empty { .. });
                let r_num = current_row.unwrap();
                let cell_col = attrs
                    .iter()
                    .find(|a| a.name == "r")
                    .map(|a| parse_cell_ref(&a.value).1);
                let orig_style = attrs
                    .iter()
                    .find(|a| a.name == "s")
                    .map(|a| a.value.as_str());

                if let Some(col) = cell_col {
                    if let Some(row_map) = pending_by_row.get_mut(&r_num) {
                        let earlier_cols: Vec<u32> =
                            row_map.range(..col).map(|(&c, _)| c).collect();
                        for ec in earlier_cols {
                            if let Some(p) = row_map.remove(&ec) {
                                write_patched_cell(&mut output, sheet_prefix.as_deref(), p, None)?;
                                stats.cells_inserted += 1;
                            }
                        }
                        if let Some(patch) = row_map.remove(&col) {
                            write_patched_cell(
                                &mut output,
                                sheet_prefix.as_deref(),
                                patch,
                                orig_style,
                            )?;
                            stats.cells_patched_in_place += 1;
                            if !is_empty_elem {
                                skip_cell_depth = 1;
                            }
                            continue;
                        }
                    }
                }

                output.write_all(raw).map_err(|e| Error::new(e.to_string()))?;
                stats.passthrough_events += 1;
            }
            XmlEvent::Start { raw, .. }
            | XmlEvent::Empty { raw, .. }
            | XmlEvent::End { raw, .. }
            | XmlEvent::Text { raw }
            | XmlEvent::CData { raw, .. }
            | XmlEvent::Raw(raw) => {
                output.write_all(&raw).map_err(|e| Error::new(e.to_string()))?;
                stats.passthrough_events += 1;
            }
        }
    }

    Ok(stats)
}
