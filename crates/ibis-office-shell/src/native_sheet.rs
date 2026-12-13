// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice contributors.
//! Production Native GearSpreadsheet Integration (`ibis-office-shell`).
//!
//! Eliminates legacy eager `std::fs::read(path)` + full `Presentation` materialization for
//! eligible `.xlsx`/`.xlsm` workbooks:
//! - Probes capability via `GearWorkbook::open` (O(1) ZIP Central Directory + OPC rels).
//! - Materializes ONLY the active worksheet on open; unloaded tabs stay 0-byte unloaded in
//!   `GearWorkbook` until the user switches to them (`materialize_native_sheet_into_slide`).
//! - Commits edits and saves directly via `GearWorkbook::save_lossless_with_mode` (true
//!   streaming `gear-ooxml` save, revision-safe, preserving all untouched worksheets verbatim).

#[cfg(not(target_family = "wasm"))]
use std::path::Path;
#[cfg(not(target_family = "wasm"))]
use std::sync::Arc;

#[cfg(not(target_family = "wasm"))]
use gear_spreadsheet::{
    CellPatch, CellPatchValue, CellValue as GearCellValue, GearWorkbook, LoadingState,
    StreamedCell, WorksheetVisibility,
};
#[cfg(not(target_family = "wasm"))]
use ibis_doc_model::{
    CellError as ModelCellError, CellKind, CellValue as ModelCellValue, EMU_PER_POINT, EmuRect,
    EmuSize, Presentation, Shape, ShapeKind, Sheet, SheetCell, SheetState, Slide, Workbook,
    WorkbookSheet,
};

#[cfg(not(target_family = "wasm"))]
fn map_gear_value(typed: &GearCellValue) -> (ModelCellValue, CellKind, String) {
    match typed {
        GearCellValue::Blank => (ModelCellValue::Empty, CellKind::Empty, String::new()),
        GearCellValue::EmptyString => (
            ModelCellValue::Text(String::new()),
            CellKind::Text,
            String::new(),
        ),
        GearCellValue::Text(s) | GearCellValue::RichText(s) => (
            ModelCellValue::Text(s.to_string()),
            CellKind::Text,
            s.to_string(),
        ),
        GearCellValue::SharedString { resolved, .. } => (
            ModelCellValue::Text(resolved.to_string()),
            CellKind::Text,
            resolved.to_string(),
        ),
        GearCellValue::Number { value, raw } => {
            let txt = raw
                .as_ref()
                .map(|r| r.to_string())
                .unwrap_or_else(|| value.to_string());
            (ModelCellValue::Number(*value), CellKind::Number, txt)
        }
        GearCellValue::DateSerial { serial, .. } => (
            ModelCellValue::Number(*serial),
            CellKind::Number,
            serial.to_string(),
        ),
        GearCellValue::Boolean(b) => (
            ModelCellValue::Bool(*b),
            CellKind::Boolean,
            if *b { "TRUE" } else { "FALSE" }.to_string(),
        ),
        GearCellValue::Error(e) => {
            let err = match e.as_str() {
                "#NULL!" => ModelCellError::Null,
                "#DIV/0!" => ModelCellError::Div0,
                "#VALUE!" => ModelCellError::Value,
                "#REF!" => ModelCellError::Ref,
                "#NAME?" => ModelCellError::Name,
                "#NUM!" => ModelCellError::Num,
                "#N/A" => ModelCellError::NA,
                _ => ModelCellError::Value,
            };
            (
                ModelCellValue::Error(err),
                CellKind::Error,
                e.as_str().to_string(),
            )
        }
        GearCellValue::Formula { cached, .. } => map_gear_value(cached),
    }
}

#[cfg(not(target_family = "wasm"))]
fn streamed_to_sheet_cell(c: &StreamedCell) -> SheetCell {
    let (value, kind, text) = map_gear_value(&c.typed);
    SheetCell {
        row: c.row,
        column: c.col,
        value,
        text,
        kind,
        formula: c.formula.clone(),
        style: 0,
        phonetic: None,
        runs: None,
    }
}

#[cfg(not(target_family = "wasm"))]
fn build_sheet_from_cells(cells: &[StreamedCell]) -> Sheet {
    let col_w = 64 * EMU_PER_POINT;
    let row_h = 15 * EMU_PER_POINT;
    let max_row = cells
        .iter()
        .map(|c| c.row as usize + 1)
        .max()
        .unwrap_or(0)
        .max(100);
    let max_col = cells
        .iter()
        .map(|c| c.col as usize + 1)
        .max()
        .unwrap_or(0)
        .max(26);
    let model_cells: Vec<SheetCell> = cells.iter().map(streamed_to_sheet_cell).collect();
    Sheet {
        columns: vec![col_w; max_col],
        rows: vec![row_h; max_row],
        cells: model_cells.into(),
        grid_lines: true,
        headings: true,
        show_ruler: true,
        ..Sheet::default()
    }
}

/// Attempts to open an `.xlsx`/`.xlsm` workbook via the independent native `GearWorkbook`
/// engine WITHOUT reading the full file via `std::fs::read`.
///
/// Returns `None` if the file is not eligible for the native vertical slice (e.g. encrypted,
/// PivotTables, Charts/Drawings, External Links), so the caller falls back safely to legacy.
#[cfg(not(target_family = "wasm"))]
pub fn try_open_native_xlsx(path: &Path) -> Option<Result<crate::read_file::Loaded, String>> {
    let ext = path.extension().and_then(|e| e.to_str())?;
    if !(ext.eq_ignore_ascii_case("xlsx") || ext.eq_ignore_ascii_case("xlsm")) {
        return None;
    }

    let t0 = crate::clock::Instant::now();
    let wb = match GearWorkbook::open(path, 256 * 1024 * 1024) {
        Ok(w) => w,
        Err(e) => {
            log::debug!(
                "GearSpreadsheet native open skipped for {}: {e}",
                path.display()
            );
            return None;
        }
    };

    let cap = wb.probe_native_capability();
    if !cap.eligible_for_native {
        log::info!(
            "GearSpreadsheet native path bypassed for {}: {}",
            path.display(),
            cap.reason
        );
        return None;
    }

    let active_idx = wb.active_sheet_index().min(cap.sheet_count.saturating_sub(1));
    let act_metrics = match wb.activate_sheet(active_idx) {
        Ok(m) => m,
        Err(e) => {
            log::warn!(
                "GearSpreadsheet active sheet materialization failed for {}: {e}; falling back to legacy",
                path.display()
            );
            return None;
        }
    };

    let col_w = 64 * EMU_PER_POINT;
    let row_h = 15 * EMU_PER_POINT;
    let mut presentation = Presentation::empty(EmuSize::new(1, 1));
    let mut wb_sheets = Vec::with_capacity(cap.sheet_count);

    for idx in 0..cap.sheet_count {
        let snap = wb.sheet_state(idx).unwrap();
        let sheet = if idx == active_idx {
            let max_r = act_metrics.row_count.saturating_sub(1) as u32;
            let cells = wb.query_viewport_rows(idx, 0, max_r);
            build_sheet_from_cells(&cells)
        } else {
            // Unloaded sheet: 0 bytes decoded from ZIP! Materialized lazily on tab switch.
            Sheet {
                columns: vec![col_w; 26],
                rows: vec![row_h; 100],
                grid_lines: true,
                headings: true,
                show_ruler: true,
                ..Sheet::default()
            }
        };

        let mut slide = Slide::new(presentation.new_slide_id());
        slide.name = Some(snap.name.clone());
        slide.size = Some(EmuSize::new(1, 1));
        let frame = EmuRect::new(
            0,
            0,
            col_w * sheet.columns.len() as i64,
            row_h * sheet.rows.len() as i64,
        );
        let slide_id = slide.id;
        let shape = Shape {
            id: presentation.new_shape_id(),
            frame,
            rotation: 0,
            flip_h: false,
            flip_v: false,
            kind: ShapeKind::Sheet(Arc::new(sheet)),
            floating: None,
        };
        slide.shapes.push(shape);
        presentation.slides.push(slide);

        let state = match snap.visibility {
            WorksheetVisibility::Visible => SheetState::Visible,
            WorksheetVisibility::Hidden => SheetState::Hidden,
            WorksheetVisibility::VeryHidden => SheetState::VeryHidden,
        };
        wb_sheets.push(WorkbookSheet {
            name: snap.name,
            state,
            slide: Some(slide_id),
            hidden: None,
            other: false,
        });
    }

    presentation.workbook = Some(Arc::new(Workbook {
        sheets: wb_sheets,
        ..Default::default()
    }));

    // Lightweight blank placeholder Source for legacy UI guards (`source.is_some()`);
    // actual Save routes through `native_workbook.save_lossless_with_mode`!
    let blank = match ibis_formats::blank_file(ibis_formats::Kind::Workbook) {
        Ok(b) => b,
        Err(e) => return Some(Err(e.to_string())),
    };
    let source = match ibis_formats::open(blank) {
        Ok(o) => Arc::new(o.source),
        Err(e) => return Some(Err(e.to_string())),
    };

    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    eprintln!(
        "GearOffice timing: native GearSpreadsheet open (ZERO eager fs::read): {elapsed_ms:.1} ms ({} sheets, active='{}' {} rows)",
        cap.sheet_count, act_metrics.sheet_name, act_metrics.row_count
    );

    Some(Ok(crate::read_file::Loaded {
        presentation,
        source,
        password: None,
        jtd_original: None,
        jtd_gallery: false,
        csv_stream: None,
        lazy_workbook: Some(Arc::new(wb)),
        native_backend_active: true,
    }))
}

/// Lazily materializes a worksheet from `GearWorkbook` into its `Slide` when the user switches tabs.
#[cfg(not(target_family = "wasm"))]
pub fn materialize_native_sheet_into_slide(
    wb: &GearWorkbook,
    sheet_idx: usize,
    slide: &mut Slide,
) -> Result<(), String> {
    let Some(snap) = wb.sheet_state(sheet_idx) else {
        return Ok(());
    };
    if matches!(snap.loading, LoadingState::Ready) {
        return Ok(());
    }
    let metrics = wb.activate_sheet(sheet_idx).map_err(|e| e.to_string())?;
    let max_r = metrics.row_count.saturating_sub(1) as u32;
    let cells = wb.query_viewport_rows(sheet_idx, 0, max_r);
    let new_sheet = build_sheet_from_cells(&cells);
    if let Some(shape) = slide
        .shapes
        .iter_mut()
        .find(|sh| matches!(sh.kind, ShapeKind::Sheet(_)))
    {
        let total_w: ibis_doc_model::Emu = new_sheet.columns.iter().sum();
        let total_h: ibis_doc_model::Emu = new_sheet.rows.iter().sum();
        shape.frame.width = shape.frame.width.max(total_w);
        shape.frame.height = shape.frame.height.max(total_h);
        shape.kind = ShapeKind::Sheet(Arc::new(new_sheet));
    }
    Ok(())
}

/// Syncs any user edits made in the GPUI `Presentation` view back into the authoritative
/// `GearWorkbook` before executing a streaming lossless save.
#[cfg(not(target_family = "wasm"))]
pub fn sync_presentation_edits_to_native_workbook(
    wb: &GearWorkbook,
    presentation: &Presentation,
) -> Result<(), String> {
    for (sheet_idx, slide) in presentation.slides.iter().enumerate() {
        let Some(snap) = wb.sheet_state(sheet_idx) else {
            continue;
        };
        if !matches!(snap.loading, LoadingState::Ready) {
            // Unloaded sheet cannot have been edited — skip without decoding!
            continue;
        }
        let Some(sheet) = slide.shapes.iter().find_map(|sh| {
            if let ShapeKind::Sheet(s) = &sh.kind {
                Some(s)
            } else {
                None
            }
        }) else {
            continue;
        };

        // Check every cell in the presentation sheet against GearWorkbook.
        for cell in sheet.cells.iter() {
            let existing = wb.get_cell(sheet_idx, cell.row, cell.column);
            let same = match &existing {
                Some(prev) => {
                    prev.formula == cell.formula && prev.raw_value == cell.text
                }
                None => cell.formula.is_none() && cell.text.is_empty() && matches!(cell.value, ModelCellValue::Empty),
            };
            if same {
                continue;
            }
            let patch_val = if let Some(ref f) = cell.formula {
                CellPatchValue::Formula {
                    formula: f.clone(),
                    cached_value: if cell.text.is_empty() {
                        None
                    } else {
                        Some(cell.text.clone())
                    },
                    cached_is_string: matches!(cell.kind, CellKind::Text),
                }
            } else {
                match &cell.value {
                    ModelCellValue::Empty => CellPatchValue::Clear,
                    ModelCellValue::Number(n) => CellPatchValue::Numeric(n.to_string()),
                    ModelCellValue::Bool(b) => CellPatchValue::Boolean(*b),
                    ModelCellValue::Error(_) => CellPatchValue::Error(cell.text.clone()),
                    ModelCellValue::Text(s) => CellPatchValue::InlineString(s.clone()),
                }
            };
            wb.apply_cell_patch(
                sheet_idx,
                CellPatch {
                    row: cell.row,
                    col: cell.column,
                    value: patch_val,
                    style_override: None,
                },
            )
            .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
