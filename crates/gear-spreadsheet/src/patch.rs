// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! True Streaming Lossless Worksheet XML Patch Engine (`gear-spreadsheet`).
//!
//! Powered by `gear_ooxml::XmlStreamReader`:
//! - Streams directly from `R: BufRead` to `W: Write + ?Sized` (ZERO full `patched_xml: Vec<u8>`!).
//! - Uses `is_spreadsheetml_ns` URI guards so vendor extension elements (`<gv:row>`, `<extLst>`)
//!   are copied byte-for-byte untouched.
//! - Preserves all 19+ complex SpreadsheetML structures (`sheetViews`, `cols`, `mergeCells`,
//!   `conditionalFormatting`, `dataValidations`, `autoFilter`, `drawing`, `tableParts`, `extLst`,
//!   comments/legacyDrawing, pageMargins, pageSetup, sheetProtection, etc.).

use std::collections::BTreeMap;
use std::io::{BufRead, Write};

use gear_ooxml::{
    XmlEvent, XmlStreamReader, escape_xml_attr, escape_xml_text, is_spreadsheetml_ns,
    local_name_str, tag_prefix_str,
};

use crate::changeset::{CellPatch, CellPatchValue, WorksheetChangeSet};
use crate::error::GearSpreadsheetError;

/// Summary statistics returned by [`patch_worksheet_xml_streaming`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PatchStats {
    pub cells_patched_in_place: usize,
    pub cells_inserted: usize,
    pub cells_cleared: usize,
    pub rows_inserted: usize,
}

/// Formats 0-based `(row, col)` into Excel A1 notation (e.g. `(0, 0) -> "A1"`).
pub fn format_a1_ref(row: u32, col: u32) -> String {
    let mut c = col + 1;
    let mut letters = Vec::with_capacity(4);
    while c > 0 {
        let rem = ((c - 1) % 26) as u8;
        letters.push(b'A' + rem);
        c = (c - 1) / 26;
    }
    letters.reverse();
    let mut out = String::with_capacity(letters.len() + 8);
    for ch in letters {
        out.push(ch as char);
    }
    out.push_str(&(row + 1).to_string());
    out
}

/// Parses an A1 cell reference into 0-based `(row, col)`.
pub fn parse_a1_ref(r: &str) -> (u32, u32) {
    let mut col = 0u32;
    let mut row = 0u32;
    for b in r.bytes() {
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

fn cell_patch_emits_xml(patch: &CellPatch) -> bool {
    !matches!(patch.value, CellPatchValue::Clear) || patch.style_override.is_some_and(|s| s > 0)
}

fn write_patched_cell<W: Write + ?Sized>(
    out: &mut W,
    prefix: Option<&str>,
    patch: &CellPatch,
    preserved_style: Option<&str>,
) -> std::io::Result<()> {
    let a1 = format_a1_ref(patch.row, patch.col);
    let c_tag = prefixed(prefix, "c");
    let v_tag = prefixed(prefix, "v");
    let f_tag = prefixed(prefix, "f");
    let is_tag = prefixed(prefix, "is");
    let t_tag = prefixed(prefix, "t");

    if matches!(patch.value, CellPatchValue::Clear) {
        // P0 Empty-Cell Formatting Fidelity: keep `<c r="B2" s="..."/>` when a non-default style is set!
        if let Some(s) = patch.style_override
            && s > 0
        {
            return write!(out, "<{c_tag} r=\"{a1}\" s=\"{s}\"/>");
        }
        return Ok(());
    }

    let style_attr = if let Some(s) = patch.style_override {
        format!(" s=\"{s}\"")
    } else if let Some(s) = preserved_style {
        format!(" s=\"{}\"", escape_xml_attr(s))
    } else {
        String::new()
    };

    match &patch.value {
        CellPatchValue::Clear => Ok(()),
        CellPatchValue::Numeric(val) => {
            write!(
                out,
                "<{c_tag} r=\"{a1}\"{style_attr}><{v_tag}>{}</{v_tag}></{c_tag}>",
                escape_xml_text(val)
            )
        }
        CellPatchValue::InlineString(text) => {
            let needs_preserve = text.starts_with(' ')
                || text.ends_with(' ')
                || text.contains('\n')
                || text.contains('\t');
            let sp = if needs_preserve {
                " xml:space=\"preserve\""
            } else {
                ""
            };
            write!(
                out,
                "<{c_tag} r=\"{a1}\"{style_attr} t=\"inlineStr\"><{is_tag}><{t_tag}{sp}>{}</{t_tag}></{is_tag}></{c_tag}>",
                escape_xml_text(text)
            )
        }
        CellPatchValue::SharedStringIndex(idx) => {
            write!(
                out,
                "<{c_tag} r=\"{a1}\"{style_attr} t=\"s\"><{v_tag}>{idx}</{v_tag}></{c_tag}>"
            )
        }
        CellPatchValue::Boolean(b) => {
            write!(
                out,
                "<{c_tag} r=\"{a1}\"{style_attr} t=\"b\"><{v_tag}>{}</{v_tag}></{c_tag}>",
                if *b { "1" } else { "0" }
            )
        }
        CellPatchValue::Error(err) => {
            write!(
                out,
                "<{c_tag} r=\"{a1}\"{style_attr} t=\"e\"><{v_tag}>{}</{v_tag}></{c_tag}>",
                escape_xml_text(err)
            )
        }
        CellPatchValue::Formula {
            formula,
            cached_value,
            cached_is_string,
        } => {
            let t_attr = if *cached_is_string { " t=\"str\"" } else { "" };
            let clean_formula = formula.strip_prefix('=').unwrap_or(formula);
            write!(
                out,
                "<{c_tag} r=\"{a1}\"{style_attr}{t_attr}><{f_tag}>{}</{f_tag}>",
                escape_xml_text(clean_formula)
            )?;
            if let Some(cv) = cached_value {
                write!(out, "<{v_tag}>{}</{v_tag}>", escape_xml_text(cv))?;
            }
            write!(out, "</{c_tag}>")
        }
        CellPatchValue::TypedFormula { formula, cache } => {
            use crate::changeset::FormulaCache;
            let (t_attr, v_opt): (&str, Option<String>) = match cache {
                FormulaCache::Missing | FormulaCache::Stale | FormulaCache::Pending => ("", None),
                FormulaCache::Number(n) => ("", Some(n.clone())),
                FormulaCache::Text(s) => (" t=\"str\"", Some(s.clone())),
                FormulaCache::EmptyString => (" t=\"str\"", Some(String::new())),
                FormulaCache::Boolean(b) => (" t=\"b\"", Some(if *b { "1" } else { "0" }.to_string())),
                FormulaCache::Error(e) => (" t=\"e\"", Some(e.clone())),
            };
            let clean_formula = formula.strip_prefix('=').unwrap_or(formula);
            write!(
                out,
                "<{c_tag} r=\"{a1}\"{style_attr}{t_attr}><{f_tag}>{}</{f_tag}>",
                escape_xml_text(clean_formula)
            )?;
            if let Some(cv) = v_opt {
                write!(out, "<{v_tag}>{}</{v_tag}>", escape_xml_text(&cv))?;
            }
            write!(out, "</{c_tag}>")
        }
    }
}

fn write_new_row<W: Write + ?Sized>(
    out: &mut W,
    prefix: Option<&str>,
    row_0: u32,
    patches: &BTreeMap<u32, CellPatch>,
    row_layout: Option<&crate::changeset::RowLayoutPatch>,
) -> std::io::Result<()> {
    let has_emitted_cells = patches.values().any(cell_patch_emits_xml);
    if !has_emitted_cells && row_layout.is_none() {
        return Ok(());
    }
    let row_tag = prefixed(prefix, "row");
    write!(out, "<{row_tag} r=\"{}\"", row_0 + 1)?;
    if let Some(rl) = row_layout {
        if let Some(ht) = rl.height_pt {
            write!(out, " ht=\"{ht:.2}\" customHeight=\"1\"")?;
        }
        if rl.hidden == Some(true) {
            write!(out, " hidden=\"1\"")?;
        }
    }
    if !has_emitted_cells {
        return write!(out, "/>");
    }
    write!(out, ">")?;
    for patch in patches.values() {
        write_patched_cell(out, prefix, patch, None)?;
    }
    write!(out, "</{row_tag}>")
}

fn write_patched_row_start<W: Write + ?Sized>(
    out: &mut W,
    raw: &[u8],
    rl: &crate::changeset::RowLayoutPatch,
) -> std::io::Result<()> {
    let mut tag = String::from_utf8_lossy(raw).into_owned();
    let is_self_closing = tag.ends_with("/>");
    let strip_attr = |s: &mut String, name: &str| {
        let pat = format!(" {name}=\"");
        if let Some(pos) = s.find(&pat) {
            let val_start = pos + pat.len();
            if let Some(end_rel) = s[val_start..].find('"') {
                s.replace_range(pos..val_start + end_rel + 1, "");
            }
        }
    };
    if rl.height_pt.is_some() {
        strip_attr(&mut tag, "ht");
        strip_attr(&mut tag, "customHeight");
    }
    if rl.hidden.is_some() {
        strip_attr(&mut tag, "hidden");
    }
    let mut extra = String::new();
    if let Some(ht) = rl.height_pt {
        extra.push_str(&format!(" ht=\"{ht:.2}\" customHeight=\"1\""));
    }
    if rl.hidden == Some(true) {
        extra.push_str(" hidden=\"1\"");
    }
    let insert_at = if is_self_closing {
        tag.len().saturating_sub(2)
    } else {
        tag.len().saturating_sub(1)
    };
    tag.insert_str(insert_at, &extra);
    out.write_all(tag.as_bytes())
}

#[derive(Clone, Debug)]
struct ColRangeEntry {
    min: u32, // 1-based inclusive
    max: u32, // 1-based inclusive
    width: Option<f64>,
    custom_width: bool,
    hidden: bool,
    extra_attrs: Vec<(String, String)>,
}

impl ColRangeEntry {
    fn from_xml_attrs(attrs: &[gear_ooxml::XmlAttr]) -> Option<Self> {
        let mut min = None;
        let mut max = None;
        let mut width = None;
        let mut custom_width = false;
        let mut hidden = false;
        let mut extra_attrs = Vec::new();
        for a in attrs {
            match a.name.as_str() {
                "min" => min = a.value.parse::<u32>().ok(),
                "max" => max = a.value.parse::<u32>().ok(),
                "width" => width = a.value.parse::<f64>().ok(),
                "customWidth" => custom_width = a.value == "1" || a.value.eq_ignore_ascii_case("true"),
                "hidden" => hidden = a.value == "1" || a.value.eq_ignore_ascii_case("true"),
                _ => extra_attrs.push((a.name.clone(), a.value.clone())),
            }
        }
        let min = min?;
        let max = max.unwrap_or(min).max(min);
        Some(Self {
            min,
            max,
            width,
            custom_width,
            hidden,
            extra_attrs,
        })
    }

    fn write_xml<W: Write + ?Sized>(&self, out: &mut W, col_tag: &str) -> std::io::Result<()> {
        write!(out, "<{col_tag} min=\"{}\" max=\"{}\"", self.min, self.max)?;
        if let Some(w) = self.width {
            write!(out, " width=\"{w:.2}\"")?;
        } else {
            write!(out, " width=\"8.43\"")?;
        }
        if self.custom_width {
            write!(out, " customWidth=\"1\"")?;
        }
        if self.hidden {
            write!(out, " hidden=\"1\"")?;
        }
        for (k, v) in &self.extra_attrs {
            write!(out, " {k}=\"{}\"", escape_xml_attr(v))?;
        }
        write!(out, "/>")
    }
}

/// **P0 Non-Overlapping Column Range Merger**:
/// Splits any existing `<col min="a" max="b">` ranges around patched columns so NO overlapping
/// `<col>` elements are ever emitted, and preserves existing `width` / `customWidth` / `style`
/// / `bestFit` / `outlineLevel` attributes when hiding or unhiding a column!
fn merge_and_write_cols_xml<W: Write + ?Sized>(
    out: &mut W,
    prefix: Option<&str>,
    existing: &[ColRangeEntry],
    col_patches: &BTreeMap<u32, crate::changeset::VersionedColPatch>,
) -> std::io::Result<()> {
    let mut ranges: Vec<ColRangeEntry> = existing.to_vec();
    for (&col_0, vp) in col_patches {
        let c1 = col_0 + 1;
        let mut next_ranges = Vec::with_capacity(ranges.len() + 2);
        let mut matched_base: Option<ColRangeEntry> = None;

        for r in ranges {
            if c1 < r.min || c1 > r.max {
                next_ranges.push(r);
            } else {
                // Split `r` around `c1`
                if r.min < c1 {
                    let mut left = r.clone();
                    left.max = c1 - 1;
                    next_ranges.push(left);
                }
                if matched_base.is_none() {
                    matched_base = Some(r.clone());
                }
                if r.max > c1 {
                    let mut right = r;
                    right.min = c1 + 1;
                    next_ranges.push(right);
                }
            }
        }

        let mut patched = match matched_base {
            Some(mut b) => {
                b.min = c1;
                b.max = c1;
                b
            }
            None => ColRangeEntry {
                min: c1,
                max: c1,
                width: None,
                custom_width: false,
                hidden: false,
                extra_attrs: Vec::new(),
            },
        };
        if let Some(w) = vp.patch.width_chars {
            patched.width = Some(w);
            patched.custom_width = true;
        }
        if let Some(hid) = vp.patch.hidden {
            patched.hidden = hid;
        }
        next_ranges.push(patched);
        ranges = next_ranges;
    }

    ranges.sort_by_key(|r| (r.min, r.max));
    let col_tag = prefixed(prefix, "col");
    for r in &ranges {
        r.write_xml(out, &col_tag)?;
    }
    Ok(())
}

fn write_merge_cells_xml<W: Write + ?Sized>(
    out: &mut W,
    prefix: Option<&str>,
    merges: &[crate::metadata::MergeRange],
) -> std::io::Result<()> {
    if merges.is_empty() {
        return Ok(());
    }
    let mc_tag = prefixed(prefix, "mergeCells");
    let m_tag = prefixed(prefix, "mergeCell");
    write!(out, "<{mc_tag} count=\"{}\">", merges.len())?;
    for m in merges {
        let r1 = format_a1_ref(m.r0, m.c0);
        let r2 = format_a1_ref(m.r1, m.c1);
        write!(out, "<{m_tag} ref=\"{r1}:{r2}\"/>")?;
    }
    write!(out, "</{mc_tag}>")
}

/// Streams a worksheet XML from `input` to `output`, applying ONLY the dirty cell mutations in
/// `changes` while copying every untouched byte (including extensions, namespaces, drawings,
/// tables, conditional formatting, merges, freeze panes) verbatim!
pub fn patch_worksheet_xml_streaming<R: BufRead, W: Write + ?Sized>(
    input: R,
    output: &mut W,
    changes: &WorksheetChangeSet,
) -> Result<PatchStats, GearSpreadsheetError> {
    let mut stats = PatchStats::default();
    if changes.is_empty() {
        let mut reader = input;
        std::io::copy(&mut reader, output)
            .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
        return Ok(stats);
    }

    let mut pending_by_row: BTreeMap<u32, BTreeMap<u32, CellPatch>> = BTreeMap::new();
    for (&(r, c), v) in &changes.entries {
        pending_by_row
            .entry(r)
            .or_default()
            .insert(c, v.patch.clone());
    }
    // Ensure rows that only have row height/hidden patches are also visited & emitted!
    for &r in changes.row_patches.keys() {
        pending_by_row.entry(r).or_default();
    }

    let mut xml = XmlStreamReader::new(input);
    let mut sheet_prefix: Option<String> = None;
    let mut in_sheet_data = false;
    let mut in_cols = false;
    let mut buffered_cols: Vec<ColRangeEntry> = Vec::new();
    let mut saw_cols = false;
    let mut cur_row: Option<u32> = None;
    let mut cur_row_patches: BTreeMap<u32, CellPatch> = BTreeMap::new();
    let mut skipping_cell_depth = 0usize;
    let mut skipping_merges_depth = 0usize;

    loop {
        let event = xml.next_event()?;
        match event {
            XmlEvent::Eof => break,

            XmlEvent::Start {
                ref qname,
                ref namespace_uri,
                ref attrs,
                ref raw,
            } => {
                if skipping_cell_depth > 0 {
                    skipping_cell_depth += 1;
                    continue;
                }
                if skipping_merges_depth > 0 {
                    skipping_merges_depth += 1;
                    continue;
                }
                let is_sml = is_spreadsheetml_ns(namespace_uri.as_deref());
                let local = local_name_str(qname);
                if is_sml && local == "cols" {
                    saw_cols = true;
                    sheet_prefix = tag_prefix_str(qname).map(str::to_string);
                    if !changes.col_patches.is_empty() {
                        in_cols = true;
                        buffered_cols.clear();
                    }
                    output
                        .write_all(raw)
                        .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                } else if is_sml && in_cols && local == "col" {
                    if let Some(entry) = ColRangeEntry::from_xml_attrs(attrs) {
                        buffered_cols.push(entry);
                    }
                } else if is_sml && local == "mergeCells" && changes.merges_override.is_some() {
                    skipping_merges_depth = 1;
                    continue;
                } else if is_sml && local == "sheetData" {
                    sheet_prefix = tag_prefix_str(qname).map(str::to_string);
                    if !saw_cols && !changes.col_patches.is_empty() {
                        let cols_tag = prefixed(sheet_prefix.as_deref(), "cols");
                        write!(output, "<{cols_tag}>")
                            .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                        merge_and_write_cols_xml(
                            output,
                            sheet_prefix.as_deref(),
                            &[],
                            &changes.col_patches,
                        )
                        .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                        write!(output, "</{cols_tag}>")
                            .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                        saw_cols = true;
                    }
                    in_sheet_data = true;
                    output
                        .write_all(raw)
                        .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                } else if is_sml && in_sheet_data && local == "row" {
                    let row_0 = attrs
                        .iter()
                        .find(|a| a.name == "r")
                        .and_then(|a| a.value.parse::<u32>().ok())
                        .map(|n| n.saturating_sub(1))
                        .unwrap_or(0);
                    // Emit any brand-new rows strictly before `row_0`.
                    let before_keys: Vec<u32> = pending_by_row
                        .range(..row_0)
                        .map(|(&k, _)| k)
                        .collect();
                    for rk in before_keys {
                        if let Some(rp) = pending_by_row.remove(&rk) {
                            let rl = changes.row_patches.get(&rk).map(|v| &v.patch);
                            let inserted = rp.values().filter(|p| cell_patch_emits_xml(p)).count();
                            if inserted > 0 || rl.is_some() {
                                stats.rows_inserted += 1;
                                stats.cells_inserted += inserted;
                            }
                            write_new_row(output, sheet_prefix.as_deref(), rk, &rp, rl)
                                .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                        }
                    }
                    cur_row = Some(row_0);
                    cur_row_patches = pending_by_row.remove(&row_0).unwrap_or_default();
                    if let Some(rl) = changes.row_patches.get(&row_0).map(|v| &v.patch) {
                        write_patched_row_start(output, raw, rl)
                            .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                    } else {
                        output
                            .write_all(raw)
                            .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                    }
                } else if is_sml && cur_row.is_some() && local == "c" {
                    let row_0 = cur_row.unwrap();
                    let col_0 = attrs
                        .iter()
                        .find(|a| a.name == "r")
                        .map(|a| parse_a1_ref(&a.value).1)
                        .unwrap_or(0);
                    // Emit any new cells in this row strictly before `col_0`.
                    let before_cols: Vec<u32> = cur_row_patches
                        .range(..col_0)
                        .map(|(&k, _)| k)
                        .collect();
                    for ck in before_cols {
                        if let Some(cp) = cur_row_patches.remove(&ck) {
                            if !matches!(cp.value, CellPatchValue::Clear) {
                                stats.cells_inserted += 1;
                            }
                            write_patched_cell(output, sheet_prefix.as_deref(), &cp, None)
                                .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                        }
                    }
                    if let Some(patch) = cur_row_patches.remove(&col_0) {
                        if matches!(patch.value, CellPatchValue::Clear) {
                            stats.cells_cleared += 1;
                        } else {
                            stats.cells_patched_in_place += 1;
                        }
                        let existing_style = attrs
                            .iter()
                            .find(|a| a.name == "s")
                            .map(|a| a.value.as_str());
                        write_patched_cell(
                            output,
                            sheet_prefix.as_deref(),
                            &patch,
                            existing_style,
                        )
                        .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                        skipping_cell_depth = 1;
                    } else {
                        let _ = row_0;
                        output
                            .write_all(raw)
                            .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                    }
                } else {
                    output
                        .write_all(raw)
                        .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                }
            }

            XmlEvent::Empty {
                ref qname,
                ref namespace_uri,
                ref attrs,
                ref raw,
            } => {
                if skipping_cell_depth > 0 || skipping_merges_depth > 0 {
                    continue;
                }
                let is_sml = is_spreadsheetml_ns(namespace_uri.as_deref());
                let local = local_name_str(qname);
                if is_sml && local == "cols" {
                    saw_cols = true;
                    sheet_prefix = tag_prefix_str(qname).map(str::to_string);
                    if !changes.col_patches.is_empty() {
                        let cols_tag = prefixed(sheet_prefix.as_deref(), "cols");
                        write!(output, "<{cols_tag}>")
                            .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                        merge_and_write_cols_xml(
                            output,
                            sheet_prefix.as_deref(),
                            &[],
                            &changes.col_patches,
                        )
                        .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                        write!(output, "</{cols_tag}>")
                            .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                    } else {
                        output
                            .write_all(raw)
                            .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                    }
                } else if is_sml && in_cols && local == "col" {
                    if let Some(entry) = ColRangeEntry::from_xml_attrs(attrs) {
                        buffered_cols.push(entry);
                    }
                } else if is_sml && local == "mergeCells" && changes.merges_override.is_some() {
                    continue;
                } else if is_sml && local == "sheetData" {
                    sheet_prefix = tag_prefix_str(qname).map(str::to_string);
                    if !saw_cols && !changes.col_patches.is_empty() {
                        let cols_tag = prefixed(sheet_prefix.as_deref(), "cols");
                        write!(output, "<{cols_tag}>")
                            .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                        merge_and_write_cols_xml(
                            output,
                            sheet_prefix.as_deref(),
                            &[],
                            &changes.col_patches,
                        )
                        .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                        write!(output, "</{cols_tag}>")
                            .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                        saw_cols = true;
                    }
                    let sd_tag = prefixed(sheet_prefix.as_deref(), "sheetData");
                    write!(output, "<{sd_tag}>")
                        .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                    let rem_keys: Vec<u32> = pending_by_row.keys().copied().collect();
                    for rk in rem_keys {
                        if let Some(rp) = pending_by_row.remove(&rk) {
                            let rl = changes.row_patches.get(&rk).map(|v| &v.patch);
                            let inserted = rp.values().filter(|p| cell_patch_emits_xml(p)).count();
                            if inserted > 0 || rl.is_some() {
                                stats.rows_inserted += 1;
                                stats.cells_inserted += inserted;
                            }
                            write_new_row(output, sheet_prefix.as_deref(), rk, &rp, rl)
                                .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                        }
                    }
                    write!(output, "</{sd_tag}>")
                        .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                    if let Some((_, ref merges)) = changes.merges_override {
                        write_merge_cells_xml(output, sheet_prefix.as_deref(), merges)
                            .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                    }
                } else if is_sml && in_sheet_data && local == "row" {
                    // Self-closing `<row r="N" .../>` in source XML!
                    let row_0 = attrs
                        .iter()
                        .find(|a| a.name == "r")
                        .and_then(|a| a.value.parse::<u32>().ok())
                        .map(|n| n.saturating_sub(1))
                        .unwrap_or(0);
                    let before_keys: Vec<u32> = pending_by_row
                        .range(..row_0)
                        .map(|(&k, _)| k)
                        .collect();
                    for rk in before_keys {
                        if let Some(rp) = pending_by_row.remove(&rk) {
                            let rl = changes.row_patches.get(&rk).map(|v| &v.patch);
                            let inserted = rp.values().filter(|p| cell_patch_emits_xml(p)).count();
                            if inserted > 0 || rl.is_some() {
                                stats.rows_inserted += 1;
                                stats.cells_inserted += inserted;
                            }
                            write_new_row(output, sheet_prefix.as_deref(), rk, &rp, rl)
                                .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                        }
                    }
                    let row_patches = pending_by_row.remove(&row_0).unwrap_or_default();
                    let rl = changes.row_patches.get(&row_0).map(|v| &v.patch);
                    let has_cells = row_patches.values().any(cell_patch_emits_xml);
                    if has_cells {
                        // Convert self-closing `<row .../>` into `<row ...>cells</row>`
                        let mut open_buf = Vec::new();
                        if let Some(rl) = rl {
                            write_patched_row_start(&mut open_buf, raw, rl)
                                .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                        } else {
                            open_buf.extend_from_slice(raw);
                        }
                        let open_s = String::from_utf8_lossy(&open_buf);
                        let open_tag = format!("{}>", open_s.trim_end_matches("/>"));
                        output
                            .write_all(open_tag.as_bytes())
                            .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                        for cp in row_patches.values() {
                            if cell_patch_emits_xml(cp) {
                                stats.cells_inserted += 1;
                            }
                            write_patched_cell(output, sheet_prefix.as_deref(), cp, None)
                                .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                        }
                        write!(output, "</{qname}>")
                            .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                    } else if let Some(rl) = rl {
                        write_patched_row_start(output, raw, rl)
                            .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                    } else {
                        output
                            .write_all(raw)
                            .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                    }
                } else if is_sml && cur_row.is_some() && local == "c" {
                    let col_0 = attrs
                        .iter()
                        .find(|a| a.name == "r")
                        .map(|a| parse_a1_ref(&a.value).1)
                        .unwrap_or(0);
                    let before_cols: Vec<u32> = cur_row_patches
                        .range(..col_0)
                        .map(|(&k, _)| k)
                        .collect();
                    for ck in before_cols {
                        if let Some(cp) = cur_row_patches.remove(&ck) {
                            if !matches!(cp.value, CellPatchValue::Clear) {
                                stats.cells_inserted += 1;
                            }
                            write_patched_cell(output, sheet_prefix.as_deref(), &cp, None)
                                .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                        }
                    }
                    if let Some(patch) = cur_row_patches.remove(&col_0) {
                        if matches!(patch.value, CellPatchValue::Clear) {
                            stats.cells_cleared += 1;
                        } else {
                            stats.cells_patched_in_place += 1;
                        }
                        let existing_style = attrs
                            .iter()
                            .find(|a| a.name == "s")
                            .map(|a| a.value.as_str());
                        write_patched_cell(
                            output,
                            sheet_prefix.as_deref(),
                            &patch,
                            existing_style,
                        )
                        .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                    } else {
                        output
                            .write_all(raw)
                            .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                    }
                } else {
                    output
                        .write_all(raw)
                        .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                }
            }

            XmlEvent::End {
                ref qname,
                ref namespace_uri,
                ref raw,
            } => {
                if skipping_cell_depth > 0 {
                    skipping_cell_depth -= 1;
                    continue;
                }
                if skipping_merges_depth > 0 {
                    skipping_merges_depth -= 1;
                    continue;
                }
                let is_sml = is_spreadsheetml_ns(namespace_uri.as_deref());
                let local = local_name_str(qname);
                if is_sml && local == "cols" {
                    if in_cols {
                        merge_and_write_cols_xml(
                            output,
                            sheet_prefix.as_deref(),
                            &buffered_cols,
                            &changes.col_patches,
                        )
                        .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                        buffered_cols.clear();
                        in_cols = false;
                    }
                    output
                        .write_all(raw)
                        .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                } else if is_sml && in_cols && local == "col" {
                    // Already captured in `buffered_cols` on Start.
                } else if is_sml && cur_row.is_some() && local == "row" {
                    // Flush remaining patched/inserted cells at end of this row.
                    for cp in cur_row_patches.values() {
                        if cell_patch_emits_xml(cp) {
                            stats.cells_inserted += 1;
                        }
                        write_patched_cell(output, sheet_prefix.as_deref(), cp, None)
                            .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                    }
                    cur_row_patches.clear();
                    cur_row = None;
                    output
                        .write_all(raw)
                        .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                } else if is_sml && in_sheet_data && local == "sheetData" {
                    // Flush remaining newly created rows before `</sheetData>`.
                    let rem_keys: Vec<u32> = pending_by_row.keys().copied().collect();
                    for rk in rem_keys {
                        if let Some(rp) = pending_by_row.remove(&rk) {
                            let rl = changes.row_patches.get(&rk).map(|v| &v.patch);
                            let inserted = rp.values().filter(|p| cell_patch_emits_xml(p)).count();
                            if inserted > 0 || rl.is_some() {
                                stats.rows_inserted += 1;
                                stats.cells_inserted += inserted;
                            }
                            write_new_row(output, sheet_prefix.as_deref(), rk, &rp, rl)
                                .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                        }
                    }
                    in_sheet_data = false;
                    output
                        .write_all(raw)
                        .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                    if let Some((_, ref merges)) = changes.merges_override {
                        write_merge_cells_xml(output, sheet_prefix.as_deref(), merges)
                            .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                    }
                } else {
                    output
                        .write_all(raw)
                        .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                }
            }

            XmlEvent::Text { ref raw } | XmlEvent::CData { ref raw, .. } | XmlEvent::Raw(ref raw) => {
                if skipping_cell_depth == 0 && skipping_merges_depth == 0 {
                    output
                        .write_all(raw)
                        .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                }
            }
        }
    }

    Ok(stats)
}
