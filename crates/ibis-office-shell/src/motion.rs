// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! Shared right-pane opening and deferred-close lifecycle.

use std::time::Duration;

use gpui_kit::*;

use crate::editor::SlideEditor;


#[derive(Default)]
pub(crate) struct InteractionMotion {
    pub(crate) pane_closing: Option<(&'static str, String, crate::chrome::Handler)>,
    pub(crate) pane_title: String,
    pane_generation: u64,
}

impl SlideEditor {
    pub fn toggle_outline_motion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.outline_transition = self.outline_transition.wrapping_add(1);
        let generation = self.outline_transition;
        if self.outline_closing {
            self.outline_closing = false;
            self.outline_open = true;
        } else if self.outline_open && !cx.reduce_motion() {
            self.outline_closing = true;
            self.focus_handle.focus(window, cx);
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(360)).await;
                let _ = this.update(cx, |this, cx| {
                    if this.outline_transition == generation {
                        this.outline_open = false;
                        this.outline_closing = false;
                        cx.notify();
                    }
                });
            }).detach();
        } else {
            self.outline_open = !self.outline_open;
            self.outline_closing = false;
        }
        cx.notify();
    }

    pub(crate) fn cancel_pane_close(&mut self) {
        self.motion.pane_generation = self.motion.pane_generation.wrapping_add(1);
        self.motion.pane_closing = None;
    }

    pub(crate) fn animate_pane_toggle(&mut self, id: &'static str, open: bool, action: crate::chrome::Handler, window: &mut Window, cx: &mut Context<Self>) {
        let reversing = self.motion.pane_closing.as_ref().is_some_and(|pending| pending.0 == id || open && pending.1 == self.motion.pane_title);
        self.cancel_pane_close();
        if reversing { cx.notify(); return; }
        if self.ai.as_ref().is_some_and(|ai| ai.visible || ai.closing) {
            self.reveal_format_pane();
            if !open { action(self, window, cx); }
            cx.notify();
            return;
        }
        if !open || cx.reduce_motion() {
            action(self, window, cx);
            cx.notify();
            return;
        }
        let generation = self.motion.pane_generation;
        self.motion.pane_closing = Some((id, self.motion.pane_title.clone(), action));
        self.focus_handle.focus(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(360)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.motion.pane_generation == generation {
                    if let Some((_, _, action)) = this.motion.pane_closing.take() { action(this, window, cx); }
                    cx.notify();
                }
            });
        }).detach();
        cx.notify();
    }

}
