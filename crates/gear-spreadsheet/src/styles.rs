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
#[derive(Clone, Debug, Default)]
pub struct StyleRegistry {
    pub custom_num_fmts: HashMap<u32, String>,
    pub fonts: Vec<FontSpec>,
    pub fills: Vec<FillSpec>,
    pub borders: Vec<BorderSpec>,
    pub cell_xfs: Vec<CellXf>,
    pub dxf_count: usize,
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

        Ok(reg)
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
        let id = self.cell_xfs.len() as u32;
        self.cell_xfs.push(xf);
        id
    }
}
