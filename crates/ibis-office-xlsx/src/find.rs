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
    /// Restrict Find/Replace to the active selection range on the current sheet.
    pub(crate) within_selection: bool,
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
    pub(crate) results: Vec<FindMatch>,
    /// Current 0-based page index for paginated Find All results (`FIND_RESULTS_PAGE_SIZE = 50`).
    pub(crate) results_page: usize,
    /// Pre-counted Replace All preview (`Some(count)` awaits user confirmation before committing).
    pub(crate) replace_preview_count: Option<usize>,
    /// Floating modeless overlay offset relative to top-right anchor.
    pub(crate) drag_offset: Point<Pixels>,
    /// Active drag state `(mouse_down_pos, initial_drag_offset)`.
    pub(crate) drag_start: Option<(Point<Pixels>, Point<Pixels>)>,
    /// Live match/replace status feedback (e.g. "Tìm thấy 12 ô khớp", "Đã thay thế 5 ô").
    pub(crate) status_note: Option<String>,
    pub(crate) _subscription: Subscription,
}

/// Excel wildcard matcher (`*` = any sequence, `?` = single char, `~*`/`~?`/`~~` = literal).
fn excel_wildcard_match(text_chars: &[char], pat_chars: &[char]) -> bool {
    let mut ti = 0usize;
    let mut pi = 0usize;
    let mut star_pi: Option<usize> = None;
    let mut star_ti = 0usize;
    while ti < text_chars.len() {
        if pi < pat_chars.len() && pat_chars[pi] == '~' && pi + 1 < pat_chars.len() {
            let lit = pat_chars[pi + 1];
            if text_chars[ti] == lit {
                ti += 1;
                pi += 2;
                continue;
            }
        } else if pi < pat_chars.len() && (pat_chars[pi] == '?' || pat_chars[pi] == text_chars[ti]) {
            ti += 1;
            pi += 1;
            continue;
        } else if pi < pat_chars.len() && pat_chars[pi] == '*' {
            star_pi = Some(pi);
            pi += 1;
            star_ti = ti;
            continue;
        }
        if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < pat_chars.len() && pat_chars[pi] == '*' {
        pi += 1;
    }
    pi == pat_chars.len()
}

fn has_unescaped_wildcard(q: &str) -> bool {
    q.contains('*') || q.contains('?') || q.contains("~*") || q.contains("~?") || q.contains("~~")
}

/// Check if `text` matches `query` under the given `options` (Unicode-safe + Excel wildcards).
pub(crate) fn is_match(text: &str, query: &str, options: FindOptions) -> bool {
    if query.is_empty() {
        return false;
    }
    let use_wild = has_unescaped_wildcard(query);
    if use_wild {
        let (t_norm, q_norm) = if options.match_case {
            (text.to_string(), query.to_string())
        } else {
            (text.to_lowercase(), query.to_lowercase())
        };
        let t_chars: Vec<char> = t_norm.chars().collect();
        let q_chars: Vec<char> = if options.entire_cell {
            q_norm.chars().collect()
        } else {
            let mut v = Vec::with_capacity(q_norm.len() + 2);
            v.push('*');
            v.extend(q_norm.chars());
            v.push('*');
            v
        };
        return excel_wildcard_match(&t_chars, &q_chars);
    }
    if options.match_case {
        if options.entire_cell {
            text == query
        } else {
            text.contains(query)
        }
    } else if options.entire_cell {
        text.eq_ignore_ascii_case(query) || text.to_lowercase() == query.to_lowercase()
    } else {
        text.to_lowercase().contains(&query.to_lowercase())
    }
}

/// Replace `query` in `text` with `with` according to `options` (100% Unicode-safe:
/// NEVER slices `text` using byte offsets computed on `text.to_lowercase()`!).
pub(crate) fn replace_text_with_options(text: &str, query: &str, with: &str, options: FindOptions) -> Option<String> {
    if query.is_empty() {
        return None;
    }
    if options.entire_cell {
        if is_match(text, query, options) {
            return Some(with.to_string());
        }
        return None;
    }
    if options.match_case {
        if text.contains(query) {
            return Some(text.replace(query, with));
        }
        return None;
    }
    // Unicode-safe case-insensitive replacement using per-character lowercase spans
    // (safe even when a Unicode char expands in byte length during `.to_lowercase()`!).
    let q_chars: Vec<char> = query.to_lowercase().chars().collect();
    if q_chars.is_empty() {
        return None;
    }
    let orig_chars: Vec<char> = text.chars().collect();
    let lower_per_orig: Vec<Vec<char>> = orig_chars
        .iter()
        .map(|c| c.to_lowercase().collect())
        .collect();
    let mut flat_lower: Vec<char> = Vec::with_capacity(orig_chars.len());
    let mut flat_to_orig: Vec<usize> = Vec::with_capacity(orig_chars.len());
    for (orig_idx, low_seq) in lower_per_orig.iter().enumerate() {
        for &lc in low_seq {
            flat_lower.push(lc);
            flat_to_orig.push(orig_idx);
        }
    }
    if flat_lower.len() < q_chars.len() {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut matched_any = false;
    let mut fi = 0usize;
    let mut last_orig_emitted = 0usize;
    while fi + q_chars.len() <= flat_lower.len() {
        if flat_lower[fi..fi + q_chars.len()] == q_chars[..] {
            let start_orig = flat_to_orig[fi];
            let end_orig = flat_to_orig[fi + q_chars.len() - 1] + 1;
            if start_orig >= last_orig_emitted {
                for &ch in &orig_chars[last_orig_emitted..start_orig] {
                    out.push(ch);
                }
                out.push_str(with);
                last_orig_emitted = end_orig;
                matched_any = true;
                fi += q_chars.len();
                continue;
            }
        }
        fi += 1;
    }
    if !matched_any {
        return None;
    }
    for &ch in &orig_chars[last_orig_emitted..] {
        out.push(ch);
    }
    Some(out)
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
                    f.replace_preview_count = None;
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
                results: Vec::new(),
                results_page: 0,
                replace_preview_count: None,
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

    fn find_selection_bounds(&self, options: FindOptions) -> Option<(u32, u32, u32, u32)> {
        if !options.within_selection || options.search_workbook {
            return None;
        }
        let (c1, r1) = self.current_cell()?;
        let (c2, r2) = self
            .sheet_state()
            .and_then(|s| s.cell_ends.get(&self.current_slide).copied())
            .unwrap_or((c1, r1));
        Some((r1.min(r2), r1.max(r2), c1.min(c2), c1.max(c2)))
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
        if query.is_empty() {
            return false;
        }
        let sheets = self.find_target_sheets(options.search_workbook);
        if sheets.is_empty() {
            return false;
        }
        let pos_key = |r: u32, c: u32| if options.by_columns { (c, r) } else { (r, c) };
        let cur_slide = self.current_slide;
        let cur_sheet_idx = sheets.iter().position(|(id, _)| *id == cur_slide).unwrap_or(0);
        let (cur_col, cur_row) = self.current_cell().unwrap_or((0, 0));
        let cur_key = (cur_sheet_idx, pos_key(cur_row, cur_col));

        let sel_bounds = self.find_selection_bounds(options);
        let mut hits: Vec<((usize, (u32, u32)), ibis_doc_model::SlideId, u32, u32)> = Vec::new();
        for (sheet_idx, (slide_id, _)) in sheets.iter().enumerate() {
            let Some(slide) = self.presentation().slide(*slide_id) else { continue };
            let Some(sheet) = ibis_doc_model::sheet_calc::sheet_of_slide(slide) else { continue };
            for (r, c) in sheet_candidate_coords(sheet, options.comments) {
                if let Some((r1, r2, c1, c2)) = sel_bounds
                    && (r < r1 || r > r2 || c < c1 || c > c2)
                {
                    continue;
                }
                if match_cell_in_sheet(sheet, r, c, query, options).is_some() {
                    hits.push(((sheet_idx, pos_key(r, c)), *slide_id, r, c));
                }
            }
        }
        hits.sort_by_key(|h| h.0);

        let chosen = if forward {
            hits.iter()
                .find(|(k, _, _, _)| *k > cur_key)
                .or_else(|| hits.first())
                .copied()
        } else {
            hits.iter()
                .rev()
                .find(|(k, _, _, _)| *k < cur_key)
                .or_else(|| hits.last())
                .copied()
        };

        match chosen {
            Some((_, slide, row, column)) => {
                self.jump_to_sheet_cell(slide, row, column, cx);
                self.status = None;
                cx.notify();
                true
            }
            None => {
                self.status = Some(crate::shell::i18n::format("_xlsx.cannot-find-query", &[("query", &query)]).into());
                cx.notify();
                false
            }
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
        if query.is_empty() {
            if let Some(p) = self.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                p.results.clear();
            }
            cx.notify();
            return Vec::new();
        }
        let sheets = self.find_target_sheets(options.search_workbook);
        let sel_bounds = self.find_selection_bounds(options);
        let pos_key = |r: u32, c: u32| if options.by_columns { (c, r) } else { (r, c) };
        let mut matches = Vec::new();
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

    /// Pre-count how many cells/comments would be replaced by Replace All without mutating the workbook.
    pub(crate) fn preview_replace_all_count(&self, query: &str, with: &str, options: FindOptions) -> usize {
        if query.is_empty() {
            return 0;
        }
        let sheets = self.find_target_sheets(options.search_workbook);
        let sel_bounds = self.find_selection_bounds(options);
        let mut count = 0usize;
        for (slide, _) in sheets {
            let Some(sl) = self.presentation().slide(slide) else { continue };
            let Some(sheet) = ibis_doc_model::sheet_calc::sheet_of_slide(sl) else { continue };
            for c in sheet.cells.iter() {
                if let Some((r1, r2, c1, c2)) = sel_bounds
                    && (c.row < r1 || c.row > r2 || c.column < c1 || c.column > c2)
                {
                    continue;
                }
                if replacement_in_sheet(sheet, c.row, c.column, query, with, options).is_some() {
                    count += 1;
                }
            }
            if options.comments {
                for note in &sheet.comments {
                    if let Some((r1, r2, c1, c2)) = sel_bounds
                        && (note.row < r1 || note.row > r2 || note.column < c1 || note.column > c2)
                    {
                        continue;
                    }
                    if replace_text_with_options(&note.text, query, with, options).is_some() {
                        count += 1;
                    }
                }
            }
        }
        count
    }

    /// Replace in every matching cell of the sheet (or workbook when `options.search_workbook` is set) in one atomic step.
    /// Reports ONLY the actual committed count (`0` if `document.execute` fails or sheet is protected).
    pub(crate) fn replace_all_cells_with_options(&mut self, query: &str, with: &str, options: FindOptions, cx: &mut Context<Self>) -> usize {
        self.commit_cell_edit(cx);
        let sheets = self.find_target_sheets(options.search_workbook);
        let sel_bounds = self.find_selection_bounds(options);
        let mut commands = Vec::new();
        let mut planned_replaced = 0usize;

        for (slide, _) in sheets {
            let Some(sl) = self.presentation().slide(slide) else { continue };
            let Some(sheet) = ibis_doc_model::sheet_calc::sheet_of_slide(sl) else { continue };
            let positions: Vec<(u32, u32)> = sheet
                .cells
                .iter()
                .filter(|c| {
                    sel_bounds.map_or(true, |(r1, r2, c1, c2)| {
                        c.row >= r1 && c.row <= r2 && c.column >= c1 && c.column <= c2
                    })
                })
                .map(|c| (c.row, c.column))
                .collect();
            let edits: Vec<CellEdit> = positions
                .into_iter()
                .filter_map(|(r, c)| replacement_in_sheet(sheet, r, c, query, with, options))
                .collect();
            if !edits.is_empty() {
                planned_replaced += edits.len();
                commands.push(Command::Sheet(SheetCommand::SetCells { sheet: slide, edits }));
            }
            if options.comments {
                let notes = sheet.comments.clone();
                for note in notes {
                    if let Some((r1, r2, c1, c2)) = sel_bounds
                        && (note.row < r1 || note.row > r2 || note.column < c1 || note.column > c2)
                    {
                        continue;
                    }
                    if let Some(new_text) = replace_text_with_options(&note.text, query, with, options) {
                        planned_replaced += 1;
                        commands.push(Command::Sheet(SheetCommand::SetComment {
                            sheet: slide,
                            row: note.row,
                            column: note.column,
                            comment: Some(ibis_doc_model::SheetComment {
                                text: new_text,
                                runs: Vec::new(),
                                ..note
                            }),
                        }));
                    }
                }
            }
        }

        let committed_replaced = if commands.is_empty() {
            0
        } else {
            match self.document.execute(commands) {
                Ok(_) => planned_replaced,
                Err(err) => {
                    log::warn!("replace all rejected: {err}");
                    self.status = Some(format!("Không thể thay thế: {err}").into());
                    if let Some(p) = self.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                        p.replace_preview_count = None;
                        p.status_note = Some(format!("Không thể thay thế: {err}"));
                    }
                    cx.notify();
                    return 0;
                }
            }
        };
        self.status = Some(crate::shell::i18n::format("_xlsx.replaced-n-occurrence-s", &[("n", &committed_replaced)]).into());
        // Also refresh find all results if panel is open
        if let Some(p) = self.sheet_state_mut().and_then(|s| s.find.as_mut()) {
            p.results.clear();
            p.results_page = 0;
            p.replace_preview_count = None;
        }
        cx.notify();
        committed_replaced
    }

    /// Legacy replace_all_cells.
    pub(crate) fn replace_all_cells(&mut self, query: &str, with: &str, formulas: bool, cx: &mut Context<Self>) -> usize {
        self.replace_all_cells_with_options(query, with, FindOptions { formulas, ..Default::default() }, cx)
    }

    /// Jump to a specific sheet and cell in the workbook.
    pub(crate) fn jump_to_sheet_cell(&mut self, slide: ibis_doc_model::SlideId, row: u32, column: u32, cx: &mut Context<Self>) {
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
        let results = p.results.clone();
        let results_page = p.results_page;
        let replace_preview_count = p.replace_preview_count;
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
                            p.replace_preview_count = None;
                        }
                        cx.notify();
                    })))
                    .child(crate::shell::chrome::checkbox_button("ov-find-sel", "Trong vùng chọn", within_selection, false, cx.listener(move |this, _, _, cx| {
                        if let Some(p) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                            p.within_selection = !within_selection;
                            p.replace_preview_count = None;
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
                            let already_previewed = this
                                .sheet_state()
                                .and_then(|s| s.find.as_ref())
                                .and_then(|f| f.replace_preview_count);
                            if already_previewed.is_none() {
                                let planned = this.preview_replace_all_count(&q, &r, opts);
                                if let Some(f) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                                    if planned == 0 {
                                        f.status_note = Some("Không có ô nào khớp để thay thế · GearEngine".into());
                                    } else {
                                        f.replace_preview_count = Some(planned);
                                        f.status_note = Some(format!(
                                            "Xem trước: sẽ thay thế {planned} ô (1 bước Ctrl+Z). Bấm lại để xác nhận."
                                        ));
                                    }
                                }
                                cx.notify();
                                return;
                            }
                            let replaced = this.replace_all_cells_with_options(&q, &r, opts, cx);
                            if let Some(f) = this.sheet_state_mut().and_then(|s| s.find.as_mut()) {
                                f.replace_preview_count = None;
                                if replaced > 0 {
                                    f.status_note = Some(format!("Đã thay thế thực tế {replaced} ô · GearEngine · 0 token"));
                                } else if f.status_note.is_none() {
                                    f.status_note = Some("0 ô được thay thế · GearEngine".into());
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

