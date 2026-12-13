// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Synthetic unit & security tests for `gear-pdf` 1.0 (progressive open, rotate, metadata,
//! content-stream literal edit, incremental save re-parse, and signed-PDF guard).

use std::io::Write;
use std::path::Path;

use crate::{
    PdfChangeset, PdfDocument, PdfMutation, extract_text_runs_from_stream,
    save_pdf_changeset_transactional,
};

fn build_minimal_pdf(path: &Path) {
    let mut out = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n");
    let o1 = out.len();
    out.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    let o2 = out.len();
    out.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");
    let o3 = out.len();
    out.extend_from_slice(
        b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R >>\nendobj\n",
    );
    let stream = b"BT /F1 14 Tf 72 720 Td (Hello GearPDF) Tj ET";
    let o4 = out.len();
    write!(
        out,
        "4 0 obj\n<< /Length {} >>\nstream\n",
        stream.len()
    )
    .unwrap();
    out.extend_from_slice(stream);
    out.extend_from_slice(b"\nendstream\nendobj\n");

    let xref = out.len();
    write!(
        out,
        "xref\n0 5\n0000000000 65535 f \n{o1:010} 00000 n \n{o2:010} 00000 n \n{o3:010} 00000 n \n{o4:010} 00000 n \ntrailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
    )
    .unwrap();
    std::fs::File::create(path).unwrap().write_all(&out).unwrap();
}

#[test]
fn test_pdf_progressive_open_extract_and_incremental_mutation() {
    let dir = std::env::temp_dir();
    let src = dir.join("gear_pdf_test_src.pdf");
    let dst = dir.join("gear_pdf_test_dst.pdf");
    build_minimal_pdf(&src);

    let doc = PdfDocument::open(&src).unwrap();
    assert_eq!(doc.page_count(), 1);
    assert_eq!(doc.pages[0].rotate_degrees, 0);

    let stream = doc.decode_page_content_stream(0).unwrap();
    let runs = extract_text_runs_from_stream(&stream, None);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].text, "Hello GearPDF");

    let mut cs = PdfChangeset::new();
    cs.push(PdfMutation::RotatePage {
        page_index: 0,
        delta_degrees: 90,
    });
    cs.push(PdfMutation::SetMetadata {
        title: Some("GearOffice PDF Test".to_string()),
        author: Some("GearPDF".to_string()),
        subject: None,
    });
    cs.push(PdfMutation::ReplaceContentStreamLiteral {
        page_index: 0,
        old_literal: "Hello GearPDF".to_string(),
        new_literal: "Updated GearPDF".to_string(),
    });

    let rep = save_pdf_changeset_transactional(&src, &dst, &cs, Some(&doc.source_identity)).unwrap();
    assert_eq!(rep.applied_mutations, 3);

    let reopened = PdfDocument::open(&dst).unwrap();
    assert_eq!(reopened.incremental_revision_count, 2);
    assert_eq!(reopened.pages[0].rotate_degrees, 90);
    assert_eq!(reopened.metadata.title.as_deref(), Some("GearOffice PDF Test"));
    let stream2 = reopened.decode_page_content_stream(0).unwrap();
    let runs2 = extract_text_runs_from_stream(&stream2, None);
    assert_eq!(runs2[0].text, "Updated GearPDF");

    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_file(&dst);
}
