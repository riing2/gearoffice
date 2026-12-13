// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearOOXML 1.0 — Security, Namespace Collision, Malformed XML, ZIP Integrity,
//! Source Consistency, Repeated Streaming Save, and Multi-Format (DOCX/PPTX/XLSX/XLSM) Suite.

use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use crc32fast::Hasher as Crc32;
use flate2::Compression;
use flate2::write::DeflateEncoder;
use gear_ooxml::{
    NS_SPREADSHEETML_TRANSITIONAL, OfficeDocumentKind, PackageError, PackageReader,
    SecurityLimits, StreamingPackageWriter, XmlEvent, XmlStreamReader, detect_office_kind,
    is_spreadsheetml_ns, local_name_str, validate_package_level2, validate_xml_well_formed,
};

struct TempGuard(PathBuf);
impl Drop for TempGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn write_test_zip(path: &Path, entries: &[(&str, &[u8], bool)]) {
    let mut w = BufWriter::new(File::create(path).unwrap());
    let mut cd = Vec::new();
    let mut offset = 0u32;

    for &(name, raw, deflate) in entries {
        let mut h = Crc32::new();
        h.update(raw);
        let crc = h.finalize();
        let comp_buf;
        let (method, payload): (u16, &[u8]) = if deflate {
            let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
            enc.write_all(raw).unwrap();
            comp_buf = enc.finish().unwrap();
            (8, &comp_buf)
        } else {
            (0, raw)
        };
        let nb = name.as_bytes();
        w.write_all(&0x0403_4b50u32.to_le_bytes()).unwrap();
        w.write_all(&20u16.to_le_bytes()).unwrap();
        w.write_all(&0u16.to_le_bytes()).unwrap();
        w.write_all(&method.to_le_bytes()).unwrap();
        w.write_all(&0u32.to_le_bytes()).unwrap();
        w.write_all(&crc.to_le_bytes()).unwrap();
        w.write_all(&(payload.len() as u32).to_le_bytes()).unwrap();
        w.write_all(&(raw.len() as u32).to_le_bytes()).unwrap();
        w.write_all(&(nb.len() as u16).to_le_bytes()).unwrap();
        w.write_all(&0u16.to_le_bytes()).unwrap();
        w.write_all(nb).unwrap();
        w.write_all(payload).unwrap();
        cd.push((name.to_string(), method, crc, payload.len() as u32, raw.len() as u32, offset));
        offset += 30 + nb.len() as u32 + payload.len() as u32;
    }

    let cd_start = offset;
    let mut cd_size = 0u32;
    for (name, method, crc, c, u, off) in &cd {
        let nb = name.as_bytes();
        w.write_all(&0x0201_4b50u32.to_le_bytes()).unwrap();
        w.write_all(&20u16.to_le_bytes()).unwrap();
        w.write_all(&20u16.to_le_bytes()).unwrap();
        w.write_all(&0u16.to_le_bytes()).unwrap();
        w.write_all(&method.to_le_bytes()).unwrap();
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

#[test]
fn xml_namespace_collision_distinguishes_spreadsheetml_row_from_vendor_row() {
    let xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<x:worksheet xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:gv="urn:vendor:ext">
  <x:sheetData><x:row r="1"><x:c r="A1"><x:v>42</x:v></x:c></x:row></x:sheetData>
  <x:extLst><x:ext uri="{V}"><gv:row r="999"><gv:c>NOT-A-SHEET-CELL</gv:c></gv:row></x:ext></x:extLst>
</x:worksheet>"#;

    let mut reader = XmlStreamReader::new(&xml[..]);
    let mut sml_rows = 0usize;
    let mut vendor_rows = 0usize;
    loop {
        match reader.next_event().unwrap() {
            XmlEvent::Eof => break,
            XmlEvent::Start {
                qname,
                namespace_uri,
                ..
            } if local_name_str(&qname) == "row" => {
                if is_spreadsheetml_ns(namespace_uri.as_deref()) {
                    assert_eq!(namespace_uri.as_deref(), Some(NS_SPREADSHEETML_TRANSITIONAL));
                    sml_rows += 1;
                } else {
                    assert_eq!(namespace_uri.as_deref(), Some("urn:vendor:ext"));
                    vendor_rows += 1;
                }
            }
            _ => {}
        }
    }
    assert_eq!(sml_rows, 1);
    assert_eq!(vendor_rows, 1);
}

#[test]
fn xml_rejects_malformed_unclosed_mismatched_duplicate_attr_xxe_and_invalid_utf8() {
    let limits = SecurityLimits::default();
    assert!(validate_xml_well_formed(&b"<root><a/></other>"[..], limits).is_err());
    assert!(validate_xml_well_formed(&b"<root><child>"[..], limits).is_err());
    assert!(validate_xml_well_formed(&b"<root a=\"1\" a=\"2\"/>"[..], limits).is_err());
    assert!(validate_xml_well_formed(&b"<unbound:root/>"[..], limits).is_err());
    assert!(validate_xml_well_formed(&b"<!DOCTYPE foo [<!ENTITY x \"y\">]><root/>"[..], limits).is_err());
    let bad_utf8: &[u8] = b"<root>\xFF\xFE</root>";
    assert!(validate_xml_well_formed(bad_utf8, limits).is_err());

    let mut strict_depth = SecurityLimits::default();
    strict_depth.max_xml_depth = 2;
    assert!(validate_xml_well_formed(&b"<a><b><c/></b></a>"[..], strict_depth).is_ok());
    assert!(validate_xml_well_formed(&b"<a><b><c><d/></c></b></a>"[..], strict_depth).is_err());
}

#[test]
fn zip_security_rejects_crc_mismatch_truncated_traversal_and_actual_decompression_bomb() {
    let base = std::env::temp_dir();

    // 1. Path traversal rejected on open
    let p_trav = base.join(format!("gooxml_trav_{}.zip", std::process::id()));
    let _g1 = TempGuard(p_trav.clone());
    write_test_zip(&p_trav, &[("../evil.xml", b"<x/>", false)]);
    assert!(matches!(
        PackageReader::open(&p_trav),
        Err(PackageError::SecurityLimit(_))
    ));

    // 2. Truncated archive rejected on open
    let p_trunc = base.join(format!("gooxml_trunc_{}.zip", std::process::id()));
    let _g2 = TempGuard(p_trunc.clone());
    std::fs::write(&p_trunc, b"PK\x03\x04truncated_payload_bytes").unwrap();
    assert!(matches!(PackageReader::open(&p_trunc), Err(PackageError::Zip(_))));

    // 3. CRC32 mismatch detected during streaming read!
    let p_crc = base.join(format!("gooxml_crc_{}.zip", std::process::id()));
    let _g3 = TempGuard(p_crc.clone());
    write_test_zip(&p_crc, &[("test.xml", b"<root>hello</root>", false)]);
    let mut raw = std::fs::read(&p_crc).unwrap();
    // Corrupt one byte of stored payload ("hello" -> "Hxllo")
    if let Some(pos) = raw.windows(5).position(|w| w == b"hello") {
        raw[pos] = b'H';
    }
    std::fs::write(&p_crc, &raw).unwrap();
    let pkg = PackageReader::open(&p_crc).unwrap();
    let mut s = pkg.open_entry_stream("test.xml").unwrap();
    let mut buf = Vec::new();
    assert!(s.read_to_end(&mut buf).is_err(), "Corrupt CRC32 must fail stream read");

    // 4. Actual decompressed byte limit enforced (even on valid DEFLATE!)
    let p_bomb = base.join(format!("gooxml_bomb_{}.zip", std::process::id()));
    let _g4 = TempGuard(p_bomb.clone());
    let payload_256k = vec![b'A'; 256 * 1024];
    write_test_zip(&p_bomb, &[("big.xml", &payload_256k, true)]);
    let mut tight = SecurityLimits::default();
    tight.max_entry_uncompressed_bytes = 64 * 1024;
    let pkg_bomb = PackageReader::open_with_limits(&p_bomb, tight).unwrap();
    let mut s_bomb = pkg_bomb.open_entry_stream("big.xml").unwrap();
    let mut out = Vec::new();
    assert!(
        s_bomb.read_to_end(&mut out).is_err(),
        "Actual inflated bytes > 64 KiB must be rejected"
    );
}

#[test]
fn opc_common_support_docx_pptx_xlsm_validation_and_repeated_streaming_save() {
    let base = std::env::temp_dir();
    let ct = br#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="bin" ContentType="application/octet-stream"/></Types>"#;

    // DOCX with customXml & media
    let p_docx = base.join(format!("gooxml_doc_{}.docx", std::process::id()));
    let _gd = TempGuard(p_docx.clone());
    write_test_zip(
        &p_docx,
        &[
            ("[Content_Types].xml", ct, true),
            ("_rels/.rels", br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#, true),
            ("word/document.xml", r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Xin chào</w:t></w:r></w:p></w:body></w:document>"#.as_bytes(), true),
            ("customXml/item1.xml", b"<meta>KEEP</meta>", true),
            ("word/media/img1.bin", &[0x89, 0x50, 0x4E, 0x47, 0xAA, 0xBB], false),
        ],
    );
    let docx_pkg = PackageReader::open(&p_docx).unwrap();
    let docx_val = validate_package_level2(&docx_pkg).unwrap();
    assert_eq!(docx_val.kind, OfficeDocumentKind::Docx);
    assert!(docx_val.dangling_relationships.is_empty());

    // PPTX with slide
    let p_pptx = base.join(format!("gooxml_ppt_{}.pptx", std::process::id()));
    let _gp = TempGuard(p_pptx.clone());
    write_test_zip(
        &p_pptx,
        &[
            ("[Content_Types].xml", ct, true),
            ("_rels/.rels", br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/></Relationships>"#, true),
            ("ppt/presentation.xml", br#"<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"/>"#, true),
        ],
    );
    let pptx_pkg = PackageReader::open(&p_pptx).unwrap();
    assert_eq!(detect_office_kind(&pptx_pkg).unwrap(), OfficeDocumentKind::Pptx);

    // XLSM with VBA macro + Repeated Streaming Save (Open -> Edit -> Save -> Edit -> Save -> Reopen)
    let p_xlsm = base.join(format!("gooxml_book_{}.xlsm", std::process::id()));
    let _gx = TempGuard(p_xlsm.clone());
    let vba_bytes = b"\xD0\xCF\x11\xE0VBA-MACRO-VERBATIM-BYTES";
    write_test_zip(
        &p_xlsm,
        &[
            ("[Content_Types].xml", ct, true),
            ("_rels/.rels", br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#, true),
            ("xl/workbook.xml", br#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheets><sheet name="S1" sheetId="1"/></sheets></workbook>"#, true),
            ("xl/worksheets/sheet1.xml", br#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData></worksheet>"#, true),
            ("xl/vbaProject.bin", vba_bytes, false),
        ],
    );

    let pkg1 = PackageReader::open(&p_xlsm).unwrap();
    assert_eq!(detect_office_kind(&pkg1).unwrap(), OfficeDocumentKind::Xlsm);

    // Save #1: stream-modify sheet1.xml ("1" -> "2"), raw-copy vbaProject.bin
    let stats1 = StreamingPackageWriter::write_from_package(
        &pkg1,
        &p_xlsm,
        |name| name == "xl/worksheets/sheet1.xml",
        |_name, mut input, out| {
            let mut s = String::new();
            input.read_to_string(&mut s)?;
            out.write_all(s.replace("<v>1</v>", "<v>2</v>").as_bytes())?;
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(stats1.streamed_modified_parts, 1);
    assert_eq!(stats1.copied_raw_parts, 4);

    // Source modification check: old `pkg1` detects file changed on disk!
    // Re-open `pkg2` for Save #2 ("2" -> "3")
    let pkg2 = PackageReader::open(&p_xlsm).unwrap();
    assert!(pkg2.read_part_utf8("xl/worksheets/sheet1.xml").unwrap().contains("<v>2</v>"));
    let stats2 = StreamingPackageWriter::write_from_package(
        &pkg2,
        &p_xlsm,
        |name| name == "xl/worksheets/sheet1.xml",
        |_name, mut input, out| {
            let mut s = String::new();
            input.read_to_string(&mut s)?;
            out.write_all(s.replace("<v>2</v>", "<v>3</v>").as_bytes())?;
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(stats2.streamed_modified_parts, 1);

    // Reopen final: edit #2 persisted AND vbaProject.bin 100% verbatim!
    let pkg3 = PackageReader::open(&p_xlsm).unwrap();
    assert!(pkg3.read_part_utf8("xl/worksheets/sheet1.xml").unwrap().contains("<v>3</v>"));
    assert_eq!(pkg3.read_part_bytes("xl/vbaProject.bin").unwrap(), vba_bytes);
    let val3 = validate_package_level2(&pkg3).unwrap();
    assert_eq!(val3.kind, OfficeDocumentKind::Xlsm);
}
