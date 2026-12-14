// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! gearOffice macOS-inspired Welcome / Launcher screen, shown while no file is open:
//! quick-create cards (New Document, New Spreadsheet, New Presentation), Open File action,
//! Light/Dark appearance toggle, and a clean Recent Files list.

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::actions::Open;
use crate::design_system::{ColorScheme, DesignTokens, GearTheme};
use crate::editor::SlideEditor;
use crate::icons::Material;

/// Width of the main document-chooser column, in pixels.
const COLUMN_WIDTH: f32 = 580.0;
/// Height of one row in the recent files list, in pixels.
#[cfg(not(target_family = "wasm"))]
const RECENT_ROW_HEIGHT: f32 = 48.0;
/// Bottom and top outer margin, in pixels.
const BOTTOM_MARGIN: f32 = 24.0;
/// Space between a section header and its content, in pixels.
const TITLE_GAP: f32 = 10.0;
/// Side padding of the main column, in pixels.
const COLUMN_PADDING: f32 = 32.0;
/// Width of the right-hand brand summary card, in pixels.
const REQUEST_WIDTH: f32 = 360.0;
const REQUEST_MIN_WIDTH: f32 = 220.0;
/// Minimum width of the main column beside the summary card, in pixels.
const COLUMN_MIN_WIDTH: f32 = 340.0;
/// Threshold below which the Welcome screen stacks vertically.
pub(crate) const NARROW_WIDTH: f32 = COLUMN_MIN_WIDTH + REQUEST_MIN_WIDTH + 2.0 * COLUMN_PADDING;
/// Default initial width for a standalone Welcome window.
pub(crate) const START_WINDOW_WIDTH: f32 = COLUMN_WIDTH + REQUEST_WIDTH + COLUMN_PADDING;

/// The window's title while no file is open: the app name and version.
pub fn start_title() -> String {
    format!("{} {}", crate::product::NAME, env!("IBIS_VERSION"))
}

fn section_title(key: &str, tokens: &DesignTokens, above: f32, below: f32) -> Div {
    div()
        .mt(px(above))
        .mb(px(below))
        .text_xs()
        .line_height(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tokens.text.secondary)
        .child(crate::i18n::text(key))
}

fn format_icon_name(kind: ibis_formats::Kind) -> &'static str {
    match kind {
        ibis_formats::Kind::Document => "ibis/gear_doc",
        ibis_formats::Kind::Workbook => "ibis/gear_sheet",
        ibis_formats::Kind::Presentation => "ibis/gear_slide",
        ibis_formats::Kind::Pdf => "ibis/gear_doc",
    }
}

fn brand_summary_card(tokens: &DesignTokens) -> Div {
    v_flex()
        .w_full()
        .p(px(18.))
        .gap_2()
        .rounded(px(tokens.radii.lg))
        .bg(tokens.surfaces.elevated)
        .border_1()
        .border_color(tokens.borders.hairline)
        .shadow(GearTheme::card_shadow(tokens.scheme))
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.text.primary)
                .child(crate::i18n::text("gear.workspace.title")),
        )
        .child(
            div()
                .text_sm()
                .text_color(tokens.text.secondary)
                .child(crate::i18n::text("gear.workspace.body")),
        )
        .child(
            div()
                .mt_2()
                .pt_2()
                .border_t_1()
                .border_color(tokens.borders.subtle)
                .text_xs()
                .text_color(tokens.text.tertiary)
                .child(crate::product::COPYRIGHT),
        )
}

impl SlideEditor {
    /// macOS-style Welcome / Document Chooser rendered when no file is open.
    pub(crate) fn render_start_view(&self, narrow: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = GearTheme::current();
        let glass = GearTheme::liquid_glass(tokens.scheme);
        let next_appearance = match tokens.scheme {
            ColorScheme::Light => "dark",
            ColorScheme::Dark => "light",
        };
        let theme_toggle = h_flex()
            .id("start-theme-toggle")
            .px_3()
            .py(px(7.))
            .gap_1p5()
            .items_center()
            .rounded(px(tokens.radii.pill))
            .bg(GearTheme::liquid_glass_pill_gradient(tokens.scheme))
            .border_1()
            .border_color(glass.pill_border)
            .shadow(GearTheme::liquid_glass_pill_shadow(tokens.scheme))
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(tokens.text.primary)
            .cursor_pointer()
            .hover(move |s| s.bg(tokens.surfaces.pill_hover))
            .child(Icon::new(Material("ibis/gear_theme")).size(px(15.)).text_color(tokens.text.secondary))
            .child(match tokens.scheme {
                ColorScheme::Light => crate::i18n::text("settings.appearance.dark"),
                ColorScheme::Dark => crate::i18n::text("settings.appearance.light"),
            })
            .on_click(move |_, _, cx| crate::palette::choose_appearance(next_appearance, cx));

        let open_button = h_flex()
            .id("start-open")
            .px_5()
            .py(px(8.))
            .gap_2()
            .items_center()
            .rounded(px(tokens.radii.pill))
            .bg(tokens.accents.primary)
            .text_color(tokens.text.on_accent)
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .shadow(GearTheme::liquid_glass_pill_shadow(tokens.scheme))
            .cursor_pointer()
            .hover(move |s| s.bg(tokens.accents.primary_hover))
            .child(Icon::new(Material("ibis/gear_folder")).size(px(16.)).text_color(tokens.text.on_accent))
            .child(crate::i18n::text("start.open"))
            .on_click(cx.listener(|this, _, window, cx| this.open_file(&Open, window, cx)));

        let pdf_tile = {
            let accent = GearTheme::format_accent(&tokens, ibis_formats::Kind::Pdf);
            let card_hover = tokens.surfaces.elevated_hover;
            let card_mat = GearTheme::material(crate::design_system::MaterialRole::ElevatedGlass, tokens.scheme, Some(ibis_formats::Kind::Pdf));
            let card_border_style = GearTheme::glass_border_style();
            v_flex()
                .id("start-open-pdf")
                .flex_1()
                .min_w(px(150.))
                .p(px(16.))
                .gap_3()
                .rounded(px(card_mat.radius))
                .bg(card_mat.bg)
                .border_style(card_border_style)
                .border_1()
                .border_color(card_mat.border)
                .shadow(card_mat.shadows)
                .cursor_pointer()
                .hover(move |s| s.bg(card_hover).border_color(accent))
                .on_click(cx.listener(|this, _, window, cx| this.open_pdf_file(window, cx)))
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .size(px(44.))
                                .rounded(px(12.))
                                .bg(GearTheme::format_accent_gradient(tokens.scheme, ibis_formats::Kind::Pdf))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(Icon::new(Material("picture_as_pdf")).size(px(22.)).text_color(tokens.text.on_accent)),
                        )
                        .child(
                            div()
                                .px_2()
                                .py(px(1.))
                                .rounded(px(tokens.radii.pill))
                                .bg(tokens.surfaces.pill_bg)
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(tokens.text.secondary)
                                .child(".pdf"),
                        ),
                )
                .child(
                    v_flex()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tokens.text.primary)
                                .child("PDF Studio"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(tokens.text.secondary)
                                .child("Xem & chỉnh sửa PDF"),
                        ),
                )
                .into_any_element()
        };

        let settings_button = h_flex()
            .id("start-settings")
            .px_3()
            .py(px(7.))
            .gap_1p5()
            .items_center()
            .rounded(px(tokens.radii.pill))
            .bg(GearTheme::liquid_glass_pill_gradient(tokens.scheme))
            .border_1()
            .border_color(glass.pill_border)
            .shadow(GearTheme::liquid_glass_pill_shadow(tokens.scheme))
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(tokens.text.primary)
            .cursor_pointer()
            .hover(move |s| s.bg(tokens.surfaces.pill_hover))
            .child(Icon::new(Material("settings")).size(px(15.)).text_color(tokens.text.secondary))
            .child(crate::i18n::text("tools.settings"))
            .on_click(|_, _, cx| crate::settings_dialog::open(cx));

        let mut tiles: Vec<AnyElement> = crate::format::creatable_infos()
            .into_iter()
            .map(|(kind, info)| self.new_file_tile(kind, info.extension, &tokens, cx))
            .collect();
        tiles.push(pdf_tile);
        let launcher_strip = if narrow {
            let row2 = if tiles.len() > 2 { tiles.split_off(2) } else { Vec::new() };
            v_flex()
                .w_full()
                .gap_3()
                .child(h_flex().w_full().gap_3().children(tiles))
                .when(!row2.is_empty(), |d| d.child(h_flex().w_full().gap_3().children(row2)))
                .into_any_element()
        } else {
            h_flex().w_full().gap_3().children(tiles).into_any_element()
        };

        let hero_mat = GearTheme::material(crate::design_system::MaterialRole::ElevatedGlass, tokens.scheme, None);
        let hero_border_style = GearTheme::glass_border_style();

        // Liquid Glass 2.0 Studio Composition:
        // 1. Floating Glass Brand & Command Header
        // 2. Horizontal 4-App Premium Module Launcher Strip
        // 3. Full-Width Elevated Glass Recent Documents Panel
        div()
            .id("start-view")
            .key_context(crate::editor::WORKSPACE_CONTEXT)
            .track_focus(&self.focus_handle)
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(GearTheme::workspace_gradient(tokens.scheme))
            .text_color(tokens.text.primary)
            .flex()
            .flex_col()
            .when(narrow, |d| d.overflow_y_scroll())
            .when(!narrow, |d| d.overflow_hidden())
            .px(px(28.))
            .pt(px(14.))
            .pb(px(18.))
            .gap(px(18.))
            .child(
                // 1. Top Floating Glass Command Header
                h_flex()
                    .w_full()
                    .flex_none()
                    .px(px(20.))
                    .py(px(14.))
                    .gap_4()
                    .items_center()
                    .justify_between()
                    .rounded(px(18.))
                    .bg(hero_mat.bg)
                    .border_style(hero_border_style)
                    .border_1()
                    .border_color(hero_mat.border)
                    .shadow(hero_mat.shadows)
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap_4()
                            .child(div().flex_none().child(crate::chrome::brand_logo("start-app-logo", 148.0 / crate::chrome::LOGO_ASPECT, true)))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(px(3.))
                                    .child(Self::version_line(&tokens))
                                    .child(
                                        div()
                                            .w_full()
                                            .text_xs()
                                            .text_color(tokens.text.secondary)
                                            .truncate()
                                            .child(crate::i18n::text("gear.workspace.body")),
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .flex_none()
                            .items_center()
                            .gap_2()
                            .children(Self::update_button(&tokens))
                            .child(open_button)
                            .child(settings_button)
                            .child(theme_toggle),
                    ),
            )
            .child(
                // 2. Four-App Premium Module Launcher Strip
                v_flex()
                    .w_full()
                    .flex_none()
                    .gap(px(8.))
                    .child(section_title("start.new", &tokens, 0.0, 0.0))
                    .child(launcher_strip)
                    .when_some(self.status.clone(), |d, status| {
                        d.child(div().mt_1().text_sm().text_color(tokens.text.secondary).child(status))
                    }),
            )
            .child(
                // 3. Elevated Glass Recent Documents Workspace
                v_flex()
                    .w_full()
                    .when(!narrow, |d| d.flex_1().min_h_0())
                    .when(narrow, |d| d.flex_none().min_h(px(260.)))
                    .map(|d| self.recent_files_list(d, &tokens, cx)),
            )
    }

    fn version_line(tokens: &DesignTokens) -> impl IntoElement {
        h_flex()
            .id("start-version")
            .flex_none()
            .items_center()
            .gap_2()
            .child(
                div()
                    .px_2()
                    .py(px(2.))
                    .rounded(px(tokens.radii.pill))
                    .bg(tokens.surfaces.pill_bg)
                    .border_1()
                    .border_color(tokens.borders.hairline)
                    .text_xs()
                    .text_color(tokens.text.secondary)
                    .child(crate::i18n::format("start.version", &[("version", &env!("IBIS_VERSION"))])),
            )
    }

    #[cfg(not(target_family = "wasm"))]
    fn update_button(tokens: &DesignTokens) -> Option<impl IntoElement> {
        crate::update::available_version()?;
        Some(
            div().w_full().flex().justify_end().child(
                div()
                    .id("start-update")
                    .px_4()
                    .py_1()
                    .rounded(px(tokens.radii.pill))
                    .border_1()
                    .border_color(tokens.accents.primary)
                    .bg(tokens.surfaces.elevated)
                    .text_color(tokens.accents.primary)
                    .text_sm()
                    .cursor_pointer()
                    .child(crate::i18n::text("start.update"))
                    .on_click(|_, _, cx| crate::update::offer_again(cx)),
            ),
        )
    }

    #[cfg(target_family = "wasm")]
    fn update_button(_tokens: &DesignTokens) -> Option<Div> {
        None
    }

    /// Quick-create macOS card for New Document, New Spreadsheet, or New Presentation.
    fn new_file_tile(&self, kind: ibis_formats::Kind, label: &'static str, tokens: &DesignTokens, cx: &mut Context<Self>) -> AnyElement {
        let title = match kind {
            ibis_formats::Kind::Document => "file.new.document",
            ibis_formats::Kind::Workbook => "file.new.workbook",
            _ => "file.new.presentation",
        };
        let accent = GearTheme::format_accent(tokens, kind);
        let icon_badge = div()
            .w(px(44.))
            .h(px(44.))
            .rounded(px(12.))
            .bg(GearTheme::format_accent_gradient(tokens.scheme, kind))
            .flex()
            .items_center()
            .justify_center()
            .child(Icon::new(Material(format_icon_name(kind))).size(px(22.)).text_color(tokens.text.on_accent));
        let ext_pill = div()
            .px_2()
            .py(px(1.))
            .rounded(px(tokens.radii.pill))
            .bg(tokens.surfaces.pill_bg)
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(tokens.text.secondary)
            .child(format!(".{label}"));

        let hover_bg = tokens.surfaces.elevated_hover;
        let card_mat = GearTheme::material(crate::design_system::MaterialRole::ElevatedGlass, tokens.scheme, Some(kind));
        let card_border_style = GearTheme::glass_border_style();

        let subtitle = match kind {
            ibis_formats::Kind::Document => "Soạn thảo văn bản",
            ibis_formats::Kind::Workbook => "Bảng tính & phân tích",
            ibis_formats::Kind::Presentation => "Thiết kế trình chiếu",
            ibis_formats::Kind::Pdf => "Xem & chỉnh sửa PDF",
        };
        v_flex()
            .id(SharedString::from(format!("start-new-{label}")))
            .flex_1()
            .min_w(px(150.))
            .p(px(tokens.spacing.card_padding))
            .gap_3()
            .rounded(px(card_mat.radius))
            .bg(card_mat.bg)
            .border_style(card_border_style)
            .border_1()
            .border_color(card_mat.border)
            .shadow(card_mat.shadows)
            .cursor_pointer()
            .hover(move |s| s.bg(hover_bg).border_color(accent))
            .child(h_flex().items_center().justify_between().child(icon_badge).child(ext_pill))
            .child(
                v_flex()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.text.primary)
                            .child(crate::i18n::text(title)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(tokens.text.secondary)
                            .child(subtitle),
                    ),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.new_file(kind, window, cx)))
            .into_any_element()
    }

    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn recent_file_actions(&self, path: std::path::PathBuf) -> Vec<crate::chrome::MenuEntry> {
        vec![
            crate::chrome::MenuItem::tr("start.recent.remove")
                .icon("delete")
                .on(move |e, _, cx| {
                    e.recent_files = crate::recent_files::remove(&path);
                    crate::app::set_app_menus(cx);
                    cx.notify();
                })
                .into(),
        ]
    }

    /// Look up, once and off the UI thread, which files in the recent list exist on disk.
    #[cfg(not(target_family = "wasm"))]
    fn check_recent_exists(&self, cx: &mut Context<Self>) {
        if self.recent_checking.get() {
            return;
        }
        let unknown: Vec<std::path::PathBuf> = self
            .recent_files
            .iter()
            .filter(|p| !self.recent_exists.contains_key(*p))
            .cloned()
            .collect();
        if unknown.is_empty() {
            return;
        }
        self.recent_checking.set(true);
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move {
                    unknown
                        .into_iter()
                        .map(|p| {
                            let e = p.is_file();
                            (p, e)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            this.update(cx, |this, cx| {
                this.recent_checking.set(false);
                this.recent_exists.extend(found);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Clean macOS recent files card with format badges and hairline dividers.
    #[cfg(not(target_family = "wasm"))]
    fn recent_files_list(&self, column: Div, tokens: &DesignTokens, cx: &mut Context<Self>) -> Div {
        let foreground = tokens.text.primary;
        let muted = tokens.text.secondary;
        let border = tokens.borders.subtle;
        let hover = if tokens.scheme == ColorScheme::Dark {
            hsla(0.0, 0.0, 1.0, 0.10)
        } else {
            hsla(214.0 / 360.0, 0.50, 0.50, 0.09)
        };
        let background = tokens.surfaces.elevated;
        self.check_recent_exists(cx);

        let rows: Vec<AnyElement> = self
            .recent_files
            .iter()
            .enumerate()
            .map(|(index, path)| {
                let name: SharedString = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string_lossy().into_owned())
                    .into();
                let dir: SharedString = path
                    .parent()
                    .map(|d| d.to_string_lossy().into_owned())
                    .unwrap_or_default()
                    .into();
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
                let kind = ibis_formats::Kind::from_extension(ext).unwrap_or(ibis_formats::Kind::Document);
                let dot_color = GearTheme::format_accent(tokens, kind);
                let exists = self.recent_exists.get(path).copied().unwrap_or(true);
                let path = path.clone();
                let entries = self.recent_file_actions(path.clone());
                let context_entries = entries.clone();
                div()
                    .id(("recent-file", index))
                    .flex_shrink_0()
                    .h(px(RECENT_ROW_HEIGHT))
                    .px_3()
                    .rounded(px(10.))
                    .flex()
                    .group("row-actions")
                    .items_center()
                    .gap_3()
                    .border_b_1()
                    .border_color(border)
                    .text_color(if exists { foreground } else { muted })
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |e, event: &MouseDownEvent, w, cx| {
                            cx.stop_propagation();
                            e.open_hyperlink_context(event.position, context_entries.clone(), w, cx);
                        }),
                    )
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .on_click(cx.listener(move |this, _, window, cx| this.open_path_or_raise(path.clone(), window, cx)))
                    .child(div().w(px(8.)).h(px(8.)).rounded_full().flex_none().bg(dot_color))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(name))
                            .child(div().text_xs().text_color(muted).truncate().child(dir)),
                    )
                    .child(crate::chrome::hover_row_actions(index, entries, &cx.weak_entity()))
                    .into_any_element()
            })
            .collect();
        let empty = rows.is_empty();
        let count = rows.len();
        let panel_mat = GearTheme::material(crate::design_system::MaterialRole::ElevatedGlass, tokens.scheme, None);
        let panel_border_style = GearTheme::glass_border_style();
        let _ = background;
        column
            .gap(px(8.))
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(section_title("start.recent", tokens, 0.0, 0.0))
                    .when(count > 0, |d| {
                        d.child(
                            div()
                                .px(px(7.))
                                .py(px(1.))
                                .rounded_full()
                                .bg(tokens.surfaces.pill_bg)
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(tokens.text.secondary)
                                .child(format!("{count}")),
                        )
                    }),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .border_style(panel_border_style)
                    .border_1()
                    .border_color(panel_mat.border)
                    .rounded(px(18.))
                    .bg(panel_mat.bg)
                    .shadow(panel_mat.shadows)
                    .overflow_hidden()
                    .child(
                        div()
                            .id("recent-files-scroll")
                            .size_full()
                            .p(px(6.))
                            .gap(px(2.))
                            .flex()
                            .flex_col()
                            .overflow_y_scroll()
                            .track_scroll(&self.recent_scroll)
                            .when(empty, |d| {
                                d.child(
                                    div()
                                        .h(px(RECENT_ROW_HEIGHT))
                                        .px_4()
                                        .flex()
                                        .items_center()
                                        .text_sm()
                                        .text_color(muted)
                                        .child(crate::i18n::text("start.recent-none")),
                                )
                            })
                            .children(rows),
                    )
                    .vertical_scrollbar(&self.recent_scroll),
            )
    }

    /// The browser gives no file paths to reopen, so the web build has no history.
    #[cfg(target_family = "wasm")]
    fn recent_files_list(&self, column: Div, _: &DesignTokens, _: &mut Context<Self>) -> Div {
        column
    }
}
