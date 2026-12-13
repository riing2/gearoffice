// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! `gear-writer-formats` 1.0 — Independent WordprocessingML Format Engine (`DOCX`/`DOCM`/`DOTX`/`DOTM`).
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO direct or transitive `ibis-*` dependencies.
//! Dependency chain: `gear-writer-formats -> gear-writer-model -> gear-ooxml -> gear-model-primitives -> gear-core`.

pub mod error;
pub mod package;
pub mod parts;
pub mod reader;
pub mod structural;
pub mod writer;

#[cfg(test)]
mod tests;

pub use error::WriterFormatError;
pub use package::{WordConformance, WordFormatKind, WordPackageIndex};
pub use parts::{
    AbstractNumbering, BookmarkSpan, CommentEntry, ContentControlInfo, HeaderFooterPart,
    NoteEntry, NumberingLevel, NumberingTable, WordSettings, WordTheme,
};
pub use reader::{
    PropertyOrigin, ResolvedRunFormatting, WordDocumentPackage, WordInspectionSummary,
    read_word_file, read_word_package,
};
pub use structural::{
    StructuralWordMutation, apply_auxiliary_part_mutation, apply_structural_document_xml_mutation,
};
pub use writer::{
    WordChangeset, WordMutation, WordSaveReport, patch_main_document_xml,
    save_word_changeset_lossless,
};
