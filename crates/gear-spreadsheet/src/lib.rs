// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! `gear-spreadsheet` — Independent Native Spreadsheet Engine for GearOffice.
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO direct or transitive `ibis-*` dependencies.
//! Dependency chain: `gear-spreadsheet -> gear-ooxml -> gear-core`.

pub mod advanced_ops;
pub mod calc_boundary;
pub mod cell;
pub mod changeset;
pub mod commands;
pub mod error;
pub mod features;
pub mod large_fixture;
pub mod metadata;
pub mod native_grid;
pub mod numfmt;
pub mod patch;
pub mod pivot;
pub mod runtime;
pub mod search;
pub mod storage;
pub mod styles;
pub mod theme;
pub mod transform;
pub mod workbook;

pub use advanced_ops::{
    DataValidationRule, FilterPredicate, NamedRangeDef, NamedRangeRegistry,
    compute_fill_handle_patches, evaluate_autofilter_hidden_rows, find_matching_cells,
};
pub use calc_boundary::{CalcDataSource, CalcOutcome, CalcProvider, DependencyReadiness};
pub use cell::{CellError, CellValue, StreamedCell};
pub use changeset::{
    CellPatch, CellPatchValue, FormulaCache, UndoRedoStack, UndoStep, VersionedCellPatch,
    WorksheetChangeSet,
};
pub use commands::{CellUndoItem, GearCommand, TransactionUndoStack, UndoTransaction};
pub use error::GearSpreadsheetError;
pub use metadata::{ColMeta, FreezePane, MergeRange, RowMeta, WorksheetLayoutMeta};
pub use numfmt::{
    excel_serial_to_ymd_hms, format_number, resolve_num_fmt_code, ymd_to_excel_serial_1900,
};
pub use features::{ConditionalFormatRule, NativeChartKind, NativeChartSpec, StructuredTableSpec};
pub use native_grid::{GridSelection, NativeSpreadsheetGridState, VisibleGridRange};
pub use pivot::{PivotAggregation, PivotResultGrid, PivotResultRow, PivotTableSpec, compute_pivot_table};
pub use patch::{PatchStats, format_a1_ref, parse_a1_ref, patch_worksheet_xml_streaming};
pub use runtime::{NativeWorkbookRuntime, RuntimeSheetMeta, ViewportSlice, WorkbookFormatKind};
pub use search::{
    MatchOptions, SearchDirection, SearchLookIn, SearchMatch, SearchMatchKind, SearchRequest,
    SearchResult, SearchScope, has_excel_wildcard, is_text_match, match_text_span,
    normalize_nfc_with_spans, safe_replace_text,
};
pub use storage::{IndexedCellStore, OverlayCell, RowChunk};
pub use styles::{
    AlignmentSpec, BorderSideSpec, BorderSpec, CellXf, ColorRef, FillSpec, FontSpec,
    ProtectionSpec, StyleRegistry,
};
pub use large_fixture::{
    SHEET3_SYNTHETIC_COLS, SHEET3_SYNTHETIC_ROWS, build_synthetic_large_sheet_store,
};
pub use theme::{ThemePalette, apply_tint};
pub use transform::{LocalDataTable, TransformStep};
pub use workbook::{
    ActivationMetrics, CalcState, DirtyState, EditabilityState, GearWorkbook, LoadingState,
    MetadataState, ResidencyState, SaveMode, SaveState, TargetedSaveStats, WorkbookCapability,
    WorksheetLifecycle, WorksheetSlot, WorksheetStateSnapshot, WorksheetTrailingMeta,
    WorksheetVisibility, stream_worksheet_from_reader,
};
