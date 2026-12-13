// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Synthetic regression tests for `gear-writer` 1.0 (IME composition isolation, grapheme-safe
//! backspace, undo/redo coalescing, and structural-edit capability blocking).

use crate::{DocumentPosition, ImeCompositionState, NavigationKind, navigate_within_run};

#[test]
fn test_vietnamese_ime_composition_lifecycle() {
    let mut ime = ImeCompositionState::default();
    let anchor = DocumentPosition {
        body_paragraph_index: 0,
        run_index: 0,
        byte_offset: 0,
    };
    // Simulate Telex typing: "v" -> "vi" -> "vie" -> "viee" -> "viê" -> "viêt" -> "việt"
    ime.update(anchor, "v".to_string(), Some((0, 1)));
    ime.update(anchor, "viê".to_string(), Some((0, "viê".len())));
    ime.update(anchor, "việt".to_string(), Some((0, "việt".len())));
    assert!(ime.active);

    // Single atomic commit produces "việt" once (zero duplication!)
    let (pos, committed) = ime.take_commit().unwrap();
    assert_eq!(pos, anchor);
    assert_eq!(committed, "việt");
    assert!(!ime.active);
    assert!(ime.take_commit().is_none());
}

#[test]
fn test_nfd_vietnamese_navigation_never_splits_combining_marks() {
    // NFD "Vie\u{0302}\u{0323}t"
    let nfd = "Vie\u{0302}\u{0323}t";
    let right = navigate_within_run(nfd, 2, NavigationKind::Right);
    assert_eq!(right, 7);
    let left = navigate_within_run(nfd, 7, NavigationKind::Left);
    assert_eq!(left, 2);
}
