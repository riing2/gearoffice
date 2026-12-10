// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! GearOffice Compatibility Lab — Automated Lossless Round-Trip, Dependency-Aware Save Guard,
//! Compatibility Inspector, Package-Level SHA-256 Audit, and Serialization Benchmark Suite.

use std::collections::HashSet;
use std::time::Instant;

use ibis_doc_model::{
    Block, CellEdit, CellInput, CellValue, Command, Document, FlowCommand, FlowPos, ShapeKind,
    SheetCommand,
};
use ibis_formats::{
    CompatibilityInspector, Kind, RiskLevel, SaveGuardVerdict, SupportLevel,
    audit_package_roundtrip,
};
use ibis_ooxml::{Package, SaveOptions};

const LAB_CUSTOM_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><lab:meta xmlns:lab="urn:gearoffice:compat:lab"><lab:tag>PRESERVE-ME</lab:tag></lab:meta>"#;
const LAB_EMBEDDING: &[u8] = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1LAB-OLE-EMBEDDED-BYTES-0123456789";
const LAB_MEDIA_PNG: &[u8] = b"\x89PNG\r\n\x1a\nLAB-UNTOUCHED-IMAGE-PAYLOAD";
const LAB_VBA_BIN: &[u8] = b"\xd0\xcf\x11\xe0LAB-VBA-MACRO-BINARY-VERBATIM";

#[test]
fn lab_1_docx_and_docm_roundtrip_edit_undo_and_sha256_preservation() {
    let raw = ibis_formats::blank_file(Kind::Document).unwrap();
    let mut pkg = Package::open(raw).unwrap();
    pkg.set_override(
        "word/document.xml",
        "application/vnd.ms-word.document.macroEnabled.main+xml",
    )
    .unwrap();
    pkg.set_bytes("word/vbaProject.bin", LAB_VBA_BIN);
    pkg.set_override("word/vbaProject.bin", "application/vnd.ms-office.vbaProject")
        .unwrap();
    pkg.add_relationship(
        "word/document.xml",
        "http://schemas.microsoft.com/office/2006/relationships/vbaProject",
        "vbaProject.bin",
        false,
    )
    .unwrap();
    pkg.set_bytes("customXml/item1.xml", LAB_CUSTOM_XML);
    pkg.set_override("customXml/item1.xml", "application/xml").unwrap();
    pkg.set_bytes("word/embeddings/embed1.bin", LAB_EMBEDDING);
    pkg.set_override(
        "word/embeddings/embed1.bin",
        "application/vnd.openxmlformats-officedocument.oleObject",
    )
    .unwrap();
    pkg.set_bytes("word/media/pic1.png", LAB_MEDIA_PNG);
    pkg.set_override("word/media/pic1.png", "image/png").unwrap();

    // Inject Content Control (w:sdt) and OMML equation marker for Compatibility Inspector
    let doc_xml = String::from_utf8(pkg.read("word/document.xml").unwrap()).unwrap();
    let injected = r#"<w:sdt><w:sdtContent><w:p><w:r><w:t>ControlText</w:t></w:r></w:p></w:sdtContent></w:sdt></w:body>"#;
    pkg.set_bytes("word/document.xml", doc_xml.replacen("</w:body>", injected, 1).into_bytes());
    let initial = pkg.save(SaveOptions::default()).unwrap();

    // 1. Open -> Save -> Reopen (untouched must be byte-for-byte identical!)
    let opened = ibis_formats::open(initial.clone()).unwrap();
    assert!(opened.source.is_docm());
    let untouched = opened.source.save(&opened.presentation, SaveOptions::default()).unwrap();
    assert_eq!(untouched, initial, "Untouched .docm must save byte-for-byte identically");

    // 2. Open -> Edit -> Save -> Reopen (VBA, customXml, embeddings, media SHA-256 MUST stay 100% intact!)
    let para_id = opened
        .presentation
        .flow
        .as_deref()
        .unwrap()
        .body
        .iter()
        .find_map(|b| if let Block::Paragraph(p) = b { Some(p.id) } else { None })
        .unwrap();
    let mut doc = Document::new(opened.presentation.clone());
    doc.execute(vec![Command::Flow(FlowCommand::InsertText {
        at: FlowPos::new(para_id, 0),
        text: "Báo cáo tổng kết — Tiếng Việt đủ dấu. ".into(),
        format: None,
    })])
    .unwrap();

    // Save Guard on .docm -> PreservationRequired (keeps macro), while Save As .docx -> Warning!
    let guard_docm = opened.source.assess_save_guard(doc.presentation(), Some("docm"));
    assert_eq!(guard_docm.verdict, SaveGuardVerdict::PreservationRequired);
    assert!(!guard_docm.blocks_overwrite);

    let guard_docx = opened.source.assess_save_guard(doc.presentation(), Some("docx"));
    assert_eq!(guard_docx.verdict, SaveGuardVerdict::Warning);
    assert!(guard_docx.notices.iter().any(|n| n.code == "MACRO_LOSS_ON_FORMAT_CHANGE"));

    let edited_bytes = opened.source.save(doc.presentation(), SaveOptions::default()).unwrap();
    let diff = audit_package_roundtrip(&initial, &edited_bytes).unwrap();
    assert!(diff.vba_hash_intact, ".docm edit MUST preserve vbaProject.bin SHA-256 verbatim!");
    assert!(diff.media_hashes_intact, "Untouched media SHA-256 MUST stay intact!");
    assert!(diff.embeddings_hashes_intact, "Untouched OLE embeddings SHA-256 MUST stay intact!");
    assert!(diff.custom_xml_hashes_intact, "Untouched customXml SHA-256 MUST stay intact!");
    assert!(diff.content_types_valid && diff.relationships_valid);

    // 3. Open -> Edit -> Undo -> Save -> Reopen (restores clean baseline!)
    assert!(doc.undo());
    let after_undo = opened.source.save(doc.presentation(), SaveOptions::default()).unwrap();
    let undo_reopened = ibis_formats::read(&after_undo).unwrap();
    let undo_text = ibis_doc_model::flow_command::paragraph(undo_reopened.flow.as_deref().unwrap(), para_id)
        .unwrap()
        .text();
    assert!(!undo_text.contains("Báo cáo tổng kết"));
}

#[test]
fn lab_2_xlsx_multisheet_dependency_save_guard_and_undo_roundtrip() {
    let raw = ibis_formats::blank_file(Kind::Workbook).unwrap();
    let mut pkg = Package::open(raw).unwrap();
    pkg.set_bytes("customXml/item1.xml", LAB_CUSTOM_XML);
    pkg.set_override("customXml/item1.xml", "application/xml").unwrap();
    pkg.set_bytes("xl/media/logo.png", LAB_MEDIA_PNG);
    pkg.set_override("xl/media/logo.png", "image/png").unwrap();

    // Inject unsupported future _xlfn formula + valid cached value on Sheet1
    let sheet_xml = String::from_utf8(pkg.read("xl/worksheets/sheet1.xml").unwrap()).unwrap();
    let f_row = r#"<row r="10"><c r="C10"><f>_xlfn.FUTURE_LAB_2030(A1)</f><v>1234.5</v></c></row>"#;
    let updated_sheet = if sheet_xml.contains("<sheetData/>") {
        sheet_xml.replacen("<sheetData/>", &format!("<sheetData>{f_row}</sheetData>"), 1)
    } else {
        sheet_xml.replacen("</sheetData>", &format!("{f_row}</sheetData>"), 1)
    };
    pkg.set_bytes("xl/worksheets/sheet1.xml", updated_sheet.into_bytes());
    let initial = pkg.save(SaveOptions::default()).unwrap();

    let opened = ibis_formats::open(initial.clone()).unwrap();
    let sheet_id = opened.presentation.slides[0].id;
    let mut doc = Document::new(opened.presentation.clone());

    // Edit Vietnamese CCCD Text cell preserving leading zeros!
    doc.execute(vec![Command::Sheet(SheetCommand::SetCells {
        sheet: sheet_id,
        edits: vec![CellEdit {
            row: 0,
            column: 0,
            input: CellInput::Value(CellValue::Text("001203004567".into())),
        }],
    })])
    .unwrap();

    // Save Guard MUST warn about stale cached value of unsupported _xlfn formula when workbook is edited!
    let guard = opened.source.assess_save_guard(doc.presentation(), Some("xlsx"));
    assert_eq!(guard.verdict, SaveGuardVerdict::Warning);
    assert!(guard.notices.iter().any(|n| n.code == "UNSUPPORTED_FORMULA_STALE_CACHE"));

    let saved = opened.source.save(doc.presentation(), SaveOptions::default()).unwrap();
    let diff = audit_package_roundtrip(&initial, &saved).unwrap();
    assert!(diff.media_hashes_intact);
    assert!(diff.custom_xml_hashes_intact);

    // Verify CCCD leading zero survived Save -> Reopen as real Text, AND _xlfn formula stayed intact!
    let reopened = ibis_formats::read(&saved).unwrap();
    let sh = reopened.slides[0]
        .shapes
        .iter()
        .find_map(|s| match &s.kind {
            ShapeKind::Sheet(sheet) => Some(sheet),
            _ => None,
        })
        .unwrap();
    assert_eq!(sh.cell(0, 0).map(|c| &c.value), Some(&CellValue::Text("001203004567".into())));
    let c10 = sh.cell(9, 2).expect("C10 future formula cell must survive");
    assert_eq!(c10.value, CellValue::Number(1234.5));

    // Undo -> Save -> Reopen restores A1 cleanly
    assert!(doc.undo());
    let undone_bytes = opened.source.save(doc.presentation(), SaveOptions::default()).unwrap();
    let undone = ibis_formats::read(&undone_bytes).unwrap();
    let undone_sh = undone.slides[0]
        .shapes
        .iter()
        .find_map(|s| match &s.kind {
            ShapeKind::Sheet(sheet) => Some(sheet),
            _ => None,
        })
        .unwrap();
    assert!(undone_sh.cell(0, 0).is_none() || matches!(undone_sh.cell(0, 0).unwrap().value, CellValue::Empty));
}

#[test]
fn lab_3_pptx_and_pptm_roundtrip_preserves_master_media_and_vba() {
    let raw = ibis_formats::blank_file(Kind::Presentation).unwrap();
    let mut pkg = Package::open(raw).unwrap();
    pkg.set_override(
        "ppt/presentation.xml",
        "application/vnd.ms-powerpoint.presentation.macroEnabled.main+xml",
    )
    .unwrap();
    pkg.set_bytes("ppt/vbaProject.bin", LAB_VBA_BIN);
    pkg.set_override("ppt/vbaProject.bin", "application/vnd.ms-office.vbaProject")
        .unwrap();
    pkg.add_relationship(
        "ppt/presentation.xml",
        "http://schemas.microsoft.com/office/2006/relationships/vbaProject",
        "vbaProject.bin",
        false,
    )
    .unwrap();
    pkg.set_bytes("ppt/media/intro.mp4", &b"FAKE-MP4-BYTES-NEVER-RECOMPRESS"[..]);
    pkg.set_override("ppt/media/intro.mp4", "video/mp4").unwrap();
    pkg.set_bytes("customXml/item1.xml", LAB_CUSTOM_XML);
    pkg.set_override("customXml/item1.xml", "application/xml").unwrap();

    let initial = pkg.save(SaveOptions::default()).unwrap();
    let opened = ibis_formats::open(initial.clone()).unwrap();
    assert!(opened.source.has_macros());

    // Untouched round-trip is byte-for-byte identical
    let untouched = opened.source.save(&opened.presentation, SaveOptions::default()).unwrap();
    assert_eq!(untouched, initial);

    // Inspector accurately identifies VBA macros + embedded media + customXml with ZERO AI calls!
    let report = opened.source.inspect_compatibility(&opened.presentation, None);
    assert_eq!(report.file_format, "PPTM");
    assert!(report.findings.iter().any(|f| f.feature_id == "vba.project"));
    assert!(report.findings.iter().any(|f| f.feature_id == "pptx.embedded_media"));
    assert!(report.findings.iter().any(|f| f.support_level == SupportLevel::PreservedButNotEditable));
    let md = report.to_markdown();
    assert!(md.contains("GearOffice Compatibility Inspector Report"));
    assert!(md.contains("VBA Macro Project"));
}

#[test]
fn lab_4_compatibility_inspector_missing_font_detection_without_mutating_metadata() {
    let raw = ibis_formats::blank_file(Kind::Document).unwrap();
    let opened = ibis_formats::open(raw).unwrap();
    let para_id = opened
        .presentation
        .flow
        .as_deref()
        .unwrap()
        .body
        .iter()
        .find_map(|b| if let Block::Paragraph(p) = b { Some(p.id) } else { None })
        .unwrap();
    let mut doc = Document::new(opened.presentation.clone());
    doc.execute(vec![Command::Flow(FlowCommand::InsertText {
        at: FlowPos::new(para_id, 0),
        text: "Nội dung font hiếm".into(),
        format: None,
    })])
    .unwrap();
    let mut pres = doc.presentation().clone();
    if let Some(flow) = pres.flow.as_mut() {
        let f = std::sync::Arc::make_mut(flow);
        if let Some(Block::Paragraph(p)) = f.body.first_mut() {
            if let Some(r) = p.runs.first_mut() {
                r.format.font = Some("NonExistentCommercialFontPro".into());
            }
        }
    }
    let installed: HashSet<String> = ["Times New Roman", "Arial", "Calibri"]
        .into_iter()
        .map(String::from)
        .collect();

    let pkg = Package::open(ibis_formats::blank_file(Kind::Document).unwrap()).unwrap();
    let report = CompatibilityInspector::inspect(&pkg, &pres, Kind::Document, Some(&installed));
    assert!(
        report.missing_fonts.contains(&"NonExistentCommercialFontPro".to_string()),
        "Inspector must flag missing font for render fallback warning"
    );
    assert!(report.highest_risk() >= RiskLevel::Low);

    // Verify original font metadata inside model was NOT overwritten!
    let font_after = pres
        .flow
        .as_deref()
        .and_then(|f| f.body.first())
        .and_then(|b| match b {
            Block::Paragraph(p) => p.runs.last().and_then(|r| r.format.font.clone()),
            _ => None,
        });
    assert_eq!(font_after.as_deref(), Some("NonExistentCommercialFontPro"));
}

#[test]
fn lab_5_fast_lossless_serialization_benchmark_under_budget() {
    let raw = ibis_formats::blank_file(Kind::Workbook).unwrap();
    let opened = ibis_formats::open(raw).unwrap();
    let t0 = Instant::now();
    for _ in 0..50 {
        let bytes = opened.source.save(&opened.presentation, SaveOptions::default()).unwrap();
        assert!(!bytes.is_empty());
    }
    let avg_ms = t0.elapsed().as_secs_f64() * 1000.0 / 50.0;
    assert!(
        avg_ms < 25.0,
        "Untouched lossless XLSX save averaged {avg_ms:.2}ms (budget < 25ms)"
    );
}
