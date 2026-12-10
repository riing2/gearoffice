// Modified by ibis inc. (2026-11-25, K0070): Esc in a submenu closes the submenu only (Windows and Linux menus: those with access keys).
// Modified by ibis inc. (2026-11-09): access keys (a letter key runs or opens the item that has it; the submenu's letter is underlined).
// Modified by ibis inc. (2026-11-04): a press outside that closes the menu is reported to popup_guard.
// Modified by ibis inc. (2026-11-03): PopupMenuItem::element_with_selection tells an element item whether it is selected.
// Modified by ibis inc. (2026-10-28): allow interactive palette sections without row hover backgrounds.
// Modified by ibis inc. (2026-10-26): measure child menus, avoid parent overlap, and require explicit opening when neither side fits.
use crate::ThemeStyled as _;
use crate::actions::{Cancel, Confirm, SelectDown, SelectUp};
use crate::actions::{SelectLeft, SelectRight};
use crate::menu::menu_item::MenuItemElement;
use crate::scroll::ScrollableElement;
use crate::{ActiveTheme, ElementExt, Icon, IconName, Sizable as _, h_flex, v_flex};
use crate::{Side, Size, kbd::Kbd};
use gpui::{
    Action, Anchor, AnyElement, App, AppContext, Bounds, Context, DismissEvent, Edges, Entity,
    EventEmitter, FocusHandle, Focusable, InteractiveElement, IntoElement, KeyBinding,
    ParentElement, Pixels, Render, Role, ScrollHandle, SharedString, StatefulInteractiveElement,
    Styled, WeakEntity, Window, anchored, deferred, div, prelude::FluentBuilder, px,
};
use gpui::{ClickEvent, Half, MouseDownEvent, OwnedMenuItem, Point, Subscription};
use gpui_base::TestSupportExt as _;
use gpui::AnimationExt as _;

use super::submenu_placement::{SubmenuPlacement, place_submenu};
use std::{cell::Cell, rc::Rc};

const SUBMENU_EDGE_MARGIN: f32 = 4.;
const SUBMENU_GAP: f32 = 4.;

const CONTEXT: &str = "PopupMenu";

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", Confirm { secondary: false }, Some(CONTEXT)),
        KeyBinding::new("escape", Cancel, Some(CONTEXT)),
        KeyBinding::new("up", SelectUp, Some(CONTEXT)),
        KeyBinding::new("down", SelectDown, Some(CONTEXT)),
        KeyBinding::new("left", SelectLeft, Some(CONTEXT)),
        KeyBinding::new("right", SelectRight, Some(CONTEXT)),
    ]);
}

/// An menu item in a popup menu.
pub enum PopupMenuItem {
    /// A menu separator item.
    Separator,
    /// A non-interactive label item.
    Label(SharedString),
    /// A standard menu item.
    Item {
        icon: Option<Icon>,
        label: SharedString,
        disabled: bool,
        checked: bool,
        is_link: bool,
        action: Option<Box<dyn Action>>,
        // For link item
        handler: Option<Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
    },
    /// A menu item with custom element render.
    ElementItem {
        hoverable: bool,
        icon: Option<Icon>,
        disabled: bool,
        checked: bool,
        action: Option<Box<dyn Action>>,
        /// Draws the item; the first argument is whether the item is the selected one (keyboard or pointer).
        render: Box<dyn Fn(bool, &mut Window, &mut App) -> AnyElement + 'static>,
        handler: Option<Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
        /// Called first with `true` for the right arrow and `false` for the left one while the item is selected;
        /// returns whether it took the key (a row of several choices moves between them).
        on_horizontal_key: Option<Rc<dyn Fn(bool, &mut Window, &mut App) -> bool>>,
    },
    /// A submenu item that opens another popup menu.
    Submenu {
        icon: Option<Icon>,
        label: SharedString,
        disabled: bool,
        menu: Entity<PopupMenu>,
    },
}

impl FluentBuilder for PopupMenuItem {}
impl PopupMenuItem {
    /// Create a new menu item with the given label.
    #[inline]
    pub fn new(label: impl Into<SharedString>) -> Self {
        PopupMenuItem::Item {
            icon: None,
            label: label.into(),
            disabled: false,
            checked: false,
            action: None,
            is_link: false,
            handler: None,
        }
    }

    /// Create a new menu item with custom element render.
    #[inline]
    pub fn element<F, E>(builder: F) -> Self
    where
        F: Fn(&mut Window, &mut App) -> E + 'static,
        E: IntoElement,
    {
        PopupMenuItem::ElementItem {
            hoverable: true,
            icon: None,
            disabled: false,
            checked: false,
            action: None,
            render: Box::new(move |_, window, cx| builder(window, cx).into_any_element()),
            handler: None,
            on_horizontal_key: None,
        }
    }

    /// Create a new menu item with custom element render that is told whether the item is the selected one
    /// (modified by ibis inc., 2026-11-03: a row of several choices draws the one the arrow keys are on).
    #[inline]
    pub fn element_with_selection<F, E>(builder: F) -> Self
    where
        F: Fn(bool, &mut Window, &mut App) -> E + 'static,
        E: IntoElement,
    {
        PopupMenuItem::ElementItem {
            hoverable: true,
            icon: None,
            disabled: false,
            checked: false,
            action: None,
            render: Box::new(move |selected, window, cx| builder(selected, window, cx).into_any_element()),
            handler: None,
            on_horizontal_key: None,
        }
    }

    /// Let an element item take the left and right arrow keys while it is selected (modified by ibis inc.,
    /// 2026-11-03). The handler gets `true` for the right arrow; returning `false` leaves the key to the menu.
    pub fn on_horizontal_key<F>(mut self, handler: F) -> Self
    where
        F: Fn(bool, &mut Window, &mut App) -> bool + 'static,
    {
        if let Self::ElementItem { on_horizontal_key, .. } = &mut self {
            *on_horizontal_key = Some(Rc::new(handler));
        }
        self
    }

    /// Disable the row hover background while preserving custom child controls.
    pub fn hoverable(mut self, value: bool) -> Self {
        if let Self::ElementItem { hoverable, .. } = &mut self { *hoverable = value; }
        self
    }

    /// Create a new submenu item that opens another popup menu.
    #[inline]
    pub fn submenu(label: impl Into<SharedString>, menu: Entity<PopupMenu>) -> Self {
        PopupMenuItem::Submenu {
            icon: None,
            label: label.into(),
            disabled: false,
            menu,
        }
    }

    /// Create a separator menu item.
    #[inline]
    pub fn separator() -> Self {
        PopupMenuItem::Separator
    }

    /// Creates a label menu item.
    #[inline]
    pub fn label(label: impl Into<SharedString>) -> Self {
        PopupMenuItem::Label(label.into())
    }

    /// Set the icon for the menu item.
    ///
    /// Only works for [`PopupMenuItem::Item`], [`PopupMenuItem::ElementItem`] and [`PopupMenuItem::Submenu`].
    pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
        match &mut self {
            PopupMenuItem::Item { icon: i, .. } => {
                *i = Some(icon.into());
            }
            PopupMenuItem::ElementItem { icon: i, .. } => {
                *i = Some(icon.into());
            }
            PopupMenuItem::Submenu { icon: i, .. } => {
                *i = Some(icon.into());
            }
            _ => {}
        }
        self
    }

    /// Set the action for the menu item.
    ///
    /// Only works for [`PopupMenuItem::Item`] and [`PopupMenuItem::ElementItem`].
    pub fn action(mut self, action: Box<dyn Action>) -> Self {
        match &mut self {
            PopupMenuItem::Item { action: a, .. } => {
                *a = Some(action);
            }
            PopupMenuItem::ElementItem { action: a, .. } => {
                *a = Some(action);
            }
            _ => {}
        }
        self
    }

    /// Set the disabled state for the menu item.
    ///
    /// Only works for [`PopupMenuItem::Item`], [`PopupMenuItem::ElementItem`] and [`PopupMenuItem::Submenu`].
    pub fn disabled(mut self, disabled: bool) -> Self {
        match &mut self {
            PopupMenuItem::Item { disabled: d, .. } => {
                *d = disabled;
            }
            PopupMenuItem::ElementItem { disabled: d, .. } => {
                *d = disabled;
            }
            PopupMenuItem::Submenu { disabled: d, .. } => {
                *d = disabled;
            }
            _ => {}
        }
        self
    }

    /// Set checked state for the menu item.
    ///
    /// NOTE: If `check_side` is [`Side::Left`], the icon will replace with a check icon.
    pub fn checked(mut self, checked: bool) -> Self {
        match &mut self {
            PopupMenuItem::Item { checked: c, .. } => {
                *c = checked;
            }
            PopupMenuItem::ElementItem { checked: c, .. } => {
                *c = checked;
            }
            _ => {}
        }
        self
    }

    /// Add a click handler for the menu item.
    ///
    /// Only works for [`PopupMenuItem::Item`] and [`PopupMenuItem::ElementItem`].
    pub fn on_click<F>(mut self, handler: F) -> Self
    where
        F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    {
        match &mut self {
            PopupMenuItem::Item { handler: h, .. } => {
                *h = Some(Rc::new(handler));
            }
            PopupMenuItem::ElementItem { handler: h, .. } => {
                *h = Some(Rc::new(handler));
            }
            _ => {}
        }
        self
    }

    /// Create a link menu item.
    #[inline]
    pub fn link(label: impl Into<SharedString>, href: impl Into<String>) -> Self {
        let href = href.into();
        PopupMenuItem::Item {
            icon: None,
            label: label.into(),
            disabled: false,
            checked: false,
            action: None,
            is_link: true,
            handler: Some(Rc::new(move |_, _, cx| cx.open_url(&href))),
        }
    }

    #[inline]
    fn is_clickable(&self) -> bool {
        !matches!(self, PopupMenuItem::Separator)
            && matches!(
                self,
                PopupMenuItem::Item {
                    disabled: false,
                    ..
                } | PopupMenuItem::ElementItem {
                    disabled: false,
                    ..
                } | PopupMenuItem::Submenu {
                    disabled: false,
                    ..
                }
            )
    }

    #[inline]
    fn is_separator(&self) -> bool {
        matches!(self, PopupMenuItem::Separator)
    }

    fn has_left_icon(&self, check_side: Side) -> bool {
        match self {
            PopupMenuItem::Item { icon, checked, .. } => {
                icon.is_some() || (check_side.is_left() && *checked)
            }
            PopupMenuItem::ElementItem { icon, checked, .. } => {
                icon.is_some() || (check_side.is_left() && *checked)
            }
            PopupMenuItem::Submenu { icon, .. } => icon.is_some(),
            _ => false,
        }
    }

    #[inline]
    fn is_checked(&self) -> bool {
        match self {
            PopupMenuItem::Item { checked, .. } => *checked,
            PopupMenuItem::ElementItem { checked, .. } => *checked,
            _ => false,
        }
    }

    fn a11y_label(&self) -> Option<SharedString> {
        match self {
            PopupMenuItem::Item { label, .. }
            | PopupMenuItem::Label(label)
            | PopupMenuItem::Submenu { label, .. } => Some(label.clone()),
            PopupMenuItem::Separator | PopupMenuItem::ElementItem { .. } => None,
        }
    }
}

pub struct PopupMenu {
    pub(crate) focus_handle: FocusHandle,
    pub(crate) menu_items: Vec<PopupMenuItem>,
    /// The focus handle of Entity to handle actions.
    pub(crate) action_context: Option<FocusHandle>,
    /// The focus to restore on dismiss. Unlike `action_context`, this does not
    /// change where actions are dispatched: they still bubble from the menu's
    /// own focus path (through the trigger element's ancestors).
    pub(crate) previous_focus_handle: Option<FocusHandle>,
    /// A focus handle on the trigger's dispatch path, so shortcut hints can
    /// resolve against the key contexts the menu's actions bubble through on
    /// the very frame the menu opens. GPUI looks a handle up in the previously
    /// rendered frame, and the trigger was in it when the menu was not yet.
    pub(crate) trigger_focus_handle: Option<FocusHandle>,
    selected_index: Option<usize>,
    /// The access key of the item at the same index (lower case), and the byte range of its letter to underline in a submenu's label.
    access_keys: Vec<Option<(char, Option<std::ops::Range<usize>>)>>,
    min_width: Option<Pixels>,
    max_width: Option<Pixels>,
    max_height: Option<Pixels>,
    bounds: Bounds<Pixels>,
    size: Size,
    check_side: Side,

    /// The parent menu of this menu, if this is a submenu
    parent_menu: Option<WeakEntity<Self>>,
    scrollable: bool,
    external_link_icon: bool,
    scroll_handle: ScrollHandle,
    /// Whether a `scrollable` menu draws gpui-component's own scroll bar (modified by ibis inc., ibisOffice K0078: the app draws its own).
    show_scrollbar: bool,
    /// An element laid over the menu (not scrolled with its lines): the app's arrows and scroll bar (modified by ibis inc., ibisOffice K0078).
    overlay: Option<Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>>,
    // This will update on render
    submenu_anchor: (Anchor, Pixels),
    submenu_placement: SubmenuPlacement,
    explicit_submenu_index: Option<usize>,
    item_bounds: Vec<Rc<Cell<Bounds<Pixels>>>>,

    /// Paint priority for this menu layer. The top-level menu starts at 1 and
    /// each nested submenu increments it, so deeper levels are always drawn on
    /// top of shallower ones. This fixes background content (e.g. the
    /// underlying list) bleeding through multi-level submenus, which happens
    /// when nested `anchored` popovers share the same paint order.
    ///
    /// The top-level menu relies on its container (e.g. `Popover`,
    /// `ContextMenu`) to `deferred`-draw it, and each submenu is deferred once
    /// in `render_item` with `priority + 1`. Keeping a single deferred layer
    /// per level matters because GPUI caps nested deferred depth (see
    /// `prepaint_deferred_draws`).
    ///
    /// Deferring is also what lets a submenu open from a `scrollable` menu:
    /// GPUI paints a deferred draw at the window level with no inherited
    /// content mask, so the items container's `overflow_y_scroll` clip never
    /// reaches it, while the scroll offset is still baked into its anchor.
    priority: usize,

    _subscriptions: Vec<Subscription>,
}

impl PopupMenu {
    pub(crate) fn new(cx: &mut App) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            action_context: None,
            previous_focus_handle: None,
            trigger_focus_handle: None,
            parent_menu: None,
            menu_items: Vec::new(),
            selected_index: None,
            access_keys: Vec::new(),
            min_width: None,
            max_width: None,
            max_height: None,
            check_side: Side::Left,
            bounds: Bounds::default(),
            scrollable: false,
            scroll_handle: ScrollHandle::default(),
            show_scrollbar: true,
            overlay: None,
            external_link_icon: true,
            size: Size::default(),
            submenu_anchor: (Anchor::TopLeft, Pixels::ZERO),
            submenu_placement: SubmenuPlacement::default(),
            explicit_submenu_index: None,
            item_bounds: Vec::new(),
            priority: gpui_base::POPUP_PRIORITY,
            _subscriptions: vec![],
        }
    }

    pub fn build(
        window: &mut Window,
        cx: &mut App,
        f: impl FnOnce(Self, &mut Window, &mut Context<PopupMenu>) -> Self,
    ) -> Entity<Self> {
        cx.new(|cx| f(Self::new(cx), window, cx))
    }

    /// Set the focus handle of Entity to handle actions.
    ///
    /// When the menu is dismissed or before an action is triggered, the focus will be returned to this handle.
    ///
    /// Then the action will be dispatched to this handle.
    pub fn action_context(mut self, handle: FocusHandle) -> Self {
        self.action_context = Some(handle);
        self
    }

    pub(crate) fn set_action_context(
        &mut self,
        action_context: Option<FocusHandle>,
        cx: &mut Context<Self>,
    ) {
        self.action_context = action_context.clone();

        for item in &self.menu_items {
            if let PopupMenuItem::Submenu { menu, .. } = item {
                menu.update(cx, |menu, cx| {
                    menu.set_action_context(action_context.clone(), cx);
                });
            }
        }
    }

    /// Set the focus to restore when the menu is dismissed, without changing
    /// where actions are dispatched.
    pub(crate) fn set_previous_focus(
        &mut self,
        handle: Option<FocusHandle>,
        cx: &mut Context<Self>,
    ) {
        self.previous_focus_handle = handle.clone();

        for item in &self.menu_items {
            if let PopupMenuItem::Submenu { menu, .. } = item {
                menu.update(cx, |menu, cx| {
                    menu.set_previous_focus(handle.clone(), cx);
                });
            }
        }
    }

    /// Set the focus handle on the trigger's dispatch path that shortcut hints
    /// resolve against, without changing focus or where actions are dispatched.
    pub(crate) fn set_trigger_focus(
        &mut self,
        handle: Option<FocusHandle>,
        cx: &mut Context<Self>,
    ) {
        self.trigger_focus_handle = handle.clone();

        for item in &self.menu_items {
            if let PopupMenuItem::Submenu { menu, .. } = item {
                menu.update(cx, |menu, cx| {
                    menu.set_trigger_focus(handle.clone(), cx);
                });
            }
        }
    }

    /// Set min width of the popup menu, default is 120px
    pub fn min_w(mut self, width: impl Into<Pixels>) -> Self {
        self.min_width = Some(width.into());
        self
    }

    /// Set max width of the popup menu, default is 500px
    pub fn max_w(mut self, width: impl Into<Pixels>) -> Self {
        self.max_width = Some(width.into());
        self
    }

    /// Set max height of the popup menu, default is half of the window height
    pub fn max_h(mut self, height: impl Into<Pixels>) -> Self {
        self.max_height = Some(height.into());
        self
    }

    /// Set the menu to be scrollable to show vertical scrollbar.
    pub fn scrollable(mut self, scrollable: bool) -> Self {
        self.scrollable = scrollable;
        self
    }

    /// Whether a `scrollable` menu draws its own scroll bar (default yes; modified by ibis inc., ibisOffice K0078).
    pub fn show_scrollbar(mut self, show: bool) -> Self {
        self.show_scrollbar = show;
        self
    }

    /// Lay an element over the menu, drawn after its lines and not scrolled with them (modified by ibis inc., ibisOffice K0078).
    pub fn overlay(mut self, build: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        self.overlay = Some(Rc::new(build));
        self
    }

    /// The scroll handle of a `scrollable` menu's lines (modified by ibis inc., ibisOffice K0078).
    pub fn scroll_handle(&self) -> ScrollHandle {
        self.scroll_handle.clone()
    }

    /// Set the side to show check icon, default is `Side::Left`.
    pub fn check_side(mut self, side: Side) -> Self {
        self.check_side = side;
        self
    }

    /// Set the menu to show external link icon, default is true.
    pub fn external_link_icon(mut self, visible: bool) -> Self {
        self.external_link_icon = visible;
        self
    }

    /// Add Menu Item
    pub fn menu(self, label: impl Into<SharedString>, action: Box<dyn Action>) -> Self {
        self.menu_with_disabled(label, action, false)
    }

    /// Add Menu Item with enable state
    pub fn menu_with_enable(
        mut self,
        label: impl Into<SharedString>,
        action: Box<dyn Action>,
        enable: bool,
    ) -> Self {
        self.add_menu_item(label, None, action, !enable, false);
        self
    }

    /// Add Menu Item with disabled state
    pub fn menu_with_disabled(
        mut self,
        label: impl Into<SharedString>,
        action: Box<dyn Action>,
        disabled: bool,
    ) -> Self {
        self.add_menu_item(label, None, action, disabled, false);
        self
    }

    /// Add label
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.menu_items.push(PopupMenuItem::label(label.into()));
        self
    }

    /// Add Menu to open link
    pub fn link(self, label: impl Into<SharedString>, href: impl Into<String>) -> Self {
        self.link_with_disabled(label, href, false)
    }

    /// Add Menu to open link with disabled state
    pub fn link_with_disabled(
        mut self,
        label: impl Into<SharedString>,
        href: impl Into<String>,
        disabled: bool,
    ) -> Self {
        let href = href.into();
        self.menu_items
            .push(PopupMenuItem::link(label, href).disabled(disabled));
        self
    }

    /// Add Menu to open link
    pub fn link_with_icon(
        self,
        label: impl Into<SharedString>,
        icon: impl Into<Icon>,
        href: impl Into<String>,
    ) -> Self {
        self.link_with_icon_and_disabled(label, icon, href, false)
    }

    /// Add Menu to open link with icon and disabled state
    fn link_with_icon_and_disabled(
        mut self,
        label: impl Into<SharedString>,
        icon: impl Into<Icon>,
        href: impl Into<String>,
        disabled: bool,
    ) -> Self {
        let href = href.into();
        self.menu_items.push(
            PopupMenuItem::link(label, href)
                .icon(icon)
                .disabled(disabled),
        );
        self
    }

    /// Add Menu Item with Icon.
    pub fn menu_with_icon(
        self,
        label: impl Into<SharedString>,
        icon: impl Into<Icon>,
        action: Box<dyn Action>,
    ) -> Self {
        self.menu_with_icon_and_disabled(label, icon, action, false)
    }

    /// Add Menu Item with Icon and disabled state
    pub fn menu_with_icon_and_disabled(
        mut self,
        label: impl Into<SharedString>,
        icon: impl Into<Icon>,
        action: Box<dyn Action>,
        disabled: bool,
    ) -> Self {
        self.add_menu_item(label, Some(icon.into()), action, disabled, false);
        self
    }

    /// Add Menu Item with check icon
    pub fn menu_with_check(
        self,
        label: impl Into<SharedString>,
        checked: bool,
        action: Box<dyn Action>,
    ) -> Self {
        self.menu_with_check_and_disabled(label, checked, action, false)
    }

    /// Add Menu Item with check icon and disabled state
    pub fn menu_with_check_and_disabled(
        mut self,
        label: impl Into<SharedString>,
        checked: bool,
        action: Box<dyn Action>,
        disabled: bool,
    ) -> Self {
        self.add_menu_item(label, None, action, disabled, checked);
        self
    }

    /// Add Menu Item with custom element render.
    pub fn menu_element<F, E>(self, action: Box<dyn Action>, builder: F) -> Self
    where
        F: Fn(&mut Window, &mut App) -> E + 'static,
        E: IntoElement,
    {
        self.menu_element_with_check(false, action, builder)
    }

    /// Add Menu Item with custom element render with disabled state.
    pub fn menu_element_with_disabled<F, E>(
        self,
        action: Box<dyn Action>,
        disabled: bool,
        builder: F,
    ) -> Self
    where
        F: Fn(&mut Window, &mut App) -> E + 'static,
        E: IntoElement,
    {
        self.menu_element_with_check_and_disabled(false, action, disabled, builder)
    }

    /// Add Menu Item with custom element render with icon.
    pub fn menu_element_with_icon<F, E>(
        self,
        icon: impl Into<Icon>,
        action: Box<dyn Action>,
        builder: F,
    ) -> Self
    where
        F: Fn(&mut Window, &mut App) -> E + 'static,
        E: IntoElement,
    {
        self.menu_element_with_icon_and_disabled(icon, action, false, builder)
    }

    /// Add Menu Item with custom element render with check state
    pub fn menu_element_with_check<F, E>(
        self,
        checked: bool,
        action: Box<dyn Action>,
        builder: F,
    ) -> Self
    where
        F: Fn(&mut Window, &mut App) -> E + 'static,
        E: IntoElement,
    {
        self.menu_element_with_check_and_disabled(checked, action, false, builder)
    }

    /// Add Menu Item with custom element render with icon and disabled state
    fn menu_element_with_icon_and_disabled<F, E>(
        mut self,
        icon: impl Into<Icon>,
        action: Box<dyn Action>,
        disabled: bool,
        builder: F,
    ) -> Self
    where
        F: Fn(&mut Window, &mut App) -> E + 'static,
        E: IntoElement,
    {
        self.menu_items.push(
            PopupMenuItem::element(builder)
                .action(action)
                .icon(icon)
                .disabled(disabled),
        );
        self
    }

    /// Add Menu Item with custom element render with check state and disabled state
    fn menu_element_with_check_and_disabled<F, E>(
        mut self,
        checked: bool,
        action: Box<dyn Action>,
        disabled: bool,
        builder: F,
    ) -> Self
    where
        F: Fn(&mut Window, &mut App) -> E + 'static,
        E: IntoElement,
    {
        self.menu_items.push(
            PopupMenuItem::element(builder)
                .action(action)
                .checked(checked)
                .disabled(disabled),
        );
        self
    }

    /// Add a separator Menu Item
    pub fn separator(mut self) -> Self {
        if self.menu_items.is_empty() {
            return self;
        }

        if let Some(PopupMenuItem::Separator) = self.menu_items.last() {
            return self;
        }

        self.menu_items.push(PopupMenuItem::separator());
        self
    }

    /// Add a Submenu
    pub fn submenu(
        self,
        label: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> Self {
        self.submenu_with_icon(None, label, window, cx, f)
    }

    /// Add a Submenu item with icon
    pub fn submenu_with_icon(
        mut self,
        icon: Option<Icon>,
        label: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> Self {
        let submenu = PopupMenu::build(window, cx, f);
        let parent_menu = cx.entity().downgrade();
        let parent_priority = self.priority;
        submenu.update(cx, |view, _| {
            view.parent_menu = Some(parent_menu);
            view.priority = parent_priority + 1;
        });

        self.menu_items.push(
            PopupMenuItem::submenu(label, submenu).when_some(icon, |this, icon| this.icon(icon)),
        );
        self
    }

    /// Give the item added last an access key (modified by ibis inc.): pressing the letter while this menu has the focus runs the item
    /// (opens a submenu); with several items of one letter the presses go round them. `underline` is the letter's byte range in a
    /// submenu's label (a row of `item` draws its own).
    pub fn access_key(mut self, key: char, underline: Option<std::ops::Range<usize>>) -> Self {
        let ix = self.menu_items.len().saturating_sub(1);
        if self.access_keys.len() <= ix {
            self.access_keys.resize(ix + 1, None);
        }
        self.access_keys[ix] = Some((key.to_ascii_lowercase(), underline));
        self
    }

    fn access_key_down(&mut self, event: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = &event.keystroke.modifiers;
        if m.control || m.alt || m.platform || m.function {
            return;
        }
        let mut chars = event.keystroke.key.chars();
        let (Some(c), None) = (chars.next(), chars.next()) else { return };
        let c = c.to_ascii_lowercase();
        let matches: Vec<usize> = self
            .access_keys
            .iter()
            .enumerate()
            .filter(|(ix, k)| matches!(k, Some((key, _)) if *key == c) && self.menu_items.get(*ix).is_some_and(|i| i.is_clickable()))
            .map(|(ix, _)| ix)
            .collect();
        if matches.is_empty() {
            return;
        }
        cx.stop_propagation();
        window.prevent_default();
        if matches.len() == 1 {
            self.set_selected_index(matches[0], cx);
            self.confirm(&Confirm { secondary: false }, window, cx);
        } else {
            let after = self.selected_index.unwrap_or(usize::MAX);
            let next = matches.iter().copied().find(|ix| after == usize::MAX || *ix > after).unwrap_or(matches[0]);
            self.set_selected_index(next, cx);
        }
    }

    /// Add menu item.
    pub fn item(mut self, item: impl Into<PopupMenuItem>) -> Self {
        let item: PopupMenuItem = item.into();
        self.menu_items.push(item);
        self
    }

    /// Replace all menu items by re-running a builder on this menu, keeping its
    /// identity (focus, parent menu, layer priority).
    ///
    /// For menus whose content arrives asynchronously after the menu is shown,
    /// e.g. swapping a "loading…" placeholder for the loaded items:
    ///
    /// ```ignore
    /// cx.spawn_in(window, async move |menu, cx| {
    ///     let items = fetch_items().await;
    ///     _ = menu.update_in(cx, |menu, window, cx| {
    ///         menu.rebuild(window, cx, |menu, _, _| {
    ///             items.into_iter().fold(menu, |menu, item| {
    ///                 menu.menu(item.label, Box::new(item.action))
    ///             })
    ///         });
    ///     });
    /// })
    /// .detach();
    /// ```
    pub fn rebuild(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(Self, &mut Window, &mut Context<Self>) -> Self,
    ) {
        let mut menu = std::mem::replace(self, Self::new(cx));
        menu.menu_items.clear();
        menu.selected_index = None;
        menu.access_keys.clear();
        menu.explicit_submenu_index = None;
        menu.item_bounds.clear();
        *self = f(menu, window, cx);
        cx.notify();
    }

    fn add_menu_item(
        &mut self,
        label: impl Into<SharedString>,
        icon: Option<Icon>,
        action: Box<dyn Action>,
        disabled: bool,
        checked: bool,
    ) -> &mut Self {
        self.menu_items.push(
            PopupMenuItem::new(label)
                .when_some(icon, |item, icon| item.icon(icon))
                .disabled(disabled)
                .checked(checked)
                .action(action),
        );
        self
    }

    pub(super) fn with_menu_items<I>(
        mut self,
        items: impl IntoIterator<Item = I>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self
    where
        I: Into<OwnedMenuItem>,
    {
        for item in items {
            match item.into() {
                OwnedMenuItem::Action {
                    name,
                    action,
                    checked,
                    disabled,
                    ..
                } => {
                    self = self.menu_with_check_and_disabled(
                        name,
                        checked,
                        action.boxed_clone(),
                        disabled,
                    )
                }
                OwnedMenuItem::Separator => {
                    self = self.separator();
                }
                OwnedMenuItem::Submenu(submenu) => {
                    self = self.submenu(submenu.name, window, cx, move |menu, window, cx| {
                        menu.with_menu_items(submenu.items.clone(), window, cx)
                    })
                }
                OwnedMenuItem::SystemMenu(_) => {}
            }
        }

        if self.menu_items.len() > 20 {
            self.scrollable = true;
        }

        self
    }

    pub(crate) fn active_submenu(&self) -> Option<Entity<PopupMenu>> {
        if self.submenu_placement.explicit_only
            && self.explicit_submenu_index != self.selected_index
        {
            return None;
        }
        self.selected_submenu()
    }

    fn selected_submenu(&self) -> Option<Entity<PopupMenu>> {
        if let Some(ix) = self.selected_index {
            if let Some(item) = self.menu_items.get(ix) {
                return match item {
                    PopupMenuItem::Submenu { menu, .. } => Some(menu.clone()),
                    _ => None,
                };
            }
        }

        None
    }

    /// Whether a left or right arrow pressed now is the menu bar's and not this menu's (modified by ibis inc.): this is a top-level menu and
    /// the selected line is no submenu and takes no arrow itself, so the arrow would bubble up to the bar, which opens the next or the
    /// previous menu (Alt+letter opened this menu and the arrows go on along the bar, as in Windows).
    pub fn arrow_goes_to_menu_bar(&self) -> bool {
        if self.parent_menu.is_some() {
            return false;
        }
        match self.selected_index.and_then(|ix| self.menu_items.get(ix)) {
            Some(PopupMenuItem::Submenu { .. }) | Some(PopupMenuItem::ElementItem { on_horizontal_key: Some(_), .. }) => false,
            _ => true,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.menu_items.is_empty()
    }

    /// Where this menu was last painted (read-only, for tests: modified by ibis inc., 2026-11-25, ibisOffice K0074).
    pub fn painted_bounds(&self) -> Bounds<Pixels> {
        self.bounds
    }

    /// Where each line was last painted, and whether it opens a submenu (read-only, for tests: modified by ibis inc., 2026-11-25, ibisOffice K0074).
    pub fn painted_rows(&self) -> Vec<(Bounds<Pixels>, bool)> {
        self.menu_items
            .iter()
            .zip(self.item_bounds.iter())
            .map(|(item, b)| (b.get(), matches!(item, PopupMenuItem::Submenu { .. })))
            .collect()
    }

    /// The submenu that is shown now, if any (read-only, for tests: modified by ibis inc., 2026-11-25, ibisOffice K0074).
    pub fn shown_submenu(&self) -> Option<Entity<PopupMenu>> {
        self.active_submenu()
    }

    fn clickable_menu_items(&self) -> impl Iterator<Item = (usize, &PopupMenuItem)> {
        self.menu_items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.is_clickable())
    }

    fn on_click(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        window.prevent_default();
        self.selected_index = Some(ix);
        self.confirm(&Confirm { secondary: false }, window, cx);
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        match self.selected_index {
            Some(index) => {
                let item = self.menu_items.get(index);
                match item {
                    Some(PopupMenuItem::Item {
                        handler, action, ..
                    }) => {
                        if let Some(handler) = handler {
                            handler(&ClickEvent::default(), window, cx);
                        } else if let Some(action) = action.as_ref() {
                            self.dispatch_confirm_action(action, window, cx);
                        }

                        self.dismiss(&Cancel, window, cx)
                    }
                    Some(PopupMenuItem::ElementItem {
                        handler, action, ..
                    }) => {
                        if let Some(handler) = handler {
                            handler(&ClickEvent::default(), window, cx);
                        } else if let Some(action) = action.as_ref() {
                            self.dispatch_confirm_action(action, window, cx);
                        }
                        self.dismiss(&Cancel, window, cx)
                    }
                    Some(PopupMenuItem::Submenu { .. }) => {
                        self._select_submenu(window, cx);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn dispatch_confirm_action(
        &self,
        action: &Box<dyn Action>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(context) = self.action_context.as_ref() {
            context.focus(window, cx);
        }

        window.dispatch_action(action.boxed_clone(), cx);
    }

    fn set_selected_index(&mut self, ix: usize, cx: &mut Context<Self>) {
        if self.selected_index != Some(ix) {
            self.explicit_submenu_index = None;
            self.selected_index = Some(ix);
            self.scroll_handle.scroll_to_item(ix);
            cx.notify();
        }
    }

    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let ix = self.selected_index.unwrap_or(0);

        if let Some((prev_ix, _)) = self
            .menu_items
            .iter()
            .enumerate()
            .rev()
            .find(|(i, item)| *i < ix && item.is_clickable())
        {
            self.set_selected_index(prev_ix, cx);
            return;
        }

        let last_clickable_ix = self.clickable_menu_items().last().map(|(ix, _)| ix);
        self.set_selected_index(last_clickable_ix.unwrap_or(0), cx);
    }

    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let Some(ix) = self.selected_index else {
            self.set_selected_index(0, cx);
            return;
        };

        if let Some((next_ix, _)) = self
            .menu_items
            .iter()
            .enumerate()
            .find(|(i, item)| *i > ix && item.is_clickable())
        {
            self.set_selected_index(next_ix, cx);
            return;
        }

        self.set_selected_index(0, cx);
    }

    /// The selected element item takes a left or right arrow key (see `on_horizontal_key`).
    fn horizontal_key_taken(&mut self, right: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let handler = match self.selected_index.and_then(|ix| self.menu_items.get(ix)) {
            Some(PopupMenuItem::ElementItem { on_horizontal_key: Some(handler), .. }) => handler.clone(),
            _ => return false,
        };
        if handler(right, window, cx) {
            cx.stop_propagation();
            cx.notify();
            return true;
        }
        false
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        if self.horizontal_key_taken(false, window, cx) {
            return;
        }
        let handled = if matches!(self.submenu_anchor.0, Anchor::TopLeft | Anchor::BottomLeft) {
            self._unselect_submenu(window, cx)
        } else {
            self._select_submenu(window, cx)
        };

        if self.parent_side(cx).is_left() {
            self._focus_parent_menu(window, cx);
        }

        if handled {
            return;
        }

        // For parent AppMenuBar to handle.
        if self.parent_menu.is_none() {
            cx.propagate();
        }
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        if self.horizontal_key_taken(true, window, cx) {
            return;
        }
        let handled = if matches!(self.submenu_anchor.0, Anchor::TopLeft | Anchor::BottomLeft) {
            self._select_submenu(window, cx)
        } else {
            self._unselect_submenu(window, cx)
        };

        if self.parent_side(cx).is_right() {
            self._focus_parent_menu(window, cx);
        }

        if handled {
            return;
        }

        // For parent AppMenuBar to handle.
        if self.parent_menu.is_none() {
            cx.propagate();
        }
    }

    fn _select_submenu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.explicit_submenu_index = self.selected_index;
        if let Some(active_submenu) = self.active_submenu() {
            // Focus the submenu, so that can be handle the action.
            active_submenu.update(cx, |view, cx| {
                view.set_selected_index(0, cx);
                view.focus_handle.focus(window, cx);
            });
            cx.notify();
            return true;
        }

        return false;
    }

    fn _unselect_submenu(&mut self, _: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(active_submenu) = self.active_submenu() {
            active_submenu.update(cx, |view, cx| {
                view.selected_index = None;
                view.explicit_submenu_index = None;
                cx.notify();
            });
            return true;
        }

        return false;
    }

    fn _focus_parent_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(parent) = self.parent_menu.as_ref() else {
            return;
        };
        let Some(parent) = parent.upgrade() else {
            return;
        };

        self.selected_index = None;
        self.explicit_submenu_index = None;
        parent.update(cx, |view, cx| {
            view.focus_handle.focus(window, cx);
            cx.notify();
        });
    }

    fn parent_side(&self, cx: &App) -> Side {
        let Some(parent) = self.parent_menu.as_ref() else {
            return Side::Left;
        };

        let Some(parent) = parent.upgrade() else {
            return Side::Left;
        };

        match parent.read(cx).submenu_anchor.0 {
            Anchor::TopLeft | Anchor::BottomLeft => Side::Left,
            Anchor::TopRight | Anchor::BottomRight => Side::Right,
            // Center anchors are not used for submenu positioning, but we must cover them.
            _ => Side::Left,
        }
    }

    /// Closes this submenu only (modified by ibis inc., ibisOffice K0074): the parent stops showing it (it shows the submenu of its selected item, so nothing is
    /// selected in it now), stays open, and has the focus. `false` when this menu has no parent.
    fn close_this_level(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(parent) = self.parent_menu.as_ref().and_then(|parent| parent.upgrade()) else {
            return false;
        };
        parent.update(cx, |view, cx| {
            view.explicit_submenu_index = None;
            view.selected_index = None;
            cx.notify();
        });
        self._focus_parent_menu(window, cx);
        true
    }

    /// Esc (modified by ibis inc., ibisOffice K0070, K0074): in a submenu it closes the submenu only and the focus goes back to the parent menu (the parent's
    /// next Esc closes it), in every menu (Windows' menus do; K0074 has macOS's the same); a menu with no parent is `dismiss`.
    fn cancel(&mut self, action: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        if self.close_this_level(window, cx) {
            return;
        }
        self.dismiss(action, window, cx);
    }

    /// Dismiss the menu and the entire parent chain.
    ///
    /// The submenu is closed together with its parent, same as macOS menus.
    fn dismiss(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        self.selected_index = None;
        self.explicit_submenu_index = None;
        cx.emit(DismissEvent);

        // Focus back to the previous focused handle, unless the item's click
        // handler has already moved focus elsewhere (e.g. opened a dialog and
        // focused its input) -- stealing focus back would break that.
        let focus_moved_away =
            window.focused(cx).is_some() && !self.focus_handle.contains_focused(window, cx);
        if !focus_moved_away {
            if let Some(handle) = self
                .previous_focus_handle
                .as_ref()
                .or(self.action_context.as_ref())
            {
                window.focus(handle, cx);
            }
        }

        let Some(parent_menu) = self.parent_menu.clone() else {
            return;
        };

        // Dismiss parent menu, when this menu is dismissed
        _ = parent_menu.update(cx, |view, cx| {
            view.dismiss(&Cancel, window, cx);
        });
    }

    fn handle_dismiss(
        &mut self,
        position: &Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(parent) = self.parent_menu.as_ref() {
            if let Some(parent) = parent.upgrade() {
                // A submenu laid over its parent (the window has no room beside it; modified by ibis inc., ibisOffice K0074): a press outside the front menu
                // closes that one level only and goes to nothing, wherever it is (on the parent's lines, or on the page).
                if self.active_submenu().is_none() && parent.read(cx).bounds.intersects(&self.bounds) {
                    crate::popup_guard::note_outside_dismiss(window);
                    self.close_this_level(window, cx);
                    return;
                }
                // Do not dismiss, if click inside the parent menu
                if parent.read(cx).bounds.contains(position) {
                    return;
                }
            }
        }

        // Do not dismiss, if there have an active submenu, the click may be
        // inside the submenu, let the submenu to handle it.
        //
        // Otherwise the submenu will be dismissed before its item's `on_click`.
        if self.active_submenu().is_some() {
            return;
        }

        crate::popup_guard::note_outside_dismiss(window);
        self.dismiss(&Cancel, window, cx);
    }

    /// A finger goes down (ibis inc., ibisOffice K0074) on the parent's lines, outside the front one of submenus laid over it: that submenu closes at once, and the press that
    /// follows goes to nothing (as `handle_dismiss` does for the mouse). Without this the finger's own hover on the parent's line would close it first, and the
    /// press would reach the line.
    fn on_touch_started(&mut self, position: &Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(parent) = self.parent_menu.as_ref().and_then(|parent| parent.upgrade()) else {
            return;
        };
        if self.active_submenu().is_none() && !self.bounds.contains(position) && parent.read(cx).bounds.contains(position) && parent.read(cx).bounds.intersects(&self.bounds) {
            crate::popup_guard::note_touch_outside(window);
            self.close_this_level(window, cx);
        }
    }

    fn on_mouse_down_out(
        &mut self,
        e: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.handle_dismiss(&e.position, window, cx);
    }

    fn render_key_binding(
        &self,
        action: Option<Box<dyn Action>>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Kbd> {
        let action = action?;

        // Each handle names a dispatch path GPUI can resolve in the previously
        // rendered frame: the explicit action target, the trigger the menu
        // opened from (already rendered when the menu first draws), the focus
        // the menu interrupted, then the menu's own path once it has been
        // rendered. A binding registered without a key context applies on
        // every path, so it is the last resort rather than the window's
        // leftover context stack, which only holds the path of whatever
        // element happened to paint last.
        [
            self.action_context.as_ref(),
            self.trigger_focus_handle.as_ref(),
            self.previous_focus_handle.as_ref(),
            Some(&self.focus_handle),
        ]
        .into_iter()
        .flatten()
        .find_map(|handle| Kbd::binding_for_action_in(action.as_ref(), handle, window))
        .or_else(|| Kbd::global_binding_for_action(action.as_ref(), window))
        .map(|this| {
            this.p_0()
                .flex_nowrap()
                .border_0()
                .bg(gpui::transparent_white())
        })
    }

    fn render_icon(
        has_icon: bool,
        checked: bool,
        icon: Option<Icon>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        if !has_icon {
            return None;
        }

        let icon = if let Some(icon) = icon {
            icon.clone()
        } else if checked {
            Icon::new(IconName::Check)
        } else {
            Icon::empty()
        };

        Some(icon.xsmall())
    }

    #[inline]
    fn max_width(&self) -> Pixels {
        self.max_width.unwrap_or(px(500.))
    }

    /// The parent's and child's actual extents determine placement; the parent menu width is not a proxy for the child width.
    fn update_submenu_menu_anchor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.selected_submenu() else {
            self.submenu_placement = SubmenuPlacement::default();
            return;
        };
        let known_width = {
            let child = menu.read(cx);
            match (child.min_width, child.max_width) {
                (Some(min), Some(max)) if min == max => Some(min),
                _ if child.bounds.size.width > px(0.) => Some(child.bounds.size.width),
                _ => None,
            }
        };
        let width = known_width.unwrap_or_else(|| {
            let mut element = menu.clone().into_any_element();
            element
                .layout_as_root(
                    gpui::size(
                        gpui::AvailableSpace::MinContent,
                        gpui::AvailableSpace::MinContent,
                    ),
                    window,
                    cx,
                )
                .width
        });
        self.submenu_placement = place_submenu(
            self.bounds.left().into(),
            self.bounds.right().into(),
            width.into(),
            window.viewport_size().width.into(),
            SUBMENU_EDGE_MARGIN,
            SUBMENU_GAP,
        );
        self.submenu_anchor = (
            if self.submenu_placement.opens_left {
                Anchor::TopRight
            } else {
                Anchor::TopLeft
            },
            px(self.submenu_placement.left),
        );
    }

    fn render_item(
        &self,
        ix: usize,
        item: &PopupMenuItem,
        options: RenderOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> MenuItemElement {
        let has_left_icon = options.has_left_icon && !matches!(item, PopupMenuItem::ElementItem { hoverable: false, .. });
        let is_left_check = options.check_side.is_left() && item.is_checked();
        let right_check_icon = if options.check_side.is_right() && item.is_checked() {
            Some(Icon::new(IconName::Check).xsmall())
        } else {
            None
        };

        let selected = self.selected_index == Some(ix);
        const EDGE_PADDING: Pixels = px(4.);
        const INNER_PADDING: Pixels = px(8.);

        let is_submenu = matches!(item, PopupMenuItem::Submenu { .. });
        let group_name = format!("{}:item-{}", cx.entity().entity_id(), ix);

        let (item_height, radius) = match self.size {
            Size::Small => (px(20.), options.radius.half()),
            _ => (px(26.), options.radius),
        };

        let this = MenuItemElement::new(ix, &group_name)
            .relative()
            .text_sm()
            .py_0()
            .px(INNER_PADDING)
            .rounded(radius)
            .items_center()
            .selected(selected)
            .hoverable(!matches!(item, PopupMenuItem::ElementItem { hoverable: false, .. }))
            .on_hover(cx.listener(move |this, hovered, _, cx| {
                if *hovered {
                    if this.selected_index != Some(ix) {
                        this.explicit_submenu_index = None;
                    }
                    this.selected_index = Some(ix);
                } else if !is_submenu && this.selected_index == Some(ix) {
                    // TODO: Better handle the submenu unselection when hover out
                    this.selected_index = None;
                    this.explicit_submenu_index = None;
                }

                cx.notify();
            }))
            .when_some(item.a11y_label(), |this, label| this.aria_label(label))
            .child({
                let measured = self.item_bounds[ix].clone();
                gpui::canvas(|_, _, _| (), move |bounds, _, _, _| measured.set(bounds))
                    .absolute()
                    .inset_0()
            });

        match item {
            PopupMenuItem::Separator => this
                .h_auto()
                .p_0()
                .my_0p5()
                .mx_neg_1()
                .border_b(px(2.))
                .border_color(cx.theme().border)
                .disabled(true),
            PopupMenuItem::Label(label) => this.disabled(true).cursor_default().child(
                h_flex()
                    .cursor_default()
                    .items_center()
                    .gap_x_1()
                    .children(Self::render_icon(has_left_icon, false, None, window, cx))
                    .child(div().flex_1().child(label.clone())),
            ),
            PopupMenuItem::ElementItem {
                render,
                icon,
                disabled,
                ..
            } => this
                .when(!disabled, |this| {
                    this.on_click(
                        cx.listener(move |this, _, window, cx| this.on_click(ix, window, cx)),
                    )
                })
                .disabled(*disabled)
                .child(
                    h_flex()
                        .flex_1()
                        .min_h(item_height)
                        .items_center()
                        .gap_x_1()
                        .children(Self::render_icon(
                            has_left_icon,
                            is_left_check,
                            icon.clone(),
                            window,
                            cx,
                        ))
                        .child((render)(selected, window, cx))
                        .children(right_check_icon.map(|icon| icon.ml_3())),
                ),
            PopupMenuItem::Item {
                icon,
                label,
                action,
                disabled,
                is_link,
                ..
            } => {
                let show_link_icon = *is_link && self.external_link_icon;
                let action = action.as_ref().map(|action| action.boxed_clone());
                let key = self.render_key_binding(action, window, cx);

                this.when(!disabled, |this| {
                    this.on_click(
                        cx.listener(move |this, _, window, cx| this.on_click(ix, window, cx)),
                    )
                })
                .disabled(*disabled)
                .h(item_height)
                .gap_x_1()
                .children(Self::render_icon(
                    has_left_icon,
                    is_left_check,
                    icon.clone(),
                    window,
                    cx,
                ))
                .child(
                    h_flex()
                        .w_full()
                        .gap_3()
                        .items_center()
                        .justify_between()
                        .when(!show_link_icon, |this| this.child(label.clone()))
                        .children(right_check_icon)
                        .when(show_link_icon, |this| {
                            this.child(
                                h_flex()
                                    .w_full()
                                    .justify_between()
                                    .gap_1p5()
                                    .child(label.clone())
                                    .child(
                                        Icon::new(IconName::ExternalLink)
                                            .xsmall()
                                            .text_color(cx.theme().muted_foreground),
                                    ),
                            )
                        })
                        .children(key),
                )
            }
            PopupMenuItem::Submenu {
                icon,
                label,
                menu,
                disabled,
            } => this
                .selected(selected)
                .disabled(*disabled)
                .on_click(cx.listener(move |this, _, window, cx| this.on_click(ix, window, cx)))
                .items_start()
                .child(
                    h_flex()
                        .min_h(item_height)
                        .size_full()
                        .items_center()
                        .gap_x_1()
                        .children(Self::render_icon(
                            has_left_icon,
                            false,
                            icon.clone(),
                            window,
                            cx,
                        ))
                        .child(
                            h_flex()
                                .flex_1()
                                .gap_2()
                                .items_center()
                                .justify_between()
                                .child(match self.access_keys.get(ix).and_then(|k| k.as_ref()).and_then(|(_, u)| u.clone()) {
                                    Some(range) => gpui::StyledText::new(label.clone())
                                        .with_highlights([(range, gpui::HighlightStyle { underline: Some(gpui::UnderlineStyle { thickness: px(1.), color: None, wavy: false }), ..Default::default() })])
                                        .into_any_element(),
                                    None => label.clone().into_any_element(),
                                })
                                .child(
                                    Icon::new(IconName::ChevronRight)
                                        .xsmall()
                                        .text_color(cx.theme().muted_foreground),
                                ),
                        ),
                )
                .when(
                    selected
                        && (!self.submenu_placement.explicit_only
                            || self.explicit_submenu_index == Some(ix)),
                    |this| {
                        this.child({
                            let row = self.item_bounds[ix].get();
                            let position =
                                gpui::point(px(self.submenu_placement.left), row.origin.y);
                            deferred(
                                anchored()
                                    .position(position)
                                    .child(
                                        div()
                                            .id("submenu")
                                            .test_support()
                                            .occlude()
                                            .child(menu.clone()),
                                    )
                                    .snap_to_window_with_margin(Edges::all(EDGE_PADDING)),
                            )
                            .with_priority(self.priority + 1)
                        })
                    },
                ),
        }
    }
}

impl FluentBuilder for PopupMenu {}
impl EventEmitter<DismissEvent> for PopupMenu {}
impl Focusable for PopupMenu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[derive(Clone, Copy)]
struct RenderOptions {
    has_left_icon: bool,
    check_side: Side,
    radius: Pixels,
}

impl Render for PopupMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        while self.item_bounds.len() < self.menu_items.len() {
            self.item_bounds.push(Rc::new(Cell::new(Bounds::default())));
        }
        self.update_submenu_menu_anchor(window, cx);

        // Submenus attached via the public `item()` + `PopupMenuItem::submenu()`
        // path (from contexts that only have the menu value, e.g. a table
        // delegate's `context_menu`) have no parent wired at construction time.
        // Wire them here so the dismiss chain, click-outside checks and keyboard
        // navigation treat them the same as `submenu()`-built children.
        let parent = cx.entity().downgrade();
        let parent_priority = self.priority;
        for item in &self.menu_items {
            if let PopupMenuItem::Submenu { menu, .. } = item {
                if menu.read(cx).parent_menu.is_none() {
                    menu.update(cx, |menu, _| {
                        menu.parent_menu = Some(parent.clone());
                        menu.priority = parent_priority + 1;
                    });
                }
            }
        }

        let view = cx.entity().clone();
        let items_count = self.menu_items.len();

        let max_height = self.max_height.unwrap_or_else(|| {
            let window_half_height = window.window_bounds().get_bounds().size.height * 0.5;
            window_half_height.min(px(450.))
        });

        let has_left_icon = self
            .menu_items
            .iter()
            .any(|item| item.has_left_icon(self.check_side));

        let viewport_width =
            (window.viewport_size().width - px(2. * SUBMENU_EDGE_MARGIN)).max(px(0.));
        let max_width = self.max_width().min(viewport_width);
        let default_min_width = (window.rem_size() * 8.).min(max_width);
        let options = RenderOptions {
            has_left_icon,
            check_side: self.check_side,
            radius: cx.theme().radius.min(px(8.)),
        };

        v_flex()
            .id("popup-menu")
            .test_support()
            .role(Role::Menu)
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .on_key_down(cx.listener(Self::access_key_down))
            .on_mouse_down_out(cx.listener(Self::on_mouse_down_out))
            .child({
                let menu = cx.entity().downgrade();
                gpui::canvas(
                    |_, _, _| (),
                    move |_, _, window, _| {
                        let menu = menu.clone();
                        window.on_mouse_event(move |event: &gpui::TouchSessionEvent, phase, window, cx| {
                            if phase != gpui::DispatchPhase::Capture {
                                return;
                            }
                            match event.phase {
                                gpui::TouchPhase::Started => {
                                    let position = event.position;
                                    menu.update(cx, |this, cx| this.on_touch_started(&position, window, cx)).ok();
                                }
                                gpui::TouchPhase::Ended | gpui::TouchPhase::Cancelled => {
                                    window.defer(cx, |window, _| crate::popup_guard::clear_touch_outside(window));
                                }
                                _ => {}
                            }
                        });
                    },
                )
                .absolute()
                .size_0()
            })
            .popover_style(cx)
            .text_color(cx.theme().popover_foreground)
            .relative()
            .occlude()
            .child(
                v_flex()
                    .id("items")
                    .p_1()
                    .gap_y_0p5()
                    .min_w(default_min_width)
                    .when_some(self.min_width, |this, min_width| {
                        this.min_w(min_width.min(max_width))
                    })
                    .max_w(max_width)
                    .when(self.scrollable, |this| {
                        this.max_h(max_height)
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll_handle)
                    })
                    .children(
                        self.menu_items
                            .iter()
                            .enumerate()
                            // Ignore last separator
                            .filter(|(ix, item)| !(*ix + 1 == items_count && item.is_separator()))
                            .map(|(ix, item)| self.render_item(ix, item, options, window, cx)),
                    )
                    .on_prepaint(move |bounds, _, cx| view.update(cx, |r, _| r.bounds = bounds)),
            )
            .when(self.scrollable && self.show_scrollbar, |this| {
                this.vertical_scrollbar(&self.scroll_handle)
            })
            .children(self.overlay.clone().map(|build| build(window, cx)))
            .map(|element| {
                if crate::button::interaction_motion_enabled(cx) {
                    element.with_animation("menu-surface-entrance",
                        gpui::Animation::new(std::time::Duration::from_millis(130)).with_easing(gpui::ease_in_out),
                        |element, phase| element.opacity(phase),
                    ).into_any_element()
                } else { element.into_any_element() }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn popup_menu_item_a11y_label_uses_visible_label(cx: &mut gpui::TestAppContext) {
        let submenu = cx.update(|cx| cx.new(|cx| PopupMenu::new(cx)));

        assert_eq!(PopupMenuItem::new("Open").a11y_label(), Some("Open".into()));
        assert_eq!(
            PopupMenuItem::link("Docs", "https://example.com").a11y_label(),
            Some("Docs".into())
        );
        assert_eq!(
            PopupMenuItem::label("Recent files").a11y_label(),
            Some("Recent files".into())
        );
        assert_eq!(
            PopupMenuItem::submenu("More", submenu).a11y_label(),
            Some("More".into())
        );
        assert_eq!(PopupMenuItem::separator().a11y_label(), None);
        assert_eq!(PopupMenuItem::element(|_, _| div()).a11y_label(), None);
    }

    struct CascadeHarness {
        menu: Entity<PopupMenu>,
        position: Point<Pixels>,
        _dismiss: Subscription,
    }
    impl Render for CascadeHarness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .child(anchored().position(self.position).child(self.menu.clone()))
        }
    }

    #[gpui::test]
    fn cascading_menus_avoid_parent_and_require_explicit_open_when_narrow(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(crate::init);
        for case in 0..3 {
            let invoked = Rc::new(Cell::new(0usize));
            let dismissed = Rc::new(Cell::new(0usize));
            let (root, visual) = cx.add_window_view({
                let invoked = invoked.clone();
                let dismissed = dismissed.clone();
                move |window, cx| {
                    let viewport = f32::from(window.viewport_size().width);
                    let (left, parent_width, child_width) = match case {
                        0 => (20., viewport * 0.2, viewport * 0.2),
                        1 => (viewport * 0.75, viewport * 0.2, viewport * 0.3),
                        _ => (viewport * 0.25, viewport * 0.4, viewport * 0.6),
                    };
                    let menu = PopupMenu::build(window, cx, move |menu, window, cx| {
                        let invoked = invoked.clone();
                        menu.min_w(px(parent_width))
                            .max_w(px(parent_width))
                            .submenu("More", window, cx, move |child, _, _| {
                                let invoked = invoked.clone();
                                child.min_w(px(child_width)).max_w(px(child_width)).item(
                                    PopupMenuItem::new("Execute")
                                        .on_click(move |_, _, _| invoked.set(invoked.get() + 1)),
                                )
                            })
                    });
                    menu.focus_handle(cx).focus(window, cx);
                    let _dismiss = cx.subscribe(&menu, move |_, _, _: &DismissEvent, _| {
                        dismissed.set(dismissed.get() + 1)
                    });
                    CascadeHarness {
                        menu,
                        position: gpui::point(px(left), px(40.)),
                        _dismiss,
                    }
                }
            });
            visual.update(|window, cx| window.draw(cx).clear(cx));
            let parent = root.read_with(visual, |root, _| root.menu.clone());
            let row = parent.read_with(visual, |menu, _| menu.item_bounds[0].get());
            visual.simulate_mouse_move(row.center(), None, Default::default());
            visual.update(|window, cx| window.draw(cx).clear(cx));
            let opened = parent.read_with(visual, |menu, _| menu.active_submenu());
            if case == 2 {
                assert!(
                    opened.is_none(),
                    "hover must not cover the parent when neither side fits"
                );
                visual.simulate_click(row.center(), Default::default());
                visual.update(|window, cx| window.draw(cx).clear(cx));
            }
            let child = parent
                .read_with(visual, |menu, _| menu.active_submenu())
                .expect("submenu opens");
            let (parent_bounds, child_bounds, viewport) = visual.update(|window, cx| {
                (
                    parent.read(cx).bounds,
                    child.read(cx).bounds,
                    window.viewport_size().width,
                )
            });
            assert!(child_bounds.left() >= px(0.) && child_bounds.right() <= viewport);
            match case {
                0 => assert!(child_bounds.left() >= parent_bounds.right()),
                1 => assert!(child_bounds.right() <= parent_bounds.left()),
                _ => assert!(
                    parent.read_with(visual, |menu, _| menu.submenu_placement.explicit_only)
                ),
            }
            // Explicit navigation still focuses the child; Enter executes the leaf and dismisses the parent chain.
            if case != 2 {
                visual.update(|window, cx| {
                    parent.update(cx, |menu, cx| {
                        menu._select_submenu(window, cx);
                    })
                });
            }
            visual.simulate_keystrokes("enter");
            visual.run_until_parked();
            assert_eq!(invoked.get(), 1, "keyboard confirm executes the child item");
            assert_eq!(
                dismissed.get(),
                1,
                "child confirmation dismisses the parent menu"
            );
        }
    }
}
