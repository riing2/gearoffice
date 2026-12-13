// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! `gear-presentation-model` 1.0 — Independent Authoritative PresentationML Model for GearOffice.
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO direct or transitive `ibis-*` dependencies.
//! Dependency chain: `gear-presentation-model -> gear-model-primitives + gear-core`.

pub mod model;

pub use model::{
    ImageCrop, PresentationCapabilityGate, PresentationDocument, PresentationTheme, ShapeFill,
    ShapeLine, ShapeShadow, ShapeTransform, SlideComment, SlideLayoutRef, SlideMasterRef,
    SlideNode, SlideParagraph, SlideShape, SlideShapeKind, SlideTableCell, SlideTableRow,
    SlideTextRun, SlideTransition, TextAnchor, TextAutoFit, TextBody, TextVertical,
};
