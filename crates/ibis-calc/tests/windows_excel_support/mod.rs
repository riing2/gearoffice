// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

use ibis_calc::{CellError, CellValue, eval::Book};

struct EmptyBook {
    date1904: bool,
}

impl Book for EmptyBook {
    fn sheet_count(&self) -> usize {
        1
    }
    fn sheet_name(&self, _: usize) -> &str {
        "Sheet1"
    }
    fn value(&self, _: usize, _: u32, _: u32) -> CellValue {
        CellValue::Empty
    }
    fn formula(&self, _: usize, _: u32, _: u32) -> Option<&str> {
        None
    }
    fn for_each_cell(&self, _: usize, _: (u32, u32, u32, u32), _: &mut dyn FnMut(u32, u32, &CellValue)) {}
    fn extent(&self, _: usize) -> (u32, u32) {
        (1, 1)
    }
    fn defined_name(&self, _: &str, _: Option<usize>) -> Option<String> {
        None
    }
    fn date1904(&self) -> bool {
        self.date1904
    }
}

pub struct Report {
    pub total: usize,
    pub differences: Vec<String>,
}

pub(crate) fn unescape(s: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        out.push(match chars.next() {
            Some('t') => '\t',
            Some('r') => '\r',
            Some('n') => '\n',
            Some('\\') => '\\',
            _ => return Err("invalid TSV escape".into()),
        });
    }
    Ok(out)
}

fn value(kind: &str, text: &str) -> Result<CellValue, String> {
    Ok(match kind {
        "n" => CellValue::Number(text.parse::<f64>().ok().filter(|n| n.is_finite()).ok_or("invalid finite number")?),
        "t" => CellValue::Text(text.into()),
        "b" if matches!(text, "TRUE" | "FALSE") => CellValue::Bool(text == "TRUE"),
        "e" => CellValue::Error(CellError::parse(text).ok_or("unknown Excel error")?),
        _ => return Err(format!("invalid value kind: {kind}")),
    })
}

pub fn compare(mode: &str, text: &str) -> Result<Report, String> {
    let mut report = Report {
        total: 0,
        differences: Vec::new(),
    };
    let mut ids = std::collections::HashSet::new();
    for (line_number, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        if line.is_empty() || line.starts_with('#') || line.starts_with("id\t") {
            continue;
        }
        let fields: Vec<_> = line.split('\t').map(unescape).collect::<Result<_, _>>()?;
        let required = if mode == "numfmt" { 6 } else { 5 };
        if fields.len() != required {
            return Err(format!("line {}: expected {required} fields", line_number + 1));
        }
        let id = &fields[0];
        if id.is_empty() || !ids.insert(id.clone()) {
            return Err(format!("empty or duplicate case id: {id}"));
        }
        let date = &fields[required - 2];
        let date1904 = match date.as_str() {
            "0" => false,
            "1" => true,
            _ => return Err(format!("{id}: invalid date system")),
        };
        let expected = fields.last().unwrap();
        let difference = if mode == "numfmt" {
            let input = value(&fields[3], &fields[2])?;
            let got = ibis_calc::numfmt::format(&input, &fields[1], date1904);
            let overflow = !expected.is_empty() && expected.chars().all(|c| c == '#');
            let matches = if overflow {
                got.overflow
            } else {
                !got.overflow && got.fill.is_none() && got.text == *expected
            };
            (!matches).then(|| format!("{id}: Excel={expected:?}, ibis={:?}, overflow={}", got.text, got.overflow))
        } else {
            let expected = value(&fields[2], expected)?;
            let (got, unsupported) = ibis_calc::recalc::evaluate(&EmptyBook { date1904 }, (0, 0, 0), fields[1].trim_start_matches('='));
            let equal = match (&got, &expected) {
                (CellValue::Number(a), CellValue::Number(b)) => a.is_finite() && (a == b || (a - b).abs() <= 1e-12 * b.abs().max(1.0)),
                _ => got == expected,
            };
            (!equal || unsupported).then(|| format!("{id}: Excel={expected:?}, ibis={got:?}, unsupported={unsupported}"))
        };
        report.total += 1;
        if let Some(difference) = difference {
            report.differences.push(difference);
        }
    }
    if report.total == 0 {
        return Err("no measured cases: refusing an empty success".into());
    }
    Ok(report)
}
