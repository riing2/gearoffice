// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! `gear-writer-model` 1.0 — Independent Flow-Based Word Document Model & Lossless DOCX
//! Vertical Slice for GearOffice.
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO direct or transitive `ibis-*` dependencies.
//! Dependency chain: `gear-writer-model -> gear-model-primitives + gear-ooxml + gear-core`.

pub mod docx;
pub mod model;

pub use docx::{patch_docx_paragraph_lossless, read_docx_file, read_docx_from_package};
pub use model::{
    Block, InlineContent, NumberingRef, PageOrientation, Paragraph, ParagraphAlign, ParagraphProps,
    Run, RunProps, SectionBreakType, SectionProps, TableCell, TableRow, VerticalMerge,
    WordStyleDef, WordStyleSheet, WordTable, WriterDocument,
};
