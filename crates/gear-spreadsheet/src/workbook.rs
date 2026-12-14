// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearSpreadsheet 1.0 — Independent Native Workbook Engine.
//!
//! Powered by `gear-ooxml` 1.1 (`PackageReader`, `StreamingPackageWriter`, zero-alloc
//! `XmlStreamReader::next_borrowed` + `NamespaceId`) and `gear-core` (`GearScheduler`,
//! `GearMemoryBudget`, `DocumentRevisionGuard`, `CancellationToken`).
//!
//! Key guarantees:
//! - **P0 Concurrent Save Safety**: Revision-stamped `ChangeSequence`, `SaveMode` (`InPlace`,
//!   `ExportCopy`, `SaveAsRebind`), serialized `save_lock`, selective `commit_saved_up_to(seq)`
//!   so edits/Undo/Redo occurring during save are NEVER lost!
//! - **P0 Partial Worksheet Editing**: Orthogonal `LoadingState`, `ResidencyState`,
//!   `MetadataState`, `EditabilityState`, `CalcState`, `DirtyState`, `SaveState`. Edits to
//!   unloaded ranges return `Err(RangeNotLoaded)`; edits to loaded ranges write into the
//!   authoritative mutation overlay so late source chunks never overwrite them or duplicate cells.
//! - **P0 Concurrency & Lifecycle Safety**: Per-worksheet `CancellationToken` map, `closed` flag,
//!   stable `sheet_id`, and `load_generation` guards.
//! - **Incremental Memory Budget during Streaming**: Reserves `GearMemoryBudget` per chunk
//!   during streaming and evicts clean inactive source chunks immediately while keeping dirty
//!   mutation overlays 100% protected.
//! - **Indexed Sparse Cell Storage**: O(log C + log K) random cell lookup and O(log C + K)
//!   viewport query via [`IndexedCellStore`].

use std::collections::HashMap;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use gear_core::{
    CancellationToken, DocumentRevisionGuard, GearMemoryBudget, GearScheduler, TaskPriority,
};
use gear_ooxml::{
    BorrowedEvent, NamespaceId, PackageReader, StreamingPackageWriter, XmlScratch, XmlStreamReader,
    read_relationships, resolve_main_document_part, unescape_xml_entities_into,
};

use crate::calc_boundary::{CalcDataSource, DependencyReadiness};
use crate::cell::{CellError, CellValue, StreamedCell};
use crate::changeset::{CellPatch, CellPatchValue, UndoRedoStack, UndoStep, WorksheetChangeSet};
use crate::commands::{CellUndoItem, GearCommand, TransactionUndoStack, UndoTransaction};
use crate::error::GearSpreadsheetError;
use crate::metadata::{ColMeta, FreezePane, MergeRange, RowMeta, WorksheetLayoutMeta};
use crate::numfmt::format_number;
use crate::patch::{parse_a1_ref, patch_worksheet_xml_streaming};
use crate::storage::{IndexedCellStore, RowChunk};
use crate::styles::StyleRegistry;
use crate::theme::ThemePalette;

/// Visibility of a worksheet tab (ECMA-376 §18.18.68 `ST_SheetState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorksheetVisibility {
    Visible,
    Hidden,
    VeryHidden,
}

/// Orthogonal loading state for a worksheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadingState {
    Unloaded,
    Queued,
    Loading,
    PartiallyReady {
        loaded_rows: usize,
        total_rows_hint: Option<usize>,
    },
    Ready,
    Failed(String),
    Cancelled,
    Evicted,
}

/// Orthogonal residency state for source chunks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResidencyState {
    NotResident,
    PartiallyResident,
    FullyResident,
    EvictedWithOverlay,
}

/// Orthogonal metadata completeness state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetadataState {
    Incomplete,
    Complete,
}

/// Orthogonal editability state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditabilityState {
    ReadOnlyUnloaded,
    LoadedRegionEditable,
    FullyEditable,
}

/// Orthogonal calculation state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalcState {
    Clean,
    PendingDependency,
    Calculating,
    Calculated,
}

/// Orthogonal dirty state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirtyState {
    Clean,
    Dirty,
}

/// Orthogonal save state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveState {
    Idle,
    Saving,
}

/// Save semantics distinguishing in-place save, export copy, and Save As source rebinding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveMode {
    /// Save back to the current source path and retire saved mutations (`seq <= snapshot_seq`).
    InPlace,
    /// Write a copy to another path without changing source binding or clearing dirty state.
    ExportCopy,
    /// Save to a new path, rebind source `PackageReader` to that path, and retire saved mutations.
    SaveAsRebind,
}

/// Backward-compatible projection of per-worksheet lifecycle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorksheetLifecycle {
    Unloaded,
    Queued,
    Loading,
    PartiallyLoaded {
        loaded_rows: usize,
        total_rows_hint: Option<usize>,
    },
    Ready,
    Calculating,
    Failed(String),
    Cancelled,
    Dirty,
    Evicted,
}

impl WorksheetLifecycle {
    pub fn is_materialized(&self) -> bool {
        matches!(
            self,
            Self::PartiallyLoaded { .. } | Self::Ready | Self::Calculating | Self::Dirty
        )
    }

    pub fn is_dirty(&self) -> bool {
        matches!(self, Self::Dirty)
    }
}

/// Complete orthogonal state snapshot for one worksheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorksheetStateSnapshot {
    pub stable_id: u32,
    pub name: String,
    pub source_part: String,
    pub visibility: WorksheetVisibility,
    pub loading: LoadingState,
    pub residency: ResidencyState,
    pub metadata: MetadataState,
    pub editability: EditabilityState,
    pub is_dirty: bool,
    pub calc_state: CalcState,
    pub resident: bool,
    pub editable: bool,
    pub metadata_complete: bool,
    pub load_generation: u64,
    pub row_count: usize,
    pub cell_count: usize,
    pub memory_bytes: usize,
}

/// Trailing/structural metadata discovered during streaming worksheet parse.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorksheetTrailingMeta {
    pub merge_count: usize,
    pub has_freeze_panes: bool,
    pub has_conditional_formatting: bool,
    pub has_data_validation: bool,
    pub has_auto_filter: bool,
    pub has_drawings: bool,
    pub has_tables: bool,
    pub has_extensions: bool,
}

/// Capability probe result used by the production router (`read_file.rs`) before any eager load.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkbookCapability {
    pub eligible_for_native: bool,
    pub sheet_count: usize,
    pub has_vba: bool,
    pub has_digital_signatures: bool,
    pub has_drawings_or_charts: bool,
    pub has_pivot_tables: bool,
    pub has_external_links: bool,
    pub reason: String,
}

/// Exact measured performance metrics returned on every sheet activation.
#[derive(Clone, Debug)]
pub struct ActivationMetrics {
    pub sheet_index: usize,
    pub sheet_name: String,
    pub cached_hit: bool,
    pub tab_click_ms: f64,
    pub first_visible_cells_ms: f64,
    pub first_correct_viewport_ms: f64,
    pub fully_loaded_ms: f64,
    pub row_count: usize,
    pub cell_count: usize,
    pub metadata_complete: bool,
    pub trailing_meta: WorksheetTrailingMeta,
    pub evicted_sheets: Vec<String>,
}

/// Exact measured performance metrics returned on streaming lossless save.
#[derive(Clone, Debug)]
pub struct TargetedSaveStats {
    pub copied_raw_parts: usize,
    pub rewritten_parts: usize,
    pub patch_ms: f64,
    pub zip_write_ms: f64,
    pub validation_ms: f64,
    pub atomic_replace_ms: f64,
    pub elapsed_ms: f64,
    pub saved_revision: u64,
    pub still_dirty_after_save: bool,
}

/// Zero-allocation GearOOXML 1.1 streaming worksheet parser over any `R: BufRead`.
///
/// Extracts typed cells AND sparse layout metadata (row heights, hidden rows, column widths,
/// merged ranges, freeze panes, gridlines, and exact `max_occupied_row`/`max_occupied_col`).
pub fn stream_worksheet_from_reader_with_layout<R: BufRead>(
    reader: R,
    shared_strings: &[Arc<str>],
    first_chunk_rows: usize,
    chunk_rows: usize,
    cancel: &CancellationToken,
    mut on_chunk: impl FnMut(RowChunk),
) -> Result<(usize, WorksheetTrailingMeta, WorksheetLayoutMeta), GearSpreadsheetError> {
    let mut xml_reader = XmlStreamReader::new(reader);
    let mut scratch = XmlScratch::new();
    let mut attr_buf = String::with_capacity(64);

    let mut meta = WorksheetTrailingMeta::default();
    let mut layout = WorksheetLayoutMeta::default();
    let mut in_sheet_data = false;
    let mut in_row = false;
    let mut in_cell = false;
    let mut in_v = false;
    let mut in_f = false;
    let mut in_is = false;
    let mut in_t = false;

    let mut cur_row_num = 0u32;
    let mut cur_col_num = 0u32;
    let mut fallback_col = 0u32;
    // Compact cell type tag: 0=num/default, 1=s(shared), 2=inlineStr, 3=str, 4=b, 5=e
    let mut cur_t_kind = 0u8;
    let mut cur_style_idx = 0u32;
    let mut cur_v = String::with_capacity(32);
    let mut cur_f: Option<String> = None;
    let mut cur_f_is_shared = false;
    let mut cur_is_text = String::with_capacity(32);

    let mut total_rows = 0usize;
    let mut current_limit = first_chunk_rows.max(1);
    let mut chunk_cells: Vec<StreamedCell> = Vec::with_capacity(current_limit * 6);
    let mut chunk_row_count = 0usize;
    let mut chunk_first_row = u32::MAX;
    let mut chunk_last_row = 0u32;

    loop {
        let ev = xml_reader.next_borrowed(&mut scratch)?;
        match ev {
            BorrowedEvent::Eof => break,
            BorrowedEvent::Start { ns } if ns.is_spreadsheetml() => match scratch.local_name() {
                "sheetView" => {
                    for i in 0..scratch.attr_count() {
                        if scratch.attr_name(i) == "showGridLines" {
                            layout.show_gridlines = scratch.attr_raw_value(i) != "0";
                        }
                    }
                }
                "sheetFormatPr" => {
                    for i in 0..scratch.attr_count() {
                        match scratch.attr_name(i) {
                            "defaultRowHeight" => {
                                if let Ok(h) = scratch.attr_raw_value(i).parse::<f64>() {
                                    layout.default_row_height_pt = h;
                                }
                            }
                            "defaultColWidth" => {
                                if let Ok(w) = scratch.attr_raw_value(i).parse::<f64>() {
                                    layout.default_col_width_chars = w;
                                }
                            }
                            _ => {}
                        }
                    }
                }
                "col" => {
                    let mut min_c = 0u32;
                    let mut max_c = 0u32;
                    let mut cm = ColMeta::default();
                    for i in 0..scratch.attr_count() {
                        let v = scratch.attr_raw_value(i);
                        match scratch.attr_name(i) {
                            "min" => min_c = v.parse::<u32>().unwrap_or(0),
                            "max" => max_c = v.parse::<u32>().unwrap_or(0),
                            "width" => cm.width_chars = v.parse::<f64>().ok(),
                            "hidden" => cm.hidden = v == "1" || v == "true",
                            "outlineLevel" => cm.outline_level = v.parse().unwrap_or(0),
                            "collapsed" => cm.collapsed = v == "1" || v == "true",
                            "style" => cm.style_idx = v.parse().ok(),
                            _ => {}
                        }
                    }
                    if min_c >= 1 && max_c >= min_c && (max_c - min_c) <= 16_384 {
                        for c in min_c..=max_c {
                            layout.cols.insert(c - 1, cm.clone());
                        }
                    }
                }
                "sheetData" => in_sheet_data = true,
                "row" if in_sheet_data => {
                    if cancel.is_cancelled() {
                        return Err(GearSpreadsheetError::Cancelled);
                    }
                    in_row = true;
                    fallback_col = 0;
                    let mut r_val = total_rows as u32;
                    let mut rm = RowMeta::default();
                    let mut has_rm = false;
                    for i in 0..scratch.attr_count() {
                        let v = scratch.attr_raw_value(i);
                        match scratch.attr_name(i) {
                            "r" => {
                                if let Ok(n) = v.parse::<u32>() {
                                    r_val = n.saturating_sub(1);
                                }
                            }
                            "ht" => {
                                if let Ok(h) = v.parse::<f64>() {
                                    rm.height_pt = Some(h);
                                    has_rm = true;
                                }
                            }
                            "hidden" if v == "1" || v == "true" => {
                                rm.hidden = true;
                                has_rm = true;
                            }
                            "outlineLevel" => {
                                if let Ok(ol) = v.parse::<u8>() {
                                    if ol > 0 {
                                        rm.outline_level = ol;
                                        has_rm = true;
                                    }
                                }
                            }
                            "collapsed" if v == "1" || v == "true" => {
                                rm.collapsed = true;
                                has_rm = true;
                            }
                            "s" => {
                                if let Ok(si) = v.parse::<u32>() {
                                    rm.style_idx = Some(si);
                                    has_rm = true;
                                }
                            }
                            _ => {}
                        }
                    }
                    if has_rm {
                        layout.rows.insert(r_val, rm);
                    }
                    cur_row_num = r_val;
                    chunk_first_row = chunk_first_row.min(cur_row_num);
                    chunk_last_row = chunk_last_row.max(cur_row_num);
                    chunk_row_count += 1;
                    total_rows += 1;
                }
                "c" if in_row => {
                    in_cell = true;
                    cur_t_kind = 0;
                    cur_style_idx = 0;
                    cur_v.clear();
                    cur_f = None;
                    cur_f_is_shared = false;
                    cur_is_text.clear();
                    let mut parsed_col = None;
                    for i in 0..scratch.attr_count() {
                        match scratch.attr_name(i) {
                            "r" => {
                                let (rr, cc) = parse_a1_ref(scratch.attr_raw_value(i));
                                cur_row_num = rr;
                                parsed_col = Some(cc);
                            }
                            "t" => {
                                cur_t_kind = match scratch.attr_raw_value(i) {
                                    "s" => 1,
                                    "inlineStr" => 2,
                                    "str" => 3,
                                    "b" => 4,
                                    "e" => 5,
                                    _ => 0,
                                };
                            }
                            "s" => {
                                if let Ok(s) = scratch.attr_raw_value(i).parse::<u32>() {
                                    cur_style_idx = s;
                                }
                            }
                            _ => {}
                        }
                    }
                    cur_col_num = parsed_col.unwrap_or(fallback_col);
                    fallback_col = cur_col_num + 1;
                }
                "v" if in_cell => {
                    in_v = true;
                    cur_v.clear();
                }
                "f" if in_cell => {
                    in_f = true;
                    cur_f = Some(String::new());
                    for i in 0..scratch.attr_count() {
                        if scratch.attr_name(i) == "t" && scratch.attr_raw_value(i) == "shared" {
                            cur_f_is_shared = true;
                            break;
                        }
                    }
                }
                "is" if in_cell => {
                    in_is = true;
                    cur_is_text.clear();
                }
                "t" if in_is => in_t = true,
                "pane" => {
                    let mut frozen = false;
                    let mut x_split = 0u32;
                    let mut y_split = 0u32;
                    for i in 0..scratch.attr_count() {
                        match scratch.attr_name(i) {
                            "state" if scratch.attr_raw_value(i).contains("frozen") => frozen = true,
                            "xSplit" => x_split = scratch.attr_raw_value(i).parse::<f64>().unwrap_or(0.0) as u32,
                            "ySplit" => y_split = scratch.attr_raw_value(i).parse::<f64>().unwrap_or(0.0) as u32,
                            _ => {}
                        }
                    }
                    if frozen {
                        meta.has_freeze_panes = true;
                        layout.freeze_pane = Some(FreezePane {
                            frozen_rows: y_split,
                            frozen_cols: x_split,
                        });
                    }
                }
                "mergeCell" => {
                    meta.merge_count += 1;
                    for i in 0..scratch.attr_count() {
                        if scratch.attr_name(i) == "ref" {
                            if let Some(mr) = MergeRange::parse_a1(scratch.attr_raw_value(i)) {
                                layout.merges.push(mr);
                            }
                        }
                    }
                }
                "conditionalFormatting" => meta.has_conditional_formatting = true,
                "dataValidation" => meta.has_data_validation = true,
                "autoFilter" => meta.has_auto_filter = true,
                "drawing" => meta.has_drawings = true,
                "tablePart" => meta.has_tables = true,
                "extLst" => meta.has_extensions = true,
                _ => {}
            },
            BorrowedEvent::Empty { ns } if ns.is_spreadsheetml() => match scratch.local_name() {
                "sheetView" => {
                    for i in 0..scratch.attr_count() {
                        if scratch.attr_name(i) == "showGridLines" {
                            layout.show_gridlines = scratch.attr_raw_value(i) != "0";
                        }
                    }
                }
                "sheetFormatPr" => {
                    for i in 0..scratch.attr_count() {
                        match scratch.attr_name(i) {
                            "defaultRowHeight" => {
                                if let Ok(h) = scratch.attr_raw_value(i).parse::<f64>() {
                                    layout.default_row_height_pt = h;
                                }
                            }
                            "defaultColWidth" => {
                                if let Ok(w) = scratch.attr_raw_value(i).parse::<f64>() {
                                    layout.default_col_width_chars = w;
                                }
                            }
                            _ => {}
                        }
                    }
                }
                "col" => {
                    let mut min_c = 0u32;
                    let mut max_c = 0u32;
                    let mut cm = ColMeta::default();
                    for i in 0..scratch.attr_count() {
                        let v = scratch.attr_raw_value(i);
                        match scratch.attr_name(i) {
                            "min" => min_c = v.parse::<u32>().unwrap_or(0),
                            "max" => max_c = v.parse::<u32>().unwrap_or(0),
                            "width" => cm.width_chars = v.parse::<f64>().ok(),
                            "hidden" => cm.hidden = v == "1" || v == "true",
                            "outlineLevel" => cm.outline_level = v.parse().unwrap_or(0),
                            "collapsed" => cm.collapsed = v == "1" || v == "true",
                            "style" => cm.style_idx = v.parse().ok(),
                            _ => {}
                        }
                    }
                    if min_c >= 1 && max_c >= min_c && (max_c - min_c) <= 16_384 {
                        for c in min_c..=max_c {
                            layout.cols.insert(c - 1, cm.clone());
                        }
                    }
                }
                "c" if in_row => {
                    let mut parsed_col = None;
                    let mut parsed_row = cur_row_num;
                    let mut parsed_style = 0u32;
                    for i in 0..scratch.attr_count() {
                        match scratch.attr_name(i) {
                            "r" => {
                                let (rr, cc) = parse_a1_ref(scratch.attr_raw_value(i));
                                parsed_row = rr;
                                parsed_col = Some(cc);
                            }
                            "s" => {
                                parsed_style = scratch.attr_raw_value(i).parse::<u32>().unwrap_or(0);
                            }
                            _ => {}
                        }
                    }
                    let col_val = parsed_col.unwrap_or(fallback_col);
                    fallback_col = col_val + 1;
                    // Preserve formatted empty cells (`<c r="B2" s="2"/>`) so fill/border/numFmt
                    // on empty cells survive open -> edit -> save -> reopen!
                    if parsed_style > 0 {
                        if chunk_first_row == u32::MAX {
                            chunk_first_row = parsed_row;
                        }
                        chunk_last_row = parsed_row;
                        chunk_cells.push(StreamedCell {
                            row: parsed_row,
                            col: col_val,
                            raw_value: String::new(),
                            typed: CellValue::Blank,
                            formula: None,
                            is_string: false,
                            style_idx: parsed_style,
                        });
                    }
                }
                "pane" => {
                    let mut frozen = false;
                    let mut x_split = 0u32;
                    let mut y_split = 0u32;
                    for i in 0..scratch.attr_count() {
                        match scratch.attr_name(i) {
                            "state" if scratch.attr_raw_value(i).contains("frozen") => frozen = true,
                            "xSplit" => x_split = scratch.attr_raw_value(i).parse::<f64>().unwrap_or(0.0) as u32,
                            "ySplit" => y_split = scratch.attr_raw_value(i).parse::<f64>().unwrap_or(0.0) as u32,
                            _ => {}
                        }
                    }
                    if frozen {
                        meta.has_freeze_panes = true;
                        layout.freeze_pane = Some(FreezePane {
                            frozen_rows: y_split,
                            frozen_cols: x_split,
                        });
                    }
                }
                "mergeCell" => {
                    meta.merge_count += 1;
                    for i in 0..scratch.attr_count() {
                        if scratch.attr_name(i) == "ref" {
                            if let Some(mr) = MergeRange::parse_a1(scratch.attr_raw_value(i)) {
                                layout.merges.push(mr);
                            }
                        }
                    }
                }
                "conditionalFormatting" => meta.has_conditional_formatting = true,
                "dataValidation" => meta.has_data_validation = true,
                "autoFilter" => meta.has_auto_filter = true,
                "drawing" => meta.has_drawings = true,
                "tablePart" => meta.has_tables = true,
                "extLst" => meta.has_extensions = true,
                _ => {}
            },
            BorrowedEvent::Text => {
                if in_v || in_f || in_t {
                    let txt = scratch.text_raw();
                    if in_v {
                        unescape_xml_entities_into(txt, &mut cur_v)?;
                    } else if in_f {
                        if let Some(f) = cur_f.as_mut() {
                            unescape_xml_entities_into(txt, f)?;
                        }
                    } else if in_t {
                        unescape_xml_entities_into(txt, &mut cur_is_text)?;
                    }
                }
            }
            BorrowedEvent::CData => {
                if in_v || in_f || in_t {
                    let txt = scratch.qname();
                    if in_v {
                        cur_v.push_str(txt);
                    } else if in_f {
                        if let Some(f) = cur_f.as_mut() {
                            f.push_str(txt);
                        }
                    } else if in_t {
                        cur_is_text.push_str(txt);
                    }
                }
            }
            BorrowedEvent::End { ns } if ns.is_spreadsheetml() => match scratch.local_name() {
                "sheetData" => in_sheet_data = false,
                "v" if in_v => in_v = false,
                "f" if in_f => in_f = false,
                "t" if in_t => in_t = false,
                "is" if in_is => in_is = false,
                "c" if in_cell => {
                    in_cell = false;
                    let base_val = match cur_t_kind {
                        2 => {
                            let s = std::mem::take(&mut cur_is_text);
                            if s.is_empty() {
                                CellValue::EmptyString
                            } else {
                                CellValue::Text(Arc::from(s.as_str()))
                            }
                        }
                        1 => {
                            let idx = cur_v.trim().parse::<u32>().unwrap_or(0);
                            let resolved = shared_strings
                                .get(idx as usize)
                                .cloned()
                                .unwrap_or_else(|| Arc::from(""));
                            CellValue::SharedString { index: idx, resolved }
                        }
                        3 => {
                            let s = std::mem::take(&mut cur_v);
                            if s.is_empty() {
                                CellValue::EmptyString
                            } else {
                                CellValue::Text(Arc::from(s.as_str()))
                            }
                        }
                        4 => CellValue::Boolean(cur_v.trim() == "1" || cur_v.eq_ignore_ascii_case("true")),
                        5 => CellValue::Error(CellError::from_code(cur_v.trim())),
                        _ => {
                            if cur_v.is_empty() {
                                CellValue::Blank
                            } else if let Ok(num) = cur_v.trim().parse::<f64>() {
                                let raw = std::mem::take(&mut cur_v);
                                CellValue::Number {
                                    value: num,
                                    raw: Some(Arc::from(raw.as_str())),
                                }
                            } else {
                                let s = std::mem::take(&mut cur_v);
                                CellValue::Text(Arc::from(s.as_str()))
                            }
                        }
                    };
                    let typed = if let Some(f_expr) = cur_f.take() {
                        CellValue::Formula {
                            expr: Arc::from(f_expr.as_str()),
                            cached: Box::new(base_val),
                            cache_stale: false,
                            is_shared: cur_f_is_shared,
                        }
                    } else {
                        base_val
                    };
                    layout.record_occupied(cur_row_num, cur_col_num);
                    chunk_cells.push(StreamedCell::from_typed(
                        cur_row_num,
                        cur_col_num,
                        cur_style_idx,
                        typed,
                    ));
                }
                "row" if in_row => {
                    in_row = false;
                    if chunk_row_count >= current_limit {
                        on_chunk(RowChunk {
                            first_row: chunk_first_row,
                            last_row: chunk_last_row,
                            row_count: chunk_row_count,
                            cells: std::mem::take(&mut chunk_cells),
                        });
                        chunk_row_count = 0;
                        chunk_first_row = u32::MAX;
                        chunk_last_row = 0;
                        current_limit = chunk_rows.max(1);
                    }
                }
                _ => {}
            },
            _ => {}
        }
        let _ = &mut attr_buf;
    }

    if chunk_row_count > 0 {
        on_chunk(RowChunk {
            first_row: chunk_first_row,
            last_row: chunk_last_row,
            row_count: chunk_row_count,
            cells: chunk_cells,
        });
    }

    Ok((total_rows, meta, layout))
}

/// Backward-compatible streaming worksheet parser returning `(total_rows, trailing_meta)`.
pub fn stream_worksheet_from_reader<R: BufRead>(
    reader: R,
    shared_strings: &[Arc<str>],
    first_chunk_rows: usize,
    chunk_rows: usize,
    cancel: &CancellationToken,
    on_chunk: impl FnMut(RowChunk),
) -> Result<(usize, WorksheetTrailingMeta), GearSpreadsheetError> {
    let (rows, meta, _layout) = stream_worksheet_from_reader_with_layout(
        reader,
        shared_strings,
        first_chunk_rows,
        chunk_rows,
        cancel,
        on_chunk,
    )?;
    Ok((rows, meta))
}

/// Per-worksheet slot with indexed sparse storage + authoritative mutation overlay.
#[derive(Clone, Debug)]
pub struct WorksheetSlot {
    pub name: String,
    pub sheet_id: u32,
    pub rel_id: String,
    pub target_part: String,
    pub visibility: WorksheetVisibility,
    pub loading: LoadingState,
    pub is_dirty: bool,
    pub calc_state: CalcState,
    pub resident: bool,
    pub metadata_complete: bool,
    pub load_generation: u64,
    pub trailing_meta: WorksheetTrailingMeta,
    pub layout_meta: WorksheetLayoutMeta,
    /// True indexed sparse cell storage + authoritative mutation overlay!
    pub store: IndexedCellStore,
    pub change_set: WorksheetChangeSet,
    pub row_count: usize,
    pub estimated_bytes: usize,
}

impl WorksheetSlot {
    pub fn residency(&self) -> ResidencyState {
        if !self.store.chunks.is_empty() {
            if matches!(self.loading, LoadingState::Ready) {
                ResidencyState::FullyResident
            } else {
                ResidencyState::PartiallyResident
            }
        } else if !self.store.overlay.is_empty() {
            ResidencyState::EvictedWithOverlay
        } else {
            ResidencyState::NotResident
        }
    }

    pub fn editability(&self) -> EditabilityState {
        if self.resident && self.metadata_complete && matches!(self.loading, LoadingState::Ready) {
            EditabilityState::FullyEditable
        } else if !self.store.chunks.is_empty() {
            EditabilityState::LoadedRegionEditable
        } else {
            EditabilityState::ReadOnlyUnloaded
        }
    }

    pub fn lifecycle(&self) -> WorksheetLifecycle {
        if self.is_dirty {
            return WorksheetLifecycle::Dirty;
        }
        if self.calc_state == CalcState::Calculating {
            return WorksheetLifecycle::Calculating;
        }
        match &self.loading {
            LoadingState::Unloaded => WorksheetLifecycle::Unloaded,
            LoadingState::Queued => WorksheetLifecycle::Queued,
            LoadingState::Loading => WorksheetLifecycle::Loading,
            LoadingState::PartiallyReady {
                loaded_rows,
                total_rows_hint,
            } => WorksheetLifecycle::PartiallyLoaded {
                loaded_rows: *loaded_rows,
                total_rows_hint: *total_rows_hint,
            },
            LoadingState::Ready => WorksheetLifecycle::Ready,
            LoadingState::Failed(e) => WorksheetLifecycle::Failed(e.clone()),
            LoadingState::Cancelled => WorksheetLifecycle::Cancelled,
            LoadingState::Evicted => WorksheetLifecycle::Evicted,
        }
    }

    pub fn snapshot(&self) -> WorksheetStateSnapshot {
        let editability = self.editability();
        WorksheetStateSnapshot {
            stable_id: self.sheet_id,
            name: self.name.clone(),
            source_part: self.target_part.clone(),
            visibility: self.visibility,
            loading: self.loading.clone(),
            residency: self.residency(),
            metadata: if self.metadata_complete {
                MetadataState::Complete
            } else {
                MetadataState::Incomplete
            },
            editability,
            is_dirty: self.is_dirty,
            calc_state: self.calc_state,
            resident: self.resident,
            editable: matches!(editability, EditabilityState::FullyEditable),
            metadata_complete: self.metadata_complete,
            load_generation: self.load_generation,
            row_count: self.row_count,
            cell_count: self.store.effective_cell_count(),
            memory_bytes: self.estimated_bytes,
        }
    }
}

/// Independent Native GearSpreadsheet Workbook Engine.
pub struct GearWorkbook {
    doc_id: String,
    package: RwLock<PackageReader>,
    shared_strings_part: Option<String>,
    shared_strings: Mutex<Option<Arc<Vec<Arc<str>>>>>,
    styles_part: Option<String>,
    styles: Mutex<Option<Arc<StyleRegistry>>>,
    theme_part: Option<String>,
    theme: Mutex<Option<Arc<ThemePalette>>>,
    date_1904: bool,
    slots: RwLock<Vec<WorksheetSlot>>,
    active_sheet: Mutex<usize>,
    /// Per-worksheet cancellation tokens (NEVER one global token that cancels unrelated dependencies!).
    sheet_cancels: Mutex<HashMap<u32, CancellationToken>>,
    undo_stack: Mutex<UndoRedoStack>,
    tx_undo_stack: Mutex<TransactionUndoStack>,
    save_lock: Mutex<()>,
    save_state: Mutex<SaveState>,
    revision: DocumentRevisionGuard,
    change_seq: AtomicU64,
    saved_revision: AtomicU64,
    generation_counter: AtomicU64,
    memory: Mutex<GearMemoryBudget>,
    closed: AtomicBool,
}

impl GearWorkbook {
    /// Opens an `.xlsx`/`.xlsm` workbook via `gear_ooxml::PackageReader` (zero eager archive read!).
    pub fn open(path: &Path, memory_budget_bytes: usize) -> Result<Self, GearSpreadsheetError> {
        let package = PackageReader::open(path)?;

        let wb_part = resolve_main_document_part(&package)?
            .unwrap_or_else(|| "xl/workbook.xml".to_string());

        let mut rel_targets: HashMap<String, String> = HashMap::new();
        let mut shared_strings_part: Option<String> = None;
        let mut styles_part: Option<String> = None;
        let mut theme_part: Option<String> = None;
        if let Ok(rels) = read_relationships(&package, &wb_part) {
            for r in rels {
                if let Some(target) = r.resolve_target(&wb_part) {
                    if r.rel_type.ends_with("/sharedStrings") {
                        shared_strings_part = Some(target.clone());
                    } else if r.rel_type.ends_with("/styles") {
                        styles_part = Some(target.clone());
                    } else if r.rel_type.ends_with("/theme") {
                        theme_part = Some(target.clone());
                    }
                    rel_targets.insert(r.id, target);
                }
            }
        }
        if shared_strings_part.is_none() && package.contains("xl/sharedStrings.xml") {
            shared_strings_part = Some("xl/sharedStrings.xml".to_string());
        }
        if styles_part.is_none() && package.contains("xl/styles.xml") {
            styles_part = Some("xl/styles.xml".to_string());
        }
        if theme_part.is_none() && package.contains("xl/theme/theme1.xml") {
            theme_part = Some("xl/theme/theme1.xml".to_string());
        }

        // Parse workbook.xml using GearOOXML 1.1 zero-alloc streaming reader (zero roxmltree dep!).
        let wb_stream = package.open_entry_stream(&wb_part)?;
        let mut xml = XmlStreamReader::with_limits(wb_stream, package.limits());
        let mut scratch = XmlScratch::new();
        let mut val_buf = String::with_capacity(64);
        let mut active_tab = 0usize;
        let mut date_1904 = false;
        let mut slots = Vec::new();
        let mut idx = 0usize;

        loop {
            match xml.next_borrowed(&mut scratch)? {
                BorrowedEvent::Eof => break,
                BorrowedEvent::Start { ns } | BorrowedEvent::Empty { ns }
                    if ns.is_spreadsheetml() || ns == NamespaceId::NONE =>
                {
                    match scratch.local_name() {
                        "workbookPr" => {
                            for i in 0..scratch.attr_count() {
                                if scratch.attr_name(i) == "date1904" {
                                    let v = scratch.attr_raw_value(i);
                                    date_1904 = v == "1" || v.eq_ignore_ascii_case("true");
                                }
                            }
                        }
                        "workbookView" => {
                            for i in 0..scratch.attr_count() {
                                if scratch.attr_name(i) == "activeTab" {
                                    if let Ok(t) = scratch.attr_raw_value(i).parse::<usize>() {
                                        active_tab = t;
                                    }
                                }
                            }
                        }
                        "sheet" => {
                            let mut name = String::new();
                            let mut sheet_id = (idx + 1) as u32;
                            let mut rel_id = String::new();
                            let mut visibility = WorksheetVisibility::Visible;
                            for i in 0..scratch.attr_count() {
                                let an = scratch.attr_name(i);
                                match an {
                                    "name" => {
                                        name = scratch.attr_value(i, &mut val_buf)?.to_string();
                                    }
                                    "sheetId" => {
                                        if let Ok(id) = scratch.attr_raw_value(i).parse::<u32>() {
                                            sheet_id = id;
                                        }
                                    }
                                    "state" => {
                                        visibility = match scratch.attr_raw_value(i) {
                                            "hidden" => WorksheetVisibility::Hidden,
                                            "veryHidden" => WorksheetVisibility::VeryHidden,
                                            _ => WorksheetVisibility::Visible,
                                        };
                                    }
                                    _ if gear_ooxml::local_name_str(an) == "id" => {
                                        rel_id = scratch.attr_raw_value(i).to_string();
                                    }
                                    _ => {}
                                }
                            }
                            let target_part = rel_targets
                                .get(&rel_id)
                                .cloned()
                                .unwrap_or_else(|| format!("xl/worksheets/sheet{}.xml", idx + 1));

                            slots.push(WorksheetSlot {
                                name,
                                sheet_id,
                                rel_id,
                                target_part,
                                visibility,
                                loading: LoadingState::Unloaded,
                                is_dirty: false,
                                calc_state: CalcState::Clean,
                                resident: false,
                                metadata_complete: false,
                                load_generation: 0,
                                trailing_meta: WorksheetTrailingMeta::default(),
                                layout_meta: WorksheetLayoutMeta::default(),
                                store: IndexedCellStore::new(),
                                change_set: WorksheetChangeSet::new(),
                                row_count: 0,
                                estimated_bytes: 0,
                            });
                            idx += 1;
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }

        let doc_id = path.to_string_lossy().into_owned();
        let mut memory = GearMemoryBudget::new(memory_budget_bytes);
        memory.set_active_document(Some(doc_id.clone()));

        Ok(Self {
            doc_id,
            package: RwLock::new(package),
            shared_strings_part,
            shared_strings: Mutex::new(None),
            styles_part,
            styles: Mutex::new(None),
            theme_part,
            theme: Mutex::new(None),
            date_1904,
            slots: RwLock::new(slots),
            active_sheet: Mutex::new(active_tab),
            sheet_cancels: Mutex::new(HashMap::new()),
            undo_stack: Mutex::new(UndoRedoStack::new()),
            tx_undo_stack: Mutex::new(TransactionUndoStack::new()),
            save_lock: Mutex::new(()),
            save_state: Mutex::new(SaveState::Idle),
            revision: DocumentRevisionGuard::new(1),
            change_seq: AtomicU64::new(0),
            saved_revision: AtomicU64::new(0),
            generation_counter: AtomicU64::new(1),
            memory: Mutex::new(memory),
            closed: AtomicBool::new(false),
        })
    }

    /// Hardened O(entries) capability gate before any eager archive read (for `read_file.rs` routing).
    pub fn probe_native_capability(&self) -> WorkbookCapability {
        let pkg = self.package.read().unwrap();
        let entries = pkg.entries();
        let has_vba = entries.iter().any(|e| e.name.ends_with("vbaProject.bin"));
        let has_digital_signatures = entries
            .iter()
            .any(|e| e.name.starts_with("_xmlsignatures/"));
        let has_drawings_or_charts = entries.iter().any(|e| {
            e.name.starts_with("xl/charts/") || e.name.starts_with("xl/drawings/")
        });
        let has_pivot_tables = entries.iter().any(|e| e.name.starts_with("xl/pivotTables/"));
        let has_external_links = entries
            .iter()
            .any(|e| e.name.starts_with("xl/externalLinks/"));
        let sheet_count = self.sheet_count();

        let (eligible, reason) = if sheet_count == 0 {
            (false, "Workbook has zero worksheets".to_string())
        } else if has_digital_signatures {
            (
                false,
                "Contains XML Digital Signatures (legacy signature-aware path required)".to_string(),
            )
        } else if has_pivot_tables {
            (
                false,
                "Contains PivotTables (legacy Presentation fallback required)".to_string(),
            )
        } else if has_drawings_or_charts {
            (
                false,
                "Contains Charts/Drawings (legacy Presentation fallback required)".to_string(),
            )
        } else if has_external_links {
            (
                false,
                "Contains External Links (legacy Presentation fallback required)".to_string(),
            )
        } else {
            (
                true,
                "Eligible for native GearSpreadsheet zero-eager-read vertical slice".to_string(),
            )
        };

        WorkbookCapability {
            eligible_for_native: eligible,
            sheet_count,
            has_vba,
            has_digital_signatures,
            has_drawings_or_charts,
            has_pivot_tables,
            has_external_links,
            reason,
        }
    }

    pub fn is_date_1904(&self) -> bool {
        self.date_1904
    }

    /// Lazily parses `xl/theme/theme*.xml` (resolved via workbook relationships) into [`ThemePalette`].
    pub fn theme(&self) -> Arc<ThemePalette> {
        let mut guard = self.theme.lock().unwrap();
        if let Some(ref existing) = *guard {
            return Arc::clone(existing);
        }
        let pal = if let Some(ref tp) = self.theme_part {
            let pkg = self.package.read().unwrap().clone();
            pkg.open_entry_stream(tp)
                .ok()
                .and_then(|s| ThemePalette::parse_from_reader(s).ok())
                .unwrap_or_default()
        } else {
            ThemePalette::default()
        };
        let arc = Arc::new(pal);
        *guard = Some(Arc::clone(&arc));
        arc
    }

    /// Lazily parses `styles.xml` (resolved via workbook relationships) into [`StyleRegistry`].
    pub fn styles(&self) -> Arc<StyleRegistry> {
        let mut guard = self.styles.lock().unwrap();
        if let Some(ref existing) = *guard {
            return Arc::clone(existing);
        }
        let reg = if let Some(ref sp) = self.styles_part {
            let pkg = self.package.read().unwrap().clone();
            pkg.open_entry_stream(sp)
                .ok()
                .and_then(|s| StyleRegistry::parse_from_reader(s).ok())
                .unwrap_or_default()
        } else {
            StyleRegistry::new()
        };
        let arc = Arc::new(reg);
        *guard = Some(Arc::clone(&arc));
        arc
    }

    /// Formats a cell's display text using its `style_idx` number format while preserving
    /// underlying raw/typed values (e.g. `0.15` with `0%` -> `"15%"`, leading-zero text untouched).
    pub fn format_cell_display(&self, cell: &StreamedCell) -> String {
        match &cell.typed {
            CellValue::Number { value, .. } => {
                let styles = self.styles();
                if let Some(code) = styles.num_fmt_code_for_xf(cell.style_idx) {
                    format_number(*value, code, self.date_1904)
                } else {
                    cell.raw_value.clone()
                }
            }
            CellValue::DateSerial { serial, is_1904 } => {
                let styles = self.styles();
                let code = styles
                    .num_fmt_code_for_xf(cell.style_idx)
                    .unwrap_or("yyyy-mm-dd");
                format_number(*serial, code, *is_1904)
            }
            CellValue::Formula { cached, .. } => {
                if let CellValue::Number { value, .. } = cached.as_ref() {
                    let styles = self.styles();
                    if let Some(code) = styles.num_fmt_code_for_xf(cell.style_idx) {
                        return format_number(*value, code, self.date_1904);
                    }
                }
                cached.display_text()
            }
            _ => cell.typed.display_text(),
        }
    }

    /// Returns the sparse layout metadata (row heights, col widths, merges, freeze panes, max coords).
    pub fn sheet_layout_meta(&self, index: usize) -> Option<WorksheetLayoutMeta> {
        self.slots
            .read()
            .unwrap()
            .get(index)
            .map(|s| s.layout_meta.clone())
    }

    /// True maximum occupied row coordinate (0-based) — fixes sparse sheet truncation bug (§16)!
    pub fn max_occupied_row(&self, index: usize) -> Option<u32> {
        let slots = self.slots.read().unwrap();
        let s = slots.get(index)?;
        let from_layout = s.layout_meta.max_occupied_row;
        let from_chunks = s.store.max_loaded_row();
        let from_overlay = s.store.overlay.keys().next_back().map(|&(r, _)| r);
        [from_layout, from_chunks, from_overlay]
            .into_iter()
            .flatten()
            .max()
    }

    /// Column + row bounded viewport query (`O(log C + viewport_cells)`).
    pub fn query_viewport(
        &self,
        sheet_index: usize,
        first_row: u32,
        last_row: u32,
        first_col: u32,
        last_col: u32,
    ) -> Vec<StreamedCell> {
        let slots = self.slots.read().unwrap();
        slots
            .get(sheet_index)
            .map(|s| s.store.query_viewport(first_row, last_row, first_col, last_col))
            .unwrap_or_default()
    }

    pub fn source_path(&self) -> PathBuf {
        self.package.read().unwrap().path().to_path_buf()
    }

    pub fn package(&self) -> PackageReader {
        self.package.read().unwrap().clone()
    }

    pub fn sheet_count(&self) -> usize {
        self.slots.read().unwrap().len()
    }

    pub fn sheet_names(&self) -> Vec<String> {
        self.slots
            .read()
            .unwrap()
            .iter()
            .map(|s| s.name.clone())
            .collect()
    }

    pub fn sheet_lifecycle(&self, index: usize) -> Option<WorksheetLifecycle> {
        self.slots.read().unwrap().get(index).map(|s| s.lifecycle())
    }

    pub fn sheet_state(&self, index: usize) -> Option<WorksheetStateSnapshot> {
        self.slots.read().unwrap().get(index).map(|s| s.snapshot())
    }

    pub fn active_sheet_index(&self) -> usize {
        *self.active_sheet.lock().unwrap()
    }

    pub fn current_change_seq(&self) -> u64 {
        self.change_seq.load(Ordering::Acquire)
    }

    pub fn saved_revision(&self) -> u64 {
        self.saved_revision.load(Ordering::Acquire)
    }

    pub fn is_dirty(&self) -> bool {
        self.slots.read().unwrap().iter().any(|s| s.is_dirty)
    }

    pub fn save_state(&self) -> SaveState {
        *self.save_state.lock().unwrap()
    }

    pub fn memory_used_bytes(&self) -> usize {
        self.memory.lock().unwrap().stats().used_bytes
    }

    pub fn memory_peak_bytes(&self) -> usize {
        self.memory.lock().unwrap().stats().peak_bytes
    }

    pub fn can_undo(&self) -> bool {
        self.undo_stack.lock().unwrap().can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.undo_stack.lock().unwrap().can_redo()
    }

    /// O(log C + viewport_cells) viewport query (works live during `PartiallyReady`!).
    pub fn query_viewport_rows(
        &self,
        sheet_index: usize,
        first_row: u32,
        last_row: u32,
    ) -> Vec<StreamedCell> {
        let slots = self.slots.read().unwrap();
        slots
            .get(sheet_index)
            .map(|s| s.store.query_rows(first_row, last_row))
            .unwrap_or_default()
    }

    /// O(log C + log K) random cell lookup (merges authoritative overlay first!).
    pub fn get_cell(&self, sheet_index: usize, row: u32, col: u32) -> Option<StreamedCell> {
        let slots = self.slots.read().unwrap();
        slots.get(sheet_index)?.store.get_cell(row, col)
    }

    fn load_shared_strings_once(&self) -> Arc<Vec<Arc<str>>> {
        let mut guard = self.shared_strings.lock().unwrap();
        if let Some(ref existing) = *guard {
            return Arc::clone(existing);
        }
        let mut strings: Vec<Arc<str>> = Vec::new();
        if let Some(ref ss_part) = self.shared_strings_part {
            let pkg = self.package.read().unwrap().clone();
            if let Ok(stream) = pkg.open_entry_stream(ss_part) {
                let mut reader = XmlStreamReader::with_limits(stream, pkg.limits());
                let mut scratch = XmlScratch::new();
                let mut in_si = false;
                let mut in_t = false;
                let mut current = String::with_capacity(64);
                loop {
                    match reader.next_borrowed(&mut scratch) {
                        Ok(BorrowedEvent::Eof) | Err(_) => break,
                        Ok(BorrowedEvent::Start { ns }) if ns.is_spreadsheetml() => {
                            match scratch.local_name() {
                                "si" => {
                                    in_si = true;
                                    current.clear();
                                }
                                "t" if in_si => in_t = true,
                                _ => {}
                            }
                        }
                        Ok(BorrowedEvent::Text) if in_t => {
                            let _ = unescape_xml_entities_into(scratch.text_raw(), &mut current);
                        }
                        Ok(BorrowedEvent::CData) if in_t => {
                            current.push_str(scratch.qname());
                        }
                        Ok(BorrowedEvent::End { ns }) if ns.is_spreadsheetml() => {
                            match scratch.local_name() {
                                "t" if in_t => in_t = false,
                                "si" if in_si => {
                                    in_si = false;
                                    strings.push(Arc::from(current.as_str()));
                                }
                                _ => {}
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        let arc = Arc::new(strings);
        *guard = Some(Arc::clone(&arc));
        arc
    }

    /// Evicts clean inactive source chunks when `GearMemoryBudget` requests eviction.
    /// NEVER drops dirty `overlay` or `change_set`!
    fn apply_evictions(&self, active_index: usize, evicted_keys: Vec<(String, String)>) -> Vec<String> {
        let mut evicted_sheets = Vec::new();
        if evicted_keys.is_empty() {
            return evicted_sheets;
        }
        let mut slots = self.slots.write().unwrap();
        for (_, key) in evicted_keys {
            if let Some(idx_str) = key.strip_prefix("sheet:") {
                if let Ok(ev_idx) = idx_str.parse::<usize>() {
                    if ev_idx != active_index {
                        if let Some(slot) = slots.get_mut(ev_idx) {
                            if !slot.is_dirty {
                                slot.store.evict_source_chunks();
                                slot.estimated_bytes = 0;
                                slot.resident = false;
                                slot.loading = LoadingState::Evicted;
                                evicted_sheets.push(slot.name.clone());
                            }
                        }
                    }
                }
            }
        }
        evicted_sheets
    }

    /// Instant worksheet activation with incremental per-chunk memory budgeting & live chunk publication.
    pub fn activate_sheet(&self, index: usize) -> Result<ActivationMetrics, GearSpreadsheetError> {
        self.activate_sheet_with_hook(index, |_| {})
    }

    /// Activation with a deterministic per-chunk hook (for testing partial-load editing,
    /// late source chunks, and cancellation without flaky sleeps).
    pub fn activate_sheet_with_hook(
        &self,
        index: usize,
        mut on_after_chunk: impl FnMut(usize),
    ) -> Result<ActivationMetrics, GearSpreadsheetError> {
        if self.closed.load(Ordering::Acquire) {
            return Err(GearSpreadsheetError::WorkbookClosed);
        }
        let t0 = Instant::now();
        let load_gen = self.generation_counter.fetch_add(1, Ordering::AcqRel);
        let (
            sheet_id,
            sheet_name,
            target_part,
            already_loaded,
            existing_rows,
            existing_cells,
            existing_meta,
            existing_meta_complete,
        ) = {
            let mut active = self.active_sheet.lock().unwrap();
            *active = index;
            self.revision.bump();
            let slots = self.slots.read().unwrap();
            let slot = slots
                .get(index)
                .ok_or(GearSpreadsheetError::SheetOutOfRange(index))?;
            let ready = slot.resident && matches!(slot.loading, LoadingState::Ready);
            (
                slot.sheet_id,
                slot.name.clone(),
                slot.target_part.clone(),
                ready,
                slot.row_count,
                slot.store.effective_cell_count(),
                slot.trailing_meta.clone(),
                slot.metadata_complete,
            )
        };
        let tab_click_ms = t0.elapsed().as_secs_f64() * 1000.0;

        if already_loaded {
            self.memory
                .lock()
                .unwrap()
                .touch(&self.doc_id, &format!("sheet:{index}"));
            return Ok(ActivationMetrics {
                sheet_index: index,
                sheet_name,
                cached_hit: true,
                tab_click_ms,
                first_visible_cells_ms: tab_click_ms,
                first_correct_viewport_ms: tab_click_ms,
                fully_loaded_ms: tab_click_ms,
                row_count: existing_rows,
                cell_count: existing_cells,
                metadata_complete: existing_meta_complete,
                trailing_meta: existing_meta,
                evicted_sheets: Vec::new(),
            });
        }

        // Per-worksheet cancellation token: ONLY cancels a previous load of THIS worksheet!
        let cancel = CancellationToken::new();
        {
            let mut map = self.sheet_cancels.lock().unwrap();
            if let Some(prev) = map.insert(sheet_id, cancel.clone()) {
                prev.cancel();
            }
        }

        {
            let mut slots = self.slots.write().unwrap();
            let s = &mut slots[index];
            s.loading = LoadingState::Loading;
            s.load_generation = load_gen;
            s.metadata_complete = false;
            // Clear only immutable source chunks; preserve any dirty overlay!
            s.store.evict_source_chunks();
            s.row_count = 0;
            s.estimated_bytes = 0;
        }

        // Unpin any OTHER clean resident sheets so incremental eviction can reclaim them
        // immediately or as chunks of `index` stream in, while keeping `index` pinned while active.
        let mut evicted_sheets: Vec<String> = Vec::new();
        {
            let mut pre_evicted = Vec::new();
            {
                let slots = self.slots.read().unwrap();
                let mut mem = self.memory.lock().unwrap();
                for (other_idx, s) in slots.iter().enumerate() {
                    if other_idx != index && s.resident && !s.is_dirty {
                        pre_evicted.extend(mem.track_resource(
                            &self.doc_id,
                            format!("sheet:{other_idx}"),
                            s.estimated_bytes.max(1024),
                            false,
                        ));
                    }
                }
            }
            if !pre_evicted.is_empty() {
                evicted_sheets.extend(self.apply_evictions(index, pre_evicted));
            }
        }

        let shared = self.load_shared_strings_once();
        let stream = {
            let pkg = self.package.read().unwrap();
            match pkg.open_entry_stream(&target_part) {
                Ok(s) => s,
                Err(e) => {
                    self.slots.write().unwrap()[index].loading =
                        LoadingState::Failed(e.to_string());
                    return Err(GearSpreadsheetError::from(e));
                }
            }
        };

        let mut first_published_ms: Option<f64> = None;
        let mut loaded_rows = 0usize;
        let mut total_cells = 0usize;
        let mut chunk_idx = 0usize;

        let parse_res = stream_worksheet_from_reader_with_layout(
            stream,
            &shared,
            256,
            4096,
            &cancel,
            |chunk| {
                if self.closed.load(Ordering::Acquire) {
                    return;
                }
                let chunk_bytes = chunk.cells.len() * (std::mem::size_of::<StreamedCell>() + 24);
                loaded_rows += chunk.row_count;
                total_cells += chunk.cells.len();
                let new_est_bytes = {
                    let mut slots = self.slots.write().unwrap();
                    let Some(s) = slots.get_mut(index) else {
                        return;
                    };
                    if s.load_generation != load_gen {
                        return;
                    }
                    s.store.push_source_chunk(chunk);
                    s.row_count = loaded_rows;
                    s.estimated_bytes = s.estimated_bytes.saturating_add(chunk_bytes);
                    s.resident = true;
                    if first_published_ms.is_none() {
                        first_published_ms = Some(t0.elapsed().as_secs_f64() * 1000.0);
                    }
                    s.loading = LoadingState::PartiallyReady {
                        loaded_rows,
                        total_rows_hint: None,
                    };
                    (s.estimated_bytes, s.is_dirty)
                };

                // Incremental Memory Budget DURING streaming: pin the actively streaming sheet so
                // `GearMemoryBudget` evicts ONLY inactive clean sheets (never drops our own tracking entry!).
                let evicted_keys = self.memory.lock().unwrap().track_resource(
                    &self.doc_id,
                    format!("sheet:{index}"),
                    new_est_bytes.0.max(1024),
                    true,
                );
                if !evicted_keys.is_empty() {
                    evicted_sheets.extend(self.apply_evictions(index, evicted_keys));
                }

                on_after_chunk(chunk_idx);
                chunk_idx += 1;
            },
        );

        let (total_rows, trailing_meta, layout_meta) = match parse_res {
            Ok(triple) => triple,
            Err(e) => {
                let mut slots = self.slots.write().unwrap();
                if let Some(s) = slots.get_mut(index) {
                    if s.load_generation == load_gen {
                        s.loading = if cancel.is_cancelled() {
                            LoadingState::Cancelled
                        } else {
                            LoadingState::Failed(e.to_string())
                        };
                    }
                }
                return Err(e);
            }
        };

        if self.closed.load(Ordering::Acquire) {
            return Err(GearSpreadsheetError::WorkbookClosed);
        }

        let first_correct_viewport_ms = t0.elapsed().as_secs_f64() * 1000.0;
        {
            let mut slots = self.slots.write().unwrap();
            let s = &mut slots[index];
            if s.load_generation != load_gen {
                return Err(GearSpreadsheetError::StaleGeneration);
            }
            s.row_count = total_rows;
            s.trailing_meta = trailing_meta.clone();
            s.layout_meta = layout_meta;
            s.metadata_complete = true;
            s.resident = true;
            s.loading = LoadingState::Ready;
        }

        let fully_loaded_ms = t0.elapsed().as_secs_f64() * 1000.0;
        Ok(ActivationMetrics {
            sheet_index: index,
            sheet_name,
            cached_hit: false,
            tab_click_ms,
            first_visible_cells_ms: first_published_ms.unwrap_or(fully_loaded_ms),
            first_correct_viewport_ms,
            fully_loaded_ms,
            row_count: total_rows,
            cell_count: total_cells,
            metadata_complete: true,
            trailing_meta,
            evicted_sheets,
        })
    }

    /// Cancels an in-flight load of a specific worksheet without cancelling other worksheets.
    pub fn cancel_sheet_load(&self, sheet_index: usize) {
        let sheet_id = {
            let slots = self.slots.read().unwrap();
            slots.get(sheet_index).map(|s| s.sheet_id)
        };
        if let Some(id) = sheet_id {
            if let Some(tok) = self.sheet_cancels.lock().unwrap().get(&id) {
                tok.cancel();
            }
        }
    }

    pub fn activate_sheet_async(
        self: &Arc<Self>,
        index: usize,
        scheduler: &GearScheduler,
        on_done: impl FnOnce(Result<ActivationMetrics, GearSpreadsheetError>) + Send + 'static,
    ) {
        {
            let mut slots = self.slots.write().unwrap();
            if let Some(s) = slots.get_mut(index) {
                if matches!(s.loading, LoadingState::Unloaded | LoadingState::Evicted) {
                    s.loading = LoadingState::Queued;
                }
            }
        }
        let rev = self.revision.bump();
        let store = Arc::clone(self);
        let cancel = CancellationToken::new();
        scheduler.submit(
            TaskPriority::P1ActiveDocument,
            Some(format!("ws-load:{}:{index}", self.doc_id)),
            cancel,
            Some((self.revision.clone(), rev)),
            move || {
                let res = store.activate_sheet(index);
                on_done(res);
            },
        );
    }

    /// **P0 Partial Editing + Revision-Safe Mutation**:
    /// - Rejects edits on closed workbooks or unloaded worksheets.
    /// - During `PartiallyReady`, allows edits ONLY within already-loaded row ranges and safely
    ///   rejects unloaded ranges (`Err(RangeNotLoaded)`) rather than treating them as blank!
    /// - Writes to the authoritative `store.overlay` + versioned `change_set` with monotonic `seq`
    ///   so late-arriving source chunks NEVER overwrite edits and NEVER create duplicate cells.
    /// - Records a reversible [`UndoStep`] in `undo_stack`.
    pub fn apply_cell_patch(
        &self,
        sheet_index: usize,
        patch: CellPatch,
    ) -> Result<u64, GearSpreadsheetError> {
        self.apply_cell_patch_internal(sheet_index, patch, true)
    }

    fn apply_cell_patch_internal(
        &self,
        sheet_index: usize,
        patch: CellPatch,
        record_undo: bool,
    ) -> Result<u64, GearSpreadsheetError> {
        if self.closed.load(Ordering::Acquire) {
            return Err(GearSpreadsheetError::WorkbookClosed);
        }
        let mut slots = self.slots.write().unwrap();
        let slot = slots
            .get_mut(sheet_index)
            .ok_or(GearSpreadsheetError::SheetOutOfRange(sheet_index))?;

        match &slot.loading {
            LoadingState::Unloaded
            | LoadingState::Queued
            | LoadingState::Loading
            | LoadingState::Failed(_)
            | LoadingState::Evicted => {
                if !slot.is_dirty {
                    return Err(GearSpreadsheetError::SheetUnloaded(slot.name.clone()));
                }
            }
            LoadingState::PartiallyReady { .. } | LoadingState::Cancelled => {
                // Only allow editing rows inside loaded source chunks (or already in overlay)!
                let in_loaded = slot.store.is_row_loaded(patch.row)
                    || slot.store.overlay.contains_key(&(patch.row, patch.col));
                if !in_loaded {
                    return Err(GearSpreadsheetError::RangeNotLoaded {
                        sheet: slot.name.clone(),
                        row: patch.row,
                        col: patch.col,
                    });
                }
            }
            LoadingState::Ready => {
                if !slot.metadata_complete {
                    return Err(GearSpreadsheetError::MetadataIncomplete(slot.name.clone()));
                }
            }
        }

        let before = slot.store.get_cell(patch.row, patch.col);
        let seq = self.change_seq.fetch_add(1, Ordering::AcqRel) + 1;
        slot.store.apply_overlay_patch(&patch);
        slot.change_set.set_cell_versioned(seq, patch.clone());
        slot.is_dirty = true;
        slot.row_count = slot.row_count.max((patch.row + 1) as usize);

        let est = slot.estimated_bytes.max(1024);
        drop(slots);

        if record_undo {
            self.undo_stack.lock().unwrap().record(UndoStep {
                sheet_index,
                row: patch.row,
                col: patch.col,
                before,
                after_patch: patch,
            });
        }

        self.memory.lock().unwrap().track_resource(
            &self.doc_id,
            format!("sheet:{sheet_index}"),
            est,
            true,
        );
        Ok(seq)
    }

    pub fn edit_cell(
        &self,
        sheet_index: usize,
        row: u32,
        col: u32,
        new_text: impl Into<String>,
    ) -> Result<u64, GearSpreadsheetError> {
        self.apply_cell_patch(
            sheet_index,
            CellPatch {
                row,
                col,
                value: CellPatchValue::InlineString(new_text.into()),
                style_override: None,
            },
        )
    }

    /// Revision-safe Undo (stamps a new `ChangeSequence` so Undo during save is NEVER lost!).
    pub fn undo(&self) -> Result<bool, GearSpreadsheetError> {
        let step = match self.undo_stack.lock().unwrap().pop_undo() {
            Some(s) => s,
            None => return Ok(false),
        };
        let revert_patch = match step.before {
            None => CellPatch {
                row: step.row,
                col: step.col,
                value: CellPatchValue::Clear,
                style_override: None,
            },
            Some(prev) => {
                let value = match prev.typed {
                    CellValue::Blank => CellPatchValue::Clear,
                    CellValue::EmptyString => CellPatchValue::InlineString(String::new()),
                    CellValue::Text(s) | CellValue::RichText(s) => {
                        CellPatchValue::InlineString(s.to_string())
                    }
                    CellValue::SharedString { index, .. } => {
                        CellPatchValue::SharedStringIndex(index)
                    }
                    CellValue::Number { value, raw } => CellPatchValue::Numeric(
                        raw.map(|r| r.to_string())
                            .unwrap_or_else(|| value.to_string()),
                    ),
                    CellValue::Boolean(b) => CellPatchValue::Boolean(b),
                    CellValue::Error(e) => CellPatchValue::Error(e.as_str().to_string()),
                    CellValue::DateSerial { serial, .. } => {
                        CellPatchValue::Numeric(serial.to_string())
                    }
                    CellValue::Formula { expr, cached, .. } => CellPatchValue::Formula {
                        formula: expr.to_string(),
                        cached_value: if cached.is_blank() {
                            None
                        } else {
                            Some(cached.display_text())
                        },
                        cached_is_string: cached.is_string_like(),
                    },
                };
                CellPatch {
                    row: step.row,
                    col: step.col,
                    value,
                    style_override: Some(prev.style_idx),
                }
            }
        };
        self.apply_cell_patch_internal(step.sheet_index, revert_patch, false)?;
        Ok(true)
    }

    /// Revision-safe Redo (stamps a new `ChangeSequence` so Redo during save is NEVER lost!).
    pub fn redo(&self) -> Result<bool, GearSpreadsheetError> {
        let step = match self.undo_stack.lock().unwrap().pop_redo() {
            Some(s) => s,
            None => return Ok(false),
        };
        self.apply_cell_patch_internal(step.sheet_index, step.after_patch, false)?;
        Ok(true)
    }

    /// Executes an authoritative [`GearCommand`] as a single atomic batch transaction (e.g.
    /// `BatchSetCells` or `ClearRange` of 10,000 cells produces ONE `UndoTransaction`!).
    pub fn execute_command(&self, cmd: GearCommand) -> Result<usize, GearSpreadsheetError> {
        if self.closed.load(Ordering::Acquire) {
            return Err(GearSpreadsheetError::WorkbookClosed);
        }
        match cmd {
            GearCommand::SetCellValue {
                sheet_index,
                row,
                col,
                value,
                style_override,
            } => {
                let before = self.get_cell(sheet_index, row, col);
                let patch = CellPatch {
                    row,
                    col,
                    value,
                    style_override,
                };
                self.apply_cell_patch_internal(sheet_index, patch.clone(), false)?;
                self.tx_undo_stack.lock().unwrap().push(UndoTransaction {
                    label: "SetCellValue".to_string(),
                    items: vec![CellUndoItem {
                        sheet_index,
                        row,
                        col,
                        before,
                        after_patch: patch,
                    }],
                });
                Ok(1)
            }
            GearCommand::ClearCell {
                sheet_index,
                row,
                col,
            } => self.execute_command(GearCommand::SetCellValue {
                sheet_index,
                row,
                col,
                value: CellPatchValue::Clear,
                style_override: None,
            }),
            GearCommand::ClearRange {
                sheet_index,
                r0,
                c0,
                r1,
                c1,
            } => {
                let existing = self.query_viewport(sheet_index, r0, r1, c0, c1);
                let mut items = Vec::with_capacity(existing.len());
                for cell in existing {
                    let patch = CellPatch {
                        row: cell.row,
                        col: cell.col,
                        value: CellPatchValue::Clear,
                        style_override: None,
                    };
                    self.apply_cell_patch_internal(sheet_index, patch.clone(), false)?;
                    items.push(CellUndoItem {
                        sheet_index,
                        row: cell.row,
                        col: cell.col,
                        before: Some(cell),
                        after_patch: patch,
                    });
                }
                let count = items.len();
                self.tx_undo_stack.lock().unwrap().push(UndoTransaction {
                    label: format!("ClearRange({count})"),
                    items,
                });
                Ok(count)
            }
            GearCommand::BatchSetCells {
                sheet_index,
                patches,
            } => {
                let mut items = Vec::with_capacity(patches.len());
                for patch in patches {
                    let before = self.get_cell(sheet_index, patch.row, patch.col);
                    self.apply_cell_patch_internal(sheet_index, patch.clone(), false)?;
                    items.push(CellUndoItem {
                        sheet_index,
                        row: patch.row,
                        col: patch.col,
                        before,
                        after_patch: patch,
                    });
                }
                let count = items.len();
                self.tx_undo_stack.lock().unwrap().push(UndoTransaction {
                    label: format!("BatchSetCells({count})"),
                    items,
                });
                Ok(count)
            }
            GearCommand::SetCellStyle {
                sheet_index,
                row,
                col,
                style_idx,
            } => {
                let prev = self.get_cell(sheet_index, row, col);
                let val = prev
                    .as_ref()
                    .map(|c| Self::cell_to_patch_value(&c.typed))
                    .unwrap_or(CellPatchValue::InlineString(String::new()));
                self.execute_command(GearCommand::SetCellValue {
                    sheet_index,
                    row,
                    col,
                    value: val,
                    style_override: Some(style_idx),
                })
            }
            GearCommand::SetRowHeight {
                sheet_index,
                row,
                height_pt,
            } => {
                let mut slots = self.slots.write().unwrap();
                let s = slots
                    .get_mut(sheet_index)
                    .ok_or(GearSpreadsheetError::SheetOutOfRange(sheet_index))?;
                s.layout_meta.rows.entry(row).or_default().height_pt = Some(height_pt);
                Ok(1)
            }
            GearCommand::SetColumnWidth {
                sheet_index,
                col,
                width_chars,
            } => {
                let mut slots = self.slots.write().unwrap();
                let s = slots
                    .get_mut(sheet_index)
                    .ok_or(GearSpreadsheetError::SheetOutOfRange(sheet_index))?;
                s.layout_meta.cols.entry(col).or_default().width_chars = Some(width_chars);
                Ok(1)
            }
            GearCommand::HideRows {
                sheet_index,
                rows,
                hidden,
            } => {
                let mut slots = self.slots.write().unwrap();
                let s = slots
                    .get_mut(sheet_index)
                    .ok_or(GearSpreadsheetError::SheetOutOfRange(sheet_index))?;
                let n = rows.len();
                for r in rows {
                    s.layout_meta.rows.entry(r).or_default().hidden = hidden;
                }
                Ok(n)
            }
            GearCommand::HideColumns {
                sheet_index,
                cols,
                hidden,
            } => {
                let mut slots = self.slots.write().unwrap();
                let s = slots
                    .get_mut(sheet_index)
                    .ok_or(GearSpreadsheetError::SheetOutOfRange(sheet_index))?;
                let n = cols.len();
                for c in cols {
                    s.layout_meta.cols.entry(c).or_default().hidden = hidden;
                }
                Ok(n)
            }
        }
    }

    fn cell_to_patch_value(typed: &CellValue) -> CellPatchValue {
        match typed {
            CellValue::Blank => CellPatchValue::Clear,
            CellValue::EmptyString => CellPatchValue::InlineString(String::new()),
            CellValue::Text(s) | CellValue::RichText(s) => CellPatchValue::InlineString(s.to_string()),
            CellValue::SharedString { index, .. } => CellPatchValue::SharedStringIndex(*index),
            CellValue::Number { value, raw } => CellPatchValue::Numeric(
                raw.as_ref()
                    .map(|r| r.to_string())
                    .unwrap_or_else(|| value.to_string()),
            ),
            CellValue::Boolean(b) => CellPatchValue::Boolean(*b),
            CellValue::Error(e) => CellPatchValue::Error(e.as_str().to_string()),
            CellValue::DateSerial { serial, .. } => CellPatchValue::Numeric(serial.to_string()),
            CellValue::Formula { expr, cached, .. } => CellPatchValue::Formula {
                formula: expr.to_string(),
                cached_value: if cached.is_blank() {
                    None
                } else {
                    Some(cached.display_text())
                },
                cached_is_string: cached.is_string_like(),
            },
        }
    }

    /// Reverts an entire atomic batch transaction in one step (revision-safe!).
    pub fn undo_transaction(&self) -> Result<bool, GearSpreadsheetError> {
        let tx = match self.tx_undo_stack.lock().unwrap().pop_undo() {
            Some(t) => t,
            None => return Ok(false),
        };
        for item in tx.items.into_iter().rev() {
            let patch = match item.before {
                None => CellPatch {
                    row: item.row,
                    col: item.col,
                    value: CellPatchValue::Clear,
                    style_override: None,
                },
                Some(prev) => CellPatch {
                    row: item.row,
                    col: item.col,
                    value: Self::cell_to_patch_value(&prev.typed),
                    style_override: Some(prev.style_idx),
                },
            };
            self.apply_cell_patch_internal(item.sheet_index, patch, false)?;
        }
        Ok(true)
    }

    /// Re-applies an entire atomic batch transaction in one step (revision-safe!).
    pub fn redo_transaction(&self) -> Result<bool, GearSpreadsheetError> {
        let tx = match self.tx_undo_stack.lock().unwrap().pop_redo() {
            Some(t) => t,
            None => return Ok(false),
        };
        for item in tx.items {
            self.apply_cell_patch_internal(item.sheet_index, item.after_patch, false)?;
        }
        Ok(true)
    }

    /// Mutably accesses the append-only [`StyleRegistry`] (loading it lazily if needed)
    /// so new fonts, fills, borders, number formats, and `cellXfs` can be interned without
    /// renumbering any existing index.
    pub fn with_styles_mut<F, R>(&self, f: F) -> R
    where
        F: FnOnce(&mut StyleRegistry) -> R,
    {
        let _ = self.styles();
        let mut guard = self.styles.lock().unwrap();
        let arc_reg = guard.get_or_insert_with(|| Arc::new(StyleRegistry::new()));
        let reg = Arc::make_mut(arc_reg);
        f(reg)
    }

    pub fn styles_dirty(&self) -> bool {
        self.styles
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|s| s.is_dirty())
    }

    /// Records a versioned row height/hidden patch in the worksheet changeset and updates in-memory layout.
    pub fn set_row_layout_patch(
        &self,
        sheet_index: usize,
        row: u32,
        patch: crate::changeset::RowLayoutPatch,
    ) -> Result<(), GearSpreadsheetError> {
        let seq = self.change_seq.fetch_add(1, Ordering::AcqRel) + 1;
        let mut slots = self.slots.write().unwrap();
        let slot = slots
            .get_mut(sheet_index)
            .ok_or(GearSpreadsheetError::SheetOutOfRange(sheet_index))?;
        let entry = slot.layout_meta.rows.entry(row).or_default();
        if let Some(h) = patch.height_pt {
            entry.height_pt = Some(h);
        }
        if let Some(hid) = patch.hidden {
            entry.hidden = hid;
        }
        slot.change_set.set_row_layout_versioned(seq, row, patch);
        slot.is_dirty = true;
        Ok(())
    }

    /// Records a versioned column width/hidden patch in the worksheet changeset and updates in-memory layout.
    pub fn set_col_layout_patch(
        &self,
        sheet_index: usize,
        col: u32,
        patch: crate::changeset::ColLayoutPatch,
    ) -> Result<(), GearSpreadsheetError> {
        let seq = self.change_seq.fetch_add(1, Ordering::AcqRel) + 1;
        let mut slots = self.slots.write().unwrap();
        let slot = slots
            .get_mut(sheet_index)
            .ok_or(GearSpreadsheetError::SheetOutOfRange(sheet_index))?;
        let entry = slot.layout_meta.cols.entry(col).or_default();
        if let Some(w) = patch.width_chars {
            entry.width_chars = Some(w);
        }
        if let Some(hid) = patch.hidden {
            entry.hidden = hid;
        }
        slot.change_set.set_col_layout_versioned(seq, col, patch);
        slot.is_dirty = true;
        Ok(())
    }

    /// Records an authoritative merged-ranges override in the worksheet changeset and updates in-memory layout.
    pub fn set_merges_override(
        &self,
        sheet_index: usize,
        merges: Vec<MergeRange>,
    ) -> Result<(), GearSpreadsheetError> {
        let seq = self.change_seq.fetch_add(1, Ordering::AcqRel) + 1;
        let mut slots = self.slots.write().unwrap();
        let slot = slots
            .get_mut(sheet_index)
            .ok_or(GearSpreadsheetError::SheetOutOfRange(sheet_index))?;
        slot.layout_meta.merges = merges.clone();
        slot.change_set.set_merges_override_versioned(seq, merges);
        slot.is_dirty = true;
        Ok(())
    }

    /// True Streaming Lossless Save (infers `SaveMode::InPlace` when `output_path == source_path`,
    /// or `SaveMode::ExportCopy` otherwise).
    pub fn save_lossless(&self, output_path: &Path) -> Result<TargetedSaveStats, GearSpreadsheetError> {
        let mode = if output_path == self.source_path() {
            SaveMode::InPlace
        } else {
            SaveMode::ExportCopy
        };
        self.save_lossless_with_mode(output_path, mode)
    }

    /// Explicit save with [`SaveMode`] (`InPlace`, `ExportCopy`, or `SaveAsRebind`).
    pub fn save_lossless_with_mode(
        &self,
        output_path: &Path,
        mode: SaveMode,
    ) -> Result<TargetedSaveStats, GearSpreadsheetError> {
        self.save_lossless_with_hook(output_path, mode, || {})
    }

    /// **P0 Revision-Aware Streaming Save** with optional mid-save hook for deterministic
    /// concurrent-edit / Undo / Redo / cancellation tests!
    pub fn save_lossless_with_hook(
        &self,
        output_path: &Path,
        mode: SaveMode,
        on_mid_save: impl FnOnce(),
    ) -> Result<TargetedSaveStats, GearSpreadsheetError> {
        if self.closed.load(Ordering::Acquire) {
            return Err(GearSpreadsheetError::WorkbookClosed);
        }
        // Serialize concurrent save requests cleanly (lock order: save_lock -> package -> slots).
        let _save_guard = self.save_lock.lock().unwrap();
        *self.save_state.lock().unwrap() = SaveState::Saving;

        let result = (|| -> Result<TargetedSaveStats, GearSpreadsheetError> {
            // 1. Capture immutable revision + snapshot of all mutations <= snapshot_seq + dirty styles!
            let (snapshot_seq, dirty_map) = {
                let slots = self.slots.read().unwrap();
                let seq = self.change_seq.load(Ordering::Acquire);
                let map: HashMap<String, WorksheetChangeSet> = slots
                    .iter()
                    .filter(|s| s.is_dirty && !s.change_set.is_empty())
                    .map(|s| (s.target_part.clone(), s.change_set.snapshot_up_to(seq)))
                    .filter(|(_, cs)| !cs.is_empty())
                    .collect();
                (seq, map)
            };
            let styles_snapshot: Option<(
                String,
                Arc<StyleRegistry>,
                crate::styles::StyleRegistrySnapshotBaseline,
            )> = {
                let guard = self.styles.lock().unwrap();
                if let Some(reg) = guard.as_ref() {
                    // Fail fast if any patched cell references an undefined style index!
                    let referenced_xfs = dirty_map
                        .values()
                        .flat_map(|cs| cs.entries.values())
                        .filter_map(|v| v.patch.style_override);
                    reg.validate_all_style_ids(referenced_xfs)?;

                    if reg.is_dirty() {
                        let sp = self.styles_part.as_ref().ok_or_else(|| {
                            GearSpreadsheetError::SaveFailed(
                                "workbook has modified styles but source package has no xl/styles.xml part".into(),
                            )
                        })?;
                        Some((sp.clone(), Arc::clone(reg), reg.snapshot_baseline()))
                    } else {
                        None
                    }
                } else {
                    None
                }
            };

            // Invoke mid-save hook (allows tests to apply concurrent edits/Undo/Redo while save runs!).
            on_mid_save();

            let pkg_snapshot = self.package.read().unwrap().clone();
            let mut patch_ms_acc = 0.0f64;

            let stats = StreamingPackageWriter::write_from_package(
                &pkg_snapshot,
                output_path,
                |entry_name| {
                    dirty_map.contains_key(entry_name)
                        || styles_snapshot
                            .as_ref()
                            .is_some_and(|(sp, _, _)| sp == entry_name)
                },
                |entry_name, input, out| {
                    let pt0 = Instant::now();
                    if let Some((ref sp, ref reg, _)) = styles_snapshot
                        && sp == entry_name
                    {
                        crate::styles::patch_styles_xml_streaming(input, out, reg)
                            .map_err(|e| gear_ooxml::PackageError::Xml(e.to_string()))?;
                    } else {
                        let cs = dirty_map.get(entry_name).expect("dirty entry");
                        patch_worksheet_xml_streaming(input, out, cs)
                            .map_err(|e| gear_ooxml::PackageError::Xml(e.to_string()))?;
                    }
                    patch_ms_acc += pt0.elapsed().as_secs_f64() * 1000.0;
                    Ok(())
                },
            )?;

            // Commit saved mutations ONLY for InPlace or SaveAsRebind (NEVER ExportCopy!).
            let should_commit = matches!(mode, SaveMode::InPlace | SaveMode::SaveAsRebind);
            if should_commit {
                // Rebind package FIRST: if reopening fails, DO NOT clear dirty state!
                let refreshed = PackageReader::open_with_limits(output_path, pkg_snapshot.limits())?;
                *self.package.write().unwrap() = refreshed;
                self.saved_revision.store(snapshot_seq, Ordering::Release);

                // Commit ONLY the style entries actually present in the saved snapshot revision!
                // Any style interned concurrently during Save stays dirty for the next Save.
                if let Some((_, _, ref baseline)) = styles_snapshot {
                    if let Some(reg_arc) = self.styles.lock().unwrap().as_mut() {
                        Arc::make_mut(reg_arc).mark_saved_snapshot(baseline);
                    }
                }

                // Selectively retire ONLY mutations with `seq <= snapshot_seq`!
                let mut slots = self.slots.write().unwrap();
                for s in slots.iter_mut() {
                    if dirty_map.contains_key(&s.target_part) {
                        s.change_set.commit_saved_up_to(snapshot_seq);
                        s.is_dirty = !s.change_set.is_empty();
                    }
                }
            }

            let still_dirty =
                self.slots.read().unwrap().iter().any(|s| s.is_dirty) || self.styles_dirty();

            Ok(TargetedSaveStats {
                copied_raw_parts: stats.copied_raw_parts,
                rewritten_parts: stats.streamed_modified_parts,
                patch_ms: patch_ms_acc,
                zip_write_ms: stats.zip_write_ms,
                validation_ms: stats.validation_ms,
                atomic_replace_ms: stats.atomic_replace_ms,
                elapsed_ms: stats.elapsed_ms,
                saved_revision: snapshot_seq,
                still_dirty_after_save: still_dirty,
            })
        })();

        *self.save_state.lock().unwrap() = SaveState::Idle;
        result
    }

    pub fn close(&self) -> usize {
        self.closed.store(true, Ordering::Release);
        {
            let mut cancels = self.sheet_cancels.lock().unwrap();
            for (_, tok) in cancels.drain() {
                tok.cancel();
            }
        }
        let mut slots = self.slots.write().unwrap();
        for s in slots.iter_mut() {
            s.store.clear_all();
            s.change_set.clear();
            s.estimated_bytes = 0;
            s.resident = false;
            s.is_dirty = false;
            s.loading = LoadingState::Unloaded;
        }
        self.undo_stack.lock().unwrap().clear();
        self.memory.lock().unwrap().reclaim_document(&self.doc_id)
    }
}

impl CalcDataSource for GearWorkbook {
    fn sheet_count(&self) -> usize {
        self.sheet_count()
    }

    fn sheet_index_by_name(&self, name: &str) -> Option<usize> {
        self.slots
            .read()
            .unwrap()
            .iter()
            .position(|s| s.name.eq_ignore_ascii_case(name))
    }

    fn is_sheet_ready(&self, sheet_index: usize) -> bool {
        self.slots
            .read()
            .unwrap()
            .get(sheet_index)
            .is_some_and(|s| s.resident && matches!(s.loading, LoadingState::Ready))
    }

    fn lookup_cell(
        &self,
        sheet_index: usize,
        row: u32,
        col: u32,
    ) -> Result<CellValue, DependencyReadiness> {
        let slots = self.slots.read().unwrap();
        let Some(slot) = slots.get(sheet_index) else {
            return Err(DependencyReadiness::InvalidReference);
        };
        if !slot.resident || !matches!(slot.loading, LoadingState::Ready) {
            return Err(DependencyReadiness::PendingDependency { sheet_index });
        }
        Ok(slot
            .store
            .get_cell(row, col)
            .map(|c| c.typed)
            .unwrap_or(CellValue::Blank))
    }

    fn lookup_range(
        &self,
        sheet_index: usize,
        r0: u32,
        c0: u32,
        r1: u32,
        c1: u32,
    ) -> Result<Vec<(u32, u32, CellValue)>, DependencyReadiness> {
        let slots = self.slots.read().unwrap();
        let Some(slot) = slots.get(sheet_index) else {
            return Err(DependencyReadiness::InvalidReference);
        };
        if !slot.resident || !matches!(slot.loading, LoadingState::Ready) {
            return Err(DependencyReadiness::PendingDependency { sheet_index });
        }
        let rows = slot.store.query_rows(r0, r1);
        Ok(rows
            .into_iter()
            .filter(|c| c.col >= c0 && c.col <= c1)
            .map(|c| (c.row, c.col, c.typed))
            .collect())
    }
}
