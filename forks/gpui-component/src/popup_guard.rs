// Added by ibis inc. (2026-11-04): a press that closes a popup is not delivered to what is under the pointer.
//! The click that closes a popup (a menu, a dropdown list, a context menu) only closes it: the element under the
//! pointer gets no mouse down, up, click or double click from it.
//!
//! Popups close themselves from `on_mouse_down_out`, a capture-phase listener that does not stop the event, and the
//! popups are painted after (and so capture after) the window's root. So the root cannot stop the press itself; it
//! asks, and a catcher painted after every popup (a `deferred` element of the highest priority) decides:
//!
//! 1. the root calls [`begin_press`] first thing in its capture-phase mouse down;
//! 2. the popups run their `on_mouse_down_out` and close (a [`PopupMenu`](crate::menu::PopupMenu) calls
//!    [`note_outside_dismiss`]; a popover or a select is seen going from open to closed through
//!    `GlobalState::is_in_deferred_context`; the app's own popups call [`note_outside_dismiss`]);
//! 3. the catcher calls [`end_press`]: `true` means this press closed something, and the catcher stops it, and
//!    [`swallow_release`] stops the button's release. A press that is the second of a double click on the same spot
//!    follows its first (the first closed the popup), so it is swallowed too.
//!
//! Both halves are elements to put in the window's root: [`begin`] and [`catcher`]. They listen with
//! `Window::on_mouse_event`, not through a `div`'s listeners: those only fire while the div's hitbox is hovered, and an
//! occluding popup or panel under the pointer hides it.
//!
//! A press inside a popup closes nothing, so it is not touched. Hover-only popups (tooltips, hover cards) and modeless
//! dialogs close by other means and never reach this.
use gpui::{App, DispatchPhase, IntoElement, MouseDownEvent, MouseUpEvent, Styled as _, Window, canvas, deferred};

/// What the guard knows of one window, kept in the window itself (`Window::window_data`; modified by ibis inc., ibisOffice K0073 follow-up: it was a `thread_local!`
/// that every window of the app shares, so a press in one window could be swallowed because of a popup of another; the window's data goes with the window).
#[derive(Default)]
struct WindowGuard {
    dismissed: u64,
    begun: Option<(u64, bool)>,
    release: bool,
    chain: bool,
    touch_outside: bool,
}

fn with_guard<R>(window: &mut Window, f: impl FnOnce(&mut WindowGuard) -> R) -> R {
    f(window.window_data::<WindowGuard>())
}

/// A finger has gone down outside a submenu laid over its parent, and that submenu has closed (ibis inc., ibisOffice K0074): the press that follows the
/// touch is swallowed as if the press had closed it (the finger's own hover would otherwise have closed it, and the press would have gone to what was under it).
pub fn note_touch_outside(window: &mut Window) {
    with_guard(window, |g| g.touch_outside = true);
}

/// The touch is over: a press that did not come (a scroll, a long press) leaves nothing for the next one.
pub fn clear_touch_outside(window: &mut Window) {
    with_guard(window, |g| g.touch_outside = false);
}

/// A popup has just been closed by a press outside of it.
pub fn note_outside_dismiss(window: &mut Window) {
    with_guard(window, |g| g.dismissed = g.dismissed.wrapping_add(1));
}

/// The root's capture-phase mouse down, before any popup has seen it.
fn begin_press(window: &mut Window, cx: &App) {
    let deferred = crate::global_state::GlobalState::is_in_deferred_context(cx);
    with_guard(window, |g| g.begun = Some((g.dismissed, deferred)));
}

/// The catcher's capture-phase mouse down, after every popup has seen it. `true`: the press closed a popup and must go no further.
fn end_press(window: &mut Window, cx: &App, click_count: usize) -> bool {
    let in_deferred = crate::global_state::GlobalState::is_in_deferred_context(cx);
    with_guard(window, |g| {
        let closed = g.begun.take().is_some_and(|(count, deferred)| count != g.dismissed || (deferred && !in_deferred));
        let closed = std::mem::take(&mut g.touch_outside) || closed;
        let second = click_count > 1 && g.chain;
        g.chain = closed;
        let swallowed = closed || second;
        if swallowed {
            g.release = true;
        }
        swallowed
    })
}

/// The catcher's capture-phase mouse up: `true` when the press it ends was swallowed.
fn swallow_release(window: &mut Window) -> bool {
    with_guard(window, |g| std::mem::take(&mut g.release))
}

/// The first half, painted before every popup (a child of the window's root): notes how things stand at each mouse down.
pub fn begin() -> impl IntoElement {
    canvas(|_, _, _| (), |_, _, window, _| {
        window.on_mouse_event(|_: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture { begin_press(window, cx); }
        });
    }).absolute().inset_0()
}

/// The second half, painted after every popup (a deferred layer of the highest priority, a child of the window's root): a
/// press that closed a popup, and its release, go no further.
pub fn catcher() -> impl IntoElement {
    deferred(canvas(|_, _, _| (), |_, _, window, _| {
        window.on_mouse_event(|event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture && end_press(window, cx, event.click_count) { cx.stop_propagation(); }
        });
        window.on_mouse_event(|_: &MouseUpEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture && swallow_release(window) { cx.stop_propagation(); }
        });
    }).absolute().inset_0()).with_priority(usize::MAX)
}
