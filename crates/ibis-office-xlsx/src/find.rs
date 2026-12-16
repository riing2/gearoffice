// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! 検索と置換 in the sidebar: finding cells matching text (with options: match case,
//! entire cell contents, look in formulas), finding next, finding all with a result list,
//! and replacing in one cell or all with undo/redo.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::*;
use crate::shell::palette::rgb;
use ibis_doc_model::{CellEdit, CellInput, CellValue, Command, SheetCommand};

use crate::shell::chrome::SidebarPanel;
use crate::shell::editor::SlideEditor;
use crate::ext::*;

/// Key context of the find panel (the keys work with its fields focused).
pub(crate) const FIND_PANEL_CONTEXT: &str = "SheetFindPanel";

/// Options controlling search and replace matching.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) struct FindOptions {
    /// Look in formulas too (Excel's 検索対象: 数式); otherwise only text
    /// and displayed values are matched.
    pub(crate) formulas: bool,
    /// Match case (Excel's 大文字と小文字を区別する).
    pub(crate) match_case: bool,
    /// Match entire cell contents (Excel's セル内容が完全に同一であるものを検索する).
    pub(crate) entire_cell: bool,
    /// Search across all visible sheets in the workbook (Excel's 検索場所: ブック).
    pub(crate) search_workbook: bool,
    /// Search column-by-column instead of row-by-row (Excel's 検索方向: 列).
    pub(crate) by_columns: bool,
    /// Search in cell notes and threaded comments too (Excel's 検索対象: メモ・コメント).
    pub(crate) comments: bool,
    /// Restrict Find/Replace to the snapshotted selection range on the current sheet.
    pub(crate) within_selection: bool,
    /// Optional Vietnamese accent-insensitive matching (default `false`: never strips accents implicitly).
    pub(crate) accent_insensitive: bool,
}

impl FindOptions {
    pub(crate) fn to_match_options(self) -> gear_spreadsheet::MatchOptions {
        gear_spreadsheet::MatchOptions {
            match_case: self.match_case,
            whole_cell: self.entire_cell,
            wildcard: true,
            accent_insensitive: self.accent_insensitive,
            normalize_whitespace: true,
        }
    }
}

/// Exact planned cell/comment replacement stored in `PendingReplacePlan` (GearSheet 1.2 §5).
#[derive(Clone, Debug)]
pub(crate) struct PlannedCellReplacement {
    pub(crate) slide: ibis_doc_model::SlideId,
    pub(crate) sheet_index: usize,
    pub(crate) row: u32,
    pub(crate) column: u32,
    pub(crate) after: String,
    pub(crate) is_formula: bool,
    pub(crate) is_comment: bool,
}

/// Revision-locked Replace All preview plan (invalidated on any edit, sheet switch, or query change).
#[derive(Clone, Debug)]
pub(crate) struct PendingReplacePlan {
    pub(crate) plan_id: u64,
    pub(crate) revision: String,
    pub(crate) query: String,
    pub(crate) replacement: String,
    pub(crate) options: FindOptions,
    pub(crate) sheet_slide: ibis_doc_model::SlideId,
    pub(crate) edits: Vec<PlannedCellReplacement>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SearchCacheKey {
    pub(crate) query: String,
    pub(crate) options: FindOptions,
    pub(crate) fixed_selection: Option<(u32, u32, u32, u32)>,
    pub(crate) revision: String,
    pub(crate) active_slide: ibis_doc_model::SlideId,
}

/// A matched cell from "Find All".
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FindMatch {
    pub(crate) slide: ibis_doc_model::SlideId,
    pub(crate) row: u32,
    pub(crate) column: u32,
    pub(crate) reference: String,
    pub(crate) text: String,
    pub(crate) formula: Option<String>,
}

pub struct FindPanel {
    pub query: Entity<InputState>,
    pub(crate) replacement: Entity<InputState>,
    pub replace_mode: bool,
    pub(crate) formulas: bool,
    pub(crate) match_case: bool,
    pub(crate) entire_cell: bool,
    pub(crate) search_workbook: bool,
    pub(crate) by_columns: bool,
    pub(crate) comments: bool,
    pub(crate) within_selection: bool,
    pub(crate) accent_insensitive: bool,
    /// Snapshotted selection range `(r1, r2, c1, c2)` captured when search opens or "Trong vùng chọn" is enabled
    /// so jumping to a match NEVER narrows the search scope to a single cell (GearSheet 1.2 §4).
    pub(crate) fixed_selection: Option<(u32, u32, u32, u32)>,
    pub(crate) results: Vec<FindMatch>,
    /// Cached match list keyed by `(query, options, fixed_selection, revision)` so Next/Prev run in O(1).
    pub(crate) cached_key: Option<SearchCacheKey>,
    pub(crate) cached_matches: Vec<FindMatch>,
    /// Current 0-based page index for paginated Find All results (`FIND_RESULTS_PAGE_SIZE = 50`).
    pub(crate) results_page: usize,
    /// Exact revision-locked Replace All preview plan (GearSheet 1.2 §5).
    pub(crate) pending_replace_plan: Option<PendingReplacePlan>,
    pub(crate) next_plan_id: u64,
    /// Floating modeless overlay offset relative to top-right anchor.
    pub(crate) drag_offset: Point<Pixels>,
    /// Active drag state `(mouse_down_pos, initial_drag_offset)`.
    pub(crate) drag_start: Option<(Point<Pixels>, Point<Pixels>)>,
    /// Live match/replace status feedback (e.g. "Tìm thấy 12 ô khớp", "Đã thay thế 5 ô").
    pub(crate) status_note: Option<String>,
    pub(crate) _subscription: Subscription,
}

/// Check if `text` matches `query` under `options` via unified `GearSearchEngine` Vietnamese matcher
/// (Unicode NFC, NBSP/whitespace normalization, optional accent-insensitive, Excel wildcards).
pub(crate) fn is_match(text: &str, query: &str, options: FindOptions) -> bool {
    gear_spreadsheet::is_text_match(text, query, options.to_match_options())
}

/// Safe UTF-8 span-mapped replacement via unified `GearSearchEngine` Vietnamese matcher.
pub(crate) fn replace_text_with_options(text: &str, query: &str, with: &str, options: FindOptions) -> Option<String> {
    gear_spreadsheet::safe_replace_text(text, query, with, options.to_match_options())
        .ok()
        .flatten()
}

/// Replace `query` in `text` without regard to case (legacy default).
#[allow(dead_code)]
pub(crate) fn replace_text(text: &str, query: &str, with: &str) -> Option<String> {
    replace_text_with_options(text, query, with, FindOptions::default())
}

fn searched_in_sheet(sheet: &ibis_doc_model::Sheet, row: u32, column: u32, formulas: bool) -> Option<String> {
    let c = sheet.cell(row, column)?;
    match (sheet.visible_formula(c), formulas) {
        (Some(f), true) => Some(format!("={f}")),
        _ => (!c.text.is_empty()).then(|| c.text.clone()),
    }
}

fn match_cell_in_sheet(
    sheet: &ibis_doc_model::Sheet,
    row: u32,
    column: u32,
    query: &str,
    options: FindOptions,
) -> Option<(String, Option<String>)> {
    if let Some(target) = searched_in_sheet(sheet, row, column, options.formulas) {
        if is_match(&target, query, options) {
            let c = sheet.cell(row, column)?;
            return Some((c.text.clone(), sheet.visible_formula(c).map(|f| format!("={f}"))));
        }
    }
    if options.comments {
        if let Some(note) = sheet.comment_at(row, column) {
            if is_match(&note.text, query, options) {
                return Some((note.text.clone(), None));
            }
        }
        if let Some(thread) = sheet.thread_at(row, column) {
            for post in &thread.posts {
                if is_match(&post.text, query, options) {
                    return Some((post.text.clone(), None));
                }
            }
        }
    }
    None
}

fn sheet_candidate_coords(sheet: &ibis_doc_model::Sheet, include_comments: bool) -> Vec<(u32, u32)> {
    let mut coords: Vec<(u32, u32)> = sheet.cells.iter().map(|c| (c.row, c.column)).collect();
    if include_comments {
        for n in &sheet.comments {
            coords.push((n.row, n.column));
        }
        for t in &sheet.threads {
            coords.push((t.row, t.column));
        }
    }
    coords.sort_unstable();
    coords.dedup();
    coords
}

fn replacement_in_sheet(
    sheet: &ibis_doc_model::Sheet,
    row: u32,
    column: u32,
    query: &str,
    with: &str,
    options: FindOptions,
) -> Option<CellEdit> {
    let c = sheet.cell(row, column)?;
    // A hidden formula is not searched, so a replacement cannot tell what it holds.
    if sheet.formula_is_hidden(c) {
        return None;
    }
    let input = match (&c.formula, &c.value) {
        (Some(f), _) if options.formulas => {
            let formula_str = format!("={f}");
            let rep = replace_text_with_options(&formula_str, query, with, options)?;
            let clean_f = rep.strip_prefix('=').unwrap_or(&rep).to_string();
            CellInput::Formula(clean_f)
        }
        (Some(_), _) => return None,
        (None, CellValue::Text(t)) => CellInput::Value(CellValue::Text(replace_text_with_options(t, query, with, options)?)),
        (None, v @ (CellValue::Number(_) | CellValue::Bool(_))) => {
            let text = replace_text_with_options(&c.text, query, with, options)?;
            let _ = v;
            match ibis_calc::input::parse_imported(&text, false) {
                ibis_calc::input::Typed::Value(v, _) => CellInput::Value(v),
                ibis_calc::input::Typed::Formula(f) => CellInput::Formula(f),
            }
        }
        _ => return None,
    };
    Some(CellEdit { row, column, input })
}

#[ibis_office_macros::editor_ext(Find)]
impl SlideEditor {
    fn open_sheet_find_with_mode(&mut self, replace_mode: bool, window: &mut Window, cx: &mut Context<Self>) {
        // Already open: switch tab if needed, focus & select query, NEVER create a duplicate or touch `sidebar_open` / GearAI!
        if let Some(query) = self.sheet_state_mut().and_then(|s| s.find.as_mut()).map(|f| {
            f.replace_mode = replace_mode;
            f.query.clone()
        }) {
            query.update(cx, |q, cx| {
                q.focus(window, cx);
                q.select_all(window, cx);
            });
            cx.notify();
            return;
        }
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(crate::shell::i18n::text("_xlsx.find-what")));
        let replacement = cx.new(|cx| InputState::new(window, cx).placeholder(crate::shell::i18n::text("_xlsx.replace-with")));
        // Enter is Next, Shift+Enter is Previous.
        let subscription = cx.subscribe_in(&query, window, |this, input, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                this.last_find_query = input.read(cx).value().to_string();
                if let Some(f) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                    f.pending_replace_plan = None;
                }
            }
            InputEvent::PressEnter { shift, .. } => {
                let found = this.sheet_find_step(!*shift, cx);
                if let Some(f) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                    f.status_note = Some(if found {
                        "Đã di chuyển tới ô khớp".into()
                    } else {
                        "Không tìm thấy ô khớp".into()
                    });
                }
                input.update(cx, |q, cx| q.focus(window, cx));
                cx.notify();
            }
            _ => {}
        });
        query.update(cx, |q, cx| {
            q.focus(window, cx);
            q.select_all(window, cx);
        });
        let initial_selection = self.capture_current_selection_bounds();
        if let Some(s) = self.sheet_state_mut() {
            s.find = Some(FindPanel {
                query,
                replacement,
                replace_mode,
                formulas: false,
                match_case: false,
                entire_cell: false,
                search_workbook: false,
                by_columns: false,
                comments: false,
                within_selection: false,
                accent_insensitive: false,
                fixed_selection: initial_selection,
                results: Vec::new(),
                cached_key: None,
                cached_matches: Vec::new(),
                results_page: 0,
                pending_replace_plan: None,
                next_plan_id: 1,
                drag_offset: point(px(0.), px(0.)),
                drag_start: None,
                status_note: None,
                _subscription: subscription,
            });
        }
        cx.notify();
    }

    /// Ctrl+F: opens modeless Find dialog (never shadowed by GearAI!).
    pub fn open_sheet_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_sheet_find_with_mode(false, window, cx);
    }

    /// Ctrl+H: opens modeless Replace dialog directly on the Replace tab.
    pub fn open_sheet_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_sheet_find_with_mode(true, window, cx);
    }

    /// Esc / Close button: closes modeless Find/Replace dialog and returns focus to worksheet grid.
    pub fn close_sheet_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(s) = self.sheet_state_mut() {
            s.find = None;
        }
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    /// The Next / Previous button: the next (previous) cell matching the panel's text under its options.
    pub(crate) fn sheet_find_step(&mut self, forward: bool, cx: &mut Context<Self>) -> bool {
        let Some(p) = self.sheet_state().and_then(|s| s.find.as_ref()) else { return false };
        let query = p.query.read(cx).value().to_string();
        let options = FindOptions {
            formulas: p.formulas,
            match_case: p.match_case,
            entire_cell: p.entire_cell,
            search_workbook: p.search_workbook,
            by_columns: p.by_columns,
            comments: p.comments,
            within_selection: p.within_selection,
            accent_insensitive: p.accent_insensitive,
        };
        if forward { self.find_next_cell_with_options(&query, options, cx) } else { self.find_prev_cell_with_options(&query, options, cx) }
    }

    /// ⌘G / ⇧⌘G (Mac): the next / previous match; with the panel closed it opens, with the text last typed there.
    pub(crate) fn sheet_find_shortcut(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.sheet_state().is_some_and(|s| s.find.is_none()) {
            let query = self.last_find_query.clone();
            self.open_sheet_find(window, cx);
            if query.is_empty() {
                return;
            }
            if let Some(input) = self.sheet_state().and_then(|s| s.find.as_ref()).map(|f| f.query.clone()) {
                input.update(cx, |q, cx| q.set_value(query, window, cx));
            }
        }
        self.sheet_find_step(forward, cx);
    }

    fn capture_current_selection_bounds(&self) -> Option<(u32, u32, u32, u32)> {
        let (c1, r1) = self.current_cell()?;
        let (c2, r2) = self
            .sheet_state()
            .and_then(|s| s.cell_ends.get(&self.current_slide).copied())
            .unwrap_or((c1, r1));
        Some((r1.min(r2), r1.max(r2), c1.min(c2), c1.max(c2)))
    }

    fn find_selection_bounds(&self, options: FindOptions) -> Option<(u32, u32, u32, u32)> {
        if !options.within_selection || options.search_workbook {
            return None;
        }
        // Use the snapshotted `fixed_selection` captured at search start so jumping to a match
        // NEVER collapses the search scope down to a single cell (GearSheet 1.2 §4)!
        if let Some(fixed) = self
            .sheet_state()
            .and_then(|s| s.find.as_ref())
            .and_then(|f| f.fixed_selection)
        {
            return Some(fixed);
        }
        self.capture_current_selection_bounds()
    }

    /// Authoritative revision token covering both `Document` undo state and `NativeWorkbookSession` edits.
    fn current_search_revision(&self) -> String {
        #[cfg(not(target_family = "wasm"))]
        let (wb_id, native_rev) = self
            .native_session
            .as_ref()
            .map_or((0u64, 0u64), |s| (s.workbook_id, s.edit_revision()));
        #[cfg(target_family = "wasm")]
        let (wb_id, native_rev) = (0u64, 0u64);
        format!(
            "u{}-r{}-n{}-w{}",
            self.document.undo_len(),
            u8::from(self.document.can_redo()),
            native_rev,
            wb_id
        )
    }

    /// Runs the unified `GearSearchEngine` across authoritative storage:
    /// - Native XLSX (`GearWorkbook`) / Native ODS (`OdfWorkbook`): flushes pending UI viewport edits first,
    ///   then searches ALL sparse rows/columns & inactive sheets (NEVER limited to 512×64 viewport!).
    /// - Legacy: searches full authoritative `Sheet` model with the same Vietnamese NFC/NBSP/wildcard matcher.
    /// - Caches results by `(query, options, fixed_selection, revision)` so Next/Prev step in O(1).
    pub(crate) fn run_unified_search(
        &mut self,
        query: &str,
        options: FindOptions,
    ) -> Result<Vec<FindMatch>, String> {
        if query.trim().is_empty() {
            return Ok(Vec::new());
        }
        #[cfg(not(target_family = "wasm"))]
        if self.native_session.is_some() {
            self.flush_current_native_viewport()?;
        }

        let sel_bounds = self.find_selection_bounds(options);
        let revision = self.current_search_revision();
        let cache_key = SearchCacheKey {
            query: query.to_string(),
            options,
            fixed_selection: sel_bounds,
            revision: revision.clone(),
            active_slide: self.current_slide,
        };
        if let Some(cached) = self
            .sheet_state()
            .and_then(|s| s.find.as_ref())
            .filter(|f| f.cached_key.as_ref() == Some(&cache_key))
            .map(|f| f.cached_matches.clone())
        {
            return Ok(cached);
        }

        let mut matches: Vec<FindMatch> = Vec::new();
        let sheets = self.find_target_sheets(options.search_workbook);

        #[cfg(not(target_family = "wasm"))]
        if let Some(session) = self.native_session.clone() {
            let active_sheet_idx = self
                .presentation()
                .slide_index(self.current_slide)
                .unwrap_or(0);
            let req = gear_spreadsheet::SearchRequest {
                workbook_id: format!("wb-{}", session.workbook_id),
                sheet_index: active_sheet_idx,
                sheet_id: sheets
                    .first()
                    .map(|(_, n)| n.clone())
                    .unwrap_or_default(),
                revision: revision.clone(),
                search_id: 1,
                query: query.to_string(),
                scope: if options.search_workbook {
                    gear_spreadsheet::SearchScope::Workbook
                } else if sel_bounds.is_some() {
                    gear_spreadsheet::SearchScope::Selection
                } else {
                    gear_spreadsheet::SearchScope::Sheet
                },
                fixed_range: sel_bounds,
                look_in: if options.formulas {
                    gear_spreadsheet::SearchLookIn::Formulas
                } else {
                    gear_spreadsheet::SearchLookIn::Values
                },
                match_case: options.match_case,
                whole_cell: options.entire_cell,
                wildcard: true,
                direction: if options.by_columns {
                    gear_spreadsheet::SearchDirection::Columns
                } else {
                    gear_spreadsheet::SearchDirection::Rows
                },
                accent_insensitive: options.accent_insensitive,
                normalize_whitespace: true,
            };
            let res = crate::shell::native_sheet::search_native_session(&session, &req);
            if let Some(err) = res.error {
                return Err(err);
            }
            if !res.complete {
                return Err("Tìm kiếm chưa hoàn tất toàn bộ bảng tính.".to_string());
            }
            let slides = &self.presentation().slides;
            for m in res.matches {
                let slide_id = slides
                    .get(m.sheet_index)
                    .map(|s| s.id)
                    .unwrap_or(self.current_slide);
                let cell_ref = ibis_doc_model::cell_name(m.column, m.row);
                let reference = if options.search_workbook && !m.sheet_name.is_empty() {
                    format!("{}!{cell_ref}", ibis_calc::formula::quote_sheet(&m.sheet_name))
                } else {
                    cell_ref
                };
                matches.push(FindMatch {
                    slide: slide_id,
                    row: m.row,
                    column: m.column,
                    reference,
                    text: m.display_text,
                    formula: m.formula,
                });
            }
            // Merge comments matches if requested
            if options.comments {
                let mut existing: std::collections::HashSet<(ibis_doc_model::SlideId, u32, u32)> =
                    matches.iter().map(|m| (m.slide, m.row, m.column)).collect();
                for (slide_id, sheet_name) in &sheets {
                    let Some(slide) = self.presentation().slide(*slide_id) else { continue };
                    let Some(sheet) = ibis_doc_model::sheet_calc::sheet_of_slide(slide) else { continue };
                    for note in &sheet.comments {
                        if let Some((r1, r2, c1, c2)) = sel_bounds
                            && (note.row < r1 || note.row > r2 || note.column < c1 || note.column > c2)
                        {
                            continue;
                        }
                        if is_match(&note.text, query, options)
                            && existing.insert((*slide_id, note.row, note.column))
                        {
                            let cell_ref = ibis_doc_model::cell_name(note.column, note.row);
                            let reference = if options.search_workbook && !sheet_name.is_empty() {
                                format!("{}!{cell_ref}", ibis_calc::formula::quote_sheet(sheet_name))
                            } else {
                                cell_ref
                            };
                            matches.push(FindMatch {
                                slide: *slide_id,
                                row: note.row,
                                column: note.column,
                                reference,
                                text: note.text.clone(),
                                formula: None,
                            });
                        }
                    }
                }
            }
            if let Some(f) = self.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                f.cached_key = Some(cache_key);
                f.cached_matches = matches.clone();
            }
            return Ok(matches);
        }

        // Legacy authoritative Sheet model path (uses exact same Vietnamese matcher!)
        let pos_key = |r: u32, c: u32| if options.by_columns { (c, r) } else { (r, c) };
        for (slide_id, sheet_name) in &sheets {
            let Some(slide) = self.presentation().slide(*slide_id) else { continue };
            let Some(sheet) = ibis_doc_model::sheet_calc::sheet_of_slide(slide) else { continue };
            let mut sheet_matches = Vec::new();
            for (r, c) in sheet_candidate_coords(sheet, options.comments) {
                if let Some((r1, r2, c1, c2)) = sel_bounds
                    && (r < r1 || r > r2 || c < c1 || c > c2)
                {
                    continue;
                }
                if let Some((text, formula)) = match_cell_in_sheet(sheet, r, c, query, options) {
                    let cell_ref = ibis_doc_model::cell_name(c, r);
                    let reference = if options.search_workbook && !sheet_name.is_empty() {
                        format!("{}!{cell_ref}", ibis_calc::formula::quote_sheet(sheet_name))
                    } else {
                        cell_ref
                    };
                    sheet_matches.push(FindMatch {
                        slide: *slide_id,
                        row: r,
                        column: c,
                        reference,
                        text,
                        formula,
                    });
                }
            }
            sheet_matches.sort_by_key(|m| pos_key(m.row, m.column));
            matches.extend(sheet_matches);
        }

        if let Some(f) = self.sheet_state_mut().and_then(|s| s.find.as_mut()) {
            f.cached_key = Some(cache_key);
            f.cached_matches = matches.clone();
        }
        Ok(matches)
    }

    fn find_target_sheets(&self, search_workbook: bool) -> Vec<(ibis_doc_model::SlideId, String)> {
        if !search_workbook {
            let slide = self.current_slide;
            let name = self
                .presentation()
                .workbook
                .as_ref()
                .and_then(|w| w.sheets.iter().find(|s| s.slide == Some(slide)).map(|s| s.name.clone()))
                .or_else(|| self.presentation().slide(slide).and_then(|s| s.name.clone()))
                .unwrap_or_default();
            return vec![(slide, name)];
        }
        if let Some(w) = self.presentation().workbook.as_ref() {
            let list: Vec<(ibis_doc_model::SlideId, String)> = w
                .sheets
                .iter()
                .filter_map(|s| s.slide.map(|id| (id, s.name.clone())))
                .collect();
            if !list.is_empty() {
                return list;
            }
        }
        self.presentation()
            .slides
            .iter()
            .filter(|sl| ibis_doc_model::sheet_calc::sheet_of_slide(sl).is_some())
            .map(|sl| (sl.id, sl.name.clone().unwrap_or_default()))
            .collect()
    }

    fn find_step_cell_with_options(
        &mut self,
        query: &str,
        options: FindOptions,
        forward: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        self.commit_cell_edit(cx);
        if query.trim().is_empty() {
            return false;
        }
        let matches = match self.run_unified_search(query, options) {
            Ok(m) => m,
            Err(err) => {
                // NEVER falsely report "Không tìm thấy" when the search backend errored!
                self.status = Some(format!("Lỗi tìm kiếm: {err}").into());
                if let Some(f) = self.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                    f.status_note = Some(format!("Lỗi tìm kiếm: {err}"));
                }
                cx.notify();
                return false;
            }
        };
        if matches.is_empty() {
            self.status = Some(crate::shell::i18n::format("_xlsx.cannot-find-query", &[("query", &query)]).into());
            cx.notify();
            return false;
        }

        let sheets = self.find_target_sheets(options.search_workbook);
        let pos_key = |r: u32, c: u32| if options.by_columns { (c, r) } else { (r, c) };
        let sheet_order = |slide: ibis_doc_model::SlideId| {
            sheets.iter().position(|(id, _)| *id == slide).unwrap_or(0)
        };
        let cur_slide = self.current_slide;
        let (cur_col, cur_row) = self.current_cell().unwrap_or((0, 0));
        let cur_key = (sheet_order(cur_slide), pos_key(cur_row, cur_col));

        let chosen = if forward {
            matches
                .iter()
                .find(|m| (sheet_order(m.slide), pos_key(m.row, m.column)) > cur_key)
                .or_else(|| matches.first())
                .cloned()
        } else {
            matches
                .iter()
                .rev()
                .find(|m| (sheet_order(m.slide), pos_key(m.row, m.column)) < cur_key)
                .or_else(|| matches.last())
                .cloned()
        };

        if let Some(m) = chosen {
            self.jump_to_sheet_cell(m.slide, m.row, m.column, cx);
            self.status = None;
            cx.notify();
            true
        } else {
            false
        }
    }

    /// Select the next cell matching `query` under `options`. Whether one was found.
    pub(crate) fn find_next_cell_with_options(&mut self, query: &str, options: FindOptions, cx: &mut Context<Self>) -> bool {
        self.find_step_cell_with_options(query, options, true, cx)
    }

    /// Select the previous cell matching `query` under `options`. Whether one was found.
    pub(crate) fn find_prev_cell_with_options(&mut self, query: &str, options: FindOptions, cx: &mut Context<Self>) -> bool {
        self.find_step_cell_with_options(query, options, false, cx)
    }

    /// Select the next cell matching `query` (legacy default options).
    pub(crate) fn find_next_cell(&mut self, query: &str, formulas: bool, cx: &mut Context<Self>) -> bool {
        self.find_next_cell_with_options(query, FindOptions { formulas, ..Default::default() }, cx)
    }

    /// Find all cells matching `query` under `options`, updating results list and selecting first match.
    pub(crate) fn find_all_cells(&mut self, query: &str, options: FindOptions, cx: &mut Context<Self>) -> Vec<FindMatch> {
        self.commit_cell_edit(cx);
        if query.trim().is_empty() {
            if let Some(p) = self.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                p.results.clear();
                p.results_page = 0;
            }
            cx.notify();
            return Vec::new();
        }
        let matches = match self.run_unified_search(query, options) {
            Ok(m) => m,
            Err(err) => {
                self.status = Some(format!("Lỗi tìm kiếm: {err}").into());
                if let Some(p) = self.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                    p.status_note = Some(format!("Lỗi tìm kiếm: {err}"));
                }
                cx.notify();
                return Vec::new();
            }
        };

        if matches.is_empty() {
            self.status = Some(crate::shell::i18n::format("_xlsx.cannot-find-query", &[("query", &query)]).into());
        } else {
            let n = matches.len();
            self.status = Some(crate::shell::i18n::format("_xlsx.find-matches-count", &[("n", &n)]).into());
            let first = &matches[0];
            self.jump_to_sheet_cell(first.slide, first.row, first.column, cx);
        }

        if let Some(p) = self.sheet_state_mut().and_then(|s| s.find.as_mut()) {
            p.results = matches.clone();
            p.results_page = 0;
        }
        cx.notify();
        matches
    }

    /// Replace in the selected cell, then go to the next.
    pub(crate) fn replace_one_with_options(&mut self, query: &str, with: &str, options: FindOptions, cx: &mut Context<Self>) {
        if let Some((column, row)) = self.current_cell() {
            let slide = self.current_slide;
            let mut commands = Vec::new();
            if let Some((_, sheet)) = self.current_sheet() {
                if let Some(edit) = replacement_in_sheet(sheet, row, column, query, with, options) {
                    commands.push(Command::Sheet(SheetCommand::SetCells { sheet: slide, edits: vec![edit] }));
                }
                if options.comments
                    && let Some(note) = sheet.comment_at(row, column)
                    && let Some(new_text) = replace_text_with_options(&note.text, query, with, options)
                {
                    commands.push(Command::Sheet(SheetCommand::SetComment {
                        sheet: slide,
                        row,
                        column,
                        comment: Some(ibis_doc_model::SheetComment {
                            text: new_text,
                            runs: Vec::new(),
                            ..note.clone()
                        }),
                    }));
                }
            }
            if !commands.is_empty()
                && let Err(err) = self.document.execute(commands)
            {
                log::warn!("replace rejected: {err}");
            }
        }
        self.find_next_cell_with_options(query, options, cx);
    }

    /// Legacy replace_one.
    #[allow(dead_code)]
    pub(crate) fn replace_one(&mut self, query: &str, with: &str, formulas: bool, cx: &mut Context<Self>) {
        self.replace_one_with_options(query, with, FindOptions { formulas, ..Default::default() }, cx);
    }

    /// Builds an exact, revision-locked `PendingReplacePlan` (GearSheet 1.2 §5):
    /// - Uses the exact same `GearSearchEngine` as Find (covering off-viewport cells & inactive sheets).
    /// - Validates replace safety via `safe_replace_text` (rejects ambiguous partial wildcard / accent-insensitive replace).
    /// - Skips protected sheets and hidden formulas.
    pub(crate) fn build_replace_all_plan(
        &mut self,
        query: &str,
        with: &str,
        options: FindOptions,
        cx: &mut Context<Self>,
    ) -> Result<PendingReplacePlan, String> {
        self.commit_cell_edit(cx);
        let match_opts = options.to_match_options();
        // Pre-validate replace safety on query/options (e.g. partial wildcard or accent-insensitive rejected immediately!)
        let _ = gear_spreadsheet::safe_replace_text("__probe__", query, with, match_opts)?;
        let matches = self.run_unified_search(query, options)?;
        let revision = self.current_search_revision();
        let mut edits = Vec::new();

        for m in matches {
            let sheet_idx = self.presentation().slide_index(m.slide).unwrap_or(0);
            if let Some(sl) = self.presentation().slide(m.slide)
                && let Some(sheet) = ibis_doc_model::sheet_calc::sheet_of_slide(sl)
            {
                if sheet.protection.is_some() {
                    continue;
                }
                if let Some(c) = sheet.cell(m.row, m.column)
                    && sheet.formula_is_hidden(c)
                {
                    continue;
                }
            }
            let is_formula = m.formula.is_some() && options.formulas;
            if m.formula.is_some() && !options.formulas {
                continue;
            }
            let target_str = if is_formula {
                m.formula.as_deref().unwrap_or(&m.text)
            } else {
                &m.text
            };
            if let Some(after) = gear_spreadsheet::safe_replace_text(target_str, query, with, match_opts)? {
                if after != target_str {
                    edits.push(PlannedCellReplacement {
                        slide: m.slide,
                        sheet_index: sheet_idx,
                        row: m.row,
                        column: m.column,
                        after,
                        is_formula,
                        is_comment: false,
                    });
                }
            }
        }

        let plan_id = self
            .sheet_state_mut()
            .and_then(|s| s.find.as_mut())
            .map(|f| {
                f.next_plan_id += 1;
                f.next_plan_id
            })
            .unwrap_or(1);

        Ok(PendingReplacePlan {
            plan_id,
            revision,
            query: query.to_string(),
            replacement: with.to_string(),
            options,
            sheet_slide: self.current_slide,
            edits,
        })
    }

    /// Commits a previously previewed `PendingReplacePlan` ONLY if workbook revision, active sheet,
    /// query, replacement, and options still match (GearSheet 1.2 §5). Never re-scans with new data!
    pub(crate) fn apply_pending_replace_plan(
        &mut self,
        plan: PendingReplacePlan,
        cur_query: &str,
        cur_replacement: &str,
        cur_options: FindOptions,
        cx: &mut Context<Self>,
    ) -> Result<usize, String> {
        self.commit_cell_edit(cx);
        let live_rev = self.current_search_revision();
        if live_rev != plan.revision {
            return Err("Dữ liệu bảng tính đã thay đổi sau khi xem trước. Đã hủy kế hoạch thay thế — vui lòng xem trước lại.".to_string());
        }
        if self.current_slide != plan.sheet_slide {
            return Err("Sheet đang mở đã thay đổi sau khi xem trước. Đã hủy kế hoạch thay thế.".to_string());
        }
        if cur_query != plan.query || cur_replacement != plan.replacement || cur_options != plan.options {
            return Err("Từ khóa hoặc tùy chọn tìm kiếm đã thay đổi sau khi xem trước. Đã hủy kế hoạch thay thế.".to_string());
        }
        if plan.edits.is_empty() {
            return Ok(0);
        }

        // Group Presentation edits by slide for 1 atomic Undo transaction, AND patch NativeWorkbookSession!
        let mut by_slide: std::collections::BTreeMap<ibis_doc_model::SlideId, Vec<CellEdit>> =
            std::collections::BTreeMap::new();
        for e in &plan.edits {
            if e.is_comment {
                continue;
            }
            let input = if e.is_formula {
                CellInput::Formula(e.after.strip_prefix('=').unwrap_or(&e.after).to_string())
            } else {
                CellInput::Value(CellValue::Text(e.after.clone()))
            };
            // Only push to Presentation if that cell is in the projected viewport (or legacy workbook)
            #[cfg(not(target_family = "wasm"))]
            let in_viewport = self.native_session.as_ref().map_or(true, |sess| {
                sess.projected_window(e.sheet_index)
                    .is_some_and(|(r0, r1, c0, c1)| e.row >= r0 && e.row <= r1 && e.column >= c0 && e.column <= c1)
            });
            #[cfg(target_family = "wasm")]
            let in_viewport = true;

            if in_viewport {
                by_slide.entry(e.slide).or_default().push(CellEdit {
                    row: e.row,
                    column: e.column,
                    input,
                });
            }
        }

        let commands: Vec<Command> = by_slide
            .into_iter()
            .map(|(slide, edits)| Command::Sheet(SheetCommand::SetCells { sheet: slide, edits }))
            .collect();
        if !commands.is_empty() {
            self.document
                .execute(commands)
                .map_err(|err| format!("Không thể thay thế: {err}"))?;
        }

        // Persist EVERY approved edit (including off-viewport A700/A50000/BM100 & inactive Sheet2!) to NativeWorkbookSession!
        #[cfg(not(target_family = "wasm"))]
        if let Some(session) = self.native_session.clone() {
            for e in &plan.edits {
                if !e.is_comment {
                    crate::shell::native_sheet::apply_native_cell_text_patch(
                        &session,
                        e.sheet_index,
                        e.row,
                        e.column,
                        e.after.clone(),
                        e.is_formula,
                    )?;
                }
            }
        }

        let committed = plan.edits.len();
        self.status = Some(crate::shell::i18n::format("_xlsx.replaced-n-occurrence-s", &[("n", &committed)]).into());
        if let Some(p) = self.sheet_state_mut().and_then(|s| s.find.as_mut()) {
            p.results.clear();
            p.cached_key = None;
            p.cached_matches.clear();
            p.results_page = 0;
            p.pending_replace_plan = None;
        }
        cx.notify();
        Ok(committed)
    }

    /// Replace in every matching cell of the sheet (or workbook when `options.search_workbook` is set) in one atomic step.
    pub(crate) fn replace_all_cells_with_options(&mut self, query: &str, with: &str, options: FindOptions, cx: &mut Context<Self>) -> usize {
        match self.build_replace_all_plan(query, with, options, cx) {
            Ok(plan) => match self.apply_pending_replace_plan(plan, query, with, options, cx) {
                Ok(n) => n,
                Err(err) => {
                    self.status = Some(err.clone().into());
                    if let Some(p) = self.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                        p.status_note = Some(err);
                    }
                    cx.notify();
                    0
                }
            },
            Err(err) => {
                self.status = Some(err.clone().into());
                if let Some(p) = self.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                    p.status_note = Some(err);
                }
                cx.notify();
                0
            }
        }
    }

    /// Legacy replace_all_cells.
    pub(crate) fn replace_all_cells(&mut self, query: &str, with: &str, formulas: bool, cx: &mut Context<Self>) -> usize {
        self.replace_all_cells_with_options(query, with, FindOptions { formulas, ..Default::default() }, cx)
    }

    /// Jump to a specific sheet and cell in the workbook — activates inactive sheets & materializes
    /// the bounded native viewport around `(row, column)` while preserving all pending edits (GearSheet 1.2 §4).
    pub(crate) fn jump_to_sheet_cell(&mut self, slide: ibis_doc_model::SlideId, row: u32, column: u32, cx: &mut Context<Self>) {
        #[cfg(not(target_family = "wasm"))]
        {
            self.ensure_native_viewport_for_cell(slide, row, column, cx);
        }
        self.set_current_slide(slide);
        self.selection = None;
        let s = self.wb_mut();
        s.cells.insert(slide, (column, row));
        s.cell_ends.remove(&slide);
        self.scroll_range_into_view(true);
        cx.notify();
    }

    /// Jump to a specific cell in the current worksheet.
    pub(crate) fn jump_to_cell(&mut self, row: u32, column: u32, cx: &mut Context<Self>) {
        let slide = self.current_slide;
        self.jump_to_sheet_cell(slide, row, column, cx);
    }

    pub fn sheet_find_panel(&mut self, cx: &mut Context<Self>) -> Option<SidebarPanel> {
        let panel = self.sheet_state()?.find.as_ref()?;
        let (query, replacement) = (panel.query.clone(), panel.replacement.clone());
        let (formulas, match_case, entire_cell, search_workbook, by_columns, comments) = (
            panel.formulas,
            panel.match_case,
            panel.entire_cell,
            panel.search_workbook,
            panel.by_columns,
            panel.comments,
        );
        let results = panel.results.clone();
        let replace_mode = panel.replace_mode;

        let get_values = |this: &SlideEditor, cx: &App| -> (String, String, FindOptions) {
            let p = this.sheet_state().and_then(|s| s.find.as_ref());
            let q = p.map(|p| p.query.read(cx).value().to_string()).unwrap_or_default();
            let r = p.map(|p| p.replacement.read(cx).value().to_string()).unwrap_or_default();
            let opts = p.map_or(FindOptions::default(), |p| FindOptions {
                formulas: p.formulas,
                match_case: p.match_case,
                entire_cell: p.entire_cell,
                search_workbook: p.search_workbook,
                by_columns: p.by_columns,
                comments: p.comments,
                within_selection: p.within_selection,
                accent_insensitive: p.accent_insensitive,
            });
            (q, r, opts)
        };

        let current_slide = self.current_slide;
        let current_cell = self.current_cell();

        let mut body = v_flex()
            .gap_2()
            .px(px(18.))
            .py(px(8.))
            .p_0().child(crate::shell::chrome::radio_group().layout(crate::shell::chrome::RadioGroupLayout::Flow)
                .child(crate::shell::chrome::radio_button("xlsx-find-mode-search", !replace_mode, false, crate::shell::i18n::text("_shell.find"), cx.listener(|this, _, _, cx| { if let Some(f) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) { f.replace_mode = false; } cx.notify(); })))
                .child(crate::shell::chrome::radio_button("xlsx-find-mode-replace", replace_mode, false, crate::shell::i18n::text("_shell.replace"), cx.listener(|this, _, _, cx| { if let Some(f) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) { f.replace_mode = true; } cx.notify(); }))))
            .child(crate::shell::chrome::text_field(&query).full_width().select_on_focus())
            .when(replace_mode, |d| d.child(crate::shell::chrome::text_field(&replacement).full_width().select_on_focus()))
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        crate::shell::chrome::checkbox_button("find-match-case",crate::shell::i18n::text("_shell.match-case"),match_case,false,cx.listener(move |this, _, _, cx| {
                                if let Some(p) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                                    p.match_case = !match_case;
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        crate::shell::chrome::checkbox_button("find-formulas",crate::shell::i18n::text("_xlsx.include-formulas"),formulas,false,cx.listener(move |this, _, _, cx| {
                                if let Some(p) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                                    p.formulas = !formulas;
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        crate::shell::chrome::checkbox_button("find-entire-cell",crate::shell::i18n::text("xlsx.match-entire-cell"),entire_cell,false,cx.listener(move |this, _, _, cx| {
                                if let Some(p) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                                    p.entire_cell = !entire_cell;
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        crate::shell::chrome::checkbox_button("find-workbook",crate::shell::i18n::text("xlsx.find-within-workbook"),search_workbook,false,cx.listener(move |this, _, _, cx| {
                                if let Some(p) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                                    p.search_workbook = !search_workbook;
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        crate::shell::chrome::checkbox_button("find-by-columns",crate::shell::i18n::text("xlsx.find-by-columns"),by_columns,false,cx.listener(move |this, _, _, cx| {
                                if let Some(p) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                                    p.by_columns = !by_columns;
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        crate::shell::chrome::checkbox_button("find-comments",crate::shell::i18n::text("xlsx.find-include-comments"),comments,false,cx.listener(move |this, _, _, cx| {
                                if let Some(p) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                                    p.comments = !comments;
                                }
                                cx.notify();
                            })),
                    ),
            )
            .child(
                h_flex()
                    .gap_1()
                    .flex_wrap()
                    .child(crate::shell::chrome::find_nav_button("xfind-prev", crate::shell::chrome::FindNav::Previous).on_click(cx.listener(move |this, _, _, cx| {
                        let (q, _, opts) = get_values(this, cx);
                        this.find_prev_cell_with_options(&q, opts, cx);
                    })))
                    .child(crate::shell::chrome::find_nav_button("xfind-next", crate::shell::chrome::FindNav::Next).on_click(cx.listener(move |this, _, _, cx| {
                        let (q, _, opts) = get_values(this, cx);
                        this.find_next_cell_with_options(&q, opts, cx);
                    })))
                    .child(crate::shell::chrome::find_nav_button("xfind-all", crate::shell::chrome::FindNav::All).on_click(cx.listener(move |this, _, _, cx| {
                        let (q, _, opts) = get_values(this, cx);
                        this.find_all_cells(&q, opts, cx);
                    })))
                    .when(replace_mode, |d| d.child(crate::shell::chrome::action_button("xreplace-one").small().label(crate::shell::i18n::text("_shell.replace")).on_click(cx.listener(move |this, _, _, cx| {
                        let (q, r, opts) = get_values(this, cx);
                        this.replace_one_with_options(&q, &r, opts, cx);
                    })))
                    .child(crate::shell::chrome::action_button("xreplace-all").small().label(crate::shell::i18n::text("_shell.replace-all")).on_click(cx.listener(move |this, _, _, cx| {
                        let (q, r, opts) = get_values(this, cx);
                        this.replace_all_cells_with_options(&q, &r, opts, cx);
                    })))),
            );

        if !results.is_empty() {
            let mut list = div().id("find-results-list").flex().flex_col().gap_1().max_h(px(200.)).overflow_y_scroll();
            for m in &results {
                let is_sel = m.slide == current_slide && current_cell == Some((m.column, m.row));
                let (slide, r, c) = (m.slide, m.row, m.column);
                let display_text = if let Some(ref f) = m.formula {
                    format!("{} ({})", m.text, f)
                } else {
                    m.text.clone()
                };
                list = list.child(
                    h_flex()
                        .gap_2()
                        .px(px(4.))
                        .py(px(2.))
                        .rounded(px(3.))
                        .cursor_pointer()
                        .when(is_sel, |el| el.bg(rgb(0xCCE8FF)))
                        .hover(|el| if is_sel { el.bg(rgb(0xB8DCFF)) } else { el.bg(rgb(0xF0F0F0)) })
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                            this.jump_to_sheet_cell(slide, r, c, cx);
                        }))
                        .child(div().min_w(px(36.)).text_sm().font_weight(FontWeight::BOLD).text_color(rgb(0x107C41)).child(m.reference.clone()))
                        .child(div().flex_1().text_sm().text_ellipsis().child(display_text)),
                );
            }
            body = body
                .child(div().h(px(1.)).bg(rgb(0xE0E0E0)).my(px(4.)))
                .child(h_flex().justify_between().child(div().text_sm().font_weight(FontWeight::BOLD).child(crate::shell::i18n::text("xlsx.find-results"))).child(div().text_sm().text_color(rgb(0x666666)).child(format!("{} hits", results.len()))))
                .child(list);
        }

        // The keys of the sheet's find also work with the focus in the panel's fields.
        let body = body
            .key_context(FIND_PANEL_CONTEXT)
            .on_action(cx.listener(|this, _: &super::sheet_ui::OpenSheetFind, window, cx| this.open_sheet_find(window, cx)))
            .on_action(cx.listener(|this, _: &super::sheet_ui::OpenSheetReplace, window, cx| this.open_sheet_replace(window, cx)))
            .on_action(cx.listener(|this, _: &super::sheet_ui::SheetFindNext, window, cx| this.sheet_find_shortcut(true, window, cx)))
            .on_action(cx.listener(|this, _: &super::sheet_ui::SheetFindPrevious, window, cx| this.sheet_find_shortcut(false, window, cx)));
        Some(SidebarPanel { title: "_shell.find-and-replace".into(), body: body.into_any_element() })
    }

    /// Modeless draggable Apple Optical Liquid Glass Find & Replace popup (`500px` wide)
    /// floating directly on the Spreadsheet canvas — completely independent of `sidebar_open` and GearAI!
    pub fn render_find_replace_overlay(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let p = self.sheet_state()?.find.as_ref()?;
        let query = p.query.clone();
        let replacement = p.replacement.clone();
        let replace_mode = p.replace_mode;
        let formulas = p.formulas;
        let match_case = p.match_case;
        let entire_cell = p.entire_cell;
        let search_workbook = p.search_workbook;
        let by_columns = p.by_columns;
        let comments = p.comments;
        let within_selection = p.within_selection;
        let accent_insensitive = p.accent_insensitive;
        let results = p.results.clone();
        let results_page = p.results_page;
        let replace_preview_count = p.pending_replace_plan.as_ref().map(|pl| pl.edits.len());
        let drag_offset = p.drag_offset;
        let status_note = p.status_note.clone();

        let tokens = crate::shell::design_system::GearTheme::current();
        let is_dark = matches!(tokens.scheme, crate::shell::design_system::ColorScheme::Dark);
        let glass_style = crate::shell::design_system::GearTheme::glass_border_style();
        let accent: Hsla = gpui::rgb(if is_dark { 0x4ADE80 } else { 0x16A34A }).into();
        let glass_bg: Background = if is_dark {
            gpui::linear_gradient(
                160.0,
                gpui::linear_color_stop(gpui::rgba(0x1F2636_E0), 0.0),
                gpui::linear_color_stop(gpui::rgba(0x151A26_D6), 1.0),
            )
        } else {
            gpui::linear_gradient(
                160.0,
                gpui::linear_color_stop(gpui::rgba(0xFFFFFF_E6), 0.0),
                gpui::linear_color_stop(gpui::rgba(0xF8FAFC_D9), 1.0),
            )
        };
        let glass_rim: Hsla = gpui::rgba(if is_dark { 0xFFFFFF_33 } else { 0xFFFFFF_F5 }).into();
        let tab_active_bg: Hsla = gpui::rgba(if is_dark { 0x22C55E_2E } else { 0x16A34A_18 }).into();

        let get_values = |this: &SlideEditor, cx: &Context<SlideEditor>| {
            let p = this.sheet_state().and_then(|s| s.find.as_ref());
            let q = p.map(|p| p.query.read(cx).value().to_string()).unwrap_or_default();
            let r = p.map(|p| p.replacement.read(cx).value().to_string()).unwrap_or_default();
            let opts = p.map_or(FindOptions::default(), |p| FindOptions {
                formulas: p.formulas,
                match_case: p.match_case,
                entire_cell: p.entire_cell,
                search_workbook: p.search_workbook,
                by_columns: p.by_columns,
                comments: p.comments,
                within_selection: p.within_selection,
                accent_insensitive: p.accent_insensitive,
            });
            (q, r, opts)
        };

        let current_slide = self.current_slide;
        let current_cell = self.current_cell();

        let header = h_flex()
            .id("xlsx-find-overlay-drag-bar")
            .w_full()
            .px(px(14.))
            .py(px(9.))
            .items_center()
            .justify_between()
            .cursor_grab()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, _, cx| {
                if let Some(f) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                    f.drag_start = Some((event.position, f.drag_offset));
                }
                cx.stop_propagation();
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if let Some(f) = this.sheet_state_mut().and_then(|s| s.find.as_mut())
                    && let Some((down, orig)) = f.drag_start
                {
                    if event.dragging() {
                        f.drag_offset = point(orig.x + (event.position.x - down.x), orig.y + (event.position.y - down.y));
                        cx.notify();
                    } else {
                        f.drag_start = None;
                    }
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                if let Some(f) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                    f.drag_start = None;
                }
                cx.stop_propagation();
            }))
            .child(
                h_flex()
                    .gap(px(6.))
                    .items_center()
                    .child(
                        div()
                            .id("xlsx-find-tab-search")
                            .px(px(10.))
                            .py(px(4.))
                            .rounded_full()
                            .cursor_pointer()
                            .text_size(px(12.))
                            .font_weight(if !replace_mode { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                            .bg(if !replace_mode { tab_active_bg } else { gpui::transparent_black() })
                            .text_color(if !replace_mode { accent } else { tokens.text.secondary })
                            .on_click(cx.listener(|this, _, window, cx| this.open_sheet_find(window, cx)))
                            .child("Tìm kiếm (Ctrl+F)"),
                    )
                    .child(
                        div()
                            .id("xlsx-find-tab-replace")
                            .px(px(10.))
                            .py(px(4.))
                            .rounded_full()
                            .cursor_pointer()
                            .text_size(px(12.))
                            .font_weight(if replace_mode { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                            .bg(if replace_mode { tab_active_bg } else { gpui::transparent_black() })
                            .text_color(if replace_mode { accent } else { tokens.text.secondary })
                            .on_click(cx.listener(|this, _, window, cx| this.open_sheet_replace(window, cx)))
                            .child("Thay thế (Ctrl+H)"),
                    ),
            )
            .child(
                div()
                    .id("xlsx-find-overlay-close")
                    .size(px(26.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(gpui::rgba(if is_dark { 0xFFFFFF_1A } else { 0x0F172A_0D })))
                    .text_size(px(14.))
                    .text_color(tokens.text.secondary)
                    .on_click(cx.listener(|this, _, window, cx| this.close_sheet_find(window, cx)))
                    .child("×"),
            );

        let mut content = v_flex()
            .w_full()
            .px(px(14.))
            .pb(px(12.))
            .gap(px(8.))
            .child(crate::shell::chrome::text_field(&query).full_width().select_on_focus())
            .when(replace_mode, |d| {
                d.child(crate::shell::chrome::text_field(&replacement).full_width().select_on_focus())
            })
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(crate::shell::chrome::checkbox_button("ov-find-case", "Hoa/thường", match_case, false, cx.listener(move |this, _, _, cx| {
                        if let Some(p) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) { p.match_case = !match_case; }
                        cx.notify();
                    })))
                    .child(crate::shell::chrome::checkbox_button("ov-find-entire", "Khớp toàn ô", entire_cell, false, cx.listener(move |this, _, _, cx| {
                        if let Some(p) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) { p.entire_cell = !entire_cell; }
                        cx.notify();
                    })))
                    .child(crate::shell::chrome::checkbox_button("ov-find-formulas", "Công thức", formulas, false, cx.listener(move |this, _, _, cx| {
                        if let Some(p) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) { p.formulas = !formulas; }
                        cx.notify();
                    })))
                    .child(crate::shell::chrome::checkbox_button("ov-find-wb", "Toàn workbook", search_workbook, false, cx.listener(move |this, _, _, cx| {
                        if let Some(p) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) { p.search_workbook = !search_workbook; }
                        cx.notify();
                    })))
                    .child(crate::shell::chrome::checkbox_button("ov-find-cols", "Theo cột", by_columns, false, cx.listener(move |this, _, _, cx| {
                        if let Some(p) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) { p.by_columns = !by_columns; }
                        cx.notify();
                    })))
                    .child(crate::shell::chrome::checkbox_button("ov-find-comments", "Ghi chú", comments, false, cx.listener(move |this, _, _, cx| {
                        if let Some(p) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                            p.comments = !comments;
                            p.pending_replace_plan = None;
                        }
                        cx.notify();
                    })))
                    .child(crate::shell::chrome::checkbox_button("ov-find-sel", "Trong vùng chọn", within_selection, false, cx.listener(move |this, _, _, cx| {
                        let snap = if !within_selection {
                            this.capture_current_selection_bounds()
                        } else {
                            None
                        };
                        if let Some(p) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                            p.within_selection = !within_selection;
                            p.fixed_selection = snap;
                            p.pending_replace_plan = None;
                        }
                        cx.notify();
                    })))
                    .child(crate::shell::chrome::checkbox_button("ov-find-accent", "Bỏ qua dấu", accent_insensitive, false, cx.listener(move |this, _, _, cx| {
                        if let Some(p) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                            p.accent_insensitive = !accent_insensitive;
                            p.pending_replace_plan = None;
                        }
                        cx.notify();
                    }))),
            )
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap(px(6.))
                    .child(crate::shell::chrome::find_nav_button("ov-find-prev", crate::shell::chrome::FindNav::Previous).on_click(cx.listener(move |this, _, _, cx| {
                        let (q, _, opts) = get_values(this, cx);
                        let ok = this.find_prev_cell_with_options(&q, opts, cx);
                        if let Some(f) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                            f.status_note = Some(if ok { "Đã chuyển tới kết quả trước".into() } else { "Không tìm thấy ô khớp".into() });
                        }
                        cx.notify();
                    })))
                    .child(crate::shell::chrome::find_nav_button("ov-find-next", crate::shell::chrome::FindNav::Next).on_click(cx.listener(move |this, _, _, cx| {
                        let (q, _, opts) = get_values(this, cx);
                        let ok = this.find_next_cell_with_options(&q, opts, cx);
                        if let Some(f) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                            f.status_note = Some(if ok { "Đã chuyển tới kết quả tiếp".into() } else { "Không tìm thấy ô khớp".into() });
                        }
                        cx.notify();
                    })))
                    .child(crate::shell::chrome::find_nav_button("ov-find-all", crate::shell::chrome::FindNav::All).on_click(cx.listener(move |this, _, _, cx| {
                        let (q, _, opts) = get_values(this, cx);
                        this.find_all_cells(&q, opts, cx);
                        let count = this.sheet_state().and_then(|s| s.find.as_ref()).map_or(0, |f| f.results.len());
                        if let Some(f) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                            f.status_note = Some(format!("Tìm thấy {count} kết quả · GearEngine · 0 token"));
                        }
                        cx.notify();
                    })))
                    .when(replace_mode, |d| {
                        d.child(crate::shell::chrome::action_button("ov-replace-one").small().label("Thay thế").on_click(cx.listener(move |this, _, _, cx| {
                            let (q, r, opts) = get_values(this, cx);
                            this.replace_one_with_options(&q, &r, opts, cx);
                            if let Some(f) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                                f.status_note = Some("Đã thực hiện thay thế tại ô khớp · GearEngine".into());
                            }
                            cx.notify();
                        })))
                        .child(crate::shell::chrome::action_button("ov-replace-all").small().label(if let Some(n) = replace_preview_count {
                            format!("Xác nhận thay {n} ô")
                        } else {
                            "Thay tất cả".to_string()
                        }).on_click(cx.listener(move |this, _, _, cx| {
                            let (q, r, opts) = get_values(this, cx);
                            let pending = this
                                .sheet_state_mut()
                                .and_then(|s| s.find.as_mut())
                                .and_then(|f| f.pending_replace_plan.take());
                            if let Some(plan) = pending {
                                match this.apply_pending_replace_plan(plan, &q, &r, opts, cx) {
                                    Ok(replaced) => {
                                        if let Some(f) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                                            f.status_note = Some(format!("Đã thay thế thực tế {replaced} ô · GearEngine · 0 token"));
                                        }
                                    }
                                    Err(err) => {
                                        if let Some(f) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                                            f.status_note = Some(err);
                                        }
                                    }
                                }
                                cx.notify();
                                return;
                            }
                            match this.build_replace_all_plan(&q, &r, opts, cx) {
                                Ok(plan) => {
                                    let planned = plan.edits.len();
                                    if let Some(f) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                                        if planned == 0 {
                                            f.status_note = Some("Không có ô nào khớp để thay thế · GearEngine".into());
                                        } else {
                                            f.status_note = Some(format!(
                                                "Xem trước (Plan #{}): sẽ thay thế {planned} ô (1 bước Ctrl+Z). Bấm lại để xác nhận.",
                                                plan.plan_id
                                            ));
                                            f.pending_replace_plan = Some(plan);
                                        }
                                    }
                                }
                                Err(err) => {
                                    if let Some(f) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                                        f.status_note = Some(err);
                                    }
                                }
                            }
                            cx.notify();
                        })))
                    }),
            );

        if let Some(note) = status_note {
            content = content.child(
                div()
                    .text_size(px(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tokens.text.secondary)
                    .child(SharedString::from(note)),
            );
        }

        if !results.is_empty() {
            const PAGE_SIZE: usize = 50;
            let total_pages = results.len().div_ceil(PAGE_SIZE).max(1);
            let page = results_page.min(total_pages - 1);
            let start = page * PAGE_SIZE;
            let mut list = div()
                .id("ov-find-results-list")
                .flex()
                .flex_col()
                .gap(px(2.))
                .max_h(px(190.))
                .overflow_y_scroll();
            for m in results.iter().skip(start).take(PAGE_SIZE) {
                let is_sel = m.slide == current_slide && current_cell == Some((m.column, m.row));
                let (slide, r, c) = (m.slide, m.row, m.column);
                let display_text = if let Some(ref f) = m.formula {
                    format!("{} ({})", m.text, f)
                } else {
                    m.text.clone()
                };
                list = list.child(
                    h_flex()
                        .gap(px(8.))
                        .px(px(6.))
                        .py(px(3.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .when(is_sel, |el| el.bg(tab_active_bg))
                        .hover(move |el| el.bg(gpui::rgba(if is_dark { 0xFFFFFF_12 } else { 0x0F172A_0A })))
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                            this.jump_to_sheet_cell(slide, r, c, cx);
                        }))
                        .child(
                            div()
                                .min_w(px(56.))
                                .text_size(px(11.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(accent)
                                .child(m.reference.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(11.5))
                                .text_color(tokens.text.primary)
                                .truncate()
                                .child(display_text),
                        ),
                );
            }
            content = content
                .child(div().w_full().h(px(1.)).bg(tokens.borders.hairline))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(11.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tokens.text.secondary)
                                .child(format!("Kết quả tìm kiếm ({} ô)", results.len())),
                        )
                        .child(
                            h_flex()
                                .gap(px(4.))
                                .items_center()
                                .child(
                                    div()
                                        .id("ov-find-page-prev")
                                        .px(px(6.))
                                        .py(px(1.))
                                        .rounded(px(5.))
                                        .cursor_pointer()
                                        .text_size(px(11.))
                                        .text_color(if page > 0 { accent } else { tokens.text.tertiary })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(f) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                                                f.results_page = f.results_page.saturating_sub(1);
                                            }
                                            cx.notify();
                                        }))
                                        .child("‹"),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(tokens.text.tertiary)
                                        .child(format!("Trang {}/{}", page + 1, total_pages)),
                                )
                                .child(
                                    div()
                                        .id("ov-find-page-next")
                                        .px(px(6.))
                                        .py(px(1.))
                                        .rounded(px(5.))
                                        .cursor_pointer()
                                        .text_size(px(11.))
                                        .text_color(if page + 1 < total_pages { accent } else { tokens.text.tertiary })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(f) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                                                let max_p = f.results.len().div_ceil(50).saturating_sub(1);
                                                if f.results_page < max_p {
                                                    f.results_page += 1;
                                                }
                                            }
                                            cx.notify();
                                        }))
                                        .child("›"),
                                ),
                        ),
                )
                .child(list);
        }

        let card = v_flex()
            .id("xlsx-modeless-find-replace-dialog")
            .w(px(500.))
            .rounded(px(18.))
            .bg(glass_bg)
            .border_style(glass_style)
            .border_1()
            .border_color(glass_rim)
            .shadow(vec![
                gpui::BoxShadow {
                    color: gpui::rgba(if is_dark { 0x000000_5C } else { 0x0F172A_22 }).into(),
                    offset: point(px(0.), px(12.)),
                    blur_radius: px(32.),
                    spread_radius: px(0.),
                    inset: false,
                },
                gpui::BoxShadow {
                    color: gpui::rgba(if is_dark { 0xFFFFFF_24 } else { 0xFFFFFF_FA }).into(),
                    offset: point(px(0.), px(1.5)),
                    blur_radius: px(2.),
                    spread_radius: px(0.),
                    inset: true,
                },
            ])
            .occlude()
            .key_context(FIND_PANEL_CONTEXT)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.close_sheet_find(window, cx);
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|this, _: &super::sheet_ui::OpenSheetFind, window, cx| this.open_sheet_find(window, cx)))
            .on_action(cx.listener(|this, _: &super::sheet_ui::OpenSheetReplace, window, cx| this.open_sheet_replace(window, cx)))
            .on_action(cx.listener(|this, _: &super::sheet_ui::SheetFindNext, window, cx| this.sheet_find_shortcut(true, window, cx)))
            .on_action(cx.listener(|this, _: &super::sheet_ui::SheetFindPrevious, window, cx| this.sheet_find_shortcut(false, window, cx)))
            .child(header)
            .child(content);

        Some(
            div()
                .absolute()
                .top(px(14.) + drag_offset.y)
                .right(px(18.) - drag_offset.x)
                .child(card)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{is_match, replace_text_with_options, FindOptions};

    #[test]
    fn test_is_match() {
        let opt_def = FindOptions::default();
        assert!(is_match("Apple Store", "apple", opt_def));
        assert!(is_match("Apple Store", "STORE", opt_def));
        assert!(!is_match("Apple Store", "banana", opt_def));

        let opt_case = FindOptions { match_case: true, ..Default::default() };
        assert!(is_match("Apple Store", "Apple", opt_case));
        assert!(!is_match("Apple Store", "apple", opt_case));

        let opt_entire = FindOptions { entire_cell: true, ..Default::default() };
        assert!(is_match("100", "100", opt_entire));
        assert!(is_match("Apple", "apple", opt_entire));
        assert!(!is_match("Apple Store", "Apple", opt_entire));

        let opt_case_entire = FindOptions { match_case: true, entire_cell: true, ..Default::default() };
        assert!(is_match("Apple", "Apple", opt_case_entire));
        assert!(!is_match("Apple", "apple", opt_case_entire));
    }

    #[test]
    fn test_replacing_with_options() {
        let opt_def = FindOptions::default();
        assert_eq!(replace_text_with_options("北町店の店舗", "店舗", "支店", opt_def).as_deref(), Some("北町店の支店"));
        assert_eq!(replace_text_with_options("Apple apple", "APPLE", "pear", opt_def).as_deref(), Some("pear pear"));
        assert_eq!(replace_text_with_options("abc", "x", "y", opt_def), None);

        let opt_case = FindOptions { match_case: true, ..Default::default() };
        assert_eq!(replace_text_with_options("Apple apple", "Apple", "Pear", opt_case).as_deref(), Some("Pear apple"));

        let opt_entire = FindOptions { entire_cell: true, ..Default::default() };
        assert_eq!(replace_text_with_options("Apple", "apple", "Orange", opt_entire).as_deref(), Some("Orange"));
        assert_eq!(replace_text_with_options("Apple Tree", "Apple", "Orange", opt_entire), None);

        // Unicode Vietnamese & multi-byte case folding (e.g. Turkish İ expands byte length on to_lowercase!)
        assert_eq!(
            replace_text_with_options("Xã GIAO THỦY - tỉnh Ninh Bình", "giao thủy", "Giao Tiến", opt_def).as_deref(),
            Some("Xã Giao Tiến - tỉnh Ninh Bình")
        );
        assert_eq!(
            replace_text_with_options("İstanbul Alpha", "alpha", "Beta", opt_def).as_deref(),
            Some("İstanbul Beta")
        );
        // Excel wildcards (*, ?, ~*)
        assert!(is_match("Xã Giao Thủy", "Xã * Thủy", opt_def));
        assert!(is_match("00123", "00??3", opt_def));
        assert!(is_match("A*B", "A~*B", opt_def));
        assert!(!is_match("AXB", "A~*B", opt_def));
    }
}

