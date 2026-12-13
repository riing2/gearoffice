// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! OpenFormula (ODF `of:=...`) Semantics Preservation & Translation Bridge (`gear-calc` 2.0, §5).
//!
//! Preserves original OpenFormula syntax for lossless ODS round-trip while normalizing
//! cell/range references (`[.A1:.B10]`, `[Sheet2.C1]`) and `;` argument separators into
//! Excel-compatible formula syntax for evaluation by `GearCalcEngine`.

/// Converts an OpenFormula string (e.g. `of:=SUM([.A1:.A10];[.B1])`) into Excel formula syntax
/// (`=SUM(A1:A10,B1)`) while respecting quoted string literals.
pub fn openformula_to_excel_formula(of_formula: &str) -> String {
    let trimmed = of_formula.trim();
    let body = trimmed
        .strip_prefix("of:=")
        .or_else(|| trimmed.strip_prefix("oooc:="))
        .or_else(|| trimmed.strip_prefix('='))
        .unwrap_or(trimmed);

    let mut out = String::with_capacity(body.len() + 1);
    out.push('=');

    let chars: Vec<char> = body.chars().collect();
    let mut i = 0usize;
    let mut in_string = false;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '"' {
            in_string = !in_string;
            out.push(ch);
            i += 1;
            continue;
        }
        if in_string {
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == ';' {
            out.push(',');
            i += 1;
            continue;
        }
        if ch == '[' {
            // Parse bracketed OpenFormula reference `[.A1:.B10]` or `[Sheet2.A1:.A5]`
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == ']') {
                let inner: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                out.push_str(&translate_of_ref(&inner));
                i += rel_end + 2;
                continue;
            }
        }
        out.push(ch);
        i += 1;
    }

    out
}

fn translate_of_ref(inner: &str) -> String {
    if let Some((left, right)) = inner.split_once(':') {
        format!(
            "{}:{}",
            translate_single_of_cell(left),
            translate_single_of_cell(right)
        )
    } else {
        translate_single_of_cell(inner)
    }
}

fn translate_single_of_cell(part: &str) -> String {
    if let Some(cell) = part.strip_prefix('.') {
        cell.to_string()
    } else if let Some((sheet, cell)) = part.rsplit_once('.') {
        let clean_sheet = sheet.trim_start_matches('$');
        format!("{clean_sheet}!{cell}")
    } else {
        part.to_string()
    }
}
