// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Native Slideshow Runtime & Animation Timeline (GearPresentation 2.0, §20 & §21).
//!
//! Zero busy-loop when idle: `needs_animation_frame()` returns `false` unless an effect
//! is actively interpolating!

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimationEffectKind {
    EntranceFade,
    EntranceAppear,
    ExitFade,
    EmphasisPulse,
    MotionPath { dx_emu: i64, dy_emu: i64 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlideAnimationEntry {
    pub xml_shape_id: u32,
    pub kind: AnimationEffectKind,
    pub delay_ms: u32,
    pub duration_ms: u32,
    pub on_click: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlideshowState {
    Stopped,
    Running,
    Finished,
}

#[derive(Clone, Debug)]
pub struct SlideshowSession {
    pub state: SlideshowState,
    pub slide_count: usize,
    pub current_slide: usize,
    pub animations: Vec<SlideAnimationEntry>,
    pub completed_click_steps: usize,
    pub active_elapsed_ms: u32,
    pub animating: bool,
}

impl SlideshowSession {
    pub fn new(slide_count: usize) -> Self {
        Self {
            state: SlideshowState::Stopped,
            slide_count,
            current_slide: 0,
            animations: Vec::new(),
            completed_click_steps: 0,
            active_elapsed_ms: 0,
            animating: false,
        }
    }

    pub fn start_from_first(&mut self) {
        self.start_from_slide(0);
    }

    pub fn start_from_slide(&mut self, index: usize) {
        if self.slide_count == 0 {
            self.state = SlideshowState::Finished;
            return;
        }
        self.current_slide = index.min(self.slide_count - 1);
        self.state = SlideshowState::Running;
        self.completed_click_steps = 0;
        self.active_elapsed_ms = 0;
        self.animating = false;
    }

    pub fn set_slide_animations(&mut self, animations: Vec<SlideAnimationEntry>) {
        self.animations = animations;
        self.completed_click_steps = 0;
        self.active_elapsed_ms = 0;
        self.animating = false;
    }

    /// Advances either the next on-click animation step OR the next slide.
    pub fn next(&mut self) {
        if self.state != SlideshowState::Running {
            return;
        }
        let click_steps = self.animations.iter().filter(|a| a.on_click).count();
        if self.completed_click_steps < click_steps {
            self.completed_click_steps += 1;
            self.active_elapsed_ms = 0;
            self.animating = true;
            return;
        }
        if self.current_slide + 1 < self.slide_count {
            self.current_slide += 1;
            self.animations.clear();
            self.completed_click_steps = 0;
            self.active_elapsed_ms = 0;
            self.animating = false;
        } else {
            self.state = SlideshowState::Finished;
            self.animating = false;
        }
    }

    pub fn prev(&mut self) {
        if self.state == SlideshowState::Stopped {
            return;
        }
        self.state = SlideshowState::Running;
        self.current_slide = self.current_slide.saturating_sub(1);
        self.completed_click_steps = 0;
        self.active_elapsed_ms = 0;
        self.animating = false;
    }

    pub fn jump_to(&mut self, index: usize) {
        if self.slide_count == 0 {
            return;
        }
        self.state = SlideshowState::Running;
        self.current_slide = index.min(self.slide_count - 1);
        self.completed_click_steps = 0;
        self.active_elapsed_ms = 0;
        self.animating = false;
    }

    pub fn exit(&mut self) {
        self.state = SlideshowState::Stopped;
        self.animating = false;
    }

    /// Returns `false` when no animation is running (zero busy-loop guarantee, §21!).
    pub fn needs_animation_frame(&self) -> bool {
        self.state == SlideshowState::Running && self.animating
    }

    /// Advances active animation clock by `delta_ms`, returning normalized progress `0.0..=1.0`.
    pub fn tick(&mut self, delta_ms: u32) -> f32 {
        if !self.needs_animation_frame() {
            return 1.0;
        }
        self.active_elapsed_ms = self.active_elapsed_ms.saturating_add(delta_ms);
        let active_anim = self
            .animations
            .iter()
            .filter(|a| a.on_click)
            .nth(self.completed_click_steps.saturating_sub(1));
        let Some(anim) = active_anim else {
            self.animating = false;
            return 1.0;
        };
        let total = anim.delay_ms.saturating_add(anim.duration_ms).max(1);
        if self.active_elapsed_ms >= total {
            self.animating = false;
            return 1.0;
        }
        if self.active_elapsed_ms <= anim.delay_ms {
            return 0.0;
        }
        let prog = (self.active_elapsed_ms - anim.delay_ms) as f32 / anim.duration_ms.max(1) as f32;
        prog.clamp(0.0, 1.0)
    }
}
