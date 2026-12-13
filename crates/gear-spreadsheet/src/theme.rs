// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Independent Excel Theme & Color Resolution Engine (ECMA-376 §20.1.6.2 & §18.8.3).
//!
//! Parses DrawingML `<a:clrScheme>` from `xl/theme/theme*.xml` (resolved via workbook
//! relationships) using `gear-ooxml`'s streaming XML reader, and implements Excel's exact
//! RGB <-> HSL tint/shade math plus standard indexed colors.

use std::io::BufRead;

use gear_ooxml::{BorrowedEvent, XmlScratch, XmlStreamReader};

use crate::error::GearSpreadsheetError;
use crate::styles::ColorRef;

/// Standard 12-slot Excel theme palette in SpreadsheetML `theme="..."` index order:
/// 0=lt1, 1=dk1, 2=lt2, 3=dk2, 4=accent1 .. 9=accent6, 10=hlink, 11=folHlink.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemePalette {
    pub colors: [u32; 12],
}

impl Default for ThemePalette {
    fn default() -> Self {
        // Default Office 2013+/365 color scheme (0xRRGGBB).
        Self {
            colors: [
                0xFFFFFF, // 0: lt1
                0x000000, // 1: dk1
                0xE7E6E6, // 2: lt2
                0x44546A, // 3: dk2
                0x4472C4, // 4: accent1
                0xED7D31, // 5: accent2
                0xA5A5A5, // 6: accent3
                0xFFC000, // 7: accent4
                0x5B9BD5, // 8: accent5
                0x70AD47, // 9: accent6
                0x0563C1, // 10: hlink
                0x954F72, // 11: folHlink
            ],
        }
    }
}

impl ThemePalette {
    pub fn parse_from_reader<R: BufRead>(reader: R) -> Result<Self, GearSpreadsheetError> {
        let mut pal = Self::default();
        let mut xml = XmlStreamReader::new(reader);
        let mut scratch = XmlScratch::new();
        let mut in_clr_scheme = false;
        let mut active_slot: Option<usize> = None;

        loop {
            let ev = xml.next_borrowed(&mut scratch)?;
            match ev {
                BorrowedEvent::Eof => break,
                BorrowedEvent::Start { .. } | BorrowedEvent::Empty { .. } => {
                    let loc = scratch.local_name();
                    match loc {
                        "clrScheme" => in_clr_scheme = true,
                        "lt1" if in_clr_scheme => active_slot = Some(0),
                        "dk1" if in_clr_scheme => active_slot = Some(1),
                        "lt2" if in_clr_scheme => active_slot = Some(2),
                        "dk2" if in_clr_scheme => active_slot = Some(3),
                        "accent1" if in_clr_scheme => active_slot = Some(4),
                        "accent2" if in_clr_scheme => active_slot = Some(5),
                        "accent3" if in_clr_scheme => active_slot = Some(6),
                        "accent4" if in_clr_scheme => active_slot = Some(7),
                        "accent5" if in_clr_scheme => active_slot = Some(8),
                        "accent6" if in_clr_scheme => active_slot = Some(9),
                        "hlink" if in_clr_scheme => active_slot = Some(10),
                        "folHlink" if in_clr_scheme => active_slot = Some(11),
                        "srgbClr" if active_slot.is_some() => {
                            for i in 0..scratch.attr_count() {
                                if scratch.attr_name(i) == "val" {
                                    if let Ok(rgb) = u32::from_str_radix(scratch.attr_raw_value(i), 16) {
                                        pal.colors[active_slot.unwrap()] = rgb & 0x00FF_FFFF;
                                    }
                                }
                            }
                        }
                        "sysClr" if active_slot.is_some() => {
                            for i in 0..scratch.attr_count() {
                                if scratch.attr_name(i) == "lastClr" {
                                    if let Ok(rgb) = u32::from_str_radix(scratch.attr_raw_value(i), 16) {
                                        pal.colors[active_slot.unwrap()] = rgb & 0x00FF_FFFF;
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
                BorrowedEvent::End { .. } => {
                    let loc = scratch.local_name();
                    if loc == "clrScheme" {
                        in_clr_scheme = false;
                        active_slot = None;
                    } else if matches!(
                        loc,
                        "lt1"
                            | "dk1"
                            | "lt2"
                            | "dk2"
                            | "accent1"
                            | "accent2"
                            | "accent3"
                            | "accent4"
                            | "accent5"
                            | "accent6"
                            | "hlink"
                            | "folHlink"
                    ) {
                        active_slot = None;
                    }
                }
                _ => {}
            }
        }
        Ok(pal)
    }

    pub fn resolve_color(&self, color: &ColorRef) -> Option<u32> {
        match color {
            ColorRef::Auto => None,
            ColorRef::Rgb(argb) => Some(argb & 0x00FF_FFFF),
            ColorRef::Theme { theme, tint } => {
                let base = *self.colors.get(*theme as usize)?;
                Some(apply_tint(base, *tint))
            }
            ColorRef::Indexed(idx) => indexed_color(*idx),
        }
    }
}

/// Applies Excel's ECMA-376 §18.8.3 luminance tint/shade transformation to a `0xRRGGBB` color.
pub fn apply_tint(rgb: u32, tint: f64) -> u32 {
    if tint.abs() < 1e-6 {
        return rgb & 0x00FF_FFFF;
    }
    let r = ((rgb >> 16) & 0xFF) as f64 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f64 / 255.0;
    let b = (rgb & 0xFF) as f64 / 255.0;

    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let mut l = (max + min) / 2.0;
    let (h, s) = if (max - min).abs() < 1e-9 {
        (0.0, 0.0)
    } else {
        let d = max - min;
        let s = if l > 0.5 {
            d / (2.0 - max - min)
        } else {
            d / (max + min)
        };
        let mut h = if (max - r).abs() < 1e-9 {
            (g - b) / d + if g < b { 6.0 } else { 0.0 }
        } else if (max - g).abs() < 1e-9 {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        h /= 6.0;
        (h, s)
    };

    l = if tint < 0.0 {
        l * (1.0 + tint)
    } else {
        l * (1.0 - tint) + tint
    }
    .clamp(0.0, 1.0);

    let (nr, ng, nb) = if s == 0.0 {
        (l, l, l)
    } else {
        let q = if l < 0.5 {
            l * (1.0 + s)
        } else {
            l + s - l * s
        };
        let p = 2.0 * l - q;
        let hue2rgb = |mut t: f64| -> f64 {
            if t < 0.0 {
                t += 1.0;
            }
            if t > 1.0 {
                t -= 1.0;
            }
            if t < 1.0 / 6.0 {
                p + (q - p) * 6.0 * t
            } else if t < 0.5 {
                q
            } else if t < 2.0 / 3.0 {
                p + (q - p) * (2.0 / 3.0 - t) * 6.0
            } else {
                p
            }
        };
        (hue2rgb(h + 1.0 / 3.0), hue2rgb(h), hue2rgb(h - 1.0 / 3.0))
    };

    let rb = (nr * 255.0).round().clamp(0.0, 255.0) as u32;
    let gb = (ng * 255.0).round().clamp(0.0, 255.0) as u32;
    let bb = (nb * 255.0).round().clamp(0.0, 255.0) as u32;
    (rb << 16) | (gb << 8) | bb
}

/// Core legacy BIFF8/OOXML indexed colors (ECMA-376 §18.8.27).
fn indexed_color(idx: u32) -> Option<u32> {
    Some(match idx {
        0 | 8 => 0x000000,
        1 | 9 => 0xFFFFFF,
        2 | 10 => 0xFF0000,
        3 | 11 => 0x00FF00,
        4 | 12 => 0x0000FF,
        5 | 13 => 0xFFFF00,
        6 | 14 => 0xFF00FF,
        7 | 15 => 0x00FFFF,
        16 => 0x800000,
        17 => 0x008000,
        18 => 0x000080,
        19 => 0x808000,
        20 => 0x800080,
        21 => 0x008080,
        22 => 0xC0C0C0,
        23 => 0x808080,
        64 => 0x000000, // System Foreground
        65 => 0xFFFFFF, // System Background
        _ => return None,
    })
}
