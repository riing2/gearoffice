//! Smooth horizontal caret motion, without delaying text or changing hit testing.
use gpui_kit::*;

#[derive(IntoElement)]
pub(crate) struct DocumentCaret {
    pub child: Div,
    pub x: f32,
    pub y: f32,
    pub height: f32,
    pub horizontal: bool,
    pub page: usize,
    pub top_pane: bool,
    pub activity: String,
    pub focus: FocusHandle,
}

fn nearby(previous: (f32, f32, f32), current: (f32, f32, f32)) -> bool {
    (previous.1 - current.1).abs() < 0.5
        && (previous.2 - current.2).abs() < 0.5
        && (previous.0 - current.0).abs() <= (current.2 * 3.).max(48.)
}

impl RenderOnce for DocumentCaret {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let current = (self.x, self.y, self.height);
        let id = format!("document-caret-{}-{}", self.page, self.top_pane);
        let history = window.use_keyed_state(SharedString::from(format!("{id}-position")), cx, |_, _| current);
        let animate = self.horizontal && !cx.reduce_motion() && nearby(*history.read(cx), current);
        history.update(cx, |previous, _| *previous = current);
        let visible = self.focus.is_focused(window) && crate::shell::caret::visible(self.activity, window, cx);
        self.child.opacity(if visible { 1. } else { 0. }).with_spring(
            SharedString::from(id),
            SpringAnimation::new(SpringConfig::new(2500., 100., 1.))
                .to(self.x).with_epsilon(0.2)
                .playback(if animate { SpringPlayback::Running } else { SpringPlayback::Completed }),
            move |element, x| if self.horizontal { element.left(px(x)) } else { element },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::nearby;
    #[test]
    fn only_short_movements_on_the_same_line_slide() {
        assert!(nearby((10., 20., 16.), (22., 20., 16.)));
        assert!(!nearby((10., 20., 16.), (300., 20., 16.)));
        assert!(!nearby((10., 20., 16.), (22., 40., 16.)));
        assert!(!nearby((10., 20., 16.), (22., 20., 24.)));
    }
}
