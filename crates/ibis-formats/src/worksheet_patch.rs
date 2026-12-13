// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice contributors.
//! Compatibility re-export delegating worksheet XML patching directly to the independent
//! `gear-spreadsheet` crate (zero duplicated implementation!).

pub use gear_spreadsheet::{
    CellPatch, CellPatchValue, PatchStats, PatchStats as WorksheetPatchStats, WorksheetChangeSet,
    format_a1_ref, parse_a1_ref, patch_worksheet_xml_streaming,
};
