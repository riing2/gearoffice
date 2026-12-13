// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Quote-Aware OpenFormula (ODF 1.2 Part 2 / ISO/IEC 26300-2) Translator.
//!
//! Guarantees:
//! - NEVER replaces `;` inside quoted string literals (`"a;b"` remains `"a;b"`!).
//! - Preserves escaped quotes `""` inside string literals.
//! - Translates OpenFormula cell & range references (`[.A1:.B2]`, `[$Sheet2.$A$1:$B$10]`,
//!   `['Dữ liệu gốc'.A1]`) cleanly into Excel A1 syntax without corrupting sheet names.
//! - Preserves unknown namespaces or untranslatable formulas verbatim.

/// Translates an OpenFormula attribute (`table:formula`) into Excel-compatible A1 expression
/// (without leading `=`), returning `(translated_expr, is_exact_translation)`.
pub fn translate_openformula_to_a1(raw: &str) -> (String, bool) {
    let stripped = raw
        .strip_prefix("of:=")
        .or_else(|| raw.strip_prefix("oooc:="))
        .or_else(|| raw.strip_prefix('='))
        .unwrap_or(raw);

    let mut out = String::with_capacity(stripped.len());
    let mut chars = stripped.chars().peekable();
    let mut in_string = false;
    let mut exact = true;

    while let Some(ch) = chars.next() {
        if ch == '"' {
            out.push(ch);
            if in_string && chars.peek() == Some(&'"') {
                // Escaped double quote inside string literal
                out.push(chars.next().unwrap());
            } else {
                in_string = !in_string;
            }
            continue;
        }
        if in_string {
            out.push(ch);
            continue;
        }
        if ch == '[' {
            let mut inner = String::new();
            let mut closed = false;
            for c2 in chars.by_ref() {
                if c2 == ']' {
                    closed = true;
                    break;
                }
                inner.push(c2);
            }
            if !closed {
                exact = false;
                out.push('[');
                out.push_str(&inner);
                continue;
            }
            out.push_str(&translate_bracketed_ref(&inner));
        } else if ch == ';' {
            out.push(',');
        } else {
            out.push(ch);
        }
    }

    (out, exact)
}

fn translate_bracketed_ref(inner: &str) -> String {
    // Handle range `left:right` vs single ref
    if let Some((left, right)) = split_outside_single_quotes(inner, ':') {
        let l = translate_single_ref(left);
        let r = translate_single_ref(right);
        // If right side repeats same sheet or is local `.B2`, drop redundant leading `.`
        format!("{l}:{r}")
    } else {
        translate_single_ref(inner)
    }
}

fn translate_single_ref(part: &str) -> String {
    // Strip optional leading `$` before sheet name in OpenFormula (`$Sheet1.A1` -> `Sheet1!A1`)
    if let Some((sheet_raw, cell_raw)) = split_outside_single_quotes(part, '.') {
        let cell = cell_raw.trim();
        let sheet_trimmed = sheet_raw.trim().strip_prefix('$').unwrap_or(sheet_raw.trim());
        if sheet_trimmed.is_empty() {
            cell.to_string()
        } else {
            format!("{sheet_trimmed}!{cell}")
        }
    } else {
        part.to_string()
    }
}

fn split_outside_single_quotes(s: &str, delim: char) -> Option<(&str, &str)> {
    let mut in_sq = false;
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let ch = s[i..].chars().next()?;
        if ch == '\'' {
            in_sq = !in_sq;
        } else if !in_sq && ch == delim {
            return Some((&s[..i], &s[i + ch.len_utf8()..]));
        }
        i += ch.len_utf8();
    }
    None
}

/// Bidirectional OpenFormula serializer: converts an Excel A1 formula expression into valid
/// OASIS OpenFormula (`of:=...`) preserving quoted strings, escaped quotes, `;` argument
/// separators, Vietnamese quoted sheet names (`'Dữ liệu gốc'!A1:A100` -> `['Dữ liệu gốc'.A1:.A100]`),
/// and absolute/relative `$` anchors (`$A$1:B2` -> `[.$A$1:.B2]`).
pub fn translate_a1_to_openformula(a1_formula: &str) -> String {
    let raw = a1_formula
        .strip_prefix("of:=")
        .or_else(|| a1_formula.strip_prefix("oooc:="))
        .or_else(|| a1_formula.strip_prefix('='))
        .unwrap_or(a1_formula);

    let mut out = String::with_capacity(raw.len() + 16);
    out.push_str("of:=");

    let bytes = raw.as_bytes();
    let mut i = 0usize;
    let mut in_string = false;

    while i < bytes.len() {
        let ch = raw[i..].chars().next().unwrap();
        if ch == '"' {
            out.push('"');
            i += 1;
            if in_string && i < bytes.len() && bytes[i] == b'"' {
                out.push('"');
                i += 1;
            } else {
                in_string = !in_string;
            }
            continue;
        }
        if in_string {
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        if ch == ',' {
            out.push(';');
            i += 1;
            continue;
        }
        // Try parsing a cell or range reference (optional quoted/unquoted sheet name + `!` + A1 ref + optional `:A1`)
        if let Some((of_ref, consumed)) = try_parse_a1_ref_or_range(&raw[i..]) {
            out.push_str(&of_ref);
            i += consumed;
            continue;
        }
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn try_parse_a1_ref_or_range(s: &str) -> Option<(String, usize)> {
    let mut idx = 0usize;
    let mut sheet_prefix: Option<&str> = None;

    // 1. Optional quoted sheet name `'Sheet Name'!`
    if s.starts_with('\'') {
        let mut j = 1usize;
        while j < s.len() {
            if s.as_bytes()[j] == b'\'' {
                if j + 1 < s.len() && s.as_bytes()[j + 1] == b'\'' {
                    j += 2;
                    continue;
                }
                if j + 1 < s.len() && s.as_bytes()[j + 1] == b'!' {
                    sheet_prefix = Some(&s[..=j]);
                    idx = j + 2;
                }
                break;
            }
            j += 1;
        }
        if sheet_prefix.is_none() {
            return None;
        }
    } else {
        // Check for unquoted sheet name followed by `!` (e.g. `Sheet2!A1`)
        let mut j = 0usize;
        while j < s.len() {
            let b = s.as_bytes()[j];
            if b.is_ascii_alphanumeric() || b == b'_' || b == b'$' {
                j += 1;
            } else {
                break;
            }
        }
        if j > 0 && j < s.len() && s.as_bytes()[j] == b'!' {
            sheet_prefix = Some(&s[..j]);
            idx = j + 1;
        }
    }

    let (first_cell, len1) = parse_single_a1_cell(&s[idx..])?;
    idx += len1;

    // If immediately followed by `(` without a sheet prefix, it's a function name like `LOG10(`!
    if sheet_prefix.is_none() && s[idx..].starts_with('(') {
        return None;
    }

    // Optional `:SecondCell`
    if s[idx..].starts_with(':') {
        if let Some((second_cell, len2)) = parse_single_a1_cell(&s[idx + 1..]) {
            idx += 1 + len2;
            let formatted = match sheet_prefix {
                Some(sh) => format!("[{sh}.{first_cell}:.{second_cell}]"),
                None => format!("[.{first_cell}:.{second_cell}]"),
            };
            return Some((formatted, idx));
        }
    }

    let formatted = match sheet_prefix {
        Some(sh) => format!("[{sh}.{first_cell}]"),
        None => format!("[.{first_cell}]"),
    };
    Some((formatted, idx))
}

fn parse_single_a1_cell(s: &str) -> Option<(&str, usize)> {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    if i < bytes.len() && bytes[i] == b'$' {
        i += 1;
    }
    let col_start = i;
    while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
        i += 1;
    }
    let col_len = i - col_start;
    if col_len == 0 || col_len > 3 {
        return None;
    }
    if i < bytes.len() && bytes[i] == b'$' {
        i += 1;
    }
    let row_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    let row_len = i - row_start;
    if row_len == 0 || row_len > 7 {
        return None;
    }
    // Must not be followed immediately by an identifier char
    if i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
        return None;
    }
    Some((&s[..i], i))
}
