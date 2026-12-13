// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Synthetic unit & regression tests for `gear-typography` 1.0 (Vietnamese NFC/NFD,
//! grapheme/UTF-8/UTF-16 offsets, Word justify semantics, and bounded cache invalidation).

use std::sync::Arc;

use gear_model_primitives::{Emu, HalfPoint, StableNodeId};

use crate::{
    FontDescriptor, FontFaceId, LineAlign, LineBreakConfig, ShapedGlyph, ShapedRun, ShapedRunKey,
    TextDirection, TypographyCache, TypographyCacheLimits, WordSpacingProps, backspace_range,
    break_shaped_run_into_lines, find_break_opportunities, grapheme_clusters,
    next_grapheme_boundary, prev_grapheme_boundary, utf8_byte_to_utf16_offset,
    utf16_offset_to_utf8_byte,
};

#[test]
fn test_vietnamese_nfc_and_nfd_grapheme_and_offset_separation() {
    // NFC: "Việt" (precomposed ệ = U+1EC7)
    let nfc = "Việt";
    let nfc_clusters = grapheme_clusters(nfc);
    assert_eq!(nfc_clusters.len(), 4);
    assert_eq!(utf8_byte_to_utf16_offset(nfc, nfc.len()), 4);
    assert_eq!(utf16_offset_to_utf8_byte(nfc, 2), 2);

    // NFD: "Vie\u{0302}\u{0323}t" (base 'e' + circumflex + dot below = 1 grapheme cluster!)
    let nfd = "Vie\u{0302}\u{0323}t";
    let nfd_clusters = grapheme_clusters(nfd);
    assert_eq!(nfd_clusters.len(), 4);
    assert_eq!(nfd_clusters[2].byte_start, 2);
    assert_eq!(nfd_clusters[2].byte_end, 7); // 'e' (1) + U+0302 (2) + U+0323 (2) = 5 bytes
    assert_eq!(nfd_clusters[2].scalar_end - nfd_clusters[2].scalar_start, 3);
    assert_eq!(next_grapheme_boundary(nfd, 2), 7);
    assert_eq!(prev_grapheme_boundary(nfd, 7), 2);
    // Backspace after NFD Vietnamese character deletes the entire grapheme cluster atomically!
    assert_eq!(backspace_range(nfd, 7), 2..7);
}

#[test]
fn test_word_justify_never_stretches_last_line_and_respects_nbsp() {
    let text = "Cộng\u{00A0}hòa xã hội chủ nghĩa";
    let opps = find_break_opportunities(text);
    // Must NEVER break at the nonbreaking space U+00A0 between "Cộng" and "hòa"!
    let nbsp_end = "Cộng\u{00A0}".len();
    assert!(!opps.iter().any(|o| o.byte_offset == nbsp_end));

    // Build a deterministic synthetic shaped run (each char = 100_000 EMU).
    let mut glyphs = Vec::new();
    let mut pen = 0i64;
    for (idx, _ch) in text.char_indices() {
        glyphs.push(ShapedGlyph {
            glyph_id: 1,
            face_id: FontFaceId(1),
            cluster_byte_offset: idx,
            x_advance_emu: Emu(100_000),
            y_advance_emu: Emu::ZERO,
            x_offset_emu: Emu::ZERO,
            y_offset_emu: Emu::ZERO,
            pen_x_emu: Emu(pen),
            is_missing: false,
        });
        pen += 100_000;
    }
    let run = ShapedRun {
        text: text.to_string(),
        direction: TextDirection::Ltr,
        requested_family: "Times New Roman".to_string(),
        font_size: HalfPoint(28),
        glyphs,
        total_advance_emu: Emu(pen),
        line_metrics: None,
        substitutions: Vec::new(),
        warnings: Vec::new(),
    };
    let lines = break_shaped_run_into_lines(
        &run,
        &LineBreakConfig {
            max_width_emu: Emu(1_500_000),
            align: LineAlign::Justify,
            direction: TextDirection::Ltr,
            do_not_expand_shift_return: true,
        },
    );
    assert!(lines.len() >= 2);
    // Word rule: last line MUST NOT be stretched!
    assert_eq!(lines.last().unwrap().justify_extra_per_space_emu, Emu::ZERO);
    assert!(lines.last().unwrap().is_last_line);
}

#[test]
fn test_bounded_cache_and_incremental_paragraph_invalidation() {
    let mut cache = TypographyCache::new(TypographyCacheLimits {
        max_font_metrics: 2,
        max_glyph_metrics: 4,
        max_shaped_runs: 2,
    });
    let p1 = StableNodeId(10);
    let p2 = StableNodeId(20);
    let p3 = StableNodeId(30);
    let dummy = Arc::new(ShapedRun {
        text: "abc".to_string(),
        direction: TextDirection::Ltr,
        requested_family: "Times New Roman".to_string(),
        font_size: HalfPoint(24),
        glyphs: Vec::new(),
        total_advance_emu: Emu::ZERO,
        line_metrics: None,
        substitutions: Vec::new(),
        warnings: Vec::new(),
    });
    let mk = |pid: StableNodeId, t: &str| ShapedRunKey {
        paragraph_id: Some(pid),
        text: t.to_string(),
        font: FontDescriptor::new("Times New Roman"),
        font_size: HalfPoint(24),
        direction: TextDirection::Ltr,
        spacing: WordSpacingProps::default(),
    };

    cache.insert_shaped_run(mk(p1, "a"), Arc::clone(&dummy));
    cache.insert_shaped_run(mk(p2, "b"), Arc::clone(&dummy));
    assert_eq!(cache.shaped_run_count(), 2);
    // Bounded eviction keeps size <= 2
    cache.insert_shaped_run(mk(p3, "c"), Arc::clone(&dummy));
    assert_eq!(cache.shaped_run_count(), 2);
    // Incremental invalidation removes ONLY p2
    assert_eq!(cache.invalidate_paragraph(p2), 1);
    assert_eq!(cache.shaped_run_count(), 1);
}
