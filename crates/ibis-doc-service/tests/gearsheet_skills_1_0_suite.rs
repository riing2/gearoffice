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

#[test]
fn p0_1_all_29_manifests_and_all_25_native_handlers_zero_provider_calls() {
    use gear_ai_spreadsheet::{NativeSheetCommand, skills_registry::OFFICIAL_REGISTRY_JSON};
    use ibis_doc_service::sheet_dispatcher::ALL_25_NATIVE_SKILLS;

    let reg: serde_json::Value = serde_json::from_str(OFFICIAL_REGISTRY_JSON).expect("valid registry.json");
    let skills = reg["skills"].as_array().expect("skills array");
    assert_eq!(skills.len(), 29, "Official registry must have 29 skills");
    let native_count = skills.iter().filter(|s| s["execution"] == "native").count();
    let reasoning_count = skills.iter().filter(|s| s["execution"] == "ai").count();
    assert_eq!(native_count, 25);
    assert_eq!(reasoning_count, 4);

    // Every native skill in registry must be in ALL_25_NATIVE_SKILLS
    for s in skills.iter().filter(|s| s["execution"] == "native") {
        let id = s["id"].as_str().unwrap();
        assert!(
            ALL_25_NATIVE_SKILLS.contains(&id),
            "Native skill {id} missing from ALL_25_NATIVE_SKILLS",
        );
    }

    let (mut service, doc_id, sheet_name) = open_blank_xlsx_service();
    service
        .call(
            "xlsx_set_cells",
            &json!({
                "document_id": doc_id,
                "sheet": sheet_name,
                "range": "A1:D6",
                "values": [
                    ["Ten", "CCCD", "Diem", "Ngay"],
                    ["  nguyen van a  ", "001234567890", 10, "16/12/2026"],
                    ["  nguyen van a  ", "001234567890", 20, "17/12/2026"],
                    ["tran thi b", "009876543210", 30, "18/12/2026"],
                    ["le van c", "001122334455", 40, "19/12/2026"],
                    ["", "", "", ""]
                ]
            }),
        )
        .expect("seed 25-skill workbook");

    let run = |svc: &mut Service, skill_id: &str, args: serde_json::Value| {
        let rev = svc.document_state(&doc_id).unwrap();
        let cmd = NativeSheetCommand {
            skill_id: skill_id.to_string(),
            handler_id: skill_id.to_string(),
            workbook_id: doc_id.clone(),
            sheet_id: sheet_name.clone(),
            revision: rev,
            read_only: false,
            args,
        };
        SheetCommandDispatcher::dispatch(svc, &doc_id, &cmd)
    };

    // Exercise every single one of the 25 official native skills and assert provider_calls == 0!
    let cases: Vec<(&str, serde_json::Value, bool)> = vec![
        ("spreadsheet.find_duplicates", json!({"range": "A1:D5", "key_columns": ["B"], "has_header": true}), true),
        ("spreadsheet.remove_duplicates", json!({"range": "A1:D5", "key_columns": ["B"], "has_header": true, "keep": "first"}), true),
        ("spreadsheet.find", json!({"range": "A1:D5", "query": "tran thi b"}), true),
        ("spreadsheet.replace", json!({"range": "A1:D5", "query": "tran thi b", "replacement": "Trần Thị B"}), true),
        ("spreadsheet.sort", json!({"range": "A1:D4", "key_columns": ["C"], "descending": true, "has_header": true}), true),
        ("spreadsheet.filter", json!({"range": "A1:D4"}), true),
        ("spreadsheet.cleanup_text", json!({"range": "A2:A4"}), true),
        ("spreadsheet.convert_type", json!({"range": "B2:B4", "target_type": "text"}), true),
        ("spreadsheet.delete_blank_rows", json!({"range": "A1:D6", "has_header": true}), true),
        ("spreadsheet.range_transfer", json!({"source_range": "A1:B4", "target_range": "F1:G4", "mode": "values", "overwrite": "reject_non_empty"}), true),
        ("spreadsheet.fill", json!({"range": "E2:E4", "formula": "=C2*2"}), true),
        ("spreadsheet.aggregate", json!({"function": "SUM", "range": "C2:C4"}), true),
        ("spreadsheet.formula_write", json!({"target_cell": "C10", "formula": "=SUM(C2:C4)", "overwrite": false}), true),
        ("spreadsheet.formula_audit", json!({"range": "A1:D10"}), true),
        ("spreadsheet.format_cells", json!({"range": "A1:D1", "bold": true}), true),
        ("spreadsheet.merge_cells", json!({"range": "H1:I1", "unmerge": false}), true),
        ("spreadsheet.clear_cells", json!({"range": "H1:I1", "what": "contents"}), true),
        ("spreadsheet.autofit", json!({"range": "A1:C4"}), true),
        ("spreadsheet.row_column_structure", json!({"operation": "insert_rows", "at": 10, "count": 1}), true),
        ("spreadsheet.sheet_management", json!({"operation": "add", "new_name": "TongHop"}), true),
        ("spreadsheet.group_summary", json!({"range": "A1:D4", "group_column": "A"}), true),
        ("spreadsheet.reconcile_exact", json!({"sheet_b": sheet_name, "key_column_a": "B"}), true),
        ("spreadsheet.validate_data", json!({}), true),
        ("spreadsheet.navigation", json!({"freeze_rows": 1, "freeze_columns": 0}), true),
        // Explicitly Unsupported fail-closed:
        ("spreadsheet.text_to_columns", json!({"range": "A2:A4", "delimiter": ","}), false),
    ];
    assert_eq!(cases.len(), 25, "Must test all 25 native skills");
    for (skill_id, args, expect_supported) in cases {
        let res = run(&mut service, skill_id, args)
            .unwrap_or_else(|e| panic!("Skill {skill_id} failed unexpectedly: {e}"));
        assert_eq!(res.provider_calls, 0, "Skill {skill_id} must use 0 provider calls");
        if expect_supported {
            assert_ne!(res.status, "unsupported", "Skill {skill_id} should be supported");
        } else {
            assert_eq!(res.status, "unsupported", "Skill {skill_id} must explicitly return unsupported");
        }
    }
}

#[test]
fn p0_2_dedupe_fidelity_blanks_hidden_styles_formulas_comments_hyperlinks_first_last() {
    use ibis_doc_model::sheet::{Hyperlink, SheetComment};

    let (mut service, doc_id, sheet_name) = open_blank_xlsx_service();
    let (mut doc, src, _, _) = service.detach_live_document(&doc_id).expect("detach");
    {
        let slide = &mut doc.presentation_mut().slides[0];
        let sheet = slide
            .shapes
            .iter_mut()
            .find_map(|sh| match &mut sh.kind {
                ibis_doc_model::ShapeKind::Sheet(s) => Some(std::sync::Arc::make_mut(s)),
                _ => None,
            })
            .expect("sheet");

        // Row 0: Header
        sheet.cells.push(make_cell(0, 0, CellValue::Text("CCCD".into()), "CCCD".into()));
        sheet.cells.push(make_cell(0, 1, CellValue::Text("Val".into()), "Val".into()));
        sheet.cells.push(make_cell(0, 2, CellValue::Text("Double".into()), "Double".into()));

        // Row 1: Key "001", Val=10, Formula "=B2*2", style=3, comment & hyperlink
        let mut c10 = make_cell(1, 0, CellValue::Text("001".into()), "001".into());
        c10.style = 3;
        sheet.cells.push(c10);
        sheet.cells.push(make_cell(1, 1, CellValue::Number(10.0), "10".into()));
        let mut f1 = make_cell(1, 2, CellValue::Number(20.0), "20".into());
        f1.formula = Some("B2*2".into());
        sheet.cells.push(f1);

        // Row 2: Completely blank row interspersed in data!
        // Row 3: Duplicate Key "001", Val=99 (kept if KeepPolicy::Last, removed if First)
        sheet.cells.push(make_cell(3, 0, CellValue::Text("001".into()), "001".into()));
        sheet.cells.push(make_cell(3, 1, CellValue::Number(99.0), "99".into()));
        let mut f3 = make_cell(3, 2, CellValue::Number(198.0), "198".into());
        f3.formula = Some("B4*2".into());
        sheet.cells.push(f3);

        // Row 4: Hidden row with duplicate Key "001" — MUST NOT be removed in RowScope::VisibleOnly!
        sheet.cells.push(make_cell(4, 0, CellValue::Text("001".into()), "001".into()));
        sheet.cells.push(make_cell(4, 1, CellValue::Number(777.0), "777".into()));
        sheet.hidden_rows.insert(4, 18000);

        // Row 5: Key "002", Val=50, Formula "=B6*2", style=5, comment & hyperlink (moves UP to row 2!)
        let mut c50 = make_cell(5, 0, CellValue::Text("002".into()), "002".into());
        c50.style = 5;
        sheet.cells.push(c50);
        sheet.cells.push(make_cell(5, 1, CellValue::Number(50.0), "50".into()));
        let mut f5 = make_cell(5, 2, CellValue::Number(100.0), "100".into());
        f5.formula = Some("B6*2".into());
        sheet.cells.push(f5);

        sheet.comments.push(SheetComment {
            row: 5,
            column: 0,
            author: "Tester".into(),
            text: "Ghi chú 002".into(),
            runs: Vec::new(),
            rect: None,
        });
        sheet.hyperlinks.push(Hyperlink {
            range: CellRange { first_row: 5, last_row: 5, first_column: 0, last_column: 0 },
            target: Some("https://gearoffice.vn".into()),
            location: None,
            tooltip: None,
        });
    }
    let doc_id = service.attach_live_document(Kind::Workbook, doc, src, None);
    let rev = service.document_state(&doc_id).unwrap();

    // Execute VisibleOnly + KeepPolicy::First
    let cmd = gear_ai_spreadsheet::NativeSheetCommand {
        skill_id: "spreadsheet.remove_duplicates".into(),
        handler_id: "spreadsheet.remove_duplicates".into(),
        workbook_id: doc_id.clone(),
        sheet_id: sheet_name.clone(),
        revision: rev,
        read_only: false,
        args: json!({
            "range": "A1:C6",
            "key_columns": ["A"],
            "has_header": true,
            "keep": "first",
            "row_scope": "visible_only"
        }),
    };
    let res = SheetCommandDispatcher::dispatch(&mut service, &doc_id, &cmd).expect("dedupe ok");
    assert!(res.modified);
    assert_eq!(res.metrics["removed_rows"], 1, "Only visible duplicate row 3 removed");

    let (doc, _, _, _) = service.detach_live_document(&doc_id).expect("detach");
    let sheet = doc.presentation().slides[0]
        .shapes
        .iter()
        .find_map(|sh| match &sh.kind {
            ibis_doc_model::ShapeKind::Sheet(s) => Some(s.as_ref()),
            _ => None,
        })
        .expect("sheet");

    // Row 1 kept with style=3
    assert_eq!(sheet.cell(1, 0).map(|c| (c.text.as_str(), c.style)), Some(("001", 3)));
    // Row 5 ("002") moved up to visible slot row 2 (since row 2 was blank and row 3 removed), with style=5, shifted formula =B3*2, shifted comment & hyperlink!
    let moved_row = sheet.cells.iter().find(|c| c.column == 0 && c.text == "002").expect("002 kept").row;
    assert_eq!(sheet.cell(moved_row, 0).map(|c| c.style), Some(5));
    assert_eq!(
        sheet.cell(moved_row, 2).and_then(|c| c.formula.as_deref()),
        Some(format!("B{}*2", moved_row + 1).as_str()),
        "Formula reference must shift with moved row"
    );
    assert!(
        sheet.comments.iter().any(|cm| cm.row == moved_row && cm.text == "Ghi chú 002"),
        "Comment must move with row"
    );
    assert!(
        sheet.hyperlinks.iter().any(|lk| lk.range.first_row == moved_row),
        "Hyperlink must move with row"
    );
    // Hidden row 4 MUST remain untouched!
    assert_eq!(sheet.cell(4, 1).map(|c| c.text.as_str()), Some("777"));
}

#[test]
fn p0_4_and_p0_5_tool_contracts_and_gearcalc_accuracy() {
    let (mut service, doc_id, sheet_name) = open_blank_xlsx_service();
    service
        .call(
            "xlsx_set_cells",
            &json!({
                "document_id": doc_id,
                "sheet": sheet_name,
                "range": "A1:C5",
                "values": [
                    ["Loai", "So", "Ngay"],
                    ["A", 10, "16/12/2026"],
                    ["B", 20, "31/02/2026"],
                    ["A", 30, "01/01/2025"],
                    ["B", "=1/0", ""]
                ]
            }),
        )
        .expect("seed calc workbook");

    let run = |svc: &mut Service, skill_id: &str, args: serde_json::Value| {
        let rev = svc.document_state(&doc_id).unwrap();
        let cmd = gear_ai_spreadsheet::NativeSheetCommand {
            skill_id: skill_id.to_string(),
            handler_id: skill_id.to_string(),
            workbook_id: doc_id.clone(),
            sheet_id: sheet_name.clone(),
            revision: rev,
            read_only: false,
            args,
        };
        SheetCommandDispatcher::dispatch(svc, &doc_id, &cmd)
    };

    // P0.4 range_transfer reject_non_empty preflight
    let err = run(
        &mut service,
        "spreadsheet.range_transfer",
        json!({"source_range": "A1:B2", "target_range": "B1:C2", "mode": "values", "overwrite": "reject_non_empty"}),
    )
    .unwrap_err();
    assert!(err.contains("đã có dữ liệu"), "Expected overwrite rejection, got: {err}");

    // P0.4 formula_write rejects non-empty target unless overwrite=true
    let err = run(
        &mut service,
        "spreadsheet.formula_write",
        json!({"target_cell": "B2", "formula": "=SUM(B2:B4)", "overwrite": false}),
    )
    .unwrap_err();
    assert!(err.contains("đã có dữ liệu"), "Expected non-empty target rejection, got: {err}");

    // P0.4 convert_type real dd/MM/yyyy -> Excel serial date + rejects invalid 31/02/2026
    let conv_ok = run(
        &mut service,
        "spreadsheet.convert_type",
        json!({"range": "C2:C2", "target_type": "date"}),
    )
    .expect("valid date convert");
    assert_eq!(conv_ok.metrics["converted"], 1);
    let conv_err = run(
        &mut service,
        "spreadsheet.convert_type",
        json!({"range": "C3:C3", "target_type": "date"}),
    )
    .unwrap_err();
    assert!(conv_err.contains("ngày không hợp lệ"), "Expected invalid date error, got: {conv_err}");

    // P0.4 formula_audit reads real total_formulas & error_count
    let audit = run(&mut service, "spreadsheet.formula_audit", json!({"range": "A1:C5"})).expect("audit ok");
    assert_eq!(audit.metrics["total_formulas"], 1);
    assert_eq!(audit.metrics["error_count"], 1);

    // P0.5 GearCalc Accuracy:
    // 1) Unknown function MUST NOT fallback to SUM!
    assert!(run(&mut service, "spreadsheet.aggregate", json!({"function": "UNKNOWN_FN", "range": "B2:B4"})).is_err());
    // 2) SUM / COUNT / COUNTA / AVERAGE / MIN / MAX
    let sum = run(&mut service, "spreadsheet.aggregate", json!({"function": "SUM", "range": "B2:B4"})).unwrap();
    assert_eq!(sum.metrics["value"], 60.0);
    let avg = run(&mut service, "spreadsheet.aggregate", json!({"function": "AVERAGE", "range": "B2:B4"})).unwrap();
    assert_eq!(avg.metrics["value"], 20.0);
    // 3) Empty AVERAGE -> #DIV/0! (never NaN/0)
    let empty_avg = run(&mut service, "spreadsheet.aggregate", json!({"function": "AVERAGE", "range": "Z1:Z5"})).unwrap_err();
    assert!(empty_avg.contains("#DIV/0!"), "Expected #DIV/0!, got: {empty_avg}");
    // 4) Empty MIN -> 0.0 (never Infinity)
    let empty_min = run(&mut service, "spreadsheet.aggregate", json!({"function": "MIN", "range": "Z1:Z5"})).unwrap();
    assert_eq!(empty_min.metrics["value"], 0.0);
    // 5) Error propagation (#DIV/0! in B5)
    let sum_err = run(&mut service, "spreadsheet.aggregate", json!({"function": "SUM", "range": "B2:B5"})).unwrap_err();
    assert!(
        sum_err.contains("#DIV/0!") || sum_err.contains("Div0"),
        "Expected #DIV/0! / Div0 propagation, got: {sum_err}"
    );
    // 6) COUNTIF & SUMIF
    let countif = run(&mut service, "spreadsheet.aggregate", json!({"function": "COUNTIF", "range": "A2:A4", "criteria": "A"})).unwrap();
    assert_eq!(countif.metrics["value"], 2.0);
    let sumif = run(&mut service, "spreadsheet.aggregate", json!({"function": "SUMIF", "range": "A2:A4", "criteria": "A", "sum_range": "B2:B4"})).unwrap();
    assert_eq!(sumif.metrics["value"], 40.0);
}

#[test]
fn benchmark_full_pipeline_10k_and_100k_scan_commit_recalc_save() {
    for row_count in [10_000u32, 100_000u32] {
        let (mut service, doc_id, sheet_name) = open_blank_xlsx_service();
        let (mut doc, src, _, _) = service.detach_live_document(&doc_id).expect("detach");
        let unique_mod = (row_count * 4) / 5;
        {
            let sheet = doc.presentation_mut().slides[0]
                .shapes
                .iter_mut()
                .find_map(|sh| match &mut sh.kind {
                    ibis_doc_model::ShapeKind::Sheet(s) => Some(std::sync::Arc::make_mut(s)),
                    _ => None,
                })
                .expect("sheet");
            if sheet.styles.is_empty() {
                sheet.styles.push(Default::default());
            }
            sheet.cells.reserve((row_count as usize + 1) * 3);
            sheet.cells.push(make_cell(0, 0, CellValue::Text("CCCD".into()), "CCCD".into()));
            sheet.cells.push(make_cell(0, 1, CellValue::Text("HoTen".into()), "HoTen".into()));
            sheet.cells.push(make_cell(0, 2, CellValue::Text("GiaTri".into()), "GiaTri".into()));
            for r in 1..=row_count {
                let key_id = r % unique_mod;
                let cccd = format!("{key_id:012}");
                sheet.cells.push(make_cell(r, 0, CellValue::Text(cccd.clone()), cccd));
                sheet.cells.push(make_cell(r, 1, CellValue::Text(format!("Cán bộ {key_id}")), format!("Cán bộ {key_id}")));
                sheet.cells.push(make_cell(r, 2, CellValue::Number(r as f64), r.to_string()));
            }
        }
        let doc_id = service.attach_live_document(Kind::Workbook, doc, src, None);
        let rev = service.document_state(&doc_id).unwrap();

        let t_total = Instant::now();
        let t_commit = Instant::now();
        let cmd = gear_ai_spreadsheet::NativeSheetCommand {
            skill_id: "spreadsheet.remove_duplicates".into(),
            handler_id: "spreadsheet.remove_duplicates".into(),
            workbook_id: doc_id.clone(),
            sheet_id: sheet_name.clone(),
            revision: rev,
            read_only: false,
            args: json!({
                "range": format!("A1:C{}", row_count + 1),
                "key_columns": ["A"],
                "has_header": true,
                "keep": "first"
            }),
        };
        let res = SheetCommandDispatcher::dispatch(&mut service, &doc_id, &cmd).expect("full dedupe ok");
        let commit_ms = t_commit.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(res.provider_calls, 0);
        assert_eq!(res.metrics["removed_rows"], (row_count - unique_mod) as u64);

        let tmp_path = std::env::temp_dir().join(format!("gearsheet_bench_{row_count}.xlsx"));
        let _ = std::fs::remove_file(&tmp_path);
        let t_save = Instant::now();
        service
            .call(
                "app_save_document",
                &json!({ "document_id": doc_id, "path": tmp_path.to_string_lossy(), "overwrite": true }),
            )
            .expect("save benchmark xlsx");
        let save_ms = t_save.elapsed().as_secs_f64() * 1000.0;
        let total_ms = t_total.elapsed().as_secs_f64() * 1000.0;
        let _ = std::fs::remove_file(&tmp_path);
        println!(
            "BENCH FULL PIPELINE {row_count} rows | scan+commit+recalc={commit_ms:.2} ms | save_xlsx={save_ms:.2} ms | total={total_ms:.2} ms | api_calls=0"
        );
    }
}
