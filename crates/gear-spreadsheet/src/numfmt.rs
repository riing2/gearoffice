// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Independent Excel Number Format & Date Serial Engine (ECMA-376 §18.8.30).
//!
//! Preserves exact separation between underlying numeric/typed cell value and formatted display
//! string (e.g. raw `0.15` with `"0%"` displays `"15%"` without coercing to text).
//! Implements exact Excel 1900 date system (including the Lotus 1-2-3 serial `60` = 1900-02-29
//! compatibility quirk) and 1904 date system.

use std::collections::HashMap;

/// Resolves built-in ECMA-376 `numFmtId` (0..=49) or custom format code from `styles.xml`.
pub fn resolve_num_fmt_code<'a>(
    num_fmt_id: u32,
    custom: &'a HashMap<u32, String>,
) -> Option<&'a str> {
    if let Some(code) = custom.get(&num_fmt_id) {
        return Some(code.as_str());
    }
    Some(match num_fmt_id {
        0 => "General",
        1 => "0",
        2 => "0.00",
        3 => "#,##0",
        4 => "#,##0.00",
        9 => "0%",
        10 => "0.00%",
        11 => "0.00E+00",
        12 => "# ?/?",
        13 => "# ??/??",
        14 => "mm-dd-yy",
        15 => "d-mmm-yy",
        16 => "d-mmm",
        17 => "mmm-yy",
        18 => "h:mm AM/PM",
        19 => "h:mm:ss AM/PM",
        20 => "h:mm",
        21 => "h:mm:ss",
        22 => "m/d/yy h:mm",
        37 => "#,##0 ;(#,##0)",
        38 => "#,##0 ;[Red](#,##0)",
        39 => "#,##0.00;(#,##0.00)",
        40 => "#,##0.00;[Red](#,##0.00)",
        45 => "mm:ss",
        46 => "[h]:mm:ss",
        47 => "mmss.0",
        48 => "##0.0E+0",
        49 => "@",
        _ => return None,
    })
}

/// Converts an Excel serial date number into `(year, month, day, hour, minute, second)`
/// supporting both the 1900 date system (with serial 60 = 1900-02-29 Lotus 1-2-3 quirk)
/// and the 1904 date system.
pub fn excel_serial_to_ymd_hms(serial: f64, is_1904: bool) -> (i32, u32, u32, u32, u32, u32) {
    let day_int = serial.floor() as i64;
    let frac = (serial - serial.floor()).clamp(0.0, 0.999_999_9);
    let total_secs = (frac * 86_400.0).round() as u32;
    let hour = (total_secs / 3600) % 24;
    let minute = (total_secs % 3600) / 60;
    let second = total_secs % 60;

    if !is_1904 && day_int == 60 {
        return (1900, 2, 29, hour, minute, second);
    }

    // Civil-from-days (Howard Hinnant algorithm): epoch 1970-01-01 = day 0.
    // Excel 1900 epoch: serial 1 = 1900-01-01 (unix day -25567); serial >= 61 shifts by -1 for fake Feb 29.
    // Excel 1904 epoch: serial 0 = 1904-01-01 (unix day -24107).
    let unix_days = if is_1904 {
        day_int - 24_107
    } else if day_int < 60 {
        day_int - 25_568
    } else {
        day_int - 25_569
    };

    let z = unix_days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
    (year, m as u32, d as u32, hour, minute, second)
}

/// Converts `(year, month, day)` to an Excel 1900 date serial (exact ECMA-376 compatibility).
pub fn ymd_to_excel_serial_1900(year: i32, month: i32, day: i32) -> f64 {
    // Normalize month overflow/underflow as Excel `DATE(y, m, d)` does!
    let mut y = if (0..1900).contains(&year) {
        year + 1900
    } else {
        year
    };
    let m_adj = month - 1;
    y += m_adj.div_euclid(12);
    let m = m_adj.rem_euclid(12) + 1;

    // Days from civil (Howard Hinnant)
    let y_c = (y - if m <= 2 { 1 } else { 0 }) as i64;
    let era = if y_c >= 0 { y_c } else { y_c - 399 } / 400;
    let yoe = (y_c - era * 400) as u64;
    let m_u = m as u64;
    let doy = (153 * (if m_u > 2 { m_u - 3 } else { m_u + 9 }) + 2) / 5;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let unix_days = era * 146_097 + (doe as i64) - 719_468 + (day as i64 - 1);
    let raw_serial = unix_days + 25_569;
    // Before 1900-03-01 (raw_serial <= 60), subtract 1 to match Excel's 1900-01-01 == 1 & 1900-02-29 == 60
    if raw_serial <= 60 {
        (raw_serial - 1) as f64
    } else {
        raw_serial as f64
    }
}

fn insert_thousands_sep(int_part: &str) -> String {
    let neg = int_part.starts_with('-');
    let digits = if neg { &int_part[1..] } else { int_part };
    let mut out = String::with_capacity(int_part.len() + digits.len() / 3);
    if neg {
        out.push('-');
    }
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Formats a numeric value according to an Excel number format code (`General`, `0.00`, `#,##0`,
/// `0%`, `0.00%`, currency, scientific, dates, times, `@`).
pub fn format_number(value: f64, format_code: &str, is_1904: bool) -> String {
    let code = format_code.trim();
    if code.is_empty() || code.eq_ignore_ascii_case("General") || code == "@" {
        if value == 0.0 {
            return "0".to_string();
        }
        if value.fract() == 0.0 && value.abs() < 1e15 {
            return format!("{}", value as i64);
        }
        return format!("{value}");
    }

    // Select positive / negative / zero section separated by ';'
    let sections: Vec<&str> = code.split(';').collect();
    let sec = if value < 0.0 && sections.len() >= 2 {
        sections[1]
    } else if value == 0.0 && sections.len() >= 3 {
        sections[2]
    } else {
        sections[0]
    };

    // Strip bracketed color/locale tokens like `[Red]` or `[$-42A]`
    let mut clean = String::with_capacity(sec.len());
    let mut in_bracket = false;
    let mut elapsed_hours = false;
    for ch in sec.chars() {
        if ch == '[' {
            in_bracket = true;
            if sec.contains("[h]") || sec.contains("[H]") {
                elapsed_hours = true;
            }
            continue;
        }
        if ch == ']' {
            in_bracket = false;
            continue;
        }
        if !in_bracket && ch != '_' && ch != '*' && ch != '"' {
            clean.push(ch);
        }
    }
    let lower = clean.to_ascii_lowercase();

    // Elapsed time `[h]:mm:ss`
    if elapsed_hours {
        let total_secs = (value.abs() * 86_400.0).round() as u64;
        let h = total_secs / 3600;
        let m = (total_secs % 3600) / 60;
        let s = total_secs % 60;
        return format!("{h}:{m:02}:{s:02}");
    }

    // Date / Time detection
    let is_date_time = lower.contains("yyyy")
        || lower.contains("yy")
        || lower.contains("dd")
        || lower.contains("h:mm")
        || lower.contains("mm:ss")
        || lower.contains("d-mmm");
    if is_date_time && value >= 0.0 {
        let (y, m, d, hh, mm, ss) = excel_serial_to_ymd_hms(value, is_1904);
        if lower.contains("yyyy") && lower.contains("dd") && lower.contains("mm") {
            if lower.starts_with("dd") {
                return format!("{d:02}/{m:02}/{y:04}");
            }
            return format!("{y:04}-{m:02}-{d:02}");
        }
        if lower.contains("h:mm:ss") {
            return format!("{hh:02}:{mm:02}:{ss:02}");
        }
        if lower.contains("h:mm") {
            return format!("{hh:02}:{mm:02}");
        }
        return format!("{m:02}/{d:02}/{:02}", y % 100);
    }

    // Scientific notation
    if lower.contains("e+") || lower.contains("e-") {
        let decimals = clean
            .split('.')
            .nth(1)
            .map(|p| p.chars().take_while(|&c| c == '0' || c == '#').count())
            .unwrap_or(2);
        return format!("{value:.decimals$E}");
    }

    // Percentage
    let is_percent = clean.contains('%');
    let scaled = if is_percent { value * 100.0 } else { value };

    // Currency prefix/suffix detection
    let currency_prefix = if clean.contains('₫') || clean.contains("VND") {
        ""
    } else if clean.contains('$') {
        "$"
    } else if clean.contains('€') {
        "€"
    } else if clean.contains('¥') {
        "¥"
    } else {
        ""
    };
    let currency_suffix = if clean.contains('₫') {
        " ₫"
    } else if clean.contains("VND") {
        " VND"
    } else {
        ""
    };

    let use_grouping = clean.contains(',');
    let decimals = clean
        .split('.')
        .nth(1)
        .map(|p| p.chars().take_while(|&c| c == '0' || c == '#').count())
        .unwrap_or(0);

    let abs_for_fmt = if value < 0.0 && sections.len() >= 2 && clean.contains('(') {
        scaled.abs()
    } else {
        scaled
    };
    let formatted = format!("{abs_for_fmt:.decimals$}");
    let body = if use_grouping {
        if let Some((int_p, frac_p)) = formatted.split_once('.') {
            format!("{}.{frac_p}", insert_thousands_sep(int_p))
        } else {
            insert_thousands_sep(&formatted)
        }
    } else {
        formatted
    };

    if value < 0.0 && sections.len() >= 2 && clean.contains('(') {
        format!("({currency_prefix}{body}{currency_suffix})")
    } else if is_percent {
        format!("{body}%")
    } else {
        format!("{currency_prefix}{body}{currency_suffix}")
    }
}
