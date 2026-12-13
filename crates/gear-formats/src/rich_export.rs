// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Rich RTF / Offline HTML / Typed CSV-TSV Exporters (`gear-formats` 2.0, §§5–7).
//!
//! - RTF 1.x exporter with full Vietnamese Unicode `\uN?` encoding and bold/italic/heading formatting.
//! - Offline semantic HTML5 exporter (zero external CDN/script/image references).
//! - RFC 4180 CSV/TSV exporter with UTF-8 BOM option and leading-zero string preservation.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RichParagraph {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub heading_level: Option<u8>,
}

/// Exports structured paragraphs to valid RTF 1.x with Unicode `\uN?` escapes (Vietnamese-safe!).
pub fn export_paragraphs_to_rtf(paragraphs: &[RichParagraph]) -> String {
    let mut out = String::from(
        "{\\rtf1\\ansi\\ansicpg65001\\deff0{\\fonttbl{\\f0 Times New Roman;}}\\uc1\n",
    );
    for p in paragraphs {
        out.push_str("\\pard ");
        if let Some(lvl) = p.heading_level {
            let half_pt = match lvl {
                1 => 32,
                2 => 28,
                _ => 24,
            };
            out.push_str(&format!("\\b\\fs{half_pt} "));
        } else {
            if p.bold {
                out.push_str("\\b ");
            }
            if p.italic {
                out.push_str("\\i ");
            }
            out.push_str("\\fs26 ");
        }
        for ch in p.text.chars() {
            match ch {
                '\\' => out.push_str("\\\\"),
                '{' => out.push_str("\\{"),
                '}' => out.push_str("\\}"),
                '\t' => out.push_str("\\tab "),
                c if c.is_ascii() => out.push(c),
                c => {
                    let cp = c as u32;
                    if cp <= 0xFFFF {
                        let signed = cp as i16;
                        out.push_str(&format!("\\u{signed}?"));
                    }
                }
            }
        }
        out.push_str("\\b0\\i0\\par\n");
    }
    out.push('}');
    out
}

/// Exports structured paragraphs to self-contained offline HTML5 (zero remote links or scripts!).
pub fn export_paragraphs_to_offline_html(title: &str, paragraphs: &[RichParagraph]) -> String {
    let mut out = format!(
        "<!DOCTYPE html>\n<html lang=\"vi\">\n<head><meta charset=\"utf-8\"><title>{}</title></head>\n<body>\n",
        escape_html(title)
    );
    for p in paragraphs {
        let mut body = escape_html(&p.text);
        if p.bold && p.heading_level.is_none() {
            body = format!("<strong>{body}</strong>");
        }
        if p.italic {
            body = format!("<em>{body}</em>");
        }
        if let Some(lvl) = p.heading_level {
            let h = lvl.clamp(1, 6);
            out.push_str(&format!("<h{h}>{body}</h{h}>\n"));
        } else {
            out.push_str(&format!("<p>{body}</p>\n"));
        }
    }
    out.push_str("</body>\n</html>\n");
    out
}

/// Exports tabular rows to RFC 4180 CSV/TSV bytes with optional UTF-8 BOM (Excel Vietnamese safe).
pub fn export_grid_to_csv_tsv(
    rows: &[Vec<String>],
    delimiter: char,
    include_utf8_bom: bool,
) -> Vec<u8> {
    let mut out = Vec::new();
    if include_utf8_bom {
        out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    }
    let mut text = String::new();
    for row in rows {
        for (idx, cell) in row.iter().enumerate() {
            if idx > 0 {
                text.push(delimiter);
            }
            let needs_quote = cell.contains(delimiter)
                || cell.contains('"')
                || cell.contains('\n')
                || cell.contains('\r');
            if needs_quote {
                text.push('"');
                text.push_str(&cell.replace('"', "\"\""));
                text.push('"');
            } else {
                text.push_str(cell);
            }
        }
        text.push_str("\r\n");
    }
    out.extend_from_slice(text.as_bytes());
    out
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
