//! Opt-in interaction motion for consumers that want smooth native controls.
use gpui::{AnyElement, App, ElementId, Entity, Global, IntoElement, ParentElement, SharedString, SpringAnimation, SpringConfig, Styled, Window, AnimationExt as _, div, px};
use std::sync::Arc;

struct Enabled(bool);
impl Global for Enabled {}

pub(crate) fn enabled(cx: &App) -> bool {
    !cx.reduce_motion() && cx.try_global::<Enabled>().is_some_and(|setting| setting.0)
}

/// Enable per-control hover and press motion in this application. Reduced Motion always takes precedence.
pub fn set_interaction_motion(enabled: bool, cx: &mut App) {
    cx.set_global(Enabled(enabled));
}

#[derive(Default)]
pub(super) struct ControlMotion {
    pub hovered: bool,
    pub pressed: bool,
}

pub(super) fn key(id: &ElementId, suffix: &'static str) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), SharedString::from(suffix))
}

pub(super) fn state(id: &ElementId, window: &mut Window, cx: &mut App) -> Option<Entity<ControlMotion>> {
    if cx.reduce_motion() || !cx.try_global::<Enabled>().is_some_and(|setting| setting.0) { return None; }
    Some(window.use_keyed_state(key(id, "control-motion"), cx, |_, _| ControlMotion::default()))
}

pub(super) fn pressed_content(content: impl IntoElement, id: &ElementId, pressed: bool) -> AnyElement {
    div().relative().size_full().min_w_0().child(content).with_spring(
        key(id, "press-spring"),
        SpringAnimation::new(SpringConfig::new(1600., 80., 1.)).to(if pressed { 1.0f32 } else { 0.0 }),
        |element, phase| element.opacity(1. - 0.06 * phase.clamp(0., 1.)),
    ).into_any_element()
}
