// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! `gear-presentation` 2.0 — Independent Native PowerPoint Runtime, GPU Canvas, Interactive
//! Command Engine, Keyboard Shortcut Dispatcher, and Native Slideshow & Animation Engine.
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO direct or transitive `ibis-*` dependencies.

pub mod canvas;
pub mod session;
pub mod shortcuts;
pub mod slideshow;

#[cfg(test)]
mod tests;

pub use canvas::{SlideCanvasCommand, SlideDisplayList, render_slide_to_display_list};
pub use session::{NativePresentationSession, PresentationCommand};
pub use shortcuts::{PptShortcutAction, PptShortcutModifiers, resolve_ppt_shortcut};
pub use slideshow::{
    AnimationEffectKind, SlideAnimationEntry, SlideshowSession, SlideshowState,
};
