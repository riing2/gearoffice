// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearModel 1.0 + GearWriterModel 1.0 Verification Suite:
//! - Exact unit conversions (`gear-model-primitives`: EMU / Twip / HalfPoint / Point)
//! - Vietnamese administrative DOCX (A4, Times New Roman, Justify, nested tables with gridSpan/vMerge)
//! - Style inheritance (`basedOn` cascade + cyclic style guard)
//! - Lossless `.docm` vertical slice: targeted paragraph edit preserving untouched XML, tables,
//!   custom XML, relationships, and `vbaProject.bin` byte-for-byte!

use std::io::Write;
use std::path::PathBuf;

use flate2::Compression;
use flate2::write::DeflateEncoder;
use gear_model_primitives::{Emu, HalfPoint, Twip};
use gear_ooxml::PackageReader;
use gear_writer_model::{
    Block, InlineContent, PageOrientation, ParagraphAlign, ParagraphProps, RunProps, VerticalMerge,
    WordStyleDef, WordStyleSheet, patch_docx_paragraph_lossless, read_docx_file,
};

fn tmp_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "gear_writer_model_{}_{}",
        std::process::id(),
        name
    ))
}

/// Minimal valid ZIP builder (CRC32 + DEFLATE) for deterministic `.docm` test fixtures.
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

fn build_vietnamese_admin_docm() -> Vec<u8> {
    let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="bin" ContentType="application/vnd.ms-office.vbaProject"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.ms-word.document.macroEnabled.main+xml"/>
  <Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
</Types>"#;

    let root_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

    let doc_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
  <Relationship Id="rId2" Type="http://schemas.microsoft.com/office/2006/relationships/vbaProject" Target="vbaProject.bin"/>
</Relationships>"#;

    let styles_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:style w:type="paragraph" w:styleId="Normal">
    <w:name w:val="Normal"/>
    <w:pPr><w:jc w:val="both"/><w:spacing w:line="276" w:lineRule="auto"/></w:pPr>
    <w:rPr><w:rFonts w:ascii="Times New Roman" w:hAnsi="Times New Roman"/><w:sz w:val="28"/></w:rPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="Heading1">
    <w:name w:val="heading 1"/>
    <w:basedOn w:val="Normal"/>
    <w:pPr><w:jc w:val="center"/><w:keepNext/></w:pPr>
    <w:rPr><w:b/></w:rPr>
  </w:style>
</w:styles>"#;

    let document_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:pPr><w:pStyle w:val="Heading1"/></w:pPr>
      <w:r><w:t>CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM</w:t></w:r>
    </w:p>
    <w:p>
      <w:pPr><w:pStyle w:val="Normal"/><w:jc w:val="both"/><w:ind w:firstLine="720"/></w:pPr>
      <w:r><w:t>Kính gửi: Ủy ban nhân dân huyện Giao Thủy.</w:t></w:r>
    </w:p>
    <w:tbl>
      <w:tr>
        <w:tc>
          <w:tcPr><w:gridSpan w:val="2"/><w:vMerge w:val="restart"/></w:tcPr>
          <w:p><w:r><w:t>Bảng tổng hợp dân cư</w:t></w:r></w:p>
        </w:tc>
      </w:tr>
      <w:tr>
        <w:tc>
          <w:tcPr><w:vMerge/></w:tcPr>
          <w:p><w:r><w:t>Ô gộp dọc</w:t></w:r></w:p>
        </w:tc>
        <w:tc>
          <w:p><w:r><w:t>Giá trị bảo toàn nguyên vẹn</w:t></w:r></w:p>
        </w:tc>
      </w:tr>
    </w:tbl>
    <w:sectPr>
      <w:pgSz w:w="11906" w:h="16838" w:orient="portrait"/>
      <w:pgMar w:top="1134" w:right="850" w:bottom="1134" w:left="1701" w:header="708" w:footer="708"/>
    </w:sectPr>
  </w:body>
</w:document>"#;

    let custom_xml = r#"<?xml version="1.0" encoding="UTF-8"?><gearCustomMeta version="1.0"><agency>UBND</agency></gearCustomMeta>"#;
    let fake_vba_bin: Vec<u8> = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0xDE, 0xAD, 0xBE, 0xEF];

    build_zip(&[
        ("[Content_Types].xml", content_types.as_bytes()),
        ("_rels/.rels", root_rels.as_bytes()),
        ("word/_rels/document.xml.rels", doc_rels.as_bytes()),
        ("word/styles.xml", styles_xml.as_bytes()),
        ("word/document.xml", document_xml.as_bytes()),
        ("customXml/item1.xml", custom_xml.as_bytes()),
        ("word/vbaProject.bin", &fake_vba_bin),
    ])
}

#[test]
fn gear_model_primitives_exact_unit_conversions() {
    // 1 inch = 914_400 EMU = 1_440 twips = 72 pt = 144 half-points
    assert_eq!(Emu::from_points_int(72).unwrap().0, 914_400);
    assert_eq!(Emu::from_twips(Twip(1440)).unwrap().0, 914_400);
    assert_eq!(Emu::from_twips(Twip(1)).unwrap().0, 635);
    assert_eq!(Emu::from_half_points(HalfPoint(28)).0, 14 * 12_700); // 14pt Times New Roman
    // Overflow safety: i64::MAX twips must return None, never wrap silently!
    assert!(Emu::from_twips(Twip(i64::MAX)).is_none());
}

#[test]
fn gear_writer_model_style_cascade_and_cycle_guard() {
    let mut sheet = WordStyleSheet::default();
    let mut normal = WordStyleDef {
        style_id: "Normal".to_string(),
        name: Some("Normal".to_string()),
        kind: "paragraph".to_string(),
        based_on: None,
        p_props: ParagraphProps::default(),
        r_props: RunProps::default(),
    };
    normal.r_props.font_ascii = Some("Times New Roman".to_string());
    normal.r_props.font_size = Some(HalfPoint(28));
    normal.p_props.align = Some(ParagraphAlign::Justify);

    let mut h1 = WordStyleDef {
        style_id: "Heading1".to_string(),
        name: Some("Heading 1".to_string()),
        kind: "paragraph".to_string(),
        based_on: Some("Normal".to_string()),
        p_props: ParagraphProps::default(),
        r_props: RunProps::default(),
    };
    h1.r_props.bold = Some(true);
    h1.p_props.align = Some(ParagraphAlign::Center);

    // Deliberate cycle: CycleA -> CycleB -> CycleA
    let cyc_a = WordStyleDef {
        style_id: "CycleA".to_string(),
        name: None,
        kind: "paragraph".to_string(),
        based_on: Some("CycleB".to_string()),
        p_props: ParagraphProps::default(),
        r_props: RunProps::default(),
    };
    let cyc_b = WordStyleDef {
        style_id: "CycleB".to_string(),
        name: None,
        kind: "paragraph".to_string(),
        based_on: Some("CycleA".to_string()),
        p_props: ParagraphProps::default(),
        r_props: RunProps::default(),
    };

    sheet.styles.insert("Normal".to_string(), normal);
    sheet.styles.insert("Heading1".to_string(), h1);
    sheet.styles.insert("CycleA".to_string(), cyc_a);
    sheet.styles.insert("CycleB".to_string(), cyc_b);

    let eff_r = sheet.resolve_run_props(Some("Heading1"), &RunProps::default());
    assert_eq!(eff_r.bold, Some(true));
    assert_eq!(eff_r.font_ascii.as_deref(), Some("Times New Roman"));
    assert_eq!(eff_r.font_size, Some(HalfPoint(28)));

    // Cycle guard must terminate cleanly without stack overflow or infinite loop!
    let _ = sheet.resolve_run_props(Some("CycleA"), &RunProps::default());
}

#[test]
fn gear_writer_model_vietnamese_docm_read_and_lossless_targeted_paragraph_patch() {
    let src_path = tmp_path("vn_admin_src.docm");
    let dst_path = tmp_path("vn_admin_patched.docm");
    let _ = std::fs::remove_file(&src_path);
    let _ = std::fs::remove_file(&dst_path);

    let raw_docm = build_vietnamese_admin_docm();
    std::fs::write(&src_path, &raw_docm).unwrap();

    // 1. Read via OPC-resolved `gear-writer-model` (ZERO `ibis-*`!)
    let doc = read_docx_file(&src_path).unwrap();
    assert_eq!(doc.main_part, "word/document.xml");
    assert_eq!(doc.final_section.page_width.0, 11906);
    assert_eq!(doc.final_section.page_height.0, 16838);
    assert_eq!(doc.final_section.orientation, PageOrientation::Portrait);
    assert_eq!(doc.final_section.margin_left.0, 1701); // 3.0 cm Vietnamese administrative left margin
    assert!(doc.has_vba);

    // Verify paragraphs + table + merged cells parsed cleanly
    assert_eq!(doc.body.len(), 3);
    match &doc.body[0] {
        Block::Paragraph(p) => {
            assert_eq!(p.source_index, 0);
            assert_eq!(p.plain_text(), "CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM");
            assert_eq!(p.props.style_id.as_deref(), Some("Heading1"));
        }
        _ => panic!("Expected Heading1 paragraph"),
    }
    match &doc.body[1] {
        Block::Paragraph(p) => {
            assert_eq!(p.source_index, 1);
            assert_eq!(p.props.align, Some(ParagraphAlign::Justify));
            assert_eq!(p.props.indent_first_line, Some(Twip(720)));
            assert!(p.runs.iter().any(|r| {
                r.content.iter().any(|ic| matches!(ic, InlineContent::Text { text, .. } if text.contains("Giao Thủy")))
            }));
        }
        _ => panic!("Expected body paragraph"),
    }
    match &doc.body[2] {
        Block::Table(t) => {
            assert_eq!(t.rows.len(), 2);
            assert_eq!(t.rows[0].cells[0].grid_span, 2);
            assert_eq!(t.rows[0].cells[0].v_merge, Some(VerticalMerge::Restart));
            assert_eq!(t.rows[1].cells[0].v_merge, Some(VerticalMerge::Continue));
        }
        _ => panic!("Expected WordTable"),
    }

    // 2. Targeted lossless paragraph patch on paragraph #1 ONLY!
    patch_docx_paragraph_lossless(
        &src_path,
        &dst_path,
        1,
        "Kính gửi: Ủy ban nhân dân tỉnh Ninh Bình & UBND huyện Giao Thủy.",
    )
    .unwrap();

    // 3. Reopen patched `.docm` and verify:
    //    - Edited paragraph updated accurately
    //    - Untouched Heading1, Table, merges, section margins preserved
    //    - `word/vbaProject.bin` & `customXml/item1.xml` preserved BYTE-FOR-BYTE!
    let doc2 = read_docx_file(&dst_path).unwrap();
    match &doc2.body[0] {
        Block::Paragraph(p) => assert_eq!(p.plain_text(), "CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM"),
        _ => panic!("Heading1 lost"),
    }
    match &doc2.body[1] {
        Block::Paragraph(p) => assert_eq!(
            p.plain_text(),
            "Kính gửi: Ủy ban nhân dân tỉnh Ninh Bình & UBND huyện Giao Thủy."
        ),
        _ => panic!("Edited paragraph lost"),
    }
    match &doc2.body[2] {
        Block::Table(t) => {
            assert_eq!(t.rows.len(), 2);
            assert_eq!(t.rows[0].cells[0].grid_span, 2);
            assert_eq!(t.rows[0].cells[0].v_merge, Some(VerticalMerge::Restart));
            assert_eq!(t.rows[1].cells[0].v_merge, Some(VerticalMerge::Continue));
        }
        _ => panic!("Table lost"),
    }

    let orig_pkg = PackageReader::open(&src_path).unwrap();
    let new_pkg = PackageReader::open(&dst_path).unwrap();
    assert_eq!(
        orig_pkg.read_part_bytes("word/vbaProject.bin").unwrap(),
        new_pkg.read_part_bytes("word/vbaProject.bin").unwrap(),
        "vbaProject.bin MUST be preserved byte-for-byte!"
    );
    assert_eq!(
        orig_pkg.read_part_bytes("customXml/item1.xml").unwrap(),
        new_pkg.read_part_bytes("customXml/item1.xml").unwrap(),
        "customXml/item1.xml MUST be preserved byte-for-byte!"
    );
    assert_eq!(
        orig_pkg.read_part_bytes("word/styles.xml").unwrap(),
        new_pkg.read_part_bytes("word/styles.xml").unwrap(),
        "word/styles.xml MUST be preserved byte-for-byte!"
    );

    let _ = std::fs::remove_file(&src_path);
    let _ = std::fs::remove_file(&dst_path);
}
