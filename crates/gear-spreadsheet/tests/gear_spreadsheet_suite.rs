// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearSpreadsheet 1.0 Comprehensive P0 Data Integrity, Concurrency, Typed Cell Model,
//! Calc Boundary, Indexed Storage Benchmark, and Incremental Memory Budget Suite.

use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use flate2::Compression;
use flate2::write::DeflateEncoder;
use gear_spreadsheet::{
    CalcDataSource, CellValue, DependencyReadiness, GearSpreadsheetError, GearWorkbook,
    LoadingState, SaveMode,
};

/// Minimal valid ZIP builder (CRC32 + DEFLATE) for deterministic test fixtures.
fn build_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for (name, data) in entries {
        let lfh_off = out.len() as u32;
        let crc = crc32fast::hash(data);
        let mut enc = DeflateEncoder::new(Vec::new(), Compression::fast());
        enc.write_all(data).unwrap();
        let comp = enc.finish().unwrap();
        let nb = name.as_bytes();
        // LFH
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&8u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(comp.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(nb);
        out.extend_from_slice(&comp);
        // CD
        cd.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&8u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&crc.to_le_bytes());
        cd.extend_from_slice(&(comp.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&lfh_off.to_le_bytes());
        cd.extend_from_slice(nb);
    }
    let cd_off = out.len() as u32;
    let cd_sz = cd.len() as u32;
    out.extend_from_slice(&cd);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_sz.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn build_multi_sheet_xlsx(sheets: &[(&str, String)]) -> Vec<u8> {
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    let mut ct = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>"#,
    );
    let mut wb = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets>"#,
    );
    let mut wb_rels = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
    );

    for (i, (name, xml)) in sheets.iter().enumerate() {
        let idx = i + 1;
        ct.push_str(&format!(
            r#"<Override PartName="/xl/worksheets/sheet{idx}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#
        ));
        wb.push_str(&format!(
            r#"<sheet name="{name}" sheetId="{idx}" r:id="rId{idx}"/>"#
        ));
        wb_rels.push_str(&format!(
            r#"<Relationship Id="rId{idx}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{idx}.xml"/>"#
        ));
        entries.push((format!("xl/worksheets/sheet{idx}.xml"), xml.as_bytes().to_vec()));
    }
    ct.push_str("</Types>");
    wb.push_str("</sheets></workbook>");
    wb_rels.push_str("</Relationships>");

    let root_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;

    entries.push(("[Content_Types].xml".to_string(), ct.into_bytes()));
    entries.push(("_rels/.rels".to_string(), root_rels.as_bytes().to_vec()));
    entries.push(("xl/workbook.xml".to_string(), wb.into_bytes()));
    entries.push(("xl/_rels/workbook.xml.rels".to_string(), wb_rels.into_bytes()));

    let refs: Vec<(&str, &[u8])> = entries.iter().map(|(k, v)| (k.as_str(), v.as_slice())).collect();
    build_zip(&refs)
}

fn make_sheet_xml(rows: usize) -> String {
    let mut s = String::with_capacity(rows * 64 + 256);
    s.push_str(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#);
    for r in 1..=rows {
        s.push_str(&format!(
            r#"<row r="{r}"><c r="A{r}" t="inlineStr"><is><t>Row_{r}</t></is></c><c r="B{r}"><v>{}</v></c></row>"#,
            r * 10
        ));
    }
    s.push_str("</sheetData></worksheet>");
    s
}

fn tmp_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("gear_ss_1_0_{}_{name}", std::process::id()))
}

#[test]
fn p0_concurrent_save_never_loses_mid_save_edits_undo_redo_or_save_as() {
    let path = tmp_path("concurrent_save.xlsx");
    let copy_path = tmp_path("export_copy.xlsx");
    let save_as_path = tmp_path("save_as_rebind.xlsx");
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&copy_path);
    let _ = std::fs::remove_file(&save_as_path);

    std::fs::write(&path, build_multi_sheet_xlsx(&[("Sheet1", make_sheet_xml(10))])).unwrap();

    let wb = Arc::new(GearWorkbook::open(&path, 32 * 1024 * 1024).unwrap());
    wb.activate_sheet(0).unwrap();

    // Case 1: Edit A1 -> Start Save -> Edit B1 mid-save -> Complete Save.
    wb.edit_cell(0, 0, 0, "A1_v1").unwrap();
    let stats1 = wb
        .save_lossless_with_hook(&path, SaveMode::InPlace, || {
            wb.edit_cell(0, 0, 1, "B1_during_save").unwrap();
        })
        .unwrap();
    assert!(
        stats1.still_dirty_after_save,
        "B1 arrived during save so workbook MUST remain Dirty!"
    );
    assert!(wb.is_dirty());

    // Case 2: Edit A1 again mid-save -> Complete Save.
    let stats2 = wb
        .save_lossless_with_hook(&path, SaveMode::InPlace, || {
            wb.edit_cell(0, 0, 0, "A1_v2_during_save").unwrap();
        })
        .unwrap();
    assert!(
        stats2.still_dirty_after_save,
        "Newer edit to A1 during save MUST NOT be cleared!"
    );

    // Flush the pending A1_v2 edit.
    let stats3 = wb.save_lossless_with_mode(&path, SaveMode::InPlace).unwrap();
    assert!(!stats3.still_dirty_after_save);

    // Reopen and verify BOTH A1_v2_during_save and B1_during_save survived!
    let reopened = GearWorkbook::open(&path, 16 * 1024 * 1024).unwrap();
    reopened.activate_sheet(0).unwrap();
    assert_eq!(reopened.get_cell(0, 0, 0).unwrap().raw_value, "A1_v2_during_save");
    assert_eq!(reopened.get_cell(0, 0, 1).unwrap().raw_value, "B1_during_save");

    // Case 3: Undo during save -> must stay dirty and persist reverted value on next save!
    wb.edit_cell(0, 1, 0, "A2_temp").unwrap();
    let stats_undo = wb
        .save_lossless_with_hook(&path, SaveMode::InPlace, || {
            assert!(wb.undo().unwrap());
        })
        .unwrap();
    assert!(stats_undo.still_dirty_after_save, "Undo during save MUST keep sheet Dirty!");
    wb.save_lossless_with_mode(&path, SaveMode::InPlace).unwrap();
    let reopened2 = GearWorkbook::open(&path, 16 * 1024 * 1024).unwrap();
    reopened2.activate_sheet(0).unwrap();
    assert_eq!(reopened2.get_cell(0, 1, 0).unwrap().raw_value, "Row_2");

    // Case 4: Redo during save -> must stay dirty and persist redone value!
    wb.edit_cell(0, 2, 0, "A3_edited").unwrap();
    assert!(wb.undo().unwrap());
    let stats_redo = wb
        .save_lossless_with_hook(&path, SaveMode::InPlace, || {
            assert!(wb.redo().unwrap());
        })
        .unwrap();
    assert!(stats_redo.still_dirty_after_save, "Redo during save MUST keep sheet Dirty!");
    wb.save_lossless_with_mode(&path, SaveMode::InPlace).unwrap();
    let reopened3 = GearWorkbook::open(&path, 16 * 1024 * 1024).unwrap();
    reopened3.activate_sheet(0).unwrap();
    assert_eq!(reopened3.get_cell(0, 2, 0).unwrap().raw_value, "A3_edited");

    // Case 5: ExportCopy does NOT clear dirty state or rebind source path.
    wb.edit_cell(0, 3, 0, "A4_unsaved").unwrap();
    let stats_copy = wb.save_lossless_with_mode(&copy_path, SaveMode::ExportCopy).unwrap();
    assert!(stats_copy.still_dirty_after_save);
    assert_eq!(wb.source_path(), path);

    // Case 6: SaveAsRebind rebinds source path, subsequent InPlace saves go to new path!
    let stats_rebind = wb
        .save_lossless_with_mode(&save_as_path, SaveMode::SaveAsRebind)
        .unwrap();
    assert!(!stats_rebind.still_dirty_after_save);
    assert_eq!(wb.source_path(), save_as_path);
    wb.edit_cell(0, 4, 0, "A5_in_new_file").unwrap();
    wb.save_lossless_with_mode(&save_as_path, SaveMode::InPlace).unwrap();
    let reopened_as = GearWorkbook::open(&save_as_path, 16 * 1024 * 1024).unwrap();
    reopened_as.activate_sheet(0).unwrap();
    assert_eq!(reopened_as.get_cell(0, 4, 0).unwrap().raw_value, "A5_in_new_file");

    // Case 7: External file modification detection preserves dirty state!
    wb.edit_cell(0, 5, 0, "A6_conflict").unwrap();
    std::fs::write(&save_as_path, b"external_corruption_bytes_12345").unwrap();
    let ext_err = wb.save_lossless_with_mode(&save_as_path, SaveMode::InPlace);
    assert!(ext_err.is_err(), "External modification MUST abort save!");
    assert!(wb.is_dirty(), "Failed save MUST NOT clear dirty state!");

    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&copy_path);
    let _ = std::fs::remove_file(&save_as_path);
}

#[test]
fn p0_partial_worksheet_editing_blocks_unloaded_range_and_survives_late_chunks() {
    let path = tmp_path("partial_edit.xlsx");
    let _ = std::fs::remove_file(&path);
    // 5,000 rows => first chunk is rows 0..256, second chunk is 256..4352, third is 4352..5000.
    std::fs::write(&path, build_multi_sheet_xlsx(&[("Big", make_sheet_xml(5_000))])).unwrap();

    let wb = GearWorkbook::open(&path, 64 * 1024 * 1024).unwrap();

    // Unloaded worksheet edit MUST fail!
    assert!(matches!(
        wb.edit_cell(0, 0, 0, "nope"),
        Err(GearSpreadsheetError::SheetUnloaded(_))
    ));

    let mut tested_partial = false;
    wb.activate_sheet_with_hook(0, |chunk_idx| {
        if chunk_idx == 0 {
            tested_partial = true;
            // Chunk 0 (rows 0..256) is loaded: editing row 5 MUST succeed!
            wb.edit_cell(0, 5, 0, "EDITED_IN_PARTIAL").unwrap();
            // Row 4900 is NOT loaded yet: editing MUST be rejected with RangeNotLoaded!
            let err = wb.edit_cell(0, 4900, 0, "SHOULD_FAIL");
            assert!(
                matches!(err, Err(GearSpreadsheetError::RangeNotLoaded { row: 4900, .. })),
                "Expected RangeNotLoaded, got {err:?}"
            );
        }
    })
    .unwrap();

    assert!(tested_partial);
    // After ALL late chunks arrived, our mutation in row 5 MUST STILL WIN and have NO duplicates!
    assert_eq!(wb.get_cell(0, 5, 0).unwrap().raw_value, "EDITED_IN_PARTIAL");
    let row5_cells = wb.query_viewport_rows(0, 5, 5);
    assert_eq!(
        row5_cells.iter().filter(|c| c.col == 0).count(),
        1,
        "Must never duplicate edited cell!"
    );

    let _ = std::fs::remove_file(&path);
}

#[test]
fn typed_cell_model_preserves_leading_zeros_vietnamese_unicode_and_calc_pending_dependency() {
    let path = tmp_path("typed_cells.xlsx");
    let _ = std::fs::remove_file(&path);

    let s1 = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>001095012345</t></is></c><c r="B1" t="inlineStr"><is><t>0901234567</t></is></c><c r="C1" t="inlineStr"><is><t>Nguyễn Văn Ánh — Tờ trình</t></is></c><c r="D1" t="b"><v>1</v></c><c r="E1" t="e"><v>#DIV/0!</v></c><c r="F1"><f>Sheet2!A1*2</f><v>200</v></c></row></sheetData></worksheet>"#.to_string();
    let s2 = make_sheet_xml(5);

    std::fs::write(&path, build_multi_sheet_xlsx(&[("Sheet1", s1), ("Sheet2", s2)])).unwrap();
    let wb = GearWorkbook::open(&path, 32 * 1024 * 1024).unwrap();
    wb.activate_sheet(0).unwrap();

    // Leading zeros & Vietnamese Unicode preserved verbatim as Text (never coerced to Number!).
    assert!(matches!(wb.get_cell(0, 0, 0).unwrap().typed, CellValue::Text(ref s) if s.as_ref() == "001095012345"));
    assert!(matches!(wb.get_cell(0, 0, 1).unwrap().typed, CellValue::Text(ref s) if s.as_ref() == "0901234567"));
    assert!(matches!(wb.get_cell(0, 0, 2).unwrap().typed, CellValue::Text(ref s) if s.as_ref() == "Nguyễn Văn Ánh — Tờ trình"));
    assert!(matches!(wb.get_cell(0, 0, 3).unwrap().typed, CellValue::Boolean(true)));
    assert!(matches!(wb.get_cell(0, 0, 4).unwrap().typed, CellValue::Error(_)));
    assert!(matches!(wb.get_cell(0, 0, 5).unwrap().typed, CellValue::Formula { ref expr, .. } if expr.as_ref() == "Sheet2!A1*2"));

    // CalcDataSource boundary: Sheet2 is NOT loaded yet -> MUST return PendingDependency (NEVER fake 0!).
    let lookup = wb.lookup_cell(1, 0, 0);
    assert_eq!(lookup, Err(DependencyReadiness::PendingDependency { sheet_index: 1 }));

    // Once Sheet2 is activated, lookup succeeds!
    wb.activate_sheet(1).unwrap();
    assert!(matches!(wb.lookup_cell(1, 0, 0), Ok(CellValue::Text(ref s)) if s.as_ref() == "Row_1"));

    let _ = std::fs::remove_file(&path);
}

#[test]
fn indexed_cell_store_benchmark_and_incremental_memory_eviction() {
    let path = tmp_path("indexed_bench.xlsx");
    let _ = std::fs::remove_file(&path);

    let s1 = make_sheet_xml(100_000);
    let s2 = make_sheet_xml(50_000);
    std::fs::write(&path, build_multi_sheet_xlsx(&[("Dense100k", s1), ("Second50k", s2)])).unwrap();

    // Tight 12 MiB budget to trigger incremental eviction during streaming of Second50k!
    let wb = GearWorkbook::open(&path, 12 * 1024 * 1024).unwrap();
    let m1 = wb.activate_sheet(0).unwrap();

    // Benchmark 10,000 random cell lookups across 100,000 rows via O(log C + log K) binary search!
    let t_rand = Instant::now();
    let mut hits = 0usize;
    for i in 0..10_000u32 {
        let row = (i.wrapping_mul(7919)) % 100_000;
        if wb.get_cell(0, row, 1).is_some() {
            hits += 1;
        }
    }
    let rand_ms = t_rand.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(hits, 10_000);

    // Benchmark viewport query (50 rows at row 99,900)
    let t_vp = Instant::now();
    let vp = wb.query_viewport_rows(0, 99_900, 99_949);
    let vp_ms = t_vp.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(vp.len(), 100); // 50 rows x 2 cols

    // Activate Second50k -> Dense100k (clean) should be evicted DURING streaming!
    let m2 = wb.activate_sheet(1).unwrap();
    assert!(
        m2.evicted_sheets.iter().any(|n| n == "Dense100k"),
        "Incremental memory budget must evict clean inactive Dense100k during streaming! evicted={:?}",
        m2.evicted_sheets
    );
    assert_eq!(wb.sheet_state(0).unwrap().loading, LoadingState::Evicted);

    println!(
        "GEARSPREADSHEET_1_0_STORAGE_BENCH | Dense100k_load={:.2}ms | 10k_random_lookups={:.3}ms | viewport_50rows_at_99900={:.4}ms | evicted={:?}",
        m1.fully_loaded_ms, rand_ms, vp_ms, m2.evicted_sheets
    );

    let _ = std::fs::remove_file(&path);
}

#[test]
fn gearspreadsheet_1_1_styles_numfmt_sparse_max_row_and_batch_undo_transaction() {
    use gear_spreadsheet::{
        CellPatch, CellPatchValue, GearCommand, StyleRegistry, excel_serial_to_ymd_hms,
        format_number,
    };

    // 1. StyleRegistry + NumberFormat fidelity (0.15 -> "15%", 1900 serial 60 = Feb 29, 1900)
    let styles_xml = r###"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <numFmts count="1"><numFmt numFmtId="164" formatCode="#,##0.00 &quot;VND&quot;"/></numFmts>
  <fonts count="2">
    <font><sz val="11"/><name val="Calibri"/></font>
    <font><b/><sz val="13"/><color rgb="FF1F4E79"/><name val="Times New Roman"/></font>
  </fonts>
  <fills count="2">
    <fill><patternFill patternType="none"/></fill>
    <fill><patternFill patternType="solid"><fgColor rgb="FFFFF2CC"/></patternFill></fill>
  </fills>
  <borders count="1"><border/></borders>
  <cellXfs count="3">
    <xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>
    <xf numFmtId="9" fontId="1" fillId="1" borderId="0" applyNumberFormat="1" applyFont="1" applyFill="1"/>
    <xf numFmtId="164" fontId="0" fillId="0" borderId="0" applyNumberFormat="1"/>
  </cellXfs>
</styleSheet>"###;
    let reg = StyleRegistry::parse_from_reader(styles_xml.as_bytes()).unwrap();
    assert_eq!(reg.fonts.len(), 2);
    assert!(reg.font_for_xf(1).unwrap().bold);
    assert_eq!(reg.num_fmt_code_for_xf(1), Some("0%"));
    assert_eq!(format_number(0.15, "0%", false), "15%");
    assert_eq!(format_number(1250000.5, r###"#,##0.00 "VND""###, false), "1,250,000.50 VND");
    assert_eq!(excel_serial_to_ymd_hms(60.0, false), (1900, 2, 29, 0, 0, 0));

    // 2. Sparse worksheet (A1 and A500000 only): max_occupied_row MUST be 499_999 (NOT row_count=2!)
    let sparse_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetViews><sheetView showGridLines="1"><pane ySplit="1" xSplit="2" state="frozen"/></sheetView></sheetViews>
  <cols><col min="1" max="1" width="24.5"/></cols>
  <sheetData>
    <row r="1" ht="28"><c r="A1" t="inlineStr"><is><t>Top</t></is></c></row>
    <row r="500000"><c r="A500000" t="inlineStr"><is><t>FarBottom</t></is></c></row>
  </sheetData>
  <mergeCells count="1"><mergeCell ref="A1:C1"/></mergeCells>
</worksheet>"#
        .to_string();

    let path = tmp_path("sparse_fidelity.xlsx");
    let _ = std::fs::remove_file(&path);
    std::fs::write(&path, build_multi_sheet_xlsx(&[("Sparse", sparse_xml)])).unwrap();

    let wb = GearWorkbook::open(&path, 32 * 1024 * 1024).unwrap();
    wb.activate_sheet(0).unwrap();
    assert_eq!(wb.max_occupied_row(0), Some(499_999));
    let meta = wb.sheet_layout_meta(0).unwrap();
    assert_eq!(meta.row_height_pt(0), 28.0);
    assert_eq!(meta.col_width_chars(0), 24.5);
    assert_eq!(meta.merges.len(), 1);
    assert!(meta.covered_by_merge(0, 1).is_some());
    assert_eq!(meta.freeze_pane.unwrap().frozen_rows, 1);
    assert_eq!(meta.freeze_pane.unwrap().frozen_cols, 2);
    assert_eq!(wb.get_cell(0, 499_999, 0).unwrap().raw_value, "FarBottom");

    // 3. Atomic Batch Command Transaction: 500 edits -> ONE undo_transaction reverts ALL 500!
    let patches: Vec<CellPatch> = (0..500u32)
        .map(|i| CellPatch {
            row: i,
            col: 2,
            value: CellPatchValue::Numeric((i * 2).to_string()),
            style_override: None,
        })
        .collect();
    assert_eq!(
        wb.execute_command(GearCommand::BatchSetCells {
            sheet_index: 0,
            patches,
        })
        .unwrap(),
        500
    );
    assert_eq!(wb.get_cell(0, 499, 2).unwrap().raw_value, "998");
    assert!(wb.undo_transaction().unwrap());
    assert!(wb.get_cell(0, 499, 2).is_none());
    assert!(wb.redo_transaction().unwrap());
    assert_eq!(wb.get_cell(0, 499, 2).unwrap().raw_value, "998");

    let _ = std::fs::remove_file(&path);
}

#[test]
fn gearspreadsheet_typed_formula_cache_ooxml_serialization_roundtrip() {
    use gear_ooxml::PackageReader;
    use gear_spreadsheet::{CellPatch, CellPatchValue, FormulaCache};

    let src = tmp_path("typed_formula_src.xlsx");
    let dst = tmp_path("typed_formula_dst.xlsx");
    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_file(&dst);

    let s1 = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1"><v>10</v></c></row></sheetData></worksheet>"#.to_string();
    std::fs::write(&src, build_multi_sheet_xlsx(&[("Calc", s1)])).unwrap();

    let wb = GearWorkbook::open(&src, 16 * 1024 * 1024).unwrap();
    wb.activate_sheet(0).unwrap();

    // Patch all 6 FormulaCache variants: Number, Boolean, Error, Text, EmptyString, Missing
    let patches = [
        (0, 1, "=1+2", FormulaCache::Number("3".to_string())),
        (0, 2, "=10>5", FormulaCache::Boolean(true)),
        (0, 3, "=1/0", FormulaCache::Error("#DIV/0!".to_string())),
        (0, 4, r#"=IF(A1>0,"Đạt","Không đạt")"#, FormulaCache::Text("Đạt".to_string())),
        (0, 5, r#"=IF(A1=0,"",A1)"#, FormulaCache::EmptyString),
        (0, 6, "=UNKNOWN_FUTURE_FN(A1)", FormulaCache::Missing),
    ];
    for (r, c, f, cache) in patches {
        wb.apply_cell_patch(
            0,
            CellPatch {
                row: r,
                col: c,
                value: CellPatchValue::TypedFormula {
                    formula: f.to_string(),
                    cache,
                },
                style_override: None,
            },
        )
        .unwrap();
    }
    wb.save_lossless(&dst).unwrap();

    // 1. Inspect raw OOXML XML to prove exact `t="b"`, `t="e"`, `t="str"`, and omitted `<v>` for Missing!
    let pkg = PackageReader::open(&dst).unwrap();
    let xml = String::from_utf8(pkg.read_part_bytes("xl/worksheets/sheet1.xml").unwrap()).unwrap();
    assert!(xml.contains(r#"<c r="B1"><f>1+2</f><v>3</v></c>"#), "xml={xml}");
    assert!(xml.contains(r#"<c r="C1" t="b"><f>10&gt;5</f><v>1</v></c>"#), "xml={xml}");
    assert!(xml.contains(r#"<c r="D1" t="e"><f>1/0</f><v>#DIV/0!</v></c>"#), "xml={xml}");
    assert!(xml.contains(r#"<c r="E1" t="str"><f>IF(A1&gt;0,"Đạt","Không đạt")</f><v>Đạt</v></c>"#), "xml={xml}");
    assert!(xml.contains(r#"<c r="F1" t="str"><f>IF(A1=0,"",A1)</f><v></v></c>"#), "xml={xml}");
    assert!(xml.contains(r#"<c r="G1"><f>UNKNOWN_FUTURE_FN(A1)</f></c>"#), "Missing cache must omit <v>! xml={xml}");

    // 2. Reopen via GearWorkbook and verify every typed variant round-trips accurately!
    let wb2 = GearWorkbook::open(&dst, 16 * 1024 * 1024).unwrap();
    wb2.activate_sheet(0).unwrap();
    assert!(matches!(
        wb2.get_cell(0, 0, 2).unwrap().typed,
        CellValue::Formula { ref cached, .. } if matches!(cached.as_ref(), CellValue::Boolean(true))
    ));
    assert!(matches!(
        wb2.get_cell(0, 0, 3).unwrap().typed,
        CellValue::Formula { ref cached, .. } if matches!(cached.as_ref(), CellValue::Error(_))
    ));
    assert!(matches!(
        wb2.get_cell(0, 0, 4).unwrap().typed,
        CellValue::Formula { ref cached, .. } if matches!(cached.as_ref(), CellValue::Text(s) if s.as_ref() == "Đạt")
    ));
    assert!(matches!(
        wb2.get_cell(0, 0, 5).unwrap().typed,
        CellValue::Formula { ref cached, .. } if matches!(cached.as_ref(), CellValue::EmptyString)
    ));
    assert!(matches!(
        wb2.get_cell(0, 0, 6).unwrap().typed,
        CellValue::Formula { ref cached, .. } if matches!(cached.as_ref(), CellValue::Blank)
    ));

    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_file(&dst);
}
