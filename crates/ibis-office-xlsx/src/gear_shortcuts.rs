//! # GearShortcuts 1.0 — Real Microsoft Excel Command Dispatcher for `ibis-office-xlsx`
//!
//! Routes all P0/P1 sequential Alt KeyTips (`Alt H O I`, `Alt H W`, `Alt H M C`, `Alt A S A`,
//! `Alt W F F`, etc.) and Excel Windows direct shortcuts (`Ctrl+1`, `Ctrl+5`, `Ctrl+Shift+1..7`,
//! `Ctrl+E`, `Ctrl+T`, `Ctrl+Shift+L`, `Ctrl+Space`, `Shift+Space`, `Ctrl+9/0`, `Ctrl+Shift+9/0`,
//! `Alt+=`, `Shift+F11`, `F9`) directly to real `ibis-office-xlsx` engine commands with full
//! Undo/Redo, dirty tracking, and native XLSX Save Fidelity.

use gpui_kit::{Context, Focusable as _, Keystroke, Window};
use ibis_doc_model::sheet_command::Axis;
use ibis_doc_model::{CellAlign, CellVerticalAlign, StyleChange};

use crate::autosum::AutosumCrate;
use crate::cell_edit::{CellEditExt, CellEditExtCrate};
use crate::clipboard::{Clipboard, Clipboard2Crate, PasteSpecial};
use crate::custom_format::{CustomFormat, CustomFormatCrate, FormatTab};
use crate::dedupe_edit::DedupeEdit;
use crate::filter::FilterCrate;
use crate::flash_fill::FlashFillCrate;
use crate::headers::HeadersCrate;
use crate::row_col_size::RowColSize;
use crate::shell::editor::SlideEditor;
use crate::table_edit::XlsxTableEditCrate;
use crate::text_columns::TextColumns;
use crate::toolbar::{Toolbar, ToolbarCrate, ToolbarSuper};
use crate::{Xlsx, Xlsx2};

#[ibis_office_macros::editor_ext(GearShortcutsXlsx)]
impl SlideEditor {
    /// Executes a GearShortcuts 1.0 `command_id` on the active Excel worksheet using real engine commands.
    pub(crate) fn execute_excel_gear_shortcut(
        &mut self,
        command_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Ensure any in-progress inline cell edit is committed before applying formatting/layout commands!
        self.commit_cell_edit(cx);

        match command_id {
            // --- P0: ĐỊNH DẠNG VÀ BỐ CỤC ---
            "xlsx.autofit_col" => {
                self.fit_selected(Axis::Columns, window, cx);
                true
            }
            "xlsx.autofit_row" => {
                self.fit_selected(Axis::Rows, window, cx);
                true
            }
            "xlsx.col_width_dialog" => {
                self.open_column_width_panel(window, cx);
                true
            }
            "xlsx.row_height_dialog" => {
                self.open_row_height_panel(window, cx);
                true
            }
            "xlsx.rename_sheet" => {
                self.begin_sheet_rename(self.current_slide, window, cx);
                true
            }
            "xlsx.wrap_text" => {
                let currently_wrapped = self.active_cell_style().is_some_and(|s| s.wrap);
                self.format_cells(StyleChange::WrapText(!currently_wrapped), cx);
                true
            }
            "xlsx.merge_center" => {
                self.merge_cells(true, cx);
                true
            }
            "xlsx.unmerge" => {
                self.unmerge_cells(cx);
                true
            }
            "xlsx.align_left" => {
                self.format_cells(StyleChange::HorizontalAlignment(CellAlign::Left), cx);
                true
            }
            "xlsx.align_center" => {
                self.format_cells(StyleChange::HorizontalAlignment(CellAlign::Center), cx);
                true
            }
            "xlsx.align_right" => {
                self.format_cells(StyleChange::HorizontalAlignment(CellAlign::Right), cx);
                true
            }
            "xlsx.align_top" => {
                self.format_cells(StyleChange::VerticalAlignment(CellVerticalAlign::Top), cx);
                true
            }
            "xlsx.align_middle" => {
                self.format_cells(StyleChange::VerticalAlignment(CellVerticalAlign::Center), cx);
                true
            }
            "xlsx.align_bottom" => {
                self.format_cells(StyleChange::VerticalAlignment(CellVerticalAlign::Bottom), cx);
                true
            }
            "xlsx.fill_color" => {
                self.open_cell_format(FormatTab::Fill, window, cx);
                true
            }
            "xlsx.font_color" => {
                self.open_cell_format(FormatTab::Font, window, cx);
                true
            }
            "xlsx.border_all" => {
                self.set_borders("all", cx);
                true
            }
            "xlsx.border_none" => {
                self.set_borders("none", cx);
                true
            }
            "xlsx.border_outside" => {
                self.set_borders("outline", cx);
                true
            }

            // --- P0: CHỈNH SỬA DỮ LIỆU ---
            "xlsx.insert_row" => {
                self.insert_lines(Axis::Rows, false, cx);
                true
            }
            "xlsx.insert_col" => {
                self.insert_lines(Axis::Columns, false, cx);
                true
            }
            "xlsx.delete_row" => {
                self.delete_lines(Axis::Rows, cx);
                true
            }
            "xlsx.delete_col" => {
                self.delete_lines(Axis::Columns, cx);
                true
            }
            "xlsx.clear_all" => {
                self.clear_all_cells(cx);
                true
            }
            "xlsx.clear_formats" => {
                self.clear_cell_formats(cx);
                true
            }
            "xlsx.clear_contents" => {
                self.clear_selected_cells(cx);
                true
            }
            "xlsx.paste_values" => {
                self.paste_special(PasteSpecial::Values, cx);
                true
            }
            "xlsx.paste_formats" => {
                self.paste_special(PasteSpecial::Formats, cx);
                true
            }
            "xlsx.paste_formulas" => {
                self.paste_special(PasteSpecial::Formulas, cx);
                true
            }

            // --- P1: DỮ LIỆU VÀ HIỂN THỊ ---
            "xlsx.sort_asc" => {
                self.sort_by_selected_column(true, cx);
                true
            }
            "xlsx.sort_desc" => {
                self.sort_by_selected_column(false, cx);
                true
            }
            "xlsx.toggle_filter" => {
                self.toggle_auto_filter(cx);
                true
            }
            "xlsx.remove_duplicates" => {
                self.open_dedupe_panel(window, cx);
                true
            }
            "xlsx.text_to_columns" => {
                self.open_text_columns_panel(window, cx);
                true
            }
            "xlsx.freeze_panes" => {
                self.toggle_freeze(cx);
                true
            }
            "xlsx.freeze_top_row" => {
                self.freeze_top_row(cx);
                true
            }
            "xlsx.freeze_first_col" => {
                self.freeze_first_column(cx);
                true
            }

            // --- DIRECT SHORTCUTS ---
            "xlsx.format_cells" => {
                self.open_custom_format(window, cx);
                true
            }
            "xlsx.strikethrough" => {
                let struck = self.active_cell_style().is_some_and(|s| s.strike);
                self.format_cells(StyleChange::Strikethrough(!struck), cx);
                true
            }
            "xlsx.fmt_number" => {
                self.format_cells(StyleChange::NumberFormat("#,##0.00".into()), cx);
                true
            }
            "xlsx.fmt_time" => {
                self.format_cells(StyleChange::NumberFormat("h:mm AM/PM".into()), cx);
                true
            }
            "xlsx.fmt_date" => {
                self.format_cells(StyleChange::NumberFormat("dd/mm/yyyy".into()), cx);
                true
            }
            "xlsx.fmt_currency" => {
                self.format_cells(StyleChange::NumberFormat("#,##0 \"₫\"".into()), cx);
                true
            }
            "xlsx.fmt_percent" => {
                self.format_cells(StyleChange::NumberFormat("0%".into()), cx);
                true
            }
            "xlsx.fmt_scientific" => {
                self.format_cells(StyleChange::NumberFormat("0.00E+00".into()), cx);
                true
            }
            "xlsx.flash_fill" => {
                self.flash_fill_column(cx);
                true
            }
            "xlsx.create_table" => {
                self.open_table_dialog(window, cx);
                true
            }
            "xlsx.autosum" => self.apply_autosum_shortcut(cx),
            "xlsx.recalc" => {
                self.recalculate_active_workbook(cx);
                true
            }
            "xlsx.new_sheet" => {
                self.insert_sheet(window, cx);
                true
            }
            _ => false,
        }
    }

    /// Handles Excel Windows direct keyboard shortcuts inside `XlsxDocument::format_key()`
    /// (suppressed automatically when typing in GearAI, dialogs, or active cell editing).
    pub(crate) fn handle_excel_direct_key(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Suppress direct grid shortcuts while typing in GearAI, dialogs, search, or inline cell edit
        if self.wb().cell_edit.is_some()
            || self.dialog_is_modal()
            || self.editing.is_some()
            || self.ai.as_ref().is_some_and(|ai| {
                ai.visible
                    && (ai.input.read(cx).focus_handle(cx).is_focused(window)
                        || ai.access_key_input.read(cx).focus_handle(cx).is_focused(window))
            })
        {
            return false;
        }

        let m = &keystroke.modifiers;
        let ctrl = m.control || m.platform;
        let key = keystroke.key.as_str();

        // Direct Delete / Backspace in Excel:
        // - When cells are selected (including after Ctrl+A): clear selected cell contents.
        // - When an object (picture, shape, chart, text box, SmartArt) is selected: delete the object
        //   (matches right-click → Delete, which previously failed because SHEET_CONTEXT intercepted
        //   Delete/Backspace as CellDelete/CellBackspace and never dispatched DeleteSelection).
        if !ctrl && !m.alt && !m.shift && matches!(key, "delete" | "backspace") {
            if self.cells_take_typing(window, cx) {
                self.cell_delete(key == "delete", cx);
                return true;
            }
            if self.selection.is_some() && self.editing.is_none() {
                self.delete_selection(&crate::shell::actions::DeleteSelection, window, cx);
                return true;
            }
        }

        // Ctrl+Shift+... shortcuts
        if ctrl && m.shift && !m.alt {
            match key {
                "1" | "!" => return self.execute_excel_gear_shortcut("xlsx.fmt_number", window, cx),
                "2" | "@" => return self.execute_excel_gear_shortcut("xlsx.fmt_time", window, cx),
                "3" | "#" => return self.execute_excel_gear_shortcut("xlsx.fmt_date", window, cx),
                "4" | "$" => return self.execute_excel_gear_shortcut("xlsx.fmt_currency", window, cx),
                "5" | "%" => return self.execute_excel_gear_shortcut("xlsx.fmt_percent", window, cx),
                "6" | "^" => return self.execute_excel_gear_shortcut("xlsx.fmt_scientific", window, cx),
                "7" | "&" => return self.execute_excel_gear_shortcut("xlsx.border_outside", window, cx),
                "l" | "L" => return self.execute_excel_gear_shortcut("xlsx.toggle_filter", window, cx),
                "9" | "(" => {
                    self.hide_lines(Axis::Rows, false, cx);
                    return true;
                }
                "0" | ")" => {
                    self.hide_lines(Axis::Columns, false, cx);
                    return true;
                }
                _ => {}
            }
        }

        // Ctrl+... shortcuts (without Shift/Alt)
        if ctrl && !m.shift && !m.alt {
            match key {
                "1" => return self.execute_excel_gear_shortcut("xlsx.format_cells", window, cx),
                "5" => return self.execute_excel_gear_shortcut("xlsx.strikethrough", window, cx),
                "e" | "E" => return self.execute_excel_gear_shortcut("xlsx.flash_fill", window, cx),
                "t" | "T" => return self.execute_excel_gear_shortcut("xlsx.create_table", window, cx),
                "space" => {
                    self.select_selection_lines(Axis::Columns, cx);
                    return true;
                }
                "9" => {
                    self.hide_lines(Axis::Rows, true, cx);
                    return true;
                }
                "0" => {
                    self.hide_lines(Axis::Columns, true, cx);
                    return true;
                }
                _ => {}
            }
        }

        // Shift+... shortcuts (without Ctrl/Alt)
        if m.shift && !ctrl && !m.alt {
            match key {
                "space" => {
                    self.select_selection_lines(Axis::Rows, cx);
                    return true;
                }
                "f11" => return self.execute_excel_gear_shortcut("xlsx.new_sheet", window, cx),
                _ => {}
            }
        }

        // Alt+= -> AutoSum
        if m.alt && !ctrl && !m.shift && (key == "=" || key == "+") {
            return self.execute_excel_gear_shortcut("xlsx.autosum", window, cx);
        }

        // Plain F9 -> Recalculate workbook
        if !ctrl && !m.shift && !m.alt && key == "f9" {
            return self.execute_excel_gear_shortcut("xlsx.recalc", window, cx);
        }

        false
    }

    fn active_cell_style(&self) -> Option<ibis_doc_model::CellStyle> {
        let ((col, row), (_, sheet)) = (self.current_cell()?, self.current_sheet()?);
        let style_idx = sheet.cell(row, col).map_or(0, |c| c.style);
        sheet.styles.get(style_idx as usize).cloned()
    }

    /// Real `Alt+=` AutoSum using `ibis-office-xlsx`'s native `auto_function("SUM", cx)` engine.
    fn apply_autosum_shortcut(&mut self, cx: &mut Context<Self>) -> bool {
        if self.current_sheet().is_none() {
            return false;
        }
        self.auto_function("SUM", cx);
        true
    }

    /// Real `F9` workbook recalculation: triggers native session recalculation + UI model refresh.
    fn recalculate_active_workbook(&mut self, cx: &mut Context<Self>) {
        #[cfg(not(target_family = "wasm"))]
        {
            if let Some(session) = self.native_session.as_ref() {
                let _ = crate::shell::native_sheet::sync_and_recalc_native_session(
                    session,
                    self.document.presentation(),
                );
            }
        }
        cx.notify();
    }
}
