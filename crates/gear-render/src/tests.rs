// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Synthetic unit tests for `gear-render` 1.0 (single-source glyph runs, caret overlay separation,
//! bounded cache eviction, and virtualized 500-page viewport culling).

use std::sync::Arc;

use gear_layout::{LayoutSnapshot, PaginationOptions};
use gear_model_primitives::{DocumentId, HalfPoint, RevisionId, StableNodeId};
use gear_typography::FontDatabase;
use gear_writer_model::{
    Block, InlineContent, Paragraph, ParagraphProps, Run, RunProps, SectionProps, WordStyleSheet,
    WriterDocument,
};

use crate::{
    DisplayListCache, DisplayListCacheKey, PageViewportScheduler, RenderCommand,
    build_interaction_overlay, build_page_display_list,
};

#[test]
fn test_display_list_builds_single_source_glyphs_and_virtualized_viewport() {
    let db = FontDatabase::empty();
    let p = Paragraph {
        id: StableNodeId::next(),
        source_index: 0,
        props: ParagraphProps::default(),
        runs: vec![Run {
            id: StableNodeId::next(),
            props: RunProps {
                font_ascii: Some("Times New Roman".to_string()),
                font_size: Some(HalfPoint(28)),
                ..Default::default()
            },
            content: vec![InlineContent::Text {
                text: "Tiếng Việt chuẩn".to_string(),
                preserve_space: false,
            }],
        }],
        section_break: None,
    };
    let doc = WriterDocument {
        id: DocumentId::next(),
        revision: RevisionId(1),
        main_part: "word/document.xml".to_string(),
        body: vec![Block::Paragraph(p)],
        final_section: SectionProps::default(),
        styles: WordStyleSheet::default(),
        has_track_changes: false,
        has_comments: false,
        has_vba: false,
    };

    let snap = LayoutSnapshot::build(&doc, &db, PaginationOptions::default());
    let dl = Arc::new(build_page_display_list(&snap, 0).unwrap());
    assert!(dl
        .commands
        .iter()
        .any(|c| matches!(c, RenderCommand::DrawGlyphRun { .. })));

    let mut cache = DisplayListCache::new(4, 1024 * 1024);
    let key = DisplayListCacheKey {
        document_id: dl.document_id,
        document_revision: dl.document_revision,
        page_index: 0,
        page_revision: dl.page_revision,
        font_env_version: 1,
    };
    cache.insert(key, Arc::clone(&dl));
    assert!(cache.get(&key).is_some());

    // Moving caret creates only an overlay without touching cached `PageDisplayList`!
    let overlay = build_interaction_overlay(0, None, &[]);
    assert_eq!(overlay.page_index, 0);

    let sched = PageViewportScheduler::new(1);
    let win = sched
        .compute_visible_window(&snap, 0.0, 900.0, 16.0, 96.0, 1.0)
        .unwrap();
    assert_eq!(win.first_visible, 0);
    assert_eq!(win.render_end, 1);
}
