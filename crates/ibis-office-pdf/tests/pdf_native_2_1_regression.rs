//! GearPDF Native 2.1 Synthetic Regression Suite (§17 & §18: Cases A–L).
//!
//! Uses 100% synthetic PDF fixtures (zero real/sensitive documents) and verifies actual
//! serialized PDF container structure, `/Annots`, content streams, and cross-revisions.

use ibis_office_pdf::engine::{
    PageContentKind, PdfEditSession, PdfObjectDeletionFilter, PdfObjectKind,
};
use ibis_office_pdf::stream_edit::{
    PdfSavePolicy, apply_session_to_pdf_bytes_with_policy, extract_page_stream_info_from_bytes,
};
use ibis_office_pdf::PdfViewerState;
use ibis_pdf::container::{PdfContainer, SaveMode};
use ibis_pdf::cos::{CosDict, CosObj, CosString, StreamData};
use ibis_pdf::scene::collect_pages;

/// Creates a valid minimal 1-page PDF container from raw PDF 1.4 bytes.
fn base_pdf_container() -> PdfContainer {
    let mut out = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets = Vec::new();
    let objs: &[&[u8]] = &[
        b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n",
        b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n",
        b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << >> >>\nendobj\n",
        b"4 0 obj\n<< /Length 0 >>\nstream\n\nendstream\nendobj\n",
    ];
    for o in objs {
        offsets.push(out.len());
        out.extend_from_slice(o);
    }
    let xref_pos = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n", objs.len() + 1).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for off in offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
            objs.len() + 1
        )
        .as_bytes(),
    );
    PdfContainer::from_bytes(out).expect("base pdf container")
}

/// Build a valid minimal synthetic PDF with 1 page containing text, two independent raster
/// images (`/Im1`, `/Im2`), and an optional `/Subtype /Stamp` annotation + `/FT /Sig` widget.
fn build_synthetic_pdf(
    text: &str,
    with_two_images: bool,
    with_stamp_annot: bool,
    with_sig_widget: bool,
) -> Vec<u8> {
    let mut c = base_pdf_container();
    let pages = collect_pages(&mut c).expect("collect pages");
    let page_id = pages[0].object_id;
    let (root_id, mut catalog) = c.catalog().expect("catalog");
    let mut page_dict = c
        .resolve(page_id)
        .expect("page")
        .as_dict()
        .cloned()
        .expect("page dict");

    // Font resource
    let mut font_dict = CosDict::new();
    font_dict.set(b"Type".to_vec(), CosObj::Name(b"Font".to_vec()));
    font_dict.set(b"Subtype".to_vec(), CosObj::Name(b"Type1".to_vec()));
    font_dict.set(b"BaseFont".to_vec(), CosObj::Name(b"Helvetica".to_vec()));
    let font_id = c.alloc_object(CosObj::Dict(font_dict));

    let mut font_res = CosDict::new();
    font_res.set(b"F1".to_vec(), CosObj::Ref(font_id));

    let mut xobj_res = CosDict::new();
    let mut stream = format!("BT /F1 14 Tf 72 720 Td ({text}) Tj ET\n");

    if with_two_images {
        for (name, x_pos) in [(b"Im1".as_slice(), 72), (b"Im2".as_slice(), 300)] {
            let mut img_dict = CosDict::new();
            img_dict.set(b"Type".to_vec(), CosObj::Name(b"XObject".to_vec()));
            img_dict.set(b"Subtype".to_vec(), CosObj::Name(b"Image".to_vec()));
            img_dict.set(b"Width".to_vec(), CosObj::Int(2));
            img_dict.set(b"Height".to_vec(), CosObj::Int(2));
            img_dict.set(b"ColorSpace".to_vec(), CosObj::Name(b"DeviceRGB".to_vec()));
            img_dict.set(b"BitsPerComponent".to_vec(), CosObj::Int(8));
            let raw = vec![200u8; 12];
            img_dict.set(b"Length".to_vec(), CosObj::Int(raw.len() as i64));
            let img_id = c.alloc_object(CosObj::Stream {
                dict: img_dict,
                data: StreamData::Owned {
                    bytes: raw,
                    encoded: false,
                },
            });
            xobj_res.set(name.to_vec(), CosObj::Ref(img_id));
            let n_str = std::str::from_utf8(name).unwrap();
            stream.push_str(&format!("q 80 0 0 80 {x_pos} 500 cm /{n_str} Do Q\n"));
        }
    }

    let mut stm_dict = CosDict::new();
    stm_dict.set(b"Length".to_vec(), CosObj::Int(stream.len() as i64));
    let stm_id = c.alloc_object(CosObj::Stream {
        dict: stm_dict,
        data: StreamData::Owned {
            bytes: stream.into_bytes(),
            encoded: false,
        },
    });

    let mut resources = CosDict::new();
    resources.set(b"Font".to_vec(), CosObj::Dict(font_res));
    if with_two_images {
        resources.set(b"XObject".to_vec(), CosObj::Dict(xobj_res));
    }

    let mut annots = Vec::new();
    if with_stamp_annot {
        let mut stamp = CosDict::new();
        stamp.set(b"Type".to_vec(), CosObj::Name(b"Annot".to_vec()));
        stamp.set(b"Subtype".to_vec(), CosObj::Name(b"Stamp".to_vec()));
        stamp.set(b"Name".to_vec(), CosObj::Name(b"Approved".to_vec()));
        stamp.set(
            b"Rect".to_vec(),
            CosObj::Array(vec![
                CosObj::Real(400.0),
                CosObj::Real(600.0),
                CosObj::Real(520.0),
                CosObj::Real(660.0),
            ]),
        );
        let stamp_id = c.alloc_object(CosObj::Dict(stamp));
        annots.push(CosObj::Ref(stamp_id));
    }

    let mut acro_fields = Vec::new();
    if with_sig_widget {
        let mut sig_val = CosDict::new();
        sig_val.set(b"Type".to_vec(), CosObj::Name(b"Sig".to_vec()));
        sig_val.set(
            b"Name".to_vec(),
            CosObj::Str(CosString::Literal(b"Synthetic Signer".to_vec())),
        );
        let sig_val_id = c.alloc_object(CosObj::Dict(sig_val));

        let mut widget = CosDict::new();
        widget.set(b"Type".to_vec(), CosObj::Name(b"Annot".to_vec()));
        widget.set(b"Subtype".to_vec(), CosObj::Name(b"Widget".to_vec()));
        widget.set(b"FT".to_vec(), CosObj::Name(b"Sig".to_vec()));
        widget.set(b"V".to_vec(), CosObj::Ref(sig_val_id));
        widget.set(
            b"Rect".to_vec(),
            CosObj::Array(vec![
                CosObj::Real(100.0),
                CosObj::Real(100.0),
                CosObj::Real(260.0),
                CosObj::Real(160.0),
            ]),
        );
        let widget_id = c.alloc_object(CosObj::Dict(widget));
        annots.push(CosObj::Ref(widget_id));
        acro_fields.push(CosObj::Ref(widget_id));
    }

    page_dict.set(b"Resources".to_vec(), CosObj::Dict(resources));
    page_dict.set(b"Contents".to_vec(), CosObj::Ref(stm_id));
    if !annots.is_empty() {
        page_dict.set(b"Annots".to_vec(), CosObj::Array(annots));
    }
    c.set_object(page_id, CosObj::Dict(page_dict));

    if with_sig_widget {
        let mut acro = CosDict::new();
        acro.set(b"SigFlags".to_vec(), CosObj::Int(3));
        acro.set(b"Fields".to_vec(), CosObj::Array(acro_fields));
        let acro_id = c.alloc_object(CosObj::Dict(acro));
        catalog.set(b"AcroForm".to_vec(), CosObj::Ref(acro_id));
        c.set_object(root_id, CosObj::Dict(catalog));
    }

    c.save(SaveMode::FullRewrite).expect("synthetic pdf save")
}

/// Build a flattened full-page scanned PDF (no text layer, single full-page image covering > 90% area).
fn build_flattened_scan_pdf() -> Vec<u8> {
    let mut c = base_pdf_container();
    let pages = collect_pages(&mut c).expect("collect pages");
    let page_id = pages[0].object_id;
    let mut page_dict = c
        .resolve(page_id)
        .expect("page")
        .as_dict()
        .cloned()
        .expect("page dict");

    let mut img_dict = CosDict::new();
    img_dict.set(b"Type".to_vec(), CosObj::Name(b"XObject".to_vec()));
    img_dict.set(b"Subtype".to_vec(), CosObj::Name(b"Image".to_vec()));
    img_dict.set(b"Width".to_vec(), CosObj::Int(2));
    img_dict.set(b"Height".to_vec(), CosObj::Int(2));
    img_dict.set(b"ColorSpace".to_vec(), CosObj::Name(b"DeviceRGB".to_vec()));
    img_dict.set(b"BitsPerComponent".to_vec(), CosObj::Int(8));
    let raw = vec![180u8; 12];
    img_dict.set(b"Length".to_vec(), CosObj::Int(raw.len() as i64));
    let img_id = c.alloc_object(CosObj::Stream {
        dict: img_dict,
        data: StreamData::Owned {
            bytes: raw,
            encoded: false,
        },
    });
    let mut xobj_res = CosDict::new();
    xobj_res.set(b"Scan1".to_vec(), CosObj::Ref(img_id));
    let mut resources = CosDict::new();
    resources.set(b"XObject".to_vec(), CosObj::Dict(xobj_res));

    let stream = b"q 600 0 0 780 6 6 cm /Scan1 Do Q\n".to_vec();
    let mut stm_dict = CosDict::new();
    stm_dict.set(b"Length".to_vec(), CosObj::Int(stream.len() as i64));
    let stm_id = c.alloc_object(CosObj::Stream {
        dict: stm_dict,
        data: StreamData::Owned {
            bytes: stream,
            encoded: false,
        },
    });

    page_dict.set(b"Resources".to_vec(), CosObj::Dict(resources));
    page_dict.set(b"Contents".to_vec(), CosObj::Ref(stm_id));
    c.set_object(page_id, CosObj::Dict(page_dict));

    c.save(SaveMode::FullRewrite).expect("scan pdf save")
}

#[test]
fn case_a_b_c_edit_save_rebind_and_repeated_ctrl_s() {
    let original = build_synthetic_pdf("Hello GearOffice", false, false, false);
    let mut viewer = PdfViewerState::open(original.clone()).expect("open");
    let scene = viewer.page_scene(0).expect("scene");
    let stream_info = extract_page_stream_info_from_bytes(&original, 0).expect("stream info");

    // First edit -> Save (Case A & B)
    let mut session = PdfEditSession::new();
    session.analyze_page_with_stream_info(0, &scene, &stream_info);
    assert!(!session.pages[&0].text_blocks.is_empty());
    session.pages.get_mut(&0).unwrap().text_blocks[0].edited_text = "Updated First Save".to_string();
    assert!(session.has_modifications());

    let save1 = apply_session_to_pdf_bytes_with_policy(&original, &session, PdfSavePolicy::Strict)
        .expect("save 1 must succeed");
    let info1 = extract_page_stream_info_from_bytes(&save1.bytes, 0).expect("reopen 1");
    let text1: String = info1.text_spans.iter().map(|s| s.decoded_text.as_str()).collect();
    assert!(text1.contains("Updated First Save"), "expected updated text, got: {text1}");
    assert!(!text1.contains("Hello GearOffice"), "old text must not remain underneath: {text1}");

    // Rebind after Save -> Second edit -> Repeated Ctrl+S (Case C)
    let mut viewer2 = PdfViewerState::open(save1.bytes.clone()).expect("reopen viewer");
    session.rebind_after_save(viewer2.protection_status());
    assert!(!session.has_modifications(), "session must be clean after rebind");

    let scene2 = viewer2.page_scene(0).expect("scene 2");
    session.analyze_page_with_stream_info(0, &scene2, &info1);
    session.pages.get_mut(&0).unwrap().text_blocks[0].edited_text = "Second Ctrl+S Save".to_string();
    let save2 = apply_session_to_pdf_bytes_with_policy(&save1.bytes, &session, PdfSavePolicy::Strict)
        .expect("save 2 must succeed");

    let info2 = extract_page_stream_info_from_bytes(&save2.bytes, 0).expect("reopen 2");
    let text2: String = info2.text_spans.iter().map(|s| s.decoded_text.as_str()).collect();
    assert!(text2.contains("Second Ctrl+S Save"), "expected second save text, got: {text2}");
    assert!(!text2.contains("Updated First Save"), "first save text must not linger: {text2}");
}

#[test]
fn case_d_e_f_explicit_stamp_vs_image_deletion_and_undo_redo() {
    let original = build_synthetic_pdf("Contract Text Preserved", true, true, false);
    let mut viewer = PdfViewerState::open(original.clone()).expect("open");
    let scene = viewer.page_scene(0).expect("scene");
    let stream_info = extract_page_stream_info_from_bytes(&original, 0).expect("stream info");

    let mut session = PdfEditSession::new();
    session.analyze_page_with_stream_info(0, &scene, &stream_info);

    let objects = &session.pages[&0].stamps;
    let stamp_ids: Vec<usize> = objects
        .iter()
        .filter(|o| o.kind == PdfObjectKind::StampAnnotation)
        .map(|o| o.id)
        .collect();
    let image_ids: Vec<usize> = objects
        .iter()
        .filter(|o| o.kind == PdfObjectKind::RasterImage)
        .map(|o| o.id)
        .collect();
    assert_eq!(stamp_ids.len(), 1, "must detect exactly 1 StampAnnotation");
    assert_eq!(image_ids.len(), 2, "must detect exactly 2 independent RasterImages");

    // Case D: Select both stamp and image 0, delete ONLY StampsOnly -> both images preserved!
    session.select_object(0, stamp_ids[0], false);
    session.select_object(0, image_ids[0], true);
    let rep_d = session.delete_selected_objects(PdfObjectDeletionFilter::StampsOnly);
    assert_eq!(rep_d.deleted_stamps, 1);
    assert_eq!(rep_d.deleted_images, 0);

    let saved_d = apply_session_to_pdf_bytes_with_policy(&original, &session, PdfSavePolicy::Strict)
        .expect("save case D");
    let info_d = extract_page_stream_info_from_bytes(&saved_d.bytes, 0).expect("reopen D");
    assert!(info_d.annotations.is_empty(), "selected stamp annotation must be removed");
    assert_eq!(info_d.image_dos.len(), 2, "BOTH unrelated images must be preserved!");
    let txt_d: String = info_d.text_spans.iter().map(|s| s.decoded_text.as_str()).collect();
    assert!(txt_d.contains("Contract Text Preserved"), "text must be preserved!");

    // Undo Case D -> Case E: Delete ONLY selected Image #1 -> Stamp & Image #2 preserved!
    assert!(session.undo());
    session.select_object(0, stamp_ids[0], false);
    session.select_object(0, image_ids[0], true);
    let rep_e = session.delete_selected_objects(PdfObjectDeletionFilter::ImagesOnly);
    assert_eq!(rep_e.deleted_stamps, 0);
    assert_eq!(rep_e.deleted_images, 1);

    let saved_e = apply_session_to_pdf_bytes_with_policy(&original, &session, PdfSavePolicy::Strict)
        .expect("save case E");
    let info_e = extract_page_stream_info_from_bytes(&saved_e.bytes, 0).expect("reopen E");
    assert_eq!(info_e.annotations.len(), 1, "stamp annotation must be preserved!");
    assert_eq!(info_e.image_dos.len(), 1, "unselected image #2 must be preserved!");

    // Case F: Undo -> Multi-select Stamp + Image #1 -> Delete BOTH -> Undo -> Redo!
    assert!(session.undo());
    session.select_object(0, stamp_ids[0], false);
    session.select_object(0, image_ids[0], true);
    let rep_f = session.delete_selected_objects(PdfObjectDeletionFilter::StampsAndImages);
    assert_eq!(rep_f.deleted_stamps, 1);
    assert_eq!(rep_f.deleted_images, 1);

    assert!(session.undo());
    assert!(!session.pages[&0].stamps.iter().any(|s| s.deleted), "Undo must restore both");
    assert!(session.redo());
    let saved_f = apply_session_to_pdf_bytes_with_policy(&original, &session, PdfSavePolicy::Strict)
        .expect("save case F");
    let info_f = extract_page_stream_info_from_bytes(&saved_f.bytes, 0).expect("reopen F");
    assert!(info_f.annotations.is_empty(), "stamp removed after Redo");
    assert_eq!(info_f.image_dos.len(), 1, "only unselected image #2 remains after Redo");
}

#[test]
fn case_g_flattened_scan_preserves_original_and_has_no_independent_objects() {
    let scan_bytes = build_flattened_scan_pdf();
    let mut viewer = PdfViewerState::open(scan_bytes.clone()).expect("open scan");
    let scene = viewer.page_scene(0).expect("scan scene");
    let stream_info = extract_page_stream_info_from_bytes(&scan_bytes, 0).expect("scan stream");

    let mut session = PdfEditSession::new();
    session.analyze_page_with_stream_info(0, &scene, &stream_info);
    assert_eq!(session.pages[&0].kind, PageContentKind::ScannedImageOnly);
    assert!(
        session.pages[&0].stamps.is_empty(),
        "flattened full-page scan must NEVER be misclassified as a removable stamp/image"
    );
}

#[test]
fn case_h_and_j_signed_pdf_authenticity_guard_and_unsigned_copy() {
    let signed = build_synthetic_pdf("Official Signed Text", false, true, true);
    let mut viewer = PdfViewerState::open(signed.clone()).expect("open signed");
    let scene = viewer.page_scene(0).expect("scene");
    let stream_info = extract_page_stream_info_from_bytes(&signed, 0).expect("stream info");

    let mut session = PdfEditSession::new();
    session.protection = viewer.protection_status();
    assert!(session.protection.is_signed, "must detect digital signature");
    session.analyze_page_with_stream_info(0, &scene, &stream_info);

    let sig_obj = session.pages[&0]
        .stamps
        .iter()
        .find(|o| o.kind == PdfObjectKind::DigitalSignatureField)
        .expect("must classify /FT /Sig as DigitalSignatureField");
    let sig_id = sig_obj.id;

    // Attempt to delete DigitalSignatureField -> MUST be refused!
    session.select_object(0, sig_id, false);
    let rep = session.delete_selected_objects(PdfObjectDeletionFilter::StampsAndImages);
    assert_eq!(rep.total_deleted(), 0);
    assert_eq!(rep.skipped_signatures, 1);
    assert!(rep.notice.is_some());

    // Edit text and attempt Strict Save -> MUST FAIL, preserving unsaved edits (Case H & J)!
    session.pages.get_mut(&0).unwrap().text_blocks[0].edited_text = "Modified Copy".to_string();
    let strict_res = apply_session_to_pdf_bytes_with_policy(&signed, &session, PdfSavePolicy::Strict);
    assert!(strict_res.is_err(), "Strict save over signed PDF must be blocked");
    assert!(session.has_modifications(), "unsaved edits must remain intact after failed save");

    // Explicit SaveUnsignedCopy (Save As to new file) -> succeeds while original bytes stay intact!
    let copy_res =
        apply_session_to_pdf_bytes_with_policy(&signed, &session, PdfSavePolicy::SaveUnsignedCopy)
            .expect("SaveUnsignedCopy must succeed");
    let mut check = PdfContainer::from_bytes(copy_res.bytes.clone()).expect("valid PDF");
    assert_eq!(collect_pages(&mut check).expect("pages").len(), 1);
    let info_copy = extract_page_stream_info_from_bytes(&copy_res.bytes, 0).expect("reopen copy");
    let txt: String = info_copy.text_spans.iter().map(|s| s.decoded_text.as_str()).collect();
    assert!(txt.contains("Modified Copy"));
}

#[test]
fn case_2_2_dual_session_both_dirty_returns_explicit_conflict() {
    use ibis_office_shell::native_pdf::{PdfSaveOwner, resolve_pdf_save_ownership};

    // Both UI session AND NativePdfSession dirty -> MUST fail with conflict error!
    let conflict = resolve_pdf_save_ownership(true, true);
    assert!(
        conflict.is_err(),
        "both sessions dirty must return explicit conflict instead of dropping one changeset"
    );
    assert_eq!(
        resolve_pdf_save_ownership(false, true),
        Ok(PdfSaveOwner::NativeSession)
    );
    assert_eq!(
        resolve_pdf_save_ownership(true, false),
        Ok(PdfSaveOwner::UiSession)
    );
    assert_eq!(
        resolve_pdf_save_ownership(false, false),
        Ok(PdfSaveOwner::UiSession)
    );
}

#[test]
fn case_2_2_post_save_reload_failure_is_surfaced_and_prevents_duplicate_mutations() {
    let original = build_synthetic_pdf("Reload Test Original", false, false, false);
    let mut viewer = PdfViewerState::open(original.clone()).expect("open");
    let scene = viewer.page_scene(0).expect("scene");
    let stream_info = extract_page_stream_info_from_bytes(&original, 0).expect("stream");

    let mut session = PdfEditSession::new();
    session.analyze_page_with_stream_info(0, &scene, &stream_info);
    session.pages.get_mut(&0).unwrap().text_blocks[0].edited_text = "Saved On Disk".to_string();

    let saved = apply_session_to_pdf_bytes_with_policy(&original, &session, PdfSavePolicy::Strict)
        .expect("disk save succeeds");
    // Simulate a viewer reload failure with corrupted bytes -> error MUST NOT be ignored.
    let reload_err = viewer.reload_pdf_bytes_dirty_pages(b"NOT-A-VALID-PDF".to_vec(), None);
    assert!(reload_err.is_err(), "reload failure must return Err");

    // Rebinding session after disk save clears pending edits so already-saved mutations are never re-applied!
    let existing_prot = session.protection.clone();
    session.rebind_after_save(existing_prot);
    assert!(!session.has_modifications());
    // Saved bytes on disk remain valid and contain the edited text.
    let verified = extract_page_stream_info_from_bytes(&saved.bytes, 0).expect("disk bytes valid");
    let txt: String = verified.text_spans.iter().map(|s| s.decoded_text.as_str()).collect();
    assert!(txt.contains("Saved On Disk"));
}

#[test]
fn case_2_2_large_independent_image_on_hybrid_page_is_classified_as_raster_image() {
    // 500x660 pt independent chart (~68% of 612x792 page) drawn AFTER native text on a hybrid page.
    let mut c = base_pdf_container();
    let pages = collect_pages(&mut c).expect("pages");
    let page_id = pages[0].object_id;
    let mut page_dict = c
        .resolve(page_id)
        .expect("page")
        .as_dict()
        .cloned()
        .expect("dict");

    let mut font_dict = CosDict::new();
    font_dict.set(b"Type".to_vec(), CosObj::Name(b"Font".to_vec()));
    font_dict.set(b"Subtype".to_vec(), CosObj::Name(b"Type1".to_vec()));
    font_dict.set(b"BaseFont".to_vec(), CosObj::Name(b"Helvetica".to_vec()));
    let font_id = c.alloc_object(CosObj::Dict(font_dict));
    let mut font_res = CosDict::new();
    font_res.set(b"F1".to_vec(), CosObj::Ref(font_id));

    let mut img_dict = CosDict::new();
    img_dict.set(b"Type".to_vec(), CosObj::Name(b"XObject".to_vec()));
    img_dict.set(b"Subtype".to_vec(), CosObj::Name(b"Image".to_vec()));
    img_dict.set(b"Width".to_vec(), CosObj::Int(2));
    img_dict.set(b"Height".to_vec(), CosObj::Int(2));
    img_dict.set(b"ColorSpace".to_vec(), CosObj::Name(b"DeviceRGB".to_vec()));
    img_dict.set(b"BitsPerComponent".to_vec(), CosObj::Int(8));
    let raw = vec![120u8; 12];
    img_dict.set(b"Length".to_vec(), CosObj::Int(raw.len() as i64));
    let img_id = c.alloc_object(CosObj::Stream {
        dict: img_dict,
        data: StreamData::Owned {
            bytes: raw,
            encoded: false,
        },
    });
    let mut xobj_res = CosDict::new();
    xobj_res.set(b"LargeChart".to_vec(), CosObj::Ref(img_id));

    let mut resources = CosDict::new();
    resources.set(b"Font".to_vec(), CosObj::Dict(font_res));
    resources.set(b"XObject".to_vec(), CosObj::Dict(xobj_res));

    let stream = b"BT /F1 14 Tf 72 750 Td (Report Title Above Chart) Tj ET\nq 500 0 0 660 56 60 cm /LargeChart Do Q\n".to_vec();
    let mut stm_dict = CosDict::new();
    stm_dict.set(b"Length".to_vec(), CosObj::Int(stream.len() as i64));
    let stm_id = c.alloc_object(CosObj::Stream {
        dict: stm_dict,
        data: StreamData::Owned {
            bytes: stream,
            encoded: false,
        },
    });

    page_dict.set(b"Resources".to_vec(), CosObj::Dict(resources));
    page_dict.set(b"Contents".to_vec(), CosObj::Ref(stm_id));
    c.set_object(page_id, CosObj::Dict(page_dict));
    let bytes = c.save(SaveMode::FullRewrite).expect("save");

    let mut viewer = PdfViewerState::open(bytes.clone()).expect("open");
    let scene = viewer.page_scene(0).expect("scene");
    let info = extract_page_stream_info_from_bytes(&bytes, 0).expect("info");

    let mut session = PdfEditSession::new();
    session.analyze_page_with_stream_info(0, &scene, &info);
    assert_eq!(session.pages[&0].kind, PageContentKind::EditableHybrid);
    let large_imgs: Vec<usize> = session.pages[&0]
        .stamps
        .iter()
        .filter(|o| o.kind == PdfObjectKind::RasterImage)
        .map(|o| o.id)
        .collect();
    assert_eq!(
        large_imgs.len(),
        1,
        "large independent image (~68% area) on hybrid page must be selectable as RasterImage"
    );

    // Deleting the large independent image must preserve the report title text!
    session.select_object(0, large_imgs[0], false);
    let rep = session.delete_selected_objects(PdfObjectDeletionFilter::ImagesOnly);
    assert_eq!(rep.deleted_images, 1);
    let saved = apply_session_to_pdf_bytes_with_policy(&bytes, &session, PdfSavePolicy::Strict)
        .expect("save");
    let after = extract_page_stream_info_from_bytes(&saved.bytes, 0).expect("reopen");
    assert!(after.image_dos.is_empty(), "large chart image removed");
    let txt: String = after.text_spans.iter().map(|s| s.decoded_text.as_str()).collect();
    assert!(txt.contains("Report Title Above Chart"), "text must remain intact");
}

#[test]
fn case_2_2_shared_form_xobject_across_two_pages_preserves_page_2() {
    let mut c = base_pdf_container();
    let pages = collect_pages(&mut c).expect("pages");
    let page1_id = pages[0].object_id;
    let (_, catalog) = c.catalog().expect("catalog");
    let pages_id = catalog.get(b"Pages").and_then(CosObj::as_ref).expect("pages ref");

    let mut font_dict = CosDict::new();
    font_dict.set(b"Type".to_vec(), CosObj::Name(b"Font".to_vec()));
    font_dict.set(b"Subtype".to_vec(), CosObj::Name(b"Type1".to_vec()));
    font_dict.set(b"BaseFont".to_vec(), CosObj::Name(b"Helvetica".to_vec()));
    let font_id = c.alloc_object(CosObj::Dict(font_dict));
    let mut font_res = CosDict::new();
    font_res.set(b"F1".to_vec(), CosObj::Ref(font_id));

    let mut form_res = CosDict::new();
    form_res.set(b"Font".to_vec(), CosObj::Dict(font_res));

    let form_stream = b"BT /F1 12 Tf 72 720 Td (Shared Header) Tj ET\n".to_vec();
    let mut form_dict = CosDict::new();
    form_dict.set(b"Type".to_vec(), CosObj::Name(b"XObject".to_vec()));
    form_dict.set(b"Subtype".to_vec(), CosObj::Name(b"Form".to_vec()));
    form_dict.set(
        b"BBox".to_vec(),
        CosObj::Array(vec![
            CosObj::Int(0),
            CosObj::Int(0),
            CosObj::Int(612),
            CosObj::Int(792),
        ]),
    );
    form_dict.set(b"Resources".to_vec(), CosObj::Dict(form_res));
    form_dict.set(b"Length".to_vec(), CosObj::Int(form_stream.len() as i64));
    let shared_form_id = c.alloc_object(CosObj::Stream {
        dict: form_dict,
        data: StreamData::Owned {
            bytes: form_stream,
            encoded: false,
        },
    });

    let mut xobj_res = CosDict::new();
    xobj_res.set(b"FmShared".to_vec(), CosObj::Ref(shared_form_id));
    let mut page_res = CosDict::new();
    page_res.set(b"XObject".to_vec(), CosObj::Dict(xobj_res));

    let invoke = b"q /FmShared Do Q\n".to_vec();
    let mut stm1_dict = CosDict::new();
    stm1_dict.set(b"Length".to_vec(), CosObj::Int(invoke.len() as i64));
    let stm1_id = c.alloc_object(CosObj::Stream {
        dict: stm1_dict,
        data: StreamData::Owned {
            bytes: invoke.clone(),
            encoded: false,
        },
    });
    let mut stm2_dict = CosDict::new();
    stm2_dict.set(b"Length".to_vec(), CosObj::Int(invoke.len() as i64));
    let stm2_id = c.alloc_object(CosObj::Stream {
        dict: stm2_dict,
        data: StreamData::Owned {
            bytes: invoke,
            encoded: false,
        },
    });

    let mut p1 = c.resolve(page1_id).expect("p1").as_dict().cloned().expect("dict");
    p1.set(b"Resources".to_vec(), CosObj::Dict(page_res.clone()));
    p1.set(b"Contents".to_vec(), CosObj::Ref(stm1_id));
    c.set_object(page1_id, CosObj::Dict(p1));

    let mut p2 = CosDict::new();
    p2.set(b"Type".to_vec(), CosObj::Name(b"Page".to_vec()));
    p2.set(b"Parent".to_vec(), CosObj::Ref(pages_id));
    p2.set(
        b"MediaBox".to_vec(),
        CosObj::Array(vec![
            CosObj::Int(0),
            CosObj::Int(0),
            CosObj::Int(612),
            CosObj::Int(792),
        ]),
    );
    p2.set(b"Resources".to_vec(), CosObj::Dict(page_res));
    p2.set(b"Contents".to_vec(), CosObj::Ref(stm2_id));
    let page2_id = c.alloc_object(CosObj::Dict(p2));

    let mut pages_dict = CosDict::new();
    pages_dict.set(b"Type".to_vec(), CosObj::Name(b"Pages".to_vec()));
    pages_dict.set(
        b"Kids".to_vec(),
        CosObj::Array(vec![CosObj::Ref(page1_id), CosObj::Ref(page2_id)]),
    );
    pages_dict.set(b"Count".to_vec(), CosObj::Int(2));
    c.set_object(pages_id, CosObj::Dict(pages_dict));

    let bytes = c.save(SaveMode::FullRewrite).expect("save 2-page shared form pdf");
    let mut viewer = PdfViewerState::open(bytes.clone()).expect("open");
    let scene0 = viewer.page_scene(0).expect("scene0");
    let info0 = extract_page_stream_info_from_bytes(&bytes, 0).expect("info0");

    let mut session = PdfEditSession::new();
    session.analyze_page_with_stream_info(0, &scene0, &info0);
    assert!(!session.pages[&0].text_blocks.is_empty());
    session.pages.get_mut(&0).unwrap().text_blocks[0].edited_text = "Page 1 Custom".to_string();

    let saved = apply_session_to_pdf_bytes_with_policy(&bytes, &session, PdfSavePolicy::Strict)
        .expect("save shared xobj");
    let after0 = extract_page_stream_info_from_bytes(&saved.bytes, 0).expect("after0");
    let after1 = extract_page_stream_info_from_bytes(&saved.bytes, 1).expect("after1");
    let txt0: String = after0.text_spans.iter().map(|s| s.decoded_text.as_str()).collect();
    let txt1: String = after1.text_spans.iter().map(|s| s.decoded_text.as_str()).collect();
    assert!(txt0.contains("Page 1 Custom"), "page 1 must be updated: {txt0}");
    assert!(txt1.contains("Shared Header"), "page 2 must preserve original shared Form XObject: {txt1}");
}

#[test]
fn case_signed_pdf_copy_workflow_preserves_original_and_enables_editing_on_unsigned_copy() {
    // 1. Normal PDF: direct Strict save allowed without Save Copy prompt.
    let normal = build_synthetic_pdf("Normal Doc", false, false, false);
    let viewer_norm = PdfViewerState::open(normal).expect("open normal");
    assert!(!viewer_norm.protection_status().requires_save_copy_for_edit());

    // 2. Stamp-annotated unsigned PDF: direct Strict save allowed without Save Copy prompt.
    let stamped = build_synthetic_pdf("Stamped Doc", true, true, false);
    let viewer_stamp = PdfViewerState::open(stamped).expect("open stamped");
    assert!(!viewer_stamp.protection_status().requires_save_copy_for_edit());

    // 3. Signed PDF with stamp + image: requires Save Copy, NEVER fakes valid signature on copy,
    //    and once rebound to the unsigned copy, normal edits + Strict Ctrl+S succeed!
    let signed = build_synthetic_pdf("Signed Contract", true, true, true);
    let mut viewer_sig = PdfViewerState::open(signed.clone()).expect("open signed");
    let prot = viewer_sig.protection_status();
    assert!(prot.is_signed && prot.requires_save_copy_for_edit());

    let scene = viewer_sig.page_scene(0).expect("scene");
    let info = extract_page_stream_info_from_bytes(&signed, 0).expect("info");
    let mut session = PdfEditSession::new();
    session.protection = prot;
    session.analyze_page_with_stream_info(0, &scene, &info);

    // Edit text + delete stamp annotation (leaving signature widget untouched).
    session.pages.get_mut(&0).unwrap().text_blocks[0].edited_text = "Edited Unsigned Copy".to_string();
    let stamp_id = session.pages[&0]
        .stamps
        .iter()
        .find(|o| o.kind == PdfObjectKind::StampAnnotation)
        .expect("stamp")
        .id;
    session.select_object(0, stamp_id, false);
    assert_eq!(
        session.delete_selected_objects(PdfObjectDeletionFilter::StampsOnly).deleted_stamps,
        1
    );

    // Direct overwrite (Strict) MUST fail with explicit signature message & preserve unsaved edits.
    let err = apply_session_to_pdf_bytes_with_policy(&signed, &session, PdfSavePolicy::Strict)
        .expect_err("direct overwrite of signed PDF must fail");
    assert!(err.to_string().contains("chữ ký số"));
    assert!(session.has_modifications(), "unsaved edits preserved on failed save");

    // Save As unsigned copy -> succeeds, strips signature (no fake valid signature), preserves original.
    let copy = apply_session_to_pdf_bytes_with_policy(&signed, &session, PdfSavePolicy::SaveUnsignedCopy)
        .expect("unsigned copy save succeeds");
    let mut viewer_copy = PdfViewerState::open(copy.bytes.clone()).expect("reopen copy");
    let copy_prot = viewer_copy.protection_status();
    assert!(
        !copy_prot.is_signed,
        "edited copy must NOT falsely report a valid digital signature"
    );
    assert!(!copy_prot.requires_save_copy_for_edit());

    // Rebind to unsigned copy -> subsequent edit + direct Strict Ctrl+S succeeds normally!
    session.rebind_after_save(copy_prot);
    let scene_copy = viewer_copy.page_scene(0).expect("copy scene");
    let info_copy = extract_page_stream_info_from_bytes(&copy.bytes, 0).expect("copy info");
    session.analyze_page_with_stream_info(0, &scene_copy, &info_copy);
    session.pages.get_mut(&0).unwrap().text_blocks[0].edited_text = "Follow-up Ctrl+S On Copy".to_string();
    let save2 = apply_session_to_pdf_bytes_with_policy(&copy.bytes, &session, PdfSavePolicy::Strict)
        .expect("Strict Ctrl+S on unsigned copy must succeed");
    let info2 = extract_page_stream_info_from_bytes(&save2.bytes, 0).expect("reopen save2");
    let txt2: String = info2.text_spans.iter().map(|s| s.decoded_text.as_str()).collect();
    assert!(txt2.contains("Follow-up Ctrl+S On Copy"));
}

#[test]
fn case_3_1_undo_after_save_dirty_checkpoint_and_page_invalidation() {
    let original = build_synthetic_pdf("Original Before Edit", false, false, false);
    let mut viewer = PdfViewerState::open(original.clone()).expect("open");
    let scene = viewer.page_scene(0).expect("scene");
    let info = extract_page_stream_info_from_bytes(&original, 0).expect("info");

    let mut session = PdfEditSession::new();
    session.analyze_page_with_stream_info(0, &scene, &info);
    assert!(!session.is_dirty_since_save());

    // 1. Edit text -> sync invalidates page 0 -> Save preserving Undo/Redo history!
    session.push_undo_snapshot();
    session.pages.get_mut(&0).unwrap().text_blocks[0].edited_text = "Edited Then Saved".to_string();
    assert!(session.is_dirty_since_save());
    assert_eq!(session.take_pages_needing_invalidation(), vec![0]);

    let saved1 = apply_session_to_pdf_bytes_with_policy(&original, &session, PdfSavePolicy::Strict)
        .expect("save 1");
    session.mark_saved_preserving_history(viewer.protection_status());
    assert!(!session.is_dirty_since_save(), "clean immediately after save");
    assert!(session.can_undo(), "Undo history MUST survive Save!");

    // 2. Undo AFTER Save -> reverts to original text, marks dirty again, AND invalidates page 0!
    assert!(session.undo());
    assert!(session.is_dirty_since_save(), "Undo past saved checkpoint must mark dirty");
    assert_eq!(
        session.take_pages_needing_invalidation(),
        vec![0],
        "Undo back to clean MUST STILL invalidate page 0 GPU/text cache!"
    );

    // 3. Save after Undo -> disk file restores original text cleanly!
    let saved_reverted =
        apply_session_to_pdf_bytes_with_policy(&original, &session, PdfSavePolicy::Strict)
            .expect("save reverted");
    let info_rev = extract_page_stream_info_from_bytes(&saved_reverted.bytes, 0).expect("reopen");
    let txt_rev: String = info_rev.text_spans.iter().map(|s| s.decoded_text.as_str()).collect();
    assert!(txt_rev.contains("Original Before Edit"));
    assert!(!txt_rev.contains("Edited Then Saved"));

    // 4. Redo back to saved1 checkpoint -> restores edited text & dirty state returns to false!
    assert!(session.redo());
    assert!(!session.is_dirty_since_save(), "Redo back to saved checkpoint must mark clean");
    let saved1_info = extract_page_stream_info_from_bytes(&saved1.bytes, 0).expect("saved1");
    let txt1: String = saved1_info.text_spans.iter().map(|s| s.decoded_text.as_str()).collect();
    assert!(txt1.contains("Edited Then Saved"));
}
