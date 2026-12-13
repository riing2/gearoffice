// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Synthetic unit tests for `gear-presentation-formats` 1.0 (progressive metadata open,
//! on-demand slide load, targeted shape text + transform save, VBA & animation preservation).

use std::io::Write;
use std::path::Path;

use gear_model_primitives::{Emu, RectEmu};
use gear_ooxml::PackageReader;

use crate::{
    PresentationChangeset, PresentationFormatKind, PresentationMutation, load_slide_content,
    open_presentation_metadata, save_presentation_changeset_lossless,
};

fn build_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for (name, data) in entries {
        let off = out.len() as u32;
        let crc = crc32fast::hash(data);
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
    std::fs::File::create(path).unwrap().write_all(&out).unwrap();
}

#[test]
fn test_pptm_progressive_open_and_targeted_save_preserves_vba_and_timing() {
    let dir = std::env::temp_dir();
    let src = dir.join("gear_ppt_test_src.pptm");
    let dst = dir.join("gear_ppt_test_dst.pptm");

    let vba = b"PPTM_VBA_MACRO_PAYLOAD_KEEP_EXACT";
    build_zip(
        &src,
        &[
            ("[Content_Types].xml", br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/ppt/presentation.xml" ContentType="application/vnd.ms-powerpoint.presentation.macroEnabled.main+xml"/></Types>"#),
            ("_rels/.rels", br#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/></Relationships>"#),
            ("ppt/_rels/presentation.xml.rels", br#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/></Relationships>"#),
            ("ppt/presentation.xml", br#"<?xml version="1.0"?><p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:sldIdLst><p:sldId id="256" r:id="rId1"/></p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/></p:presentation>"#),
            ("ppt/slides/slide1.xml", r#"<?xml version="1.0"?><p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:cSld><p:spTree><p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/></p:nvSpPr><p:spPr><a:xfrm><a:off x="100" y="200"/><a:ext cx="3000" cy="1000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:t>Tiêu đề cũ</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld><p:timing><p:tnLst/></p:timing></p:sld>"#.as_bytes()),
            ("ppt/vbaProject.bin", vba),
        ],
    );

    let (idx, mut doc) = open_presentation_metadata(&src).unwrap();
    assert_eq!(idx.format_kind, PresentationFormatKind::Pptm);
    assert_eq!(doc.slide_count(), 1);
    assert_eq!(doc.loaded_slide_count(), 0); // Progressive: slide 0 not loaded yet!

    let pkg = PackageReader::open(&src).unwrap();
    load_slide_content(&pkg, &mut doc.slides[0]).unwrap();
    assert!(doc.slides[0].loaded);
    assert!(doc.slides[0].has_animations_timing);
    assert_eq!(doc.slides[0].shapes.len(), 1);

    let mut cs = PresentationChangeset::new();
    cs.push(PresentationMutation::ReplaceShapeText {
        slide_part: "ppt/slides/slide1.xml".to_string(),
        xml_shape_id: 2,
        new_text: "Tiêu đề mới GearPresentation".to_string(),
    });
    cs.push(PresentationMutation::UpdateShapeTransform {
        slide_part: "ppt/slides/slide1.xml".to_string(),
        xml_shape_id: 2,
        rect_emu: RectEmu {
            x: Emu(500),
            y: Emu(600),
            width: Emu(5000),
            height: Emu(1500),
        },
    });
    let rep =
        save_presentation_changeset_lossless(&src, &dst, &cs, Some(&idx.source_identity)).unwrap();
    assert!(rep.preserved_vba);
    assert_eq!(rep.applied_mutation_indices.len(), 2);

    let out_pkg = PackageReader::open(&dst).unwrap();
    assert_eq!(out_pkg.read_part_bytes("ppt/vbaProject.bin").unwrap(), vba);
    let out_xml = out_pkg.read_part_utf8("ppt/slides/slide1.xml").unwrap();
    assert!(out_xml.contains("Tiêu đề mới GearPresentation"));
    assert!(out_xml.contains("<p:timing><p:tnLst/></p:timing>"));
    assert!(out_xml.contains("x=\"500\" y=\"600\""));

    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_file(&dst);
}
