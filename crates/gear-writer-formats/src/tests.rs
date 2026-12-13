// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Synthetic unit & regression tests for `gear-writer-formats` 1.0.
//! Uses ONLY synthetic test documents (zero personal/real-world user data).

use std::io::Write;
use std::path::Path;

use gear_model_primitives::{ColorSpec, HalfPoint, RgbColor};
use gear_ooxml::PackageReader;
use gear_writer_model::ParagraphAlign;

use crate::{
    PropertyOrigin, WordChangeset, WordFormatKind, WordMutation, WriterFormatError,
    read_word_file, save_word_changeset_lossless,
};

fn build_synthetic_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for (name, data) in entries {
        let off = out.len() as u32;
        let crc = crc32fast::hash(data);
        let len = data.len() as u32;
        let name_b = name.as_bytes();
        // Local file header (STORE method 0)
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_b);
        out.extend_from_slice(data);

        // Central directory entry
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
        cd.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&off.to_le_bytes());
        cd.extend_from_slice(name_b);
    }
    let cd_off = out.len() as u32;
    let cd_len = cd.len() as u32;
    out.extend_from_slice(&cd);
    // EOCD
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_len.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());

    let mut f = std::fs::File::create(path).unwrap();
    f.write_all(&out).unwrap();
}

#[test]
fn test_vietnamese_docx_read_and_targeted_roundtrip_preserves_vba_and_unknown_xml() {
    let dir = std::env::temp_dir();
    let src = dir.join("gear_writer_formats_test_src.docm");
    let dst = dir.join("gear_writer_formats_test_dst.docm");

    let content_types = br#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/customMain.xml" ContentType="application/vnd.ms-word.document.macroEnabled.main+xml"/>
  <Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
</Types>"#;

    let root_rels = br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/customMain.xml"/>
</Relationships>"#;

    let doc_rels = br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
  <Relationship Id="rId2" Type="http://schemas.microsoft.com/office/2006/relationships/vbaProject" Target="vbaProject.bin"/>
</Relationships>"#;

    let styles = br#"<?xml version="1.0" encoding="UTF-8"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Times New Roman"/><w:sz w:val="28"/></w:rPr></w:rPrDefault></w:docDefaults>
  <w:style w:type="paragraph" w:styleId="HeadingVN">
    <w:name w:val="Heading VN"/>
    <w:rPr><w:b/></w:rPr>
  </w:style>
</w:styles>"#;

    let main_xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:ext=\"urn:gear:future\">\
<w:body>\
<w:p><w:pPr><w:pStyle w:val=\"HeadingVN\"/></w:pPr><w:r><w:t>CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM</w:t></w:r></w:p>\
<w:p><w:r><w:t>Nội dung gốc</w:t></w:r><ext:futureMarker attr=\"keep\"/></w:p>\
</w:body></w:document>".as_bytes();

    let vba_payload = b"VBA_BINARY_PAYLOAD_VERBATIM_0123456789";

    build_synthetic_zip(
        &src,
        &[
            ("[Content_Types].xml", content_types),
            ("_rels/.rels", root_rels),
            ("word/_rels/customMain.xml.rels", doc_rels),
            ("word/styles.xml", styles),
            ("word/customMain.xml", main_xml),
            ("word/vbaProject.bin", vba_payload),
        ],
    );

    let doc = read_word_file(&src).unwrap();
    assert_eq!(doc.index.main_part, "word/customMain.xml");
    assert_eq!(doc.index.format_kind, WordFormatKind::Docm);
    assert!(doc.index.vba_part.is_some());
    assert_eq!(doc.document.paragraph_count(), 2);

    let resolved = doc.resolve_run_formatting(
        Some("HeadingVN"),
        &gear_writer_model::RunProps {
            bold: Some(false),
            ..Default::default()
        },
    );
    assert_eq!(resolved.bold_origin, PropertyOrigin::ExplicitlyDisabled);
    assert_eq!(resolved.effective.bold, Some(false));

    let mut cs = WordChangeset::new();
    cs.push(WordMutation::ReplaceParagraphText {
        body_paragraph_index: 1,
        new_text: "Nội dung đã cập nhật — tiếng Việt chuẩn NFC".to_string(),
    });
    cs.push(WordMutation::SetParagraphAlignment {
        body_paragraph_index: 0,
        align: ParagraphAlign::Center,
    });
    cs.push(WordMutation::SetRunFormatting {
        body_paragraph_index: 1,
        run_index: 0,
        bold: Some(true),
        italic: None,
        underline: Some("single".to_string()),
        font_size: Some(HalfPoint(26)),
        font_ascii: Some("Times New Roman".to_string()),
        color: Some(ColorSpec::Rgb(RgbColor(0x14243D))),
    });

    let report =
        save_word_changeset_lossless(&src, &dst, &cs, Some(&doc.index.source_identity)).unwrap();
    assert!(report.preserved_vba);
    assert_eq!(report.applied_mutation_indices.len(), 3);

    // Verify VBA payload preserved byte-for-byte & unknown XML element preserved!
    let out_pkg = PackageReader::open(&dst).unwrap();
    assert_eq!(
        out_pkg.read_part_bytes("word/vbaProject.bin").unwrap(),
        vba_payload
    );
    let out_xml = out_pkg.read_part_utf8("word/customMain.xml").unwrap();
    assert!(out_xml.contains("<ext:futureMarker attr=\"keep\"/>"));
    assert!(out_xml.contains("Nội dung đã cập nhật — tiếng Việt chuẩn NFC"));

    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_file(&dst);
}

#[test]
fn test_signed_document_blocks_silent_mutation() {
    let dir = std::env::temp_dir();
    let src = dir.join("gear_writer_signed.docx");
    let dst = dir.join("gear_writer_signed_out.docx");

    build_synthetic_zip(
        &src,
        &[
            ("[Content_Types].xml", br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/></Types>"#),
            ("_rels/.rels", br#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#),
            ("word/document.xml", br#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:body><w:p><w:r><w:t>Signed</w:t></w:r></w:p></w:body></w:document>"#),
            ("_xmlsignatures/sig1.xml", br#"<Signature/>"#),
        ],
    );

    let mut cs = WordChangeset::new();
    cs.push(WordMutation::ReplaceParagraphText {
        body_paragraph_index: 0,
        new_text: "Tampered".to_string(),
    });
    let err = save_word_changeset_lossless(&src, &dst, &cs, None).unwrap_err();
    assert!(matches!(
        err,
        WriterFormatError::SignedDocumentModificationBlocked
    ));

    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_file(&dst);
}


#[test]
fn test_run_aware_edit_preserves_sibling_runs_and_blocks_flattening() {
    let xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <w:body>
    <w:p>
      <w:r><w:t>Normal </w:t></w:r>
      <w:r><w:rPr><w:b/></w:rPr><w:t>Bold</w:t></w:r>
      <w:r><w:rPr><w:i/></w:rPr><w:t> Italic</w:t></w:r>
      <w:hyperlink r:id="rId9"><w:r><w:t>Link</w:t></w:r></w:hyperlink>
    </w:p>
  </w:body>
</w:document>"#;

    // Whole-paragraph replacement MUST be refused on multi-run / hyperlink paragraphs!
    let err = crate::patch_main_document_xml(
        xml,
        &[WordMutation::ReplaceParagraphText {
            body_paragraph_index: 0,
            new_text: "Flattened".to_string(),
        }],
        gear_ooxml::SecurityLimits::default(),
    )
    .unwrap_err();
    assert!(matches!(err, WriterFormatError::ProtectedInlineBoundary(_)));

    // Run-aware edit on Run 1 (Bold) preserves Run 0, Run 2, and hyperlink verbatim!
    let (patched, applied) = crate::patch_main_document_xml(
        xml,
        &[WordMutation::ReplaceRunText {
            body_paragraph_index: 0,
            run_index: 1,
            new_text: "Bold Updated".to_string(),
        }],
        gear_ooxml::SecurityLimits::default(),
    )
    .unwrap();
    assert_eq!(applied, vec![0]);
    let s = String::from_utf8(patched).unwrap();
    assert!(s.contains("<w:t>Normal </w:t>"));
    assert!(s.contains("Bold Updated"));
    assert!(s.contains("<w:t> Italic</w:t>"));
    assert!(s.contains("<w:hyperlink r:id=\"rId9\"><w:r><w:t>Link</w:t></w:r></w:hyperlink>"));

    // Invalid byte offset MUST return MutationOutOfRange (never silently clamped!)
    let err_off = crate::patch_main_document_xml(
        xml,
        &[WordMutation::InsertTextInRun {
            body_paragraph_index: 0,
            run_index: 1,
            byte_offset: 999,
            text: "X".to_string(),
        }],
        gear_ooxml::SecurityLimits::default(),
    )
    .unwrap_err();
    assert!(matches!(err_off, WriterFormatError::MutationOutOfRange(_)));
}
