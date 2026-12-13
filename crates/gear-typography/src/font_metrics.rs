// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Exact OpenType / TrueType Font Metrics & Office Unit Conversion (§13).
//!
//! Uses `ttf-parser` directly on font tables (`head`, `hhea`, `OS/2`, `hmtx`, `glyf`/`CFF`, `kern`)
//! without early rounding so cumulative run widths match Microsoft Word's sub-point precision.

use gear_model_primitives::{EMU_PER_HALF_POINT, Emu, HalfPoint};

/// Unscaled font design metrics in font design units (FUnits).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontMetrics {
    pub units_per_em: u16,
    /// Typographic ascender (prefers `OS/2` `sTypoAscender` when `USE_TYPO_METRICS` is set, else `hhea`).
    pub ascender: i16,
    /// Typographic descender (typically negative in OpenType).
    pub descender: i16,
    /// Typographic line gap.
    pub line_gap: i16,
    /// Windows `OS/2` `usWinAscent` (used by Microsoft Word for default single line height!).
    pub win_ascent: u16,
    /// Windows `OS/2` `usWinDescent` (positive magnitude).
    pub win_descent: u16,
    pub cap_height: Option<i16>,
    pub x_height: Option<i16>,
    pub underline_position: Option<i16>,
    pub underline_thickness: Option<i16>,
    pub strikeout_position: Option<i16>,
    pub strikeout_thickness: Option<i16>,
}

/// Scaled metrics at a specific Word font size (`HalfPoint`), expressed in exact EMU (`i64`)
/// and high-precision points (`f64`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScaledFontMetrics {
    pub font_size: HalfPoint,
    pub font_size_pt: f64,
    pub ascender_emu: Emu,
    pub descender_emu: Emu,
    pub line_gap_emu: Emu,
    /// Single-line height matching Word's WinAscent + WinDescent + LineGap model.
    pub single_line_height_emu: Emu,
    /// Baseline offset from top of line box (in EMU).
    pub baseline_emu: Emu,
    pub cap_height_emu: Option<Emu>,
    pub x_height_emu: Option<Emu>,
}

/// Exact per-glyph metrics in FUnits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlyphMetrics {
    pub glyph_id: u16,
    pub horizontal_advance: u16,
    pub left_side_bearing: i16,
    /// Optional glyph bounding box `(x_min, y_min, x_max, y_max)` in FUnits.
    pub bbox: Option<(i16, i16, i16, i16)>,
}

impl FontMetrics {
    /// Extracts exact OpenType/TrueType metrics from raw font bytes and face index.
    pub fn from_font_bytes(bytes: &[u8], face_index: u32) -> Option<Self> {
        let face = ttf_parser::Face::parse(bytes, face_index).ok()?;
        let units_per_em = face.units_per_em();
        if units_per_em == 0 {
            return None;
        }

        let (ascender, descender, line_gap, win_ascent, win_descent, cap_height, x_height, strike_pos, strike_thick) =
            if let Some(os2) = face.tables().os2 {
                let use_typo = os2.use_typographic_metrics();
                let asc = if use_typo { os2.typographic_ascender() } else { face.ascender() };
                let desc = if use_typo { os2.typographic_descender() } else { face.descender() };
                let gap = if use_typo { os2.typographic_line_gap() } else { face.line_gap() };
                let strike = os2.strikeout_metrics();
                (
                    asc,
                    desc,
                    gap,
                    os2.windows_ascender().max(0) as u16,
                    (-os2.windows_descender()).max(0) as u16,
                    os2.capital_height(),
                    os2.x_height(),
                    Some(strike.position),
                    Some(strike.thickness),
                )
            } else {
                (
                    face.ascender(),
                    face.descender(),
                    face.line_gap(),
                    face.ascender().max(0) as u16,
                    (-face.descender()).max(0) as u16,
                    face.capital_height(),
                    face.x_height(),
                    None,
                    None,
                )
            };

        let ul = face.underline_metrics();
        Some(Self {
            units_per_em,
            ascender,
            descender,
            line_gap,
            win_ascent,
            win_descent,
            cap_height,
            x_height,
            underline_position: ul.map(|m| m.position),
            underline_thickness: ul.map(|m| m.thickness),
            strikeout_position: strike_pos,
            strikeout_thickness: strike_thick,
        })
    }

    /// Converts font design units (`funits`) to exact `Emu` at `font_size` without premature rounding.
    #[inline]
    pub fn funits_to_emu(&self, funits: i32, font_size: HalfPoint) -> Emu {
        let em_emu = (font_size.0 as i64) * EMU_PER_HALF_POINT;
        let scaled = (funits as f64) * (em_emu as f64) / (self.units_per_em as f64);
        Emu(scaled.round() as i64)
    }

    /// Computes scaled line metrics at `font_size` (distinguishing font size vs line height).
    pub fn scale(&self, font_size: HalfPoint) -> ScaledFontMetrics {
        let asc = self.funits_to_emu(self.ascender as i32, font_size);
        let desc = self.funits_to_emu(self.descender as i32, font_size);
        let gap = self.funits_to_emu(self.line_gap as i32, font_size);

        // Word uses OS/2 WinAscent + WinDescent (+ line gap when positive) for single-spaced lines
        // so Vietnamese stacked diacritics (e.g., ệ, ử, ẫ) are NEVER clipped!
        let win_total = (self.win_ascent as i32) + (self.win_descent as i32);
        let typo_total = (self.ascender as i32) - (self.descender as i32) + (self.line_gap as i32).max(0);
        let line_funits = win_total.max(typo_total).max(self.units_per_em as i32);
        let single_line_height_emu = self.funits_to_emu(line_funits, font_size);
        let baseline_emu = self.funits_to_emu((self.win_ascent as i32).max(self.ascender as i32), font_size);

        ScaledFontMetrics {
            font_size,
            font_size_pt: font_size.0 as f64 / 2.0,
            ascender_emu: asc,
            descender_emu: desc,
            line_gap_emu: gap,
            single_line_height_emu,
            baseline_emu,
            cap_height_emu: self.cap_height.map(|v| self.funits_to_emu(v as i32, font_size)),
            x_height_emu: self.x_height.map(|v| self.funits_to_emu(v as i32, font_size)),
        }
    }
}

/// Queries exact glyph metrics for a single glyph ID from raw font bytes.
pub fn glyph_metrics_from_bytes(
    bytes: &[u8],
    face_index: u32,
    glyph_id: u16,
) -> Option<GlyphMetrics> {
    let face = ttf_parser::Face::parse(bytes, face_index).ok()?;
    let gid = ttf_parser::GlyphId(glyph_id);
    let horizontal_advance = face.glyph_hor_advance(gid)?;
    let left_side_bearing = face.glyph_hor_side_bearing(gid).unwrap_or(0);
    let bbox = face
        .glyph_bounding_box(gid)
        .map(|b| (b.x_min, b.y_min, b.x_max, b.y_max));
    Some(GlyphMetrics {
        glyph_id,
        horizontal_advance,
        left_side_bearing,
        bbox,
    })
}

/// Checks if a font face contains a glyph for `ch` (used by per-character fallback resolver).
pub fn face_has_glyph(bytes: &[u8], face_index: u32, ch: char) -> bool {
    ttf_parser::Face::parse(bytes, face_index)
        .ok()
        .and_then(|f| f.glyph_index(ch))
        .is_some()
}
