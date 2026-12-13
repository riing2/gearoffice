// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Synthetic unit & reference tests for `gear-layout` 1.0 (Vietnamese A4 administrative
//! document, mixed runs, table pagination with repeated header rows, hit-testing, and
//! incremental relayout). Zero real user data.

use gear_model_primitives::{DocumentId, Emu, HalfPoint, RevisionId, StableNodeId, Twip};
use gear_typography::{FontDatabase, TypographyCache};
use gear_writer_model::{
    Block, InlineContent, PageOrientation, Paragraph, ParagraphAlign, ParagraphProps, Run,
    RunProps, SectionBreakType, SectionProps, TableCell, TableRow, WordStyleSheet, WordTable,
    WriterDocument,
};

use crate::{
    LayoutSnapshot, PageLayoutCache, PaginationOptions, RelayoutOutcome, caret_geometry,
    hit_test_page, relayout_after_paragraph_edit,
};

fn make_para(idx: usize, text: &str, align: ParagraphAlign, bold: bool) -> Paragraph {
    Paragraph {
        id: StableNodeId::next(),
        source_index: idx,
        props: ParagraphProps {
            align: Some(align),
            space_after: Some(Twip(120)),
            ..Default::default()
        },
        runs: vec![Run {
            id: StableNodeId::next(),
            props: RunProps {
                font_ascii: Some("Times New Roman".to_string()),
                font_size: Some(HalfPoint(28)), // 14pt Vietnamese administrative standard
                bold: Some(bold),
                ..Default::default()
            },
            content: vec![InlineContent::Text {
                text: text.to_string(),
                preserve_space: false,
            }],
        }],
        section_break: None,
    }
}

#[test]
fn test_vietnamese_administrative_a4_document_layout_and_hit_test() {
    let db = FontDatabase::empty(); // Deterministic fallback metrics without OS dependency
    let p0 = make_para(
        0,
        "CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM",
        ParagraphAlign::Center,
        true,
    );
    let p1 = make_para(1, "Độc lập - Tự do - Hạnh phúc", ParagraphAlign::Center, true);
    let p2 = make_para(
        2,
        "Căn cứ quy định hiện hành về thể thức và kỹ thuật trình bày văn bản hành chính trên khổ giấy A4 với phông chữ Times New Roman cỡ 14pt.",
        ParagraphAlign::Justify,
        false,
    );
    let p2_id = p2.id;

    let doc = WriterDocument {
        id: DocumentId::next(),
        revision: RevisionId(1),
        main_part: "word/document.xml".to_string(),
        body: vec![Block::Paragraph(p0), Block::Paragraph(p1), Block::Paragraph(p2)],
        final_section: SectionProps {
            page_width: Twip::A4_WIDTH,
            page_height: Twip::A4_HEIGHT,
            orientation: PageOrientation::Portrait,
            margin_top: Twip(1134),    // 20 mm
            margin_bottom: Twip(1134), // 20 mm
            margin_left: Twip(1701),   // 30 mm
            margin_right: Twip(850),   // 15 mm
            break_type: SectionBreakType::NextPage,
            ..Default::default()
        },
        styles: WordStyleSheet::default(),
        has_track_changes: false,
        has_comments: false,
        has_vba: false,
    };

    let mut snap = LayoutSnapshot::build(&doc, &db, PaginationOptions::default());
    assert!(snap.is_complete);
    assert_eq!(snap.page_count(), 1);
    assert!(snap.capability_gate.eligible_for_native_preview);

    // Hit-test & caret geometry round-trip on page 0
    let hit = hit_test_page(&snap, 0, Emu(2_000_000), Emu(1_500_000)).unwrap();
    let caret = caret_geometry(&snap, hit).unwrap();
    assert_eq!(caret.page_index, 0);

    // Incremental relayout on same-height edit MUST NOT reflow downstream pages
    let mut typo_cache = TypographyCache::default();
    let mut page_cache = PageLayoutCache::default();
    let outcome = relayout_after_paragraph_edit(
        &mut snap,
        &doc,
        p2_id,
        &db,
        &mut typo_cache,
        &mut page_cache,
        PaginationOptions::default(),
    );
    assert!(matches!(outcome, RelayoutOutcome::LocalParagraphOnly { page_index: 0 }));
}

#[test]
fn test_table_pagination_repeats_header_rows_without_duplicating_source() {
    let db = FontDatabase::empty();
    let mut rows = Vec::new();
    rows.push(TableRow {
        id: StableNodeId::next(),
        is_header: true,
        cant_split: true,
        cells: vec![
            TableCell {
                id: StableNodeId::next(),
                grid_span: 1,
                v_merge: None,
                width: Some(Twip(4000)),
                blocks: vec![Block::Paragraph(make_para(0, "STT", ParagraphAlign::Center, true))],
            },
            TableCell {
                id: StableNodeId::next(),
                grid_span: 1,
                v_merge: None,
                width: Some(Twip(5000)),
                blocks: vec![Block::Paragraph(make_para(1, "Nội dung", ParagraphAlign::Center, true))],
            },
        ],
    });
    for i in 1..=60 {
        rows.push(TableRow {
            id: StableNodeId::next(),
            is_header: false,
            cant_split: false,
            cells: vec![
                TableCell {
                    id: StableNodeId::next(),
                    grid_span: 1,
                    v_merge: None,
                    width: Some(Twip(4000)),
                    blocks: vec![Block::Paragraph(make_para(i * 2, &i.to_string(), ParagraphAlign::Center, false))],
                },
                TableCell {
                    id: StableNodeId::next(),
                    grid_span: 1,
                    v_merge: None,
                    width: Some(Twip(5000)),
                    blocks: vec![Block::Paragraph(make_para(i * 2 + 1, "Dòng dữ liệu mẫu", ParagraphAlign::Left, false))],
                },
            ],
        });
    }
    let table = WordTable {
        id: StableNodeId::next(),
        grid_cols: vec![Twip(4000), Twip(5000)],
        rows,
    };
    let doc = WriterDocument {
        id: DocumentId::next(),
        revision: RevisionId(1),
        main_part: "word/document.xml".to_string(),
        body: vec![Block::Table(table)],
        final_section: SectionProps::default(),
        styles: WordStyleSheet::default(),
        has_track_changes: false,
        has_comments: false,
        has_vba: false,
    };

    let snap = LayoutSnapshot::build(&doc, &db, PaginationOptions::default());
    assert!(snap.page_count() >= 2);
    // Page 2 table continuation MUST reference header row 0 without duplicating source rows!
    let p2_tbl = &snap.pages[1].tables[0];
    assert!(p2_tbl.is_continuation);
    assert_eq!(p2_tbl.repeated_header_row_indices, vec![0]);

    // Progressive first-page cap MUST stop at 1 page and keep total_pages Pending!
    let prog = LayoutSnapshot::build(
        &doc,
        &db,
        PaginationOptions {
            max_pages: Some(1),
            ..Default::default()
        },
    );
    assert_eq!(prog.page_count(), 1);
    assert!(!prog.is_complete);
    assert_eq!(
        prog.pages[0].header_footer.total_pages,
        crate::PageFieldValue::Pending
    );
}
