// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice.
//! PDF Font Fidelity Engine:
//! - Inspects `/Font` resources (`Type1`, `TrueType`, `Type0`/CID, `Type3`) including
//!   `/BaseFont` normalization, `/Encoding` + `/Differences`, `/ToUnicode` CMap decoding
//!   and reverse encoding, and `/Widths` / CID `/W` metrics.
//! - Decodes raw PDF string bytes from `Tj`/`TJ`/`'`/`"` into Unicode glyphs with exact
//!   horizontal advances in thousandths of a text-space unit.
//! - Reuses original PDF fonts whenever they already contain every required glyph.
//! - Detects missing glyphs in subset/WinAnsi fonts and embeds matching OS TrueType
//!   Unicode (`Type0` / `CIDFontType2` / `Identity-H` + `/ToUnicode` + `/W`) fonts while
//!   reporting structured font substitution notices when exact fonts are unavailable.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use ibis_pdf::container::PdfContainer;
use ibis_pdf::cos::{CosDict, CosObj, CosString, ObjectId, StreamData};
use ibis_pdf::{Error, Result};
use miniz_oxide::deflate::compress_to_vec_zlib;

/// Structured notice emitted when an original PDF font lacked glyphs or was unavailable
/// on the host OS and had to be substituted during editing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontSubstitutionNotice {
    pub page_index: usize,
    pub original_font: String,
    pub substituted_font: String,
    pub missing_chars: String,
    pub reason: String,
}

/// Normalized font identity parsed from a PDF `/BaseFont` name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedBaseFont {
    pub raw_name: String,
    pub family: String,
    pub bold: bool,
    pub italic: bool,
    pub is_subset: bool,
    pub detected: bool,
}

/// Parse a PDF `/BaseFont` name (e.g. `ABCDEF+TimesNewRomanPS-BoldItalicMT`, `Helvetica-Bold`, `ArialMT`)
/// into a normalized family name, weight, style, and subset flag.
pub fn parse_base_font_name(raw: &str) -> ParsedBaseFont {
    let trimmed = raw.trim().trim_start_matches('/');
    if trimmed.is_empty() {
        return ParsedBaseFont {
            raw_name: String::new(),
            family: String::new(),
            bold: false,
            italic: false,
            is_subset: false,
            detected: false,
        };
    }

    let (is_subset, without_subset) = if trimmed.len() > 7
        && trimmed.as_bytes()[6] == b'+'
        && trimmed.as_bytes()[..6].iter().all(|b| b.is_ascii_uppercase())
    {
        (true, &trimmed[7..])
    } else {
        (false, trimmed)
    };

    let lower = without_subset.to_ascii_lowercase();
    let bold = lower.contains("bold")
        || lower.contains("semibold")
        || lower.contains("demibold")
        || lower.contains("heavy")
        || lower.contains("black")
        || lower.ends_with("-bd")
        || lower.ends_with("bd")
        || lower.contains(",bold");
    let italic = lower.contains("italic")
        || lower.contains("oblique")
        || lower.contains("slant")
        || lower.ends_with("-it")
        || lower.ends_with("bi")
        || lower.contains(",italic");

    // Strip known style suffixes and vendor tags for family recognition.
    let compact: String = lower
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();

    let family = if compact.starts_with("timesnewroman")
        || compact.starts_with("times")
        || compact.starts_with("liberationserif")
        || compact.starts_with("nimbusrom")
        || compact.starts_with("tinos")
    {
        "Times New Roman".to_string()
    } else if compact.starts_with("arial")
        || compact.starts_with("helvetica")
        || compact.starts_with("liberationsans")
        || compact.starts_with("nimbussan")
        || compact.starts_with("arimo")
    {
        "Arial".to_string()
    } else if compact.starts_with("calibri") || compact.starts_with("carlito") {
        "Calibri".to_string()
    } else if compact.starts_with("cambria") || compact.starts_with("caladea") {
        "Cambria".to_string()
    } else if compact.starts_with("tahoma") {
        "Tahoma".to_string()
    } else if compact.starts_with("verdana") {
        "Verdana".to_string()
    } else if compact.starts_with("courier")
        || compact.starts_with("liberationmono")
        || compact.starts_with("nimbusmon")
        || compact.starts_with("cousine")
    {
        "Courier New".to_string()
    } else if compact.starts_with("segoeui") {
        "Segoe UI".to_string()
    } else if compact.starts_with("georgia") {
        "Georgia".to_string()
    } else if compact.starts_with("trebuchet") {
        "Trebuchet MS".to_string()
    } else if compact.starts_with("notosans") {
        "Noto Sans".to_string()
    } else if compact.starts_with("notoserif") {
        "Noto Serif".to_string()
    } else if compact.starts_with("aptos") {
        "Aptos".to_string()
    } else {
        // Keep the cleaned base name before `-` or `,` so UI shows real PDF font name.
        let cleaned = without_subset
            .split(['-', ','])
            .next()
            .unwrap_or(without_subset)
            .trim_end_matches("MT")
            .trim_end_matches("PS")
            .trim();
        if cleaned.is_empty() {
            without_subset.to_string()
        } else {
            cleaned.to_string()
        }
    };

    ParsedBaseFont {
        raw_name: trimmed.to_string(),
        family,
        bold,
        italic,
        is_subset,
        detected: true,
    }
}

/// Decoded glyph from a PDF string literal/hex operand.
#[derive(Clone, Debug)]
pub struct DecodedGlyph {
    pub text: String,
    pub raw_code: u32,
    pub code_byte_len: usize,
    /// Horizontal advance width in 1/1000 of a text-space em.
    pub width_1000: f64,
    pub is_word_space: bool,
}

/// Encoded PDF string payload ready to emit in a `Tj` operator.
#[derive(Clone, Debug)]
pub struct EncodedPdfString {
    pub bytes: Vec<u8>,
    pub is_hex: bool,
}

impl EncodedPdfString {
    pub fn to_cos_obj(&self) -> CosObj {
        if self.is_hex {
            CosObj::Str(CosString::Hex(self.bytes.clone()))
        } else {
            CosObj::Str(CosString::Literal(self.bytes.clone()))
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BaseEncodingKind {
    WinAnsi,
    MacRoman,
    Standard,
    Identity,
}

/// Parsed metadata, encoding, ToUnicode CMap, and glyph width table for one PDF `/Font` resource.
#[derive(Clone, Debug)]
pub struct PdfFontInfo {
    pub resource_name: Vec<u8>,
    pub subtype: Vec<u8>,
    pub parsed: ParsedBaseFont,
    pub is_composite: bool,
    pub base_encoding: BaseEncodingKind,
    /// Single-byte encoding map (`code -> char`) incorporating `/BaseEncoding` + `/Differences`.
    pub byte_to_char: HashMap<u8, char>,
    /// Reverse single-byte map (`char -> code`).
    pub char_to_byte: HashMap<char, u8>,
    /// `/ToUnicode` CMap forward map (`code -> String`).
    pub to_unicode: HashMap<u32, String>,
    /// `/ToUnicode` reverse map (`char -> (code, byte_len)`).
    pub char_to_code: HashMap<char, (u32, usize)>,
    /// Dominant character code byte length (1 for simple fonts, 2 for Identity-H / Type0).
    pub code_byte_len: usize,
    /// Simple font widths (`/FirstChar` + `/Widths`).
    pub first_char: u32,
    pub simple_widths: Vec<f64>,
    /// Composite CID widths (`/DW` + `/W`).
    pub default_width: f64,
    pub cid_widths: HashMap<u32, f64>,
    pub missing_width: f64,
    pub is_monospace: bool,
}

impl PdfFontInfo {
    /// Parse a resolved `/Font` dictionary from `container`.
    pub fn parse(
        container: &mut PdfContainer,
        resource_name: Vec<u8>,
        font_dict: &CosDict,
    ) -> Self {
        let subtype = font_dict
            .get_name(b"Subtype")
            .map(|b| b.to_vec())
            .unwrap_or_else(|| b"Type1".to_vec());
        let is_composite = subtype.as_slice() == b"Type0";

        let raw_base = font_dict
            .get_name(b"BaseFont")
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .unwrap_or_default();
        let mut parsed = parse_base_font_name(&raw_base);

        // Parse `/Encoding` (either Name or Dict with `/BaseEncoding` & `/Differences`).
        let mut base_encoding = if is_composite {
            BaseEncodingKind::Identity
        } else {
            BaseEncodingKind::WinAnsi
        };
        let mut byte_to_char: HashMap<u8, char> = HashMap::new();

        if let Some(enc_obj) = font_dict.get(b"Encoding").cloned() {
            if let Ok(resolved) = container.deref(&enc_obj) {
                match resolved {
                    CosObj::Name(name) => {
                        base_encoding = match name.as_slice() {
                            b"MacRomanEncoding" => BaseEncodingKind::MacRoman,
                            b"StandardEncoding" => BaseEncodingKind::Standard,
                            b"Identity-H" | b"Identity-V" => BaseEncodingKind::Identity,
                            _ => BaseEncodingKind::WinAnsi,
                        };
                    }
                    CosObj::Dict(enc_dict) => {
                        if let Some(bn) = enc_dict.get_name(b"BaseEncoding") {
                            base_encoding = match bn {
                                b"MacRomanEncoding" => BaseEncodingKind::MacRoman,
                                b"StandardEncoding" => BaseEncodingKind::Standard,
                                _ => BaseEncodingKind::WinAnsi,
                            };
                        }
                        populate_base_encoding(base_encoding, &mut byte_to_char);
                        if let Some(diffs) = enc_dict.get_array(b"Differences") {
                            let mut code: i64 = 0;
                            for item in diffs {
                                match item {
                                    CosObj::Int(n) => code = *n,
                                    CosObj::Name(gname) => {
                                        if (0..=255).contains(&code)
                                            && let Some(ch) = adobe_glyph_name_to_char(gname)
                                        {
                                            byte_to_char.insert(code as u8, ch);
                                        }
                                        code += 1;
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if byte_to_char.is_empty() && !is_composite {
            populate_base_encoding(base_encoding, &mut byte_to_char);
        }

        let mut char_to_byte = HashMap::new();
        for (&b, &ch) in &byte_to_char {
            char_to_byte.entry(ch).or_insert(b);
        }

        // Parse `/ToUnicode` CMap stream if present.
        let mut to_unicode = HashMap::new();
        let mut char_to_code = HashMap::new();
        let mut code_byte_len = if is_composite { 2 } else { 1 };

        if let Some(tu_obj) = font_dict.get(b"ToUnicode").cloned() {
            if let Ok(CosObj::Stream { dict, data }) = container.deref(&tu_obj) {
                if let Ok(cmap_bytes) = container.decode_stream(&dict, &data) {
                    let parsed_len = parse_tounicode_cmap(&cmap_bytes, &mut to_unicode, &mut char_to_code);
                    if let Some(len) = parsed_len {
                        code_byte_len = len;
                    }
                }
            }
        }

        // Parse widths & descriptor info.
        let mut first_char = font_dict.get_int(b"FirstChar").unwrap_or(0).max(0) as u32;
        let mut simple_widths = Vec::new();
        let mut default_width = 1000.0;
        let mut cid_widths = HashMap::new();
        let mut missing_width = 500.0;

        if !is_composite {
            if let Some(w_obj) = font_dict.get(b"Widths").cloned() {
                if let Ok(CosObj::Array(arr)) = container.deref(&w_obj) {
                    simple_widths = arr.iter().map(|o| o.as_f64().unwrap_or(500.0)).collect();
                }
            }
            if let Some(fd_obj) = font_dict.get(b"FontDescriptor").cloned() {
                if let Ok(CosObj::Dict(fd)) = container.deref(&fd_obj) {
                    if let Some(mw) = fd.get(b"MissingWidth").and_then(CosObj::as_f64) {
                        if mw > 0.0 {
                            missing_width = mw;
                        }
                    }
                    if !parsed.detected {
                        if let Some(fn_name) = fd.get_name(b"FontName") {
                            let s = String::from_utf8_lossy(fn_name).into_owned();
                            parsed = parse_base_font_name(&s);
                        }
                    }
                }
            }
        } else {
            // Inspect `/DescendantFonts[0]` for CID `/DW`, `/W`, and `/BaseFont`.
            if let Some(df_obj) = font_dict.get(b"DescendantFonts").cloned() {
                if let Ok(CosObj::Array(arr)) = container.deref(&df_obj) {
                    if let Some(first_df) = arr.first().cloned() {
                        if let Ok(CosObj::Dict(cid_dict)) = container.deref(&first_df) {
                            if let Some(dw) = cid_dict.get(b"DW").and_then(CosObj::as_f64) {
                                default_width = dw;
                                missing_width = dw;
                            }
                            if let Some(w_obj) = cid_dict.get(b"W").cloned() {
                                if let Ok(CosObj::Array(w_arr)) = container.deref(&w_obj) {
                                    parse_cid_widths_array(&w_arr, &mut cid_widths);
                                }
                            }
                            if !parsed.detected {
                                if let Some(bn) = cid_dict.get_name(b"BaseFont") {
                                    let s = String::from_utf8_lossy(bn).into_owned();
                                    parsed = parse_base_font_name(&s);
                                }
                            }
                        }
                    }
                }
            }
            first_char = 0;
        }

        let is_monospace = parsed.family.eq_ignore_ascii_case("Courier New")
            || parsed.raw_name.to_ascii_lowercase().contains("mono")
            || parsed.raw_name.to_ascii_lowercase().contains("courier");

        Self {
            resource_name,
            subtype,
            parsed,
            is_composite,
            base_encoding,
            byte_to_char,
            char_to_byte,
            to_unicode,
            char_to_code,
            code_byte_len,
            first_char,
            simple_widths,
            default_width,
            cid_widths,
            missing_width,
            is_monospace,
        }
    }

    /// Look up the advance width of `code` in thousandths of a text-space unit (1/1000 em).
    pub fn glyph_width_1000(&self, code: u32, decoded_hint: Option<char>) -> f64 {
        if self.is_composite {
            if let Some(&w) = self.cid_widths.get(&code) {
                return w;
            }
            return self.default_width;
        }
        if code >= self.first_char {
            let idx = (code - self.first_char) as usize;
            if let Some(&w) = self.simple_widths.get(idx) {
                return w;
            }
        }
        if self.is_monospace {
            return 600.0;
        }
        // Standard-14 proportional heuristic when `/Widths` is omitted (e.g. built-in Helvetica / Times-Roman).
        match decoded_hint {
            Some(' ') => 278.0,
            Some('i' | 'l' | 'I' | '.' | ',' | ':' | ';' | '!' | '|' | '\'' | '`') => 278.0,
            Some('f' | 'j' | 'r' | 't' | '(' | ')' | '[' | ']' | '-' | '/') => 333.0,
            Some('m' | 'w' | 'M' | 'W' | '@' | '%') => 833.0,
            Some(c) if c.is_ascii_uppercase() => 667.0,
            Some(c) if c.is_ascii_digit() => 556.0,
            Some(c) if (c as u32) > 0x2E80 => 1000.0,
            _ => self.missing_width.clamp(350.0, 650.0),
        }
    }

    /// Decode raw PDF string bytes from `Tj` / `TJ` / `'` / `"` into individual glyphs with advances.
    pub fn decode_bytes(&self, bytes: &[u8]) -> Vec<DecodedGlyph> {
        let mut out = Vec::new();
        if self.is_composite && self.code_byte_len == 2 {
            let mut i = 0;
            while i + 1 < bytes.len() {
                let code = u32::from(u16::from_be_bytes([bytes[i], bytes[i + 1]]));
                let text = self
                    .to_unicode
                    .get(&code)
                    .cloned()
                    .unwrap_or_else(|| {
                        char::from_u32(code)
                            .filter(|c| !c.is_control())
                            .map(|c| c.to_string())
                            .unwrap_or_default()
                    });
                let first_ch = text.chars().next();
                let width_1000 = self.glyph_width_1000(code, first_ch);
                let is_word_space = code == 0x0020 || text == " ";
                out.push(DecodedGlyph {
                    text,
                    raw_code: code,
                    code_byte_len: 2,
                    width_1000,
                    is_word_space,
                });
                i += 2;
            }
            if i < bytes.len() {
                let code = u32::from(bytes[i]);
                let text = self
                    .to_unicode
                    .get(&code)
                    .cloned()
                    .unwrap_or_default();
                let width_1000 = self.glyph_width_1000(code, text.chars().next());
                out.push(DecodedGlyph {
                    text,
                    raw_code: code,
                    code_byte_len: 1,
                    width_1000,
                    is_word_space: code == 0x20,
                });
            }
            return out;
        }

        for &b in bytes {
            let code = u32::from(b);
            let text = if let Some(mapped) = self.to_unicode.get(&code) {
                mapped.clone()
            } else if let Some(&ch) = self.byte_to_char.get(&b) {
                ch.to_string()
            } else {
                winansi_byte_to_char(b).to_string()
            };
            let first_ch = text.chars().next();
            let width_1000 = self.glyph_width_1000(code, first_ch);
            out.push(DecodedGlyph {
                text,
                raw_code: code,
                code_byte_len: 1,
                width_1000,
                is_word_space: b == 0x20,
            });
        }
        out
    }

    /// Compute horizontal advance in PDF user space (before `Tm`/`CTM` scaling, in text units)
    /// for a slice of decoded glyphs.
    pub fn measure_decoded_glyphs(
        &self,
        glyphs: &[DecodedGlyph],
        font_size: f64,
        char_space: f64,
        word_space: f64,
        h_scale: f64,
    ) -> f64 {
        let mut total = 0.0;
        for g in glyphs {
            let mut dx = (g.width_1000 / 1000.0) * font_size + char_space;
            if g.is_word_space {
                dx += word_space;
            }
            total += dx * h_scale;
        }
        total
    }

    /// Try to encode `text` using THIS existing PDF font without losing any character.
    /// Returns `Ok(EncodedPdfString)` if every character is safely representable in this font,
    /// or `Err(missing_chars)` listing the characters that require an OS TrueType Unicode font.
    pub fn try_encode_text(&self, text: &str) -> std::result::Result<EncodedPdfString, Vec<char>> {
        if self.subtype.as_slice() == b"Type3" {
            return Err(text.chars().collect());
        }

        let mut missing = Vec::new();
        if self.is_composite {
            // For Type0/CID fonts, only reuse if `/ToUnicode` explicitly gives us the exact
            // character->CID code mapping for every char in `text`!
            let mut bytes = Vec::with_capacity(text.len() * 2);
            for ch in text.chars() {
                if let Some(&(code, byte_len)) = self.char_to_code.get(&ch) {
                    if byte_len == 2 {
                        bytes.extend_from_slice(&(code as u16).to_be_bytes());
                    } else {
                        bytes.push(code as u8);
                    }
                } else {
                    if !missing.contains(&ch) {
                        missing.push(ch);
                    }
                }
            }
            if missing.is_empty() {
                return Ok(EncodedPdfString { bytes, is_hex: true });
            }
            return Err(missing);
        }

        // Simple font (`Type1`, `TrueType`):
        let mut bytes = Vec::with_capacity(text.len());
        for ch in text.chars() {
            // Check ToUnicode reverse map first, then encoding map.
            let mapped = self
                .char_to_code
                .get(&ch)
                .and_then(|&(c, len)| (len == 1 && c <= 255).then_some(c as u8))
                .or_else(|| self.char_to_byte.get(&ch).copied());

            if let Some(byte) = mapped {
                // If this simple font is a subset font, verify the code lies inside `/FirstChar..=/LastChar`
                // with a non-zero width (or is space) so we don't emit `.notdef` tofu!
                if self.parsed.is_subset && ch != ' ' {
                    let code = u32::from(byte);
                    let in_widths = code >= self.first_char
                        && ((code - self.first_char) as usize) < self.simple_widths.len()
                        && self.simple_widths[(code - self.first_char) as usize] > 0.0;
                    let in_tounicode = self.to_unicode.contains_key(&code);
                    if !in_widths && !in_tounicode {
                        if !missing.contains(&ch) {
                            missing.push(ch);
                        }
                        continue;
                    }
                }
                bytes.push(byte);
            } else if !missing.contains(&ch) {
                missing.push(ch);
            }
        }
        if missing.is_empty() {
            Ok(EncodedPdfString { bytes, is_hex: false })
        } else {
            Err(missing)
        }
    }

    /// Measure `text` encoded with this font in text-space points.
    pub fn measure_encoded_width(
        &self,
        encoded: &EncodedPdfString,
        font_size: f64,
        char_space: f64,
        word_space: f64,
        h_scale: f64,
    ) -> f64 {
        let glyphs = self.decode_bytes(&encoded.bytes);
        self.measure_decoded_glyphs(&glyphs, font_size, char_space, word_space, h_scale)
    }
}

/// Embedded Unicode TrueType font ready to encode UTF-8 text into 2-byte big-endian GIDs.
#[derive(Clone)]
pub struct EmbeddedUnicodeFont {
    pub resource_name: Vec<u8>,
    pub object_id: ObjectId,
    pub requested_family: String,
    pub actual_family: String,
    pub bold: bool,
    pub italic: bool,
    pub ttf_bytes: Vec<u8>,
    pub used_gids: BTreeMap<u16, char>,
}

impl EmbeddedUnicodeFont {
    /// Encode `text` into 2-byte big-endian TrueType Glyph IDs (`Identity-H`), tracking used GIDs
    /// for `/W` and `/ToUnicode` generation, and return `(hex_bytes, width_in_text_space)`.
    pub fn encode_and_measure(
        &mut self,
        text: &str,
        font_size: f64,
        char_space: f64,
        word_space: f64,
        h_scale: f64,
    ) -> Result<(Vec<u8>, f64)> {
        let face = ttf_parser::Face::parse(&self.ttf_bytes, 0)
            .map_err(|e| Error::new(format!("invalid embedded TTF font: {e:?}")))?;
        let upem = f64::from(face.units_per_em().max(1));
        let mut bytes = Vec::with_capacity(text.len() * 2);
        let mut width = 0.0;

        for ch in text.chars() {
            let gid = face
                .glyph_index(ch)
                .or_else(|| face.glyph_index(' '))
                .map(|g| g.0)
                .unwrap_or(0);
            self.used_gids.entry(gid).or_insert(ch);
            bytes.extend_from_slice(&gid.to_be_bytes());

            let adv_units = face
                .glyph_hor_advance(ttf_parser::GlyphId(gid))
                .map(f64::from)
                .unwrap_or(upem * 0.5);
            let mut dx = (adv_units / upem) * font_size + char_space;
            if ch == ' ' {
                dx += word_space;
            }
            width += dx * h_scale;
        }
        Ok((bytes, width))
    }

    /// Measure `text` width in text-space points using actual TrueType `hmtx` metrics without mutating.
    pub fn measure_text_width(
        &self,
        text: &str,
        font_size: f64,
        char_space: f64,
        word_space: f64,
        h_scale: f64,
    ) -> f64 {
        let Ok(face) = ttf_parser::Face::parse(&self.ttf_bytes, 0) else {
            return text.chars().count() as f64 * font_size * 0.5 * h_scale;
        };
        let upem = f64::from(face.units_per_em().max(1));
        let mut width = 0.0;
        for ch in text.chars() {
            let gid = face
                .glyph_index(ch)
                .or_else(|| face.glyph_index(' '))
                .map(|g| g.0)
                .unwrap_or(0);
            let adv_units = face
                .glyph_hor_advance(ttf_parser::GlyphId(gid))
                .map(f64::from)
                .unwrap_or(upem * 0.5);
            let mut dx = (adv_units / upem) * font_size + char_space;
            if ch == ' ' {
                dx += word_space;
            }
            width += dx * h_scale;
        }
        width
    }
}

/// Cache of OS TrueType fonts embedded into a `PdfContainer` during one save pass.
#[derive(Default)]
pub struct FontEmbedCache {
    /// Keyed by `(canonical_actual_family, bold, italic)`.
    fonts: Vec<EmbeddedUnicodeFont>,
    key_to_idx: HashMap<(String, bool, bool), usize>,
}

impl FontEmbedCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Ensure an OS TrueType Unicode font matching `(requested_family, bold, italic)` and covering
    /// every character of `required_text` is staged in `container`.
    /// Returns `(font_index, optional_substitution_notice)`.
    pub fn ensure_font(
        &mut self,
        container: &mut PdfContainer,
        page_index: usize,
        requested_family: &str,
        bold: bool,
        italic: bool,
        required_text: &str,
        original_font_label: Option<&str>,
        missing_chars: &[char],
    ) -> Result<(usize, Option<FontSubstitutionNotice>)> {
        let (actual_family, ttf_bytes) =
            load_best_matching_ttf(requested_family, bold, italic, required_text)?;
        let key = (actual_family.clone(), bold, italic);

        let notice = if !requested_family.is_empty()
            && !actual_family.eq_ignore_ascii_case(requested_family)
        {
            let missing_str: String = missing_chars.iter().collect();
            Some(FontSubstitutionNotice {
                page_index,
                original_font: original_font_label
                    .unwrap_or(requested_family)
                    .to_string(),
                substituted_font: actual_family.clone(),
                missing_chars: missing_str,
                reason: format!(
                    "Font '{}' unavailable or missing required glyphs; substituted with OS TrueType '{}'",
                    original_font_label.unwrap_or(requested_family),
                    actual_family
                ),
            })
        } else {
            None
        };

        if let Some(&idx) = self.key_to_idx.get(&key) {
            return Ok((idx, notice));
        }

        let idx = self.fonts.len();
        let resource_name = format!("GearU{idx}").into_bytes();
        // Reserve an indirect object ID now; final Type0 dictionary + ToUnicode + /W
        // are written in `finalize(container)` once all used GIDs are collected!
        let object_id = container.alloc_object(CosObj::Null);
        self.fonts.push(EmbeddedUnicodeFont {
            resource_name,
            object_id,
            requested_family: requested_family.to_string(),
            actual_family,
            bold,
            italic,
            ttf_bytes,
            used_gids: BTreeMap::new(),
        });
        self.key_to_idx.insert(key, idx);
        Ok((idx, notice))
    }

    pub fn get(&self, idx: usize) -> &EmbeddedUnicodeFont {
        &self.fonts[idx]
    }

    pub fn get_mut(&mut self, idx: usize) -> &mut EmbeddedUnicodeFont {
        &mut self.fonts[idx]
    }

    /// Return all `(resource_name, object_id)` entries created for injection into `/Resources /Font`.
    pub fn resource_entries(&self) -> Vec<(Vec<u8>, ObjectId)> {
        self.fonts
            .iter()
            .map(|f| (f.resource_name.clone(), f.object_id))
            .collect()
    }

    /// Materialize all staged `Type0` / `CIDFontType2` / `/FontDescriptor` / `/FontFile2` / `/ToUnicode`
    /// objects into `container`.
    pub fn finalize(&self, container: &mut PdfContainer) -> Result<()> {
        for font in &self.fonts {
            build_type0_font_objects(container, font)?;
        }
        Ok(())
    }
}

/// Measure any text string using the best OS TrueType font (for layout/wrapping calculations).
pub fn measure_os_font_width_pt(
    family: &str,
    bold: bool,
    italic: bool,
    text: &str,
    font_size: f64,
    char_space: f64,
    word_space: f64,
    h_scale: f64,
) -> f64 {
    if let Ok((_, ttf_bytes)) = load_best_matching_ttf(family, bold, italic, text) {
        if let Ok(face) = ttf_parser::Face::parse(&ttf_bytes, 0) {
            let upem = f64::from(face.units_per_em().max(1));
            let mut width = 0.0;
            for ch in text.chars() {
                let gid = face
                    .glyph_index(ch)
                    .or_else(|| face.glyph_index(' '))
                    .map(|g| g.0)
                    .unwrap_or(0);
                let adv = face
                    .glyph_hor_advance(ttf_parser::GlyphId(gid))
                    .map(f64::from)
                    .unwrap_or(upem * 0.5);
                let mut dx = (adv / upem) * font_size + char_space;
                if ch == ' ' {
                    dx += word_space;
                }
                width += dx * h_scale;
            }
            return width;
        }
    }
    text.chars().count() as f64 * font_size * 0.5 * h_scale
}

/// Candidate OS TrueType font files ordered by fidelity for `(family, bold, italic)`.
fn candidate_ttf_paths(family: &str, bold: bool, italic: bool) -> Vec<(&'static str, Vec<&'static str>)> {
    let lower = family.to_ascii_lowercase();
    let is_arial = lower.contains("arial") || lower.contains("helvetica") || lower.contains("sans");
    let is_calibri = lower.contains("calibri") || lower.contains("aptos");
    let is_cambria = lower.contains("cambria");
    let is_tahoma = lower.contains("tahoma");
    let is_verdana = lower.contains("verdana");
    let is_courier = lower.contains("courier") || lower.contains("mono") || lower.contains("consolas");
    let is_segoe = lower.contains("segoe");
    let is_georgia = lower.contains("georgia");

    let times_files = match (bold, italic) {
        (true, true) => vec!["timesbi.ttf", "LiberationSerif-BoldItalic.ttf"],
        (true, false) => vec!["timesbd.ttf", "LiberationSerif-Bold.ttf"],
        (false, true) => vec!["timesi.ttf", "LiberationSerif-Italic.ttf"],
        (false, false) => vec!["times.ttf", "LiberationSerif-Regular.ttf"],
    };
    let arial_files = match (bold, italic) {
        (true, true) => vec!["arialbi.ttf", "LiberationSans-BoldItalic.ttf"],
        (true, false) => vec!["arialbd.ttf", "LiberationSans-Bold.ttf"],
        (false, true) => vec!["ariali.ttf", "LiberationSans-Italic.ttf"],
        (false, false) => vec!["arial.ttf", "LiberationSans-Regular.ttf"],
    };
    let calibri_files = match (bold, italic) {
        (true, true) => vec!["calibriz.ttf"],
        (true, false) => vec!["calibrib.ttf"],
        (false, true) => vec!["calibrii.ttf"],
        (false, false) => vec!["calibri.ttf"],
    };
    let cambria_files = match (bold, italic) {
        (true, true) => vec!["cambriaz.ttf"],
        (true, false) => vec!["cambriab.ttf"],
        (false, true) => vec!["cambriai.ttf"],
        (false, false) => vec!["cambria.ttf"], // Note: cambria.ttc is a collection; fall back to times.ttf if missing.
    };
    let tahoma_files = match (bold, italic) {
        (true, _) => vec!["tahomabd.ttf", "tahoma.ttf"],
        (false, _) => vec!["tahoma.ttf"],
    };
    let verdana_files = match (bold, italic) {
        (true, true) => vec!["verdanaz.ttf"],
        (true, false) => vec!["verdanab.ttf"],
        (false, true) => vec!["verdanai.ttf"],
        (false, false) => vec!["verdana.ttf"],
    };
    let courier_files = match (bold, italic) {
        (true, true) => vec!["courbi.ttf", "LiberationMono-BoldItalic.ttf"],
        (true, false) => vec!["courbd.ttf", "LiberationMono-Bold.ttf"],
        (false, true) => vec!["couri.ttf", "LiberationMono-Italic.ttf"],
        (false, false) => vec!["cour.ttf", "LiberationMono-Regular.ttf"],
    };
    let segoe_files = match (bold, italic) {
        (true, true) => vec!["segoeuiz.ttf"],
        (true, false) => vec!["segoeuib.ttf"],
        (false, true) => vec!["segoeuii.ttf"],
        (false, false) => vec!["segoeui.ttf"],
    };
    let georgia_files = match (bold, italic) {
        (true, true) => vec!["georgiaz.ttf"],
        (true, false) => vec!["georgiab.ttf"],
        (false, true) => vec!["georgiai.ttf"],
        (false, false) => vec!["georgia.ttf"],
    };

    let mut list = Vec::new();
    if is_calibri {
        list.push(("Calibri", calibri_files));
        list.push(("Arial", arial_files));
        list.push(("Segoe UI", segoe_files));
        list.push(("Times New Roman", times_files));
    } else if is_cambria {
        list.push(("Cambria", cambria_files));
        list.push(("Times New Roman", times_files));
        list.push(("Georgia", georgia_files));
        list.push(("Arial", arial_files));
    } else if is_tahoma {
        list.push(("Tahoma", tahoma_files));
        list.push(("Arial", arial_files));
        list.push(("Segoe UI", segoe_files));
        list.push(("Times New Roman", times_files));
    } else if is_verdana {
        list.push(("Verdana", verdana_files));
        list.push(("Arial", arial_files));
        list.push(("Segoe UI", segoe_files));
        list.push(("Times New Roman", times_files));
    } else if is_courier {
        list.push(("Courier New", courier_files));
        list.push(("Arial", arial_files));
        list.push(("Times New Roman", times_files));
    } else if is_segoe {
        list.push(("Segoe UI", segoe_files));
        list.push(("Arial", arial_files));
        list.push(("Times New Roman", times_files));
    } else if is_georgia {
        list.push(("Georgia", georgia_files));
        list.push(("Times New Roman", times_files));
        list.push(("Arial", arial_files));
    } else if is_arial {
        list.push(("Arial", arial_files));
        list.push(("Calibri", calibri_files));
        list.push(("Segoe UI", segoe_files));
        list.push(("Times New Roman", times_files));
    } else {
        // Default serif: Times New Roman -> Arial -> Segoe UI -> Tahoma
        list.push(("Times New Roman", times_files));
        list.push(("Arial", arial_files));
        list.push(("Segoe UI", segoe_files));
        list.push(("Tahoma", tahoma_files));
    }
    list
}

fn font_search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(windir) = std::env::var("WINDIR") {
        dirs.push(PathBuf::from(windir).join("Fonts"));
    } else {
        dirs.push(PathBuf::from("C:\\Windows\\Fonts"));
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        dirs.push(PathBuf::from(local).join("Microsoft\\Windows\\Fonts"));
    }
    dirs.push(PathBuf::from("/usr/share/fonts/truetype/liberation"));
    dirs.push(PathBuf::from("/usr/share/fonts/truetype/dejavu"));
    dirs.push(PathBuf::from("/Library/Fonts"));
    dirs
}

fn load_best_matching_ttf(
    family: &str,
    bold: bool,
    italic: bool,
    required_text: &str,
) -> Result<(String, Vec<u8>)> {
    let dirs = font_search_dirs();
    let candidates = candidate_ttf_paths(family, bold, italic);
    let required_chars: Vec<char> = required_text
        .chars()
        .filter(|c| !c.is_control())
        .collect();

    let mut first_valid: Option<(String, Vec<u8>)> = None;

    for (cand_family, files) in candidates {
        for fname in files {
            for dir in &dirs {
                let path = dir.join(fname);
                if let Ok(bytes) = std::fs::read(&path) {
                    // Reject TrueType Collections (`ttcf`) since `/FontFile2` requires single TTF.
                    if bytes.starts_with(b"ttcf") {
                        continue;
                    }
                    if let Ok(face) = ttf_parser::Face::parse(&bytes, 0) {
                        let covers_all = required_chars
                            .iter()
                            .all(|&ch| ch == ' ' || face.glyph_index(ch).is_some());
                        if covers_all {
                            return Ok((cand_family.to_string(), bytes));
                        }
                        if first_valid.is_none() {
                            first_valid = Some((cand_family.to_string(), bytes));
                        }
                    }
                }
            }
        }
    }

    first_valid.ok_or_else(|| {
        Error::new(format!(
            "No usable OS TrueType font found for '{}' (bold={}, italic={})",
            family, bold, italic
        ))
    })
}

/// Build `Type0` + `CIDFontType2` + `/FontDescriptor` + Flate `/FontFile2` + `/ToUnicode` CMap
/// into `container` at `font.object_id`.
fn build_type0_font_objects(container: &mut PdfContainer, font: &EmbeddedUnicodeFont) -> Result<()> {
    let face = ttf_parser::Face::parse(&font.ttf_bytes, 0)
        .map_err(|e| Error::new(format!("invalid TTF during embed: {e:?}")))?;
    let upem = f64::from(face.units_per_em().max(1));
    let scale = 1000.0 / upem;

    let bbox = face.global_bounding_box();
    let ascent = (f64::from(face.ascender()) * scale).round() as i64;
    let descent = (f64::from(face.descender()) * scale).round() as i64;
    let cap_height = face
        .capital_height()
        .map(|h| (f64::from(h) * scale).round() as i64)
        .unwrap_or((ascent as f64 * 0.72).round() as i64);

    let ps_base = format!(
        "GearOffice-{}{}{}",
        font.actual_family
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect::<String>(),
        if font.bold { "Bold" } else { "" },
        if font.italic { "Italic" } else { "" }
    );

    // 1. `/FontFile2` (Flate-compressed TrueType program)
    let compressed = compress_to_vec_zlib(&font.ttf_bytes, 6);
    let mut ff_dict = CosDict::new();
    ff_dict.set(b"Length".to_vec(), CosObj::Int(compressed.len() as i64));
    ff_dict.set(b"Length1".to_vec(), CosObj::Int(font.ttf_bytes.len() as i64));
    ff_dict.set(b"Filter".to_vec(), CosObj::Name(b"FlateDecode".to_vec()));
    let ff_id = container.alloc_object(CosObj::Stream {
        dict: ff_dict,
        data: StreamData::Owned {
            bytes: compressed,
            encoded: true,
        },
    });

    // 2. `/FontDescriptor`
    let mut flags: i64 = 32; // Nonsymbolic
    if font.italic {
        flags |= 64;
    }
    let mut fd_dict = CosDict::new();
    fd_dict.set(b"Type".to_vec(), CosObj::Name(b"FontDescriptor".to_vec()));
    fd_dict.set(b"FontName".to_vec(), CosObj::Name(ps_base.as_bytes().to_vec()));
    fd_dict.set(b"Flags".to_vec(), CosObj::Int(flags));
    fd_dict.set(
        b"FontBBox".to_vec(),
        CosObj::Array(vec![
            CosObj::Int((f64::from(bbox.x_min) * scale).round() as i64),
            CosObj::Int((f64::from(bbox.y_min) * scale).round() as i64),
            CosObj::Int((f64::from(bbox.x_max) * scale).round() as i64),
            CosObj::Int((f64::from(bbox.y_max) * scale).round() as i64),
        ]),
    );
    fd_dict.set(
        b"ItalicAngle".to_vec(),
        CosObj::Int(if font.italic { -12 } else { 0 }),
    );
    fd_dict.set(b"Ascent".to_vec(), CosObj::Int(ascent));
    fd_dict.set(b"Descent".to_vec(), CosObj::Int(descent));
    fd_dict.set(b"CapHeight".to_vec(), CosObj::Int(cap_height));
    fd_dict.set(b"StemV".to_vec(), CosObj::Int(if font.bold { 120 } else { 80 }));
    fd_dict.set(b"FontFile2".to_vec(), CosObj::Ref(ff_id));
    let fd_id = container.alloc_object(CosObj::Dict(fd_dict));

    // 3. `/W` array for all used GIDs (plus ASCII printable range so subsequent tools see clean widths)
    let mut widths_map: BTreeMap<u16, i64> = BTreeMap::new();
    for (&gid, _) in &font.used_gids {
        let adv = face
            .glyph_hor_advance(ttf_parser::GlyphId(gid))
            .map(|w| (f64::from(w) * scale).round() as i64)
            .unwrap_or(500);
        widths_map.insert(gid, adv);
    }
    let mut w_array = Vec::new();
    for (gid, adv) in widths_map {
        w_array.push(CosObj::Int(i64::from(gid)));
        w_array.push(CosObj::Array(vec![CosObj::Int(adv)]));
    }

    // 4. `/CIDSystemInfo` + `CIDFontType2`
    let mut csi = CosDict::new();
    csi.set(
        b"Registry".to_vec(),
        CosObj::Str(CosString::Literal(b"Adobe".to_vec())),
    );
    csi.set(
        b"Ordering".to_vec(),
        CosObj::Str(CosString::Literal(b"Identity".to_vec())),
    );
    csi.set(b"Supplement".to_vec(), CosObj::Int(0));

    let mut cid_dict = CosDict::new();
    cid_dict.set(b"Type".to_vec(), CosObj::Name(b"Font".to_vec()));
    cid_dict.set(b"Subtype".to_vec(), CosObj::Name(b"CIDFontType2".to_vec()));
    cid_dict.set(b"BaseFont".to_vec(), CosObj::Name(ps_base.as_bytes().to_vec()));
    cid_dict.set(b"CIDSystemInfo".to_vec(), CosObj::Dict(csi));
    cid_dict.set(b"FontDescriptor".to_vec(), CosObj::Ref(fd_id));
    cid_dict.set(b"DW".to_vec(), CosObj::Int(500));
    if !w_array.is_empty() {
        cid_dict.set(b"W".to_vec(), CosObj::Array(w_array));
    }
    cid_dict.set(b"CIDToGIDMap".to_vec(), CosObj::Name(b"Identity".to_vec()));
    let cid_id = container.alloc_object(CosObj::Dict(cid_dict));

    // 5. `/ToUnicode` CMap (chunked <= 100 entries per `beginbfchar`, UTF-16BE destinations)
    let cmap = build_tounicode_cmap(&font.used_gids);
    let cmap_comp = compress_to_vec_zlib(&cmap, 6);
    let mut tu_dict = CosDict::new();
    tu_dict.set(b"Length".to_vec(), CosObj::Int(cmap_comp.len() as i64));
    tu_dict.set(b"Filter".to_vec(), CosObj::Name(b"FlateDecode".to_vec()));
    let tu_id = container.alloc_object(CosObj::Stream {
        dict: tu_dict,
        data: StreamData::Owned {
            bytes: cmap_comp,
            encoded: true,
        },
    });

    // 6. `Type0` root font dictionary at pre-allocated `font.object_id`.
    let mut type0 = CosDict::new();
    type0.set(b"Type".to_vec(), CosObj::Name(b"Font".to_vec()));
    type0.set(b"Subtype".to_vec(), CosObj::Name(b"Type0".to_vec()));
    type0.set(b"BaseFont".to_vec(), CosObj::Name(ps_base.as_bytes().to_vec()));
    type0.set(b"Encoding".to_vec(), CosObj::Name(b"Identity-H".to_vec()));
    type0.set(b"DescendantFonts".to_vec(), CosObj::Array(vec![CosObj::Ref(cid_id)]));
    type0.set(b"ToUnicode".to_vec(), CosObj::Ref(tu_id));
    container.set_object(font.object_id, CosObj::Dict(type0));
    Ok(())
}

fn build_tounicode_cmap(used_gids: &BTreeMap<u16, char>) -> Vec<u8> {
    let mut s = String::from(
        "/CIDInit /ProcSet findresource begin\n\
         12 dict begin\n\
         begincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /GearOffice-Unicode def\n\
         /CMapType 2 def\n\
         1 begincodespacerange\n\
         <0000> <FFFF>\n\
         endcodespacerange\n",
    );

    let entries: Vec<(u16, char)> = used_gids.iter().map(|(&g, &c)| (g, c)).collect();
    for chunk in entries.chunks(100) {
        s.push_str(&format!("{} beginbfchar\n", chunk.len()));
        for &(gid, ch) in chunk {
            let mut u16_buf = [0u16; 2];
            let units = ch.encode_utf16(&mut u16_buf);
            s.push_str(&format!("<{gid:04X}> <"));
            for u in units {
                s.push_str(&format!("{u:04X}"));
            }
            s.push_str(">\n");
        }
        s.push_str("endbfchar\n");
    }

    s.push_str(
        "endcmap\n\
         CMapName currentdict /CMap defineresource pop\n\
         end\n\
         end\n",
    );
    s.into_bytes()
}

/// Parse CID `/W` array (`c [w1 w2 ...]` and `c_first c_last w`) into `cid_widths`.
fn parse_cid_widths_array(arr: &[CosObj], out: &mut HashMap<u32, f64>) {
    let mut i = 0;
    while i + 1 < arr.len() {
        let Some(first) = arr[i].as_int() else {
            i += 1;
            continue;
        };
        match &arr[i + 1] {
            CosObj::Array(widths) => {
                for (offset, w_obj) in widths.iter().enumerate() {
                    if let Some(w) = w_obj.as_f64() {
                        out.insert((first + offset as i64).max(0) as u32, w);
                    }
                }
                i += 2;
            }
            other => {
                if let (Some(last), Some(w)) = (
                    other.as_int(),
                    arr.get(i + 2).and_then(CosObj::as_f64),
                ) {
                    let lo = first.max(0) as u32;
                    let hi = last.max(0).min(first + 65536) as u32;
                    for c in lo..=hi {
                        out.insert(c, w);
                    }
                    i += 3;
                } else {
                    i += 1;
                }
            }
        }
    }
}

/// Parse a PDF `/ToUnicode` CMap stream (`beginbfchar` & `beginbfrange`).
/// Returns the dominant source code byte length (`1` or `2`) if found.
pub fn parse_tounicode_cmap(
    cmap_bytes: &[u8],
    forward: &mut HashMap<u32, String>,
    reverse: &mut HashMap<char, (u32, usize)>,
) -> Option<usize> {
    let text = String::from_utf8_lossy(cmap_bytes);
    let tokens = tokenize_cmap(&text);
    let mut detected_len: Option<usize> = None;

    let mut i = 0;
    while i < tokens.len() {
        if tokens[i] == "beginbfchar" {
            i += 1;
            while i + 1 < tokens.len() && tokens[i] != "endbfchar" {
                if let (Some((src_code, src_len)), Some(dst_str)) =
                    (parse_hex_code(&tokens[i]), parse_hex_utf16(&tokens[i + 1]))
                {
                    detected_len.get_or_insert(src_len);
                    insert_cmap_entry(src_code, src_len, dst_str, forward, reverse);
                    i += 2;
                } else {
                    i += 1;
                }
            }
        } else if tokens[i] == "beginbfrange" {
            i += 1;
            while i + 2 < tokens.len() && tokens[i] != "endbfrange" {
                let Some((lo, src_len)) = parse_hex_code(&tokens[i]) else {
                    i += 1;
                    continue;
                };
                let Some((hi, _)) = parse_hex_code(&tokens[i + 1]) else {
                    i += 1;
                    continue;
                };
                detected_len.get_or_insert(src_len);
                if tokens[i + 2] == "[" {
                    i += 3;
                    let mut cur = lo;
                    while i < tokens.len() && tokens[i] != "]" {
                        if let Some(dst_str) = parse_hex_utf16(&tokens[i]) {
                            if cur <= hi {
                                insert_cmap_entry(cur, src_len, dst_str, forward, reverse);
                            }
                            cur = cur.saturating_add(1);
                        }
                        i += 1;
                    }
                    if i < tokens.len() && tokens[i] == "]" {
                        i += 1;
                    }
                } else if let Some(mut dst_bytes) = parse_hex_bytes(&tokens[i + 2]) {
                    let count = hi.saturating_sub(lo).min(4096);
                    for offset in 0..=count {
                        let dst_str = decode_utf16be_bytes(&dst_bytes);
                        insert_cmap_entry(lo + offset, src_len, dst_str, forward, reverse);
                        increment_be_bytes(&mut dst_bytes);
                    }
                    i += 3;
                } else {
                    i += 1;
                }
            }
        } else {
            i += 1;
        }
    }
    detected_len
}

fn insert_cmap_entry(
    code: u32,
    byte_len: usize,
    dst: String,
    forward: &mut HashMap<u32, String>,
    reverse: &mut HashMap<char, (u32, usize)>,
) {
    if dst.is_empty() {
        return;
    }
    let mut chars = dst.chars();
    if let (Some(ch), None) = (chars.next(), chars.next()) {
        reverse.entry(ch).or_insert((code, byte_len));
    }
    forward.insert(code, dst);
}

fn tokenize_cmap(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
        } else if b == b'%' {
            while i < bytes.len() && bytes[i] != b'\n' && bytes[i] != b'\r' {
                i += 1;
            }
        } else if b == b'<' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'<' {
                out.push("<<".to_string());
                i += 2;
            } else {
                let start = i;
                i += 1;
                while i < bytes.len() && bytes[i] != b'>' {
                    i += 1;
                }
                if i < bytes.len() {
                    i += 1;
                }
                out.push(s[start..i].to_string());
            }
        } else if b == b'>' && i + 1 < bytes.len() && bytes[i + 1] == b'>' {
            out.push(">>".to_string());
            i += 2;
        } else if b == b'[' || b == b']' {
            out.push((b as char).to_string());
            i += 1;
        } else {
            let start = i;
            while i < bytes.len()
                && !bytes[i].is_ascii_whitespace()
                && !matches!(bytes[i], b'<' | b'>' | b'[' | b']' | b'%')
            {
                i += 1;
            }
            out.push(s[start..i].to_string());
        }
    }
    out
}

fn parse_hex_bytes(tok: &str) -> Option<Vec<u8>> {
    let inner = tok.strip_prefix('<')?.strip_suffix('>')?;
    let hex: String = inner.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.is_empty() {
        return None;
    }
    let padded = if hex.len() % 2 == 1 {
        format!("{hex}0")
    } else {
        hex
    };
    let mut bytes = Vec::with_capacity(padded.len() / 2);
    for pair in padded.as_bytes().chunks_exact(2) {
        let s = std::str::from_utf8(pair).ok()?;
        bytes.push(u8::from_str_radix(s, 16).ok()?);
    }
    Some(bytes)
}

fn parse_hex_code(tok: &str) -> Option<(u32, usize)> {
    let bytes = parse_hex_bytes(tok)?;
    if bytes.is_empty() || bytes.len() > 4 {
        return None;
    }
    let mut val = 0u32;
    for &b in &bytes {
        val = (val << 8) | u32::from(b);
    }
    Some((val, bytes.len()))
}

fn parse_hex_utf16(tok: &str) -> Option<String> {
    let bytes = parse_hex_bytes(tok)?;
    Some(decode_utf16be_bytes(&bytes))
}

fn decode_utf16be_bytes(bytes: &[u8]) -> String {
    if bytes.len() == 1 {
        return char::from(bytes[0]).to_string();
    }
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_be_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&units)
}

fn increment_be_bytes(bytes: &mut [u8]) {
    for b in bytes.iter_mut().rev() {
        let (next, carry) = b.overflowing_add(1);
        *b = next;
        if !carry {
            break;
        }
    }
}

fn populate_base_encoding(kind: BaseEncodingKind, map: &mut HashMap<u8, char>) {
    match kind {
        BaseEncodingKind::MacRoman => {
            for b in 0u8..=255 {
                if let Some(ch) = macroman_byte_to_char(b) {
                    map.insert(b, ch);
                }
            }
        }
        BaseEncodingKind::WinAnsi | BaseEncodingKind::Standard | BaseEncodingKind::Identity => {
            for b in 0x20u8..=0xFF {
                map.insert(b, winansi_byte_to_char(b));
            }
        }
    }
}

pub fn winansi_byte_to_char(b: u8) -> char {
    match b {
        0x80 => '\u{20AC}', // €
        0x82 => '\u{201A}', // ‚
        0x83 => '\u{0192}', // ƒ
        0x84 => '\u{201E}', // „
        0x85 => '\u{2026}', // …
        0x86 => '\u{2020}', // †
        0x87 => '\u{2021}', // ‡
        0x88 => '\u{02C6}', // ˆ
        0x89 => '\u{2030}', // ‰
        0x8A => '\u{0160}', // Š
        0x8B => '\u{2039}', // ‹
        0x8C => '\u{0152}', // Œ
        0x8E => '\u{017D}', // Ž
        0x91 => '\u{2018}', // ‘
        0x92 => '\u{2019}', // ’
        0x93 => '\u{201C}', // “
        0x94 => '\u{201D}', // ”
        0x95 => '\u{2022}', // •
        0x96 => '\u{2013}', // –
        0x97 => '\u{2014}', // —
        0x98 => '\u{02DC}', // ˜
        0x99 => '\u{2122}', // ™
        0x9A => '\u{0161}', // š
        0x9B => '\u{203A}', // ›
        0x9C => '\u{0153}', // œ
        0x9E => '\u{017E}', // ž
        0x9F => '\u{0178}', // Ÿ
        other => char::from(other),
    }
}

fn macroman_byte_to_char(b: u8) -> Option<char> {
    if (0x20..=0x7E).contains(&b) {
        return Some(char::from(b));
    }
    const HIGH: [char; 128] = [
        'Ä', 'Å', 'Ç', 'É', 'Ñ', 'Ö', 'Ü', 'á', 'à', 'â', 'ä', 'ã', 'å', 'ç', 'é', 'è',
        'ê', 'ë', 'í', 'ì', 'î', 'ï', 'ñ', 'ó', 'ò', 'ô', 'ö', 'õ', 'ú', 'ù', 'û', 'ü',
        '†', '°', '¢', '£', '§', '•', '¶', 'ß', '®', '©', '™', '´', '¨', '≠', 'Æ', 'Ø',
        '∞', '±', '≤', '≥', '¥', 'µ', '∂', '∑', '∏', 'π', '∫', 'ª', 'º', 'Ω', 'æ', 'ø',
        '¿', '¡', '¬', '√', 'ƒ', '≈', '∆', '«', '»', '…', '\u{00A0}', 'À', 'Ã', 'Õ', 'Œ', 'œ',
        '–', '—', '“', '”', '‘', '’', '÷', '◊', 'ÿ', 'Ÿ', '⁄', '€', '‹', '›', 'ﬁ', 'ﬂ',
        '‡', '·', '‚', '„', '‰', 'Â', 'Ê', 'Á', 'Ë', 'È', 'Í', 'Î', 'Ï', 'Ì', 'Ó', 'Ô',
        '\u{F8FF}', 'Ò', 'Ú', 'Û', 'Ù', 'ı', 'ˆ', '˜', '¯', '˘', '˙', '˚', '¸', '˝', '˛', 'ˇ',
    ];
    (b >= 0x80).then(|| HIGH[(b - 0x80) as usize])
}

/// Map common Adobe Glyph List names (plus `uniXXXX` / `uXXXX`) to Unicode scalar values.
pub fn adobe_glyph_name_to_char(name: &[u8]) -> Option<char> {
    let s = std::str::from_utf8(name).ok()?;
    if s.len() == 1 {
        return s.chars().next();
    }
    if let Some(hex) = s.strip_prefix("uni")
        && hex.len() == 4
        && let Ok(code) = u32::from_str_radix(hex, 16)
    {
        return char::from_u32(code);
    }
    if let Some(hex) = s.strip_prefix('u')
        && (4..=6).contains(&hex.len())
        && hex.chars().all(|c| c.is_ascii_hexdigit())
        && let Ok(code) = u32::from_str_radix(hex, 16)
    {
        return char::from_u32(code);
    }
    Some(match s {
        "space" | "nbspace" => ' ',
        "exclam" => '!',
        "quotedbl" => '"',
        "numbersign" => '#',
        "dollar" => '$',
        "percent" => '%',
        "ampersand" => '&',
        "quotesingle" => '\'',
        "parenleft" => '(',
        "parenright" => ')',
        "asterisk" => '*',
        "plus" => '+',
        "comma" => ',',
        "hyphen" | "minus" => '-',
        "period" => '.',
        "slash" => '/',
        "zero" => '0',
        "one" => '1',
        "two" => '2',
        "three" => '3',
        "four" => '4',
        "five" => '5',
        "six" => '6',
        "seven" => '7',
        "eight" => '8',
        "nine" => '9',
        "colon" => ':',
        "semicolon" => ';',
        "less" => '<',
        "equal" => '=',
        "greater" => '>',
        "question" => '?',
        "at" => '@',
        "bracketleft" => '[',
        "backslash" => '\\',
        "bracketright" => ']',
        "asciicircum" => '^',
        "underscore" => '_',
        "grave" => '`',
        "braceleft" => '{',
        "bar" => '|',
        "braceright" => '}',
        "asciitilde" => '~',
        "endash" => '–',
        "emdash" => '—',
        "quoteleft" => '‘',
        "quoteright" => '’',
        "quotedblleft" => '“',
        "quotedblright" => '”',
        "bullet" => '•',
        "ellipsis" => '…',
        "Euro" => '€',
        "Agrave" => 'À',
        "Aacute" => 'Á',
        "Acircumflex" => 'Â',
        "Atilde" => 'Ã',
        "Abreve" => 'Ă',
        "Ccedilla" => 'Ç',
        "Dcroat" => 'Đ',
        "Egrave" => 'È',
        "Eacute" => 'É',
        "Ecircumflex" => 'Ê',
        "Igrave" => 'Ì',
        "Iacute" => 'Í',
        "Ograve" => 'Ò',
        "Oacute" => 'Ó',
        "Ocircumflex" => 'Ô',
        "Otilde" => 'Õ',
        "Ohorn" => 'Ơ',
        "Ugrave" => 'Ù',
        "Uacute" => 'Ú',
        "Uhorn" => 'Ư',
        "Yacute" => 'Ý',
        "agrave" => 'à',
        "aacute" => 'á',
        "acircumflex" => 'â',
        "atilde" => 'ã',
        "abreve" => 'ă',
        "ccedilla" => 'ç',
        "dcroat" => 'đ',
        "egrave" => 'è',
        "eacute" => 'é',
        "ecircumflex" => 'ê',
        "igrave" => 'ì',
        "iacute" => 'í',
        "ograve" => 'ò',
        "oacute" => 'ó',
        "ocircumflex" => 'ô',
        "otilde" => 'õ',
        "ohorn" => 'ơ',
        "ugrave" => 'ù',
        "uacute" => 'ú',
        "uhorn" => 'ư',
        "yacute" => 'ý',
        _ => return None,
    })
}
