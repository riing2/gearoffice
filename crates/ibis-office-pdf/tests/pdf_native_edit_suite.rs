// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice.
//! Comprehensive Native PDF Content Editing Regression, Visual, Font Fidelity,
//! Layout Geometry, XObject, Image/Shape, Scan/OCR, and Signed-PDF Integrity Suite.

use ibis_office_pdf::PdfViewerState;
use ibis_office_pdf::engine::{
    AddedShapeObject, PageContentKind, PdfEditSession, PdfEditWarning, PdfShapeKind, PdfTextAlign,
    TextBlockKind,
};
use ibis_office_pdf::stream_edit::{
    PdfSavePolicy, apply_session_to_pdf_bytes, apply_session_to_pdf_bytes_with_policy,
    extract_page_stream_info_from_bytes, inspect_protection,
};
use ibis_pdf::container::PdfContainer;
use ibis_pdf::cos::{CosDict, CosObj, CosString, ObjectId, StreamData, write_cos};
use ibis_pdf::interpret::interpret_page_scene;
use ibis_pdf::scene::{DisplayCmd, PdfRect};

// ---------------------------------------------------------------------------
// Minimal Valid PDF Builder Helpers (ISO 32000-1)
// ---------------------------------------------------------------------------

struct MiniPdf {
    objects: Vec<(u32, CosObj)>,
    next_num: u32,
}

impl MiniPdf {
    fn new() -> Self {
        Self {
            objects: Vec::new(),
            next_num: 1,
        }
    }

    fn alloc(&mut self, obj: CosObj) -> ObjectId {
        let num = self.next_num;
        self.next_num += 1;
        self.objects.push((num, obj));
        ObjectId::new(num, 0)
    }

    fn reserve(&mut self) -> ObjectId {
        let num = self.next_num;
        self.next_num += 1;
        self.objects.push((num, CosObj::Null));
        ObjectId::new(num, 0)
    }

    fn set(&mut self, id: ObjectId, obj: CosObj) {
        if let Some(entry) = self.objects.iter_mut().find(|(n, _)| *n == id.num) {
            entry.1 = obj;
        }
    }

    fn add_stream(&mut self, mut dict: CosDict, plain: &[u8]) -> ObjectId {
        dict.set(b"Length".to_vec(), CosObj::Int(plain.len() as i64));
        self.alloc(CosObj::Stream {
            dict,
            data: StreamData::Owned {
                bytes: plain.to_vec(),
                encoded: false,
            },
        })
    }

    fn add_type1_font(&mut self, base_font: &[u8]) -> ObjectId {
        let mut d = CosDict::new();
        d.set(b"Type".to_vec(), CosObj::Name(b"Font".to_vec()));
        d.set(b"Subtype".to_vec(), CosObj::Name(b"Type1".to_vec()));
        d.set(b"BaseFont".to_vec(), CosObj::Name(base_font.to_vec()));
        d.set(b"Encoding".to_vec(), CosObj::Name(b"WinAnsiEncoding".to_vec()));
        self.alloc(CosObj::Dict(d))
    }

    fn add_rgb_image(&mut self, width: u32, height: u32, rgb: [u8; 3]) -> ObjectId {
        let mut raw = Vec::with_capacity((width * height * 3) as usize);
        for _ in 0..(width * height) {
            raw.extend_from_slice(&rgb);
        }
        let mut d = CosDict::new();
        d.set(b"Type".to_vec(), CosObj::Name(b"XObject".to_vec()));
        d.set(b"Subtype".to_vec(), CosObj::Name(b"Image".to_vec()));
        d.set(b"Width".to_vec(), CosObj::Int(width as i64));
        d.set(b"Height".to_vec(), CosObj::Int(height as i64));
        d.set(b"ColorSpace".to_vec(), CosObj::Name(b"DeviceRGB".to_vec()));
        d.set(b"BitsPerComponent".to_vec(), CosObj::Int(8));
        self.add_stream(d, &raw)
    }

    fn finish(self, root_id: ObjectId) -> Vec<u8> {
        use std::io::Write as _;
        let mut out = Vec::new();
        out.extend_from_slice(b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n");
        let mut offsets = vec![0usize; self.next_num as usize];
        for (num, obj) in &self.objects {
            offsets[*num as usize] = out.len();
            let _ = writeln!(out, "{num} 0 obj");
            write_cos(obj, &[], &mut out);
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref_off = out.len();
        let _ = writeln!(out, "xref\n0 {}", self.next_num);
        out.extend_from_slice(b"0000000000 65535 f \n");
        for num in 1..self.next_num {
            let _ = writeln!(out, "{:010} 00000 n ", offsets[num as usize]);
        }
        let mut trailer = CosDict::new();
        trailer.set(b"Size".to_vec(), CosObj::Int(self.next_num as i64));
        trailer.set(b"Root".to_vec(), CosObj::Ref(root_id));
        out.extend_from_slice(b"trailer\n");
        write_cos(&CosObj::Dict(trailer), &[], &mut out);
        let _ = write!(out, "\nstartxref\n{xref_off}\n%%EOF\n");
        out
    }
}

fn build_single_page_pdf(content: &str, base_font: &[u8], rotate: Option<i64>) -> Vec<u8> {
    let mut pdf = MiniPdf::new();
    let font_id = pdf.add_type1_font(base_font);
    let stm_id = pdf.add_stream(CosDict::new(), content.as_bytes());
    let pages_id = pdf.reserve();

    let mut fonts = CosDict::new();
    fonts.set(b"F1".to_vec(), CosObj::Ref(font_id));
    let mut res = CosDict::new();
    res.set(b"Font".to_vec(), CosObj::Dict(fonts));

    let mut page = CosDict::new();
    page.set(b"Type".to_vec(), CosObj::Name(b"Page".to_vec()));
    page.set(b"Parent".to_vec(), CosObj::Ref(pages_id));
    page.set(
        b"MediaBox".to_vec(),
        CosObj::Array(vec![
            CosObj::Int(0),
            CosObj::Int(0),
            CosObj::Int(595),
            CosObj::Int(842),
        ]),
    );
    if let Some(rot) = rotate {
        page.set(b"Rotate".to_vec(), CosObj::Int(rot));
    }
    page.set(b"Resources".to_vec(), CosObj::Dict(res));
    page.set(b"Contents".to_vec(), CosObj::Ref(stm_id));
    let page_id = pdf.alloc(CosObj::Dict(page));

    let mut pages = CosDict::new();
    pages.set(b"Type".to_vec(), CosObj::Name(b"Pages".to_vec()));
    pages.set(b"Kids".to_vec(), CosObj::Array(vec![CosObj::Ref(page_id)]));
    pages.set(b"Count".to_vec(), CosObj::Int(1));
    pdf.set(pages_id, CosObj::Dict(pages));

    let mut root = CosDict::new();
    root.set(b"Type".to_vec(), CosObj::Name(b"Catalog".to_vec()));
    root.set(b"Pages".to_vec(), CosObj::Ref(pages_id));
    let root_id = pdf.alloc(CosObj::Dict(root));
    pdf.finish(root_id)
}

fn analyze_pdf_session(pdf_bytes: &[u8]) -> (PdfViewerState, PdfEditSession) {
    let mut viewer = PdfViewerState::open(pdf_bytes.to_vec()).expect("open pdf");
    let mut session = PdfEditSession::new();
    session.protection = viewer.protection_status();
    let count = viewer.page_count();
    for p in 0..count {
        let scene = viewer.page_scene(p).expect("interpret page");
        let stream_info =
            extract_page_stream_info_from_bytes(pdf_bytes, p).unwrap_or_default();
        session.analyze_page_with_stream_info(p, &scene, &stream_info);
    }
    (viewer, session)
}

fn read_page_plain_text(pdf_bytes: &[u8], page_index: usize) -> String {
    let mut c = PdfContainer::from_bytes(pdf_bytes.to_vec()).expect("open container");
    let scene = interpret_page_scene(&mut c, page_index).expect("interpret scene");
    scene.text_index.plain_text()
}

fn read_raw_page_stream_text(pdf_bytes: &[u8], page_index: usize) -> String {
    let mut c = PdfContainer::from_bytes(pdf_bytes.to_vec()).expect("open container");
    let pages = ibis_pdf::scene::collect_pages(&mut c).expect("collect pages");
    let p_obj = c.resolve(pages[page_index].object_id).expect("resolve page");
    let p_dict = p_obj.as_dict().unwrap();
    let contents = p_dict.get(b"Contents").unwrap().clone();
    if let CosObj::Stream { dict, data } = c.deref(&contents).unwrap() {
        let decoded = c.decode_stream(&dict, &data).unwrap();
        return String::from_utf8_lossy(&decoded).into_owned();
    }
    String::new()
}

// ---------------------------------------------------------------------------
// 1. Regression: Old text completely gone, zero overlap, zero white-box cover!
// ---------------------------------------------------------------------------
#[test]
fn regression_edit_removes_old_text_completely_no_overlap_no_white_box() {
    let content = "\
q
0.82 0.91 0.99 rg
40 680 500 60 re f
Q
BT
/F1 16 Tf
0.1 0.2 0.5 rg
72 705 Td
(OLD_HEADER_TEXT) Tj
ET
BT
/F1 12 Tf
0 0 0 rg
72 100 Td
(UNTOUCHED_FOOTER) Tj
ET
";
    let orig = build_single_page_pdf(content, b"Helvetica-Bold", None);
    let (mut viewer, mut session) = analyze_pdf_session(&orig);

    let blk = session.pages[&0]
        .text_blocks
        .iter()
        .find(|b| b.original_text.contains("OLD_HEADER_TEXT"))
        .expect("find header block");
    assert_eq!(blk.font_family, "Arial");
    assert!(blk.bold);
    assert_eq!(blk.text_color, [26, 51, 128, 255]);
    let bid = blk.id;

    session.pages.get_mut(&0).unwrap().text_blocks[bid].edited_text =
        "NEW_CLEAN_TITLE".to_string();

    let saved = apply_session_to_pdf_bytes(&orig, &session).expect("apply edit");
    let extracted = read_page_plain_text(&saved, 0);
    assert!(
        extracted.contains("NEW_CLEAN_TITLE"),
        "new text missing: {extracted:?}"
    );
    assert!(
        !extracted.contains("OLD_HEADER_TEXT"),
        "STALE OLD TEXT STILL PRESENT: {extracted:?}"
    );
    assert!(
        extracted.contains("UNTOUCHED_FOOTER"),
        "untouched footer lost: {extracted:?}"
    );

    // Verify ZERO white rectangle cover-up was injected into content stream!
    let raw_stream = read_raw_page_stream_text(&saved, 0);
    assert!(
        !raw_stream.contains("1 1 1 rg"),
        "white-box cover-up detected in content stream:\n{raw_stream}"
    );
    assert!(
        !raw_stream.contains("OLD_HEADER_TEXT"),
        "old text literal still present in content stream:\n{raw_stream}"
    );

    // Verify colored blue background rectangle is still 100% intact in interpreted scene!
    let mut c_after = PdfContainer::from_bytes(saved.clone()).unwrap();
    let scene_after = interpret_page_scene(&mut c_after, 0).unwrap();
    let has_blue_bg = scene_after.display_list.iter().any(|cmd| {
        matches!(
            cmd,
            DisplayCmd::DrawPath {
                fill_rgba: Some([r, g, b, 255]),
                ..
            } if *r > 195 && *r < 220 && *g > 220 && *g < 245 && *b > 245
        )
    });
    assert!(has_blue_bg, "colored background path was lost or corrupted!");

    // Verify live viewer reload + search index synchronization!
    viewer.reload_pdf_bytes(saved).expect("reload viewer");
    viewer.run_find("OLD_HEADER_TEXT");
    assert_eq!(viewer.find_matches.len(), 0, "search still finds old text!");
    viewer.run_find("NEW_CLEAN_TITLE");
    assert_eq!(viewer.find_matches.len(), 1, "search failed to find new text!");
}

// ---------------------------------------------------------------------------
// 2. Surgical single-char & single-word replacement inside one Tj operator
// ---------------------------------------------------------------------------
#[test]
fn surgical_single_char_and_word_edit_preserves_prefix_and_suffix() {
    let content = "\
BT
/F1 12 Tf
72 700 Td
(Date: 2024-01-01 | Ref: A1) Tj
ET
";
    let orig = build_single_page_pdf(content, b"Times-Roman", None);
    let (mut viewer, mut session) = analyze_pdf_session(&orig);
    let scene = viewer.page_scene(0).unwrap();
    let stream_info = extract_page_stream_info_from_bytes(&orig, 0).unwrap();

    // Select ONLY the word "2024" (indices 6..=9 inside "Date: 2024-01-01 | Ref: A1").
    let plain = scene.text_index.plain_text();
    let start_idx = plain.find("2024").expect("locate 2024");
    let bid = session
        .select_or_create_block_from_range_with_stream(
            0,
            &scene,
            &stream_info,
            start_idx,
            start_idx + 3,
        )
        .expect("create sub-block");
    let block = session
        .pages
        .get_mut(&0)
        .unwrap()
        .text_blocks
        .iter_mut()
        .find(|b| b.id == bid)
        .unwrap();
    assert_eq!(block.original_text, "2024");
    block.edited_text = "2026".to_string();

    let saved = apply_session_to_pdf_bytes(&orig, &session).expect("apply word edit");
    let text_after = read_page_plain_text(&saved, 0);
    assert!(text_after.contains("Date:"), "prefix lost: {text_after:?}");
    assert!(text_after.contains("2026"), "replacement missing: {text_after:?}");
    assert!(!text_after.contains("2024"), "old word still present: {text_after:?}");
    assert!(text_after.contains("-01-01"), "suffix part 1 lost: {text_after:?}");
    assert!(text_after.contains("Ref: A1"), "suffix part 2 lost: {text_after:?}");

    // Now test single-character replacement ("1" -> "9" at end "A1" -> "A9").
    let (mut viewer2, mut session2) = analyze_pdf_session(&saved);
    let scene2 = viewer2.page_scene(0).unwrap();
    let stream_info2 = extract_page_stream_info_from_bytes(&saved, 0).unwrap();
    let plain2 = scene2.text_index.plain_text();
    let a1_idx = plain2.find("A1").expect("locate A1") + 1;
    let bid2 = session2
        .select_or_create_block_from_range_with_stream(0, &scene2, &stream_info2, a1_idx, a1_idx)
        .expect("create char sub-block");
    let b2 = session2
        .pages
        .get_mut(&0)
        .unwrap()
        .text_blocks
        .iter_mut()
        .find(|b| b.id == bid2)
        .unwrap();
    assert_eq!(b2.original_text, "1");
    b2.edited_text = "9".to_string();

    let saved2 = apply_session_to_pdf_bytes(&saved, &session2).expect("apply char edit");
    let text_after2 = read_page_plain_text(&saved2, 0);
    assert!(text_after2.contains("A9"), "single char edit failed: {text_after2:?}");
    assert!(!text_after2.contains("A1"), "old char still present: {text_after2:?}");
    assert!(text_after2.contains("2026"), "earlier edit lost: {text_after2:?}");
}

// ---------------------------------------------------------------------------
// 3. Consecutive Tj operators on one line advance Tm accurately (P0 bug fix!)
// ---------------------------------------------------------------------------
#[test]
fn consecutive_tj_operators_advance_tm_accurately_no_collision() {
    let content = "\
BT
/F1 12 Tf
72 700 Td
(Alpha ) Tj
(Beta ) Tj
(Gamma) Tj
ET
";
    let orig = build_single_page_pdf(content, b"Helvetica", None);
    let stream_info = extract_page_stream_info_from_bytes(&orig, 0).unwrap();
    assert_eq!(stream_info.text_spans.len(), 3);
    assert!(
        stream_info.text_spans[1].page_bounds.x0 > stream_info.text_spans[0].page_bounds.x0 + 20.0,
        "Tm did NOT advance after first Tj: {:?}",
        stream_info.text_spans
    );
    assert!(
        stream_info.text_spans[2].page_bounds.x0 > stream_info.text_spans[1].page_bounds.x0 + 18.0,
        "Tm did NOT advance after second Tj: {:?}",
        stream_info.text_spans
    );

    // Edit ONLY the middle operator "(Beta )" -> "(Delta )".
    let (mut viewer, mut session) = analyze_pdf_session(&orig);
    let scene = viewer.page_scene(0).unwrap();
    let plain = scene.text_index.plain_text();
    let start = plain.find("Beta").expect("find Beta");
    let bid = session
        .select_or_create_block_from_range_with_stream(0, &scene, &stream_info, start, start + 3)
        .expect("select Beta");
    session
        .pages
        .get_mut(&0)
        .unwrap()
        .text_blocks
        .iter_mut()
        .find(|b| b.id == bid)
        .unwrap()
        .edited_text = "Delta".to_string();

    let saved = apply_session_to_pdf_bytes(&orig, &session).expect("apply edit");
    let after = read_page_plain_text(&saved, 0);
    assert!(after.contains("Alpha"), "Alpha lost: {after:?}");
    assert!(after.contains("Delta"), "Delta missing: {after:?}");
    assert!(after.contains("Gamma"), "Gamma lost: {after:?}");
    assert!(!after.contains("Beta"), "Beta still present: {after:?}");
}

// ---------------------------------------------------------------------------
// 4. Longer, shorter, multi-line text, alignment, and overlap detection
// ---------------------------------------------------------------------------
#[test]
fn edit_longer_shorter_multiline_alignment_and_overlap_warning() {
    let content = "\
BT
/F1 12 Tf
72 700 Td (Short) Tj
140 0 Td (NeighborCol) Tj
-140 -40 Td (Very Long Original Sentence Here) Tj
0 -60 Td (Centered Heading) Tj
ET
";
    let orig = build_single_page_pdf(content, b"Times-Roman", None);
    let (_, mut session) = analyze_pdf_session(&orig);

    let layer = session.pages.get_mut(&0).unwrap();
    // 1. Expand "Short" so it triggers neighbor overlap warning against "NeighborCol"
    let b_short = layer
        .text_blocks
        .iter_mut()
        .find(|b| b.original_text == "Short")
        .unwrap();
    b_short.edited_text = "Much Longer Replacement Exceeding Gap".to_string();

    // 2. Shrink long sentence to short word
    let b_long = layer
        .text_blocks
        .iter_mut()
        .find(|b| b.original_text.contains("Very Long Original"))
        .unwrap();
    b_long.edited_text = "Brief".to_string();

    // 3. Multi-line centered block
    let b_center = layer
        .text_blocks
        .iter_mut()
        .find(|b| b.original_text == "Centered Heading")
        .unwrap();
    b_center.align = PdfTextAlign::Center;
    b_center.edited_text = "Line One\nLine Two".to_string();

    let applied = apply_session_to_pdf_bytes_with_policy(&orig, &session, PdfSavePolicy::Strict)
        .expect("apply edits");
    let text_after = read_page_plain_text(&applied.bytes, 0);
    assert!(text_after.contains("Much Longer Replacement Exceeding Gap"));
    assert!(text_after.contains("NeighborCol"));
    assert!(text_after.contains("Brief"));
    assert!(!text_after.contains("Very Long Original"));
    assert!(text_after.contains("Line One"));
    assert!(text_after.contains("Line Two"));
    assert!(!text_after.contains("Centered Heading"));

    let has_overlap_warn = applied
        .diagnostics
        .warnings
        .iter()
        .any(|w| matches!(w, PdfEditWarning::PotentialOverlap { .. }));
    assert!(
        has_overlap_warn,
        "expected PotentialOverlap warning when expanding into neighbor column: {:?}",
        applied.diagnostics.warnings
    );
}

// ---------------------------------------------------------------------------
// 5. Full Vietnamese Unicode Round-Trip via Embedded TrueType CID + ToUnicode
// ---------------------------------------------------------------------------
#[test]
fn vietnamese_unicode_roundtrip_via_embedded_truetype_cid_tounicode() {
    let content = "\
BT
/F1 13 Tf
72 750 Td (CONG HOA XA HOI) Tj
0 -24 Td (Doc lap - Tu do) Tj
ET
";
    let orig = build_single_page_pdf(content, b"Times-Roman", None);
    let (mut viewer, mut session) = analyze_pdf_session(&orig);

    let layer = session.pages.get_mut(&0).unwrap();
    layer.text_blocks[0].edited_text = "Cộng hòa xã hội chủ nghĩa Việt Nam".to_string();
    layer.text_blocks[1].edited_text = "Độc lập – Tự do – Hạnh phúc".to_string();

    let saved = apply_session_to_pdf_bytes(&orig, &session).expect("apply Vietnamese edit");
    let extracted = read_page_plain_text(&saved, 0);

    assert!(
        !extracted.contains('\u{FFFD}'),
        "replacement tofu char detected in Vietnamese round-trip: {extracted:?}"
    );
    assert!(
        extracted.contains("Cộng hòa xã hội chủ nghĩa Việt Nam"),
        "Vietnamese line 1 mismatch: {extracted:?}"
    );
    assert!(
        extracted.contains("Độc lập") && extracted.contains("Hạnh phúc"),
        "Vietnamese line 2 mismatch: {extracted:?}"
    );
    assert!(
        !extracted.contains("CONG HOA"),
        "old ASCII line still present: {extracted:?}"
    );

    // Search via PdfViewerState works on full Vietnamese diacritics!
    viewer.reload_pdf_bytes(saved).expect("reload");
    viewer.run_find("Việt Nam");
    assert_eq!(viewer.find_matches.len(), 1);
    viewer.run_find("Hạnh phúc");
    assert_eq!(viewer.find_matches.len(), 1);
}

// ---------------------------------------------------------------------------
// 6. Font Fidelity: real BaseFont parsing, subset detection, style & color
// ---------------------------------------------------------------------------
#[test]
fn font_fidelity_detects_real_fonts_colors_spacing_and_warns_on_substitution() {
    let mut pdf = MiniPdf::new();
    let f_arial_bold = pdf.add_type1_font(b"ABCDEF+Arial-BoldMT");
    let f_exotic = pdf.add_type1_font(b"XYZQWE+CustomBrandFont-Regular");
    let content = "\
BT
/F1 15 Tf
1.5 Tc
0.85 0.1 0.1 rg
72 720 Td (Bold Red Arial) Tj
/F2 11 Tf
0 Tc
0 0 0 rg
0 -30 Td (Custom Brand Text) Tj
ET
";
    let stm = pdf.add_stream(CosDict::new(), content.as_bytes());
    let pages_id = pdf.reserve();

    let mut fonts = CosDict::new();
    fonts.set(b"F1".to_vec(), CosObj::Ref(f_arial_bold));
    fonts.set(b"F2".to_vec(), CosObj::Ref(f_exotic));
    let mut res = CosDict::new();
    res.set(b"Font".to_vec(), CosObj::Dict(fonts));

    let mut page = CosDict::new();
    page.set(b"Type".to_vec(), CosObj::Name(b"Page".to_vec()));
    page.set(b"Parent".to_vec(), CosObj::Ref(pages_id));
    page.set(
        b"MediaBox".to_vec(),
        CosObj::Array(vec![
            CosObj::Int(0),
            CosObj::Int(0),
            CosObj::Int(595),
            CosObj::Int(842),
        ]),
    );
    page.set(b"Resources".to_vec(), CosObj::Dict(res));
    page.set(b"Contents".to_vec(), CosObj::Ref(stm));
    let page_id = pdf.alloc(CosObj::Dict(page));

    let mut pages = CosDict::new();
    pages.set(b"Type".to_vec(), CosObj::Name(b"Pages".to_vec()));
    pages.set(b"Kids".to_vec(), CosObj::Array(vec![CosObj::Ref(page_id)]));
    pages.set(b"Count".to_vec(), CosObj::Int(1));
    pdf.set(pages_id, CosObj::Dict(pages));

    let mut root = CosDict::new();
    root.set(b"Type".to_vec(), CosObj::Name(b"Catalog".to_vec()));
    root.set(b"Pages".to_vec(), CosObj::Ref(pages_id));
    let root_id = pdf.alloc(CosObj::Dict(root));
    let orig = pdf.finish(root_id);

    let (_, mut session) = analyze_pdf_session(&orig);
    let blocks = &session.pages[&0].text_blocks;
    assert_eq!(blocks.len(), 2);

    assert_eq!(blocks[0].font_family, "Arial");
    assert!(blocks[0].bold);
    assert!(!blocks[0].italic);
    assert!(blocks[0].font_is_subset);
    assert!((blocks[0].font_size_pt - 15.0).abs() < 0.2);
    assert!((blocks[0].char_space_pt - 1.5).abs() < 0.05);
    assert!(blocks[0].text_color[0] > 200 && blocks[0].text_color[1] < 40);

    assert_eq!(blocks[1].font_family, "CustomBrandFont");
    assert!(blocks[1].font_detected);

    // Edit CustomBrandFont with Vietnamese -> triggers OS fallback + FontSubstitutionNotice!
    session.pages.get_mut(&0).unwrap().text_blocks[1].edited_text =
        "Thương hiệu Việt".to_string();
    let applied = apply_session_to_pdf_bytes_with_policy(&orig, &session, PdfSavePolicy::Strict)
        .expect("apply edit");
    assert!(
        !applied.diagnostics.font_substitutions().is_empty(),
        "expected FontSubstitutionNotice for unavailable CustomBrandFont"
    );
    let text_after = read_page_plain_text(&applied.bytes, 0);
    assert!(text_after.contains("Thương hiệu Việt"));
    assert!(text_after.contains("Bold Red Arial"));
}

// ---------------------------------------------------------------------------
// 7. Table Cell Editing Preserves Borders and Adjacent Cells
// ---------------------------------------------------------------------------
#[test]
fn table_cell_editing_preserves_gridlines_and_adjacent_cells() {
    let content = "\
q
0.5 w
0 0 0 RG
50 600 200 100 re S
50 650 m 250 650 l S
150 600 m 150 700 l S
Q
BT
/F1 11 Tf
60 670 Td (Header A) Tj
100 0 Td (Header B) Tj
-100 -50 Td (Cell 100) Tj
100 0 Td (Cell 200) Tj
ET
";
    let orig = build_single_page_pdf(content, b"Helvetica", None);
    let (_, mut session) = analyze_pdf_session(&orig);

    let layer = session.pages.get(&0).unwrap();
    assert!(
        layer.table_cell_rects.len() >= 4,
        "expected >=4 detected table cells, got {}",
        layer.table_cell_rects.len()
    );
    let target = layer
        .text_blocks
        .iter()
        .find(|b| b.original_text == "Cell 100")
        .expect("find Cell 100");
    assert_eq!(target.kind, TextBlockKind::TableCell);
    let bid = target.id;

    session.pages.get_mut(&0).unwrap().text_blocks[bid].edited_text = "999,500".to_string();
    let saved = apply_session_to_pdf_bytes(&orig, &session).expect("apply table edit");

    let text_after = read_page_plain_text(&saved, 0);
    assert!(text_after.contains("Header A"));
    assert!(text_after.contains("Header B"));
    assert!(text_after.contains("999,500"));
    assert!(text_after.contains("Cell 200"));
    assert!(!text_after.contains("Cell 100"));

    // Verify all table stroke borders survive intact!
    let mut c = PdfContainer::from_bytes(saved).unwrap();
    let scene = interpret_page_scene(&mut c, 0).unwrap();
    let stroke_count = scene
        .display_list
        .iter()
        .filter(|cmd| matches!(cmd, DisplayCmd::DrawPath { stroke_rgba: Some(_), .. }))
        .count();
    assert!(stroke_count >= 3, "table border strokes lost: {stroke_count}");
}

// ---------------------------------------------------------------------------
// 8. Rotated Text and Rotated Pages (/Rotate 90, 180, 270)
// ---------------------------------------------------------------------------
#[test]
fn rotated_pages_and_rotated_text_geometry_and_editing() {
    for rot in [0i64, 90, 180, 270] {
        let content = "\
BT
/F1 14 Tf
100 500 Td (ROTATE_TEST) Tj
ET
";
        let orig = build_single_page_pdf(content, b"Helvetica", Some(rot));
        let (mut viewer, mut session) = analyze_pdf_session(&orig);
        let scene = viewer.page_scene(0).unwrap();
        let stream_info = extract_page_stream_info_from_bytes(&orig, 0).unwrap();

        // Compare our PageInfo::user_to_page_point whole-span bounds against hayro-interpret's union CharBox!
        let mut hx0 = f32::INFINITY;
        let mut hy0 = f32::INFINITY;
        let mut hx1 = f32::NEG_INFINITY;
        let mut hy1 = f32::NEG_INFINITY;
        for ch in &scene.text_index.chars {
            hx0 = hx0.min(ch.rect_pt.x0);
            hy0 = hy0.min(ch.rect_pt.y0);
            hx1 = hx1.max(ch.rect_pt.x1);
            hy1 = hy1.max(ch.rect_pt.y1);
        }
        let hayro_r = PdfRect { x0: hx0, y0: hy0, x1: hx1, y1: hy1 };
        let our_r = stream_info.text_spans[0].page_bounds;
        assert!(
            (our_r.x0 - hayro_r.x0).abs() < 12.0
                && (our_r.x1 - hayro_r.x1).abs() < 12.0
                && (our_r.y0 - hayro_r.y0).abs() < 12.0
                && (our_r.y1 - hayro_r.y1).abs() < 12.0,
            "Rotate={rot} coordinate mismatch! ours={our_r:?}, hayro={hayro_r:?}"
        );

        // Edit existing text + Add brand-new upright text on rotated page!
        session.pages.get_mut(&0).unwrap().text_blocks[0].edited_text =
            format!("EDITED_{rot}");
        session.add_text_block(
            0,
            50.0,
            50.0,
            format!("ADDED_{rot}"),
            "Arial".to_string(),
            12.0,
            false,
            false,
            [0, 0, 0, 255],
        );

        let saved = apply_session_to_pdf_bytes(&orig, &session).expect("apply rotated edit");
        let after = read_page_plain_text(&saved, 0);
        assert!(after.contains(&format!("EDITED_{rot}")), "rot={rot}: {after:?}");
        assert!(after.contains(&format!("ADDED_{rot}")), "rot={rot}: {after:?}");
        assert!(!after.contains("ROTATE_TEST"), "rot={rot} stale text: {after:?}");
    }
}

// ---------------------------------------------------------------------------
// 9. Form XObject Editing with CTM + /Matrix and Copy-on-Write Isolation!
// ---------------------------------------------------------------------------
#[test]
fn form_xobject_editing_with_ctm_matrix_and_copy_on_write_isolation() {
    let mut pdf = MiniPdf::new();
    let f1 = pdf.add_type1_font(b"Helvetica");

    let mut fm_fonts = CosDict::new();
    fm_fonts.set(b"F1".to_vec(), CosObj::Ref(f1));
    let mut fm_res = CosDict::new();
    fm_res.set(b"Font".to_vec(), CosObj::Dict(fm_fonts));

    let mut fm_dict = CosDict::new();
    fm_dict.set(b"Type".to_vec(), CosObj::Name(b"XObject".to_vec()));
    fm_dict.set(b"Subtype".to_vec(), CosObj::Name(b"Form".to_vec()));
    fm_dict.set(
        b"BBox".to_vec(),
        CosObj::Array(vec![
            CosObj::Int(0),
            CosObj::Int(0),
            CosObj::Int(300),
            CosObj::Int(50),
        ]),
    );
    fm_dict.set(
        b"Matrix".to_vec(),
        CosObj::Array(vec![
            CosObj::Int(1),
            CosObj::Int(0),
            CosObj::Int(0),
            CosObj::Int(1),
            CosObj::Int(10),
            CosObj::Int(20),
        ]),
    );
    fm_dict.set(b"Resources".to_vec(), CosObj::Dict(fm_res));
    let fm_id = pdf.add_stream(fm_dict, b"BT /F1 12 Tf 0 10 Td (SHARED_HEADER) Tj ET");

    let p0_stm = pdf.add_stream(CosDict::new(), b"q 1 0 0 1 50 700 cm /Fm1 Do Q");
    let p1_stm = pdf.add_stream(CosDict::new(), b"q 1 0 0 1 50 700 cm /Fm1 Do Q");
    let pages_id = pdf.reserve();

    let mut xobjs = CosDict::new();
    xobjs.set(b"Fm1".to_vec(), CosObj::Ref(fm_id));
    let mut page_res = CosDict::new();
    page_res.set(b"XObject".to_vec(), CosObj::Dict(xobjs));

    let mut p0 = CosDict::new();
    p0.set(b"Type".to_vec(), CosObj::Name(b"Page".to_vec()));
    p0.set(b"Parent".to_vec(), CosObj::Ref(pages_id));
    p0.set(
        b"MediaBox".to_vec(),
        CosObj::Array(vec![CosObj::Int(0), CosObj::Int(0), CosObj::Int(595), CosObj::Int(842)]),
    );
    p0.set(b"Resources".to_vec(), CosObj::Dict(page_res.clone()));
    p0.set(b"Contents".to_vec(), CosObj::Ref(p0_stm));
    let p0_id = pdf.alloc(CosObj::Dict(p0));

    let mut p1 = CosDict::new();
    p1.set(b"Type".to_vec(), CosObj::Name(b"Page".to_vec()));
    p1.set(b"Parent".to_vec(), CosObj::Ref(pages_id));
    p1.set(
        b"MediaBox".to_vec(),
        CosObj::Array(vec![CosObj::Int(0), CosObj::Int(0), CosObj::Int(595), CosObj::Int(842)]),
    );
    p1.set(b"Resources".to_vec(), CosObj::Dict(page_res));
    p1.set(b"Contents".to_vec(), CosObj::Ref(p1_stm));
    let p1_id = pdf.alloc(CosObj::Dict(p1));

    let mut pages = CosDict::new();
    pages.set(b"Type".to_vec(), CosObj::Name(b"Pages".to_vec()));
    pages.set(
        b"Kids".to_vec(),
        CosObj::Array(vec![CosObj::Ref(p0_id), CosObj::Ref(p1_id)]),
    );
    pages.set(b"Count".to_vec(), CosObj::Int(2));
    pdf.set(pages_id, CosObj::Dict(pages));

    let mut root = CosDict::new();
    root.set(b"Type".to_vec(), CosObj::Name(b"Catalog".to_vec()));
    root.set(b"Pages".to_vec(), CosObj::Ref(pages_id));
    let root_id = pdf.alloc(CosObj::Dict(root));
    let orig = pdf.finish(root_id);

    let (_, mut session) = analyze_pdf_session(&orig);
    assert_eq!(session.pages[&0].text_blocks[0].original_text, "SHARED_HEADER");
    assert_eq!(session.pages[&0].text_blocks[0].source_xobject_id, Some(fm_id));

    // Edit Page 0 ONLY with Vietnamese Unicode (forces font injection into Form XObject's own /Resources)!
    session.pages.get_mut(&0).unwrap().text_blocks[0].edited_text =
        "Tiêu đề riêng trang 1".to_string();

    let applied = apply_session_to_pdf_bytes_with_policy(&orig, &session, PdfSavePolicy::Strict)
        .expect("apply Form XObject edit");
    assert_eq!(applied.diagnostics.modified_xobjects, 1);

    let p0_after = read_page_plain_text(&applied.bytes, 0);
    let p1_after = read_page_plain_text(&applied.bytes, 1);
    assert!(
        p0_after.contains("Tiêu đề riêng trang 1"),
        "page 0 XObject edit failed: {p0_after:?}"
    );
    assert!(
        !p0_after.contains("SHARED_HEADER"),
        "page 0 still has old XObject text: {p0_after:?}"
    );
    assert!(
        p1_after.contains("SHARED_HEADER"),
        "COPY-ON-WRITE FAILED! Page 1 was mutated when editing shared XObject: {p1_after:?}"
    );
}

// ---------------------------------------------------------------------------
// 10. Inherited /Resources from Parent /Pages Node (ISO 32000-1 §7.7.3.4)
// ---------------------------------------------------------------------------
#[test]
fn inherited_resources_from_parent_pages_node() {
    let mut pdf = MiniPdf::new();
    let f1 = pdf.add_type1_font(b"Courier-Bold");
    let stm = pdf.add_stream(CosDict::new(), b"BT /F1 12 Tf 72 700 Td (INHERITED_FONT) Tj ET");
    let pages_id = pdf.reserve();

    let mut page = CosDict::new();
    page.set(b"Type".to_vec(), CosObj::Name(b"Page".to_vec()));
    page.set(b"Parent".to_vec(), CosObj::Ref(pages_id));
    page.set(
        b"MediaBox".to_vec(),
        CosObj::Array(vec![CosObj::Int(0), CosObj::Int(0), CosObj::Int(595), CosObj::Int(842)]),
    );
    // Deliberately NO `/Resources` on the `/Page` leaf!
    page.set(b"Contents".to_vec(), CosObj::Ref(stm));
    let page_id = pdf.alloc(CosObj::Dict(page));

    let mut fonts = CosDict::new();
    fonts.set(b"F1".to_vec(), CosObj::Ref(f1));
    let mut parent_res = CosDict::new();
    parent_res.set(b"Font".to_vec(), CosObj::Dict(fonts));

    let mut pages = CosDict::new();
    pages.set(b"Type".to_vec(), CosObj::Name(b"Pages".to_vec()));
    pages.set(b"Kids".to_vec(), CosObj::Array(vec![CosObj::Ref(page_id)]));
    pages.set(b"Count".to_vec(), CosObj::Int(1));
    pages.set(b"Resources".to_vec(), CosObj::Dict(parent_res));
    pdf.set(pages_id, CosObj::Dict(pages));

    let mut root = CosDict::new();
    root.set(b"Type".to_vec(), CosObj::Name(b"Catalog".to_vec()));
    root.set(b"Pages".to_vec(), CosObj::Ref(pages_id));
    let root_id = pdf.alloc(CosObj::Dict(root));
    let orig = pdf.finish(root_id);

    let (_, mut session) = analyze_pdf_session(&orig);
    assert_eq!(session.pages[&0].text_blocks[0].font_family, "Courier New");
    assert!(session.pages[&0].text_blocks[0].bold);

    session.pages.get_mut(&0).unwrap().text_blocks[0].edited_text = "UPDATED_MONO".to_string();
    let saved = apply_session_to_pdf_bytes(&orig, &session).expect("apply inherited edit");
    let after = read_page_plain_text(&saved, 0);
    assert!(after.contains("UPDATED_MONO"));
    assert!(!after.contains("INHERITED_FONT"));
}

// ---------------------------------------------------------------------------
// 11. Image Move, Delete, Insert (with Alpha SMask) & Vector Shapes
// ---------------------------------------------------------------------------
#[test]
fn image_move_delete_insert_and_vector_shape_preserve_untouched_objects() {
    let mut pdf = MiniPdf::new();
    let f1 = pdf.add_type1_font(b"Helvetica");
    let im1 = pdf.add_rgb_image(4, 4, [255, 0, 0]);
    let im2 = pdf.add_rgb_image(4, 4, [0, 200, 0]);

    let content = "\
BT /F1 12 Tf 72 780 Td (Keep This Text) Tj ET
q 80 0 0 60 60 500 cm /Im1 Do Q
q 80 0 0 60 260 500 cm /Im2 Do Q
";
    let stm = pdf.add_stream(CosDict::new(), content.as_bytes());
    let pages_id = pdf.reserve();

    let mut fonts = CosDict::new();
    fonts.set(b"F1".to_vec(), CosObj::Ref(f1));
    let mut xobjs = CosDict::new();
    xobjs.set(b"Im1".to_vec(), CosObj::Ref(im1));
    xobjs.set(b"Im2".to_vec(), CosObj::Ref(im2));
    let mut res = CosDict::new();
    res.set(b"Font".to_vec(), CosObj::Dict(fonts));
    res.set(b"XObject".to_vec(), CosObj::Dict(xobjs));

    let mut page = CosDict::new();
    page.set(b"Type".to_vec(), CosObj::Name(b"Page".to_vec()));
    page.set(b"Parent".to_vec(), CosObj::Ref(pages_id));
    page.set(
        b"MediaBox".to_vec(),
        CosObj::Array(vec![CosObj::Int(0), CosObj::Int(0), CosObj::Int(595), CosObj::Int(842)]),
    );
    page.set(b"Resources".to_vec(), CosObj::Dict(res));
    page.set(b"Contents".to_vec(), CosObj::Ref(stm));
    let page_id = pdf.alloc(CosObj::Dict(page));

    let mut pages = CosDict::new();
    pages.set(b"Type".to_vec(), CosObj::Name(b"Pages".to_vec()));
    pages.set(b"Kids".to_vec(), CosObj::Array(vec![CosObj::Ref(page_id)]));
    pages.set(b"Count".to_vec(), CosObj::Int(1));
    pdf.set(pages_id, CosObj::Dict(pages));

    let mut root = CosDict::new();
    root.set(b"Type".to_vec(), CosObj::Name(b"Catalog".to_vec()));
    root.set(b"Pages".to_vec(), CosObj::Ref(pages_id));
    let root_id = pdf.alloc(CosObj::Dict(root));
    let orig = pdf.finish(root_id);

    let (_, mut session) = analyze_pdf_session(&orig);
    assert_eq!(session.pages[&0].stamps.len(), 2);
    let orig_im1_x0 = session.pages[&0].stamps[0].bounds_pt.x0;

    // Move Im1 by (+45, +20), delete Im2, insert new semi-transparent blue image + rectangle shape!
    session.translate_stamp(0, 0, 45.0, 20.0);
    session.delete_stamp(0, 1);
    let blue_rgba = vec![30, 64, 175, 180].repeat(4);
    session.insert_image(
        0,
        PdfRect { x0: 400.0, y0: 400.0, x1: 480.0, y1: 450.0 },
        2,
        2,
        blue_rgba,
    );
    session.insert_shape(
        0,
        AddedShapeObject {
            id: 0,
            kind: PdfShapeKind::Rectangle,
            bounds_pt: PdfRect { x0: 100.0, y0: 150.0, x1: 220.0, y1: 190.0 },
            stroke_rgba: Some([220, 38, 38, 255]),
            fill_rgba: Some([254, 226, 226, 255]),
            stroke_width_pt: 2.0,
            opacity: 0.9,
            deleted: false,
        },
    );

    let saved = apply_session_to_pdf_bytes(&orig, &session).expect("apply image/shape edits");
    let mut c = PdfContainer::from_bytes(saved.clone()).unwrap();
    let scene = interpret_page_scene(&mut c, 0).unwrap();

    // Text untouched
    assert!(scene.text_index.plain_text().contains("Keep This Text"));

    // Exactly 2 images remain: moved Im1 + newly inserted image (Im2 deleted!)
    let img_bounds: Vec<PdfRect> = scene
        .display_list
        .iter()
        .filter_map(|cmd| match cmd {
            DisplayCmd::DrawImage { bounds, .. } => Some(*bounds),
            _ => None,
        })
        .collect();
    assert_eq!(img_bounds.len(), 2, "expected 2 images (1 moved + 1 inserted): {img_bounds:?}");
    assert!(
        img_bounds.iter().any(|r| (r.x0 - (orig_im1_x0 + 45.0)).abs() < 3.0),
        "moved Im1 not at expected X: {img_bounds:?}"
    );
    assert!(
        img_bounds.iter().any(|r| (r.x0 - 400.0).abs() < 3.0),
        "inserted image not at expected X: {img_bounds:?}"
    );
}

// ---------------------------------------------------------------------------
// 12. Scanned, Searchable OCR (Tr=3), Hybrid, & Vector Outlined Classification
// ---------------------------------------------------------------------------
#[test]
fn page_classification_native_scanned_ocr_and_vector_outlined() {
    // A. NativeText
    let native_pdf = build_single_page_pdf("BT /F1 12 Tf 72 700 Td (Pure Native) Tj ET", b"Helvetica", None);
    let (_, s_native) = analyze_pdf_session(&native_pdf);
    assert_eq!(s_native.pages[&0].kind, PageContentKind::NativeText);
    assert!(s_native.pages[&0].kind.is_native_editable());

    // B. ScannedImageOnly (full-page scan image, zero text)
    let mut scan_builder = MiniPdf::new();
    let scan_img = scan_builder.add_rgb_image(10, 10, [240, 240, 240]);
    let scan_stm = scan_builder.add_stream(CosDict::new(), b"q 595 0 0 842 0 0 cm /Scan Do Q");
    let pages_id = scan_builder.reserve();
    let mut xobjs = CosDict::new();
    xobjs.set(b"Scan".to_vec(), CosObj::Ref(scan_img));
    let mut res = CosDict::new();
    res.set(b"XObject".to_vec(), CosObj::Dict(xobjs));
    let mut page = CosDict::new();
    page.set(b"Type".to_vec(), CosObj::Name(b"Page".to_vec()));
    page.set(b"Parent".to_vec(), CosObj::Ref(pages_id));
    page.set(b"MediaBox".to_vec(), CosObj::Array(vec![CosObj::Int(0), CosObj::Int(0), CosObj::Int(595), CosObj::Int(842)]));
    page.set(b"Resources".to_vec(), CosObj::Dict(res));
    page.set(b"Contents".to_vec(), CosObj::Ref(scan_stm));
    let pid = scan_builder.alloc(CosObj::Dict(page));
    let mut pages = CosDict::new();
    pages.set(b"Type".to_vec(), CosObj::Name(b"Pages".to_vec()));
    pages.set(b"Kids".to_vec(), CosObj::Array(vec![CosObj::Ref(pid)]));
    pages.set(b"Count".to_vec(), CosObj::Int(1));
    scan_builder.set(pages_id, CosObj::Dict(pages));
    let mut root = CosDict::new();
    root.set(b"Type".to_vec(), CosObj::Name(b"Catalog".to_vec()));
    root.set(b"Pages".to_vec(), CosObj::Ref(pages_id));
    let rid = scan_builder.alloc(CosObj::Dict(root));
    let scan_pdf = scan_builder.finish(rid);

    let (_, s_scan) = analyze_pdf_session(&scan_pdf);
    assert_eq!(s_scan.pages[&0].kind, PageContentKind::ScannedImageOnly);
    assert!(!s_scan.pages[&0].kind.is_native_editable());

    // C. SearchableOcr (full-page scan image + invisible `3 Tr` text layer)
    let mut ocr_builder = MiniPdf::new();
    let f1 = ocr_builder.add_type1_font(b"Helvetica");
    let ocr_img = ocr_builder.add_rgb_image(10, 10, [240, 240, 240]);
    let ocr_stm = ocr_builder.add_stream(
        CosDict::new(),
        b"q 595 0 0 842 0 0 cm /Scan Do Q\nBT /F1 12 Tf 3 Tr 72 700 Td (INVISIBLE OCR TEXT) Tj ET",
    );
    let pages_id = ocr_builder.reserve();
    let mut fonts = CosDict::new();
    fonts.set(b"F1".to_vec(), CosObj::Ref(f1));
    let mut xobjs = CosDict::new();
    xobjs.set(b"Scan".to_vec(), CosObj::Ref(ocr_img));
    let mut res = CosDict::new();
    res.set(b"Font".to_vec(), CosObj::Dict(fonts));
    res.set(b"XObject".to_vec(), CosObj::Dict(xobjs));
    let mut page = CosDict::new();
    page.set(b"Type".to_vec(), CosObj::Name(b"Page".to_vec()));
    page.set(b"Parent".to_vec(), CosObj::Ref(pages_id));
    page.set(b"MediaBox".to_vec(), CosObj::Array(vec![CosObj::Int(0), CosObj::Int(0), CosObj::Int(595), CosObj::Int(842)]));
    page.set(b"Resources".to_vec(), CosObj::Dict(res));
    page.set(b"Contents".to_vec(), CosObj::Ref(ocr_stm));
    let pid = ocr_builder.alloc(CosObj::Dict(page));
    let mut pages = CosDict::new();
    pages.set(b"Type".to_vec(), CosObj::Name(b"Pages".to_vec()));
    pages.set(b"Kids".to_vec(), CosObj::Array(vec![CosObj::Ref(pid)]));
    pages.set(b"Count".to_vec(), CosObj::Int(1));
    ocr_builder.set(pages_id, CosObj::Dict(pages));
    let mut root = CosDict::new();
    root.set(b"Type".to_vec(), CosObj::Name(b"Catalog".to_vec()));
    root.set(b"Pages".to_vec(), CosObj::Ref(pages_id));
    let rid = ocr_builder.alloc(CosObj::Dict(root));
    let ocr_pdf = ocr_builder.finish(rid);

    let (_, s_ocr) = analyze_pdf_session(&ocr_pdf);
    assert_eq!(s_ocr.pages[&0].kind, PageContentKind::SearchableOcr);

    // D. VectorOutlinedText (30 small filled multi-segment glyph paths, zero text)
    let mut vec_stream = String::from("0 0 0 rg\n");
    for i in 0..30 {
        let x = 50 + (i % 15) * 14;
        let y = 700 - (i / 15) * 20;
        vec_stream.push_str(&format!(
            "{x} {y} m {} {y} l {} {} l {} {} l {x} {} l {x} {y} l h f\n",
            x + 8,
            x + 8,
            y + 10,
            x + 4,
            y + 12,
            y + 10
        ));
    }
    let vec_pdf = build_single_page_pdf(&vec_stream, b"Helvetica", None);
    let (_, s_vec) = analyze_pdf_session(&vec_pdf);
    assert_eq!(s_vec.pages[&0].kind, PageContentKind::VectorOutlinedText);
    assert!(!s_vec.pages[&0].kind.is_native_editable());
}

// ---------------------------------------------------------------------------
// 13. Signed PDF Protection: Strict refuses silent stripping; Copy works safely!
// ---------------------------------------------------------------------------
#[test]
fn signed_pdf_strict_refuses_silent_stripping_and_copy_preserves_original() {
    let mut pdf = MiniPdf::new();
    let f1 = pdf.add_type1_font(b"Helvetica");
    let stm = pdf.add_stream(CosDict::new(), b"BT /F1 12 Tf 72 700 Td (SIGNED CONTRACT) Tj ET");
    let pages_id = pdf.reserve();

    let mut fonts = CosDict::new();
    fonts.set(b"F1".to_vec(), CosObj::Ref(f1));
    let mut res = CosDict::new();
    res.set(b"Font".to_vec(), CosObj::Dict(fonts));

    let mut page = CosDict::new();
    page.set(b"Type".to_vec(), CosObj::Name(b"Page".to_vec()));
    page.set(b"Parent".to_vec(), CosObj::Ref(pages_id));
    page.set(b"MediaBox".to_vec(), CosObj::Array(vec![CosObj::Int(0), CosObj::Int(0), CosObj::Int(595), CosObj::Int(842)]));
    page.set(b"Resources".to_vec(), CosObj::Dict(res));
    page.set(b"Contents".to_vec(), CosObj::Ref(stm));
    let page_id = pdf.alloc(CosObj::Dict(page));

    let mut pages = CosDict::new();
    pages.set(b"Type".to_vec(), CosObj::Name(b"Pages".to_vec()));
    pages.set(b"Kids".to_vec(), CosObj::Array(vec![CosObj::Ref(page_id)]));
    pages.set(b"Count".to_vec(), CosObj::Int(1));
    pdf.set(pages_id, CosObj::Dict(pages));

    // Add a realistic /FT /Sig signature + /Perms /DocMDP P=1 certification.
    let mut tp = CosDict::new();
    tp.set(b"P".to_vec(), CosObj::Int(1));
    let mut sig_ref = CosDict::new();
    sig_ref.set(b"TransformMethod".to_vec(), CosObj::Name(b"DocMDP".to_vec()));
    sig_ref.set(b"TransformParams".to_vec(), CosObj::Dict(tp));

    let mut sig_val = CosDict::new();
    sig_val.set(b"Type".to_vec(), CosObj::Name(b"Sig".to_vec()));
    sig_val.set(b"Name".to_vec(), CosObj::Str(CosString::Literal(b"Nguyen Van A".to_vec())));
    sig_val.set(
        b"ByteRange".to_vec(),
        CosObj::Array(vec![CosObj::Int(0), CosObj::Int(10), CosObj::Int(20), CosObj::Int(10)]),
    );
    sig_val.set(b"Contents".to_vec(), CosObj::Str(CosString::Hex(vec![0x30, 0x82])));
    sig_val.set(b"Reference".to_vec(), CosObj::Array(vec![CosObj::Dict(sig_ref)]));
    let sig_val_id = pdf.alloc(CosObj::Dict(sig_val));

    let mut sig_field = CosDict::new();
    sig_field.set(b"FT".to_vec(), CosObj::Name(b"Sig".to_vec()));
    sig_field.set(b"T".to_vec(), CosObj::Str(CosString::Literal(b"Signature1".to_vec())));
    sig_field.set(b"V".to_vec(), CosObj::Ref(sig_val_id));
    let sig_field_id = pdf.alloc(CosObj::Dict(sig_field));

    let mut acro = CosDict::new();
    acro.set(b"SigFlags".to_vec(), CosObj::Int(3));
    acro.set(b"Fields".to_vec(), CosObj::Array(vec![CosObj::Ref(sig_field_id)]));
    let acro_id = pdf.alloc(CosObj::Dict(acro));

    let mut perms = CosDict::new();
    perms.set(b"DocMDP".to_vec(), CosObj::Ref(sig_val_id));

    let mut root = CosDict::new();
    root.set(b"Type".to_vec(), CosObj::Name(b"Catalog".to_vec()));
    root.set(b"Pages".to_vec(), CosObj::Ref(pages_id));
    root.set(b"AcroForm".to_vec(), CosObj::Ref(acro_id));
    root.set(b"Perms".to_vec(), CosObj::Dict(perms));
    let root_id = pdf.alloc(CosObj::Dict(root));
    let orig = pdf.finish(root_id);

    let mut c = PdfContainer::from_bytes(orig.clone()).unwrap();
    let prot = inspect_protection(&mut c).unwrap();
    assert!(prot.is_signed);
    assert_eq!(prot.doc_mdp_level, Some(1));
    assert!(prot.requires_save_copy_for_edit());

    let (_, mut session) = analyze_pdf_session(&orig);
    session.pages.get_mut(&0).unwrap().text_blocks[0].edited_text = "MODIFIED".to_string();

    // Strict mode MUST REFUSE to silently overwrite/strip signatures!
    let strict_err = apply_session_to_pdf_bytes(&orig, &session);
    assert!(
        strict_err.is_err(),
        "Strict save MUST refuse silently stripping digital signatures!"
    );

    // Explicit SaveUnsignedCopy succeeds and produces a clean unsigned copy!
    let copy = apply_session_to_pdf_bytes_with_policy(&orig, &session, PdfSavePolicy::SaveUnsignedCopy)
        .expect("explicit unsigned copy should succeed");
    let copy_text = read_page_plain_text(&copy.bytes, 0);
    assert!(copy_text.contains("MODIFIED"));
    assert!(!copy_text.contains("SIGNED CONTRACT"));

    let mut c_copy = PdfContainer::from_bytes(copy.bytes).unwrap();
    assert!(!inspect_protection(&mut c_copy).unwrap().is_signed);

    // Original signed bytes remain 100% untouched!
    assert!(read_page_plain_text(&orig, 0).contains("SIGNED CONTRACT"));
}

// ---------------------------------------------------------------------------
// 14. Live Reload Sync + Undo/Redo + Save & Reopen Parity
// ---------------------------------------------------------------------------
#[test]
fn live_viewer_sync_undo_redo_and_save_reopen_roundtrip() {
    let content = "\
BT
/F1 12 Tf
72 720 Td (Original Alpha) Tj
0 -20 Td (Original Beta) Tj
ET
";
    let orig = build_single_page_pdf(content, b"Helvetica", None);
    let (mut viewer, mut session) = analyze_pdf_session(&orig);

    // Edit 1: modify Alpha
    session.push_undo_snapshot();
    session.pages.get_mut(&0).unwrap().text_blocks[0].edited_text = "Edited Alpha".to_string();
    let step1 = apply_session_to_pdf_bytes(&orig, &session).unwrap();
    viewer.reload_pdf_bytes(step1.clone()).unwrap();
    viewer.run_find("Edited Alpha");
    assert_eq!(viewer.find_matches.len(), 1);
    viewer.run_find("Original Alpha");
    assert_eq!(viewer.find_matches.len(), 0);

    // Edit 2: delete Beta
    assert!(session.delete_text_block(0, 1));
    let step2 = apply_session_to_pdf_bytes(&orig, &session).unwrap();
    viewer.reload_pdf_bytes(step2.clone()).unwrap();
    viewer.run_find("Original Beta");
    assert_eq!(viewer.find_matches.len(), 0);

    // Undo Edit 2 -> Beta returns!
    assert!(session.undo());
    let after_undo1 = apply_session_to_pdf_bytes(&orig, &session).unwrap();
    viewer.reload_pdf_bytes(after_undo1).unwrap();
    viewer.run_find("Original Beta");
    assert_eq!(viewer.find_matches.len(), 1);
    viewer.run_find("Edited Alpha");
    assert_eq!(viewer.find_matches.len(), 1);

    // Redo Edit 2 -> Beta deleted again!
    assert!(session.redo());
    let after_redo = apply_session_to_pdf_bytes(&orig, &session).unwrap();
    assert!(!read_page_plain_text(&after_redo, 0).contains("Original Beta"));
    assert!(read_page_plain_text(&after_redo, 0).contains("Edited Alpha"));

    // Undo all -> exact original bytes restored!
    assert!(session.undo());
    assert!(session.undo());
    assert!(!session.has_modifications());
    let restored = apply_session_to_pdf_bytes(&orig, &session).unwrap();
    assert_eq!(restored, orig, "undoing all edits should preserve original PDF byte-for-byte!");
}

// ---------------------------------------------------------------------------
// 15. Visual / Display-List Regression Check: Untouched Regions Identical!
// ---------------------------------------------------------------------------
#[test]
fn visual_display_list_regression_untouched_regions_identical_after_edit() {
    let content = "\
q
0.15 0.25 0.45 rg
40 760 515 45 re f
0.8 w
0.6 0.6 0.6 RG
40 740 m 555 740 l S
Q
BT
/F1 13 Tf
0 0 0 rg
72 680 Td (EDITABLE_MIDDLE_ROW) Tj
0 -220 Td (ANCHOR_BOTTOM_PARAGRAPH) Tj
ET
";
    let orig = build_single_page_pdf(content, b"Times-Roman", None);
    let mut c_before = PdfContainer::from_bytes(orig.clone()).unwrap();
    let scene_before = interpret_page_scene(&mut c_before, 0).unwrap();

    // Capture untouched bottom paragraph character boxes BEFORE edit
    let bottom_before: Vec<(char, PdfRect)> = scene_before
        .text_index
        .chars
        .iter()
        .filter(|c| c.rect_pt.y0 > 350.0)
        .map(|c| (c.ch, c.rect_pt))
        .collect();
    assert!(!bottom_before.is_empty());

    let (_, mut session) = analyze_pdf_session(&orig);
    session.pages.get_mut(&0).unwrap().text_blocks[0].edited_text =
        "CLEAN_REPLACED_MIDDLE".to_string();
    let saved = apply_session_to_pdf_bytes(&orig, &session).unwrap();

    let mut c_after = PdfContainer::from_bytes(saved).unwrap();
    let scene_after = interpret_page_scene(&mut c_after, 0).unwrap();

    // 1. Untouched bottom paragraph chars and coordinates are identical within 0.05pt!
    let bottom_after: Vec<(char, PdfRect)> = scene_after
        .text_index
        .chars
        .iter()
        .filter(|c| c.rect_pt.y0 > 350.0)
        .map(|c| (c.ch, c.rect_pt))
        .collect();
    assert_eq!(bottom_before.len(), bottom_after.len());
    for ((ch_b, rb), (ch_a, ra)) in bottom_before.iter().zip(bottom_after.iter()) {
        assert_eq!(ch_b, ch_a);
        assert!(
            (rb.x0 - ra.x0).abs() < 0.05 && (rb.y0 - ra.y0).abs() < 0.05,
            "untouched region shifted: before={rb:?}, after={ra:?}"
        );
    }

    // 2. Top banner & divider rule remain geometrically intact!
    let has_banner = scene_after.display_list.iter().any(|cmd| {
        matches!(cmd, DisplayCmd::DrawPath { bounds, fill_rgba: Some([r, g, b, 255]), .. }
            if *r < 50 && *g > 50 && *b > 100 && bounds.width() > 500.0)
    });
    assert!(has_banner, "top navy banner was altered!");

    // 3. Middle region has ONLY new text, zero old text!
    let mid_text: String = scene_after
        .text_index
        .chars
        .iter()
        .filter(|c| c.rect_pt.y0 < 300.0)
        .map(|c| c.ch)
        .collect();
    assert!(mid_text.contains("CLEAN_REPLACED_MIDDLE"));
    assert!(!mid_text.contains("EDITABLE_MIDDLE_ROW"));
}

// ---------------------------------------------------------------------------
// 16. Multi-Page PDF Independent Editing Preserves Untouched Pages
// ---------------------------------------------------------------------------
#[test]
fn multipage_editing_preserves_untouched_middle_page() {
    let mut pdf = MiniPdf::new();
    let f1 = pdf.add_type1_font(b"Helvetica");
    let s0 = pdf.add_stream(CosDict::new(), b"BT /F1 12 Tf 72 700 Td (Page Zero Text) Tj ET");
    let s1 = pdf.add_stream(CosDict::new(), b"BT /F1 12 Tf 72 700 Td (Page One Untouched) Tj ET");
    let s2 = pdf.add_stream(CosDict::new(), b"BT /F1 12 Tf 72 700 Td (Page Two Text) Tj ET");
    let pages_id = pdf.reserve();

    let mut fonts = CosDict::new();
    fonts.set(b"F1".to_vec(), CosObj::Ref(f1));
    let mut res = CosDict::new();
    res.set(b"Font".to_vec(), CosObj::Dict(fonts));

    let mut kids = Vec::new();
    for stm in [s0, s1, s2] {
        let mut p = CosDict::new();
        p.set(b"Type".to_vec(), CosObj::Name(b"Page".to_vec()));
        p.set(b"Parent".to_vec(), CosObj::Ref(pages_id));
        p.set(b"MediaBox".to_vec(), CosObj::Array(vec![CosObj::Int(0), CosObj::Int(0), CosObj::Int(595), CosObj::Int(842)]));
        p.set(b"Resources".to_vec(), CosObj::Dict(res.clone()));
        p.set(b"Contents".to_vec(), CosObj::Ref(stm));
        kids.push(CosObj::Ref(pdf.alloc(CosObj::Dict(p))));
    }

    let mut pages = CosDict::new();
    pages.set(b"Type".to_vec(), CosObj::Name(b"Pages".to_vec()));
    pages.set(b"Kids".to_vec(), CosObj::Array(kids));
    pages.set(b"Count".to_vec(), CosObj::Int(3));
    pdf.set(pages_id, CosObj::Dict(pages));

    let mut root = CosDict::new();
    root.set(b"Type".to_vec(), CosObj::Name(b"Catalog".to_vec()));
    root.set(b"Pages".to_vec(), CosObj::Ref(pages_id));
    let root_id = pdf.alloc(CosObj::Dict(root));
    let orig = pdf.finish(root_id);

    let (_, mut session) = analyze_pdf_session(&orig);
    session.pages.get_mut(&0).unwrap().text_blocks[0].edited_text = "Page Zero Edited".to_string();
    session.pages.get_mut(&2).unwrap().text_blocks[0].edited_text = "Page Two Edited".to_string();

    let saved = apply_session_to_pdf_bytes(&orig, &session).expect("apply multipage edit");
    assert!(read_page_plain_text(&saved, 0).contains("Page Zero Edited"));
    assert!(!read_page_plain_text(&saved, 0).contains("Page Zero Text"));
    assert!(read_page_plain_text(&saved, 1).contains("Page One Untouched"));
    assert!(read_page_plain_text(&saved, 2).contains("Page Two Edited"));
    assert!(!read_page_plain_text(&saved, 2).contains("Page Two Text"));
}
