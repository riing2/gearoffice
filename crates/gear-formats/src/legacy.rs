// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Independent Legacy Office & Text Format Readers (`gear-formats` 1.0, §4, §7).
//!
//! - OLE/CFB `[MS-CFB]` container header & stream detector (`DOC`, `XLS`, `PPT`, `EncryptedPackage`).
//! - Bounded RFC 4180 CSV/TSV parser.
//! - Bounded RTF 1.x text extractor.
//! - Safe HTML text extractor (strips `<script>`/`<style>`, NEVER loads remote URLs).
//! - Plain TXT reader with UTF-8/UTF-16 BOM handling.
//! - ZERO dependency on Microsoft Office runtime or COM Automation.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormatSecurityLimits {
    pub max_input_bytes: usize,
    pub max_rows: usize,
    pub max_cols_per_row: usize,
    pub max_nesting_depth: usize,
}

impl Default for FormatSecurityLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: 128 * 1024 * 1024,
            max_rows: 1_048_576,
            max_cols_per_row: 16_384,
            max_nesting_depth: 128,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OleLegacyKind {
    WordDoc,
    ExcelXls,
    PowerPointPpt,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OleCfbInspection {
    pub major_version: u16,
    pub minor_version: u16,
    pub sector_size: usize,
    pub detected_kind: OleLegacyKind,
    pub has_encrypted_package: bool,
    pub has_vba_storage: bool,
}

const OLE_CFB_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

/// Inspects an OLE/CFB `[MS-CFB]` compound binary header and UTF-16LE directory stream markers.
pub fn inspect_ole_cfb_header(bytes: &[u8]) -> Option<OleCfbInspection> {
    if bytes.len() < 512 || bytes[..8] != OLE_CFB_MAGIC {
        return None;
    }
    let minor_version = u16::from_le_bytes([bytes[24], bytes[25]]);
    let major_version = u16::from_le_bytes([bytes[26], bytes[27]]);
    let sector_shift = u16::from_le_bytes([bytes[30], bytes[31]]).clamp(9, 12);
    let sector_size = 1usize << sector_shift;

    let has_utf16le = |ascii: &str| -> bool {
        let needle: Vec<u8> = ascii.bytes().flat_map(|b| [b, 0u8]).collect();
        bytes.windows(needle.len()).any(|w| w == needle.as_slice())
    };

    let has_encrypted_package = has_utf16le("EncryptedPackage");
    let has_vba_storage = has_utf16le("Macros") || has_utf16le("_VBA_PROJECT_CUR");

    let detected_kind = if has_utf16le("WordDocument") {
        OleLegacyKind::WordDoc
    } else if has_utf16le("Workbook") || has_utf16le("Book") {
        OleLegacyKind::ExcelXls
    } else if has_utf16le("PowerPoint Document") {
        OleLegacyKind::PowerPointPpt
    } else {
        OleLegacyKind::Unknown
    };

    Some(OleCfbInspection {
        major_version,
        minor_version,
        sector_size,
        detected_kind,
        has_encrypted_package,
        has_vba_storage,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LegacyImportDocument {
    Paragraphs(Vec<String>),
    Grid(Vec<Vec<String>>),
}

/// Bounded RFC 4180 CSV/TSV parser.
pub fn read_csv_tsv_bounded(
    bytes: &[u8],
    delimiter: u8,
    limits: FormatSecurityLimits,
) -> Result<LegacyImportDocument, String> {
    if bytes.len() > limits.max_input_bytes {
        return Err(format!("CSV/TSV exceeds {} byte limit", limits.max_input_bytes));
    }
    let slice = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let text = String::from_utf8_lossy(slice);
    let delim_ch = delimiter as char;

    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut cur_row: Vec<String> = Vec::new();
    let mut cur_field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cur_field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                cur_field.push(ch);
            }
        } else if ch == '"' && cur_field.is_empty() {
            in_quotes = true;
        } else if ch == delim_ch {
            if cur_row.len() >= limits.max_cols_per_row {
                return Err("CSV/TSV column limit exceeded".to_string());
            }
            cur_row.push(std::mem::take(&mut cur_field));
        } else if ch == '\n' {
            cur_row.push(std::mem::take(&mut cur_field));
            if rows.len() >= limits.max_rows {
                return Err("CSV/TSV row limit exceeded".to_string());
            }
            rows.push(std::mem::take(&mut cur_row));
        } else if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            cur_row.push(std::mem::take(&mut cur_field));
            if rows.len() >= limits.max_rows {
                return Err("CSV/TSV row limit exceeded".to_string());
            }
            rows.push(std::mem::take(&mut cur_row));
        } else {
            cur_field.push(ch);
        }
    }

    if !cur_field.is_empty() || !cur_row.is_empty() {
        cur_row.push(cur_field);
        rows.push(cur_row);
    }

    Ok(LegacyImportDocument::Grid(rows))
}

/// Bounded RTF 1.x paragraph text extractor (skips metadata/font/color/picture destination groups).
pub fn read_rtf_text_bounded(
    bytes: &[u8],
    limits: FormatSecurityLimits,
) -> Result<LegacyImportDocument, String> {
    if bytes.len() > limits.max_input_bytes {
        return Err(format!("RTF exceeds {} byte limit", limits.max_input_bytes));
    }
    let s = String::from_utf8_lossy(bytes);
    let mut paragraphs = Vec::new();
    let mut cur = String::new();
    let mut depth = 0usize;
    let mut skip_depth: Option<usize> = None;
    let mut chars = s.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            '{' => {
                depth += 1;
                if depth > limits.max_nesting_depth {
                    return Err("RTF group nesting limit exceeded".to_string());
                }
            }
            '}' => {
                if skip_depth == Some(depth) {
                    skip_depth = None;
                }
                depth = depth.saturating_sub(1);
            }
            '\\' => {
                let Some(&next) = chars.peek() else { break };
                if matches!(next, '\\' | '{' | '}') {
                    chars.next();
                    if skip_depth.is_none() {
                        cur.push(next);
                    }
                } else if next == '\'' {
                    chars.next();
                    let h1 = chars.next().unwrap_or('0');
                    let h2 = chars.next().unwrap_or('0');
                    let hex: String = [h1, h2].iter().collect();
                    if skip_depth.is_none() {
                        if let Ok(b) = u8::from_str_radix(&hex, 16) {
                            cur.push(b as char);
                        }
                    }
                } else if next == '*' {
                    chars.next();
                    if skip_depth.is_none() {
                        skip_depth = Some(depth);
                    }
                } else if next.is_ascii_alphabetic() {
                    let mut word = String::new();
                    while let Some(&c) = chars.peek() {
                        if c.is_ascii_alphabetic() {
                            word.push(c);
                            chars.next();
                        } else {
                            break;
                        }
                    }
                    let mut param = String::new();
                    if chars.peek() == Some(&'-') {
                        param.push('-');
                        chars.next();
                    }
                    while let Some(&c) = chars.peek() {
                        if c.is_ascii_digit() {
                            param.push(c);
                            chars.next();
                        } else {
                            break;
                        }
                    }
                    if chars.peek() == Some(&' ') {
                        chars.next();
                    }
                    if matches!(
                        word.as_str(),
                        "fonttbl" | "colortbl" | "stylesheet" | "info" | "pict" | "header" | "footer"
                    ) && skip_depth.is_none()
                    {
                        skip_depth = Some(depth);
                    } else if skip_depth.is_none() {
                        match word.as_str() {
                            "par" | "line" => {
                                paragraphs.push(std::mem::take(&mut cur));
                            }
                            "tab" => cur.push('\t'),
                            "u" => {
                                if let Ok(v) = param.parse::<i32>() {
                                    let code = if v < 0 { (v + 65536) as u32 } else { v as u32 };
                                    if let Some(u) = char::from_u32(code) {
                                        cur.push(u);
                                    }
                                    // Skip single ANSI fallback char following `\uN`
                                    let _ = chars.next();
                                }
                            }
                            _ => {}
                        }
                    }
                } else {
                    chars.next();
                }
            }
            '\r' | '\n' => {}
            other => {
                if skip_depth.is_none() {
                    cur.push(other);
                }
            }
        }
    }
    if !cur.is_empty() || paragraphs.is_empty() {
        paragraphs.push(cur);
    }
    Ok(LegacyImportDocument::Paragraphs(paragraphs))
}

/// Safe offline HTML text extractor (strips `<script>`/`<style>`, never fetches external URLs).
pub fn read_html_text_bounded(
    bytes: &[u8],
    limits: FormatSecurityLimits,
) -> Result<LegacyImportDocument, String> {
    if bytes.len() > limits.max_input_bytes {
        return Err(format!("HTML exceeds {} byte limit", limits.max_input_bytes));
    }
    let html = String::from_utf8_lossy(bytes);
    let mut paragraphs = Vec::new();
    let mut cur = String::new();
    let mut in_tag = false;
    let mut tag_buf = String::new();
    let mut skip_block = false;

    for ch in html.chars() {
        if ch == '<' {
            in_tag = true;
            tag_buf.clear();
        } else if ch == '>' && in_tag {
            in_tag = false;
            let tag = tag_buf
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            match tag.as_str() {
                "script" | "style" => skip_block = true,
                "/script" | "/style" => skip_block = false,
                "/p" | "br" | "br/" | "/div" | "/li" | "/h1" | "/h2" | "/h3" | "/tr" => {
                    let trimmed = decode_basic_entities(&cur).trim().to_string();
                    if !trimmed.is_empty() {
                        paragraphs.push(trimmed);
                    }
                    cur.clear();
                }
                _ => {}
            }
        } else if in_tag {
            tag_buf.push(ch);
        } else if !skip_block {
            cur.push(ch);
        }
    }
    let tail = decode_basic_entities(&cur).trim().to_string();
    if !tail.is_empty() {
        paragraphs.push(tail);
    }
    Ok(LegacyImportDocument::Paragraphs(paragraphs))
}

/// Bounded plain-text reader (handles UTF-8 BOM and CRLF/LF normalization).
pub fn read_plain_txt_bounded(
    bytes: &[u8],
    limits: FormatSecurityLimits,
) -> Result<LegacyImportDocument, String> {
    if bytes.len() > limits.max_input_bytes {
        return Err(format!("TXT exceeds {} byte limit", limits.max_input_bytes));
    }
    let slice = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let text = String::from_utf8_lossy(slice);
    let paragraphs: Vec<String> = text
        .lines()
        .take(limits.max_rows)
        .map(str::to_string)
        .collect();
    Ok(LegacyImportDocument::Paragraphs(paragraphs))
}

fn decode_basic_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&nbsp;", " ")
        .replace("&#39;", "'")
}
