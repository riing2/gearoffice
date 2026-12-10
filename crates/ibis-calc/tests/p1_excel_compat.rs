// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! P1 — Excel & Formula Engine Compatibility Verification (`AGENTS.md` §7.2 & §10).
//!
//! Verifies:
//! 1. All 51 priority Excel functions listed in `AGENTS.md` §7.2.
//! 2. Excel 1900 leap-year bug compatibility and 1904 date system.
//! 3. Dynamic arrays / spill ranges, `LET`/`LAMBDA`, error propagation, iterative circular calc.
//! 4. Future unknown `_xlfn.*` / `_xlws.*` / `_xludf.*` formula preservation and `unsupported`
//!    flag propagation (so Excel cached values are never overwritten with `#NAME?`).
//! 5. Extensible Formula Registry (`ibis_calc::functions::registry`) dynamic registration,
//!    evaluation, volatility, and OOXML `_xlfn.` serialization.

use std::collections::BTreeMap;

use ibis_calc::eval::{Book, Ctx, Value, to_number};
use ibis_calc::formula::{self, Expr};
use ibis_calc::functions::registry::{self, ExtensionFunctionInfo};
use ibis_calc::recalc::{self, recalculate};
use ibis_calc::{CellError, CellValue};

struct GridBook {
    sheets: Vec<String>,
    values: BTreeMap<(usize, u32, u32), CellValue>,
    formulas: BTreeMap<(usize, u32, u32), String>,
    date1904: bool,
    iterate: bool,
    max_iterations: u32,
    max_change: f64,
    now_serial: Option<f64>,
}

impl GridBook {
    fn new() -> Self {
        Self {
            sheets: vec!["Sheet1".to_string(), "Sheet2".to_string()],
            values: BTreeMap::new(),
            formulas: BTreeMap::new(),
            date1904: false,
            iterate: false,
            max_iterations: 100,
            max_change: 0.001,
            now_serial: Some(46023.5), // 2026-01-01 12:00:00 in 1900 system
        }
    }

    fn set_val(&mut self, sheet: usize, r: u32, c: u32, v: CellValue) {
        self.values.insert((sheet, r, c), v);
    }

    fn set_num(&mut self, sheet: usize, r: u32, c: u32, n: f64) {
        self.set_val(sheet, r, c, CellValue::Number(n));
    }

    fn set_text(&mut self, sheet: usize, r: u32, c: u32, s: &str) {
        self.set_val(sheet, r, c, CellValue::Text(s.to_string()));
    }

    fn set_formula(&mut self, sheet: usize, r: u32, c: u32, f: &str) {
        self.formulas.insert((sheet, r, c), f.to_string());
    }

    fn eval_formula(&self, f: &str) -> CellValue {
        let (v, unsupported) = recalc::evaluate(self, (0, 50, 0), f);
        assert!(!unsupported, "formula `{f}` unexpectedly marked unsupported");
        v
    }
}

impl Book for GridBook {
    fn sheet_count(&self) -> usize {
        self.sheets.len()
    }
    fn sheet_name(&self, sheet: usize) -> &str {
        &self.sheets[sheet]
    }
    fn value(&self, sheet: usize, row: u32, column: u32) -> CellValue {
        self.values.get(&(sheet, row, column)).cloned().unwrap_or(CellValue::Empty)
    }
    fn formula(&self, sheet: usize, row: u32, column: u32) -> Option<&str> {
        self.formulas.get(&(sheet, row, column)).map(String::as_str)
    }
    fn for_each_cell(&self, sheet: usize, area: (u32, u32, u32, u32), f: &mut dyn FnMut(u32, u32, &CellValue)) {
        for (&(s, r, c), v) in &self.values {
            if s == sheet && r >= area.0 && r <= area.2 && c >= area.1 && c <= area.3 {
                f(r, c, v);
            }
        }
    }
    fn extent(&self, _sheet: usize) -> (u32, u32) {
        (100, 26)
    }
    fn defined_name(&self, _name: &str, _sheet: Option<usize>) -> Option<String> {
        None
    }
    fn date1904(&self) -> bool {
        self.date1904
    }
    fn iterate(&self) -> bool {
        self.iterate
    }
    fn max_iterations(&self) -> u32 {
        self.max_iterations
    }
    fn max_change(&self) -> f64 {
        self.max_change
    }
    fn now(&self) -> Option<f64> {
        self.now_serial
    }
    fn dynamic(&self, _sheet: usize, _row: u32, _column: u32) -> bool {
        true
    }
}

fn assert_num(actual: CellValue, expected: f64, label: &str) {
    match actual {
        CellValue::Number(n) => assert!((n - expected).abs() < 1e-9, "{label}: expected {expected}, got {n}"),
        other => panic!("{label}: expected Number({expected}), got {other:?}"),
    }
}

fn assert_text(actual: CellValue, expected: &str, label: &str) {
    assert_eq!(actual, CellValue::Text(expected.to_string()), "{label}");
}

#[test]
fn all_51_priority_excel_functions_evaluate_accurately() {
    let mut book = GridBook::new();
    // Table A1:C5
    // A: Category, B: Value, C: Weight
    let rows = [
        ("Alpha", 10.0, 2.0),
        ("Beta", 20.0, 3.0),
        ("Alpha", 30.0, 4.0),
        ("Gamma", 40.0, 5.0),
    ];
    for (i, (cat, val, w)) in rows.iter().enumerate() {
        let r = i as u32;
        book.set_text(0, r, 0, cat);
        book.set_num(0, r, 1, *val);
        book.set_num(0, r, 2, *w);
    }
    // Row 4 (A5:C5): blank in B5, text in A5
    book.set_text(0, 4, 0, "Delta");
    // Sheet2!A1 for cross-sheet reference
    book.set_num(1, 0, 0, 99.0);

    // 1. Aggregation & Conditional Aggregation
    assert_num(book.eval_formula("SUM(B1:B4)"), 100.0, "SUM");
    assert_num(book.eval_formula("SUMIF(A1:A4,\"Alpha\",B1:B4)"), 40.0, "SUMIF");
    assert_num(book.eval_formula("SUMIFS(B1:B4,A1:A4,\"Alpha\",C1:C4,\">2\")"), 30.0, "SUMIFS");
    assert_num(book.eval_formula("COUNT(B1:B5)"), 4.0, "COUNT");
    assert_num(book.eval_formula("COUNTIF(A1:A4,\"Alpha\")"), 2.0, "COUNTIF");
    assert_num(book.eval_formula("COUNTIFS(A1:A4,\"Alpha\",B1:B4,\">15\")"), 1.0, "COUNTIFS");
    assert_num(book.eval_formula("COUNTA(A1:A5)"), 5.0, "COUNTA");
    assert_num(book.eval_formula("COUNTBLANK(B1:B5)"), 1.0, "COUNTBLANK");
    assert_num(book.eval_formula("AVERAGE(B1:B4)"), 25.0, "AVERAGE");
    assert_num(book.eval_formula("AVERAGEIF(A1:A4,\"Alpha\",B1:B4)"), 20.0, "AVERAGEIF");
    assert_num(book.eval_formula("AVERAGEIFS(B1:B4,A1:A4,\"Alpha\",C1:C4,\">=2\")"), 20.0, "AVERAGEIFS");
    assert_num(book.eval_formula("SUBTOTAL(9,B1:B4)"), 100.0, "SUBTOTAL");
    assert_num(book.eval_formula("AGGREGATE(9,4,B1:B4)"), 100.0, "AGGREGATE");
    assert_num(book.eval_formula("SUMPRODUCT(B1:B4,C1:C4)"), 400.0, "SUMPRODUCT");

    // 2. Logical & Error handling
    assert_text(book.eval_formula("IF(B1<B2,\"ok\",\"no\")"), "ok", "IF");
    assert_text(book.eval_formula("IFS(B1>50,\"hi\",B2=20,\"mid\",TRUE,\"low\")"), "mid", "IFS");
    assert_num(book.eval_formula("IFERROR(1/0,42)"), 42.0, "IFERROR");
    assert_text(book.eval_formula("IFNA(VLOOKUP(\"Missing\",A1:B4,2,FALSE),\"fallback\")"), "fallback", "IFNA");
    assert_eq!(book.eval_formula("AND(B1=10,B2=20)"), CellValue::Bool(true), "AND");
    assert_eq!(book.eval_formula("OR(B1=99,B2=20)"), CellValue::Bool(true), "OR");
    assert_eq!(book.eval_formula("NOT(FALSE)"), CellValue::Bool(true), "NOT");
    assert_text(book.eval_formula("CHOOSE(2,\"One\",\"Two\",\"Three\")"), "Two", "CHOOSE");
    assert_text(book.eval_formula("SWITCH(B2,10,\"Ten\",20,\"Twenty\",\"Other\")"), "Twenty", "SWITCH");

    // 3. Lookup & Reference (incl. cross-sheet)
    assert_num(book.eval_formula("VLOOKUP(\"Gamma\",A1:B4,2,FALSE)"), 40.0, "VLOOKUP");
    assert_num(book.eval_formula("HLOOKUP(\"Beta\",{\"Alpha\",\"Beta\";10,20},2,FALSE)"), 20.0, "HLOOKUP");
    assert_num(book.eval_formula("XLOOKUP(\"Gamma\",A1:A4,C1:C4)"), 5.0, "XLOOKUP");
    assert_num(book.eval_formula("XMATCH(\"Beta\",A1:A4)"), 2.0, "XMATCH");
    assert_num(book.eval_formula("INDEX(B1:B4,3)"), 30.0, "INDEX");
    assert_num(book.eval_formula("MATCH(\"Gamma\",A1:A4,0)"), 4.0, "MATCH");
    assert_num(book.eval_formula("OFFSET(B1,2,0)"), 30.0, "OFFSET");
    assert_num(book.eval_formula("INDIRECT(\"Sheet2!A1\")"), 99.0, "INDIRECT");

    // 4. Dynamic Array, LET & LAMBDA
    assert_num(book.eval_formula("SUM(FILTER(B1:B4,A1:A4=\"Alpha\"))"), 40.0, "FILTER");
    assert_num(book.eval_formula("INDEX(SORT(B1:B4,1,-1),1)"), 40.0, "SORT");
    assert_text(book.eval_formula("INDEX(SORTBY(A1:A4,B1:B4,-1),1)"), "Gamma", "SORTBY");
    assert_num(book.eval_formula("COUNTA(UNIQUE(A1:A4))"), 3.0, "UNIQUE");
    assert_num(book.eval_formula("SUM(SEQUENCE(5,1,1,1))"), 15.0, "SEQUENCE");
    assert_num(book.eval_formula("LET(x,10,y,x*3,y+5)"), 35.0, "LET");
    assert_num(book.eval_formula("LAMBDA(a,b,a*b+1)(6,7)"), 43.0, "LAMBDA");

    // 5. Modern Text functions
    assert_text(book.eval_formula("TEXTJOIN(\"-\",TRUE,A1:A4)"), "Alpha-Beta-Alpha-Gamma", "TEXTJOIN");
    assert_text(book.eval_formula("INDEX(TEXTSPLIT(\"A,B,C\",\",\"),1,2)"), "B", "TEXTSPLIT");
    assert_text(book.eval_formula("TEXTBEFORE(\"GearOffice-2026\",\"-\")"), "GearOffice", "TEXTBEFORE");
    assert_text(book.eval_formula("TEXTAFTER(\"GearOffice-2026\",\"-\")"), "2026", "TEXTAFTER");

    // 6. Rounding
    assert_num(book.eval_formula("ROUND(3.14159,2)"), 3.14, "ROUND");
    assert_num(book.eval_formula("ROUNDUP(3.141,2)"), 3.15, "ROUNDUP");
    assert_num(book.eval_formula("ROUNDDOWN(3.149,2)"), 3.14, "ROUNDDOWN");

    // 7. Date & Workday functions
    assert_num(book.eval_formula("DATE(2026,1,1)"), 46023.0, "DATE");
    assert_num(book.eval_formula("TODAY()"), 46023.0, "TODAY");
    assert_num(book.eval_formula("NOW()"), 46023.5, "NOW");
    // Mon 2026-01-05 to Fri 2026-01-09 = 5 working days
    assert_num(book.eval_formula("NETWORKDAYS(DATE(2026,1,5),DATE(2026,1,9))"), 5.0, "NETWORKDAYS");
    assert_num(book.eval_formula("WORKDAY(DATE(2026,1,5),5)"), 46034.0, "WORKDAY"); // 2026-01-12
    assert_num(book.eval_formula("EDATE(DATE(2026,1,31),1)"), 46081.0, "EDATE"); // 2026-02-28
    assert_num(book.eval_formula("EOMONTH(DATE(2026,2,5),0)"), 46081.0, "EOMONTH"); // 2026-02-28
}

#[test]
fn excel_1900_leap_year_and_1904_date_system() {
    let mut book = GridBook::new();
    // Lotus 1-2-3 / Excel 1900 leap-year bug: 1900-02-28 = 59, 1900-02-29 = 60, 1900-03-01 = 61
    assert_num(book.eval_formula("DATE(1900,2,28)"), 59.0, "1900-02-28");
    assert_num(book.eval_formula("DATE(1900,3,1)"), 61.0, "1900-03-01");

    // 1904 date system: 1904-01-01 = 0
    book.date1904 = true;
    assert_num(book.eval_formula("DATE(1904,1,1)"), 0.0, "1904-01-01");
    assert_num(book.eval_formula("DATE(1904,1,2)"), 1.0, "1904-01-02");
}

#[test]
fn dynamic_array_spill_and_iterative_calculation() {
    let mut book = GridBook::new();
    book.set_formula(0, 0, 0, "SEQUENCE(2,3,1,1)");
    let res = recalculate(&book, &[(0, 0, 0)], &[(0, 0, 0)]);
    assert_eq!(res.len(), 1);
    let spill = res[0].spill.as_ref().expect("SEQUENCE(2,3) should produce a 2x3 spill");
    assert_eq!(spill.0, 2);
    assert_eq!(spill.1, 3);
    assert_eq!(spill.2.len(), 6);
    assert_eq!(spill.2[5], CellValue::Number(6.0));

    // Iterative circular reference convergence: A1 = 0.5*A1 + 5 -> converges to 10
    let mut iter_book = GridBook::new();
    iter_book.iterate = true;
    iter_book.max_iterations = 100;
    iter_book.max_change = 1e-10;
    iter_book.set_num(0, 0, 0, 0.0);
    iter_book.set_formula(0, 0, 0, "0.5*A1+5");
    let res = recalculate(&iter_book, &[(0, 0, 0)], &[(0, 0, 0)]);
    assert_num(res[0].value.clone(), 10.0, "iterative convergence");
}

#[test]
fn future_unknown_xlfn_formula_preserves_prefix_and_marks_unsupported_on_recalc() {
    // 1. Round-trip preservation of future Office prefixes when the function is unknown.
    let raw = "_xlfn.FUTURE_OFFICE_2030(A1,42)+_xlws.NEXT_GEN_QUERY(B1)";
    let ui = formula::from_file(raw);
    assert_eq!(ui, raw, "unknown _xlfn./_xlws. prefixes must not be stripped by from_file");
    let saved = formula::to_file(&ui);
    assert_eq!(saved, raw, "unknown _xlfn./_xlws. prefixes must round-trip intact through to_file");

    // 2. Known modern Excel functions still display clean UI names and serialize with _xlfn.
    assert_eq!(formula::from_file("_xlfn.XLOOKUP(A1,B1:B5,C1:C5)"), "XLOOKUP(A1,B1:B5,C1:C5)");
    assert_eq!(formula::to_file("XLOOKUP(A1,B1:B5,C1:C5)"), "_xlfn.XLOOKUP(A1,B1:B5,C1:C5)");

    // 3. When a dependency changes, evaluating an unknown future _xlfn.* function MUST set
    //    `unsupported = true` so `sheet_command.rs` preserves Excel's cached value instead of
    //    clobbering it with `#NAME?`.
    let mut book = GridBook::new();
    book.set_num(0, 0, 0, 100.0); // A1 changed
    book.set_num(0, 0, 1, 777.0); // B1 cached Excel result
    book.set_formula(0, 0, 1, "_xlfn.FUTURE_OFFICE_2030(A1)");

    let res = recalculate(&book, &[(0, 0, 0)], &[(0, 0, 1)]);
    assert_eq!(res.len(), 1);
    assert_eq!(res[0].cell, (0, 0, 1));
    assert!(
        res[0].unsupported,
        "unknown _xlfn.* function must set unsupported=true to protect cached values"
    );

    // Same guarantee for _xlws.* and _xludf.*
    let (_, unsup_ws) = recalc::evaluate(&book, (0, 1, 0), "_xlws.FUTURE_WEB_FUNC(A1)");
    assert!(unsup_ws, "_xlws.* unknown function must be marked unsupported");
    let (_, unsup_udf) = recalc::evaluate(&book, (0, 1, 0), "_xludf.CUSTOM_COMPANY_UDF(A1)");
    assert!(unsup_udf, "_xludf.* unknown function must be marked unsupported");

    // Ordinary misspelled user function without extension prefix still yields #NAME? (not unsupported)
    let (val, unsup_typo) = recalc::evaluate(&book, (0, 1, 0), "NOT_A_REAL_FUNC(A1)");
    assert_eq!(val, CellValue::Error(CellError::Name));
    assert!(!unsup_typo);
}

#[test]
fn extensible_formula_registry_registers_evaluates_and_serializes() {
    fn gear_double(c: &mut Ctx, args: &[Expr]) -> Value {
        if args.len() != 1 {
            return Value::Error(CellError::Value);
        }
        let v = c.eval(&args[0]);
        match to_number(&v, c.book.date1904()) {
            Ok(n) => Value::Number(n * 2.0),
            Err(e) => Value::Error(e),
        }
    }

    let name = "GEAR.TEST_DOUBLE";
    registry::register(
        ExtensionFunctionInfo {
            name: name.to_string(),
            prefix: "_xlfn.".to_string(),
            min_args: 1,
            max_args: 1,
            volatile: true,
        },
        gear_double,
    );

    // Ensure cleanup even on panic via drop guard.
    struct Guard(&'static str);
    impl Drop for Guard {
        fn drop(&mut self) {
            registry::unregister(self.0);
        }
    }
    let _guard = Guard(name);

    assert!(registry::is_volatile(name));
    assert!(registry::list().iter().any(|info| info.name == name));

    let book = GridBook::new();
    assert_num(book.eval_formula("GEAR.TEST_DOUBLE(21)"), 42.0, "registered extension function");
    assert_eq!(
        formula::from_file("_xlfn.GEAR.TEST_DOUBLE(A1)"),
        "GEAR.TEST_DOUBLE(A1)",
        "registered extension function strips _xlfn. for UI display"
    );
    assert_eq!(
        formula::to_file("GEAR.TEST_DOUBLE(A1)"),
        "_xlfn.GEAR.TEST_DOUBLE(A1)",
        "registered extension function writes configured OOXML prefix"
    );

    drop(_guard);
    assert!(!registry::is_volatile(name));
    assert!(registry::lookup(name).is_none());
}
