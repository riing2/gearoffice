// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice contributors.
//! On-Demand Native Presentation Consumer (`gear-presentation-model` + `gear-presentation-formats`).
//!
//! Progressive loading (metadata first, single visible slide on demand, ZERO eager media decode)
//! and transactional targeted save with mandatory `SourceIdentity` verification.
//! Legacy `ibis-office-pptx` remains the default renderer/editor until native rendering is verified.

#[cfg(not(target_family = "wasm"))]
use std::path::Path;

#[cfg(not(target_family = "wasm"))]
use gear_ooxml::{PackageReader, SourceIdentity};
#[cfg(not(target_family = "wasm"))]
use gear_presentation_formats::{
    PresentationChangeset, PresentationFormatError, PresentationPackageIndex,
    PresentationSaveReport, load_slide_content, open_presentation_metadata,
    save_presentation_changeset_lossless,
};
#[cfg(not(target_family = "wasm"))]
use gear_presentation_model::{PresentationCapabilityGate, PresentationDocument};

#[cfg(not(target_family = "wasm"))]
pub struct NativePresentationSession {
    pub index: PresentationPackageIndex,
    pub document: PresentationDocument,
    pub capability_gate: PresentationCapabilityGate,
}

/// Progressive open: reads metadata + loads ONLY `initial_slide_index` on demand (§7).
#[cfg(not(target_family = "wasm"))]
pub fn open_presentation_progressive_on_demand(
    path: &Path,
    initial_slide_index: usize,
) -> Result<NativePresentationSession, PresentationFormatError> {
    let (index, mut document) = open_presentation_metadata(path)?;
    if let Some(slide) = document.slides.get_mut(initial_slide_index) {
        let pkg = PackageReader::open(path)?;
        load_slide_content(&pkg, slide)?;
    }
    let capability_gate = PresentationCapabilityGate::evaluate(&document);
    Ok(NativePresentationSession {
        index,
        document,
        capability_gate,
    })
}

/// Applies targeted presentation edits transactionally with mandatory `SourceIdentity`.
#[cfg(not(target_family = "wasm"))]
pub fn save_native_presentation_changeset(
    src_path: &Path,
    dst_path: &Path,
    changeset: &PresentationChangeset,
    expected_identity: &SourceIdentity,
) -> Result<PresentationSaveReport, PresentationFormatError> {
    save_presentation_changeset_lossless(src_path, dst_path, changeset, Some(expected_identity))
}
