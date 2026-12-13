// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! `gear-presentation-formats` 1.0 — Independent PresentationML (`PPTX`/`PPTM`/`PPSX`/`PPSM`/`POTX`/`POTM`)
//! Progressive Reader & Transactional Lossless Targeted Writer for GearOffice.
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO direct or transitive `ibis-*` dependencies.
//! Dependency chain: `gear-presentation-formats -> gear-presentation-model + gear-ooxml + gear-model-primitives + gear-core`.

pub mod error;
pub mod package;
pub mod reader;
pub mod writer;

#[cfg(test)]
mod tests;

pub use error::PresentationFormatError;
pub use package::{PresentationFormatKind, PresentationPackageIndex, SlideOrderEntry};
pub use reader::{load_slide_content, open_presentation_metadata};
pub use writer::{
    PresentationChangeset, PresentationMutation, PresentationSaveReport,
    save_presentation_changeset_lossless,
};
