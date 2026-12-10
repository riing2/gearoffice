//! Acceptance test suite for Multi-Sheet Excel Workbooks, OOXML Strict / third-party
//! package tolerance, Formula Reference Translation, Bulk Fill & Recalculation,
//! Undo/Redo, and Lossless Save/Reopen Round-trip.

use std::time::Instant;

use ibis_doc_model::{
    CellInput, CellValue, Command, Document, PutCell, Sheet, SheetCommand, SheetState,
};

fn build_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = ibis_ooxml::zip::Writer::new();
    for (name, bytes) in entries {
        w.add(name, ibis_ooxml::zip::EntryMeta::new(), bytes).unwrap();
    }
    w.finish().unwrap()
}

/// Build a valid OOXML workbook with `sheets` specified as `(name, state, cell_xml)`
/// using either Transitional or Strict OOXML relationship namespaces and optional
/// Windows backslash targets / mixed casing.
fn build_multisheet_xlsx(
    sheets: &[(&str, Option<&str>, &str)],
    strict: bool,
    use_backslashes: bool,
    mixed_case_sheet_path: bool,
    active_tab: usize,
) -> Vec<u8> {
    let rel_prefix = if strict {
        "http://purl.oclc.org/ooxml/officeDocument/relationships"
    } else {
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
    };
    let main_ns = if strict {
        "http://purl.oclc.org/ooxml/spreadsheetml/main"
    } else {
        "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
    };

    let mut overrides = String::new();
    let mut sheet_tags = String::new();
    let mut wb_rels = String::new();
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();

    for (i, (name, state, sheet_data)) in sheets.iter().enumerate() {
        let idx = i + 1;
        let rid = format!("rId{idx}");
        let part_path = if mixed_case_sheet_path {
            format!("xl/Worksheets/Sheet{idx}.xml")
        } else {
            format!("xl/worksheets/sheet{idx}.xml")
        };
        let target = if use_backslashes {
            format!("worksheets\\sheet{idx}.xml")
        } else {
            format!("worksheets/sheet{idx}.xml")
        };
        overrides.push_str(&format!(
            r#"<Override PartName="/{part_path}" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#
        ));
        let state_attr = match state {
            Some(s) => format!(r#" state="{s}""#),
            None => String::new(),
        };
        let escaped_name = name
            .replace('&', "&amp;")
            .replace('"', "&quot;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        sheet_tags.push_str(&format!(
            r#"<sheet name="{escaped_name}" sheetId="{idx}"{state_attr} r:id="{rid}"/>"#
        ));
        wb_rels.push_str(&format!(
            r#"<Relationship Id="{rid}" Type="{rel_prefix}/worksheet" Target="{target}"/>"#
        ));
        let ws_xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="{main_ns}"><sheetData>{sheet_data}</sheetData></worksheet>"#
        );
        parts.push((part_path, ws_xml.into_bytes()));
    }

    let content_types = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>{overrides}</Types>"#
    );
    let root_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rel_prefix}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
    );
    let wb_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="{main_ns}" xmlns:r="{rel_prefix}"><bookViews><workbookView activeTab="{active_tab}"/></bookViews><sheets>{sheet_tags}</sheets></workbook>"#
    );
    let wb_rels_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{wb_rels}</Relationships>"#
    );

    let mut all_entries: Vec<(String, Vec<u8>)> = vec![
        ("[Content_Types].xml".into(), content_types.into_bytes()),
        ("_rels/.rels".into(), root_rels.into_bytes()),
        ("xl/workbook.xml".into(), wb_xml.into_bytes()),
        ("xl/_rels/workbook.xml.rels".into(), wb_rels_xml.into_bytes()),
    ];
    all_entries.extend(parts);
    let refs: Vec<(&str, &[u8])> = all_entries
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_slice()))
        .collect();
    build_zip(&refs)
}

fn sheet_of(pres: &ibis_doc_model::Presentation, slide_idx: usize) -> &Sheet {
    pres.slides[slide_idx]
        .shapes
        .iter()
        .find_map(|s| match &s.kind {
            ibis_doc_model::ShapeKind::Sheet(sheet) => Some(sheet.as_ref()),
            _ => None,
        })
        .expect("slide holds a worksheet")
}

#[test]
fn multisheet_counts_1_5_20_100_open_save_reopen_lossless() {
    for count in [1usize, 5, 20, 100] {
        let owned_names: Vec<String> = (1..=count).map(|i| format!("Sheet {i}")).collect();
        let owned_rows: Vec<String> = (1..=count)
            .map(|i| format!(r#"<row r="1"><c r="A1"><v>{}</v></c></row>"#, i * 10))
            .collect();
        let specs: Vec<(&str, Option<&str>, &str)> = (0..count)
            .map(|i| (owned_names[i].as_str(), None, owned_rows[i].as_str()))
            .collect();

        let bytes = build_multisheet_xlsx(&specs, false, false, false, count / 2);
        let opened = ibis_formats::open(bytes).expect("open multi-sheet workbook");
        assert_eq!(
            opened.presentation.slides.len(),
            count,
            "all {count} visible worksheets must open"
        );
        let wb = opened.presentation.workbook.as_ref().expect("workbook metadata");
        assert_eq!(wb.sheets.len(), count);
        assert_eq!(wb.active_tab, count / 2);
        for i in 0..count {
            assert_eq!(opened.presentation.slides[i].name.as_deref(), Some(owned_names[i].as_str()));
            let cell = sheet_of(&opened.presentation, i).cell(0, 0).expect("A1 present");
            assert_eq!(cell.value, CellValue::Number((i + 1) as f64 * 10.0));
        }

        // Save & Reopen round-trip verification.
        let saved = opened
            .source
            .save(&opened.presentation, ibis_formats::SaveOptions::default())
            .expect("save xlsx");
        let reopened = ibis_formats::open(saved).expect("reopen saved xlsx");
        assert_eq!(reopened.presentation.slides.len(), count);
        for i in 0..count {
            assert_eq!(reopened.presentation.slides[i].name.as_deref(), Some(owned_names[i].as_str()));
            let cell = sheet_of(&reopened.presentation, i).cell(0, 0).expect("A1 preserved");
            assert_eq!(cell.value, CellValue::Number((i + 1) as f64 * 10.0));
        }
    }
}

#[test]
fn multisheet_preserves_hidden_very_hidden_and_vietnamese_cross_sheet_formulas() {
    let specs = vec![
        (
            "Tổng hợp",
            None,
            r#"<row r="1"><c r="A1"><f>SUM('Dữ liệu gốc'!B1:B3)</f><v>0</v></c><c r="B1"><f>'Ẩn dữ liệu'!A1*2</f><v>0</v></c></row>"#,
        ),
        (
            "Dữ liệu gốc",
            None,
            r#"<row r="1"><c r="B1"><v>100</v></c></row><row r="2"><c r="B2"><v>250</v></c></row><row r="3"><c r="B3"><v>150</v></c></row>"#,
        ),
        (
            "Ẩn dữ liệu",
            Some("hidden"),
            r#"<row r="1"><c r="A1"><v>42</v></c></row>"#,
        ),
        (
            "Hệ thống nội bộ",
            Some("veryHidden"),
            r#"<row r="1"><c r="A1"><v>999</v></c></row>"#,
        ),
        (
            "Báo cáo Q1",
            None,
            r#"<row r="1"><c r="A1"><f>'Tổng hợp'!A1+10</f><v>0</v></c></row>"#,
        ),
    ];

    let bytes = build_multisheet_xlsx(&specs, false, false, false, 0);
    let opened = ibis_formats::open(bytes).expect("open workbook with hidden sheets");
    // 3 visible tabs, 5 total sheets in workbook metadata.
    assert_eq!(opened.presentation.slides.len(), 3);
    let wb = opened.presentation.workbook.as_ref().unwrap();
    assert_eq!(wb.sheets.len(), 5);
    assert_eq!(wb.sheets[0].state, SheetState::Visible);
    assert_eq!(wb.sheets[1].state, SheetState::Visible);
    assert_eq!(wb.sheets[2].state, SheetState::Hidden);
    assert_eq!(wb.sheets[3].state, SheetState::VeryHidden);
    assert_eq!(wb.sheets[4].state, SheetState::Visible);

    // Edit 'Dữ liệu gốc'!B1 from 100 -> 200 and re-enter 'Tổng hợp'!B1 formula so both
    // visible and hidden cross-sheet dependencies are actively evaluated.
    let mut doc = Document::new(opened.presentation);
    let summary_slide_id = doc.presentation().slides[0].id;
    let data_slide_id = doc.presentation().slides[1].id;
    doc.execute(vec![
        Command::Sheet(SheetCommand::PasteCells {
            sheet: data_slide_id,
            cells: vec![PutCell {
                row: 0,
                column: 1,
                input: CellInput::Value(CellValue::Number(200.0)),
                style: None,
            }],
        }),
        Command::Sheet(SheetCommand::PasteCells {
            sheet: summary_slide_id,
            cells: vec![PutCell {
                row: 0,
                column: 1,
                input: CellInput::Formula("'Ẩn dữ liệu'!A1*2".into()),
                style: None,
            }],
        }),
    ])
    .expect("edit cross-sheet source cell");

    let summary_a1 = sheet_of(doc.presentation(), 0).cell(0, 0).unwrap();
    assert_eq!(summary_a1.formula.as_deref(), Some("SUM('Dữ liệu gốc'!B1:B3)"));
    assert_eq!(summary_a1.value, CellValue::Number(600.0), "200 + 250 + 150 = 600");

    let summary_b1 = sheet_of(doc.presentation(), 0).cell(0, 1).unwrap();
    assert_eq!(summary_b1.value, CellValue::Number(84.0), "hidden sheet 42 * 2 = 84");

    let q1_a1 = sheet_of(doc.presentation(), 2).cell(0, 0).unwrap();
    assert_eq!(q1_a1.value, CellValue::Number(610.0), "600 + 10 = 610");

    // Save & Reopen: ALL 5 sheets (including hidden + veryHidden) and formulas must remain intact.
    let saved = opened
        .source
        .save(doc.presentation(), ibis_formats::SaveOptions::default())
        .expect("save xlsx");
    let reopened = ibis_formats::open(saved).expect("reopen xlsx");
    let wb2 = reopened.presentation.workbook.as_ref().unwrap();
    assert_eq!(wb2.sheets.len(), 5);
    assert_eq!(wb2.sheets[2].state, SheetState::Hidden);
    assert_eq!(wb2.sheets[3].state, SheetState::VeryHidden);
    assert_eq!(
        sheet_of(&reopened.presentation, 0).cell(0, 0).unwrap().formula.as_deref(),
        Some("SUM('Dữ liệu gốc'!B1:B3)"),
        "formula must NEVER be flattened to a static value"
    );
    assert_eq!(
        sheet_of(&reopened.presentation, 0).cell(0, 0).unwrap().value,
        CellValue::Number(600.0)
    );
}

#[test]
fn ooxml_strict_and_third_party_backslash_case_mismatch_workbooks_open_all_sheets() {
    let specs = vec![
        ("Sheet1", None, r#"<row r="1"><c r="A1"><v>1</v></c></row>"#),
        ("Sheet2", None, r#"<row r="1"><c r="A1"><v>2</v></c></row>"#),
        ("Sheet3", None, r#"<row r="1"><c r="A1"><v>3</v></c></row>"#),
        ("Sheet4", None, r#"<row r="1"><c r="A1"><v>4</v></c></row>"#),
        ("Sheet5", None, r#"<row r="1"><c r="A1"><v>5</v></c></row>"#),
    ];

    // 1. OOXML Strict namespaces (`http://purl.oclc.org/ooxml/...`)
    let strict_bytes = build_multisheet_xlsx(&specs, true, false, false, 2);
    let strict_opened = ibis_formats::open(strict_bytes).expect("open OOXML Strict workbook");
    assert_eq!(strict_opened.presentation.slides.len(), 5);
    assert_eq!(strict_opened.presentation.workbook.as_ref().unwrap().active_tab, 2);
    assert_eq!(sheet_of(&strict_opened.presentation, 4).cell(0, 0).unwrap().value, CellValue::Number(5.0));

    // 2. Third-party Windows backslash targets + mixed-case ZIP entry paths (`xl/Worksheets/Sheet*.xml`)
    let messy_bytes = build_multisheet_xlsx(&specs, false, true, true, 1);
    let messy_opened = ibis_formats::open(messy_bytes).expect("open backslash + mixed-case workbook");
    assert_eq!(messy_opened.presentation.slides.len(), 5);
    assert_eq!(sheet_of(&messy_opened.presentation, 3).cell(0, 0).unwrap().value, CellValue::Number(4.0));
}

#[test]
fn formula_reference_translation_all_excel_cases() {
    use ibis_calc::formula::shift;

    // Relative down & right
    assert_eq!(shift("A2+B2", 1, 0), "A3+B3");
    assert_eq!(shift("A2+B2", 0, 1), "B2+C2");
    // Absolute lock
    assert_eq!(shift("$A$2+B2", 1, 0), "$A$2+B3");
    assert_eq!(shift("$A$2+B2", 5, 3), "$A$2+E7");
    // Mixed lock
    assert_eq!(shift("A$2+$B2", 1, 0), "A$2+$B3");
    assert_eq!(shift("A$2+$B2", 0, 1), "B$2+$B2");
    // Range
    assert_eq!(shift("SUM(A2:D2)", 1, 0), "SUM(A3:D3)");
    assert_eq!(shift("SUM($A$1:A2)", 3, 0), "SUM($A$1:A5)");
    // Cross-sheet Vietnamese quoted name
    assert_eq!(shift("'Dữ liệu gốc'!A2", 1, 0), "'Dữ liệu gốc'!A3");
    assert_eq!(shift("'Dữ liệu gốc'!$A$2+B2", 2, 0), "'Dữ liệu gốc'!$A$2+B4");
    // String literal must NEVER be shifted
    assert_eq!(shift(r#""A2"&A2"#, 1, 0), r#""A2"&A3"#);
    // Out-of-bounds shift up past row 1 -> #REF!
    assert_eq!(shift("A1+B2", -1, 0), "#REF!+B1");
}

#[test]
fn bulk_formula_fill_recalc_undo_redo_save_10_1k_10k_cells() {
    let mut rows_xml = String::new();
    for r in 1..=10_000u32 {
        rows_xml.push_str(&format!(
            r#"<row r="{r}"><c r="A{r}"><v>{r}</v></c><c r="B{r}"><v>{}</v></c></row>"#,
            r * 2
        ));
    }
    let specs = vec![
        ("Data", None, rows_xml.as_str()),
        ("Summary", None, r#"<row r="1"><c r="A1"><f>SUM(Data!C1:C10000)</f><v>0</v></c></row>"#),
    ];
    let bytes = build_multisheet_xlsx(&specs, false, false, false, 0);
    let opened = ibis_formats::open(bytes).expect("open 10k row workbook");
    let mut doc = Document::new(opened.presentation);
    let data_slide = doc.presentation().slides[0].id;

    // Seed C1 = A1+B1, then simulate Fill Handle down across 10,000 rows in ONE PasteCells transaction!
    let t0 = Instant::now();
    let mut fill_cells = Vec::with_capacity(10_000);
    for r in 0..10_000u32 {
        fill_cells.push(PutCell {
            row: r,
            column: 2, // Column C
            input: CellInput::Formula(ibis_calc::formula::shift("A1+B1", r as i64, 0)),
            style: None,
        });
    }
    doc.execute(vec![Command::Sheet(SheetCommand::PasteCells {
        sheet: data_slide,
        cells: fill_cells,
    })])
    .expect("fill 10,000 formula cells");
    let fill_ms = t0.elapsed().as_secs_f64() * 1000.0;
    eprintln!("10,000-row formula fill + cross-sheet recalc: {fill_ms:.1} ms");

    // Verify spot checks at row 1, row 10, row 1,000, row 10,000
    for r in [0u32, 9, 999, 9999] {
        let c = sheet_of(doc.presentation(), 0).cell(r, 2).expect("filled cell present");
        let expected_formula = format!("A{}+B{}", r + 1, r + 1);
        assert_eq!(c.formula.as_deref(), Some(expected_formula.as_str()));
        assert_eq!(c.value, CellValue::Number(((r + 1) * 3) as f64));
    }
    // Verify cross-sheet SUM on Summary!A1 = 3 * (10000 * 10001 / 2) = 150,015,000
    let total = sheet_of(doc.presentation(), 1).cell(0, 0).expect("Summary!A1");
    assert_eq!(total.value, CellValue::Number(150_015_000.0));

    // Verify 1-step atomic Undo restores empty C column & 0 total, and Redo restores all 10,000 formulas!
    let t_undo = Instant::now();
    assert!(doc.undo(), "undo 10k fill");
    eprintln!("undo 10k: {:.1} ms", t_undo.elapsed().as_secs_f64() * 1000.0);
    assert!(sheet_of(doc.presentation(), 0).cell(9999, 2).is_none());
    assert_eq!(sheet_of(doc.presentation(), 1).cell(0, 0).unwrap().value, CellValue::Number(0.0));
    let t_redo = Instant::now();
    assert!(doc.redo(), "redo 10k fill");
    eprintln!("redo 10k: {:.1} ms", t_redo.elapsed().as_secs_f64() * 1000.0);
    assert_eq!(sheet_of(doc.presentation(), 0).cell(9999, 2).unwrap().value, CellValue::Number(30_000.0));
    assert_eq!(sheet_of(doc.presentation(), 1).cell(0, 0).unwrap().value, CellValue::Number(150_015_000.0));

    // Save & Reopen: verify formulas preserved in saved XLSX!
    let t_save = Instant::now();
    let saved = opened
        .source
        .save(doc.presentation(), ibis_formats::SaveOptions::default())
        .expect("save 10k filled xlsx");
    eprintln!("save 10k: {:.1} ms", t_save.elapsed().as_secs_f64() * 1000.0);
    let t_reopen = Instant::now();
    let reopened = ibis_formats::open(saved).expect("reopen 10k filled xlsx");
    eprintln!("reopen 10k: {:.1} ms", t_reopen.elapsed().as_secs_f64() * 1000.0);
    assert_eq!(
        sheet_of(&reopened.presentation, 0).cell(9999, 2).unwrap().formula.as_deref(),
        Some("A10000+B10000")
    );
    assert_eq!(
        sheet_of(&reopened.presentation, 0).cell(9999, 2).unwrap().value,
        CellValue::Number(30_000.0)
    );
}
