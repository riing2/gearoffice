// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearODF 1.0 + GearSpreadsheet 2.0 Real-World Synthetic Regression & Performance Suite (§17).
//!
//! ZERO real resident data — 100% synthetic workload matching exact structural parameters:
//! - Sheet 1: 59 populated rows, 12 cols
//! - Sheet 2: 261 populated rows, 12 cols
//! - Sheet 3: 45,917 populated rows, ~464,700 populated cells, 1,002,659 trailing empty rows
//! - Logical grid: 1,048,576 x 16,384
//! - Plus: >2,048 repeated populated rows, >256 repeated populated cols, >64 whitespace repeats,
//!   quote-aware OpenFormula, interval splitting + Undo/Redo, and lossless ODS save!

use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use flate2::Compression;
use flate2::write::DeflateEncoder;
use gear_odf::{
    MIMETYPE_ODS, OdfCellEdit, OdfCellValue, OdfWorkbook, patch_ods_cells_lossless,
    translate_openformula_to_a1,
};
use gear_ooxml::PackageReader;

fn tmp_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("gear_odf_test_{}_{}", std::process::id(), name))
}

fn build_ods_zip(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for (name, data, compress) in entries {
        let lfh_off = out.len() as u32;
        let crc = crc32fast::hash(data);
        let (method, payload): (u16, Vec<u8>) = if *compress {
            let mut enc = DeflateEncoder::new(Vec::new(), Compression::fast());
            enc.write_all(data).unwrap();
            (8, enc.finish().unwrap())
        } else {
            (0, data.to_vec())
        };
        let nb = name.as_bytes();
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(nb);
        out.extend_from_slice(&payload);

        cd.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&method.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&crc.to_le_bytes());
        cd.extend_from_slice(&(payload.len() as u32).to_le_bytes());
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
    let cd_len = cd.len() as u32;
    out.extend_from_slice(&cd);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_len.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn manifest_xml() -> &'static str {
    r#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.2">
  <manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.spreadsheet"/>
  <manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>
  <manifest:file-entry manifest:full-path="styles.xml" manifest:media-type="text/xml"/>
</manifest:manifest>"#
}

fn styles_xml() -> &'static str {
    r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-styles xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0">
  <office:styles>
    <style:style style:name="ceBold" style:family="table-cell">
      <style:text-properties fo:font-weight="bold" style:font-name="Times New Roman" fo:font-size="12pt"/>
    </style:style>
  </office:styles>
</office:document-styles>"#
}

#[test]
fn gear_odf_real_world_45917_rows_sheet3_streaming_viewport_and_lossless_save() {
    let src = tmp_path("synthetic_45917_src.ods");
    let dst = tmp_path("synthetic_45917_saved.ods");
    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_file(&dst);

    // Build synthetic 3-sheet ODS matching exact structural shape of the reported regression:
    // Sheet 1: 59 rows x 12 cols
    // Sheet 2: 261 rows x 12 cols
    // Sheet 3: 45,917 rows x 10-11 populated cols (~464,700 cells) + 1,002,659 trailing empty rows!
    let mut xml = String::with_capacity(40 * 1024 * 1024);
    xml.push_str(r#"<?xml version="1.0" encoding="UTF-8"?><office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"><office:body><office:spreadsheet>"#);

    let write_rows = |out: &mut String, name: &str, rows: u32, cols: u32, trailing_empty: u32| {
        out.push_str(&format!(r#"<table:table table:name="{name}">"#));
        for r in 0..rows {
            out.push_str("<table:table-row>");
            // Col 0: numeric ID
            out.push_str(&format!(r#"<table:table-cell office:value-type="float" office:value="{}"><text:p>{}</text:p></table:table-cell>"#, r + 1, r + 1));
            // Col 1: leading-zero synthetic code
            out.push_str(&format!(r#"<table:table-cell table:style-name="ceBold" office:value-type="string"><text:p>00{:010}</text:p></table:table-cell>"#, r));
            // Col 2: Vietnamese Unicode synthetic label
            out.push_str(&format!(r#"<table:table-cell office:value-type="string"><text:p>Bản ghi tổng hợp số {}</text:p></table:table-cell>"#, r + 1));
            // Col 3: ISO date
            out.push_str(r#"<table:table-cell office:value-type="date" office:date-value="2026-09-03"><text:p>2026-09-03</text:p></table:table-cell>"#);
            // Remaining columns up to `cols`
            for c in 4..cols {
                out.push_str(&format!(r#"<table:table-cell office:value-type="string"><text:p>Mục_{}</text:p></table:table-cell>"#, (r + c) % 32));
            }
            // Trailing empty columns up to 16,384
            let rem_cols = 16_384 - cols;
            out.push_str(&format!(r#"<table:table-cell table:number-columns-repeated="{rem_cols}"/>"#));
            out.push_str("</table:table-row>");
        }
        if trailing_empty > 0 {
            out.push_str(&format!(r#"<table:table-row table:number-rows-repeated="{trailing_empty}"><table:table-cell table:number-columns-repeated="16384"/></table:table-row>"#));
        }
        out.push_str("</table:table>");
    };

    write_rows(&mut xml, "TongHop_S1", 59, 12, 1_048_576 - 59);
    write_rows(&mut xml, "ChiTiet_S2", 261, 12, 1_048_576 - 261);
    write_rows(&mut xml, "DuLieuLon_S3", 45_917, 11, 1_002_659);
    xml.push_str("</office:spreadsheet></office:body></office:document-content>");

    let custom_ext = b"<gearExtension version=\"1.0\">preserved-verbatim</gearExtension>";
    let zip_bytes = build_ods_zip(&[
        ("mimetype", MIMETYPE_ODS.as_bytes(), false),
        ("META-INF/manifest.xml", manifest_xml().as_bytes(), true),
        ("styles.xml", styles_xml().as_bytes(), true),
        ("customMeta/ext.xml", custom_ext, true),
        ("content.xml", xml.as_bytes(), true),
    ]);
    drop(xml);
    std::fs::write(&src, &zip_bytes).unwrap();
    let zip_size = zip_bytes.len();
    drop(zip_bytes);

    // 1. Direct native streaming open (ZERO temp XLSX, ZERO DOM!)
    let t_open = Instant::now();
    let wb = OdfWorkbook::open(&src).unwrap();
    let open_ms = t_open.elapsed().as_secs_f64() * 1000.0;

    assert_eq!(wb.sheets.len(), 3);
    assert_eq!(wb.sheets[0].store.max_populated_row, Some(58));
    assert_eq!(wb.sheets[1].store.max_populated_row, Some(260));
    assert_eq!(wb.sheets[2].store.max_populated_row, Some(45_916));
    assert_eq!(wb.sheets[2].store.logical_rows, 1_048_576);
    assert_eq!(wb.sheets[2].store.row_span_count(), 45_917); // 1,002,659 trailing empty rows = 0 allocations!
    assert_eq!(wb.sheets[2].store.populated_cell_count, 45_917 * 11);

    // 2. Virtualized viewport queries on Sheet 3: row 0..50, row 20,000..20,050, row 45,900..45,916
    let t_vp = Instant::now();
    let vp_top = wb.query_sheet_viewport(2, 0, 49, 0, 12);
    let vp_mid = wb.query_sheet_viewport(2, 20_000, 20_049, 0, 12);
    let vp_end = wb.query_sheet_viewport(2, 45_900, 45_916, 0, 12);
    let vp_ms = t_vp.elapsed().as_secs_f64() * 1000.0;

    assert_eq!(vp_top.len(), 50 * 11);
    assert_eq!(vp_mid.len(), 50 * 11);
    assert_eq!(vp_end.len(), 17 * 11);
    // Verify leading-zero text & Vietnamese Unicode at last populated row 45,916!
    let last_code = wb.sheets[2].store.get_cell(45_916, 1).unwrap().0;
    assert_eq!(last_code, OdfCellValue::Text(Arc::from("000000045916")));
    let last_vn = wb.sheets[2].store.get_cell(45_916, 2).unwrap().0;
    assert_eq!(last_vn, OdfCellValue::Text(Arc::from("Bản ghi tổng hợp số 45917")));

    // 3. Lossless targeted ODS save: edit 1 cell at Sheet 3 row 20,000 col 2 + verify everything else untouched!
    let t_save = Instant::now();
    let save_stats = patch_ods_cells_lossless(
        &src,
        &dst,
        &[OdfCellEdit {
            sheet_index: 2,
            row: 20_000,
            col: 2,
            value: OdfCellValue::Text(Arc::from("Đã chỉnh sửa an toàn dòng 20001")),
            formula: None,
        }],
    )
    .unwrap();
    let save_ms = t_save.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(save_stats.patched_cells, 1);

    // 4. Reopen saved ODS & verify:
    //    - `mimetype` is FIRST entry and UNCOMPRESSED (method == 0)!
    //    - Edited cell persisted; Sheet 1, Sheet 2, row 45,916, styles.xml, manifest, customMeta verbatim!
    let pkg_saved = PackageReader::open(&dst).unwrap();
    assert_eq!(pkg_saved.entries()[0].name, "mimetype");
    assert_eq!(pkg_saved.entries()[0].method, 0);
    assert_eq!(
        pkg_saved.read_part_bytes("customMeta/ext.xml").unwrap(),
        custom_ext
    );
    assert_eq!(
        pkg_saved.read_part_bytes("styles.xml").unwrap(),
        styles_xml().as_bytes()
    );

    let wb2 = OdfWorkbook::open(&dst).unwrap();
    assert_eq!(wb2.sheets.len(), 3);
    assert_eq!(
        wb2.sheets[2].store.get_cell(20_000, 2).unwrap().0,
        OdfCellValue::Text(Arc::from("Đã chỉnh sửa an toàn dòng 20001"))
    );
    assert_eq!(
        wb2.sheets[2].store.get_cell(45_916, 2).unwrap().0,
        OdfCellValue::Text(Arc::from("Bản ghi tổng hợp số 45917"))
    );
    assert_eq!(
        wb2.sheets[0].store.get_cell(0, 1).unwrap().0,
        OdfCellValue::Text(Arc::from("000000000000"))
    );

    println!(
        "GEARODF_1_0_BENCH_45917 | zip={}B | content_xml={}B | open={open_ms:.1}ms | 3x_viewport={vp_ms:.3}ms | lossless_save={save_ms:.1}ms | populated_cells={}",
        zip_size, wb.metrics.content_xml_bytes, wb.metrics.total_populated_cells
    );

    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_file(&dst);
}

#[test]
fn gear_odf_repeated_populated_rows_cols_whitespace_interval_split_and_openformula() {
    // 1. Quote-aware OpenFormula translation (§14)
    let (f1, exact1) = translate_openformula_to_a1(r#"of:=IF([.A1]>0;"Đạt; tốt";"Không; đạt")"#);
    assert!(exact1);
    assert_eq!(f1, r#"IF(A1>0,"Đạt; tốt","Không; đạt")"#);

    let (f2, exact2) = translate_openformula_to_a1(r#"of:=SUM(['Dữ liệu gốc'.A1:.A100])"#);
    assert!(exact2);
    assert_eq!(f2, r#"SUM('Dữ liệu gốc'!A1:A100)"#);

    // 2. Repeated populated rows (>2,048 -> 5,000), repeated populated cols (>256 -> 512),
    //    whitespace repeats (>64 -> 120) — ZERO silent truncation!
    let src = tmp_path("repeated_stress_src.ods");
    let dst = tmp_path("repeated_stress_dst.ods");
    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_file(&dst);

    let content_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0">
  <office:body><office:spreadsheet>
    <table:table table:name="RepeatedStress">
      <table:table-row table:number-rows-repeated="5000">
        <table:table-cell table:number-columns-repeated="512" office:value-type="float" office:value="42"><text:p>42</text:p></table:table-cell>
      </table:table-row>
      <table:table-row>
        <table:table-cell office:value-type="string"><text:p>A<text:s text:c="120"/>B</text:p></table:table-cell>
      </table:table-row>
    </table:table>
  </office:spreadsheet></office:body>
</office:document-content>"#;

    let zip_bytes = build_ods_zip(&[
        ("mimetype", MIMETYPE_ODS.as_bytes(), false),
        ("META-INF/manifest.xml", manifest_xml().as_bytes(), true),
        ("content.xml", content_xml.as_bytes(), true),
    ]);
    std::fs::write(&src, &zip_bytes).unwrap();

    let mut wb = OdfWorkbook::open(&src).unwrap();
    // 5,000 repeated populated rows x 512 repeated populated cols = ONLY 2 row spans in memory!
    assert_eq!(wb.sheets[0].store.row_span_count(), 2);
    assert_eq!(wb.sheets[0].store.populated_cell_count, 5000 * 512 + 1);
    assert_eq!(
        wb.sheets[0].store.get_cell(4999, 511).unwrap().0,
        OdfCellValue::Number { raw: Arc::from("42"), value: 42.0 }
    );
    // Exact 120 spaces preserved (NOT truncated to 64!)
    let ws_cell = wb.sheets[0].store.get_cell(5000, 0).unwrap().0;
    let expected_ws = format!("A{}B", " ".repeat(120));
    assert_eq!(ws_cell, OdfCellValue::Text(Arc::from(expected_ws.as_str())));

    // 3. Edit middle cell (row=2500, col=300) -> exact 3-way interval split + Undo/Redo!
    wb.sheets[0]
        .store
        .set_cell(2500, 300, OdfCellValue::Text(Arc::from("SPLIT_HIT")), None)
        .unwrap();
    assert_eq!(wb.sheets[0].store.row_span_count(), 4); // [0..2500), [2500], [2501..5000), [5000]
    assert_eq!(
        wb.sheets[0].store.get_cell(2500, 300).unwrap().0,
        OdfCellValue::Text(Arc::from("SPLIT_HIT"))
    );
    assert_eq!(
        wb.sheets[0].store.get_cell(2500, 299).unwrap().0,
        OdfCellValue::Number { raw: Arc::from("42"), value: 42.0 }
    );
    assert_eq!(
        wb.sheets[0].store.get_cell(2500, 301).unwrap().0,
        OdfCellValue::Number { raw: Arc::from("42"), value: 42.0 }
    );
    assert!(wb.sheets[0].store.undo());
    assert_eq!(
        wb.sheets[0].store.get_cell(2500, 300).unwrap().0,
        OdfCellValue::Number { raw: Arc::from("42"), value: 42.0 }
    );
    assert!(wb.sheets[0].store.redo());
    assert_eq!(
        wb.sheets[0].store.get_cell(2500, 300).unwrap().0,
        OdfCellValue::Text(Arc::from("SPLIT_HIT"))
    );

    // 4. Lossless ODS patch on compressed repeated row/col span & reopen!
    patch_ods_cells_lossless(
        &src,
        &dst,
        &[OdfCellEdit {
            sheet_index: 0,
            row: 2500,
            col: 300,
            value: OdfCellValue::Text(Arc::from("SPLIT_SAVED")),
            formula: None,
        }],
    )
    .unwrap();
    let wb2 = OdfWorkbook::open(&dst).unwrap();
    assert_eq!(
        wb2.sheets[0].store.get_cell(2500, 300).unwrap().0,
        OdfCellValue::Text(Arc::from("SPLIT_SAVED"))
    );
    assert_eq!(
        wb2.sheets[0].store.get_cell(2499, 300).unwrap().0,
        OdfCellValue::Number { raw: Arc::from("42"), value: 42.0 }
    );
    assert_eq!(
        wb2.sheets[0].store.get_cell(2501, 300).unwrap().0,
        OdfCellValue::Number { raw: Arc::from("42"), value: 42.0 }
    );
    assert_eq!(
        wb2.sheets[0].store.get_cell(2500, 511).unwrap().0,
        OdfCellValue::Number { raw: Arc::from("42"), value: 42.0 }
    );

    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_file(&dst);
}

#[test]
fn gear_odf_1_1_transactional_streaming_save_conflict_guard_out_of_range_and_bidirectional_openformula() {
    use gear_odf::{
        SourceFileStamp, patch_ods_cells_transactional, translate_a1_to_openformula,
    };
    use gear_spreadsheet::NativeWorkbookRuntime;

    // 1. Bidirectional OpenFormula round-trip (§9)
    let a1_1 = r#"IF(A1>0,"Đạt; tốt","Không; đạt")"#;
    let of_1 = translate_a1_to_openformula(a1_1);
    assert_eq!(of_1, r#"of:=IF([.A1]>0;"Đạt; tốt";"Không; đạt")"#);
    assert_eq!(translate_openformula_to_a1(&of_1).0, a1_1);

    let a1_2 = r#"SUM('Dữ liệu gốc'!$A$1:$A$100)+Sheet2!B2"#;
    let of_2 = translate_a1_to_openformula(a1_2);
    assert_eq!(of_2, r#"of:=SUM(['Dữ liệu gốc'.$A$1:.$A$100])+[Sheet2.B2]"#);
    assert_eq!(translate_openformula_to_a1(&of_2).0, "SUM('Dữ liệu gốc'!$A$1:$A$100)+Sheet2!B2");

    // 2. Build 2-sheet ODS where Sheet 0 is HIDDEN and Sheet 1 is VISIBLE (2 rows only)
    let src = tmp_path("tx_guard_src.ods");
    let dst = tmp_path("tx_guard_dst.ods");
    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_file(&dst);

    let content_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0">
  <office:body><office:spreadsheet>
    <table:table table:name="HiddenSheet" table:display="false">
      <table:table-row><table:table-cell office:value-type="string"><text:p>Secret</text:p></table:table-cell></table:table-row>
    </table:table>
    <table:table table:name="VisibleSheet">
      <table:table-row><table:table-cell office:value-type="float" office:value="10"><text:p>10</text:p></table:table-cell></table:table-row>
    </table:table>
  </office:spreadsheet></office:body>
</office:document-content>"#;

    let zip_bytes = build_ods_zip(&[
        ("mimetype", MIMETYPE_ODS.as_bytes(), false),
        ("META-INF/manifest.xml", manifest_xml().as_bytes(), true),
        ("content.xml", content_xml.as_bytes(), true),
    ]);
    std::fs::write(&src, &zip_bytes).unwrap();

    // Verify `NativeWorkbookRuntime::first_visible_sheet_index()` skips hidden Sheet 0!
    let wb = OdfWorkbook::open(&src).unwrap();
    assert_eq!(wb.first_visible_sheet_index(), 1);

    // 3. Failed mutation verification (non-existent sheet_index = 99) MUST fail BEFORE replace
    //    and leave `src` 100% byte-for-byte untouched!
    let bad_res = patch_ods_cells_transactional(
        &src,
        &src,
        &[OdfCellEdit {
            sheet_index: 99,
            row: 0,
            col: 0,
            value: OdfCellValue::Text(Arc::from("SHOULD_ABORT")),
            formula: None,
        }],
        None,
    );
    assert!(bad_res.is_err(), "Missing target sheet MUST fail mutation verification!");
    assert_eq!(std::fs::read(&src).unwrap(), zip_bytes, "Original ODS MUST remain byte-identical!");

    // 4. External source conflict check (wrong SourceFileStamp) MUST abort BEFORE replace!
    let wrong_stamp = SourceFileStamp { len: 1, modified: None };
    let conflict_res = patch_ods_cells_transactional(
        &src,
        &src,
        &[OdfCellEdit {
            sheet_index: 1,
            row: 0,
            col: 0,
            value: OdfCellValue::Text(Arc::from("CONFLICT")),
            formula: None,
        }],
        Some(wrong_stamp),
    );
    assert!(conflict_res.is_err(), "External modification conflict MUST abort!");
    assert_eq!(std::fs::read(&src).unwrap(), zip_bytes);

    // 5. Out-of-range row append (row 10,000 col 5 + formula) -> pre_replace_validated == true!
    let ok_stamp = SourceFileStamp::capture(&src).unwrap();
    let stats = patch_ods_cells_transactional(
        &src,
        &dst,
        &[OdfCellEdit {
            sheet_index: 1,
            row: 10_000,
            col: 5,
            value: OdfCellValue::Number { raw: Arc::from("20"), value: 20.0 },
            formula: Some("=A1*2".to_string()),
        }],
        Some(ok_stamp),
    )
    .unwrap();
    assert!(stats.pre_replace_validated);
    assert_eq!(stats.patched_cells, 1);

    // Reopen and verify out-of-range cell & translated OpenFormula persisted accurately!
    let wb2 = OdfWorkbook::open(&dst).unwrap();
    let (v, f, _) = wb2.sheets[1].store.get_cell(10_000, 5).unwrap();
    assert_eq!(v, OdfCellValue::Number { raw: Arc::from("20"), value: 20.0 });
    assert_eq!(f.as_deref(), Some("A1*2"));
    // Hidden Sheet 0 untouched!
    assert_eq!(
        wb2.sheets[0].store.get_cell(0, 0).unwrap().0,
        OdfCellValue::Text(Arc::from("Secret"))
    );

    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_file(&dst);
}
