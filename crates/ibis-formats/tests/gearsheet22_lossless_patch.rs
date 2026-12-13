// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice contributors.
//! GearSheet 2.2 — Lossless Worksheet Patch, True Streaming, and Cell-Type Preservation Suite.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use ibis_formats::{
    CellPatch, CellPatchValue, LazyWorkbookStore, LoadingState, WorksheetChangeSet,
    audit_package_roundtrip, patch_worksheet_xml_streaming,
};

struct TempFileGuard(PathBuf);
impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn write_zip(path: &Path, entries: &[(&str, Vec<u8>)]) {
    let mut w = BufWriter::new(File::create(path).unwrap());
    let mut cd = Vec::new();
    let mut offset = 0u32;
    for (name, raw) in entries {
        let crc = crc32(raw);
        let comp = miniz_oxide::deflate::compress_to_vec(raw, 6);
        let nb = name.as_bytes();
        w.write_all(&0x0403_4b50u32.to_le_bytes()).unwrap();
        w.write_all(&20u16.to_le_bytes()).unwrap();
        w.write_all(&0u16.to_le_bytes()).unwrap();
        w.write_all(&8u16.to_le_bytes()).unwrap();
        w.write_all(&0u32.to_le_bytes()).unwrap();
        w.write_all(&crc.to_le_bytes()).unwrap();
        w.write_all(&(comp.len() as u32).to_le_bytes()).unwrap();
        w.write_all(&(raw.len() as u32).to_le_bytes()).unwrap();
        w.write_all(&(nb.len() as u16).to_le_bytes()).unwrap();
        w.write_all(&0u16.to_le_bytes()).unwrap();
        w.write_all(nb).unwrap();
        w.write_all(&comp).unwrap();
        cd.push((name.to_string(), crc, comp.len() as u32, raw.len() as u32, offset));
        offset += 30 + nb.len() as u32 + comp.len() as u32;
    }
    let cd_start = offset;
    let mut cd_size = 0u32;
    for (name, crc, c, u, off) in &cd {
        let nb = name.as_bytes();
        w.write_all(&0x0201_4b50u32.to_le_bytes()).unwrap();
        w.write_all(&20u16.to_le_bytes()).unwrap();
        w.write_all(&20u16.to_le_bytes()).unwrap();
        w.write_all(&0u16.to_le_bytes()).unwrap();
        w.write_all(&8u16.to_le_bytes()).unwrap();
        w.write_all(&0u32.to_le_bytes()).unwrap();
        w.write_all(&crc.to_le_bytes()).unwrap();
        w.write_all(&c.to_le_bytes()).unwrap();
        w.write_all(&u.to_le_bytes()).unwrap();
        w.write_all(&(nb.len() as u16).to_le_bytes()).unwrap();
        w.write_all(&[0u8; 12]).unwrap();
        w.write_all(&off.to_le_bytes()).unwrap();
        w.write_all(nb).unwrap();
        cd_size += 46 + nb.len() as u32;
    }
    w.write_all(&0x0605_4b50u32.to_le_bytes()).unwrap();
    w.write_all(&0u32.to_le_bytes()).unwrap();
    w.write_all(&(cd.len() as u16).to_le_bytes()).unwrap();
    w.write_all(&(cd.len() as u16).to_le_bytes()).unwrap();
    w.write_all(&cd_size.to_le_bytes()).unwrap();
    w.write_all(&cd_start.to_le_bytes()).unwrap();
    w.write_all(&0u16.to_le_bytes()).unwrap();
    w.flush().unwrap();
}

/// A worksheet with every structure the old `serialize_streamed_sheet` dropped, using a
/// non-default `x:` namespace prefix and an unknown vendor extension.
const COMPLEX_SHEET: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<x:worksheet xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:gv="urn:gear:vendor">
<x:sheetPr><x:tabColor rgb="FF00B050"/></x:sheetPr>
<x:dimension ref="A1:D4"/>
<x:sheetViews><x:sheetView tabSelected="1" workbookViewId="0"><x:pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></x:sheetView></x:sheetViews>
<x:sheetFormatPr defaultRowHeight="15"/>
<x:cols><x:col min="1" max="1" width="24.5" customWidth="1"/><x:col min="3" max="3" width="9" hidden="1" customWidth="1"/></x:cols>
<x:sheetData>
<x:row r="1" ht="30" customHeight="1"><x:c r="A1" s="3" t="inlineStr"><x:is><x:t>Tiêu đề</x:t></x:is></x:c><x:c r="B1" s="3" t="inlineStr"><x:is><x:t>Số CCCD</x:t></x:is></x:c></x:row>
<x:row r="2"><x:c r="A2" t="inlineStr"><x:is><x:t>Nguyễn Văn A</x:t></x:is></x:c><x:c r="B2" s="5" t="inlineStr"><x:is><x:t>001095012345</x:t></x:is></x:c><x:c r="D2"><x:f>SUM(D3:D4)</x:f><x:v>30</x:v></x:c></x:row>
<x:row r="3" hidden="1"><x:c r="D3"><x:v>10</x:v></x:c></x:row>
<x:row r="4"><x:c r="D4"><x:v>20</x:v></x:c></x:row>
</x:sheetData>
<x:sheetProtection sheet="1" objects="1"/>
<x:autoFilter ref="A1:B4"/>
<x:mergeCells count="1"><x:mergeCell ref="A4:B4"/></x:mergeCells>
<x:conditionalFormatting sqref="D2:D4"><x:cfRule type="cellIs" dxfId="0" priority="1" operator="greaterThan"><x:formula>15</x:formula></x:cfRule></x:conditionalFormatting>
<x:dataValidations count="1"><x:dataValidation type="list" sqref="A2"><x:formula1>"A,B"</x:formula1></x:dataValidation></x:dataValidations>
<x:hyperlinks><x:hyperlink ref="A2" r:id="rId9"/></x:hyperlinks>
<x:pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/>
<x:pageSetup paperSize="9" orientation="landscape"/>
<x:drawing r:id="rId1"/>
<x:tableParts count="1"><x:tablePart r:id="rId2"/></x:tableParts>
<x:extLst><x:ext uri="{GEAR-VENDOR}"><gv:keep note="giữ nguyên">VENDOR-PAYLOAD</gv:keep></x:ext></x:extLst>
</x:worksheet>"#;

/// Every structural fragment that must survive a single-cell edit verbatim.
const MUST_SURVIVE: &[&str] = &[
    r#"<x:tabColor rgb="FF00B050"/>"#,
    r#"<x:pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/>"#,
    r#"<x:col min="1" max="1" width="24.5" customWidth="1"/>"#,
    r#"<x:col min="3" max="3" width="9" hidden="1" customWidth="1"/>"#,
    r#"<x:row r="1" ht="30" customHeight="1">"#,
    r#"<x:row r="3" hidden="1">"#,
    r#"<x:c r="B2" s="5" t="inlineStr"><x:is><x:t>001095012345</x:t></x:is></x:c>"#,
    r#"<x:c r="D2"><x:f>SUM(D3:D4)</x:f><x:v>30</x:v></x:c>"#,
    r#"<x:sheetProtection sheet="1" objects="1"/>"#,
    r#"<x:autoFilter ref="A1:B4"/>"#,
    r#"<x:mergeCell ref="A4:B4"/>"#,
    r#"<x:cfRule type="cellIs" dxfId="0" priority="1" operator="greaterThan"><x:formula>15</x:formula></x:cfRule>"#,
    r#"<x:dataValidation type="list" sqref="A2"><x:formula1>"A,B"</x:formula1></x:dataValidation>"#,
    r#"<x:hyperlink ref="A2" r:id="rId9"/>"#,
    r#"<x:pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/>"#,
    r#"<x:pageSetup paperSize="9" orientation="landscape"/>"#,
    r#"<x:drawing r:id="rId1"/>"#,
    r#"<x:tablePart r:id="rId2"/>"#,
    r#"<gv:keep note="giữ nguyên">VENDOR-PAYLOAD</gv:keep>"#,
];

#[test]
fn patch_single_cell_preserves_every_worksheet_structure_and_namespace_prefix() {
    let mut cs = WorksheetChangeSet::new();
    cs.set_cell(CellPatch { row: 1, col: 0, value: CellPatchValue::InlineString("Trần Thị B".into()), style_override: None });
    let mut out = Vec::new();
    let stats = patch_worksheet_xml_streaming(COMPLEX_SHEET.as_bytes(), &mut out, &cs).unwrap();
    let patched = String::from_utf8(out).unwrap();

    assert_eq!(stats.cells_patched_in_place, 1);
    assert_eq!(stats.cells_inserted, 0);
    for frag in MUST_SURVIVE {
        assert!(patched.contains(frag), "lost structure after single-cell patch: {frag}");
    }
    // The edited cell keeps the file's `x:` prefix and has the new text; the old text is gone.
    assert!(patched.contains(r#"<x:c r="A2" t="inlineStr"><x:is><x:t>Trần Thị B</x:t></x:is></x:c>"#), "{patched}");
    assert!(!patched.contains("Nguyễn Văn A"));
    // Patched XML stays well-formed.
    roxmltree::Document::parse(&patched).expect("patched worksheet must stay well-formed XML");
}

#[test]
fn patch_preserves_style_and_inserts_new_cells_and_rows_in_order() {
    let mut cs = WorksheetChangeSet::new();
    // Existing styled cell: numeric value, keeps s="3".
    cs.set_cell(CellPatch { row: 0, col: 1, value: CellPatchValue::Numeric("42".into()), style_override: None });
    // New cell inside existing row 2 between B2 and D2.
    cs.set_cell(CellPatch { row: 1, col: 2, value: CellPatchValue::Boolean(true), style_override: None });
    // New row between row 2 and row 3? row index 2 exists (r=3); insert row index 9 (r=10) at end.
    cs.set_cell(CellPatch { row: 9, col: 0, value: CellPatchValue::Error("#N/A".into()), style_override: None });
    // Formula with cached value.
    cs.set_cell(CellPatch {
        row: 3,
        col: 4,
        value: CellPatchValue::Formula { formula: "D4*2".into(), cached_value: Some("40".into()), cached_is_string: false },
        style_override: Some(7),
    });

    let mut out = Vec::new();
    let stats = patch_worksheet_xml_streaming(COMPLEX_SHEET.as_bytes(), &mut out, &cs).unwrap();
    let patched = String::from_utf8(out).unwrap();
    assert_eq!(stats.cells_patched_in_place, 1);
    assert_eq!(stats.cells_inserted, 3);
    assert_eq!(stats.rows_inserted, 1);

    assert!(patched.contains(r#"<x:c r="B1" s="3"><x:v>42</x:v></x:c>"#), "{patched}");
    let b2 = patched.find(r#"r="B2""#).unwrap();
    let c2 = patched.find(r#"<x:c r="C2" t="b"><x:v>1</x:v></x:c>"#).expect("C2 inserted");
    let d2 = patched.find(r#"r="D2""#).unwrap();
    assert!(b2 < c2 && c2 < d2, "C2 must sit between B2 and D2");
    assert!(patched.contains(r#"<x:c r="E4" s="7"><x:f>D4*2</x:f><x:v>40</x:v></x:c>"#), "{patched}");
    let row10 = patched.find(r#"<x:row r="10"><x:c r="A10" t="e"><x:v>#N/A</x:v></x:c></x:row>"#).expect("row 10 appended");
    assert!(row10 < patched.find("</x:sheetData>").unwrap());
    for frag in MUST_SURVIVE.iter().filter(|f| !f.contains("B2") ) {
        assert!(patched.contains(frag), "lost: {frag}");
    }
    roxmltree::Document::parse(&patched).unwrap();
}

#[test]
fn true_streaming_save_preserves_edited_and_unloaded_sheets_end_to_end() {
    let src = std::env::temp_dir().join(format!("gearsheet22_src_{}.xlsx", std::process::id()));
    let dst = std::env::temp_dir().join(format!("gearsheet22_dst_{}.xlsx", std::process::id()));
    let _g1 = TempFileGuard(src.clone());
    let _g2 = TempFileGuard(dst.clone());

    let ct = br#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/></Types>"#.to_vec();
    let rels = br#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#.to_vec();
    let wb = br#"<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Complex" sheetId="1" r:id="rId1"/><sheet name="Hidden" sheetId="2" state="veryHidden" r:id="rId2"/></sheets></workbook>"#.to_vec();
    let wbrels = br#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/></Relationships>"#.to_vec();
    let sst = r#"<?xml version="1.0" encoding="UTF-8"?><sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="1" uniqueCount="1"><si><r><t>Giàu </t></r><r><t>định dạng</t></r></si></sst>"#.as_bytes().to_vec();
    let hidden = br#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c></row></sheetData></worksheet>"#.to_vec();

    let entries: Vec<(&str, Vec<u8>)> = vec![
        ("[Content_Types].xml", ct),
        ("_rels/.rels", rels),
        ("xl/workbook.xml", wb),
        ("xl/_rels/workbook.xml.rels", wbrels),
        ("xl/sharedStrings.xml", sst),
        ("xl/worksheets/sheet1.xml", COMPLEX_SHEET.as_bytes().to_vec()),
        ("xl/worksheets/sheet2.xml", hidden),
    ];
    write_zip(&src, &entries);

    let store = LazyWorkbookStore::open(&src, 64 * 1024 * 1024).unwrap();
    let m = store.activate_sheet(0).unwrap();
    // Streaming parser read cells under the non-default `x:` prefix and trailing metadata.
    assert_eq!(m.cell_count, 7);
    assert!(m.metadata_complete);
    assert_eq!(m.trailing_meta.merge_count, 1);
    assert!(m.trailing_meta.has_freeze_panes && m.trailing_meta.has_conditional_formatting);
    assert!(m.trailing_meta.has_data_validation && m.trailing_meta.has_auto_filter);
    assert!(m.trailing_meta.has_drawings && m.trailing_meta.has_tables && m.trailing_meta.has_extensions);
    // CCCD leading zero stays text.
    let b2 = store.get_cell(0, 1, 1).unwrap();
    assert_eq!(b2.raw_value, "001095012345");
    assert!(b2.is_string);
    let d2 = store.get_cell(0, 1, 3).unwrap();
    assert_eq!(d2.formula.as_deref(), Some("SUM(D3:D4)"));
    assert_eq!(d2.raw_value, "30");

    store.edit_cell(0, 1, 0, "Trần Thị B").unwrap();
    let st = store.sheet_state(0).unwrap();
    assert!(st.is_dirty && st.resident && st.loading == LoadingState::Ready);
    assert_eq!(store.sheet_state(1).unwrap().loading, LoadingState::Unloaded);

    let stats = store.save_lossless(&dst).unwrap();
    assert_eq!(stats.rewritten_parts, 1);
    assert_eq!(stats.copied_raw_parts, entries.len() - 1);

    let orig = std::fs::read(&src).unwrap();
    let saved = std::fs::read(&dst).unwrap();
    let diff = audit_package_roundtrip(&orig, &saved).unwrap();
    assert!(diff.removed_parts.is_empty() && diff.added_parts.is_empty());
    assert_eq!(diff.modified_parts, vec!["xl/worksheets/sheet1.xml"]);

    // Edited worksheet semantic integrity: read the saved part back and check every structure.
    let reopened = LazyWorkbookStore::open(&dst, 64 * 1024 * 1024).unwrap();
    let patched = String::from_utf8(reopened.package().read_part("xl/worksheets/sheet1.xml").unwrap()).unwrap();
    for frag in MUST_SURVIVE {
        assert!(patched.contains(frag), "saved edited sheet lost: {frag}");
    }
    reopened.activate_sheet(0).unwrap();
    assert_eq!(reopened.get_cell(0, 1, 0).unwrap().raw_value, "Trần Thị B");
    assert_eq!(reopened.get_cell(0, 1, 1).unwrap().raw_value, "001095012345");
    // Unloaded veryHidden sheet with rich shared string still resolves after save.
    reopened.activate_sheet(1).unwrap();
    assert_eq!(reopened.get_cell(1, 0, 0).unwrap().raw_value, "Giàu định dạng");

    println!(
        "[GearSheet 2.2 Lossless Patch] patch={:.3} ms | zip={:.3} ms | validate={:.3} ms | atomic={:.3} ms | total={:.3} ms | rewritten={} raw={}",
        stats.patch_ms, stats.zip_write_ms, stats.validation_ms, stats.atomic_replace_ms, stats.elapsed_ms,
        stats.rewritten_parts, stats.copied_raw_parts
    );
    let _ = HashMap::<u8, u8>::new();
}

#[test]
fn failed_save_keeps_original_file_intact() {
    let src = std::env::temp_dir().join(format!("gearsheet22_fail_{}.xlsx", std::process::id()));
    let _g = TempFileGuard(src.clone());
    let wb = br#"<?xml version="1.0"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="S" sheetId="1" r:id="rId1"/></sheets></workbook>"#.to_vec();
    let wbrels = br#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="x/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#.to_vec();
    let sheet = br#"<?xml version="1.0"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData></worksheet>"#.to_vec();
    write_zip(&src, &[("xl/workbook.xml", wb), ("xl/_rels/workbook.xml.rels", wbrels), ("xl/worksheets/sheet1.xml", sheet)]);
    let before = std::fs::read(&src).unwrap();

    let store = LazyWorkbookStore::open(&src, 8 * 1024 * 1024).unwrap();
    store.activate_sheet(0).unwrap();
    store.edit_cell(0, 0, 0, "x").unwrap();
    // Target a path inside a directory that does not exist: the temp file cannot be created.
    let bad = std::env::temp_dir().join("gearsheet22_no_such_dir").join("out.xlsx");
    assert!(store.save_lossless(&bad).is_err());
    assert_eq!(std::fs::read(&src).unwrap(), before, "original must stay byte-identical after a failed save");
    assert!(store.sheet_state(0).unwrap().is_dirty, "unsaved edit must stay dirty after a failed save");
}
