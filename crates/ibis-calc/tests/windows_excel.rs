// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

#[path = "windows_excel_support/mod.rs"]
mod support;

#[test]
fn number_formats_match_excel_for_windows() {
    let report = support::compare("numfmt", include_str!("../../../test/compat/windows/excel-numfmt.tsv")).unwrap();
    assert!(report.total >= 100, "the measured suite must not disappear");
    assert!(report.differences.is_empty(), "{}", report.differences.join("\n"));
}

#[test]
fn formulas_match_excel_for_windows() {
    let report = support::compare("formulas", include_str!("../../../test/compat/windows/excel-formulas.tsv")).unwrap();
    assert!(report.total >= 30, "the measured suite must not disappear");
    assert!(report.differences.is_empty(), "{}", report.differences.join("\n"));
}

#[test]
fn invalid_or_empty_measurements_cannot_pass() {
    for input in [
        "",
        "# no measurements",
        "id\tcode\tvalue\tkind\tdate1904\texpected",
        "x\tGeneral\tbad\tn\t0\t0",
        "x\tGeneral\t1\tn\twrong\t1",
    ] {
        assert!(support::compare("numfmt", input).is_err());
    }
    assert!(!support::compare("formulas", "failure\t1+1\tn\t0\t3").unwrap().differences.is_empty());
}
