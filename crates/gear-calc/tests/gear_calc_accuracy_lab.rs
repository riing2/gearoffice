// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearCalc 1.0 Independent Accuracy Lab, Coercion, Cross-Sheet PendingDependency,
//! Sparse Whole-Column Benchmark & Circular Dependency Suite.

use std::collections::HashMap;
use std::time::Instant;

use gear_calc::{
    CalcError, CalcValue, CellAddr, DependencyGraph, EvalDataSource, GearCalcEngine, parse_formula,
};

struct MockWorkbook {
    sheet_names: Vec<String>,
    ready: Vec<bool>,
    cells: HashMap<(usize, u32, u32), CalcValue>,
}

impl MockWorkbook {
    fn new(names: &[&str]) -> Self {
        Self {
            sheet_names: names.iter().map(|s| s.to_string()).collect(),
            ready: vec![true; names.len()],
            cells: HashMap::new(),
        }
    }

    fn set(&mut self, sheet: usize, row: u32, col: u32, val: CalcValue) {
        self.cells.insert((sheet, row, col), val);
    }
}

impl EvalDataSource for MockWorkbook {
    fn sheet_index_by_name(&self, name: &str) -> Option<usize> {
        self.sheet_names
            .iter()
            .position(|s| s.eq_ignore_ascii_case(name))
    }

    fn is_sheet_ready(&self, sheet: usize) -> bool {
        self.ready.get(sheet).copied().unwrap_or(false)
    }

    fn get_cell_value(&self, sheet: usize, row: u32, col: u32) -> CalcValue {
        if !self.is_sheet_ready(sheet) {
            return CalcValue::PendingDependency(sheet);
        }
        self.cells
            .get(&(sheet, row, col))
            .cloned()
            .unwrap_or(CalcValue::Blank)
    }

    fn get_populated_range(
        &self,
        sheet: usize,
        r0: u32,
        c0: u32,
        r1: u32,
        c1: u32,
    ) -> Result<Vec<(u32, u32, CalcValue)>, usize> {
        if !self.is_sheet_ready(sheet) {
            return Err(sheet);
        }
        let mut out: Vec<(u32, u32, CalcValue)> = self
            .cells
            .iter()
            .filter(|(k, _)| k.0 == sheet && k.1 >= r0 && k.1 <= r1 && k.2 >= c0 && k.2 <= c1)
            .map(|(k, v)| (k.1, k.2, v.clone()))
            .collect();
        out.sort_by_key(|&(r, c, _)| (r, c));
        Ok(out)
    }
}

fn assert_num(val: CalcValue, expected: f64) {
    match val {
        CalcValue::Number(n) => assert!(
            (n - expected).abs() < 1e-9,
            "expected {expected}, got {n}"
        ),
        other => panic!("expected Number({expected}), got {other:?}"),
    }
}

#[test]
fn accuracy_lab_precedence_coercion_and_groups_a_through_f() {
    let mut wb = MockWorkbook::new(&["Sheet1", "Danh sách"]);
    // A1=10, A2=20, A3="100" (text in range!), A4=TRUE (bool in range!), A5=30
    wb.set(0, 0, 0, CalcValue::Number(10.0));
    wb.set(0, 1, 0, CalcValue::Number(20.0));
    wb.set(0, 2, 0, CalcValue::text("100"));
    wb.set(0, 3, 0, CalcValue::Boolean(true));
    wb.set(0, 4, 0, CalcValue::Number(30.0));

    // B1..B3 labels & C1..C3 amounts for SUMIF/SUMIFS/VLOOKUP/XLOOKUP
    wb.set(0, 0, 1, CalcValue::text("NB086"));
    wb.set(0, 1, 1, CalcValue::text("NB099"));
    wb.set(0, 2, 1, CalcValue::text("NB086"));
    wb.set(0, 0, 2, CalcValue::Number(150.0));
    wb.set(0, 1, 2, CalcValue::Number(250.0));
    wb.set(0, 2, 2, CalcValue::Number(350.0));
    wb.set(0, 0, 3, CalcValue::text("Đạt"));
    wb.set(0, 1, 3, CalcValue::text("Không đạt"));
    wb.set(0, 2, 3, CalcValue::text("Đạt"));

    // Cross-sheet Vietnamese sheet `'Danh sách'!A1 = 42`
    wb.set(1, 0, 0, CalcValue::Number(42.0));

    let eng = GearCalcEngine::new();
    assert!(eng.registry.supported_count() >= 55);

    // Precedence & unary/percent
    assert_num(eng.evaluate_formula(&wb, 0, 10, 0, "=2+3*4^2"), 50.0);
    assert_num(eng.evaluate_formula(&wb, 0, 10, 0, "=200*15%"), 30.0);
    assert_eq!(
        eng.evaluate_formula(&wb, 0, 10, 0, "=10/0"),
        CalcValue::Error(CalcError::Div0)
    );

    // Excel coercion: range SUM(A1:A5) ignores text "100" & bool TRUE => 10+20+30 = 60!
    // Scalar SUM("123", TRUE) coerces => 124!
    assert_num(eng.evaluate_formula(&wb, 0, 10, 0, "=SUM(A1:A5)"), 60.0);
    assert_num(eng.evaluate_formula(&wb, 0, 10, 0, r#"=SUM("123", TRUE)"#), 124.0);
    assert_num(eng.evaluate_formula(&wb, 0, 10, 0, "=AVERAGE(A1:A5)"), 20.0);
    assert_num(eng.evaluate_formula(&wb, 0, 10, 0, "=COUNT(A1:A5)"), 3.0);
    assert_num(eng.evaluate_formula(&wb, 0, 10, 0, "=COUNTA(A1:A5)"), 5.0);
    assert_num(eng.evaluate_formula(&wb, 0, 10, 0, "=ROUND(3.14159, 2)"), 3.14);
    assert_num(eng.evaluate_formula(&wb, 0, 10, 0, "=ROUNDUP(3.11, 1)"), 3.2);
    assert_num(eng.evaluate_formula(&wb, 0, 10, 0, "=ROUNDDOWN(3.19, 1)"), 3.1);
    assert_num(eng.evaluate_formula(&wb, 0, 10, 0, "=MOD(-10, 3)"), 2.0);
    assert_num(eng.evaluate_formula(&wb, 0, 10, 0, "=SUMPRODUCT(A1:A2, C1:C2)"), 10.0 * 150.0 + 20.0 * 250.0);

    // Logical (Group B)
    assert_eq!(
        eng.evaluate_formula(&wb, 0, 10, 0, r#"=IF(C1>100, "Đạt", "Không đạt")"#),
        CalcValue::text("Đạt")
    );
    assert_eq!(
        eng.evaluate_formula(&wb, 0, 10, 0, r#"=IFERROR(1/0, "Safe")"#),
        CalcValue::text("Safe")
    );
    assert_eq!(
        eng.evaluate_formula(&wb, 0, 10, 0, r#"=IFS(A1>50, "High", A1>=10, "Mid")"#),
        CalcValue::text("Mid")
    );

    // Conditional Aggregation (Group C)
    assert_num(eng.evaluate_formula(&wb, 0, 10, 0, r#"=SUMIF(B1:B3, "NB086", C1:C3)"#), 500.0);
    assert_num(eng.evaluate_formula(&wb, 0, 10, 0, r#"=COUNTIF(D1:D3, "Đạt")"#), 2.0);
    assert_num(
        eng.evaluate_formula(&wb, 0, 10, 0, r#"=SUMIFS(C1:C3, B1:B3, "NB086", D1:D3, "Đạt")"#),
        500.0,
    );
    assert_num(
        eng.evaluate_formula(&wb, 0, 10, 0, r#"=AVERAGEIF(B1:B3, "NB086", C1:C3)"#),
        250.0,
    );

    // Lookup & Reference (Group D)
    assert_num(eng.evaluate_formula(&wb, 0, 10, 0, r#"=VLOOKUP("NB099", B1:C3, 2, FALSE)"#), 250.0);
    assert_num(eng.evaluate_formula(&wb, 0, 10, 0, r#"=_xlfn.XLOOKUP("NB099", B1:B3, C1:C3)"#), 250.0);
    assert_eq!(
        eng.evaluate_formula(&wb, 0, 10, 0, r#"=XLOOKUP("MISSING", B1:B3, C1:C3, "Không thấy")"#),
        CalcValue::text("Không thấy")
    );
    assert_num(eng.evaluate_formula(&wb, 0, 10, 0, r#"=INDEX(C1:C3, MATCH("NB099", B1:B3, 0))"#), 250.0);

    // Text (Group E — Unicode Vietnamese safe!)
    assert_eq!(
        eng.evaluate_formula(&wb, 0, 10, 0, r#"=LEFT("Nguyễn Văn A", 6)"#),
        CalcValue::text("Nguyễn")
    );
    assert_num(eng.evaluate_formula(&wb, 0, 10, 0, r#"=LEN("Tiếng Việt")"#), 10.0);
    assert_eq!(
        eng.evaluate_formula(&wb, 0, 10, 0, r#"=TEXTJOIN("-", TRUE, "A", "", "B", "C")"#),
        CalcValue::text("A-B-C")
    );
    assert_num(eng.evaluate_formula(&wb, 0, 10, 0, r#"=SEARCH("việt", "Tiếng Việt")"#), 7.0);

    // Date & Time (Group F — exact Excel 1900 serial math!)
    assert_num(eng.evaluate_formula(&wb, 0, 10, 0, "=DATE(2026, 12, 13)"), 46369.0);
    assert_num(eng.evaluate_formula(&wb, 0, 10, 0, "=YEAR(DATE(2026, 12, 13))"), 2026.0);
    assert_num(eng.evaluate_formula(&wb, 0, 10, 0, "=MONTH(EOMONTH(DATE(2026, 1, 15), 1))"), 2.0);
    assert_num(eng.evaluate_formula(&wb, 0, 10, 0, "=DAY(EOMONTH(DATE(2024, 2, 1), 0))"), 29.0);

    // Cross-sheet Vietnamese quoted ref & PendingDependency when unloaded!
    assert_num(eng.evaluate_formula(&wb, 0, 10, 0, "='Danh sách'!$A$1*2"), 84.0);
    wb.ready[1] = false;
    assert_eq!(
        eng.evaluate_formula(&wb, 0, 10, 0, "='Danh sách'!$A$1*2"),
        CalcValue::PendingDependency(1),
        "Unloaded sheet MUST return PendingDependency(1), NEVER fake 0!"
    );
}

#[test]
fn sparse_whole_column_performance_and_dependency_graph_circular_detection() {
    let mut wb = MockWorkbook::new(&["Big"]);
    wb.set(0, 0, 0, CalcValue::Number(100.0));
    wb.set(0, 500_000, 0, CalcValue::Number(250.0));
    wb.set(0, 1_048_575, 0, CalcValue::Number(50.0));

    let eng = GearCalcEngine::new();
    let t0 = Instant::now();
    let sum_col = eng.evaluate_formula(&wb, 0, 0, 1, "=SUM(A:A)");
    let blank_col = eng.evaluate_formula(&wb, 0, 1, 1, "=COUNTBLANK(A1:A1000000)");
    let ms = t0.elapsed().as_secs_f64() * 1000.0;

    assert_num(sum_col, 400.0);
    // 1,000,000 cells in A1:A1000000 minus 2 populated cells (A1 and A500001) = 999,998 blanks!
    assert_num(blank_col, 999_998.0);
    println!("GEARCALC_1_0_SPARSE_COL_BENCH | SUM(A:A)+COUNTBLANK(1M)={ms:.4} ms");

    // Range-aware DependencyGraph: incremental recalc + circular reference detection!
    let mut graph = DependencyGraph::new();
    let resolve = |_: Option<&str>| Some(0usize);

    // A1 -> B1 (=A1*2) -> C1 (=B1+1); unrelated D1 (=10+20); circular E1 (=F1+1) <-> F1 (=E1+1)
    let b1 = CellAddr { sheet: 0, row: 0, col: 1 };
    let c1 = CellAddr { sheet: 0, row: 0, col: 2 };
    let d1 = CellAddr { sheet: 0, row: 0, col: 3 };
    let e1 = CellAddr { sheet: 0, row: 0, col: 4 };
    let f1 = CellAddr { sheet: 0, row: 0, col: 5 };

    graph.register_formula(b1, &parse_formula("=A1*2").unwrap(), resolve);
    graph.register_formula(c1, &parse_formula("=B1+1").unwrap(), resolve);
    graph.register_formula(d1, &parse_formula("=10+20").unwrap(), resolve);
    graph.register_formula(e1, &parse_formula("=F1+1").unwrap(), resolve);
    graph.register_formula(f1, &parse_formula("=E1+1").unwrap(), resolve);

    // Mutate A1 -> ONLY [B1, C1] in exact topological order; D1 untouched; 0 circular!
    let (order, circ) = graph.incremental_recalc_order(&[CellAddr { sheet: 0, row: 0, col: 0 }]);
    assert_eq!(order, vec![b1, c1]);
    assert!(circ.is_empty());

    // Mutate E1 -> Tarjan SCC separates cycle_nodes {E1, F1} from downstream_blocked {G1}!
    let g1 = CellAddr { sheet: 0, row: 0, col: 6 };
    graph.register_formula(g1, &parse_formula("=E1+10").unwrap(), resolve);
    let (_ord2, cycle_nodes, downstream_blocked) = graph.classify_cycles(&[e1]);
    assert!(cycle_nodes.contains(&e1) && cycle_nodes.contains(&f1));
    assert!(!cycle_nodes.contains(&g1), "G1 is downstream, NOT part of the cycle!");
    assert!(downstream_blocked.contains(&g1));
}

#[test]
fn gearcalc_1_1_xlookup_all_modes_ref_translation_and_dense_100k_bench() {
    use gear_calc::shift_formula_references;

    // 1. Formula Reference Translation (§26): relative, absolute, mixed, Vietnamese sheet, string protection, #REF!
    assert_eq!(shift_formula_references("=A2+B2", 1, 0), "=A3+B3");
    assert_eq!(shift_formula_references("=$A$2+B2", 1, 2), "=$A$2+D3");
    assert_eq!(shift_formula_references("=A$2+$B2", 1, 1), "=B$2+$B3");
    assert_eq!(
        shift_formula_references("='Dữ liệu gốc'!A2+SUM(A1:D1)", 1, 0),
        "='Dữ liệu gốc'!A3+SUM(A2:D2)"
    );
    assert_eq!(shift_formula_references(r#"="A1"&A1"#, 1, 0), r#"="A1"&A2"#);
    assert_eq!(shift_formula_references("=A1+B2", -1, 0), "=#REF!+B1");

    // 2. XLOOKUP all modes: match_mode (-1 next smaller, 1 next larger, 2 wildcard), search_mode (-1 reverse)
    let mut wb = MockWorkbook::new(&["Data"]);
    // Sorted keys in A1:A4 = [10, 20, 20, 40], values in B1:B4 = ["first_10", "first_20", "last_20", "val_40"]
    wb.set(0, 0, 0, CalcValue::Number(10.0));
    wb.set(0, 1, 0, CalcValue::Number(20.0));
    wb.set(0, 2, 0, CalcValue::Number(20.0));
    wb.set(0, 3, 0, CalcValue::Number(40.0));
    wb.set(0, 0, 1, CalcValue::text("first_10"));
    wb.set(0, 1, 1, CalcValue::text("first_20"));
    wb.set(0, 2, 1, CalcValue::text("last_20"));
    wb.set(0, 3, 1, CalcValue::text("val_40"));

    // Wildcard lookup keys in C1:C2 = ["NB086-Alpha", "NB099-Beta"], D1:D2 = [111, 222]
    wb.set(0, 0, 2, CalcValue::text("NB086-Alpha"));
    wb.set(0, 1, 2, CalcValue::text("NB099-Beta"));
    wb.set(0, 0, 3, CalcValue::Number(111.0));
    wb.set(0, 1, 3, CalcValue::Number(222.0));

    let eng = GearCalcEngine::new();
    // Exact first-to-last vs last-to-first (`search_mode = -1`)
    assert_eq!(
        eng.evaluate_formula(&wb, 0, 10, 0, r#"=XLOOKUP(20, A1:A4, B1:B4, "NF", 0, 1)"#),
        CalcValue::text("first_20")
    );
    assert_eq!(
        eng.evaluate_formula(&wb, 0, 10, 0, r#"=XLOOKUP(20, A1:A4, B1:B4, "NF", 0, -1)"#),
        CalcValue::text("last_20")
    );
    // Next smaller (`match_mode = -1`) & next larger (`match_mode = 1`)
    assert_eq!(
        eng.evaluate_formula(&wb, 0, 10, 0, r#"=XLOOKUP(25, A1:A4, B1:B4, "NF", -1)"#),
        CalcValue::text("first_20")
    );
    assert_eq!(
        eng.evaluate_formula(&wb, 0, 10, 0, r#"=XLOOKUP(25, A1:A4, B1:B4, "NF", 1)"#),
        CalcValue::text("val_40")
    );
    // Wildcard (`match_mode = 2`)
    assert_num(
        eng.evaluate_formula(&wb, 0, 10, 0, r#"=XLOOKUP("*Beta", C1:C2, D1:D2, 0, 2)"#),
        222.0,
    );

    // 3. Dense 100k-row SUMIF benchmark (100,000 real populated rows, NOT 3 cells!)
    let mut dense = MockWorkbook::new(&["Dense100k"]);
    for r in 0..100_000u32 {
        let tag = if r % 2 == 0 { "NB086" } else { "NB099" };
        dense.set(0, r, 0, CalcValue::text(tag));
        dense.set(0, r, 1, CalcValue::Number(1.0));
    }
    let t0 = Instant::now();
    let res = eng.evaluate_formula(&dense, 0, 0, 5, r#"=SUMIF(A1:A100000, "NB086", B1:B100000)"#);
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert_num(res, 50_000.0);
    println!("GEARCALC_1_1_DENSE_100K_SUMIF | 100,000 populated rows = {ms:.2} ms");
}

#[test]
fn gearcalc_1_2_live_cross_sheet_session_na_and_binary_xlookup() {
    use gear_calc::{CalcMode, CalculationSession, CellAddr};

    // 1. NA() function & XLOOKUP binary search (search_mode = 2 asc / -2 desc) + invalid modes
    let mut wb = MockWorkbook::new(&["Sheet1", "Sheet2", "Sheet3"]);
    let eng = GearCalcEngine::new();
    assert_eq!(
        eng.evaluate_formula(&wb, 0, 0, 0, "=NA()"),
        CalcValue::Error(CalcError::Na)
    );

    // Ascending sorted 10,000 rows in Sheet1!A1:A10000 -> B1:B10000
    for r in 0..10_000u32 {
        wb.set(0, r, 0, CalcValue::Number((r * 10) as f64));
        wb.set(0, r, 1, CalcValue::Number((r * 100) as f64));
    }
    // Descending sorted 5 rows in Sheet1!C1:C5 = [500, 400, 300, 200, 100] -> D1:D5
    for (i, val) in [500.0, 400.0, 300.0, 200.0, 100.0].iter().enumerate() {
        wb.set(0, i as u32, 2, CalcValue::Number(*val));
        wb.set(0, i as u32, 3, CalcValue::Number(*val * 2.0));
    }

    // Binary ascending exact, next-smaller (-1), next-larger (1)
    assert_num(
        eng.evaluate_formula(&wb, 0, 0, 5, r#"=XLOOKUP(75000, A1:A10000, B1:B10000, -1, 0, 2)"#),
        750_000.0,
    );
    assert_num(
        eng.evaluate_formula(&wb, 0, 0, 5, r#"=XLOOKUP(75005, A1:A10000, B1:B10000, -1, -1, 2)"#),
        750_000.0,
    );
    assert_num(
        eng.evaluate_formula(&wb, 0, 0, 5, r#"=XLOOKUP(75005, A1:A10000, B1:B10000, -1, 1, 2)"#),
        750_100.0,
    );
    // Binary descending exact & next-smaller (-1)
    assert_num(
        eng.evaluate_formula(&wb, 0, 0, 5, r#"=XLOOKUP(300, C1:C5, D1:D5, -1, 0, -2)"#),
        600.0,
    );
    assert_num(
        eng.evaluate_formula(&wb, 0, 0, 5, r#"=XLOOKUP(250, C1:C5, D1:D5, -1, -1, -2)"#),
        400.0,
    );
    // Invalid match_mode (99) & search_mode (0) MUST return #VALUE!
    assert_eq!(
        eng.evaluate_formula(&wb, 0, 0, 5, r#"=XLOOKUP(300, C1:C5, D1:D5, -1, 99, 1)"#),
        CalcValue::Error(CalcError::Value)
    );
    assert_eq!(
        eng.evaluate_formula(&wb, 0, 0, 5, r#"=XLOOKUP(300, C1:C5, D1:D5, -1, 0, 0)"#),
        CalcValue::Error(CalcError::Value)
    );
    // Mismatched dimensions MUST return #VALUE!
    assert_eq!(
        eng.evaluate_formula(&wb, 0, 0, 5, r#"=XLOOKUP(300, C1:C5, D1:D3)"#),
        CalcValue::Error(CalcError::Value)
    );

    // 2. Live 3-sheet CalculationSession: Sheet1!A1 -> Sheet2!A1 (=Sheet1!A1*2) -> Sheet3!A1 (=Sheet2!A1+50)
    let mut wb3 = MockWorkbook::new(&["Sheet1", "Sheet2", "Sheet3"]);
    wb3.set(0, 0, 0, CalcValue::Number(100.0));

    let resolve = |opt: Option<&str>| match opt {
        Some("Sheet1") => Some(0),
        Some("Sheet2") => Some(1),
        Some("Sheet3") => Some(2),
        _ => None,
    };
    let s1_a1 = CellAddr { sheet: 0, row: 0, col: 0 };
    let s2_a1 = CellAddr { sheet: 1, row: 0, col: 0 };
    let s3_a1 = CellAddr { sheet: 2, row: 0, col: 0 };

    let mut sess = CalculationSession::new(CalcMode::Automatic);
    sess.register_formula(s2_a1, "=Sheet1!A1*2", resolve).unwrap();
    sess.register_formula(s3_a1, "=Sheet2!A1+50", resolve).unwrap();

    // First wave: Sheet1!A1 = 100 -> Sheet2!A1 = 200, Sheet3!A1 = 250 in ONE topological pass!
    let rep1 = sess.on_cells_changed(&[s1_a1], &wb3);
    assert_eq!(rep1.evaluated.len(), 2);
    assert_eq!(rep1.evaluated[0].0, s2_a1);
    assert_num(rep1.evaluated[0].1.clone(), 200.0);
    assert_eq!(rep1.evaluated[1].0, s3_a1);
    assert_num(rep1.evaluated[1].1.clone(), 250.0);

    // Mutate Sheet1!A1 = 200 -> Sheet2!A1 = 400, Sheet3!A1 = 450!
    wb3.set(0, 0, 0, CalcValue::Number(200.0));
    let rep2 = sess.on_cells_changed(&[s1_a1], &wb3);
    assert_eq!(rep2.evaluated.len(), 2);
    assert_num(rep2.evaluated[0].1.clone(), 400.0);
    assert_num(rep2.evaluated[1].1.clone(), 450.0);
}
