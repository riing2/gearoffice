// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Strict Recursive Capability Gate, Performance Instrumentation & Optional MS Word
//! Reference Comparison Types (`gear-layout` 1.1, §3, §30, §38).
//!
//! Strictly separates:
//! - `native_read_supported`
//! - `native_render_supported`
//! - `native_edit_supported`
//! - `native_save_supported`
//!
//! Recursively inspects body paragraphs, nested tables, inline fields, drawings, footnotes,
//! Track Changes, comments, VBA, and section breaks. Never claims edit/render support for
//! documents containing unsupported features.

use gear_writer_model::{Block, InlineContent, SectionBreakType, WordTable, WriterDocument};

/// Performance metrics captured during a `LayoutSnapshot::build` or incremental relayout.
#[derive(Clone, Debug, Default)]
pub struct LayoutDiagnostics {
    pub page_count: usize,
    pub paragraph_count: usize,
    pub table_count: usize,
    pub layout_ms: f64,
    pub is_complete: bool,
    pub estimated_memory_bytes: usize,
}

/// Fine-grained recursive capability classification (§3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutCapabilityGate {
    pub native_read_supported: bool,
    pub native_render_supported: bool,
    pub native_edit_supported: bool,
    pub native_save_supported: bool,
    /// Convenience alias for `native_render_supported`.
    pub eligible_for_native_preview: bool,
    pub render_blockers: Vec<String>,
    pub edit_blockers: Vec<String>,
    /// Legacy alias collecting all blockers.
    pub unsupported_reasons: Vec<String>,
}

impl LayoutCapabilityGate {
    pub fn evaluate(doc: &WriterDocument) -> Self {
        let mut render_blockers = Vec::new();
        let mut edit_blockers = Vec::new();

        if doc.has_track_changes {
            render_blockers.push("document contains Track Changes revisions".to_string());
            edit_blockers.push("Track Changes editing not yet supported natively".to_string());
        }
        if doc.has_comments {
            render_blockers.push("document contains margin comments".to_string());
        }
        if doc.has_vba {
            // DOCM VBA is preserved byte-for-byte on save, never executed!
            edit_blockers.push("DOCM macro-enabled editing requires explicit macro-safe opt-in".to_string());
        }

        let mut flags = RecursiveFeatureFlags::default();
        for blk in &doc.body {
            scan_block(blk, 0, &mut flags);
        }

        if flags.has_unknown_block {
            render_blockers.push("document contains preserved unknown body block".to_string());
            edit_blockers.push("preserved unknown body block requires legacy fallback".to_string());
        }
        if flags.has_drawing {
            render_blockers.push("document contains DrawingML / floating graphics".to_string());
            edit_blockers.push("DrawingML / floating graphics editing not yet native".to_string());
        }
        if flags.has_footnote_ref {
            render_blockers.push("document contains footnote references (body-only layout)".to_string());
        }
        if flags.has_complex_field {
            edit_blockers.push("document contains dynamic Word fields".to_string());
        }
        if flags.has_nested_table {
            edit_blockers.push("nested table structural editing not yet supported natively".to_string());
        }
        if flags.has_continuous_section_break {
            render_blockers.push("continuous mid-page section break geometry not yet verified".to_string());
        }

        let native_read_supported = true;
        let native_render_supported = render_blockers.is_empty();
        let native_edit_supported = native_render_supported && edit_blockers.is_empty();
        let native_save_supported = true; // Targeted run-aware lossless writer supports DOCX/DOCM!

        let mut unsupported_reasons = render_blockers.clone();
        for b in &edit_blockers {
            if !unsupported_reasons.contains(b) {
                unsupported_reasons.push(b.clone());
            }
        }

        Self {
            native_read_supported,
            native_render_supported,
            native_edit_supported,
            native_save_supported,
            eligible_for_native_preview: native_render_supported,
            render_blockers,
            edit_blockers,
            unsupported_reasons,
        }
    }
}

#[derive(Default)]
struct RecursiveFeatureFlags {
    has_unknown_block: bool,
    has_drawing: bool,
    has_footnote_ref: bool,
    has_complex_field: bool,
    has_nested_table: bool,
    has_continuous_section_break: bool,
}

fn scan_block(blk: &Block, table_depth: usize, flags: &mut RecursiveFeatureFlags) {
    match blk {
        Block::PreservedUnknown(_) => flags.has_unknown_block = true,
        Block::Paragraph(p) => {
            if let Some(ref sb) = p.section_break {
                if sb.break_type == SectionBreakType::Continuous {
                    flags.has_continuous_section_break = true;
                }
            }
            for r in &p.runs {
                for c in &r.content {
                    match c {
                        InlineContent::DrawingPlaceholder { .. } => flags.has_drawing = true,
                        InlineContent::FootnoteRef(_) => flags.has_footnote_ref = true,
                        InlineContent::Field { .. } => flags.has_complex_field = true,
                        _ => {}
                    }
                }
            }
        }
        Block::Table(tbl) => {
            if table_depth > 0 {
                flags.has_nested_table = true;
            }
            scan_table(tbl, table_depth + 1, flags);
        }
    }
}

fn scan_table(tbl: &WordTable, next_depth: usize, flags: &mut RecursiveFeatureFlags) {
    for row in &tbl.rows {
        for cell in &row.cells {
            for blk in &cell.blocks {
                scan_block(blk, next_depth, flags);
            }
        }
    }
}

/// Optional test-only reference comparison record against Microsoft Word (§38).
/// Microsoft Word is NEVER a runtime dependency of GearOffice.
#[derive(Clone, Debug)]
pub struct WordReferenceComparison {
    pub fixture_name: String,
    pub gear_page_count: usize,
    pub word_page_count: Option<usize>,
    pub gear_first_page_paragraphs: usize,
    pub max_line_width_delta_emu: Option<i64>,
    pub notes: String,
}
