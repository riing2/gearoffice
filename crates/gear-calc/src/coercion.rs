// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Excel Type Coercion, Comparison & Criteria Matching Rules (ECMA-376 §18.17).
//!
//! Carefully distinguishes scalar coercion (e.g. `="123"+1 -> 124`, `=SUM("123", 1) -> 124`)
//! from range coercion (e.g. `SUM(A1:A10)` ignores text & booleans in range cells!).

use std::cmp::Ordering;

use crate::error::CalcError;
use crate::value::CalcValue;

/// Coerces a scalar operand to `f64` following Excel arithmetic rules.
pub fn coerce_scalar_number(val: &CalcValue) -> Result<f64, CalcValue> {
    match val {
        CalcValue::Error(e) => Err(CalcValue::Error(*e)),
        CalcValue::PendingDependency(s) => Err(CalcValue::PendingDependency(*s)),
        CalcValue::Blank => Ok(0.0),
        CalcValue::EmptyString => Err(CalcValue::Error(CalcError::Value)),
        CalcValue::Number(n) => Ok(*n),
        CalcValue::Boolean(b) => Ok(if *b { 1.0 } else { 0.0 }),
        CalcValue::Text(s) => s
            .trim()
            .parse::<f64>()
            .map_err(|_| CalcValue::Error(CalcError::Value)),
    }
}

/// Coerces a scalar operand to `bool` (for `IF`, `AND`, `OR`, `NOT`).
pub fn coerce_scalar_bool(val: &CalcValue) -> Result<bool, CalcValue> {
    match val {
        CalcValue::Error(e) => Err(CalcValue::Error(*e)),
        CalcValue::PendingDependency(s) => Err(CalcValue::PendingDependency(*s)),
        CalcValue::Blank => Ok(false),
        CalcValue::Boolean(b) => Ok(*b),
        CalcValue::Number(n) => Ok(*n != 0.0),
        CalcValue::EmptyString | CalcValue::Text(_) => Err(CalcValue::Error(CalcError::Value)),
    }
}

/// Coerces any non-error value to text (for `&`, `CONCAT`, `LEFT`, `LEN`, etc.).
pub fn coerce_to_string(val: &CalcValue) -> Result<String, CalcValue> {
    match val {
        CalcValue::Error(e) => Err(CalcValue::Error(*e)),
        CalcValue::PendingDependency(s) => Err(CalcValue::PendingDependency(*s)),
        CalcValue::Blank | CalcValue::EmptyString => Ok(String::new()),
        CalcValue::Text(s) => Ok(s.to_string()),
        CalcValue::Boolean(b) => Ok(if *b { "TRUE" } else { "FALSE" }.to_string()),
        CalcValue::Number(n) => {
            if *n == 0.0 {
                Ok("0".to_string())
            } else if n.fract() == 0.0 && n.abs() < 1e15 {
                Ok(format!("{}", *n as i64))
            } else {
                Ok(format!("{n}"))
            }
        }
    }
}

/// Excel cross-type ordering (`Number < Text < Boolean`, case-insensitive text, Blank coerces
/// to partner type: `Blank == 0`, `Blank == ""`, `Blank == FALSE`).
pub fn compare_excel(a: &CalcValue, b: &CalcValue) -> Result<Ordering, CalcValue> {
    if let CalcValue::Error(e) = a {
        return Err(CalcValue::Error(*e));
    }
    if let CalcValue::PendingDependency(s) = a {
        return Err(CalcValue::PendingDependency(*s));
    }
    if let CalcValue::Error(e) = b {
        return Err(CalcValue::Error(*e));
    }
    if let CalcValue::PendingDependency(s) = b {
        return Err(CalcValue::PendingDependency(*s));
    }

    match (a, b) {
        (CalcValue::Blank, CalcValue::Blank) => Ok(Ordering::Equal),
        (CalcValue::Blank, CalcValue::Number(n)) => Ok(0.0f64.total_cmp(n)),
        (CalcValue::Number(n), CalcValue::Blank) => Ok(n.total_cmp(&0.0)),
        (CalcValue::Blank, CalcValue::EmptyString) | (CalcValue::EmptyString, CalcValue::Blank) => {
            Ok(Ordering::Equal)
        }
        (CalcValue::Blank, CalcValue::Text(s)) => Ok("".cmp(s.as_ref())),
        (CalcValue::Text(s), CalcValue::Blank) => Ok(s.as_ref().cmp("")),
        (CalcValue::Blank, CalcValue::Boolean(bv)) => Ok(false.cmp(bv)),
        (CalcValue::Boolean(bv), CalcValue::Blank) => Ok(bv.cmp(&false)),
        (CalcValue::Number(x), CalcValue::Number(y)) => {
            // Normalize -0.0 == 0.0
            let x = if *x == 0.0 { 0.0 } else { *x };
            let y = if *y == 0.0 { 0.0 } else { *y };
            Ok(x.total_cmp(&y))
        }
        (CalcValue::Boolean(x), CalcValue::Boolean(y)) => Ok(x.cmp(y)),
        (a_s, b_s) if a_s.as_str_slice().is_some() && b_s.as_str_slice().is_some() => {
            let sa = a_s.as_str_slice().unwrap().to_lowercase();
            let sb = b_s.as_str_slice().unwrap().to_lowercase();
            Ok(sa.cmp(&sb))
        }
        // Cross-type rank in Excel: Number (0) < Text (1) < Boolean (2)
        _ => {
            let rank = |v: &CalcValue| -> u8 {
                match v {
                    CalcValue::Number(_) => 0,
                    CalcValue::EmptyString | CalcValue::Text(_) => 1,
                    CalcValue::Boolean(_) => 2,
                    _ => 0,
                }
            };
            Ok(rank(a).cmp(&rank(b)))
        }
    }
}

/// Wildcard matcher (`*`, `?`, `~*`, `~?`) case-insensitive, per Excel `COUNTIF`/`SUMIF`/`SEARCH`.
pub fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti = 0usize;

    while ti < t.len() {
        if pi < p.len() && p[pi] == '~' && pi + 1 < p.len() {
            if t[ti] == p[pi + 1] {
                pi += 2;
                ti += 1;
                continue;
            }
        } else if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
            continue;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            star_ti = ti;
            pi += 1;
            continue;
        }
        if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Evaluates an Excel criteria (`">10"`, `"<=50"`, `"<>0"`, `"=Đạt"`, `"*NB086*"`, `""`, or exact value).
pub fn matches_criteria(cell: &CalcValue, criteria: &CalcValue) -> bool {
    match criteria {
        CalcValue::Blank => matches!(cell, CalcValue::Blank | CalcValue::EmptyString),
        CalcValue::EmptyString => matches!(cell, CalcValue::Blank | CalcValue::EmptyString),
        CalcValue::Number(cn) => match cell {
            CalcValue::Number(n) => (n - cn).abs() < 1e-12,
            _ => false,
        },
        CalcValue::Boolean(cb) => matches!(cell, CalcValue::Boolean(b) if b == cb),
        CalcValue::Error(ce) => matches!(cell, CalcValue::Error(e) if e == ce),
        CalcValue::PendingDependency(_) => false,
        CalcValue::Text(raw) => {
            let s = raw.as_ref();
            let (op, rest) = if let Some(r) = s.strip_prefix("<>") {
                ("<>", r)
            } else if let Some(r) = s.strip_prefix(">=") {
                (">=", r)
            } else if let Some(r) = s.strip_prefix("<=") {
                ("<=", r)
            } else if let Some(r) = s.strip_prefix('>') {
                (">", r)
            } else if let Some(r) = s.strip_prefix('<') {
                ("<", r)
            } else if let Some(r) = s.strip_prefix('=') {
                ("=", r)
            } else {
                ("=", s)
            };

            if op == "=" && rest.is_empty() {
                return matches!(cell, CalcValue::Blank | CalcValue::EmptyString);
            }
            if op == "<>" && rest.is_empty() {
                return !matches!(cell, CalcValue::Blank | CalcValue::EmptyString);
            }

            // Numeric comparison if `rest` parses as f64
            if let Ok(rhs_num) = rest.trim().parse::<f64>() {
                if let CalcValue::Number(lhs_num) = cell {
                    return match op {
                        "=" => (lhs_num - rhs_num).abs() < 1e-12,
                        "<>" => (lhs_num - rhs_num).abs() >= 1e-12,
                        ">" => *lhs_num > rhs_num,
                        ">=" => *lhs_num >= rhs_num,
                        "<" => *lhs_num < rhs_num,
                        "<=" => *lhs_num <= rhs_num,
                        _ => false,
                    };
                }
                return op == "<>";
            }

            // Text / wildcard comparison
            let cell_txt = match cell {
                CalcValue::Text(t) => t.as_ref(),
                CalcValue::EmptyString => "",
                _ => return op == "<>",
            };
            match op {
                "=" => wildcard_match(rest, cell_txt),
                "<>" => !wildcard_match(rest, cell_txt),
                ">" => cell_txt.to_lowercase() > rest.to_lowercase(),
                ">=" => cell_txt.to_lowercase() >= rest.to_lowercase(),
                "<" => cell_txt.to_lowercase() < rest.to_lowercase(),
                "<=" => cell_txt.to_lowercase() <= rest.to_lowercase(),
                _ => false,
            }
        }
    }
}
