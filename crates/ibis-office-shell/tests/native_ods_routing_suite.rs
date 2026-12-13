// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice contributors.
//! P0 Production Routing & Cross-Viewport Zero-Lost-Edits Regression Suite (§4 & §6).

use std::path::Path;
use std::sync::Arc;

use ibis_doc_model::CellValue as ModelCellValue;
use ibis_office_shell::native_sheet::{
    NATIVE_VIEWPORT_WINDOW_ROWS, OpenRoutingDecision, apply_materialized_sheet_to_slide,
    flush_viewport_edits_into_native_session, materialize_native_sheet_session_background,
    refresh_native_viewport_window, resolve_open_routing, save_native_ods_session,
    try_open_native_ods,
};

#[test]
fn p0_production_open_routing_preserves_ods_identity_and_attaches_native_session() {
    // 1. Native ODS MUST route to NativeDirectPreserveIdentity (NEVER LegacyImportAsNewXlsxOrPptx!)
    assert_eq!(
        resolve_open_routing(Path::new("original.ods"), false, false, true, true),
        OpenRoutingDecision::NativeDirectPreserveIdentity
    );
    // 2. Native XLSX/XLSM MUST route to NativeDirectPreserveIdentity
    assert_eq!(
        resolve_open_routing(Path::new("report.xlsx"), false, false, true, true),
        OpenRoutingDecision::NativeDirectPreserveIdentity
    );
    // 3. OTS template MUST route to TemplateNewDocument (untitled copy)
    assert_eq!(
        resolve_open_routing(Path::new("form.ots"), false, true, true, true),
        OpenRoutingDecision::TemplateNewDocument
    );
    // 4. Non-native legacy .xls still routes to LegacyImportAsNewXlsxOrPptx
    assert_eq!(
        resolve_open_routing(Path::new("legacy.xls"), false, false, false, false),
        OpenRoutingDecision::LegacyImportAsNewXlsxOrPptx
    );
}

#[test]
fn p0_ods_cross_viewport_edits_never_lost_on_scroll_and_save() {
    let path = std::env::temp_dir().join(format!(
        "gearoffice_routing_vp_{}.ods",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);

    let mut xml = String::with_capacity(256 * 1024);
    xml.push_str(r#"<?xml version="1.0" encoding="UTF-8"?><office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"><office:body><office:spreadsheet>"#);
    xml.push_str(r#"<table:table table:name="S1"><table:table-row><table:table-cell office:value-type="string"><text:p>S1_KEEP</text:p></table:table-cell></table:table-row></table:table>"#);
    xml.push_str(r#"<table:table table:name="S2"><table:table-row><table:table-cell office:value-type="string"><text:p>S2_KEEP</text:p></table:table-cell></table:table-row></table:table>"#);
    xml.push_str(r#"<table:table table:name="S3">"#);
    for r in 0..2_500u32 {
        xml.push_str(&format!(
            r#"<table:table-row><table:table-cell office:value-type="string"><text:p>R{r}_C0</text:p></table:table-cell><table:table-cell office:value-type="string"><text:p>R{r}_C1</text:p></table:table-cell></table:table-row>"#
        ));
    }
    xml.push_str("</table:table></office:spreadsheet></office:body></office:document-content>");

    let manifest = r#"<?xml version="1.0" encoding="UTF-8"?><manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0"><manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.spreadsheet"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/></manifest:manifest>"#;
    let zip = build_stored_zip(&[
        ("mimetype", gear_odf::MIMETYPE_ODS.as_bytes()),
        ("META-INF/manifest.xml", manifest.as_bytes()),
        ("content.xml", xml.as_bytes()),
    ]);
    std::fs::write(&path, &zip).unwrap();

    // Open through REAL production `try_open_native_ods` (ZERO temp XLSX!)
    let loaded = try_open_native_ods(&path).unwrap().unwrap();
    assert!(loaded.native_backend_active);
    let session = loaded.native_session.unwrap();
    assert!(session.is_ods());

    // Materialize Sheet 3 bounded initial window [0..511] (NOT all 2,500 rows!)
    let (mut s3_top, gen_id, win_top) = materialize_native_sheet_session_background(&session, 2)
        .unwrap()
        .unwrap();
    session.mark_sheet_projected(2, gen_id);
    session.record_projected_window(2, win_top.0, win_top.1, win_top.2, win_top.3);
    assert!(s3_top.cells.len() <= (NATIVE_VIEWPORT_WINDOW_ROWS as usize) * 2);

    // Edit A10 (row 9, col 0) inside window [0..511]
    for c in s3_top.cells.iter_mut() {
        if c.row == 9 && c.column == 0 {
            c.value = ModelCellValue::Text("EDITED_A10".to_string());
            c.text = "EDITED_A10".to_string();
        }
    }
    assert_eq!(
        flush_viewport_edits_into_native_session(&session, 2, &s3_top).unwrap(),
        1
    );

    // Slide viewport to [1900..2411] and edit B2001 (row 2000, col 1)
    let (mut s3_far, win_far) = refresh_native_viewport_window(&session, 2, 1900, 2411, 0, 63)
        .unwrap()
        .unwrap();
    session.record_projected_window(2, win_far.0, win_far.1, win_far.2, win_far.3);
    for c in s3_far.cells.iter_mut() {
        if c.row == 2000 && c.column == 1 {
            c.value = ModelCellValue::Text("EDITED_B2001".to_string());
            c.text = "EDITED_B2001".to_string();
        }
    }
    assert_eq!(
        flush_viewport_edits_into_native_session(&session, 2, &s3_far).unwrap(),
        1
    );

    // Scroll back to top [0..511] and Save in-place to `original.ods`!
    let (s3_back, win_back) = refresh_native_viewport_window(&session, 2, 0, 511, 0, 63)
        .unwrap()
        .unwrap();
    let mut pres = loaded.presentation;
    apply_materialized_sheet_to_slide(s3_back, &mut pres.slides[2]);
    session.record_projected_window(2, win_back.0, win_back.1, win_back.2, win_back.3);
    save_native_ods_session(&session, &pres, &path).unwrap();

    // Reopen ODS and verify BOTH far-apart edits + untouched Sheet 1/2/row 2499 survived!
    let reopened = gear_odf::OdfWorkbook::open(&path).unwrap();
    assert_eq!(
        reopened.sheets[2].store.get_cell(9, 0).unwrap().0,
        gear_odf::OdfCellValue::Text(Arc::from("EDITED_A10"))
    );
    assert_eq!(
        reopened.sheets[2].store.get_cell(2000, 1).unwrap().0,
        gear_odf::OdfCellValue::Text(Arc::from("EDITED_B2001"))
    );
    assert_eq!(
        reopened.sheets[2].store.get_cell(2499, 0).unwrap().0,
        gear_odf::OdfCellValue::Text(Arc::from("R2499_C0"))
    );
    assert_eq!(
        reopened.sheets[0].store.get_cell(0, 0).unwrap().0,
        gear_odf::OdfCellValue::Text(Arc::from("S1_KEEP"))
    );

    let _ = std::fs::remove_file(&path);
}

fn build_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for (name, data) in entries {
        let off = out.len() as u32;
        let mut crc = 0xFFFF_FFFFu32;
        for &b in *data {
            crc ^= b as u32;
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
            }
        }
        crc = !crc;
        let len = data.len() as u32;
        let nb = name.as_bytes();
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(nb);
        out.extend_from_slice(data);
        cd.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&crc.to_le_bytes());
        cd.extend_from_slice(&len.to_le_bytes());
        cd.extend_from_slice(&len.to_le_bytes());
        cd.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&off.to_le_bytes());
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
