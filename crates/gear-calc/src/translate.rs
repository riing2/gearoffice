// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Token-Aware Excel Formula Reference Translator (`gear-calc` 1.1, §26).
//!
//! Shifts relative & mixed cell/range references by `(d_row, d_col)` for Fill Handle &
//! Copy/Paste while:
//! - Preserving `$A$1` absolute locks, `A$1` row locks, and `$A1` column locks.
//! - Preserving quoted string literals (e.g. `="A1"&A1` -> `="A1"&A2`, NEVER touching `"A1"`!).
//! - Preserving quoted Vietnamese sheet prefixes (e.g. `='Dữ liệu'!A1` -> `='Dữ liệu'!A2`).
//! - Emitting `#REF!` when a shifted coordinate moves out of Excel grid bounds (`< 0` or `> max`).

use crate::ast::parse_cell_ref;

const MAX_ROW_0: i64 = 1_048_575;
const MAX_COL_0: i64 = 16_383;

fn format_col_letters(col_0: u32) -> String {
    let mut c = col_0 + 1;
    let mut buf = Vec::with_capacity(4);
    while c > 0 {
        let rem = ((c - 1) % 26) as u8;
        buf.push(b'A' + rem);
        c = (c - 1) / 26;
    }
    buf.reverse();
    buf.into_iter().map(|b| b as char).collect()
}

fn shift_single_ref(token: &str, d_row: i32, d_col: i32) -> Option<String> {
    let cr = parse_cell_ref(token, None)?;
    let new_row = if cr.abs_row {
        cr.row as i64
    } else {
        cr.row as i64 + d_row as i64
    };
    let new_col = if cr.abs_col {
        cr.col as i64
    } else {
        cr.col as i64 + d_col as i64
    };
    if !(0..=MAX_ROW_0).contains(&new_row) || !(0..=MAX_COL_0).contains(&new_col) {
        return Some("#REF!".to_string());
    }
    let mut out = String::with_capacity(token.len() + 2);
    if cr.abs_col {
        out.push('$');
    }
    out.push_str(&format_col_letters(new_col as u32));
    if cr.abs_row {
        out.push('$');
    }
    out.push_str(&(new_row + 1).to_string());
    Some(out)
}

/// Shifts relative/mixed references in `formula` by `(d_row, d_col)` without touching string
/// literals, function names, or quoted sheet names.
pub fn shift_formula_references(formula: &str, d_row: i32, d_col: i32) -> String {
    if d_row == 0 && d_col == 0 {
        return formula.to_string();
    }
    let chars: Vec<char> = formula.chars().collect();
    let mut out = String::with_capacity(formula.len() + 8);
    let mut i = 0usize;

    while i < chars.len() {
        let ch = chars[i];

        // Copy string literals `"..."` (including `""` escapes) verbatim!
        if ch == '"' {
            out.push(ch);
            i += 1;
            while i < chars.len() {
                out.push(chars[i]);
                if chars[i] == '"' {
                    i += 1;
                    if i < chars.len() && chars[i] == '"' {
                        out.push('"');
                        i += 1;
                    } else {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            continue;
        }

        // Copy quoted sheet names `'Danh sách'!` verbatim!
        if ch == '\'' {
            out.push(ch);
            i += 1;
            while i < chars.len() {
                out.push(chars[i]);
                if chars[i] == '\'' {
                    i += 1;
                    if i < chars.len() && chars[i] == '\'' {
                        out.push('\'');
                        i += 1;
                    } else {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            continue;
        }

        // Identifier / potential cell reference
        if ch.is_ascii_alphabetic() || ch == '$' || ch == '_' {
            let start = i;
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric() || matches!(chars[i], '$' | '_' | '.'))
            {
                i += 1;
            }
            let tok: String = chars[start..i].iter().collect();
            let next_ch = chars.get(i).copied();
            // Do NOT shift function names (`SUM(...)`) or unquoted sheet names (`Sheet2!...`)!
            if next_ch == Some('(') || next_ch == Some('!') {
                out.push_str(&tok);
            } else if let Some(shifted) = shift_single_ref(&tok, d_row, d_col) {
                out.push_str(&shifted);
            } else {
                out.push_str(&tok);
            }
            continue;
        }

        out.push(ch);
        i += 1;
    }

    out
}
