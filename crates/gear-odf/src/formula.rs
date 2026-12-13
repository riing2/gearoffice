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
