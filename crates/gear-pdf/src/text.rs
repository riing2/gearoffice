// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Explicit PDF Text Extraction & Editable Text-Object Locator (`gear-pdf` 1.0 + Native 1.0).
//!
//! Strictly distinguishes mapped Unicode text vs unmapped glyph codes (`unmapped_code_count`)
//! and NEVER guesses text when a font lacks a valid encoding or `ToUnicode` CMap!
//!
//! For object-level text editing (§3), `extract_editable_text_objects()` records the exact
//! source byte range of each `Tj`/`TJ` operator inside the decoded page content stream, along
//! with its active font, size, text matrix `(tx, ty)`, estimated bounding box, and whether
//! reverse glyph encoding is safe.

use std::collections::HashMap;
use std::ops::Range;

use crate::cos::PdfRect;

/// Explicit `ToUnicode` CMap mapping raw character codes <-> Unicode strings.
#[derive(Clone, Debug, Default)]
pub struct ToUnicodeMap {
    pub code_to_unicode: HashMap<u32, String>,
    pub unicode_to_code: HashMap<String, u32>,
}

impl ToUnicodeMap {
    /// Parses `beginbfchar ... endbfchar` and `beginbfrange ... endbfrange` sections from a CMap.
    pub fn parse(cmap_bytes: &[u8]) -> Self {
        let mut map = HashMap::new();
        let mut rev = HashMap::new();
        let text = String::from_utf8_lossy(cmap_bytes);
        let mut in_bfchar = false;
        let mut in_bfrange = false;

        for line in text.lines() {
            let l = line.trim();
            if l.ends_with("beginbfchar") {
                in_bfchar = true;
                continue;
            }
            if l == "endbfchar" {
                in_bfchar = false;
                continue;
            }
            if l.ends_with("beginbfrange") {
                in_bfrange = true;
                continue;
            }
            if l == "endbfrange" {
                in_bfrange = false;
                continue;
            }

            if in_bfchar {
                let hex_parts = extract_hex_tokens(l);
                if hex_parts.len() >= 2 {
                    if let Ok(code) = u32::from_str_radix(hex_parts[0], 16) {
                        if let Some(decoded) = decode_utf16be_hex(hex_parts[1]) {
                            rev.entry(decoded.clone()).or_insert(code);
                            map.insert(code, decoded);
                        }
                    }
                }
            } else if in_bfrange {
                let hex_parts = extract_hex_tokens(l);
                if hex_parts.len() >= 3 {
                    if let (Ok(start), Ok(end), Ok(dst_start)) = (
                        u32::from_str_radix(hex_parts[0], 16),
                        u32::from_str_radix(hex_parts[1], 16),
                        u32::from_str_radix(hex_parts[2], 16),
                    ) {
                        // Guard against pathological huge CMap ranges.
                        let span = end.saturating_sub(start).min(4096);
                        for offset in 0..=span {
                            let code = start + offset;
                            if let Some(ch) = char::from_u32(dst_start + offset) {
                                let s = ch.to_string();
                                rev.entry(s.clone()).or_insert(code);
                                map.insert(code, s);
                            }
                        }
                    }
                }
            }
        }
        Self {
            code_to_unicode: map,
            unicode_to_code: rev,
        }
    }

    /// Attempts to encode `new_text` back into single-byte PDF character codes using this CMap.
    /// Returns `None` if ANY character lacks a verified mapping (prevents silent garbling!).
    pub fn encode_single_byte(&self, new_text: &str) -> Option<Vec<u8>> {
        let mut out = Vec::with_capacity(new_text.len());
        for ch in new_text.chars() {
            let key = ch.to_string();
            let &code = self.unicode_to_code.get(&key)?;
            if code > 0xFF {
                return None;
            }
            out.push(code as u8);
        }
        Some(out)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExtractedTextRun {
    pub text: String,
    pub tx: f64,
    pub ty: f64,
    pub font_name: Option<String>,
    pub font_size: f64,
    pub unmapped_code_count: usize,
}

/// Source-anchored PDF text object inside a page's decoded content stream (§3).
#[derive(Clone, Debug, PartialEq)]
pub struct EditableTextObject {
    /// Stable 0-based index of this text operator within the page's decoded content stream.
    pub object_index: usize,
    /// Exact byte range of the literal operand `(...)` inside the decoded content stream.
    pub operand_byte_range: Range<usize>,
    /// Decoded Unicode text.
    pub text: String,
    /// Text-space origin `(tx, ty)` in PDF points.
    pub tx: f64,
    pub ty: f64,
    /// Active font resource name (e.g. `F1`) and size in points.
    pub font_name: Option<String>,
    pub font_size: f64,
    /// Approximate bounding box in PDF user space (`1 pt = 1/72 in`).
    pub bounds: PdfRect,
    /// Count of glyphs that could not be mapped cleanly to Unicode.
    pub unmapped_code_count: usize,
    /// Whether this text object can be safely edited in-place without risking corrupted encoding.
    pub is_safely_editable: bool,
    pub edit_block_reason: Option<String>,
}

/// Extracts positioned text runs in stream (visual) order from a decoded PDF page content stream.
pub fn extract_text_runs_from_stream(
    content_stream: &[u8],
    to_unicode: Option<&ToUnicodeMap>,
) -> Vec<ExtractedTextRun> {
    extract_editable_text_objects(content_stream, to_unicode)
        .into_iter()
        .map(|obj| ExtractedTextRun {
            text: obj.text,
            tx: obj.tx,
            ty: obj.ty,
            font_name: obj.font_name,
            font_size: obj.font_size,
            unmapped_code_count: obj.unmapped_code_count,
        })
        .collect()
}

/// Locates every `BT..ET` literal text operator (`Tj`) with its exact byte range in `content_stream`
/// so object-level editing replaces the true source operator rather than painting an overlay (§3).
pub fn extract_editable_text_objects(
    content_stream: &[u8],
    to_unicode: Option<&ToUnicodeMap>,
) -> Vec<EditableTextObject> {
    let mut objects = Vec::new();
    let s = String::from_utf8_lossy(content_stream);
    let mut in_text = false;
    let mut tx = 0.0f64;
    let mut ty = 0.0f64;
    let mut cur_font: Option<String> = None;
    let mut cur_size = 12.0f64;
    let mut byte_cursor = 0usize;

    for raw_line in s.split_inclusive('\n') {
        let line_start = byte_cursor;
        byte_cursor += raw_line.len();
        let line = raw_line.trim();
        let trim_offset = raw_line.find(line).unwrap_or(0);

        if line == "BT" || line.starts_with("BT ") {
            in_text = true;
            tx = 0.0;
            ty = 0.0;
        }
        if !in_text {
            continue;
        }
        if line.contains(" Tf") {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 3 {
                if let Some(name) = parts[0].strip_prefix('/') {
                    cur_font = Some(name.to_string());
                }
                if let Ok(sz) = parts[1].parse::<f64>() {
                    cur_size = sz;
                }
            }
        }
        if line.ends_with(" Td") || line.ends_with(" TD") {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 3 {
                if let (Ok(dx), Ok(dy)) = (parts[0].parse::<f64>(), parts[1].parse::<f64>()) {
                    tx += dx;
                    ty += dy;
                }
            }
        } else if line.ends_with(" Tm") {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 7 {
                if let (Ok(e), Ok(f)) = (parts[4].parse::<f64>(), parts[5].parse::<f64>()) {
                    tx = e;
                    ty = f;
                }
            }
        }

        // Literal string `(Hello) Tj` (supports both multi-line and single-line `BT ... (Hello) Tj ET`)
        if line.contains(") Tj") || line.ends_with("Tj") {
            if let (Some(open), Some(close)) = (line.find('('), line.rfind(')')) {
                if close > open {
                    let raw = &line[open + 1..close];
                    let unescaped = unescape_pdf_literal(raw.as_bytes());
                    let (mapped, unmapped) = map_pdf_bytes(&unescaped, to_unicode);
                    let abs_start = line_start + trim_offset + open;
                    let abs_end = line_start + trim_offset + close + 1;
                    let est_width = (mapped.chars().count().max(1) as f64) * cur_size * 0.55;
                    let (is_safe, reason) = if unmapped > 0 {
                        (
                            false,
                            Some(format!(
                                "{unmapped} glyph code(s) lack verified Unicode/encoding mapping"
                            )),
                        )
                    } else {
                        (true, None)
                    };
                    objects.push(EditableTextObject {
                        object_index: objects.len(),
                        operand_byte_range: abs_start..abs_end,
                        text: mapped,
                        tx,
                        ty,
                        font_name: cur_font.clone(),
                        font_size: cur_size,
                        bounds: PdfRect {
                            llx: tx,
                            lly: ty - cur_size * 0.2,
                            urx: tx + est_width,
                            ury: ty + cur_size * 0.9,
                        },
                        unmapped_code_count: unmapped,
                        is_safely_editable: is_safe,
                        edit_block_reason: reason,
                    });
                }
            }
        }

        if line == "ET" || line.ends_with(" ET") {
            in_text = false;
        }
    }

    objects
}

/// Validates whether `new_text` can be safely encoded for an in-place literal string replacement.
/// Returns the encoded raw PDF bytes (before literal escaping) or an explicit reason why not.
pub fn encode_replacement_text(
    new_text: &str,
    to_unicode: Option<&ToUnicodeMap>,
) -> Result<Vec<u8>, String> {
    if let Some(cmap) = to_unicode {
        cmap.encode_single_byte(new_text).ok_or_else(|| {
            "target text contains characters not present in the font's ToUnicode CMap (use Annotation Mode or embed a full Unicode font)".to_string()
        })
    } else if new_text.bytes().all(|b| (0x20..=0x7E).contains(&b)) {
        Ok(new_text.as_bytes().to_vec())
    } else {
        Err(
            "source font uses standard single-byte PDF encoding without Unicode CMap; non-ASCII characters cannot be written safely in place (use Annotation Mode)"
                .to_string(),
        )
    }
}

fn unescape_pdf_literal(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'\\' && i + 1 < raw.len() {
            i += 1;
            match raw[i] {
                b'n' => out.push(b'\n'),
                b'r' => out.push(b'\r'),
                b't' => out.push(b'\t'),
                b'(' => out.push(b'('),
                b')' => out.push(b')'),
                b'\\' => out.push(b'\\'),
                other => out.push(other),
            }
        } else {
            out.push(raw[i]);
        }
        i += 1;
    }
    out
}

fn map_pdf_bytes(bytes: &[u8], to_unicode: Option<&ToUnicodeMap>) -> (String, usize) {
    if let Some(cmap) = to_unicode {
        let mut out = String::new();
        let mut unmapped = 0usize;
        for &b in bytes {
            if let Some(s) = cmap.code_to_unicode.get(&(b as u32)) {
                out.push_str(s);
            } else {
                unmapped += 1;
            }
        }
        (out, unmapped)
    } else {
        // Without ToUnicode CMap, only printable ASCII bytes are directly decoded; high bytes
        // are counted as unmapped instead of guessed!
        let mut out = String::new();
        let mut unmapped = 0usize;
        for &b in bytes {
            if (0x20..=0x7E).contains(&b) {
                out.push(b as char);
            } else {
                unmapped += 1;
            }
        }
        (out, unmapped)
    }
}

fn extract_hex_tokens(line: &str) -> Vec<&str> {
    line.split('<')
        .skip(1)
        .filter_map(|p| p.split('>').next())
        .collect()
}

fn decode_utf16be_hex(hex: &str) -> Option<String> {
    if hex.len() % 4 != 0 || hex.is_empty() {
        return None;
    }
    let mut units = Vec::with_capacity(hex.len() / 4);
    for chunk in hex.as_bytes().chunks_exact(4) {
        let s = std::str::from_utf8(chunk).ok()?;
        let u = u16::from_str_radix(s, 16).ok()?;
        units.push(u);
    }
    String::from_utf16(&units).ok()
}
