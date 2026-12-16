//! GearSheet 1.2 — Mandatory P0 Regression Suite:
//! - Synthetic real XLSX with A2, A700 (>512 viewport), A50000, BM100 (>64 cols),
//!   inactive Sheet2, NFC/NFD + NBSP + multi-space, and unsaved pending edits.
//! - P0 Clear Formats preserves all values & formulas; missing `what` rejected.
//! - Range-scoped Safe Replace touches ZERO cells outside range.
//! - End-to-end Vietnamese prompt ROUTER -> VALIDATION -> DISPATCH -> POSTCONDITION (0 provider calls).
//! - 10k / 100k / 1M sparse row search benchmark on `GearWorkbook`.

use std::time::Instant;

use gear_ai_spreadsheet::{
    SheetExecutionMode, SheetRouteDecision, SheetRoutingContext, route_spreadsheet_command,
};
use gear_spreadsheet::{
    CellPatch, CellPatchValue, GearWorkbook, SearchDirection, SearchLookIn, SearchRequest,
    SearchScope,
};
use ibis_doc_model::sheet::{CellKind, CellValue, SheetCell};
use ibis_doc_service::sheet_dispatcher::SheetCommandDispatcher;
use ibis_doc_service::{Limits, Service};
use ibis_formats::Kind;
use serde_json::json;

fn make_cell(row: u32, column: u32, text: &str) -> SheetCell {
    SheetCell {
        row,
        column,
        value: CellValue::Text(text.to_string()),
        text: text.to_string(),
        kind: CellKind::Text,
        formula: None,
        style: 0,
        phonetic: None,
        runs: None,
    }
}

/// Builds a real synthetic `.xlsx` file on disk containing:
/// - `Sheet1!A2`     (row 1, col 0):  "Nguyễn Văn An"
/// - `Sheet1!A700`   (row 699, col 0): "Nguyễn Văn Bình"   (beyond 512-row UI viewport!)
/// - `Sheet1!A50000` (row 49999, col 0): "Trần Thị Mai"    (deep sparse row!)
/// - `Sheet1!BM100`  (row 99, col 64): "Lê Văn Hải"        (beyond 64-col UI viewport!)
/// - `Sheet1!C10`    (row 9, col 2):  NFD + NBSP + multi-space "Nguye\u{0302}\u{0303}n\u{00A0}  Văn   Cường"
/// - `Sheet2!B5`     (row 4, col 1):  "Phạm Văn Minh"      (inactive Sheet2!)
fn create_synthetic_search_xlsx(name: &str) -> std::path::PathBuf {
    let bytes = ibis_formats::blank_file(Kind::Workbook).expect("blank xlsx");
    let opened = ibis_formats::open(bytes).expect("open blank xlsx");
    let sheet1_name = opened.presentation.slides[0]
        .name
        .clone()
        .unwrap_or_else(|| "Sheet1".to_string());
    let doc = ibis_doc_model::Document::new(opened.presentation);
    let mut service = Service::new(&[std::env::temp_dir()], false, Limits::default());
    let doc_id = service.attach_live_document(Kind::Workbook, doc, opened.source, None);

    // Add inactive Sheet2
    service
        .call("xlsx_add_sheet", &json!({ "document_id": doc_id, "name": "Sheet2" }))
        .expect("add Sheet2");

    // Populate sparse cells directly on Presentation before saving to real XLSX
    let (mut doc, src, _, _) = service.detach_live_document(&doc_id).expect("detach");
    {
        let slides = &mut doc.presentation_mut().slides;
        // Sheet1
        let s1 = slides[0]
            .shapes
            .iter_mut()
            .find_map(|sh| match &mut sh.kind {
                ibis_doc_model::ShapeKind::Sheet(s) => Some(std::sync::Arc::make_mut(s)),
                _ => None,
            })
            .expect("Sheet1");
        if s1.styles.is_empty() {
            s1.styles.push(Default::default());
        }
        s1.cells.push(make_cell(1, 0, "Nguyễn Văn An"));          // A2
        s1.cells.push(make_cell(9, 2, "Nguye\u{0302}\u{0303}n\u{00A0}  Văn   Cường")); // C10 (NFD + NBSP + multi-space)
        s1.cells.push(make_cell(99, 64, "Lê Văn Hải"));           // BM100 (col 64 > 64-col viewport!)
        s1.cells.push(make_cell(699, 0, "Nguyễn Văn Bình"));      // A700 (row 699 > 512-row viewport!)
        s1.cells.push(make_cell(49_999, 0, "Trần Thị Mai"));      // A50000
        s1.cells.sort_unstable_by_key(|c| (c.row, c.column));

        // Sheet2 (inactive)
        let s2 = slides[1]
            .shapes
            .iter_mut()
            .find_map(|sh| match &mut sh.kind {
                ibis_doc_model::ShapeKind::Sheet(s) => Some(std::sync::Arc::make_mut(s)),
                _ => None,
            })
            .expect("Sheet2");
        if s2.styles.is_empty() {
            s2.styles.push(Default::default());
        }
        s2.cells.push(make_cell(4, 1, "Phạm Văn Minh"));          // Sheet2!B5
    }
    let doc_id = service.attach_live_document(Kind::Workbook, doc, src, None);
    let _ = sheet1_name;
    let path = std::env::temp_dir().join(name);
    let _ = std::fs::remove_file(&path);
    service
        .call(
            "app_save_document",
            &json!({ "document_id": doc_id, "path": path.to_string_lossy(), "overwrite": true }),
        )
        .expect("save synthetic xlsx");
    path
}

#[test]
fn p0_native_search_finds_a2_a700_a50000_bm100_inactive_sheet2_nfd_nbsp_and_unsaved_edits() {
    let path = create_synthetic_search_xlsx("gearsheet_1_2_search_regression.xlsx");
    let wb = GearWorkbook::open(&path, 128 * 1024 * 1024).expect("open via GearWorkbook");

    // Activate ONLY Sheet1 (Sheet2 remains INACTIVE!)
    wb.activate_sheet(0).expect("activate Sheet1");
    assert!(
        wb.sheet_lifecycle(1).map(|lc| !lc.is_materialized()).unwrap_or(true),
        "Sheet2 must start inactive before Workbook search"
    );

    // Add an UNSAVED live edit at D20 (row 19, col 3) without saving to disk!
    wb.apply_cell_patch(
        0,
        CellPatch {
            row: 19,
            col: 3,
            value: CellPatchValue::InlineString("Đỗ Thị Hoa".into()),
            style_override: None,
        },
    )
    .expect("patch unsaved edit");

    let run_search = |query: &str, scope: SearchScope, accent_insensitive: bool, fixed_range: Option<(u32, u32, u32, u32)>| {
        wb.search(&SearchRequest {
            workbook_id: "wb-test".into(),
            sheet_index: 0,
            sheet_id: "Sheet1".into(),
            revision: format!("seq-{}", wb.current_change_seq()),
            search_id: 1,
            query: query.into(),
            scope,
            fixed_range,
            look_in: SearchLookIn::Values,
            match_case: false,
            whole_cell: false,
            wildcard: true,
            direction: SearchDirection::Rows,
            accent_insensitive,
            normalize_whitespace: true,
        })
    };

    // 1. A2 (inside viewport)
    let r_a2 = run_search("Nguyễn Văn An", SearchScope::Sheet, false, None);
    assert!(r_a2.complete && r_a2.error.is_none());
    assert_eq!(r_a2.exact_total, 1);
    assert_eq!((r_a2.matches[0].row, r_a2.matches[0].column), (1, 0));

    // 2. A700 (BEYOND 512-row viewport!) — partial & full name
    let r_a700 = run_search("Bình", SearchScope::Sheet, false, None);
    assert_eq!(r_a700.exact_total, 1, "Must find A700 beyond 512-row viewport");
    assert_eq!((r_a700.matches[0].row, r_a700.matches[0].column), (699, 0));

    // 3. A50000 (deep sparse row!)
    let r_a50000 = run_search("Trần Thị Mai", SearchScope::Sheet, false, None);
    assert_eq!(r_a50000.exact_total, 1, "Must find A50000");
    assert_eq!((r_a50000.matches[0].row, r_a50000.matches[0].column), (49_999, 0));

    // 4. BM100 (col 64, BEYOND 64-col viewport!)
    let r_bm100 = run_search("Lê Văn Hải", SearchScope::Sheet, false, None);
    assert_eq!(r_bm100.exact_total, 1, "Must find BM100 beyond 64-col viewport");
    assert_eq!((r_bm100.matches[0].row, r_bm100.matches[0].column), (99, 64));

    // 5. NFC query matches NFD + NBSP + multi-space candidate at C10!
    let r_nfd = run_search("  Nguyễn Văn Cường ", SearchScope::Sheet, false, None);
    assert_eq!(r_nfd.exact_total, 1, "Must match NFD + NBSP + multi-space");
    assert_eq!((r_nfd.matches[0].row, r_nfd.matches[0].column), (9, 2));

    // 6. Unsaved live edit at D20 is found immediately!
    let r_unsaved = run_search("Đỗ Thị Hoa", SearchScope::Sheet, false, None);
    assert_eq!(r_unsaved.exact_total, 1, "Must find unsaved pending edit");
    assert_eq!((r_unsaved.matches[0].row, r_unsaved.matches[0].column), (19, 3));

    // 7. Default accent_insensitive=false MUST NOT match "Nguyen Van Binh"; true MUST match!
    let r_acc_off = run_search("Nguyen Van Binh", SearchScope::Sheet, false, None);
    assert_eq!(r_acc_off.exact_total, 0, "Default search must respect Vietnamese accents");
    let r_acc_on = run_search("Nguyen Van Binh", SearchScope::Sheet, true, None);
    assert_eq!(r_acc_on.exact_total, 1, "Accent-insensitive search must find Nguyễn Văn Bình");
    assert_eq!((r_acc_on.matches[0].row, r_acc_on.matches[0].column), (699, 0));

    // 8. Inactive Sheet2!B5 found in SearchScope::Workbook!
    let r_wb = run_search("Phạm Văn Minh", SearchScope::Workbook, false, None);
    assert_eq!(r_wb.exact_total, 1, "Must find Phạm Văn Minh on inactive Sheet2");
    assert_eq!(r_wb.matches[0].sheet_index, 1);
    assert_eq!((r_wb.matches[0].row, r_wb.matches[0].column), (4, 1));

    // 9. Selection scope pinned to fixed_range A1:A1000 finds both A2 and A700 (not A50000)
    let r_sel = run_search("Nguyễn", SearchScope::Selection, false, Some((0, 1000, 0, 0)));
    assert_eq!(r_sel.exact_total, 2, "Selection A1:A1000 must find A2 and A700");
    assert_eq!((r_sel.matches[0].row, r_sel.matches[0].column), (1, 0));
    assert_eq!((r_sel.matches[1].row, r_sel.matches[1].column), (699, 0));
    drop(wb);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn p0_clear_formats_preserves_values_and_range_replace_never_touches_outside() {
    let bytes = ibis_formats::blank_file(Kind::Workbook).expect("blank xlsx");
    let opened = ibis_formats::open(bytes).expect("open blank xlsx");
    let sheet_name = opened.presentation.slides[0]
        .name
        .clone()
        .unwrap_or_else(|| "Sheet1".to_string());
    let doc = ibis_doc_model::Document::new(opened.presentation);
    let mut service = Service::new(&[std::env::temp_dir()], false, Limits::default());
    let doc_id = service.attach_live_document(Kind::Workbook, doc, opened.source, None);

    service
        .call(
            "xlsx_set_cells",
            &json!({
                "document_id": doc_id,
                "sheet": sheet_name,
                "range": "A1:B4",
                "values": [
                    ["Ten", "Diem"],
                    ["Nguyễn Văn An", 10],
                    ["Trần Văn An", "=B2*2"],
                    ["Lê Văn An", 30]
                ]
            }),
        )
        .expect("seed");
    // Apply bold formatting on A2:B3
    service
        .call(
            "xlsx_set_format",
            &json!({ "document_id": doc_id, "sheet": sheet_name, "range": "A2:B3", "bold": true }),
        )
        .expect("bold");

    // 1. P0 Clear Formats via FULL ROUTER -> DISPATCH -> POSTCONDITION pipeline!
    let ctx = SheetRoutingContext {
        workbook_id: doc_id.clone(),
        sheet_id: Some(sheet_name.clone()),
        sheet_name: Some(sheet_name.clone()),
        revision: service.document_state(&doc_id).unwrap(),
        confirmed_selection_range: None,
        read_only: false,
        local_only: true,
    };
    let decision = route_spreadsheet_command("Xóa định dạng A2:B3", &ctx, SheetExecutionMode::Auto);
    let clear_cmd = match decision {
        SheetRouteDecision::NativePreview { command, summary_vi, .. } => {
            assert_eq!(command.args["what"], "formats", "Router MUST emit what=formats");
            assert!(summary_vi.contains("định dạng"), "Preview summary must say định dạng, not nội dung");
            command
        }
        other => panic!("Expected NativePreview for Clear Formats, got {other:?}"),
    };
    let clear_res = SheetCommandDispatcher::dispatch(&mut service, &doc_id, &clear_cmd).expect("clear formats ok");
    assert_eq!(clear_res.provider_calls, 0);
    // Verify values & formulas in A2:B3 are 100% PRESERVED!
    let after_clear = service
        .call("xlsx_get_cells", &json!({ "document_id": doc_id, "sheet": sheet_name, "range": "A2:B3" }))
        .expect("read after clear formats")
        .to_string();
    assert!(after_clear.contains("Nguyễn Văn An"), "Clear Formats MUST NOT delete cell text!");
    assert!(
        after_clear.contains("20") || after_clear.contains("B2*2"),
        "Clear Formats MUST NOT delete formula/value! got: {after_clear}"
    );

    // 2. Missing `what` in clear_cells MUST be rejected (never default to destructive contents!)
    let bad_clear = gear_ai_spreadsheet::NativeSheetCommand {
        skill_id: "spreadsheet.clear_cells".into(),
        handler_id: "spreadsheet.clear_cells".into(),
        workbook_id: doc_id.clone(),
        sheet_id: sheet_name.clone(),
        revision: service.document_state(&doc_id).unwrap(),
        read_only: false,
        args: json!({ "range": "A2:B3" }),
    };
    assert!(
        SheetCommandDispatcher::dispatch(&mut service, &doc_id, &bad_clear).is_err(),
        "Missing `what` must be rejected instead of defaulting to destructive contents"
    );

    // 3. Range-scoped Replace via FULL ROUTER -> DISPATCH: "Thay thế \"An\" thành \"Bình\" trong A2:A3"
    // A4 ("Lê Văn An") is OUTSIDE A2:A3 and MUST remain untouched!
    let ctx2 = SheetRoutingContext {
        revision: service.document_state(&doc_id).unwrap(),
        ..ctx.clone()
    };
    let rep_decision = route_spreadsheet_command(
        "Thay thế \"An\" thành \"Bình\" trong A2:A3",
        &ctx2,
        SheetExecutionMode::Auto,
    );
    let rep_cmd = match rep_decision {
        SheetRouteDecision::NativePreview { command, .. } => {
            assert_eq!(command.args["query"], "An");
            assert_eq!(command.args["replacement"], "Bình");
            assert_eq!(command.args["range"], "A2:A3");
            command
        }
        other => panic!("Expected NativePreview for Replace, got {other:?}"),
    };
    let rep_res = SheetCommandDispatcher::dispatch(&mut service, &doc_id, &rep_cmd).expect("range replace ok");
    assert_eq!(rep_res.provider_calls, 0);
    assert_eq!(rep_res.metrics["replaced"], 2);
    let after_rep = service
        .call("xlsx_get_cells", &json!({ "document_id": doc_id, "sheet": sheet_name, "range": "A2:A4" }))
        .expect("read after replace")
        .to_string();
    assert!(after_rep.contains("Nguyễn Văn Bình"), "A2 must be replaced");
    assert!(after_rep.contains("Trần Văn Bình"), "A3 must be replaced");
    assert!(after_rep.contains("Lê Văn An"), "A4 outside A2:A3 MUST remain untouched!");

    // 4. Find via FULL ROUTER -> DISPATCH ("Tìm Bình trên sheet hiện tại")
    let ctx3 = SheetRoutingContext {
        revision: service.document_state(&doc_id).unwrap(),
        ..ctx2
    };
    let find_dec = route_spreadsheet_command("Tìm Bình trên sheet hiện tại", &ctx3, SheetExecutionMode::Auto);
    let find_cmd = match find_dec {
        SheetRouteDecision::NativeReady(cmd) => {
            assert_eq!(cmd.args["query"], "Bình");
            cmd
        }
        other => panic!("Expected NativeReady for Find, got {other:?}"),
    };
    let find_res = SheetCommandDispatcher::dispatch(&mut service, &doc_id, &find_cmd).expect("find ok");
    assert_eq!(find_res.provider_calls, 0);
    assert_eq!(find_res.metrics["exact_total"], 2);
}

#[test]
fn benchmark_sparse_search_10k_100k_1m_rows() {
    let path = create_synthetic_search_xlsx("gearsheet_1_2_bench_sparse.xlsx");
    let wb = GearWorkbook::open(&path, 512 * 1024 * 1024).expect("open bench wb");
    wb.activate_sheet(0).expect("activate");

    // Seed sparse targets at 10k, 100k, and 1,000,000 (row 999_999)
    for (label, target_row) in [("10k", 9_999u32), ("100k", 99_999u32), ("1M_sparse", 999_999u32)] {
        wb.apply_cell_patch(
            0,
            CellPatch {
                row: target_row,
                col: 0,
                value: CellPatchValue::InlineString(format!("Nguyễn Văn Target_{label}")),
                style_override: None,
            },
        )
        .expect("patch sparse target");

        let t0 = Instant::now();
        let res = wb.search(&SearchRequest {
            workbook_id: "wb-bench".into(),
            sheet_index: 0,
            sheet_id: "Sheet1".into(),
            revision: format!("seq-{}", wb.current_change_seq()),
            search_id: 1,
            query: format!("Target_{label}"),
            scope: SearchScope::Sheet,
            ..Default::default()
        });
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        assert!(res.complete && res.error.is_none());
        assert_eq!(res.exact_total, 1, "Must find target at row {target_row}");
        assert_eq!(res.matches[0].row, target_row);
        println!(
            "BENCH GearSearchEngine {label} (row={}) | scanned_cells={} | matches={} | time={ms:.2} ms | api_calls=0",
            target_row + 1,
            res.scanned_cells,
            res.exact_total
        );
    }
    drop(wb);
    let _ = std::fs::remove_file(&path);
}
