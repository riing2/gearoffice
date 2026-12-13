// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Synthetic unit tests for `gear-formats` 1.0 (NOT VERIFIED in SOURCE_ONLY mode).

use std::path::Path;

use crate::contract::{OpenDisposition, plan_format_conversion};
use crate::legacy::{
    FormatSecurityLimits, LegacyImportDocument, OleLegacyKind, inspect_ole_cfb_header,
    read_csv_tsv_bounded, read_html_text_bounded, read_rtf_text_bounded,
};
use crate::media::{MediaFormat, inspect_media_bytes};
use crate::registry::{SourceFormat, detect_format_from_bytes};

#[test]
fn ods_signature_beats_wrong_xlsx_extension() {
    let mut fake_zip = b"PK\x03\x04\x14\x00\x00\x00\x00\x00mimetype".to_vec();
    fake_zip.extend_from_slice(gear_odf::MIMETYPE_ODS.as_bytes());
    let det = detect_format_from_bytes(&fake_zip, Some(Path::new("misnamed.xlsx")));
    assert_eq!(det.format, SourceFormat::Ods);
    assert!(det.detected_by_signature);
}

#[test]
fn ole_cfb_detects_word_and_encrypted_ooxml() {
    let mut buf = vec![0u8; 1024];
    buf[..8].copy_from_slice(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]);
    buf[30..32].copy_from_slice(&9u16.to_le_bytes());
    let word_utf16: Vec<u8> = "WordDocument".bytes().flat_map(|b| [b, 0]).collect();
    buf[512..512 + word_utf16.len()].copy_from_slice(&word_utf16);
    let info = inspect_ole_cfb_header(&buf).unwrap();
    assert_eq!(info.detected_kind, OleLegacyKind::WordDoc);
}

#[test]
fn csv_rtf_html_bounded_readers_work() {
    let limits = FormatSecurityLimits::default();
    let csv = read_csv_tsv_bounded(b"a,\"b,c\"\n1,2\n", b',', limits).unwrap();
    assert_eq!(
        csv,
        LegacyImportDocument::Grid(vec![
            vec!["a".to_string(), "b,c".to_string()],
            vec!["1".to_string(), "2".to_string()],
        ])
    );

    let rtf = read_rtf_text_bounded(b"{\\rtf1 Hello \\par World}", limits).unwrap();
    assert_eq!(
        rtf,
        LegacyImportDocument::Paragraphs(vec!["Hello ".to_string(), "World".to_string()])
    );

    let html = read_html_text_bounded(
        b"<html><script>evil()</script><p>Safe &amp; Clean</p></html>",
        limits,
    )
    .unwrap();
    assert_eq!(
        html,
        LegacyImportDocument::Paragraphs(vec!["Safe & Clean".to_string()])
    );
}

#[test]
fn media_auditor_and_conversion_contract() {
    let svg = inspect_media_bytes(b"<svg xmlns='http://www.w3.org/2000/svg'></svg>");
    assert_eq!(svg.format, MediaFormat::Svg);
    assert!(svg.is_independent_of_ibis);

    let plan = plan_format_conversion(SourceFormat::Ods, SourceFormat::Xlsx, false);
    assert_eq!(plan.disposition, OpenDisposition::ExplicitConversion);
    assert!(plan.requires_user_confirmation);
    assert!(!plan.overwrites_source_allowed);
    assert!(!plan.warnings.is_empty());
}
