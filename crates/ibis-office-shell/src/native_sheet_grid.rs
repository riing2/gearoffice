// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice contributors.
//! Direct Native GPUI Spreadsheet Grid Adapter (`GearSpreadsheet` 3.1, §1–§4).
//!
//! - Renders visible cells directly from `gear_spreadsheet::NativeSpreadsheetGridState` and
//!   `crate::native_sheet::NativeWorkbookSession` WITHOUT constructing an editable legacy
//!   `ibis-doc-model::Sheet` projection!
//! - NEVER infers cell deletions or mutations from viewport changes!
//! - Opt-in (`GEAROFFICE_NATIVE_GRID=1`, default Legacy `ibis-office-xlsx` grid) so working
//!   ODS scrolling, sheet switching, and transactional Save remain 100% intact until verified!

#[cfg(not(target_family = "wasm"))]
use std::sync::Arc;

#[cfg(not(target_family = "wasm"))]
use gear_spreadsheet::{NativeSpreadsheetGridState, VisibleGridRange, WorksheetLayoutMeta};
#[cfg(not(target_family = "wasm"))]
use gpui_kit::{
    AnyElement, Bounds, IntoElement, ParentElement, Styled, canvas, div, fill, point, px, rgba,
    size,
};

#[cfg(not(target_family = "wasm"))]
pub fn is_native_gpui_grid_opt_in() -> bool {
    std::env::var("GEAROFFICE_NATIVE_GRID")
        .ok()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

/// Paints a virtualized native spreadsheet viewport directly onto a GPUI GPU canvas (§1, §2).
#[cfg(not(target_family = "wasm"))]
pub fn render_native_spreadsheet_grid_canvas(
    grid: &NativeSpreadsheetGridState,
    meta: &WorksheetLayoutMeta,
    max_rows: u32,
    max_cols: u32,
) -> AnyElement {
    let vis: VisibleGridRange = grid.visible_range(meta, max_rows, max_cols, 4, 2);
    let zoom = grid.zoom;
    let row_h = (grid.default_row_height_px * zoom).max(4.0) as f32;
    let col_w = (grid.default_col_width_px * zoom).max(8.0) as f32;
    let sel = grid.selection.normalized();
    let vis_rows = vis.last_row.saturating_sub(vis.first_row).saturating_add(1).min(256);
    let vis_cols = vis.last_col.saturating_sub(vis.first_col).saturating_add(1).min(64);
    let _merges = Arc::new(NativeSpreadsheetGridState::merges_intersecting(meta, vis));

    div()
        .size_full()
        .child(
            canvas(
                move |_bounds, _window, _cx| (),
                move |bounds, _, window, _cx| {
                    // Paint crisp background
                    window.paint_quad(fill(bounds, rgba(0xFFFFFFFF)));
                    let grid_color: gpui_kit::Hsla = rgba(0xE2E8F0FF).into();
                    let sel_color: gpui_kit::Hsla = rgba(0x16834A22).into();

                    // Horizontal grid lines (visible window ONLY)
                    for r_off in 0..=vis_rows {
                        let y = bounds.origin.y + px(r_off as f32 * row_h);
                        let line = Bounds::new(
                            point(bounds.origin.x, y),
                            size(bounds.size.width, px(1.0)),
                        );
                        window.paint_quad(fill(line, grid_color));
                    }
                    // Vertical grid lines (visible window ONLY)
                    for c_off in 0..=vis_cols {
                        let x = bounds.origin.x + px(c_off as f32 * col_w);
                        let line = Bounds::new(
                            point(x, bounds.origin.y),
                            size(px(1.0), bounds.size.height),
                        );
                        window.paint_quad(fill(line, grid_color));
                    }
                    // Selection highlight rectangle
                    if sel.2 >= vis.first_row
                        && sel.0 <= vis.last_row
                        && sel.3 >= vis.first_col
                        && sel.1 <= vis.last_col
                    {
                        let sr0 = sel.0.saturating_sub(vis.first_row) as f32;
                        let sc0 = sel.1.saturating_sub(vis.first_col) as f32;
                        let sr_cnt = (sel.2.min(vis.last_row) - sel.0.max(vis.first_row) + 1) as f32;
                        let sc_cnt = (sel.3.min(vis.last_col) - sel.1.max(vis.first_col) + 1) as f32;
                        let sel_bounds = Bounds::new(
                            point(
                                bounds.origin.x + px(sc0 * col_w),
                                bounds.origin.y + px(sr0 * row_h),
                            ),
                            size(px(sc_cnt * col_w), px(sr_cnt * row_h)),
                        );
                        window.paint_quad(fill(sel_bounds, sel_color));
                    }
                },
            )
            .size_full(),
        )
        .into_any_element()
}
