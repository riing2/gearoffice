// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

use std::process::ExitCode;

// The same comparison is used by the normal crate regression test.
#[path = "../../../crates/ibis-calc/tests/windows_excel_support/mod.rs"]
mod support;
mod word;

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() != 2 || !matches!(args[0].as_str(), "numfmt" | "formulas" | "word-dates") {
        eprintln!("Usage: ibis-office-compat numfmt|formulas|word-dates <measured-results.tsv>");
        return ExitCode::from(2);
    }
    let result = std::fs::read_to_string(&args[1]).map_err(|e| e.to_string()).and_then(|text| {
        if args[0] == "word-dates" {
            word::compare(&text)
        } else {
            support::compare(&args[0], &text)
        }
    });
    match result {
        Ok(report) => {
            for difference in &report.differences {
                eprintln!("{difference}");
            }
            println!("{}: {}/{} matched", args[0], report.total - report.differences.len(), report.total);
            if report.differences.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(2)
        }
    }
}
