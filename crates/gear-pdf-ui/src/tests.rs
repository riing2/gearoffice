// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Synthetic tests for `gear-pdf-ui` 1.0 (NOT VERIFIED in SOURCE_ONLY mode).

use crate::session::{NativePdfSession, PdfEditOutcome};
use crate::viewer::{BoundedPageCache, PdfViewMode, PdfViewerController};
use gear_pdf::{PdfMutation, PdfRect, RedactionPlan, RedactionTarget};

fn make_minimal_pdf(text: &str) -> Vec<u8> {
    let stream = format!("BT\n/F1 12 Tf\n72 720 Td\n({text}) Tj\nET\n");
    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n");
    let off1 = pdf.len();
    pdf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    let off2 = pdf.len();
    pdf.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");
    let off3 = pdf.len();
    pdf.extend_from_slice(
        b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>\nendobj\n",
    );
    let off4 = pdf.len();
    pdf.extend_from_slice(
        format!(
            "4 0 obj\n<< /Length {} >>\nstream\n{}\nendstream\nendobj\n",
            stream.len(),
            stream
        )
        .as_bytes(),
    );
    let xref_off = pdf.len();
    pdf.extend_from_slice(
        format!(
            "xref\n0 5\n0000000000 65535 f \n{off1:010} 00000 n \n{off2:010} 00000 n \n{off3:010} 00000 n \n{off4:010} 00000 n \n"
        )
        .as_bytes(),
    );
    pdf.extend_from_slice(
        format!("trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref_off}\n%%EOF\n").as_bytes(),
    );
    pdf
}

#[test]
fn object_level_text_edit_replaces_source_and_supports_repeated_save() {
    let dir = std::env::temp_dir().join("gear_pdf_ui_test_edit");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("sample.pdf");
    std::fs::write(&path, make_minimal_pdf("Original Secret")).unwrap();

    let mut session = NativePdfSession::open(&path).unwrap();
    assert!(!session.privacy.send_pdf_to_ai_by_default);
    assert!(!session.privacy.log_confidential_content);

    // 1. Object-level text edit replaces true source operator (no ghost text!).
    let outcome = session
        .edit_text_object(0, 0, "Updated Public".to_string())
        .unwrap();
    assert!(matches!(outcome, PdfEditOutcome::AppliedObjectEdit { page_index: 0, .. }));
    session.save_transactional(None).unwrap();

    let objs = session.inspect_page_text_objects(0).unwrap();
    assert_eq!(objs.len(), 1);
    assert_eq!(objs[0].text, "Updated Public");

    // 2. Repeated save (Ctrl+S a second time with a rotation + highlight).
    session.queue_mutation(PdfMutation::RotatePage {
        page_index: 0,
        delta_degrees: 90,
    });
    session.queue_mutation(PdfMutation::AddHighlightAnnotation {
        page_index: 0,
        rect: PdfRect {
            llx: 72.0,
            lly: 715.0,
            urx: 180.0,
            ury: 732.0,
        },
        contents: Some("Reviewed".to_string()),
        color_rgb: [1.0, 1.0, 0.0],
    });
    session.save_transactional(None).unwrap();
    assert_eq!(session.doc.pages[0].rotate_degrees, 90);
    assert!(!session.is_dirty());

    // 3. Real redaction purges prior revisions and removes sensitive bytes from disk!
    let report = session
        .redact_and_save_transactional(
            None,
            &RedactionPlan {
                targets: vec![RedactionTarget::ExactText("Updated Public".to_string())],
                scrub_metadata: true,
                allow_invalidate_signatures: false,
            },
        )
        .unwrap();
    assert_eq!(report.removed_text_objects, 1);
    assert!(report.prior_revisions_purged);
    let final_bytes = std::fs::read(&path).unwrap();
    assert!(!String::from_utf8_lossy(&final_bytes).contains("Original Secret"));
    assert!(!String::from_utf8_lossy(&final_bytes).contains("Updated Public"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unsupported_unicode_edit_returns_annotation_mode_instead_of_faking_overlay() {
    let dir = std::env::temp_dir().join("gear_pdf_ui_test_annot_fallback");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("ascii_font.pdf");
    std::fs::write(&path, make_minimal_pdf("Hello")).unwrap();

    let mut session = NativePdfSession::open(&path).unwrap();
    let outcome = session
        .edit_text_object(0, 0, "Tiếng Việt".to_string())
        .unwrap();
    assert!(matches!(
        outcome,
        PdfEditOutcome::RequiresAnnotationMode { .. }
    ));
    assert!(!session.is_dirty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn viewer_virtualization_and_bounded_cache_work() {
    let mut cache = BoundedPageCache::new(64 * 1024);
    assert!(cache.is_empty());
    cache.insert(0, 1, Vec::new());
    assert_eq!(cache.len(), 1);
    cache.invalidate_page(0);
    assert!(cache.is_empty());

    let mut viewer = PdfViewerController::default();
    viewer.mode = PdfViewMode::ContinuousScroll;
    viewer.set_zoom_percent(150.0);
    assert_eq!(viewer.zoom_percent, 150.0);
}
