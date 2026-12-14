// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! 120fps macOS Core Animation-style spring physics & canvas scroll/zoom motion.
//!
//! - [`SpringAnimator`]: Damped harmonic oscillator (`mass`, `stiffness`, `damping`, `velocity`)
//!   with `dt.min(0.033)` clamping, sub-stepped semi-implicit Euler integration for stability
//!   from 30Hz to 240Hz, mid-flight interruption support, and strict zero-idle settling.
//! - [`PopoverMotion`]: Apple-style `0.95 -> 1.0` scale + opacity pop-in with subtle overshoot.
//! - [`RubberBandScroll`]: Sub-pixel inertial scrolling + asymptotic elastic rubber-band
//!   overscroll at document/spreadsheet boundaries.
//! - [`SmoothZoomState`]: Focal-point-anchored smooth zoom controller for `Cmd/Ctrl + Scroll`
//!   and trackpad pinch across `.docx`, `.xlsx`, and `.pptx` canvases.

use gpui_kit::{Pixels, Point};

use crate::clock::Instant;

/// Maximum per-frame delta time (33ms ≈ 30fps floor) to prevent slow-motion or
/// instability on low-end GPUs or backgrounded windows.
pub const MAX_DT_SECS: f32 = 0.033;

/// Internal physics sub-step ceiling (1/240s) for unconditional stability even with stiff springs.
const SUBSTEP_DT_SECS: f32 = 1.0 / 240.0;

/// Apple UIScrollView / NSScrollView rubber-band resistance constant.
const RUBBER_BAND_COEFF: f32 = 0.55;

/// Physical parameters for a damped harmonic oscillator.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringParams {
    pub mass: f32,
    pub stiffness: f32,
    pub damping: f32,
    pub epsilon: f32,
}

impl SpringParams {
    pub const fn new(mass: f32, stiffness: f32, damping: f32, epsilon: f32) -> Self {
        Self { mass, stiffness, damping, epsilon }
    }

    /// Snappy, critically-damped macOS Inspector / Sidebar drawer preset.
    pub const fn inspector() -> Self {
        Self::new(1.0, 420.0, 34.0, 0.01)
    }

    /// Apple-style floating Popover / Dropdown pop-in with subtle overshoot (`0.95 -> 1.0`).
    pub const fn popover() -> Self {
        Self::new(1.0, 520.0, 30.0, 0.005)
    }

    /// Fluid sliding active-tab indicator preset.
    pub const fn tab_indicator() -> Self {
        Self::new(1.0, 460.0, 34.0, 0.01)
    }

    /// Liquid-smooth macOS-tuned focal-point canvas zoom preset (stiffness=210, damping=22, mass=1).
    pub const fn canvas_zoom() -> Self {
        Self::new(1.0, 210.0, 22.0, 0.001)
    }

    /// Crisp critically-damped 60–120fps smooth scroll preset (stiffness=260, damping=32.5, mass=1, ζ≈1.01 — fast stop, gentle inertia, zero overshoot).
    pub const fn canvas_scroll() -> Self {
        Self::new(1.0, 260.0, 32.5, 0.25)
    }

    /// Elastic boundary rubber-band snap-back preset.
    pub const fn rubber_band() -> Self {
        Self::new(1.0, 280.0, 28.0, 0.01)
    }
}

/// Interruptible 1D damped harmonic oscillator with `dt` clamping and zero-idle settling.
#[derive(Clone, Debug)]
pub struct SpringAnimator {
    value: f32,
    target: f32,
    velocity: f32,
    params: SpringParams,
    last_tick: Option<Instant>,
    settled: bool,
}

impl SpringAnimator {
    /// Creates a settled spring positioned at `initial`.
    pub fn new(initial: f32, params: SpringParams) -> Self {
        Self {
            value: initial,
            target: initial,
            velocity: 0.0,
            params,
            last_tick: None,
            settled: true,
        }
    }

    /// Creates an active spring starting at `from` with `initial_velocity` heading toward `to`.
    pub fn with_velocity(from: f32, to: f32, initial_velocity: f32, params: SpringParams) -> Self {
        let mut spring = Self::new(from, params);
        spring.velocity = initial_velocity;
        spring.set_target(to);
        spring
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    pub fn velocity(&self) -> f32 {
        self.velocity
    }

    pub fn is_animating(&self) -> bool {
        !self.settled
    }

    /// Updates the target mid-flight while preserving current position and velocity.
    pub fn set_target(&mut self, target: f32) {
        self.target = target;
        if (self.value - self.target).abs() < self.params.epsilon
            && self.velocity.abs() < self.params.epsilon * 2.0
        {
            self.value = self.target;
            self.velocity = 0.0;
            self.settled = true;
            self.last_tick = None;
        } else {
            self.settled = false;
            if self.last_tick.is_none() {
                self.last_tick = Some(Instant::now());
            }
        }
    }

    /// Immediately jumps to `target` and stops animating (used when Reduce Motion is enabled).
    pub fn snap_to(&mut self, target: f32) {
        self.value = target;
        self.target = target;
        self.velocity = 0.0;
        self.settled = true;
        self.last_tick = None;
    }

    /// Advances the spring using wall-clock elapsed time since the previous tick, clamped to [`MAX_DT_SECS`].
    /// Returns `true` if another animation frame is needed, or `false` once settled (zero idle GPU usage).
    pub fn tick_now(&mut self) -> bool {
        if self.settled {
            return false;
        }
        let now = Instant::now();
        let dt = match self.last_tick {
            Some(prev) => prev.elapsed().as_secs_f32(),
            None => 1.0 / 120.0,
        };
        self.last_tick = Some(now);
        self.step(dt)
    }

    /// Advances the spring by `dt` seconds (clamped to [`MAX_DT_SECS`]).
    /// Returns `true` while still in motion, `false` when settled within `epsilon`.
    pub fn step(&mut self, dt: f32) -> bool {
        if self.settled {
            return false;
        }
        if !dt.is_finite() || !self.value.is_finite() || !self.target.is_finite() || !self.velocity.is_finite() {
            let safe = if self.target.is_finite() { self.target } else { 1.0 };
            self.value = safe;
            self.target = safe;
            self.velocity = 0.0;
            self.settled = true;
            self.last_tick = None;
            return false;
        }
        let mut remaining = dt.clamp(0.0, MAX_DT_SECS);
        if remaining == 0.0 {
            return true;
        }
        let mass = self.params.mass.max(0.001);
        let k = self.params.stiffness;
        let c = self.params.damping;

        while remaining > 0.0 {
            let h = remaining.min(SUBSTEP_DT_SECS);
            let displacement = self.value - self.target;
            let force = -k * displacement - c * self.velocity;
            let accel = force / mass;
            self.velocity += accel * h;
            self.value += self.velocity * h;
            remaining -= h;
        }

        if !self.value.is_finite() || !self.velocity.is_finite() {
            self.value = self.target;
            self.velocity = 0.0;
            self.settled = true;
            self.last_tick = None;
            return false;
        }

        if (self.value - self.target).abs() < self.params.epsilon
            && self.velocity.abs() < self.params.epsilon * 2.0
        {
            self.value = self.target;
            self.velocity = 0.0;
            self.settled = true;
            self.last_tick = None;
            false
        } else {
            true
        }
    }
}

/// Apple-style floating Popover / Dropdown spring (`0.95 -> 1.0` scale + opacity + subtle lift).
#[derive(Clone, Debug)]
pub struct PopoverMotion {
    spring: SpringAnimator,
}

impl PopoverMotion {
    pub fn open(reduce_motion: bool) -> Self {
        let mut spring = SpringAnimator::new(0.0, SpringParams::popover());
        if reduce_motion {
            spring.snap_to(1.0);
        } else {
            spring.set_target(1.0);
        }
        Self { spring }
    }

    /// Advances the popover animation and returns `(scale, opacity, y_offset_px, still_animating)`.
    pub fn tick(&mut self, reduce_motion: bool) -> (f32, f32, f32, bool) {
        if reduce_motion {
            self.spring.snap_to(1.0);
            return (1.0, 1.0, 0.0, false);
        }
        let active = self.spring.tick_now();
        let p = self.spring.value();
        let scale = 0.95 + 0.05 * p;
        let opacity = p.clamp(0.0, 1.0);
        let y_offset = (1.0 - p.clamp(0.0, 1.05)) * -4.0;
        (scale, opacity, y_offset, active)
    }
}

/// Sub-pixel inertial scroll + macOS elastic rubber-band overscroll physics.
#[derive(Clone, Debug)]
pub struct RubberBandScroll {
    pub offset: f32,
    pub velocity: f32,
    snap_spring: SpringAnimator,
    coasting: bool,
}

impl Default for RubberBandScroll {
    fn default() -> Self {
        Self::new()
    }
}

impl RubberBandScroll {
    pub fn new() -> Self {
        Self {
            offset: 0.0,
            velocity: 0.0,
            snap_spring: SpringAnimator::new(0.0, SpringParams::rubber_band()),
            coasting: false,
        }
    }

    /// Apple asymptotic rubber-band curve: pulls smoothly with increasing resistance at boundaries.
    pub fn rubber_band_offset(overscroll: f32, viewport_extent: f32) -> f32 {
        let dim = viewport_extent.max(1.0);
        let abs = overscroll.abs();
        let damped = (abs * RUBBER_BAND_COEFF * dim) / (dim + RUBBER_BAND_COEFF * abs);
        damped.copysign(overscroll)
    }

    /// Begins inertial coasting after a drag/trackpad release.
    pub fn start_coast(&mut self, current_offset: f32, initial_velocity: f32) {
        self.offset = current_offset;
        self.velocity = initial_velocity;
        self.coasting = initial_velocity.abs() > 1.0;
    }

    /// Steps inertial scrolling and elastic boundary snap-back within `[min_offset, max_offset]`.
    /// Returns `true` while still moving, `false` when completely at rest (zero idle frames).
    pub fn step(&mut self, dt: f32, min_offset: f32, max_offset: f32, viewport_extent: f32) -> bool {
        let clamped_dt = dt.clamp(0.0, MAX_DT_SECS);
        if self.coasting {
            let decay = 0.95_f32.powf(clamped_dt * 60.0);
            self.offset += self.velocity * clamped_dt;
            self.velocity *= decay;

            if self.offset < min_offset || self.offset > max_offset {
                let bound = self.offset.clamp(min_offset, max_offset);
                let overscroll = self.offset - bound;
                self.offset = bound + Self::rubber_band_offset(overscroll, viewport_extent);
                self.snap_spring = SpringAnimator::with_velocity(
                    self.offset,
                    bound,
                    self.velocity * 0.35,
                    SpringParams::rubber_band(),
                );
                self.coasting = false;
                self.velocity = 0.0;
                return self.snap_spring.step(clamped_dt);
            }

            if self.velocity.abs() < 0.5 {
                self.velocity = 0.0;
                self.coasting = false;
                return false;
            }
            return true;
        }

        if self.snap_spring.is_animating() {
            let active = self.snap_spring.step(clamped_dt);
            self.offset = self.snap_spring.value();
            return active;
        }
        false
    }
}

/// Focal-point-anchored smooth spring zoom state for `SlideEditor` across `.docx`, `.xlsx`, `.pptx`.
#[derive(Clone, Debug)]
pub struct SmoothZoomState {
    spring: SpringAnimator,
    anchor: Option<Point<Pixels>>,
}

impl Default for SmoothZoomState {
    fn default() -> Self {
        Self::new(1.0)
    }
}

impl SmoothZoomState {
    pub fn new(initial_zoom: f32) -> Self {
        Self {
            spring: SpringAnimator::new(initial_zoom, SpringParams::canvas_zoom()),
            anchor: None,
        }
    }

    pub fn is_animating(&self) -> bool {
        self.spring.is_animating()
    }

    /// Sets a new smooth zoom target anchored at `anchor`, preserving mid-flight velocity.
    /// Rejects non-finite inputs and clamps strictly to `[MIN_ZOOM, MAX_ZOOM]`.
    pub fn zoom_to(&mut self, current_zoom: f32, target_zoom: f32, anchor: Option<Point<Pixels>>) {
        let min_z = crate::editor::MIN_ZOOM;
        let max_z = crate::editor::MAX_ZOOM;
        let safe_current = if current_zoom.is_finite() && current_zoom > 0.0 {
            current_zoom.clamp(min_z, max_z)
        } else {
            1.0
        };
        let safe_target = if target_zoom.is_finite() && target_zoom > 0.0 {
            target_zoom.clamp(min_z, max_z)
        } else {
            safe_current
        };
        if !self.spring.is_animating() {
            self.spring.snap_to(safe_current);
        }
        self.anchor = anchor;
        self.spring.set_target(safe_target);
    }

    /// Returns the effective target zoom (for compounding consecutive wheel notches).
    pub fn target_zoom(&self, fallback_current: f32) -> f32 {
        let min_z = crate::editor::MIN_ZOOM;
        let max_z = crate::editor::MAX_ZOOM;
        let raw = if self.spring.is_animating() {
            self.spring.target()
        } else {
            fallback_current
        };
        if raw.is_finite() && raw > 0.0 {
            raw.clamp(min_z, max_z)
        } else {
            1.0
        }
    }

    /// Immediately cancels any in-flight zoom animation (e.g., when user drags the slider directly).
    pub fn cancel(&mut self, current_zoom: f32) {
        let min_z = crate::editor::MIN_ZOOM;
        let max_z = crate::editor::MAX_ZOOM;
        let safe = if current_zoom.is_finite() && current_zoom > 0.0 {
            current_zoom.clamp(min_z, max_z)
        } else {
            1.0
        };
        self.spring.snap_to(safe);
        self.anchor = None;
    }

    /// Advances the zoom spring for one frame; returns `Some((new_zoom, anchor, still_animating))`.
    pub fn tick(&mut self) -> Option<(f32, Option<Point<Pixels>>, bool)> {
        if !self.spring.is_animating() {
            return None;
        }
        let min_z = crate::editor::MIN_ZOOM;
        let max_z = crate::editor::MAX_ZOOM;
        let active = self.spring.tick_now();
        let raw_zoom = self.spring.value();
        let zoom = if raw_zoom.is_finite() && raw_zoom > 0.0 {
            raw_zoom.clamp(min_z, max_z)
        } else {
            self.spring.snap_to(1.0);
            self.anchor = None;
            return Some((1.0, None, false));
        };
        let anchor = self.anchor;
        if !active {
            self.anchor = None;
        }
        Some((zoom, anchor, active))
    }
}

/// **P0 Single-Driver Subpixel Smooth Scroll Controller** (Word / Edge PDF feel):
/// - Mouse wheel (`Lines`): exponential critically-damped response with `TAU = 0.062s`
///   reaching 90% of target distance in ~143ms (within 120–180ms), natural stop,
///   exact `f64` subpixel accumulation (zero per-frame rounding), and instant zero-hitch
///   direction reversal.
/// - Precision Touchpad (`Pixels`): bypasses this controller for 1:1 direct pixel tracking.
/// - Single vsync animation driver (`pump_scheduled`): coalesces multiple wheel events per
///   frame and guarantees at most ONE `on_next_frame` pump is active (never double-ticked).
#[derive(Clone, Debug)]
pub struct SmoothScrollState {
    cur_x: f64,
    cur_y: f64,
    target_x: f64,
    target_y: f64,
    last_tick: Option<Instant>,
    active: bool,
    pump_scheduled: bool,
    /// Last vertical scroll direction: `-1` = scrolling up (toward top), `+1` = scrolling down, `0` = idle.
    dir_y: i8,
}

impl Default for SmoothScrollState {
    fn default() -> Self {
        Self::new()
    }
}

impl SmoothScrollState {
    /// Time constant (seconds): `1 - exp(-0.143 / 0.062) = 90.0%` distance in 143ms.
    const TAU_SECS: f64 = 0.062;
    /// Stop threshold in logical pixels (zero idle frames once settled).
    const SETTLE_EPS_PX: f64 = 0.15;

    pub fn new() -> Self {
        Self {
            cur_x: 0.0,
            cur_y: 0.0,
            target_x: 0.0,
            target_y: 0.0,
            last_tick: None,
            active: false,
            pump_scheduled: false,
            dir_y: 0,
        }
    }

    pub fn is_animating(&self) -> bool {
        self.active
    }

    pub fn is_pump_scheduled(&self) -> bool {
        self.pump_scheduled
    }

    pub fn set_pump_scheduled(&mut self, scheduled: bool) {
        self.pump_scheduled = scheduled;
    }

    /// Last vertical scroll direction (`+1` = down / deeper pages, `-1` = up / earlier pages, `0` = idle).
    pub fn scroll_direction_y(&self) -> i8 {
        self.dir_y
    }

    /// Last subpixel offset produced by this controller (used to detect external scrollbar drags).
    pub fn current_offset(&self) -> Point<Pixels> {
        gpui_kit::point(gpui_kit::px(self.cur_x as f32), gpui_kit::px(self.cur_y as f32))
    }

    /// Coalesces a wheel delta onto the target offset with exact subpixel precision and
    /// instantaneous direction reversal. Returns `true` if animation is active.
    pub fn add_delta(
        &mut self,
        current: Point<Pixels>,
        delta: Point<Pixels>,
        min_offset: Point<Pixels>,
        max_offset: Point<Pixels>,
    ) -> bool {
        let (cx, cy) = (f32::from(current.x) as f64, f32::from(current.y) as f64);
        let (dx, dy) = (f32::from(delta.x) as f64, f32::from(delta.y) as f64);
        let (min_x, min_y) = (f32::from(min_offset.x) as f64, f32::from(min_offset.y) as f64);
        let (max_x, max_y) = (f32::from(max_offset.x) as f64, f32::from(max_offset.y) as f64);
        if !cx.is_finite()
            || !cy.is_finite()
            || !dx.is_finite()
            || !dy.is_finite()
            || !min_x.is_finite()
            || !min_y.is_finite()
            || !max_x.is_finite()
            || !max_y.is_finite()
            || min_x > max_x
            || min_y > max_y
        {
            return false;
        }
        if !self.active {
            self.cur_x = cx.clamp(min_x, max_x);
            self.cur_y = cy.clamp(min_y, max_y);
            self.target_x = self.cur_x;
            self.target_y = self.cur_y;
            self.last_tick = Some(Instant::now());
        } else {
            // Instant zero-hitch direction reversal: drop remaining opposite-direction target!
            if dx != 0.0 && (self.target_x - self.cur_x) * dx < 0.0 {
                self.target_x = self.cur_x;
            }
            if dy != 0.0 && (self.target_y - self.cur_y) * dy < 0.0 {
                self.target_y = self.cur_y;
            }
        }
        if dy < 0.0 {
            self.dir_y = 1; // offset becomes more negative -> scrolling down to later pages
        } else if dy > 0.0 {
            self.dir_y = -1; // offset becomes less negative -> scrolling up to earlier pages
        }
        self.target_x = (self.target_x + dx).clamp(min_x, max_x);
        self.target_y = (self.target_y + dy).clamp(min_y, max_y);
        let rem = (self.target_x - self.cur_x).abs().max((self.target_y - self.cur_y).abs());
        self.active = rem > Self::SETTLE_EPS_PX;
        if !self.active {
            self.cur_x = self.target_x;
            self.cur_y = self.target_y;
            self.last_tick = None;
        }
        self.active
    }

    /// Immediately cancels any in-flight smooth scroll (e.g. on touchpad 1:1, zoom, or scrollbar drag).
    pub fn cancel(&mut self, current: Point<Pixels>) {
        let cx = f32::from(current.x) as f64;
        let cy = f32::from(current.y) as f64;
        self.cur_x = if cx.is_finite() { cx } else { 0.0 };
        self.cur_y = if cy.is_finite() { cy } else { 0.0 };
        self.target_x = self.cur_x;
        self.target_y = self.cur_y;
        self.last_tick = None;
        self.active = false;
    }

    /// Advances the subpixel scroll controller by one vsync frame using actual elapsed `dt`.
    /// Returns `Some((next_offset, still_animating))`.
    pub fn tick(
        &mut self,
        min_offset: Point<Pixels>,
        max_offset: Point<Pixels>,
    ) -> Option<(Point<Pixels>, bool)> {
        if !self.active {
            return None;
        }
        let (min_x, min_y) = (f32::from(min_offset.x) as f64, f32::from(min_offset.y) as f64);
        let (max_x, max_y) = (f32::from(max_offset.x) as f64, f32::from(max_offset.y) as f64);
        if !min_x.is_finite()
            || !min_y.is_finite()
            || !max_x.is_finite()
            || !max_y.is_finite()
            || min_x > max_x
            || min_y > max_y
        {
            self.active = false;
            self.last_tick = None;
            return None;
        }
        let now = Instant::now();
        let dt = match self.last_tick {
            Some(prev) => prev.elapsed().as_secs_f64().clamp(0.001, MAX_DT_SECS as f64),
            None => 1.0 / 120.0,
        };
        self.last_tick = Some(now);
        self.step_dt(dt, min_x, max_x, min_y, max_y)
    }

    /// Deterministic step helper for unit/benchmark tests (advances by exact `dt` seconds).
    pub fn step_dt(
        &mut self,
        dt: f64,
        min_x: f64,
        max_x: f64,
        min_y: f64,
        max_y: f64,
    ) -> Option<(Point<Pixels>, bool)> {
        if !self.active {
            return None;
        }
        self.target_x = self.target_x.clamp(min_x, max_x);
        self.target_y = self.target_y.clamp(min_y, max_y);
        let alpha = 1.0 - (-dt / Self::TAU_SECS).exp();
        self.cur_x = (self.cur_x + (self.target_x - self.cur_x) * alpha).clamp(min_x, max_x);
        self.cur_y = (self.cur_y + (self.target_y - self.cur_y) * alpha).clamp(min_y, max_y);
        let rem_x = (self.target_x - self.cur_x).abs();
        let rem_y = (self.target_y - self.cur_y).abs();
        if rem_x <= Self::SETTLE_EPS_PX && rem_y <= Self::SETTLE_EPS_PX {
            self.cur_x = self.target_x;
            self.cur_y = self.target_y;
            self.active = false;
            self.last_tick = None;
            return Some((
                gpui_kit::point(gpui_kit::px(self.cur_x as f32), gpui_kit::px(self.cur_y as f32)),
                false,
            ));
        }
        Some((
            gpui_kit::point(gpui_kit::px(self.cur_x as f32), gpui_kit::px(self.cur_y as f32)),
            true,
        ))
    }
}

/// Smooth spring-following cursor halo state with automatic idle fade-out (zero idle frames).
#[derive(Clone, Debug)]
pub struct SmoothCursorState {
    x: SpringAnimator,
    y: SpringAnimator,
    initialized: bool,
    alpha: f32,
    last_move: Option<Instant>,
    last_tick: Option<Instant>,
}

impl Default for SmoothCursorState {
    fn default() -> Self {
        Self::new()
    }
}

impl SmoothCursorState {
    pub fn new() -> Self {
        let params = SpringParams {
            mass: 1.0,
            stiffness: 340.0,
            damping: 35.0,
            epsilon: 0.2,
        };
        Self {
            x: SpringAnimator::new(0.0, params),
            y: SpringAnimator::new(0.0, params),
            initialized: false,
            alpha: 0.0,
            last_move: None,
            last_tick: None,
        }
    }

    /// Updates the target pointer position; returns `true` when animation should tick.
    pub fn set_target(&mut self, pos: Point<Pixels>) -> bool {
        let tx = f32::from(pos.x);
        let ty = f32::from(pos.y);
        if !tx.is_finite() || !ty.is_finite() {
            return false;
        }
        if !self.initialized {
            self.x.snap_to(tx);
            self.y.snap_to(ty);
            self.initialized = true;
        } else {
            self.x.set_target(tx);
            self.y.set_target(ty);
        }
        self.last_move = Some(Instant::now());
        true
    }

    /// Advances the pointer glide spring and idle fade-out.
    /// Returns `Some((position, opacity, still_animating))` when visible.
    pub fn tick(&mut self) -> Option<(Point<Pixels>, f32, bool)> {
        if !self.initialized {
            return None;
        }
        let now = Instant::now();
        let dt: f32 = self
            .last_tick
            .map(|prev| prev.elapsed().as_secs_f32().clamp(0.0, MAX_DT_SECS))
            .unwrap_or(1.0 / 60.0);
        self.last_tick = Some(now);

        let moving = self.x.tick_now() | self.y.tick_now();
        let idle_secs: f32 = self
            .last_move
            .map(|t| t.elapsed().as_secs_f32())
            .unwrap_or(1.0);

        let target_alpha: f32 = if idle_secs < 0.28 || moving { 1.0 } else { 0.0 };
        let fade_speed: f32 = if target_alpha > self.alpha { 14.0 } else { 5.5 };
        self.alpha += (target_alpha - self.alpha) * (fade_speed * dt).clamp(0.0, 1.0);
        if (self.alpha - target_alpha).abs() < 0.015 {
            self.alpha = target_alpha;
        }

        if self.alpha <= 0.01 && !moving {
            self.last_tick = None;
            return None;
        }
        let still_animating = moving || self.alpha > 0.01;
        Some((gpui_kit::point(gpui_kit::px(self.x.value()), gpui_kit::px(self.y.value())), self.alpha, still_animating))
    }

    /// Current interpolated position and opacity without advancing physics.
    pub fn current(&self) -> Option<(Point<Pixels>, f32)> {
        if !self.initialized || self.alpha <= 0.01 {
            return None;
        }
        Some((gpui_kit::point(gpui_kit::px(self.x.value()), gpui_kit::px(self.y.value())), self.alpha))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_settles_to_zero_idle_and_clamps_large_dt() {
        let mut spring = SpringAnimator::new(0.0, SpringParams::inspector());
        spring.set_target(300.0);
        assert!(spring.is_animating());

        // Simulate low-end 15fps stalls (0.2s frames) — must clamp dt and never explode.
        let mut steps = 0;
        while spring.step(0.20) && steps < 200 {
            assert!(spring.value().is_finite());
            steps += 1;
        }
        assert!(!spring.is_animating(), "spring must strictly settle for zero idle GPU");
        assert_eq!(spring.value(), 300.0);
        assert_eq!(spring.velocity(), 0.0);
    }

    #[test]
    fn spring_preserves_velocity_on_mid_flight_interruption() {
        let mut spring = SpringAnimator::new(0.0, SpringParams::tab_indicator());
        spring.set_target(200.0);
        for _ in 0..5 {
            spring.step(1.0 / 120.0);
        }
        let vel_before = spring.velocity();
        assert!(vel_before > 0.0);
        spring.set_target(50.0);
        assert_eq!(spring.velocity(), vel_before);
        assert!(spring.is_animating());
    }

    #[test]
    fn rubber_band_is_asymptotic_and_snaps_back() {
        let d1 = RubberBandScroll::rubber_band_offset(100.0, 800.0);
        let d2 = RubberBandScroll::rubber_band_offset(10_000.0, 800.0);
        assert!(d1 > 0.0 && d1 < 100.0);
        assert!(d2 < 800.0, "rubber-band displacement must stay bounded below viewport extent");

        let mut scroll = RubberBandScroll::new();
        scroll.start_coast(-10.0, -500.0);
        let mut ticks = 0;
        while scroll.step(1.0 / 60.0, 0.0, 1000.0, 800.0) && ticks < 300 {
            ticks += 1;
        }
        assert!((scroll.offset - 0.0).abs() < 0.05);
    }
}
