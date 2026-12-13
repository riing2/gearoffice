// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! `gear-spreadsheet` — Independent Native Spreadsheet Engine for GearOffice.
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO direct or transitive `ibis-*` dependencies.
//! Dependency chain: `gear-spreadsheet -> gear-ooxml -> gear-core`.

pub mod calc_boundary;
pub mod cell;
pub mod changeset;
pub mod error;
pub mod patch;
pub mod storage;
pub mod workbook;

pub use calc_boundary::{CalcDataSource, CalcOutcome, CalcProvider, DependencyReadiness};
pub use cell::{CellError, CellValue, StreamedCell};
pub use changeset::{
    CellPatch, CellPatchValue, UndoRedoStack, UndoStep, VersionedCellPatch, WorksheetChangeSet,
};
pub use error::GearSpreadsheetError;
pub use patch::{PatchStats, format_a1_ref, parse_a1_ref, patch_worksheet_xml_streaming};
pub use storage::{IndexedCellStore, OverlayCell, RowChunk};
pub use workbook::{
    ActivationMetrics, CalcState, DirtyState, EditabilityState, GearWorkbook, LoadingState,
    MetadataState, ResidencyState, SaveMode, SaveState, TargetedSaveStats, WorkbookCapability,
    WorksheetLifecycle, WorksheetSlot, WorksheetStateSnapshot, WorksheetTrailingMeta,
    WorksheetVisibility, stream_worksheet_from_reader,
};
