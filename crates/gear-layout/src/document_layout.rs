// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Immutable Document Layout Snapshot (`gear-layout` 1.0, §13, §35).
//!
//! Strictly separates source semantics (`WriterDocument`) from computed page/paragraph/line
//! fragments (`LayoutSnapshot`) and provides neutral geometry for future `GearRender`.

use std::collections::HashMap;
use std::time::Instant;

use gear_model_primitives::{DocumentId, RevisionId, StableNodeId};
use gear_typography::FontDatabase;
use gear_writer_model::WriterDocument;

use crate::diagnostics::{LayoutCapabilityGate, LayoutDiagnostics};
use crate::pagination::{PageSnapshot, PaginationOptions, paginate_document};
use crate::paragraph_layout::LaidOutParagraph;
use crate::table_layout::LaidOutTable;

/// Immutable layout snapshot tied to a specific `(DocumentId, RevisionId)`.
#[derive(Clone, Debug)]
pub struct LayoutSnapshot {
    pub document_id: DocumentId,
    pub revision: RevisionId,
    pub pages: Vec<PageSnapshot>,
    pub is_complete: bool,
    /// Maps `StableNodeId` (paragraph or table) -> 0-based page indices where it appears.
    pub node_to_pages: HashMap<StableNodeId, Vec<usize>>,
    pub paragraphs_by_id: HashMap<StableNodeId, LaidOutParagraph>,
    pub tables_by_id: HashMap<StableNodeId, LaidOutTable>,
    pub capability_gate: LayoutCapabilityGate,
    pub diagnostics: LayoutDiagnostics,
}

impl LayoutSnapshot {
    /// Builds an immutable layout snapshot for `doc` without mutating `doc`.
    pub fn build(
        doc: &WriterDocument,
        font_db: &FontDatabase,
        opts: PaginationOptions,
    ) -> Self {
        let t0 = Instant::now();
        let capability_gate = LayoutCapabilityGate::evaluate(doc);
        let out = paginate_document(doc, font_db, opts);
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let mut node_to_pages: HashMap<StableNodeId, Vec<usize>> = HashMap::new();
        for (page_idx, page) in out.pages.iter().enumerate() {
            for pf in &page.paragraphs {
                node_to_pages
                    .entry(pf.paragraph_id)
                    .or_default()
                    .push(page_idx);
            }
            for tf in &page.tables {
                node_to_pages.entry(tf.table_id).or_default().push(page_idx);
            }
        }

        let paragraphs_by_id = out
            .laid_out_paragraphs
            .into_iter()
            .map(|p| (p.paragraph_id, p))
            .collect();
        let tables_by_id = out
            .laid_out_tables
            .into_iter()
            .map(|t| (t.table_id, t))
            .collect();

        let diagnostics = LayoutDiagnostics {
            page_count: out.pages.len(),
            paragraph_count: doc.paragraph_count(),
            table_count: doc.table_count(),
            layout_ms: elapsed_ms,
            is_complete: out.is_complete,
        };

        Self {
            document_id: doc.id,
            revision: doc.revision,
            pages: out.pages,
            is_complete: out.is_complete,
            node_to_pages,
            paragraphs_by_id,
            tables_by_id,
            capability_gate,
            diagnostics,
        }
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    pub fn pages_for_node(&self, id: StableNodeId) -> &[usize] {
        self.node_to_pages.get(&id).map(Vec::as_slice).unwrap_or(&[])
    }
}
