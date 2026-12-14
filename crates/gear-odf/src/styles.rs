// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! ODF Style & Number Format Parser (`styles.xml` + `office:automatic-styles`, §13).

use std::collections::HashMap;
use std::io::BufRead;

use gear_ooxml::{BorrowedEvent, SecurityLimits, XmlScratch, XmlStreamReader, local_name_str};
use gear_spreadsheet::{CellXf, ColorRef, FillSpec, FontSpec, StyleRegistry};

use crate::error::OdfError;

#[derive(Clone, Debug, Default)]
pub struct OdfCellStyle {
    pub font_name: Option<String>,
    pub font_size_pt: Option<f64>,
    pub bold: bool,
    pub italic: bool,
    pub text_color_rgb: Option<u32>,
    pub bg_color_rgb: Option<u32>,
    pub data_style_name: Option<String>,
    pub horizontal_align: Option<String>,
    pub wrap_text: bool,
}

#[derive(Clone, Debug, Default)]
pub struct OdfStyleSheet {
    pub cell_styles: HashMap<String, OdfCellStyle>,
    pub row_heights_pt: HashMap<String, f64>,
    pub col_widths_chars: HashMap<String, f64>,
    pub data_style_kinds: HashMap<String, String>, // name -> "date" | "currency" | "percentage" | "number"
}

impl OdfStyleSheet {
    /// Parses `<style:style>` and `<number:*-style>` elements from a streaming XML reader.
    pub fn parse_from_reader<R: BufRead>(
        &mut self,
        reader: R,
        limits: SecurityLimits,
    ) -> Result<(), OdfError> {
        let mut xml = XmlStreamReader::with_limits(reader, limits);
        let mut scratch = XmlScratch::new();
        let mut val_buf = String::new();

        let mut cur_style_name: Option<String> = None;
        let mut cur_family = String::new();
        let mut cur_cell = OdfCellStyle::default();

        loop {
            let ev = xml
                .next_borrowed(&mut scratch)
                .map_err(|e| OdfError::Xml(e.to_string()))?;
            match ev {
                BorrowedEvent::Eof => break,
                BorrowedEvent::Start { .. } | BorrowedEvent::Empty { .. } => {
                    let is_empty = matches!(ev, BorrowedEvent::Empty { .. });
                    let loc = scratch.local_name();
                    match loc {
                        "date-style" | "currency-style" | "percentage-style" | "number-style" => {
                            for i in 0..scratch.attr_count() {
                                if local_name_str(scratch.attr_name(i)) == "name" {
                                    let n = scratch
                                        .attr_value(i, &mut val_buf)
                                        .map_err(|e| OdfError::Xml(e.to_string()))?
                                        .to_string();
                                    self.data_style_kinds.insert(n, loc.to_string());
                                    break;
                                }
                            }
                        }
                        "style" => {
                            cur_style_name = None;
                            cur_family.clear();
                            cur_cell = OdfCellStyle::default();
                            for i in 0..scratch.attr_count() {
                                match local_name_str(scratch.attr_name(i)) {
                                    "name" => {
                                        cur_style_name = Some(
                                            scratch
                                                .attr_value(i, &mut val_buf)
                                                .map_err(|e| OdfError::Xml(e.to_string()))?
                                                .to_string(),
                                        );
                                    }
                                    "family" => {
                                        cur_family.push_str(scratch.attr_raw_value(i));
                                    }
                                    "data-style-name" => {
                                        cur_cell.data_style_name = Some(
                                            scratch
                                                .attr_value(i, &mut val_buf)
                                                .map_err(|e| OdfError::Xml(e.to_string()))?
                                                .to_string(),
                                        );
                                    }
                                    _ => {}
                                }
                            }
                            if is_empty {
                                if cur_family == "table-cell" {
                                    if let Some(name) = cur_style_name.take() {
                                        self.cell_styles.insert(name, std::mem::take(&mut cur_cell));
                                    }
                                }
                            }
                        }
                        "table-row-properties" if cur_family == "table-row" => {
                            if let Some(ref name) = cur_style_name {
                                for i in 0..scratch.attr_count() {
                                    if local_name_str(scratch.attr_name(i)) == "row-height" {
                                        if let Some(pt) = parse_odf_length_pt(scratch.attr_raw_value(i)) {
                                            self.row_heights_pt.insert(name.clone(), pt);
                                        }
                                    }
                                }
                            }
                        }
                        "table-column-properties" if cur_family == "table-column" => {
                            if let Some(ref name) = cur_style_name {
                                for i in 0..scratch.attr_count() {
                                    if local_name_str(scratch.attr_name(i)) == "column-width" {
                                        if let Some(pt) = parse_odf_length_pt(scratch.attr_raw_value(i)) {
                                            // Convert pt to approximate Excel character width (~5.25 pt/char)
                                            self.col_widths_chars.insert(name.clone(), (pt / 5.25).max(2.0));
                                        }
                                    }
                                }
                            }
                        }
                        "table-cell-properties" if cur_family == "table-cell" => {
                            for i in 0..scratch.attr_count() {
                                match local_name_str(scratch.attr_name(i)) {
                                    "background-color" => {
                                        cur_cell.bg_color_rgb = parse_hex_rgb(scratch.attr_raw_value(i));
                                    }
                                    "wrap-option" if scratch.attr_raw_value(i) == "wrap" => {
                                        cur_cell.wrap_text = true;
                                    }
                                    _ => {}
                                }
                            }
                        }
                        "text-properties" if cur_family == "table-cell" => {
                            for i in 0..scratch.attr_count() {
                                match local_name_str(scratch.attr_name(i)) {
                                    "font-name" | "font-family" => {
                                        cur_cell.font_name = Some(
                                            scratch
                                                .attr_value(i, &mut val_buf)
                                                .map_err(|e| OdfError::Xml(e.to_string()))?
                                                .trim_matches('\'')
                                                .to_string(),
                                        );
                                    }
                                    "font-size" => {
                                        cur_cell.font_size_pt = parse_odf_length_pt(scratch.attr_raw_value(i));
                                    }
                                    "font-weight" if scratch.attr_raw_value(i) == "bold" => {
                                        cur_cell.bold = true;
                                    }
                                    "font-style" if scratch.attr_raw_value(i) == "italic" => {
                                        cur_cell.italic = true;
                                    }
                                    "color" => {
                                        cur_cell.text_color_rgb = parse_hex_rgb(scratch.attr_raw_value(i));
                                    }
                                    _ => {}
                                }
                            }
                        }
                        "paragraph-properties" if cur_family == "table-cell" => {
                            for i in 0..scratch.attr_count() {
                                if local_name_str(scratch.attr_name(i)) == "text-align" {
                                    let mapped = match scratch.attr_raw_value(i) {
                                        "center" => "center",
                                        "end" | "right" => "right",
                                        "justify" => "justify",
                                        _ => "left",
                                    };
                                    cur_cell.horizontal_align = Some(mapped.to_string());
                                }
                            }
                        }
                        _ => {}
                    }
                }
                BorrowedEvent::End { .. } => {
                    if scratch.local_name() == "style" {
                        if cur_family == "table-cell" {
                            if let Some(name) = cur_style_name.take() {
                                self.cell_styles.insert(name, std::mem::take(&mut cur_cell));
                            }
                        }
                        cur_style_name = None;
                        cur_family.clear();
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Projects parsed ODF styles into a [`gear_spreadsheet::StyleRegistry`] + name-to-xf index map
    /// so GPUI renders real ODF fonts, fills, colors, and number formats instead of plain General!
    pub fn to_gear_style_registry(&self) -> (StyleRegistry, HashMap<String, u32>) {
        let mut reg = StyleRegistry::default();
        reg.fonts.push(FontSpec::default());
        reg.fills.push(FillSpec::default());
        reg.cell_xfs.push(CellXf::default()); // index 0 = General
        reg.cell_xfs.push(CellXf {
            num_fmt_id: 14, // Built-in Date yyyy-mm-dd
            ..CellXf::default()
        });

        let mut name_to_xf = HashMap::with_capacity(self.cell_styles.len());
        for (name, st) in &self.cell_styles {
            let font_id = reg.fonts.len() as u32;
            reg.fonts.push(FontSpec {
                name: st.font_name.clone(),
                size_pt: st.font_size_pt,
                bold: st.bold,
                italic: st.italic,
                underline: false,
                strike: false,
                color: st.text_color_rgb.map(ColorRef::Rgb),
            });
            let fill_id = if let Some(bg) = st.bg_color_rgb {
                let id = reg.fills.len() as u32;
                reg.fills.push(FillSpec {
                    pattern_type: Some("solid".to_string()),
                    fg_color: Some(ColorRef::Rgb(bg)),
                    bg_color: None,
                });
                id
            } else {
                0
            };
            let num_fmt_id = match st
                .data_style_name
                .as_deref()
                .and_then(|d| self.data_style_kinds.get(d))
                .map(String::as_str)
            {
                Some("date-style") => 14,
                Some("percentage-style") => 10,
                Some("currency-style") => 4,
                Some("number-style") => 2,
                _ => 0,
            };
            let xf_id = reg.cell_xfs.len() as u32;
            reg.cell_xfs.push(CellXf {
                num_fmt_id,
                font_id,
                fill_id,
                border_id: 0,
                alignment: Some(gear_spreadsheet::AlignmentSpec {
                    horizontal: st.horizontal_align.clone(),
                    vertical: None,
                    wrap_text: st.wrap_text,
                    indent: 0,
                    text_rotation: 0,
                    shrink_to_fit: false,
                }),
                protection: None,
                ..CellXf::default()
            });
            name_to_xf.insert(name.clone(), xf_id);
        }
        (reg, name_to_xf)
    }
}

pub fn parse_odf_length_pt(raw: &str) -> Option<f64> {
    let s = raw.trim();
    if let Some(v) = s.strip_suffix("pt") {
        v.trim().parse::<f64>().ok()
    } else if let Some(v) = s.strip_suffix("cm") {
        v.trim().parse::<f64>().ok().map(|cm| cm * 28.3464567)
    } else if let Some(v) = s.strip_suffix("mm") {
        v.trim().parse::<f64>().ok().map(|mm| mm * 2.83464567)
    } else if let Some(v) = s.strip_suffix("in") {
        v.trim().parse::<f64>().ok().map(|inch| inch * 72.0)
    } else {
        None
    }
}

fn parse_hex_rgb(raw: &str) -> Option<u32> {
    let hex = raw.trim().strip_prefix('#')?;
    if hex.len() == 6 {
        u32::from_str_radix(hex, 16).ok()
    } else {
        None
    }
}
