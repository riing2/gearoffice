// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Capability Gate, Performance Instrumentation & Optional MS Word Reference Diff Types (§33, §34, §38).

use gear_writer_model::{Block, InlineContent, WriterDocument};

/// Performance metrics captured during a `LayoutSnapshot::build`.
#[derive(Clone, Debug, Default)]
pub struct LayoutDiagnostics {
    pub page_count: usize,
    pub paragraph_count: usize,
    pub table_count: usize,
    pub layout_ms: f64,
    pub is_complete: bool,
}

/// Capability gate determining whether a `WriterDocument` is eligible for native `GearLayout`
/// read-only preview vs requiring legacy fallback (§34, §36).
#[derive(Clone, Debug)]
pub struct LayoutCapabilityGate {
    pub eligible_for_native_preview: bool,
    pub unsupported_reasons: Vec<String>,
}

impl LayoutCapabilityGate {
    pub fn evaluate(doc: &WriterDocument) -> Self {
        let mut reasons = Vec::new();
        if doc.has_track_changes {
            reasons.push("document contains Track Changes revisions".to_string());
        }
        for blk in &doc.body {
            match blk {
                Block::PreservedUnknown(_) => {
                    reasons.push("document contains preserved unknown body block".to_string());
                    break;
                }
                Block::Paragraph(p) => {
                    for r in &p.runs {
                        if r.content
                            .iter()
                            .any(|c| matches!(c, InlineContent::DrawingPlaceholder { .. }))
                        {
                            reasons.push("document contains DrawingML / floating graphics".to_string());
                            break;
                        }
                    }
                }
                Block::Table(_) => {}
            }
        }
        Self {
            eligible_for_native_preview: reasons.is_empty(),
            unsupported_reasons: reasons,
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
