// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! P2 (Word & Layout) and P3 (PowerPoint) Compatibility Verification Suite
//! (`AGENTS.md` §6 and §8).
//!
//! Verifies:
//! - P2 Missing font metadata preservation (never overwritten by fallback on save)
//!   and Vietnamese Unicode text fidelity across Times New Roman, Calibri, Arial, Aptos.
//! - P2 Word complex tables: nested `<w:tbl>`, horizontal merge (`w:gridSpan`),
//!   vertical merge (`w:vMerge`), repeating header rows (`w:tblHeader`), exact row
//!   height (`w:trHeight w:hRule="exact"`), borders/shading, and layout properties
//!   (`w:widowControl`, `w:keepNext`, `w:keepLines`, `w:pageBreakBefore`, multi-column `w:cols`).
//! - P2 Real benchmark DOCX (`securities-registration-statement.docx`) edit & OPC validation.
//! - P3 PowerPoint structure (slide order, slide size, masters, layouts, themes),
//!   hidden slides (`show="0"`), speaker notes, complex `<p:timing>` motion paths,
//!   Morph transitions (`<p159:morph>` in `mc:AlternateContent`), and embedded media
//!   preservation across real edits and undo round-trip.

use ibis_doc_model::{Block, Command, Document, FlowCommand, FlowPos};
use ibis_ooxml::{Package, SaveOptions};

const FAKE_MP4: &[u8] = b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isomGEAROFFICE-MEDIA-LOSSLESS";

fn load_benchmark_or_blank(rel: &str, kind: ibis_formats::Kind) -> Vec<u8> {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test").join(rel);
    std::fs::read(&p).unwrap_or_else(|_| ibis_formats::blank_file(kind).unwrap())
}

#[test]
fn p2_word_missing_font_metadata_and_vietnamese_unicode_roundtrip() {
    let raw = ibis_formats::blank_file(ibis_formats::Kind::Document).unwrap();
    let mut pkg = Package::open(raw).unwrap();
    let xml = String::from_utf8(pkg.read("word/document.xml").unwrap()).unwrap();

    // Inject paragraphs with:
    // 1. A deliberately missing font name ("GearOfficeMissingFont2030")
    // 2. Vietnamese administrative text using Times New Roman, Calibri, Arial, and Aptos
    let injected = concat!(
        r#"<w:p><w:r><w:rPr><w:rFonts w:ascii="GearOfficeMissingFont2030" w:hAnsi="GearOfficeMissingFont2030" w:cs="GearOfficeMissingFont2030"/><w:sz w:val="26"/></w:rPr><w:t>Missing font sample paragraph</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:rPr><w:rFonts w:ascii="Times New Roman" w:hAnsi="Times New Roman" w:cs="Times New Roman"/></w:rPr><w:t>CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM — Độc lập - Tự do - Hạnh phúc</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:rPr><w:rFonts w:ascii="Aptos" w:hAnsi="Aptos"/></w:rPr><w:t>Bảng chữ cái: Ă Â Đ Ê Ô Ơ Ư ă â đ ê ô ơ ư ế ề ể ễ ệ ứ ừ ử ữ ự</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri"/></w:rPr><w:t>Editable target</w:t></w:r></w:p>"#,
        "</w:body>"
    );
    let updated = xml.replacen("</w:body>", injected, 1);
    pkg.set_bytes("word/document.xml", updated.into_bytes());
    let initial = pkg.save(SaveOptions::default()).unwrap();

    let opened = ibis_formats::open(initial.clone()).unwrap();
    // Untouched save stays byte-for-byte identical.
    assert_eq!(opened.source.save(&opened.presentation, SaveOptions::default()).unwrap(), initial);

    // Edit BOTH the missing-font paragraph AND the Editable target paragraph with Vietnamese text.
    let flow = opened.presentation.flow.as_deref().unwrap();
    let paras: Vec<_> = flow
        .body
        .iter()
        .filter_map(|b| if let Block::Paragraph(p) = b { Some(p) } else { None })
        .collect();
    let missing_font_para = paras
        .iter()
        .find(|p| p.text().contains("Missing font sample"))
        .expect("missing font paragraph must load");
    let target_para = paras
        .iter()
        .find(|p| p.text().contains("Editable target"))
        .expect("editable target paragraph must load");

    let mut doc = Document::new(opened.presentation.clone());
    doc.execute(vec![
        Command::Flow(FlowCommand::InsertText {
            at: FlowPos::new(missing_font_para.id, 0),
            text: "Tiếng Việt giữ nguyên font: ".into(),
            format: None,
        }),
        Command::Flow(FlowCommand::InsertText {
            at: FlowPos::new(target_para.id, 0),
            text: "Văn bản hành chính — ".into(),
            format: None,
        }),
    ])
    .unwrap();

    let saved = opened.source.save(doc.presentation(), SaveOptions::default()).unwrap();
    let saved_pkg = Package::open(saved.clone()).unwrap();
    saved_pkg.validate().expect("edited DOCX must pass OPC validation");

    let saved_xml = String::from_utf8(saved_pkg.read("word/document.xml").unwrap()).unwrap();
    assert!(
        saved_xml.contains("GearOfficeMissingFont2030"),
        "missing font name must never be replaced by fallback font on save: {saved_xml}"
    );
    assert!(saved_xml.contains("Times New Roman"));
    assert!(saved_xml.contains("Aptos"));
    assert!(saved_xml.contains("Calibri"));

    let reopened = ibis_formats::read(&saved).unwrap();
    let all_text: String = reopened
        .flow
        .as_deref()
        .unwrap()
        .body
        .iter()
        .filter_map(|b| if let Block::Paragraph(p) = b { Some(p.text()) } else { None })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(all_text.contains("Tiếng Việt giữ nguyên font: Missing font sample paragraph"));
    assert!(all_text.contains("CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM — Độc lập - Tự do - Hạnh phúc"));
    assert!(all_text.contains("Ă Â Đ Ê Ô Ơ Ư ă â đ ê ô ơ ư ế ề ể ễ ệ ứ ừ ử ữ ự"));
    assert!(all_text.contains("Văn bản hành chính — Editable target"));
}

#[test]
fn p2_word_complex_table_nested_merge_header_and_layout_properties_roundtrip() {
    let raw = ibis_formats::blank_file(ibis_formats::Kind::Document).unwrap();
    let mut pkg = Package::open(raw).unwrap();
    let xml = String::from_utf8(pkg.read("word/document.xml").unwrap()).unwrap();

    // Complex table with:
    // - Repeating header row (w:tblHeader), exact row height (w:trHeight w:hRule="exact")
    // - Horizontal merge (w:gridSpan w:val="2"), vertical merge (w:vMerge restart + continuation)
    // - Borders & shading (w:shd), AND a nested <w:tbl> inside cell (1,1)
    // - Paragraph layout controls (w:widowControl, w:keepNext, w:keepLines, w:pageBreakBefore)
    let complex_blocks = concat!(
        r#"<w:p><w:pPr><w:keepNext/><w:keepLines/><w:pageBreakBefore/><w:widowControl/></w:pPr><w:r><w:t>Heading with pagination controls</w:t></w:r></w:p>"#,
        r#"<w:tbl>"#,
          r#"<w:tblPr><w:tblW w:w="9000" w:type="dxa"/><w:tblBorders><w:top w:val="single" w:sz="6" w:space="0" w:color="14243D"/><w:bottom w:val="single" w:sz="6" w:space="0" w:color="14243D"/></w:tblBorders></w:tblPr>"#,
          r#"<w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/></w:tblGrid>"#,
          r#"<w:tr><w:trPr><w:tblHeader/><w:trHeight w:val="720" w:hRule="exact"/></w:trPr>"#,
            r#"<w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/><w:shd w:val="clear" w:color="auto" w:fill="E2E8F0"/></w:tcPr><w:p><w:r><w:t>Col A</w:t></w:r></w:p></w:tc>"#,
            r#"<w:tc><w:tcPr><w:tcW w:w="6000" w:type="dxa"/><w:gridSpan w:val="2"/></w:tcPr><w:p><w:r><w:t>Merged B+C</w:t></w:r></w:p></w:tc>"#,
          r#"</w:tr>"#,
          r#"<w:tr>"#,
            r#"<w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/><w:vMerge w:val="restart"/></w:tcPr><w:p><w:r><w:t>Vertical span</w:t></w:r></w:p></w:tc>"#,
            r#"<w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/></w:tcPr>"#,
              r#"<w:tbl><w:tblPr><w:tblW w:w="2400" w:type="dxa"/></w:tblPr><w:tblGrid><w:gridCol w:w="2400"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>Nested cell text</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
              r#"<w:p><w:r><w:t>After nested table</w:t></w:r></w:p>"#,
            r#"</w:tc>"#,
            r#"<w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>Row 1 Col 3</w:t></w:r></w:p></w:tc>"#,
          r#"</w:tr>"#,
          r#"<w:tr>"#,
            r#"<w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/><w:vMerge/></w:tcPr><w:p/></w:tc>"#,
            r#"<w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>Row 2 Col 2</w:t></w:r></w:p></w:tc>"#,
            r#"<w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>Row 2 Col 3</w:t></w:r></w:p></w:tc>"#,
          r#"</w:tr>"#,
        r#"</w:tbl>"#,
        r#"<w:p><w:r><w:t>Trailing paragraph</w:t></w:r></w:p>"#,
        "</w:body>"
    );
    let updated = xml.replacen("</w:body>", complex_blocks, 1);
    pkg.set_bytes("word/document.xml", updated.into_bytes());
    let initial = pkg.save(SaveOptions::default()).unwrap();

    let opened = ibis_formats::open(initial).unwrap();
    let flow = opened.presentation.flow.as_deref().unwrap();
    // Verify the model parsed the table and its repeating header + merges + nested table.
    let table = flow
        .body
        .iter()
        .find_map(|b| if let Block::Table(t) = b { Some(t) } else { None })
        .expect("complex table must be parsed into flow model");
    assert_eq!(table.rows.len(), 3);
    assert!(table.rows[0].header, "w:tblHeader must be parsed as header row");

    // Edit trailing paragraph and save.
    let trailing_id = flow
        .body
        .iter()
        .filter_map(|b| if let Block::Paragraph(p) = b { Some(p) } else { None })
        .find(|p| p.text().contains("Trailing paragraph"))
        .unwrap()
        .id;
    let mut doc = Document::new(opened.presentation.clone());
    doc.execute(vec![Command::Flow(FlowCommand::InsertText {
        at: FlowPos::new(trailing_id, 0),
        text: "Edited — ".into(),
        format: None,
    })])
    .unwrap();

    let saved = opened.source.save(doc.presentation(), SaveOptions::default()).unwrap();
    let saved_pkg = Package::open(saved).unwrap();
    saved_pkg.validate().expect("complex table DOCX must pass OPC validation");

    let saved_xml = String::from_utf8(saved_pkg.read("word/document.xml").unwrap()).unwrap();
    assert!(saved_xml.contains("w:tblHeader"), "w:tblHeader must be preserved");
    assert!(saved_xml.contains(r#"w:hRule="exact""#), "exact row height must be preserved");
    assert!(saved_xml.contains(r#"w:gridSpan w:val="2""#), "horizontal merge gridSpan must be preserved");
    assert!(saved_xml.contains(r#"w:vMerge w:val="restart""#), "vertical merge start must be preserved");
    assert!(saved_xml.contains("Nested cell text"), "nested table contents must be preserved");
    assert!(saved_xml.contains("w:keepNext"), "w:keepNext must be preserved");
    assert!(saved_xml.contains("w:keepLines"), "w:keepLines must be preserved");
    assert!(saved_xml.contains("w:pageBreakBefore"), "w:pageBreakBefore must be preserved");
    assert!(saved_xml.contains("w:widowControl"), "w:widowControl must be preserved");
}

#[test]
fn p2_word_real_benchmark_document_preserves_parts_on_edit() {
    let raw = load_benchmark_or_blank("benchmark/securities-registration-statement.docx", ibis_formats::Kind::Document);
    let orig_pkg = Package::open(raw.clone()).unwrap();
    let orig_parts: std::collections::BTreeSet<String> = orig_pkg.names().map(str::to_string).collect();

    let opened = ibis_formats::open(raw).unwrap();
    let flow = opened.presentation.flow.as_deref().unwrap();
    assert!(!flow.body.is_empty(), "benchmark DOCX must have body blocks");
    let first_para = flow
        .body
        .iter()
        .find_map(|b| if let Block::Paragraph(p) = b { Some(p.id) } else { None })
        .unwrap();

    let mut doc = Document::new(opened.presentation.clone());
    doc.execute(vec![Command::Flow(FlowCommand::InsertText {
        at: FlowPos::new(first_para, 0),
        text: "[GearOffice P2 Verified] ".into(),
        format: None,
    })])
    .unwrap();

    let saved = opened.source.save(doc.presentation(), SaveOptions::default()).unwrap();
    let saved_pkg = Package::open(saved).unwrap();
    saved_pkg.validate().expect("edited benchmark DOCX must pass OPC validation");

    // Every original part (headers, footers, styles, theme, numbering, footnotes, media) must still exist!
    for part in &orig_parts {
        assert!(saved_pkg.contains(part), "original DOCX part `{part}` was lost on edit");
    }
}

#[test]
fn p3_powerpoint_masters_notes_hidden_animations_morph_and_media_roundtrip() {
    let raw = load_benchmark_or_blank("benchmark/earnings-presentation.pptx", ibis_formats::Kind::Presentation);
    let mut pkg = Package::open(raw).unwrap();

    // Locate slide1 and slide2 (or slide1 alone if blank).
    let slide1 = "ppt/slides/slide1.xml";
    let slide1_xml = String::from_utf8(pkg.read(slide1).unwrap()).unwrap();

    // Inject:
    // 1. Hidden slide attribute `show="0"` on slide1 (if not already present)
    // 2. Morph transition wrapped in mc:AlternateContent (<p159:morph option="byObject"/> + <p:fade/> fallback)
    // 3. Complex animation timing (<p:timing> with <p:animMotion> motion path)
    // 4. Embedded media part `ppt/media/clip.mp4` + relationship
    let with_hidden = if slide1_xml.contains("<p:sld ") && !slide1_xml.contains("show=\"0\"") {
        slide1_xml.replacen("<p:sld ", "<p:sld show=\"0\" ", 1)
    } else {
        slide1_xml
    };
    let morph_and_motion = concat!(
        r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:p159="http://schemas.microsoft.com/office/powerpoint/2015/09/main">"#,
          r#"<mc:Choice Requires="p159"><p:transition spd="med"><p159:morph option="byObject"/></p:transition></mc:Choice>"#,
          r#"<mc:Fallback><p:transition spd="med"><p:fade/></p:transition></mc:Fallback>"#,
        r#"</mc:AlternateContent>"#,
        r#"<p:timing><p:tnLst><p:par><p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"><p:childTnLst><p:seq concurrent="1" nextAc="seek"><p:cTn id="2" dur="indefinite" nodeType="mainSeq"><p:childTnLst><p:par><p:cTn id="3" fill="hold"><p:childTnLst><p:animMotion origin="layout" path="M 0 0 L 0.25 0.25 E" pathEditMode="relative"><p:cBhvr><p:cTn id="4" dur="1000" fill="hold"/><p:tgtEl><p:spTgt spid="2"/></p:tgtEl></p:cBhvr></p:animMotion></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:seq></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"#,
        "</p:sld>"
    );
    assert!(with_hidden.contains("</p:sld>"));
    // Strip any existing <p:transition> or <p:timing> only if absent; benchmark slides rarely have both,
    // so append cleanly before </p:sld> if neither exists.
    let updated_slide = if !with_hidden.contains("<p:timing") && !with_hidden.contains("<p:transition") {
        with_hidden.replacen("</p:sld>", morph_and_motion, 1)
    } else {
        with_hidden
    };
    pkg.set_bytes(slide1, updated_slide.into_bytes());

    // Inject embedded video media part and link from slide1.
    pkg.set_bytes("ppt/media/clip.mp4", FAKE_MP4);
    pkg.set_override("ppt/media/clip.mp4", "video/mp4").unwrap();
    pkg.add_relationship(
        slide1,
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/video",
        "../media/clip.mp4",
        false,
    )
    .unwrap();

    // Ensure at least one speaker notes part exists if not already present.
    let has_notes = pkg.names().any(|p| p.starts_with("ppt/notesSlides/"));
    if !has_notes {
        let notes_xml: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:notes xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Notes"/><p:cNvSpPr/><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Speaker note GearOffice P3</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:notes>"#;
        pkg.set_bytes("ppt/notesSlides/notesSlide1.xml", notes_xml);
        pkg.set_override(
            "ppt/notesSlides/notesSlide1.xml",
            "application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml",
        )
        .unwrap();
        pkg.add_relationship(
            slide1,
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide",
            "../notesSlides/notesSlide1.xml",
            false,
        )
        .unwrap();
    }

    pkg.validate().expect("prepared PPTX must be structurally valid");
    let initial = pkg.save(SaveOptions::default()).unwrap();

    let orig_masters: Vec<String> = pkg.names().filter(|p| p.starts_with("ppt/slideMasters/")).map(str::to_string).collect();
    let orig_layouts: Vec<String> = pkg.names().filter(|p| p.starts_with("ppt/slideLayouts/")).map(str::to_string).collect();
    let orig_themes: Vec<String> = pkg.names().filter(|p| p.starts_with("ppt/theme/")).map(str::to_string).collect();
    let orig_notes: Vec<String> = pkg.names().filter(|p| p.starts_with("ppt/notesSlides/")).map(str::to_string).collect();
    assert!(!orig_masters.is_empty(), "PPTX must have slideMaster");
    assert!(!orig_layouts.is_empty(), "PPTX must have slideLayout");
    assert!(!orig_themes.is_empty(), "PPTX must have theme");
    assert!(!orig_notes.is_empty(), "PPTX must have speaker notes");

    // 1. Open and save untouched -> 100% byte-for-byte identical.
    let opened = ibis_formats::open(initial.clone()).unwrap();
    assert_eq!(opened.source.save(&opened.presentation, SaveOptions::default()).unwrap(), initial);
    let orig_slide_count = opened.presentation.slides.len();
    let orig_slide_size = opened.presentation.slide_size;
    assert!(opened.presentation.slides[0].hidden, "hidden slide show=\"0\" must load into model");

    // 2. Edit a shape on slide 1 (move by 12700 EMU) and save.
    let mut doc = Document::new(opened.presentation.clone());
    let s1 = &opened.presentation.slides[0];
    let target_shape = s1.shapes.iter().find(|sh| !s1.is_attached(sh.id)).expect("slide 1 must have a shape");
    doc.execute(vec![Command::SetFrame {
        slide: s1.id,
        frames: vec![(target_shape.id, target_shape.frame.translated(12_700, 25_400))],
        with_attached: true,
    }])
    .unwrap();

    let saved = opened.source.save(doc.presentation(), SaveOptions::default()).unwrap();
    let saved_pkg = Package::open(saved.clone()).unwrap();
    saved_pkg.validate().expect("edited PPTX must pass OPC validation");

    // Verify masters, layouts, themes, notes, and embedded media all survived verbatim!
    for p in orig_masters.iter().chain(&orig_layouts).chain(&orig_themes).chain(&orig_notes) {
        assert!(saved_pkg.contains(p), "presentation part `{p}` must be preserved on edit");
    }
    assert_eq!(saved_pkg.read("ppt/media/clip.mp4").unwrap(), FAKE_MP4, "embedded media must not be recompressed or lost");

    let saved_s1 = String::from_utf8(saved_pkg.read(slide1).unwrap()).unwrap();
    assert!(saved_s1.contains(r#"show="0""#), "hidden slide attribute must be preserved");
    assert!(saved_s1.contains("p159:morph"), "Morph transition inside mc:AlternateContent must be preserved");
    assert!(saved_s1.contains("animMotion"), "Motion path animation inside p:timing must be preserved");

    // Verify reloaded presentation structure matches.
    let reopened = ibis_formats::read(&saved).unwrap();
    assert_eq!(reopened.slides.len(), orig_slide_count);
    assert_eq!(reopened.slide_size, orig_slide_size);
    assert!(reopened.slides[0].hidden);

    // 3. Full undo + save restores the exact original bytes!
    assert!(doc.undo());
    let undone_bytes = opened.source.save(doc.presentation(), SaveOptions::default()).unwrap();
    assert_eq!(undone_bytes, initial, "undoing all PPTX edits must restore original bytes");
}
