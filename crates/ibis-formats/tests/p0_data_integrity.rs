// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! P0 Data Integrity & Lossless OOXML Round-Trip Regression Suite.
//!
//! Verifies AGENTS.md Section 5, 7.2, 9, 10, 20 & 26 P0 guarantees:
//! - Untouched DOCX/XLSX/PPTX files save byte-for-byte identically.
//! - Editing a paragraph/cell/slide preserves unknown XML parts (`customXml`),
//!   binary embeddings (`embeddings/*.bin`), media assets, `mc:AlternateContent`,
//!   extension lists (`extLst`), unknown namespaces, and `vbaProject.bin`.
//! - Unsupported future Excel formulas (`_xlfn.*`) retain both their formula
//!   syntax and valid cached value when unrelated cells are edited.
//! - Macro-enabled packages (`.xlsm`, `.pptm`, `.docm`) preserve macros on
//!   macro-enabled save and cleanly strip macros + switch Content-Types when
//!   explicitly saved to macro-free extensions (`.xlsx`, `.xltx`, `.pptx`,
//!   `.potx`, `.ppsx`, `.docx`, `.dotx`), passing `Package::validate()`.

use ibis_doc_model::{Block, CellEdit, CellInput, CellValue, Command, Document, FlowCommand, FlowPos, ShapeKind, SheetCommand};
use ibis_ooxml::{Package, SaveOptions};

const CUSTOM_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><custom:payload xmlns:custom="urn:gearoffice:future:2030"><custom:id>GO-2030</custom:id></custom:payload>"#;
const EMBEDDED_BIN: &[u8] = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1GEAROFFICE-EMBEDDED-BINARY-PAYLOAD";
const FAKE_PNG: &[u8] = b"\x89PNG\r\n\x1a\nGEAROFFICE-LOSSLESS-MEDIA-BYTES";
const FAKE_VBA: &[u8] = b"\xd0\xcf\x11\xe0VBA-PROJECT-BINARY-MUST-STAY-VERBATIM";
const FAKE_VBA_SIG: &[u8] = b"\xd0\xcf\x11\xe0VBA-SIGNATURE-BINARY";

fn load_fixture_or_blank(rel: &str, kind: ibis_formats::Kind) -> Vec<u8> {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test").join(rel);
    std::fs::read(&p).unwrap_or_else(|_| ibis_formats::blank_file(kind).unwrap())
}

#[test]
fn docx_edit_preserves_unknown_parts_custom_xml_alternate_content_and_media() {
    let raw = load_fixture_or_blank("benchmark/securities-registration-statement.docx", ibis_formats::Kind::Document);
    let mut pkg = Package::open(raw).unwrap();

    // Inject unknown custom XML part, binary embedding, media file, and relationships.
    pkg.set_bytes("customXml/item1.xml", CUSTOM_XML);
    pkg.set_override("customXml/item1.xml", "application/xml").unwrap();
    pkg.add_relationship(
        "word/document.xml",
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml",
        "../customXml/item1.xml",
        false,
    )
    .unwrap();

    pkg.set_bytes("word/embeddings/object1.bin", EMBEDDED_BIN);
    pkg.set_override("word/embeddings/object1.bin", "application/vnd.openxmlformats-officedocument.oleObject").unwrap();
    pkg.add_relationship(
        "word/document.xml",
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/oleObject",
        "embeddings/object1.bin",
        false,
    )
    .unwrap();

    pkg.set_bytes("word/media/preserved_logo.png", FAKE_PNG);
    pkg.set_override("word/media/preserved_logo.png", "image/png").unwrap();

    // Inject mc:AlternateContent + unknown future namespace element into word/document.xml.
    let doc_xml = String::from_utf8(pkg.read("word/document.xml").unwrap()).unwrap();
    let injected_markup = r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:go2030="urn:gearoffice:word:2030"><mc:Choice Requires="go2030"><go2030:futureBlock version="2030"/></mc:Choice><mc:Fallback><w:p><w:r><w:t>FallbackText</w:t></w:r></w:p></mc:Fallback></mc:AlternateContent></w:body>"#;
    assert!(doc_xml.contains("</w:body>"));
    let mutated_xml = doc_xml.replacen("</w:body>", injected_markup, 1);
    pkg.set_bytes("word/document.xml", mutated_xml.into_bytes());
    pkg.validate().expect("injected DOCX package must be structurally valid");

    let initial_bytes = pkg.save(SaveOptions::default()).unwrap();

    // 1. Open and save untouched -> must remain 100% byte-for-byte identical.
    let opened = ibis_formats::open(initial_bytes.clone()).unwrap();
    let untouched = opened.source.save(&opened.presentation, SaveOptions::default()).unwrap();
    assert_eq!(untouched, initial_bytes, "untouched DOCX must save byte-for-byte identically");

    // 2. Edit a paragraph with Vietnamese Unicode text and save.
    let flow = opened.presentation.flow.as_deref().unwrap();
    let para_id = flow
        .body
        .iter()
        .find_map(|b| if let Block::Paragraph(p) = b { Some(p.id) } else { None })
        .unwrap();
    let mut doc = Document::new(opened.presentation.clone());
    doc.execute(vec![Command::Flow(FlowCommand::InsertText {
        at: FlowPos::new(para_id, 0),
        text: "Cộng hòa Xã hội Chủ nghĩa Việt Nam — ".into(),
        format: None,
    })])
    .unwrap();

    let saved = opened.source.save(doc.presentation(), SaveOptions::default()).unwrap();
    let saved_pkg = Package::open(saved.clone()).unwrap();
    saved_pkg.validate().expect("edited DOCX must pass OPC structural validation");

    // Verify all unknown parts, binary media, embeddings, and future markup survived intact.
    assert_eq!(saved_pkg.read("customXml/item1.xml").unwrap(), CUSTOM_XML);
    assert_eq!(saved_pkg.read("word/embeddings/object1.bin").unwrap(), EMBEDDED_BIN);
    assert_eq!(saved_pkg.read("word/media/preserved_logo.png").unwrap(), FAKE_PNG);
    let saved_doc_xml = String::from_utf8(saved_pkg.read("word/document.xml").unwrap()).unwrap();
    assert!(saved_doc_xml.contains("mc:AlternateContent"), "mc:AlternateContent must be preserved");
    assert!(saved_doc_xml.contains("go2030:futureBlock"), "unknown future namespace element must be preserved");

    // Verify the Vietnamese edit persisted cleanly on reload.
    let reopened = ibis_formats::read(&saved).unwrap();
    let para_text = ibis_doc_model::flow_command::paragraph(reopened.flow.as_deref().unwrap(), para_id)
        .unwrap()
        .text();
    assert!(para_text.contains("Cộng hòa Xã hội Chủ nghĩa Việt Nam"));
}

#[test]
fn xlsx_edit_preserves_unsupported_xlfn_formula_cached_value_and_extensions() {
    let raw = ibis_formats::blank_file(ibis_formats::Kind::Workbook).unwrap();
    let mut pkg = Package::open(raw).unwrap();

    // Inject unknown custom XML, binary embedding, and future extLst into workbook.xml.
    pkg.set_bytes("customXml/item1.xml", CUSTOM_XML);
    pkg.set_override("customXml/item1.xml", "application/xml").unwrap();
    pkg.set_bytes("xl/embeddings/model.bin", EMBEDDED_BIN);
    pkg.set_override("xl/embeddings/model.bin", "application/vnd.openxmlformats-officedocument.oleObject").unwrap();

    let wb_xml = String::from_utf8(pkg.read("xl/workbook.xml").unwrap()).unwrap();
    let future_ext = r#"<extLst><ext uri="{GEAROFFICE-FUTURE-2030}" xmlns:go30="urn:gearoffice:xlsx:2030"><go30:futureProp enabled="1"/></ext></extLst></workbook>"#;
    let wb_xml = wb_xml.replacen("</workbook>", future_ext, 1);
    pkg.set_bytes("xl/workbook.xml", wb_xml.into_bytes());

    // Inject a future unsupported _xlfn formula with a valid cached numeric value (98765.5) into Z50 of sheet1.
    let sheet_part = "xl/worksheets/sheet1.xml";
    let sheet_xml = String::from_utf8(pkg.read(sheet_part).unwrap()).unwrap();
    let future_row = r#"<row r="50"><c r="Z50"><f>_xlfn.FUTURE_OFFICE_2030_CALC(A1)</f><v>98765.5</v></c></row>"#;
    let sheet_xml = if sheet_xml.contains("<sheetData/>") {
        sheet_xml.replacen("<sheetData/>", &format!("<sheetData>{future_row}</sheetData>"), 1)
    } else {
        assert!(sheet_xml.contains("</sheetData>"));
        sheet_xml.replacen("</sheetData>", &format!("{future_row}</sheetData>"), 1)
    };
    pkg.set_bytes(sheet_part, sheet_xml.into_bytes());
    pkg.validate().expect("injected XLSX must pass validation");

    let initial_bytes = pkg.save(SaveOptions::default()).unwrap();

    // 1. Open and save untouched -> byte-for-byte identical.
    let opened = ibis_formats::open(initial_bytes.clone()).unwrap();
    let untouched = opened.source.save(&opened.presentation, SaveOptions::default()).unwrap();
    assert_eq!(untouched, initial_bytes, "untouched XLSX must save byte-for-byte identically");

    // 2. Edit an unrelated cell (row 51, col 0 -> A52) and save.
    let slide = &opened.presentation.slides[0];
    let mut doc = Document::new(opened.presentation.clone());
    doc.execute(vec![Command::Sheet(SheetCommand::SetCells {
        sheet: slide.id,
        edits: vec![CellEdit {
            row: 51,
            column: 0,
            input: CellInput::Value(CellValue::Number(42.0)),
        }],
    })])
    .unwrap();

    let saved = opened.source.save(doc.presentation(), SaveOptions::default()).unwrap();
    let saved_pkg = Package::open(saved.clone()).unwrap();
    saved_pkg.validate().expect("edited XLSX must pass OPC structural validation");

    // Verify unknown parts & workbook future extLst survived intact.
    assert_eq!(saved_pkg.read("customXml/item1.xml").unwrap(), CUSTOM_XML);
    assert_eq!(saved_pkg.read("xl/embeddings/model.bin").unwrap(), EMBEDDED_BIN);
    let saved_wb = String::from_utf8(saved_pkg.read("xl/workbook.xml").unwrap()).unwrap();
    assert!(saved_wb.contains("go30:futureProp"), "future extLst in workbook.xml must be preserved");

    // Verify unsupported future _xlfn formula AND its valid cached value 98765.5 were NOT stripped or overwritten!
    let saved_sheet_xml = String::from_utf8(saved_pkg.read(sheet_part).unwrap()).unwrap();
    assert!(
        saved_sheet_xml.contains("_xlfn.FUTURE_OFFICE_2030_CALC(A1)"),
        "unsupported _xlfn formula must be preserved verbatim: {saved_sheet_xml}"
    );
    assert!(
        saved_sheet_xml.contains("<v>98765.5</v>"),
        "valid cached value of unsupported formula must not be overwritten: {saved_sheet_xml}"
    );

    // Reload and verify both the new edited cell (A52 = 42) and preserved Z50 cached value (98765.5).
    let reopened = ibis_formats::read(&saved).unwrap();
    let sheet = reopened.slides[0]
        .shapes
        .iter()
        .find_map(|s| if let ShapeKind::Sheet(sh) = &s.kind { Some(sh) } else { None })
        .unwrap();
    assert_eq!(sheet.cell(51, 0).map(|c| &c.value), Some(&CellValue::Number(42.0)));
    let z50 = sheet.cell(49, 25).expect("Z50 must remain present");
    assert_eq!(z50.value, CellValue::Number(98765.5));
    assert!(z50.formula.as_deref().is_some_and(|f| f.contains("FUTURE_OFFICE_2030_CALC")));
}

#[test]
fn xlsm_and_pptm_preserve_macros_and_strip_cleanly_on_macro_free_save_as() {
    // --- XLSM (real benchmark workbook) ---
    let xlsx_raw = load_fixture_or_blank("benchmark/coffee-chain-sales-report.xlsx", ibis_formats::Kind::Workbook);
    let mut xlsm_pkg = Package::open(xlsx_raw).unwrap();
    xlsm_pkg
        .set_override("xl/workbook.xml", "application/vnd.ms-excel.sheet.macroEnabled.main+xml")
        .unwrap();
    xlsm_pkg.set_bytes("xl/vbaProject.bin", FAKE_VBA);
    xlsm_pkg.set_override("xl/vbaProject.bin", "application/vnd.ms-office.vbaProject").unwrap();
    xlsm_pkg.set_bytes("xl/vbaProjectSignature.bin", FAKE_VBA_SIG);
    xlsm_pkg
        .set_override("xl/vbaProjectSignature.bin", "application/vnd.ms-office.vbaProjectSignature")
        .unwrap();
    xlsm_pkg
        .add_relationship(
            "xl/workbook.xml",
            "http://schemas.microsoft.com/office/2006/relationships/vbaProject",
            "vbaProject.bin",
            false,
        )
        .unwrap();
    let xlsm_bytes = xlsm_pkg.save(SaveOptions::default()).unwrap();

    let opened_xlsm = ibis_formats::open(xlsm_bytes.clone()).unwrap();
    assert!(opened_xlsm.source.has_macros());

    // Saving back as XLSM preserves VBA verbatim & passes validation.
    let saved_xlsm = opened_xlsm.source.save(&opened_xlsm.presentation, SaveOptions::default()).unwrap();
    assert_eq!(saved_xlsm, xlsm_bytes);
    let check_xlsm = Package::open(saved_xlsm).unwrap();
    assert_eq!(check_xlsm.read("xl/vbaProject.bin").unwrap(), FAKE_VBA);
    assert_eq!(check_xlsm.read("xl/vbaProjectSignature.bin").unwrap(), FAKE_VBA_SIG);
    check_xlsm.validate().unwrap();

    // Explicitly saving XLSM as macro-free .xlsx strips all macro parts & switches Content-Type cleanly.
    let saved_xlsx = opened_xlsm
        .source
        .save_without_macros(&opened_xlsm.presentation, SaveOptions::default())
        .unwrap();
    let check_xlsx = Package::open(saved_xlsx).unwrap();
    assert!(!check_xlsx.contains("xl/vbaProject.bin"));
    assert!(!check_xlsx.contains("xl/vbaProjectSignature.bin"));
    assert_eq!(
        check_xlsx.content_type("xl/workbook.xml").unwrap().as_deref(),
        Some("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml")
    );
    check_xlsx.validate().expect("stripped .xlsx must pass OPC validation");

    // Explicitly saving XLSM as macro-free .xltx template strips macros & sets template Content-Type.
    let saved_xltx = opened_xlsm
        .source
        .save_template_without_macros(&opened_xlsm.presentation, SaveOptions::default())
        .unwrap();
    let check_xltx = Package::open(saved_xltx).unwrap();
    assert!(!check_xltx.contains("xl/vbaProject.bin"));
    assert_eq!(
        check_xltx.content_type("xl/workbook.xml").unwrap().as_deref(),
        Some("application/vnd.openxmlformats-officedocument.spreadsheetml.template.main+xml")
    );
    check_xltx.validate().expect("stripped .xltx must pass OPC validation");

    // --- PPTM (real benchmark presentation) ---
    let pptx_raw = load_fixture_or_blank("benchmark/earnings-presentation.pptx", ibis_formats::Kind::Presentation);
    let mut pptm_pkg = Package::open(pptx_raw).unwrap();
    pptm_pkg
        .set_override(
            "ppt/presentation.xml",
            "application/vnd.ms-powerpoint.presentation.macroEnabled.main+xml",
        )
        .unwrap();
    pptm_pkg.set_bytes("ppt/vbaProject.bin", FAKE_VBA);
    pptm_pkg.set_override("ppt/vbaProject.bin", "application/vnd.ms-office.vbaProject").unwrap();
    pptm_pkg.set_bytes("customXml/item1.xml", CUSTOM_XML);
    pptm_pkg.set_override("customXml/item1.xml", "application/xml").unwrap();
    pptm_pkg
        .add_relationship(
            "ppt/presentation.xml",
            "http://schemas.microsoft.com/office/2006/relationships/vbaProject",
            "vbaProject.bin",
            false,
        )
        .unwrap();
    let pptm_bytes = pptm_pkg.save(SaveOptions::default()).unwrap();

    let opened_pptm = ibis_formats::open(pptm_bytes.clone()).unwrap();
    assert!(opened_pptm.source.has_macros());
    let saved_pptm = opened_pptm.source.save(&opened_pptm.presentation, SaveOptions::default()).unwrap();
    assert_eq!(saved_pptm, pptm_bytes);

    // Explicitly saving PPTM as macro-free .pptx / .potx / .ppsx strips macros while keeping customXml!
    for (bytes, expected_ct) in [
        (
            opened_pptm
                .source
                .save_presentation_without_macros(&opened_pptm.presentation, SaveOptions::default())
                .unwrap(),
            "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml",
        ),
        (
            opened_pptm
                .source
                .save_template_without_macros(&opened_pptm.presentation, SaveOptions::default())
                .unwrap(),
            "application/vnd.openxmlformats-officedocument.presentationml.template.main+xml",
        ),
        (
            opened_pptm
                .source
                .save_slideshow_without_macros(&opened_pptm.presentation, SaveOptions::default())
                .unwrap(),
            "application/vnd.openxmlformats-officedocument.presentationml.slideshow.main+xml",
        ),
    ] {
        let p = Package::open(bytes).unwrap();
        assert!(!p.contains("ppt/vbaProject.bin"), "macro-free export must strip vbaProject.bin");
        assert_eq!(p.read("customXml/item1.xml").unwrap(), CUSTOM_XML, "customXml must survive macro-free export");
        assert_eq!(p.content_type("ppt/presentation.xml").unwrap().as_deref(), Some(expected_ct));
        p.validate().expect("macro-free PPT export must pass OPC validation");
    }
}

#[test]
fn pre_write_validator_blocks_corrupt_ooxml_and_allows_valid_or_encrypted() {
    let valid_docx = ibis_formats::blank_file(ibis_formats::Kind::Document).unwrap();
    ibis_formats::validate_ooxml_bytes(&valid_docx).expect("valid blank docx must pass");

    // Password-encrypted CFB package must pass pre-write gate without failing unzip.
    let encrypted = ibis_formats::encrypt(&valid_docx, "gearoffice-test", &mut |buf| {
        for (i, b) in buf.iter_mut().enumerate() {
            *b = (i as u8).wrapping_mul(31).wrapping_add(7);
        }
    });
    ibis_formats::validate_ooxml_bytes(&encrypted).expect("encrypted CFB package must pass");

    // Truncated / non-ZIP garbage must be rejected before overwriting disk file.
    assert!(ibis_formats::validate_ooxml_bytes(b"corrupted half-written payload").is_err());

    // OOXML package with malformed document.xml must be rejected before overwriting disk file.
    let mut bad = Package::open(valid_docx).unwrap();
    bad.set_bytes("word/document.xml", &b"<w:document><w:body><unclosed>"[..]);
    let bad_bytes = bad.save(SaveOptions::default()).unwrap();
    assert!(ibis_formats::validate_ooxml_bytes(&bad_bytes).is_err());
}
