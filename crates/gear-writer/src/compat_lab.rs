// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Microsoft Word Compatibility Lab & Optional Test-Only Reference Harness (`gear-writer` 2.0, §6).
//!
//! - Uses ONLY synthetic fixtures (ZERO personal or real agency data!).
//! - Microsoft Word is strictly an optional test-environment reference — NEVER a runtime dependency!

use gear_layout::{LayoutSnapshot, PaginationOptions, WordReferenceComparison};
use gear_model_primitives::{DocumentId, HalfPoint, RevisionId, StableNodeId, Twip};
use gear_typography::FontDatabase;
use gear_writer_model::{
    Block, InlineContent, PageOrientation, Paragraph, ParagraphAlign, ParagraphProps, Run,
    RunProps, SectionBreakType, SectionProps, TableCell, TableRow, WordStyleSheet, WordTable,
    WriterDocument,
};

/// Generates a synthetic Vietnamese Administrative A4 Times New Roman fixture (Decree 30/2020/ND-CP
/// layout geometry: 20mm top/bottom, 30mm left, 15mm right, Quốc hiệu, Tiêu ngữ, Cơ quan,
/// Số/ký hiệu, Tiêu đề, Justified body, Bảng biểu, Nơi nhận, Khối chữ ký).
pub fn fixture_vietnamese_administrative_a4() -> WriterDocument {
    let mut body: Vec<Block> = Vec::new();

    // Header table: Tên cơ quan (left) | Quốc hiệu + Tiêu ngữ (right)
    body.push(Block::Table(WordTable {
        id: StableNodeId::next(),
        grid_cols: vec![Twip(3_600), Twip(5_755)],
        rows: vec![TableRow {
            id: StableNodeId::next(),
            is_header: false,
            cant_split: true,
            cells: vec![
                TableCell {
                    id: StableNodeId::next(),
                    grid_span: 1,
                    v_merge: None,
                    width: Some(Twip(3_600)),
                    blocks: vec![
                        Block::Paragraph(mk_p(0, "CƠ QUAN BAN HÀNH MẪU", ParagraphAlign::Center, true, 24)),
                        Block::Paragraph(mk_p(1, "Số: 01/TB-MẪU", ParagraphAlign::Center, false, 26)),
                    ],
                },
                TableCell {
                    id: StableNodeId::next(),
                    grid_span: 1,
                    v_merge: None,
                    width: Some(Twip(5_755)),
                    blocks: vec![
                        Block::Paragraph(mk_p(2, "CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM", ParagraphAlign::Center, true, 24)),
                        Block::Paragraph(mk_p(3, "Độc lập - Tự do - Hạnh phúc", ParagraphAlign::Center, true, 26)),
                        Block::Paragraph(mk_p(4, "Hà Nội, ngày 13 tháng 12 năm 2026", ParagraphAlign::Right, false, 26)),
                    ],
                },
            ],
        }],
    }));

    body.push(Block::Paragraph(mk_p(5, "THÔNG BÁO MẪU KIỂM THỬ", ParagraphAlign::Center, true, 28)));
    body.push(Block::Paragraph(mk_p(
        6,
        "Đây là đoạn văn bản mẫu căn đều hai lề nhằm kiểm thử chính xác việc ngắt dòng tiếng Việt có dấu, thụt đầu dòng và quy tắc không kéo giãn dòng cuối của Microsoft Word.",
        ParagraphAlign::Justify,
        false,
        28,
    )));

    // Signature & Nơi nhận two-column borderless table
    body.push(Block::Table(WordTable {
        id: StableNodeId::next(),
        grid_cols: vec![Twip(4_500), Twip(4_855)],
        rows: vec![TableRow {
            id: StableNodeId::next(),
            is_header: false,
            cant_split: true,
            cells: vec![
                TableCell {
                    id: StableNodeId::next(),
                    grid_span: 1,
                    v_merge: None,
                    width: Some(Twip(4_500)),
                    blocks: vec![
                        Block::Paragraph(mk_p(7, "Nơi nhận:", ParagraphAlign::Left, true, 24)),
                        Block::Paragraph(mk_p(8, "- Như trên;\n- Lưu: VT.", ParagraphAlign::Left, false, 22)),
                    ],
                },
                TableCell {
                    id: StableNodeId::next(),
                    grid_span: 1,
                    v_merge: None,
                    width: Some(Twip(4_855)),
                    blocks: vec![
                        Block::Paragraph(mk_p(9, "THỦ TRƯỞNG CƠ QUAN", ParagraphAlign::Center, true, 26)),
                        Block::Paragraph(mk_p(10, "(Ký, ghi rõ họ tên và đóng dấu)", ParagraphAlign::Center, false, 24)),
                    ],
                },
            ],
        }],
    }));

    WriterDocument {
        id: DocumentId::next(),
        revision: RevisionId(1),
        main_part: "word/document.xml".to_string(),
        body,
        final_section: SectionProps {
            page_width: Twip::A4_WIDTH,
            page_height: Twip::A4_HEIGHT,
            orientation: PageOrientation::Portrait,
            margin_top: Twip(1134),
            margin_bottom: Twip(1134),
            margin_left: Twip(1701),
            margin_right: Twip(850),
            break_type: SectionBreakType::NextPage,
            ..Default::default()
        },
        styles: WordStyleSheet::default(),
        has_track_changes: false,
        has_comments: false,
        has_vba: false,
    }
}

/// Generates a synthetic multi-section (Portrait 1-col -> Landscape 2-col) fixture.
pub fn fixture_multi_section_columns() -> WriterDocument {
    let mut p0 = mk_p(0, "Section 1 — Portrait A4 single column.", ParagraphAlign::Left, true, 28);
    p0.section_break = Some(SectionProps {
        page_width: Twip::A4_WIDTH,
        page_height: Twip::A4_HEIGHT,
        orientation: PageOrientation::Portrait,
        columns: 1,
        break_type: SectionBreakType::NextPage,
        ..Default::default()
    });
    let p1 = mk_p(
        1,
        "Section 2 — Landscape A4 two-column flow paragraph for multi-column pagination testing.",
        ParagraphAlign::Justify,
        false,
        24,
    );
    WriterDocument {
        id: DocumentId::next(),
        revision: RevisionId(1),
        main_part: "word/document.xml".to_string(),
        body: vec![Block::Paragraph(p0), Block::Paragraph(p1)],
        final_section: SectionProps {
            page_width: Twip::A4_WIDTH,
            page_height: Twip::A4_HEIGHT,
            orientation: PageOrientation::Landscape,
            columns: 2,
            break_type: SectionBreakType::NextPage,
            ..Default::default()
        },
        styles: WordStyleSheet::default(),
        has_track_changes: false,
        has_comments: false,
        has_vba: false,
    }
}

/// Generates a synthetic N-paragraph large document fixture (e.g. `paragraphs = 12_500` ≈ 500 pages).
pub fn fixture_large_document(paragraphs: usize) -> WriterDocument {
    let mut body = Vec::with_capacity(paragraphs);
    for i in 0..paragraphs {
        body.push(Block::Paragraph(mk_p(
            i,
            &format!(
                "Đoạn văn kiểm thử số {}: Tài liệu tổng hợp kích thước lớn phục vụ kiểm tra phân trang tuần tự, bộ nhớ giới hạn và tốc độ phản hồi của GearLayout.",
                i + 1
            ),
            ParagraphAlign::Justify,
            false,
            24,
        )));
    }
    WriterDocument {
        id: DocumentId::next(),
        revision: RevisionId(1),
        main_part: "word/document.xml".to_string(),
        body,
        final_section: SectionProps::default(),
        styles: WordStyleSheet::default(),
        has_track_changes: false,
        has_comments: false,
        has_vba: false,
    }
}

/// Evaluates a fixture against `GearLayout` and records a `WordReferenceComparison` entry
/// (optional `word_expected_pages` supplied by an external Windows MS Word reference run).
pub fn evaluate_fixture_for_reference(
    fixture_name: &str,
    doc: &WriterDocument,
    font_db: &FontDatabase,
    word_expected_pages: Option<usize>,
) -> WordReferenceComparison {
    let snap = LayoutSnapshot::build(doc, font_db, PaginationOptions::default());
    let first_page_paras = snap.pages.first().map(|p| p.paragraphs.len()).unwrap_or(0);
    let notes = match word_expected_pages {
        Some(expected) if expected == snap.page_count() => {
            "page count matches Microsoft Word reference".to_string()
        }
        Some(expected) => format!(
            "page count delta: gear={} vs word_ref={expected}",
            snap.page_count()
        ),
        None => "pending Microsoft Word reference measurement on Windows test host".to_string(),
    };
    WordReferenceComparison {
        fixture_name: fixture_name.to_string(),
        gear_page_count: snap.page_count(),
        word_page_count: word_expected_pages,
        gear_first_page_paragraphs: first_page_paras,
        max_line_width_delta_emu: None,
        notes,
    }
}

fn mk_p(idx: usize, text: &str, align: ParagraphAlign, bold: bool, sz_hp: u32) -> Paragraph {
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
                font_size: Some(HalfPoint(sz_hp)),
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
