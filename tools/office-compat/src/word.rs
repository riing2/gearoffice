// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

// Test the actual production implementation without resolving the model's data connectors.
#[allow(dead_code)]
#[path = "../../../crates/ibis-doc-model/src/date_field.rs"]
mod date_field;

pub fn compare(text: &str) -> Result<super::support::Report, String> {
    let mut report = super::support::Report {
        total: 0,
        differences: Vec::new(),
    };
    let mut ids = std::collections::HashSet::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        if line.is_empty() || line.starts_with('#') || line.starts_with("id\t") {
            continue;
        }
        let fields: Vec<_> = line.split('\t').map(super::support::unescape).collect::<Result<_, _>>()?;
        if fields.len() != 4 {
            return Err("expected id, ISO date, picture, Word result".into());
        }
        if fields[0].is_empty() || !ids.insert(fields[0].clone()) {
            return Err("empty or duplicate Word case id".into());
        }
        let moment = date_field::parse_iso8601(&fields[1]).ok_or("invalid ISO date")?;
        let got = date_field::format_picture(&moment, &fields[2]);
        report.total += 1;
        if got != fields[3] {
            report.differences.push(format!("{}: Word={:?}, ibis={got:?}", fields[0], fields[3]));
        }
    }
    if report.total == 0 {
        return Err("no measured Word cases".into());
    }
    Ok(report)
}
