// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice contributors.
//! Compatibility re-export delegating `LazyWorkbookStore` and streaming worksheet parsing
//! directly to the independent `gear-spreadsheet` crate (zero duplicated implementation!).

pub use gear_ooxml::{PackageEntry as FileBackedEntry, PackageReader as FileBackedPackage};
pub use gear_spreadsheet::{
    ActivationMetrics, CalcState, DirtyState, EditabilityState, GearWorkbook as LazyWorkbookStore,
    LoadingState, MetadataState, ResidencyState, RowChunk, SaveMode, SaveState, StreamedCell,
    TargetedSaveStats, WorkbookCapability, WorksheetLifecycle, WorksheetSlot,
    WorksheetStateSnapshot, WorksheetTrailingMeta, stream_worksheet_from_reader,
};

use std::sync::Arc;

use gear_core::CancellationToken;

use crate::Error;

/// Backward-compatible wrapper parsing an in-memory `&str` slice via `gear_spreadsheet::stream_worksheet_from_reader`.
pub fn stream_worksheet_rows_chunked(
    xml: &str,
    shared_strings: &[String],
    first_chunk_rows: usize,
    chunk_rows: usize,
    cancel: &CancellationToken,
    on_chunk: impl FnMut(RowChunk),
) -> Result<usize, Error> {
    let interned: Vec<Arc<str>> = shared_strings.iter().map(|s| Arc::from(s.as_str())).collect();
    let cursor = std::io::Cursor::new(xml.as_bytes());
    let (rows, _) = stream_worksheet_from_reader(
        cursor,
        &interned,
        first_chunk_rows,
        chunk_rows,
        cancel,
        on_chunk,
    )
    .map_err(|e| Error::new(e.to_string()))?;
    Ok(rows)
}
