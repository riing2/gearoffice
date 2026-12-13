// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Excel Formula Lexer (ECMA-376 §18.17.2).
//!
//! Tokenizes numeric literals, Unicode strings (`""` escape), booleans, errors, operators,
//! cell/range references, absolute/mixed `$` refs, and quoted Vietnamese sheet names
//! (`'Danh sách'!$A$1:$B$10`).

use crate::error::CalcError;

#[derive(Clone, Debug, PartialEq)]
pub enum Token {
    Number(f64),
    String(String),
    Boolean(bool),
    Error(CalcError),
    Ident(String),
    SheetPrefix(String),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    Amp,
    Percent,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    LParen,
    RParen,
    Comma,
    Colon,
    Eof,
}

pub fn tokenize(formula: &str) -> Result<Vec<Token>, CalcError> {
    let s = formula.trim().strip_prefix('=').unwrap_or(formula.trim());
    let chars: Vec<char> = s.chars().collect();
    let mut tokens = Vec::with_capacity(chars.len() / 2 + 4);
    let mut i = 0usize;

    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }

        // Quoted sheet name: `'Danh sách'!` (with `''` escaped apostrophe)
        if ch == '\'' {
            i += 1;
            let mut name = String::new();
            let mut closed = false;
            while i < chars.len() {
                if chars[i] == '\'' {
                    if i + 1 < chars.len() && chars[i + 1] == '\'' {
                        name.push('\'');
                        i += 2;
                    } else {
                        i += 1;
                        closed = true;
                        break;
                    }
                } else {
                    name.push(chars[i]);
                    i += 1;
                }
            }
            if !closed || i >= chars.len() || chars[i] != '!' {
                return Err(CalcError::Name);
            }
            i += 1; // consume '!'
            tokens.push(Token::SheetPrefix(name));
            continue;
        }

        // String literal: `"..."` with `""` escape
        if ch == '"' {
            i += 1;
            let mut text = String::new();
            let mut closed = false;
            while i < chars.len() {
                if chars[i] == '"' {
                    if i + 1 < chars.len() && chars[i + 1] == '"' {
                        text.push('"');
                        i += 2;
                    } else {
                        i += 1;
                        closed = true;
                        break;
                    }
                } else {
                    text.push(chars[i]);
                    i += 1;
                }
            }
            if !closed {
                return Err(CalcError::Value);
            }
            tokens.push(Token::String(text));
            continue;
        }

        // Error literal: `#DIV/0!`, `#N/A`, `#REF!`, etc.
        if ch == '#' {
            let start = i;
            i += 1;
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric()
                    || matches!(chars[i], '/' | '!' | '?' | '_'))
            {
                let c = chars[i];
                i += 1;
                if c == '!' || c == '?' {
                    break;
                }
            }
            let code: String = chars[start..i].iter().collect();
            let err = CalcError::from_code(&code).ok_or(CalcError::Name)?;
            tokens.push(Token::Error(err));
            continue;
        }

        // Number literal (integer, decimal, scientific e.g. 1.5e-3)
        if ch.is_ascii_digit() || (ch == '.' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit()) {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            if i < chars.len() && chars[i] == '.' {
                i += 1;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
            }
            if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                let save = i;
                i += 1;
                if i < chars.len() && (chars[i] == '+' || chars[i] == '-') {
                    i += 1;
                }
                let exp_start = i;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
                if i == exp_start {
                    i = save;
                }
            }
            let raw: String = chars[start..i].iter().collect();
            let val = raw.parse::<f64>().map_err(|_| CalcError::Value)?;
            tokens.push(Token::Number(val));
            continue;
        }

        // Operators and punctuation
        match ch {
            '+' => {
                tokens.push(Token::Plus);
                i += 1;
                continue;
            }
            '-' => {
                tokens.push(Token::Minus);
                i += 1;
                continue;
            }
            '*' => {
                tokens.push(Token::Star);
                i += 1;
                continue;
            }
            '/' => {
                tokens.push(Token::Slash);
                i += 1;
                continue;
            }
            '^' => {
                tokens.push(Token::Caret);
                i += 1;
                continue;
            }
            '&' => {
                tokens.push(Token::Amp);
                i += 1;
                continue;
            }
            '%' => {
                tokens.push(Token::Percent);
                i += 1;
                continue;
            }
            '(' => {
                tokens.push(Token::LParen);
                i += 1;
                continue;
            }
            ')' => {
                tokens.push(Token::RParen);
                i += 1;
                continue;
            }
            ',' => {
                tokens.push(Token::Comma);
                i += 1;
                continue;
            }
            ':' => {
                tokens.push(Token::Colon);
                i += 1;
                continue;
            }
            '=' => {
                tokens.push(Token::Eq);
                i += 1;
                continue;
            }
            '<' => {
                if i + 1 < chars.len() && chars[i + 1] == '>' {
                    tokens.push(Token::Ne);
                    i += 2;
                } else if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token::Le);
                    i += 2;
                } else {
                    tokens.push(Token::Lt);
                    i += 1;
                }
                continue;
            }
            '>' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token::Ge);
                    i += 2;
                } else {
                    tokens.push(Token::Gt);
                    i += 1;
                }
                continue;
            }
            _ => {}
        }

        // Identifiers, cell refs (`$A$1`, `A1`, `Sheet2!A1`), function names (`_xlfn.XLOOKUP`)
        if ch.is_alphabetic() || ch == '_' || ch == '$' {
            let start = i;
            while i < chars.len()
                && (chars[i].is_alphanumeric() || matches!(chars[i], '_' | '.' | '$'))
            {
                i += 1;
            }
            let ident: String = chars[start..i].iter().collect();
            if i < chars.len() && chars[i] == '!' {
                i += 1;
                tokens.push(Token::SheetPrefix(ident));
            } else if ident.eq_ignore_ascii_case("TRUE")
                && !(i < chars.len() && chars[i] == '(')
            {
                tokens.push(Token::Boolean(true));
            } else if ident.eq_ignore_ascii_case("FALSE")
                && !(i < chars.len() && chars[i] == '(')
            {
                tokens.push(Token::Boolean(false));
            } else {
                tokens.push(Token::Ident(ident));
            }
            continue;
        }

        return Err(CalcError::Value);
    }

    tokens.push(Token::Eof);
    Ok(tokens)
}
