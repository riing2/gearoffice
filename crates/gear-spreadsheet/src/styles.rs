// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Independent Append-Only Style Registry for `gear-spreadsheet` (ECMA-376 §18.8).
//!
//! Parses `xl/styles.xml` (resolved via workbook relationships) using `gear-ooxml`'s
//! zero-allocation streaming XML reader. Preserves stable style indices (`cellXfs`) so
//! unloaded worksheets are NEVER invalidated by renumbering.

use std::collections::HashMap;
use std::io::BufRead;

use gear_ooxml::{BorrowedEvent, NamespaceId, XmlScratch, XmlStreamReader};

use crate::error::GearSpreadsheetError;

/// Parsed ARGB / theme / indexed color reference.
#[derive(Clone, Debug, PartialEq)]
pub enum ColorRef {
    Auto,
    Rgb(u32), // 0xAARRGGBB
    Theme { theme: u32, tint: f64 },
    Indexed(u32),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FontSpec {
    pub name: Option<String>,
    pub size_pt: Option<f64>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub color: Option<ColorRef>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FillSpec {
    pub pattern_type: Option<String>,
    pub fg_color: Option<ColorRef>,
    pub bg_color: Option<ColorRef>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BorderSideSpec {
    pub style: String,
    pub color: Option<ColorRef>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BorderSpec {
    pub left: Option<BorderSideSpec>,
    pub right: Option<BorderSideSpec>,
    pub top: Option<BorderSideSpec>,
    pub bottom: Option<BorderSideSpec>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AlignmentSpec {
    pub horizontal: Option<String>,
    pub vertical: Option<String>,
    pub wrap_text: bool,
    pub indent: u32,
    pub text_rotation: i32,
    pub shrink_to_fit: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProtectionSpec {
    pub locked: Option<bool>,
    pub hidden: Option<bool>,
}

/// One `cellXfs/xf` entry referenced by `<c s="...">`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CellXf {
    pub num_fmt_id: u32,
    pub font_id: u32,
    pub fill_id: u32,
    pub border_id: u32,
    pub xf_id: u32,
    pub apply_number_format: bool,
    pub apply_font: bool,
    pub apply_fill: bool,
    pub apply_border: bool,
    pub apply_alignment: bool,
    pub alignment: Option<AlignmentSpec>,
    pub protection: Option<ProtectionSpec>,
}

/// Append-only Workbook Style Registry (stable IDs, zero per-cell style cloning).
///
/// Tracks original baseline counts (`orig_*`) so [`patch_styles_xml_streaming`] appends ONLY
/// newly created entries to `xl/styles.xml`, preserving 100% of original OOXML attributes,
/// theme/tint definitions, `cellStyleXfs`, `cellStyles`, `dxfs`, `tableStyles`, and `extLst`.
#[derive(Clone, Debug, Default)]
pub struct StyleRegistry {
    pub custom_num_fmts: HashMap<u32, String>,
    pub fonts: Vec<FontSpec>,
    pub fills: Vec<FillSpec>,
    pub borders: Vec<BorderSpec>,
    pub cell_xfs: Vec<CellXf>,
    pub dxf_count: usize,
    /// Original custom numFmt IDs present in the source `styles.xml` before edits.
    pub orig_num_fmt_ids: std::collections::HashSet<u32>,
    /// Original counts present in the source `styles.xml` before edits.
    pub orig_fonts_len: usize,
    pub orig_fills_len: usize,
    pub orig_borders_len: usize,
    pub orig_cell_xfs_len: usize,
    /// Monotonic revision incremented on every style mutation (used to commit Save at exact snapshot!).
    pub revision: u64,
    /// Whether any new style definition has been appended since the last committed save.
    pub dirty: bool,
}

/// Immutable snapshot of what a `StyleRegistry` contained at the exact moment a Save started.
#[derive(Clone, Debug)]
pub struct StyleRegistrySnapshotBaseline {
    pub revision: u64,
    pub num_fmt_ids: std::collections::HashSet<u32>,
    pub fonts_len: usize,
    pub fills_len: usize,
    pub borders_len: usize,
    pub cell_xfs_len: usize,
}

impl StyleRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses `styles.xml` via `gear_ooxml::XmlStreamReader` without allocating a DOM.
    pub fn parse_from_reader<R: BufRead>(reader: R) -> Result<Self, GearSpreadsheetError> {
        let mut reg = Self::new();
        let mut xml = XmlStreamReader::new(reader);
        let mut scratch = XmlScratch::new();
        let mut val_buf = String::with_capacity(64);

        #[derive(Clone, Copy, PartialEq, Eq)]
        enum Section {
            None,
            NumFmts,
            Fonts,
            Fills,
            Borders,
            CellXfs,
            Dxfs,
        }

        let mut sec = Section::None;
        let mut cur_font: Option<FontSpec> = None;
        let mut cur_fill: Option<FillSpec> = None;
        let mut cur_border: Option<BorderSpec> = None;
        let mut cur_border_side: Option<&'static str> = None;
        let mut cur_xf: Option<CellXf> = None;

        fn parse_color(scratch: &XmlScratch) -> Option<ColorRef> {
            let mut rgb = None;
            let mut theme = None;
            let mut tint = 0.0f64;
            let mut indexed = None;
            for i in 0..scratch.attr_count() {
                match scratch.attr_name(i) {
                    "rgb" => {
                        let s = scratch.attr_raw_value(i);
                        if let Ok(v) = u32::from_str_radix(s, 16) {
                            rgb = Some(if s.len() == 6 { 0xFF00_0000 | v } else { v });
                        }
                    }
                    "theme" => {
                        theme = scratch.attr_raw_value(i).parse::<u32>().ok();
                    }
                    "tint" => {
                        tint = scratch.attr_raw_value(i).parse::<f64>().unwrap_or(0.0);
                    }
                    "indexed" => {
                        indexed = scratch.attr_raw_value(i).parse::<u32>().ok();
                    }
                    _ => {}
                }
            }
            if let Some(v) = rgb {
                Some(ColorRef::Rgb(v))
            } else if let Some(t) = theme {
                Some(ColorRef::Theme { theme: t, tint })
            } else if let Some(idx) = indexed {
                Some(ColorRef::Indexed(idx))
            } else {
                None
            }
        }

        loop {
            let ev = xml.next_borrowed(&mut scratch)?;
            match ev {
                BorrowedEvent::Eof => break,
                BorrowedEvent::Start { ns } | BorrowedEvent::Empty { ns }
                    if ns.is_spreadsheetml() || ns == NamespaceId::NONE =>
                {
                    let is_empty = matches!(ev, BorrowedEvent::Empty { .. });
                    let loc = scratch.local_name();
                    match loc {
                        "numFmts" if !is_empty => sec = Section::NumFmts,
                        "fonts" if !is_empty => sec = Section::Fonts,
                        "fills" if !is_empty => sec = Section::Fills,
                        "borders" if !is_empty => sec = Section::Borders,
                        "cellXfs" if !is_empty => sec = Section::CellXfs,
                        "dxfs" if !is_empty => sec = Section::Dxfs,
                        "numFmt" if sec == Section::NumFmts => {
                            let mut id = None;
                            let mut code = None;
                            for i in 0..scratch.attr_count() {
                                match scratch.attr_name(i) {
                                    "numFmtId" => id = scratch.attr_raw_value(i).parse::<u32>().ok(),
                                    "formatCode" => {
                                        code = Some(scratch.attr_value(i, &mut val_buf)?.to_string());
                                    }
                                    _ => {}
                                }
                            }
                            if let (Some(id), Some(code)) = (id, code) {
                                reg.custom_num_fmts.insert(id, code);
                            }
                        }
                        "font" if sec == Section::Fonts => {
                            if is_empty {
                                reg.fonts.push(FontSpec::default());
                            } else {
                                cur_font = Some(FontSpec::default());
                            }
                        }
                        "b" if cur_font.is_some() => {
                            let val = (0..scratch.attr_count())
                                .find(|&i| scratch.attr_name(i) == "val")
                                .map(|i| scratch.attr_raw_value(i) != "0")
                                .unwrap_or(true);
                            if let Some(f) = cur_font.as_mut() {
                                f.bold = val;
                            }
                        }
                        "i" if cur_font.is_some() => {
                            let val = (0..scratch.attr_count())
                                .find(|&i| scratch.attr_name(i) == "val")
                                .map(|i| scratch.attr_raw_value(i) != "0")
                                .unwrap_or(true);
                            if let Some(f) = cur_font.as_mut() {
                                f.italic = val;
                            }
                        }
                        "u" if cur_font.is_some() => {
                            let val = (0..scratch.attr_count())
                                .find(|&i| scratch.attr_name(i) == "val")
                                .map(|i| scratch.attr_raw_value(i) != "none")
                                .unwrap_or(true);
                            if let Some(f) = cur_font.as_mut() {
                                f.underline = val;
                            }
                        }
                        "strike" if cur_font.is_some() => {
                            if let Some(f) = cur_font.as_mut() {
                                f.strike = true;
                            }
                        }
                        "sz" if cur_font.is_some() => {
                            for i in 0..scratch.attr_count() {
                                if scratch.attr_name(i) == "val" {
                                    if let Ok(sz) = scratch.attr_raw_value(i).parse::<f64>() {
                                        if let Some(f) = cur_font.as_mut() {
                                            f.size_pt = Some(sz);
                                        }
                                    }
                                }
                            }
                        }
                        "name" if cur_font.is_some() => {
                            for i in 0..scratch.attr_count() {
                                if scratch.attr_name(i) == "val" {
                                    let n = scratch.attr_value(i, &mut val_buf)?.to_string();
                                    if let Some(f) = cur_font.as_mut() {
                                        f.name = Some(n);
                                    }
                                }
                            }
                        }
                        "color" if cur_font.is_some() => {
                            if let Some(f) = cur_font.as_mut() {
                                f.color = parse_color(&scratch);
                            }
                        }
                        "fill" if sec == Section::Fills => {
                            if is_empty {
                                reg.fills.push(FillSpec::default());
                            } else {
                                cur_fill = Some(FillSpec::default());
                            }
                        }
                        "patternFill" if cur_fill.is_some() => {
                            for i in 0..scratch.attr_count() {
                                if scratch.attr_name(i) == "patternType" {
                                    if let Some(fl) = cur_fill.as_mut() {
                                        fl.pattern_type =
                                            Some(scratch.attr_raw_value(i).to_string());
                                    }
                                }
                            }
                        }
                        "fgColor" if cur_fill.is_some() => {
                            if let Some(fl) = cur_fill.as_mut() {
                                fl.fg_color = parse_color(&scratch);
                            }
                        }
                        "bgColor" if cur_fill.is_some() => {
                            if let Some(fl) = cur_fill.as_mut() {
                                fl.bg_color = parse_color(&scratch);
                            }
                        }
                        "border" if sec == Section::Borders => {
                            if is_empty {
                                reg.borders.push(BorderSpec::default());
                            } else {
                                cur_border = Some(BorderSpec::default());
                            }
                        }
                        "left" | "right" | "top" | "bottom" if cur_border.is_some() => {
                            let side_name = match loc {
                                "left" => "left",
                                "right" => "right",
                                "top" => "top",
                                _ => "bottom",
                            };
                            let style_str = (0..scratch.attr_count())
                                .find(|&i| scratch.attr_name(i) == "style")
                                .map(|i| scratch.attr_raw_value(i).to_string());
                            if let Some(st) = style_str {
                                let side = BorderSideSpec {
                                    style: st,
                                    color: None,
                                };
                                if let Some(b) = cur_border.as_mut() {
                                    match side_name {
                                        "left" => b.left = Some(side),
                                        "right" => b.right = Some(side),
                                        "top" => b.top = Some(side),
                                        _ => b.bottom = Some(side),
                                    }
                                }
                            }
                            if !is_empty {
                                cur_border_side = Some(side_name);
                            }
                        }
                        "color" if cur_border.is_some() && cur_border_side.is_some() => {
                            if let (Some(b), Some(sn), Some(c)) =
                                (cur_border.as_mut(), cur_border_side, parse_color(&scratch))
                            {
                                let slot = match sn {
                                    "left" => b.left.as_mut(),
                                    "right" => b.right.as_mut(),
                                    "top" => b.top.as_mut(),
                                    _ => b.bottom.as_mut(),
                                };
                                if let Some(s) = slot {
                                    s.color = Some(c);
                                }
                            }
                        }
                        "xf" if sec == Section::CellXfs => {
                            let mut xf = CellXf::default();
                            for i in 0..scratch.attr_count() {
                                let v = scratch.attr_raw_value(i);
                                match scratch.attr_name(i) {
                                    "numFmtId" => xf.num_fmt_id = v.parse().unwrap_or(0),
                                    "fontId" => xf.font_id = v.parse().unwrap_or(0),
                                    "fillId" => xf.fill_id = v.parse().unwrap_or(0),
                                    "borderId" => xf.border_id = v.parse().unwrap_or(0),
                                    "xfId" => xf.xf_id = v.parse().unwrap_or(0),
                                    "applyNumberFormat" => xf.apply_number_format = v == "1" || v == "true",
                                    "applyFont" => xf.apply_font = v == "1" || v == "true",
                                    "applyFill" => xf.apply_fill = v == "1" || v == "true",
                                    "applyBorder" => xf.apply_border = v == "1" || v == "true",
                                    "applyAlignment" => xf.apply_alignment = v == "1" || v == "true",
                                    _ => {}
                                }
                            }
                            if is_empty {
                                reg.cell_xfs.push(xf);
                            } else {
                                cur_xf = Some(xf);
                            }
                        }
                        "alignment" if cur_xf.is_some() => {
                            let mut al = AlignmentSpec::default();
                            for i in 0..scratch.attr_count() {
                                let v = scratch.attr_raw_value(i);
                                match scratch.attr_name(i) {
                                    "horizontal" => al.horizontal = Some(v.to_string()),
                                    "vertical" => al.vertical = Some(v.to_string()),
                                    "wrapText" => al.wrap_text = v == "1" || v == "true",
                                    "indent" => al.indent = v.parse().unwrap_or(0),
                                    "textRotation" => al.text_rotation = v.parse().unwrap_or(0),
                                    "shrinkToFit" => al.shrink_to_fit = v == "1" || v == "true",
                                    _ => {}
                                }
                            }
                            if let Some(xf) = cur_xf.as_mut() {
                                xf.alignment = Some(al);
                            }
                        }
                        "protection" if cur_xf.is_some() => {
                            let mut pr = ProtectionSpec::default();
                            for i in 0..scratch.attr_count() {
                                let v = scratch.attr_raw_value(i);
                                match scratch.attr_name(i) {
                                    "locked" => pr.locked = Some(v == "1" || v == "true"),
                                    "hidden" => pr.hidden = Some(v == "1" || v == "true"),
                                    _ => {}
                                }
                            }
                            if let Some(xf) = cur_xf.as_mut() {
                                xf.protection = Some(pr);
                            }
                        }
                        "dxf" if sec == Section::Dxfs => {
                            reg.dxf_count += 1;
                        }
                        _ => {}
                    }
                }
                BorrowedEvent::End { ns } if ns.is_spreadsheetml() || ns == NamespaceId::NONE => {
                    match scratch.local_name() {
                        "numFmts" | "fonts" | "fills" | "borders" | "cellXfs" | "dxfs" => {
                            sec = Section::None;
                        }
                        "font" if cur_font.is_some() => {
                            reg.fonts.push(cur_font.take().unwrap());
                        }
                        "fill" if cur_fill.is_some() => {
                            reg.fills.push(cur_fill.take().unwrap());
                        }
                        "border" if cur_border.is_some() => {
                            reg.borders.push(cur_border.take().unwrap());
                        }
                        "left" | "right" | "top" | "bottom" => {
                            cur_border_side = None;
                        }
                        "xf" if cur_xf.is_some() => {
                            reg.cell_xfs.push(cur_xf.take().unwrap());
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }

        reg.orig_num_fmt_ids = reg.custom_num_fmts.keys().copied().collect();
        reg.orig_fonts_len = reg.fonts.len();
        reg.orig_fills_len = reg.fills.len();
        reg.orig_borders_len = reg.borders.len();
        reg.orig_cell_xfs_len = reg.cell_xfs.len();
        reg.dirty = false;
        Ok(reg)
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Captures the exact baseline written by an in-flight Save snapshot.
    pub fn snapshot_baseline(&self) -> StyleRegistrySnapshotBaseline {
        StyleRegistrySnapshotBaseline {
            revision: self.revision,
            num_fmt_ids: self.custom_num_fmts.keys().copied().collect(),
            fonts_len: self.fonts.len(),
            fills_len: self.fills.len(),
            borders_len: self.borders.len(),
            cell_xfs_len: self.cell_xfs.len(),
        }
    }

    /// Commits ONLY the entries present in `saved` so any style interned concurrently DURING
    /// Save remains dirty and will be appended on the next Save!
    pub fn mark_saved_snapshot(&mut self, saved: &StyleRegistrySnapshotBaseline) {
        self.orig_num_fmt_ids = saved.num_fmt_ids.clone();
        self.orig_fonts_len = saved.fonts_len;
        self.orig_fills_len = saved.fills_len;
        self.orig_borders_len = saved.borders_len;
        self.orig_cell_xfs_len = saved.cell_xfs_len;
        self.dirty = self.revision != saved.revision
            || self.fonts.len() > self.orig_fonts_len
            || self.fills.len() > self.orig_fills_len
            || self.borders.len() > self.orig_borders_len
            || self.cell_xfs.len() > self.orig_cell_xfs_len
            || self
                .custom_num_fmts
                .keys()
                .any(|id| !self.orig_num_fmt_ids.contains(id));
    }

    /// Called after a committed save (`InPlace` / `SaveAsRebind`) when no concurrent styles arrived.
    pub fn mark_saved(&mut self) {
        let snap = self.snapshot_baseline();
        self.mark_saved_snapshot(&snap);
    }

    /// Verifies that every `cellXf` and every referenced `style_idx` resolves to defined entries.
    pub fn validate_all_style_ids<I: IntoIterator<Item = u32>>(
        &self,
        referenced_xfs: I,
    ) -> Result<(), GearSpreadsheetError> {
        for (idx, xf) in self.cell_xfs.iter().enumerate() {
            if !self.fonts.is_empty() && (xf.font_id as usize) >= self.fonts.len() {
                return Err(GearSpreadsheetError::SaveFailed(format!(
                    "cellXf[{idx}] references undefined fontId={} (fonts.len={})",
                    xf.font_id,
                    self.fonts.len()
                )));
            }
            if !self.fills.is_empty() && (xf.fill_id as usize) >= self.fills.len() {
                return Err(GearSpreadsheetError::SaveFailed(format!(
                    "cellXf[{idx}] references undefined fillId={} (fills.len={})",
                    xf.fill_id,
                    self.fills.len()
                )));
            }
            if !self.borders.is_empty() && (xf.border_id as usize) >= self.borders.len() {
                return Err(GearSpreadsheetError::SaveFailed(format!(
                    "cellXf[{idx}] references undefined borderId={} (borders.len={})",
                    xf.border_id,
                    self.borders.len()
                )));
            }
            if xf.num_fmt_id >= 164 && !self.custom_num_fmts.contains_key(&xf.num_fmt_id) {
                return Err(GearSpreadsheetError::SaveFailed(format!(
                    "cellXf[{idx}] references undefined custom numFmtId={}",
                    xf.num_fmt_id
                )));
            }
        }
        for s_idx in referenced_xfs {
            if s_idx > 0 && (s_idx as usize) >= self.cell_xfs.len() {
                return Err(GearSpreadsheetError::SaveFailed(format!(
                    "cell references undefined style index s={s_idx} (cellXfs.len={})",
                    self.cell_xfs.len()
                )));
            }
        }
        Ok(())
    }

    /// Interns a number format code (built-in ECMA-376 IDs 0..49 or append-only custom ID >= 164).
    pub fn intern_num_fmt(&mut self, format_code: &str) -> u32 {
        let trimmed = format_code.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("general") {
            return 0;
        }
        // Standard ECMA-376 built-in numFmtId mapping
        let builtin = match trimmed {
            "0" => Some(1),
            "0.00" => Some(2),
            "#,##0" => Some(3),
            "#,##0.00" => Some(4),
            "0%" => Some(9),
            "0.00%" => Some(10),
            "0.00E+00" => Some(11),
            "# ?/?" => Some(12),
            "# ??/??" => Some(13),
            "mm-dd-yy" => Some(14),
            "d-mmm-yy" => Some(15),
            "d-mmm" => Some(16),
            "mmm-yy" => Some(17),
            "h:mm AM/PM" => Some(18),
            "h:mm:ss AM/PM" => Some(19),
            "h:mm" => Some(20),
            "h:mm:ss" => Some(21),
            "m/d/yy h:mm" => Some(22),
            "@" => Some(49),
            _ => None,
        };
        if let Some(id) = builtin {
            return id;
        }
        // Reuse existing custom numFmt if semantically identical
        if let Some((&id, _)) = self.custom_num_fmts.iter().find(|(_, v)| v.as_str() == trimmed) {
            return id;
        }
        let next_id = self
            .custom_num_fmts
            .keys()
            .copied()
            .max()
            .unwrap_or(163)
            .max(163)
            + 1;
        self.custom_num_fmts.insert(next_id, trimmed.to_string());
        self.revision = self.revision.wrapping_add(1);
        self.dirty = true;
        next_id
    }

    /// Append-only font interning (never modifies existing indices `0..orig_fonts_len`).
    pub fn intern_font(&mut self, spec: FontSpec) -> u32 {
        if let Some(idx) = self.fonts.iter().position(|f| f == &spec) {
            return idx as u32;
        }
        let id = self.fonts.len() as u32;
        self.fonts.push(spec);
        self.revision = self.revision.wrapping_add(1);
        self.dirty = true;
        id
    }

    /// Append-only fill interning (preserves Excel's mandatory reserved fills 0=none, 1=gray125).
    pub fn intern_fill(&mut self, spec: FillSpec) -> u32 {
        if self.fills.is_empty() {
            self.fills.push(FillSpec {
                pattern_type: Some("none".to_string()),
                fg_color: None,
                bg_color: None,
            });
            self.revision = self.revision.wrapping_add(1);
            self.dirty = true;
        }
        if self.fills.len() == 1 {
            self.fills.push(FillSpec {
                pattern_type: Some("gray125".to_string()),
                fg_color: None,
                bg_color: None,
            });
            self.revision = self.revision.wrapping_add(1);
            self.dirty = true;
        }
        if let Some(idx) = self.fills.iter().position(|f| f == &spec) {
            return idx as u32;
        }
        let id = self.fills.len() as u32;
        self.fills.push(spec);
        self.revision = self.revision.wrapping_add(1);
        self.dirty = true;
        id
    }

    /// Append-only border interning (never modifies existing indices `0..orig_borders_len`).
    pub fn intern_border(&mut self, spec: BorderSpec) -> u32 {
        if self.borders.is_empty() {
            self.borders.push(BorderSpec::default());
            self.revision = self.revision.wrapping_add(1);
            self.dirty = true;
        }
        if let Some(idx) = self.borders.iter().position(|b| b == &spec) {
            return idx as u32;
        }
        let id = self.borders.len() as u32;
        self.borders.push(spec);
        self.revision = self.revision.wrapping_add(1);
        self.dirty = true;
        id
    }

    /// Append-only `CellXf` interning with semantic deduplication (never renumbers old indices).
    pub fn intern_cell_xf(&mut self, xf: CellXf) -> u32 {
        if self.cell_xfs.is_empty() {
            self.cell_xfs.push(CellXf::default());
            self.revision = self.revision.wrapping_add(1);
            self.dirty = true;
        }
        if let Some(idx) = self.cell_xfs.iter().position(|x| x == &xf) {
            return idx as u32;
        }
        let id = self.cell_xfs.len() as u32;
        self.cell_xfs.push(xf);
        self.revision = self.revision.wrapping_add(1);
        self.dirty = true;
        id
    }

    pub fn get_xf(&self, style_idx: u32) -> Option<&CellXf> {
        self.cell_xfs.get(style_idx as usize)
    }

    pub fn font_for_xf(&self, style_idx: u32) -> Option<&FontSpec> {
        let xf = self.get_xf(style_idx)?;
        self.fonts.get(xf.font_id as usize)
    }

    pub fn fill_for_xf(&self, style_idx: u32) -> Option<&FillSpec> {
        let xf = self.get_xf(style_idx)?;
        self.fills.get(xf.fill_id as usize)
    }

    pub fn border_for_xf(&self, style_idx: u32) -> Option<&BorderSpec> {
        let xf = self.get_xf(style_idx)?;
        self.borders.get(xf.border_id as usize)
    }

    pub fn num_fmt_code_for_xf(&self, style_idx: u32) -> Option<&str> {
        let xf = self.get_xf(style_idx)?;
        crate::numfmt::resolve_num_fmt_code(xf.num_fmt_id, &self.custom_num_fmts)
    }

    /// Appends a new `CellXf` without renumbering any existing style index!
    pub fn append_xf(&mut self, xf: CellXf) -> u32 {
        self.intern_cell_xf(xf)
    }
}

fn ptag(prefix: Option<&str>, local: &str) -> String {
    match prefix {
        Some(p) if !p.is_empty() => format!("{p}:{local}"),
        _ => local.to_string(),
    }
}

fn serialize_color_xml_prefixed(prefix: Option<&str>, tag: &str, c: &ColorRef) -> String {
    let t = ptag(prefix, tag);
    match c {
        ColorRef::Auto => format!("<{t} auto=\"1\"/>"),
        ColorRef::Rgb(argb) => format!("<{t} rgb=\"{:08X}\"/>", argb),
        ColorRef::Theme { theme, tint } => {
            if tint.abs() > 1e-6 {
                format!("<{t} theme=\"{theme}\" tint=\"{tint:.6}\"/>")
            } else {
                format!("<{t} theme=\"{theme}\"/>")
            }
        }
        ColorRef::Indexed(idx) => format!("<{t} indexed=\"{idx}\"/>"),
    }
}

fn serialize_font_xml(f: &FontSpec) -> String {
    serialize_font_xml_prefixed(None, f)
}

fn serialize_font_xml_prefixed(prefix: Option<&str>, f: &FontSpec) -> String {
    let font_t = ptag(prefix, "font");
    let mut s = format!("<{font_t}>");
    if f.bold {
        s.push_str(&format!("<{}/>", ptag(prefix, "b")));
    }
    if f.italic {
        s.push_str(&format!("<{}/>", ptag(prefix, "i")));
    }
    if f.strike {
        s.push_str(&format!("<{}/>", ptag(prefix, "strike")));
    }
    if f.underline {
        s.push_str(&format!("<{}/>", ptag(prefix, "u")));
    }
    if let Some(sz) = f.size_pt {
        s.push_str(&format!("<{} val=\"{sz}\"/>", ptag(prefix, "sz")));
    }
    if let Some(ref c) = f.color {
        s.push_str(&serialize_color_xml_prefixed(prefix, "color", c));
    }
    if let Some(ref name) = f.name {
        s.push_str(&format!(
            "<{} val=\"{}\"/>",
            ptag(prefix, "name"),
            gear_ooxml::escape_xml_attr(name)
        ));
    }
    s.push_str(&format!("</{font_t}>"));
    s
}

fn serialize_fill_xml(f: &FillSpec) -> String {
    serialize_fill_xml_prefixed(None, f)
}

fn serialize_fill_xml_prefixed(prefix: Option<&str>, f: &FillSpec) -> String {
    let fill_t = ptag(prefix, "fill");
    let pf_t = ptag(prefix, "patternFill");
    let pat = f.pattern_type.as_deref().unwrap_or("none");
    if f.fg_color.is_none() && f.bg_color.is_none() {
        return format!(
            "<{fill_t}><{pf_t} patternType=\"{}\"/></{fill_t}>",
            gear_ooxml::escape_xml_attr(pat)
        );
    }
    let mut s = format!(
        "<{fill_t}><{pf_t} patternType=\"{}\">",
        gear_ooxml::escape_xml_attr(pat)
    );
    if let Some(ref fg) = f.fg_color {
        s.push_str(&serialize_color_xml_prefixed(prefix, "fgColor", fg));
    }
    if let Some(ref bg) = f.bg_color {
        s.push_str(&serialize_color_xml_prefixed(prefix, "bgColor", bg));
    }
    s.push_str(&format!("</{pf_t}></{fill_t}>"));
    s
}

fn serialize_border_side_xml_prefixed(
    prefix: Option<&str>,
    side: &str,
    spec: Option<&BorderSideSpec>,
) -> String {
    let t = ptag(prefix, side);
    match spec {
        None => format!("<{t}/>"),
        Some(b) if b.style.is_empty() || b.style == "none" => format!("<{t}/>"),
        Some(b) => {
            if let Some(ref c) = b.color {
                format!(
                    "<{t} style=\"{}\">{}</{t}>",
                    gear_ooxml::escape_xml_attr(&b.style),
                    serialize_color_xml_prefixed(prefix, "color", c)
                )
            } else {
                format!("<{t} style=\"{}\"/>", gear_ooxml::escape_xml_attr(&b.style))
            }
        }
    }
}

fn serialize_border_xml(b: &BorderSpec) -> String {
    serialize_border_xml_prefixed(None, b)
}

fn serialize_border_xml_prefixed(prefix: Option<&str>, b: &BorderSpec) -> String {
    let border_t = ptag(prefix, "border");
    let diag_t = ptag(prefix, "diagonal");
    format!(
        "<{border_t}>{}{}{}{}<{diag_t}/></{border_t}>",
        serialize_border_side_xml_prefixed(prefix, "left", b.left.as_ref()),
        serialize_border_side_xml_prefixed(prefix, "right", b.right.as_ref()),
        serialize_border_side_xml_prefixed(prefix, "top", b.top.as_ref()),
        serialize_border_side_xml_prefixed(prefix, "bottom", b.bottom.as_ref()),
    )
}

fn serialize_xf_xml(xf: &CellXf) -> String {
    serialize_xf_xml_prefixed(None, xf)
}

fn serialize_xf_xml_prefixed(prefix: Option<&str>, xf: &CellXf) -> String {
    let xf_t = ptag(prefix, "xf");
    let mut s = format!(
        "<{xf_t} numFmtId=\"{}\" fontId=\"{}\" fillId=\"{}\" borderId=\"{}\" xfId=\"{}\"",
        xf.num_fmt_id, xf.font_id, xf.fill_id, xf.border_id, xf.xf_id
    );
    if xf.apply_number_format || xf.num_fmt_id != 0 {
        s.push_str(" applyNumberFormat=\"1\"");
    }
    if xf.apply_font || xf.font_id != 0 {
        s.push_str(" applyFont=\"1\"");
    }
    if xf.apply_fill || xf.fill_id != 0 {
        s.push_str(" applyFill=\"1\"");
    }
    if xf.apply_border || xf.border_id != 0 {
        s.push_str(" applyBorder=\"1\"");
    }
    if xf.apply_alignment || xf.alignment.is_some() {
        s.push_str(" applyAlignment=\"1\"");
    }
    if xf.alignment.is_none() && xf.protection.is_none() {
        s.push_str("/>");
        return s;
    }
    s.push('>');
    if let Some(ref al) = xf.alignment {
        let al_t = ptag(prefix, "alignment");
        s.push_str(&format!("<{al_t}"));
        if let Some(ref h) = al.horizontal {
            s.push_str(&format!(" horizontal=\"{}\"", gear_ooxml::escape_xml_attr(h)));
        }
        if let Some(ref v) = al.vertical {
            s.push_str(&format!(" vertical=\"{}\"", gear_ooxml::escape_xml_attr(v)));
        }
        if al.wrap_text {
            s.push_str(" wrapText=\"1\"");
        }
        if al.indent > 0 {
            s.push_str(&format!(" indent=\"{}\"", al.indent));
        }
        if al.text_rotation != 0 {
            s.push_str(&format!(" textRotation=\"{}\"", al.text_rotation));
        }
        if al.shrink_to_fit {
            s.push_str(" shrinkToFit=\"1\"");
        }
        s.push_str("/>");
    }
    if let Some(ref pr) = xf.protection {
        let pr_t = ptag(prefix, "protection");
        s.push_str(&format!("<{pr_t}"));
        if let Some(l) = pr.locked {
            s.push_str(&format!(" locked=\"{}\"", if l { 1 } else { 0 }));
        }
        if let Some(h) = pr.hidden {
            s.push_str(&format!(" hidden=\"{}\"", if h { 1 } else { 0 }));
        }
        s.push_str("/>");
    }
    s.push_str(&format!("</{xf_t}>"));
    s
}

fn is_sml_style_ns(uri: Option<&str>) -> bool {
    gear_ooxml::is_spreadsheetml_ns(uri)
}

fn style_local_name(qname: &str) -> &str {
    qname.rsplit_once(':').map(|(_, l)| l).unwrap_or(qname)
}

fn style_tag_prefix(qname: &str) -> Option<&str> {
    qname.split_once(':').map(|(p, _)| p)
}

/// Schema order rank of top-level children of `<styleSheet>` (ECMA-376 §18.8.39).
fn stylesheet_section_rank(local: &str) -> usize {
    match local {
        "numFmts" => 0,
        "fonts" => 1,
        "fills" => 2,
        "borders" => 3,
        "cellStyleXfs" => 4,
        "cellXfs" => 5,
        "cellStyles" => 6,
        "dxfs" => 7,
        "tableStyles" => 8,
        "colors" => 9,
        "extLst" => 10,
        _ => 11,
    }
}

/// Rewrites an opening/self-closing section tag `<p:tag ...>` to have `count="new_count"`
/// and always emit an open tag `<p:tag ...>` (converting `<p:tag/>` when needed).
fn write_section_open_with_count<W: std::io::Write + ?Sized>(
    out: &mut W,
    qname: &str,
    attrs: &[gear_ooxml::XmlAttr],
    new_count: usize,
) -> std::io::Result<()> {
    write!(out, "<{qname}")?;
    let mut wrote_count = false;
    for a in attrs {
        if a.name == "count" {
            write!(out, " count=\"{new_count}\"")?;
            wrote_count = true;
        } else {
            write!(
                out,
                " {}=\"{}\"",
                a.name,
                gear_ooxml::escape_xml_attr(&a.value)
            )?;
        }
    }
    if !wrote_count {
        write!(out, " count=\"{new_count}\"")?;
    }
    write!(out, ">")
}

/// **P0 Namespace-Aware Lossless Streaming `xl/styles.xml` Patcher**:
/// - Parses `styles.xml` with `gear_ooxml::XmlStreamReader` (handles prefixed namespaces like `x:`,
///   `sml:`, self-closing `<fonts/>`/`<cellXfs/>`, single/double-quoted attributes, and missing sections).
/// - Inserts missing sections in strict ECMA-376 §18.8.39 order (`numFmts` → `fonts` → `fills` →
///   `borders` → `cellStyleXfs` → `cellXfs` → `cellStyles` → `dxfs` → `tableStyles` → `colors` → `extLst`).
/// - Preserves 100% of untouched bytes (theme/tint, `cellStyleXfs`, `cellStyles`, `dxfs`, `tableStyles`, `extLst`).
/// - Never ignores patch failures; validates all style IDs before writing.
pub fn patch_styles_xml_streaming<R: BufRead, W: std::io::Write + ?Sized>(
    input: R,
    out: &mut W,
    reg: &StyleRegistry,
) -> Result<(), GearSpreadsheetError> {
    use gear_ooxml::XmlEvent;

    reg.validate_all_style_ids(std::iter::empty())?;

    let mut new_num_fmts: Vec<(u32, &String)> = reg
        .custom_num_fmts
        .iter()
        .filter(|(id, _)| !reg.orig_num_fmt_ids.contains(id))
        .map(|(&id, code)| (id, code))
        .collect();
    new_num_fmts.sort_by_key(|(id, _)| *id);

    let need_num_fmts = !new_num_fmts.is_empty();
    let need_fonts = reg.fonts.len() > reg.orig_fonts_len;
    let need_fills = reg.fills.len() > reg.orig_fills_len;
    let need_borders = reg.borders.len() > reg.orig_borders_len;
    let need_cell_xfs = reg.cell_xfs.len() > reg.orig_cell_xfs_len;

    let build_appended = |sec: &str, prefix: Option<&str>| -> String {
        let mut s = String::new();
        match sec {
            "numFmts" => {
                let t = ptag(prefix, "numFmt");
                for (id, code) in &new_num_fmts {
                    s.push_str(&format!(
                        "<{t} numFmtId=\"{id}\" formatCode=\"{}\"/>",
                        gear_ooxml::escape_xml_attr(code)
                    ));
                }
            }
            "fonts" => {
                for f in &reg.fonts[reg.orig_fonts_len..] {
                    s.push_str(&serialize_font_xml_prefixed(prefix, f));
                }
            }
            "fills" => {
                for f in &reg.fills[reg.orig_fills_len..] {
                    s.push_str(&serialize_fill_xml_prefixed(prefix, f));
                }
            }
            "borders" => {
                for b in &reg.borders[reg.orig_borders_len..] {
                    s.push_str(&serialize_border_xml_prefixed(prefix, b));
                }
            }
            "cellXfs" => {
                for xf in &reg.cell_xfs[reg.orig_cell_xfs_len..] {
                    s.push_str(&serialize_xf_xml_prefixed(prefix, xf));
                }
            }
            _ => {}
        }
        s
    };

    let section_count = |sec: &str| -> usize {
        match sec {
            "numFmts" => reg.custom_num_fmts.len(),
            "fonts" => reg.fonts.len(),
            "fills" => reg.fills.len(),
            "borders" => reg.borders.len(),
            "cellXfs" => reg.cell_xfs.len(),
            _ => 0,
        }
    };

    let section_needed = |sec: &str| -> bool {
        match sec {
            "numFmts" => need_num_fmts,
            "fonts" => need_fonts,
            "fills" => need_fills,
            "borders" => need_borders,
            "cellXfs" => need_cell_xfs,
            _ => false,
        }
    };

    let mut emitted = [false; 6]; // indexed by stylesheet_section_rank for 0..=5
    let flush_missing_before = |out: &mut W,
                                target_rank: usize,
                                prefix: Option<&str>,
                                emitted: &mut [bool; 6]|
     -> Result<(), GearSpreadsheetError> {
        for &(rank, name) in &[
            (0usize, "numFmts"),
            (1usize, "fonts"),
            (2usize, "fills"),
            (3usize, "borders"),
            (5usize, "cellXfs"),
        ] {
            if rank < target_rank && !emitted[rank] && section_needed(name) {
                let tag = ptag(prefix, name);
                let body = build_appended(name, prefix);
                let cnt = section_count(name);
                write!(out, "<{tag} count=\"{cnt}\">{body}</{tag}>")
                    .map_err(|e| GearSpreadsheetError::SaveFailed(e.to_string()))?;
                emitted[rank] = true;
            }
        }
        Ok(())
    };

    let mut reader = XmlStreamReader::new(input);
    let mut saw_stylesheet = false;
    let mut root_prefix: Option<String> = None;
    let mut depth = 0usize;
    let mut active_patch_section: Option<(String, Option<String>)> = None;

    loop {
        let ev = reader.next_event()?;
        match ev {
            XmlEvent::Eof => break,

            XmlEvent::Start {
                ref qname,
                ref namespace_uri,
                ref attrs,
                ref raw,
            } => {
                let is_sml = is_sml_style_ns(namespace_uri.as_deref());
                let local = style_local_name(qname);
                if depth == 0 && is_sml && local == "styleSheet" {
                    saw_stylesheet = true;
                    root_prefix = style_tag_prefix(qname).map(str::to_string);
                    out.write_all(raw)?;
                    depth = 1;
                    continue;
                }
                if depth == 1 && is_sml {
                    let rank = stylesheet_section_rank(local);
                    flush_missing_before(out, rank, root_prefix.as_deref(), &mut emitted)?;
                    if rank < 6 && section_needed(local) {
                        emitted[rank] = true;
                        let sec_prefix = style_tag_prefix(qname)
                            .map(str::to_string)
                            .or_else(|| root_prefix.clone());
                        write_section_open_with_count(out, qname, attrs, section_count(local))?;
                        active_patch_section = Some((local.to_string(), sec_prefix));
                        depth += 1;
                        continue;
                    }
                }
                out.write_all(raw)?;
                depth += 1;
            }

            XmlEvent::Empty {
                ref qname,
                ref namespace_uri,
                ref attrs,
                ref raw,
            } => {
                let is_sml = is_sml_style_ns(namespace_uri.as_deref());
                let local = style_local_name(qname);
                if depth == 0 && is_sml && local == "styleSheet" {
                    // Self-closing `<styleSheet .../>` — expand and emit all needed sections!
                    saw_stylesheet = true;
                    root_prefix = style_tag_prefix(qname).map(str::to_string);
                    let raw_str = String::from_utf8_lossy(raw);
                    let open_str = raw_str.trim_end_matches("/>");
                    write!(out, "{open_str}>")?;
                    flush_missing_before(out, 6, root_prefix.as_deref(), &mut emitted)?;
                    write!(out, "</{qname}>")?;
                    continue;
                }
                if depth == 1 && is_sml {
                    let rank = stylesheet_section_rank(local);
                    flush_missing_before(out, rank, root_prefix.as_deref(), &mut emitted)?;
                    if rank < 6 && section_needed(local) {
                        emitted[rank] = true;
                        let sec_prefix = style_tag_prefix(qname)
                            .map(str::to_string)
                            .or_else(|| root_prefix.clone());
                        write_section_open_with_count(out, qname, attrs, section_count(local))?;
                        let appended = build_appended(local, sec_prefix.as_deref());
                        out.write_all(appended.as_bytes())?;
                        write!(out, "</{qname}>")?;
                        continue;
                    }
                }
                out.write_all(raw)?;
            }

            XmlEvent::End {
                ref qname,
                ref namespace_uri,
                ref raw,
            } => {
                let is_sml = is_sml_style_ns(namespace_uri.as_deref());
                let local = style_local_name(qname);
                depth = depth.saturating_sub(1);
                if depth == 1 && is_sml {
                    if let Some((ref sec_name, ref sec_prefix)) = active_patch_section
                        && sec_name == local
                    {
                        let appended = build_appended(sec_name, sec_prefix.as_deref());
                        out.write_all(appended.as_bytes())?;
                        active_patch_section = None;
                    }
                } else if depth == 0 && is_sml && local == "styleSheet" {
                    flush_missing_before(out, 6, root_prefix.as_deref(), &mut emitted)?;
                }
                out.write_all(raw)?;
            }

            XmlEvent::Text { ref raw } | XmlEvent::CData { ref raw, .. } | XmlEvent::Raw(ref raw) => {
                out.write_all(raw)?;
            }
        }
    }

    if !saw_stylesheet {
        return Err(GearSpreadsheetError::SaveFailed(
            "xl/styles.xml missing <styleSheet> root element".into(),
        ));
    }
    Ok(())
}

/// Writes a valid minimal OOXML `xl/styles.xml` when a source workbook had no styles part.
pub fn write_minimal_styles_xml<W: std::io::Write + ?Sized>(
    out: &mut W,
    reg: &StyleRegistry,
) -> Result<(), GearSpreadsheetError> {
    out.write_all(
        b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
          <styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">",
    )?;
    if !reg.custom_num_fmts.is_empty() {
        let mut sorted: Vec<(u32, &String)> = reg.custom_num_fmts.iter().map(|(&k, v)| (k, v)).collect();
        sorted.sort_by_key(|(k, _)| *k);
        write!(out, "<numFmts count=\"{}\">", sorted.len())?;
        for (id, code) in sorted {
            write!(
                out,
                "<numFmt numFmtId=\"{id}\" formatCode=\"{}\"/>",
                gear_ooxml::escape_xml_attr(code)
            )?;
        }
        out.write_all(b"</numFmts>")?;
    }
    let fonts = if reg.fonts.is_empty() {
        vec![FontSpec::default()]
    } else {
        reg.fonts.clone()
    };
    write!(out, "<fonts count=\"{}\">", fonts.len())?;
    for f in &fonts {
        out.write_all(serialize_font_xml(f).as_bytes())?;
    }
    out.write_all(b"</fonts>")?;

    let fills = if reg.fills.len() < 2 {
        vec![
            FillSpec { pattern_type: Some("none".into()), fg_color: None, bg_color: None },
            FillSpec { pattern_type: Some("gray125".into()), fg_color: None, bg_color: None },
        ]
    } else {
        reg.fills.clone()
    };
    write!(out, "<fills count=\"{}\">", fills.len())?;
    for f in &fills {
        out.write_all(serialize_fill_xml(f).as_bytes())?;
    }
    out.write_all(b"</fills>")?;

    let borders = if reg.borders.is_empty() {
        vec![BorderSpec::default()]
    } else {
        reg.borders.clone()
    };
    write!(out, "<borders count=\"{}\">", borders.len())?;
    for b in &borders {
        out.write_all(serialize_border_xml(b).as_bytes())?;
    }
    out.write_all(b"</borders>")?;

    out.write_all(b"<cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>")?;
    let xfs = if reg.cell_xfs.is_empty() {
        vec![CellXf::default()]
    } else {
        reg.cell_xfs.clone()
    };
    write!(out, "<cellXfs count=\"{}\">", xfs.len())?;
    for xf in &xfs {
        out.write_all(serialize_xf_xml(xf).as_bytes())?;
    }
    out.write_all(b"</cellXfs><cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>")?;
    Ok(())
}
