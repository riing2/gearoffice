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
    /// Whether any new style definition has been appended since the last committed save.
    pub dirty: bool,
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

    /// Called after a committed save (`InPlace` / `SaveAsRebind`) so newly written entries become baseline.
    pub fn mark_saved(&mut self) {
        self.orig_num_fmt_ids = self.custom_num_fmts.keys().copied().collect();
        self.orig_fonts_len = self.fonts.len();
        self.orig_fills_len = self.fills.len();
        self.orig_borders_len = self.borders.len();
        self.orig_cell_xfs_len = self.cell_xfs.len();
        self.dirty = false;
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
            self.dirty = true;
        }
        if self.fills.len() == 1 {
            self.fills.push(FillSpec {
                pattern_type: Some("gray125".to_string()),
                fg_color: None,
                bg_color: None,
            });
            self.dirty = true;
        }
        if let Some(idx) = self.fills.iter().position(|f| f == &spec) {
            return idx as u32;
        }
        let id = self.fills.len() as u32;
        self.fills.push(spec);
        self.dirty = true;
        id
    }

    /// Append-only border interning (never modifies existing indices `0..orig_borders_len`).
    pub fn intern_border(&mut self, spec: BorderSpec) -> u32 {
        if self.borders.is_empty() {
            self.borders.push(BorderSpec::default());
            self.dirty = true;
        }
        if let Some(idx) = self.borders.iter().position(|b| b == &spec) {
            return idx as u32;
        }
        let id = self.borders.len() as u32;
        self.borders.push(spec);
        self.dirty = true;
        id
    }

    /// Append-only `CellXf` interning with semantic deduplication (never renumbers old indices).
    pub fn intern_cell_xf(&mut self, xf: CellXf) -> u32 {
        if self.cell_xfs.is_empty() {
            self.cell_xfs.push(CellXf::default());
            self.dirty = true;
        }
        if let Some(idx) = self.cell_xfs.iter().position(|x| x == &xf) {
            return idx as u32;
        }
        let id = self.cell_xfs.len() as u32;
        self.cell_xfs.push(xf);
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

fn serialize_color_xml(tag: &str, c: &ColorRef) -> String {
    match c {
        ColorRef::Auto => format!("<{tag} auto=\"1\"/>"),
        ColorRef::Rgb(argb) => format!("<{tag} rgb=\"{:08X}\"/>", argb),
        ColorRef::Theme { theme, tint } => {
            if tint.abs() > 1e-6 {
                format!("<{tag} theme=\"{theme}\" tint=\"{tint:.6}\"/>")
            } else {
                format!("<{tag} theme=\"{theme}\"/>")
            }
        }
        ColorRef::Indexed(idx) => format!("<{tag} indexed=\"{idx}\"/>"),
    }
}

fn serialize_font_xml(f: &FontSpec) -> String {
    let mut s = String::from("<font>");
    if f.bold {
        s.push_str("<b/>");
    }
    if f.italic {
        s.push_str("<i/>");
    }
    if f.strike {
        s.push_str("<strike/>");
    }
    if f.underline {
        s.push_str("<u/>");
    }
    if let Some(sz) = f.size_pt {
        s.push_str(&format!("<sz val=\"{sz}\"/>"));
    }
    if let Some(ref c) = f.color {
        s.push_str(&serialize_color_xml("color", c));
    }
    if let Some(ref name) = f.name {
        s.push_str(&format!("<name val=\"{}\"/>", gear_ooxml::escape_xml_attr(name)));
    }
    s.push_str("</font>");
    s
}

fn serialize_fill_xml(f: &FillSpec) -> String {
    let pat = f.pattern_type.as_deref().unwrap_or("none");
    if f.fg_color.is_none() && f.bg_color.is_none() {
        return format!("<fill><patternFill patternType=\"{}\"/></fill>", gear_ooxml::escape_xml_attr(pat));
    }
    let mut s = format!("<fill><patternFill patternType=\"{}\">", gear_ooxml::escape_xml_attr(pat));
    if let Some(ref fg) = f.fg_color {
        s.push_str(&serialize_color_xml("fgColor", fg));
    }
    if let Some(ref bg) = f.bg_color {
        s.push_str(&serialize_color_xml("bgColor", bg));
    }
    s.push_str("</patternFill></fill>");
    s
}

fn serialize_border_side_xml(side: &str, spec: Option<&BorderSideSpec>) -> String {
    match spec {
        None => format!("<{side}/>"),
        Some(b) if b.style.is_empty() || b.style == "none" => format!("<{side}/>"),
        Some(b) => {
            if let Some(ref c) = b.color {
                format!(
                    "<{side} style=\"{}\">{}</{side}>",
                    gear_ooxml::escape_xml_attr(&b.style),
                    serialize_color_xml("color", c)
                )
            } else {
                format!("<{side} style=\"{}\"/>", gear_ooxml::escape_xml_attr(&b.style))
            }
        }
    }
}

fn serialize_border_xml(b: &BorderSpec) -> String {
    format!(
        "<border>{}{}{}{}<diagonal/></border>",
        serialize_border_side_xml("left", b.left.as_ref()),
        serialize_border_side_xml("right", b.right.as_ref()),
        serialize_border_side_xml("top", b.top.as_ref()),
        serialize_border_side_xml("bottom", b.bottom.as_ref()),
    )
}

fn serialize_xf_xml(xf: &CellXf) -> String {
    let mut s = format!(
        "<xf numFmtId=\"{}\" fontId=\"{}\" fillId=\"{}\" borderId=\"{}\" xfId=\"{}\"",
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
        s.push_str("<alignment");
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
        s.push_str("<protection");
        if let Some(l) = pr.locked {
            s.push_str(&format!(" locked=\"{}\"", if l { 1 } else { 0 }));
        }
        if let Some(h) = pr.hidden {
            s.push_str(&format!(" hidden=\"{}\"", if h { 1 } else { 0 }));
        }
        s.push_str("/>");
    }
    s.push_str("</xf>");
    s
}

/// Replaces `count="N"` on the opening tag `<tag ...>` (or inserts it if absent) and appends
/// `appended_xml` right before `</tag>`. Preserves 100% of original child elements untouched!
fn patch_style_section(xml: &mut String, tag: &str, new_count: usize, appended_xml: &str) -> bool {
    if appended_xml.is_empty() {
        return true;
    }
    let open_pat = format!("<{tag}");
    let close_pat = format!("</{tag}>");
    let Some(open_start) = xml.find(&open_pat) else {
        return false;
    };
    let Some(open_end_rel) = xml[open_start..].find('>') else {
        return false;
    };
    let open_end = open_start + open_end_rel;
    let is_self_closing = xml.as_bytes().get(open_end.saturating_sub(1)) == Some(&b'/');

    // Update or add `count="..."` attribute on `<tag ...>`
    let open_tag_orig = xml[open_start..=open_end].to_string();
    let updated_open = if let Some(c_pos) = open_tag_orig.find("count=\"") {
        let val_start = c_pos + 7;
        if let Some(val_end_rel) = open_tag_orig[val_start..].find('"') {
            format!(
                "{}count=\"{new_count}\"{}",
                &open_tag_orig[..c_pos],
                &open_tag_orig[val_start + val_end_rel + 1..]
            )
        } else {
            open_tag_orig.clone()
        }
    } else if is_self_closing {
        format!(
            "{} count=\"{new_count}\">",
            open_tag_orig.trim_end_matches("/>")
        )
    } else {
        format!(
            "{} count=\"{new_count}\">",
            open_tag_orig.trim_end_matches('>')
        )
    };

    if is_self_closing {
        let replacement = format!("{updated_open}{appended_xml}{close_pat}");
        xml.replace_range(open_start..=open_end, &replacement);
        return true;
    }

    let delta = updated_open.len() as isize - (open_end - open_start + 1) as isize;
    xml.replace_range(open_start..=open_end, &updated_open);
    let search_from = (open_end as isize + 1 + delta).max(0) as usize;
    if let Some(close_rel) = xml[search_from..].find(&close_pat) {
        let close_pos = search_from + close_rel;
        xml.insert_str(close_pos, appended_xml);
        true
    } else {
        false
    }
}

/// **Lossless Append-Only `xl/styles.xml` Patcher**:
/// Reads original `styles.xml`, preserves 100% of original entries, theme/tint attributes,
/// `cellStyleXfs`, `cellStyles`, `dxfs`, `tableStyles`, `colors`, and `extLst`, and appends
/// ONLY newly interned `numFmts`, `fonts`, `fills`, `borders`, and `cellXfs`!
pub fn patch_styles_xml_streaming<R: BufRead, W: std::io::Write + ?Sized>(
    mut input: R,
    out: &mut W,
    reg: &StyleRegistry,
) -> Result<(), GearSpreadsheetError> {
    let mut xml = String::new();
    input.read_to_string(&mut xml)?;

    // 1. Append new custom numFmts
    let mut new_num_fmts: Vec<(u32, &String)> = reg
        .custom_num_fmts
        .iter()
        .filter(|(id, _)| !reg.orig_num_fmt_ids.contains(id))
        .map(|(&id, code)| (id, code))
        .collect();
    new_num_fmts.sort_by_key(|(id, _)| *id);
    if !new_num_fmts.is_empty() {
        let mut nf_xml = String::new();
        for (id, code) in &new_num_fmts {
            nf_xml.push_str(&format!(
                "<numFmt numFmtId=\"{id}\" formatCode=\"{}\"/>",
                gear_ooxml::escape_xml_attr(code)
            ));
        }
        if !patch_style_section(&mut xml, "numFmts", reg.custom_num_fmts.len(), &nf_xml) {
            // Original styles.xml had no <numFmts> element: insert right before <fonts!
            let block = format!(
                "<numFmts count=\"{}\">{nf_xml}</numFmts>",
                reg.custom_num_fmts.len()
            );
            if let Some(fonts_pos) = xml.find("<fonts") {
                xml.insert_str(fonts_pos, &block);
            }
        }
    }

    // 2. Append new fonts
    if reg.fonts.len() > reg.orig_fonts_len {
        let mut fonts_xml = String::new();
        for f in &reg.fonts[reg.orig_fonts_len..] {
            fonts_xml.push_str(&serialize_font_xml(f));
        }
        patch_style_section(&mut xml, "fonts", reg.fonts.len(), &fonts_xml);
    }

    // 3. Append new fills
    if reg.fills.len() > reg.orig_fills_len {
        let mut fills_xml = String::new();
        for f in &reg.fills[reg.orig_fills_len..] {
            fills_xml.push_str(&serialize_fill_xml(f));
        }
        patch_style_section(&mut xml, "fills", reg.fills.len(), &fills_xml);
    }

    // 4. Append new borders
    if reg.borders.len() > reg.orig_borders_len {
        let mut borders_xml = String::new();
        for b in &reg.borders[reg.orig_borders_len..] {
            borders_xml.push_str(&serialize_border_xml(b));
        }
        patch_style_section(&mut xml, "borders", reg.borders.len(), &borders_xml);
    }

    // 5. Append new cellXfs
    if reg.cell_xfs.len() > reg.orig_cell_xfs_len {
        let mut xfs_xml = String::new();
        for xf in &reg.cell_xfs[reg.orig_cell_xfs_len..] {
            xfs_xml.push_str(&serialize_xf_xml(xf));
        }
        patch_style_section(&mut xml, "cellXfs", reg.cell_xfs.len(), &xfs_xml);
    }

    out.write_all(xml.as_bytes())?;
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
