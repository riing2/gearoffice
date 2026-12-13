// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! `gear-writer` 1.0 — Independent Native Word Document Runtime.
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO direct or transitive `ibis-*` or GPUI dependencies.
//! Dependency chain: `gear-writer -> gear-writer-model + gear-writer-formats + gear-typography + gear-layout + gear-render + gear-ooxml + gear-model-primitives + gear-core`.

pub mod ai_bridge;
pub mod commands;
pub mod compat_lab;
pub mod ime;
pub mod pdf_export;
pub mod selection;
pub mod session;
pub mod table_ops;
pub mod tools;
pub mod undo;

#[cfg(test)]
mod tests;

pub use ai_bridge::{
    AiActionResult, AiWordAction, AiWordSelectionContext, capture_ai_context,
    execute_ai_word_action,
};
pub use commands::{WriterCommand, WriterError};
pub use compat_lab::{
    evaluate_fixture_for_reference, fixture_large_document, fixture_multi_section_columns,
    fixture_vietnamese_administrative_a4,
};
pub use ime::ImeCompositionState;
pub use pdf_export::{
    VectorPdfExportReport, export_session_to_vector_pdf_bytes, export_session_to_vector_pdf_file,
};
pub use selection::{DocumentPosition, NavigationKind, Selection, navigate_within_run};
pub use session::NativeWordSession;
pub use table_ops::{TableOp, apply_page_setup, apply_table_op_to_document};
pub use tools::{
    DocumentStatistics, FindMatch, FormatPainterState, MailMergeDataset, NavigationHeading,
    PdfExportPagePlan, apply_mail_merge_record, build_print_preview_and_pdf_plan,
    compute_word_statistics, extract_navigation_outline, find_all, replace_all_via_commands,
};
pub use undo::{UndoAction, UndoHistory, UndoTransaction};
