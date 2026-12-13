// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Unicode Grapheme Cluster, UTF-8 / UTF-16 / Scalar Index Mapping, and Vietnamese Editing
//! Safety (§14, §15).
//!
//! Strictly separates:
//! - UTF-8 byte offset (`usize`)
//! - UTF-16 code unit offset (`usize`)
//! - Unicode scalar value (code point) index (`usize`)
//! - Extended grapheme cluster index (`usize`)
//!
//! NEVER auto-normalizes NFC/NFD source text so bookmarks and Track Changes offsets remain exact!

use unicode_segmentation::UnicodeSegmentation;

/// Span of a single extended grapheme cluster in `text`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GraphemeCluster {
    pub cluster_index: usize,
    pub byte_start: usize,
    pub byte_end: usize,
    pub utf16_start: usize,
    pub utf16_end: usize,
    pub scalar_start: usize,
    pub scalar_end: usize,
}

/// Enumerates all extended grapheme clusters in `text` (preserving NFC and NFD Vietnamese
/// combining marks as single editable clusters without mutating the source string).
pub fn grapheme_clusters(text: &str) -> Vec<GraphemeCluster> {
    let mut out = Vec::new();
    let mut utf16_pos = 0usize;
    let mut scalar_pos = 0usize;
    for (cluster_index, (byte_start, g)) in text.grapheme_indices(true).enumerate() {
        let byte_end = byte_start + g.len();
        let utf16_len: usize = g.chars().map(char::len_utf16).sum();
        let scalar_len = g.chars().count();
        out.push(GraphemeCluster {
            cluster_index,
            byte_start,
            byte_end,
            utf16_start: utf16_pos,
            utf16_end: utf16_pos + utf16_len,
            scalar_start: scalar_pos,
            scalar_end: scalar_pos + scalar_len,
        });
        utf16_pos += utf16_len;
        scalar_pos += scalar_len;
    }
    out
}

/// Converts a UTF-8 byte offset to its corresponding UTF-16 code unit offset.
pub fn utf8_byte_to_utf16_offset(text: &str, byte_offset: usize) -> usize {
    let clamped = snap_to_char_boundary(text, byte_offset);
    text[..clamped].encode_utf16().count()
}

/// Converts a UTF-16 code unit offset to its corresponding UTF-8 byte offset.
pub fn utf16_offset_to_utf8_byte(text: &str, utf16_offset: usize) -> usize {
    let mut u16_acc = 0usize;
    for (byte_idx, ch) in text.char_indices() {
        if u16_acc >= utf16_offset {
            return byte_idx;
        }
        u16_acc += ch.len_utf16();
    }
    text.len()
}

/// Moves a caret left by one whole grapheme cluster (handles NFD Vietnamese marks cleanly!).
pub fn prev_grapheme_boundary(text: &str, byte_offset: usize) -> usize {
    let clamped = snap_to_char_boundary(text, byte_offset);
    if clamped == 0 {
        return 0;
    }
    text[..clamped]
        .grapheme_indices(true)
        .next_back()
        .map(|(idx, _)| idx)
        .unwrap_or(0)
}

/// Moves a caret right by one whole grapheme cluster.
pub fn next_grapheme_boundary(text: &str, byte_offset: usize) -> usize {
    let clamped = snap_to_char_boundary(text, byte_offset);
    if clamped >= text.len() {
        return text.len();
    }
    text[clamped..]
        .graphemes(true)
        .next()
        .map(|g| clamped + g.len())
        .unwrap_or(text.len())
}

/// Returns the UTF-8 byte range to delete on Backspace at `caret_byte` (deletes one whole
/// grapheme cluster so NFD Vietnamese combining marks never leave orphaned base letters).
pub fn backspace_range(text: &str, caret_byte: usize) -> std::ops::Range<usize> {
    let end = snap_to_char_boundary(text, caret_byte);
    let start = prev_grapheme_boundary(text, end);
    start..end
}

/// Returns the UTF-8 byte range to delete on Delete at `caret_byte`.
pub fn delete_range(text: &str, caret_byte: usize) -> std::ops::Range<usize> {
    let start = snap_to_char_boundary(text, caret_byte);
    let end = next_grapheme_boundary(text, start);
    start..end
}

#[inline]
pub fn snap_to_char_boundary(text: &str, mut byte_offset: usize) -> usize {
    byte_offset = byte_offset.min(text.len());
    while byte_offset > 0 && !text.is_char_boundary(byte_offset) {
        byte_offset -= 1;
    }
    byte_offset
}
