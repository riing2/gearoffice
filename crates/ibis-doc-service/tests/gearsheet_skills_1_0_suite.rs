//! GearSheet Skills 1.0 — Mandatory P0 Verification Suite & 10k/100k Real Benchmarks.

use std::time::Instant;

use gear_ai_spreadsheet::{
    ComparisonMode, KeepPolicy, RowScope, SheetExecutionMode, SheetRouteDecision,
    SheetRoutingContext, route_spreadsheet_command,
};
use ibis_doc_model::sheet::{CellKind, CellRange, CellValue, Sheet, SheetCell, SheetProtection};
use ibis_doc_service::sheet_dispatcher::{
    DedupeSpec, SheetCommandDispatcher, apply_dedupe_plan, scan_duplicates,
};
use ibis_doc_service::{Limits, Service};
use ibis_formats::Kind;
use serde_json::json;

fn make_cell(row: u32, column: u32, value: CellValue, text: String) -> SheetCell {
    SheetCell {
        row,
        column,
        value,
        text,
        kind: CellKind::Text,
        formula: None,
        style: 0,
        phonetic: None,
        runs: None,
    }
}

fn open_blank_xlsx_service() -> (Service, String, String) {
    let bytes = ibis_formats::blank_file(Kind::Workbook).expect("blank xlsx");
    let opened = ibis_formats::open(bytes).expect("open blank xlsx");
    let sheet_name = opened.presentation.slides[0]
        .name
        .clone()
        .unwrap_or_else(|| format!("sheet-{}", opened.presentation.slides[0].id.0));
    let doc = ibis_doc_model::Document::new(opened.presentation);
    let mut service = Service::new(&[std::env::temp_dir()], false, Limits::default());
    let doc_id = service.attach_live_document(Kind::Workbook, doc, opened.source, None);
    (service, doc_id, sheet_name)
}

#[test]
fn p0_remove_duplicates_preserves_leading_zeros_outside_cols_undo_and_xlsx_reopen() {
    let (mut service, doc_id, sheet_name) = open_blank_xlsx_service();

    // Populate A1:E6 (E is OUTSIDE dedupe range A1:D6 and must stay untouched!)
    let values = json!([
        ["HoTen", "CCCD", "SoTien", "GhiChu", "OutsideCol"],
        ["Nguyễn Văn A", "001234567890", 100, "G1", "OUT1"],
        ["Nguyễn Văn A", "001234567890", 100, "G2", "OUT2"],
        ["Nguyễn Văn A", "001234567891", 200, "G3", "OUT3"],
        ["Trần Thị B", "009999999999", 300, "G4", "OUT4"],
        ["Trần Thị B", "009999999999", 300, "G5", "OUT5"]
    ]);
    service
        .call(
            "xlsx_set_cells",
            &json!({ "document_id": doc_id, "sheet": sheet_name, "range": "A1:E6", "values": values }),
        )
        .expect("seed cells");

    let rev = service.document_state(&doc_id).unwrap();
    let ctx = SheetRoutingContext {
        workbook_id: doc_id.clone(),
        sheet_id: Some(sheet_name.clone()),
        sheet_name: Some(sheet_name.clone()),
        revision: rev.clone(),
        confirmed_selection_range: None,
        read_only: false,
        local_only: true,
    };

    // Route Vietnamese prompt -> NativePreview -> dispatch -> 0 API calls!
    let decision = route_spreadsheet_command(
        "Xóa trùng theo cột B trong A1:D6 có tiêu đề, giữ đầu tiên",
        &ctx,
        SheetExecutionMode::Auto,
    );
    let cmd = match decision {
        SheetRouteDecision::NativePreview { command, .. } => command,
        other => panic!("expected NativePreview, got {other:?}"),
    };

    let res = SheetCommandDispatcher::dispatch(&mut service, &doc_id, &cmd).expect("dedupe ok");
    assert_eq!(res.provider_calls, 0);
    assert!(res.modified);
    assert_eq!(res.metrics["removed_rows"], 2);
    assert_eq!(res.metrics["remaining_rows"], 3);
    assert!(res.summary_vi.contains("Đã loại bỏ 2 dòng trùng, còn 3 bản ghi"));

    // Verify leading-zero CCCDs, distinct CCCD for same name, and untouched outside column E!
    let read_res = service
        .call("xlsx_get_cells", &json!({ "document_id": doc_id, "sheet": sheet_name, "range": "A1:E6" }))
        .expect("read after dedupe");
    let text = read_res.to_string();
    assert!(text.contains("001234567890"), "Leading zero CCCD 1 preserved");
    assert!(text.contains("001234567891"), "Distinct CCCD for same name preserved");
    assert!(text.contains("009999999999"), "Leading zero CCCD 3 preserved");
    assert!(text.contains("OUT5"), "Outside column E must stay untouched");

    // Re-running on clean data -> NoChange (0 mutations, 0 errors, 0 API calls)!
    let mut cmd_again = cmd.clone();
    cmd_again.revision = service.document_state(&doc_id).unwrap();
    let res2 = SheetCommandDispatcher::dispatch(&mut service, &doc_id, &cmd_again).expect("no-change ok");
    assert_eq!(res2.status, "no_change");
    assert!(!res2.modified);
    assert_eq!(res2.provider_calls, 0);

    // 1-step Undo + Redo on the authoritative Document, then Save -> Reopen XLSX roundtrip!
    let (mut doc, src, _, _) = service.detach_live_document(&doc_id).expect("detach live doc");
    assert!(doc.undo(), "single-step undo must restore original rows");
    assert!(doc.redo(), "single-step redo must re-apply dedupe");
    let doc_id = service.attach_live_document(Kind::Workbook, doc, src, None);

    // Save -> Reopen roundtrip preserves deduplicated data & leading zeros!
    let tmp_path = std::env::temp_dir().join("gearsheet_skills_dedupe_roundtrip.xlsx");
    let _ = std::fs::remove_file(&tmp_path);
    service
        .call(
            "app_save_document",
            &json!({ "document_id": doc_id, "path": tmp_path.to_string_lossy(), "overwrite": true }),
        )
        .expect("save xlsx");
    let saved_bytes = std::fs::read(&tmp_path).expect("read saved xlsx");
    let _ = std::fs::remove_file(&tmp_path);
    let reopened = ibis_formats::open(saved_bytes).expect("reopen saved xlsx");
    let reopened_sheet = reopened.presentation.slides[0]
        .shapes
        .iter()
        .find_map(|sh| match &sh.kind {
            ibis_doc_model::ShapeKind::Sheet(s) => Some(s),
            _ => None,
        })
        .expect("reopened sheet");
    assert_eq!(
        reopened_sheet.cell(1, 1).map(|c| c.text.as_str()),
        Some("001234567890")
    );
    assert_eq!(
        reopened_sheet.cell(2, 1).map(|c| c.text.as_str()),
        Some("001234567891")
    );
    assert_eq!(
        reopened_sheet.cell(3, 1).map(|c| c.text.as_str()),
        Some("009999999999")
    );
}

#[test]
fn p0_remove_duplicates_blocks_protected_sheet_merged_cells_and_stale_revision() {
    let mut sheet = Sheet::default();
    sheet.cells.push(make_cell(0, 0, CellValue::Text("Key".into()), "Key".into()));
    sheet.cells.push(make_cell(1, 0, CellValue::Text("A".into()), "A".into()));
    sheet.cells.push(make_cell(2, 0, CellValue::Text("A".into()), "A".into()));

    let spec = DedupeSpec {
        workbook_id: "wb-1".into(),
        sheet_id: "SheetA".into(),
        revision: "rev-old".into(),
        range_a1: "A1:A3".into(),
        range: CellRange { first_row: 0, last_row: 2, first_column: 0, last_column: 0 },
        key_columns: vec![0],
        has_header: true,
        keep_policy: KeepPolicy::First,
        comparison_mode: ComparisonMode::ExcelCompatible,
        row_scope: RowScope::All,
    };

    // 1. Protected sheet rejected
    sheet.protection = Some(SheetProtection::default());
    assert!(scan_duplicates(&sheet, &spec, true).is_err());
    sheet.protection = None;

    // 2. Overlapping merged cell rejected
    sheet.merges.push(CellRange { first_row: 1, last_row: 2, first_column: 0, last_column: 0 });
    assert!(scan_duplicates(&sheet, &spec, true).is_err());
    sheet.merges.clear();

    // 3. Stale revision rejected before commit
    let plan = scan_duplicates(&sheet, &spec, true).expect("valid scan");
    let (mut service, doc_id, _) = open_blank_xlsx_service();
    let err = apply_dedupe_plan(&mut service, &doc_id, &plan).unwrap_err();
    assert!(err.contains("revision"), "Expected stale revision error, got: {err}");
}

#[test]
fn benchmark_10k_and_100k_rows_native_dedupe_scan() {
    for row_count in [10_000u32, 100_000u32] {
        let mut sheet = Sheet::default();
        sheet.cells.reserve((row_count as usize + 1) * 3);
        sheet.cells.push(make_cell(0, 0, CellValue::Text("CCCD".into()), "CCCD".into()));
        sheet.cells.push(make_cell(0, 1, CellValue::Text("HoTen".into()), "HoTen".into()));
        sheet.cells.push(make_cell(0, 2, CellValue::Text("GiaTri".into()), "GiaTri".into()));
        let unique_mod = (row_count * 4) / 5; // 20% duplicates
        for r in 1..=row_count {
            let key_id = r % unique_mod;
            let cccd = format!("{key_id:012}");
            sheet.cells.push(make_cell(r, 0, CellValue::Text(cccd.clone()), cccd));
            sheet.cells.push(make_cell(r, 1, CellValue::Text(format!("Cán bộ {key_id}")), format!("Cán bộ {key_id}")));
            sheet.cells.push(make_cell(r, 2, CellValue::Number(r as f64), r.to_string()));
        }
        let spec = DedupeSpec {
            workbook_id: "wb-bench".into(),
            sheet_id: "Bench".into(),
            revision: "rev-0".into(),
            range_a1: format!("A1:C{}", row_count + 1),
            range: CellRange { first_row: 0, last_row: row_count, first_column: 0, last_column: 2 },
            key_columns: vec![0],
            has_header: true,
            keep_policy: KeepPolicy::First,
            comparison_mode: ComparisonMode::ExcelCompatible,
            row_scope: RowScope::All,
        };
        let mut times_ms = Vec::new();
        let mut last_dups = 0usize;
        for _ in 0..5 {
            let t0 = Instant::now();
            let res = scan_duplicates(&sheet, &spec, true).expect("scan ok");
            times_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
            last_dups = res.duplicate_rows.len();
        }
        times_ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let p50 = times_ms[times_ms.len() / 2];
        let p95 = *times_ms.last().unwrap();
        assert_eq!(last_dups, (row_count - unique_mod) as usize);
        println!("BENCH scan_duplicates {row_count} rows | duplicates={last_dups} | p50={p50:.2} ms | p95={p95:.2} ms | api_calls=0");
    }
}
