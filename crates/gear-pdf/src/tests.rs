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

/// Build a synthetic multi-page PDF with text, vector paths, and an embedded raster image
/// to verify GearPDF 3.0 lazy rendering, 500-page virtualization, and cancellation (§3, §4, §11).
fn build_multipage_pdf(path: &Path, page_count: usize) {
    let mut out = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets: Vec<usize> = Vec::new();

    // Obj 1: Catalog
    offsets.push(out.len());
    out.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");

    // Obj 2: Pages (placeholder offset recorded later after Kids built)
    let mut kids = String::new();
    for i in 0..page_count {
        let page_obj_num = 5 + i * 2;
        kids.push_str(&format!("{page_obj_num} 0 R "));
    }
    offsets.push(out.len());
    write!(
        out,
        "2 0 obj\n<< /Type /Pages /Kids [{kids}] /Count {page_count} >>\nendobj\n"
    )
    .unwrap();

    // Obj 3: Helvetica Font
    offsets.push(out.len());
    out.extend_from_slice(
        b"3 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n",
    );

    // Obj 4: 2x2 RGB Image XObject
    let img_raw = [220u8, 40, 40, 40, 220, 40, 40, 40, 220, 200, 200, 40];
    offsets.push(out.len());
    write!(
        out,
        "4 0 obj\n<< /Type /XObject /Subtype /Image /Width 2 /Height 2 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Length {} >>\nstream\n",
        img_raw.len()
    )
    .unwrap();
    out.extend_from_slice(&img_raw);
    out.extend_from_slice(b"\nendstream\nendobj\n");

    for i in 0..page_count {
        let page_obj_num = 5 + i * 2;
        let stm_obj_num = page_obj_num + 1;
        offsets.push(out.len());
        write!(
            out,
            "{page_obj_num} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> /XObject << /Im1 4 0 R >> >> /Contents {stm_obj_num} 0 R >>\nendobj\n"
        )
        .unwrap();

        let stm = format!(
            "q 0.1 0.3 0.8 rg 50 700 200 40 re f Q\nBT /F1 14 Tf 72 720 Td (GearPDF Page {}) Tj ET\nq 60 0 0 60 400 650 cm /Im1 Do Q\n",
            i + 1
        );
        offsets.push(out.len());
        write!(
            out,
            "{stm_obj_num} 0 obj\n<< /Length {} >>\nstream\n{stm}\nendstream\nendobj\n",
            stm.len()
        )
        .unwrap();
    }

    let xref = out.len();
    let total = offsets.len() + 1;
    write!(out, "xref\n0 {total}\n0000000000 65535 f \n").unwrap();
    for off in offsets {
        write!(out, "{off:010} 00000 n \n").unwrap();
    }
    write!(
        out,
        "trailer\n<< /Size {total} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
    )
    .unwrap();
    std::fs::File::create(path).unwrap().write_all(&out).unwrap();
}

#[test]
fn test_gear_pdf_3_0_native_renderer_500_pages_lazy_and_cancellation() {
    use std::sync::atomic::AtomicBool;
    use crate::GearPdfDrawOp;

    let path = std::env::temp_dir().join("gear_pdf_3_0_500pages.pdf");
    build_multipage_pdf(&path, 500);

    let doc = PdfDocument::open(&path).expect("open 500-page PDF lazily");
    assert_eq!(doc.page_count(), 500);
    assert!(
        doc.capabilities.native_render_supported,
        "GearPDF 3.0 must enable native_render_supported when hayro-interpret parses cleanly"
    );

    // Lazily render ONLY page 0 and page 499 (never rasterizing all 500 pages!).
    let dl0 = doc.render_page_native(0, None).expect("render page 0");
    assert!(!dl0.cancelled);
    assert!(dl0.plain_text().contains("GearPDF Page 1"), "got: {}", dl0.plain_text());
    assert!(dl0.ops.iter().any(|op| matches!(op, GearPdfDrawOp::Path { .. })), "must emit vector path");
    assert!(dl0.ops.iter().any(|op| matches!(op, GearPdfDrawOp::Image { width: 2, height: 2, .. })), "must emit decoded image");

    let dl499 = doc.render_page_native(499, None).expect("render page 499");
    assert!(dl499.plain_text().contains("GearPDF Page 500"), "got: {}", dl499.plain_text());

    // Cooperative cancellation stops rendering immediately.
    let cancel = AtomicBool::new(true);
    let dl_cancelled = doc.render_page_native(250, Some(&cancel)).expect("cancelled render");
    assert!(dl_cancelled.cancelled);

    let _ = std::fs::remove_file(&path);
}
