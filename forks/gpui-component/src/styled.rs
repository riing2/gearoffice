pub use crate::component_traits::{Collapsible, Disableable, Selectable};
pub use crate::sizing::{Sizable, Size, StyleSized};
use gpui::{
    App, BoxShadow, Corners, Edges, Hsla, ParentElement, Pixels, StyleRefinement, Styled, Window,
    div, hsla, px,
};
pub use gpui_base::{FocusableExt, RoleOverride, StyledExt, box_shadow, h_flex, v_flex};

use crate::ActiveTheme as _;

const FOCUS_RING_WIDTH: Pixels = px(3.);
const FOCUS_RING_OPACITY: f32 = 0.5;

/// Ink every layer of a surface's shadow carries — the `rgb(0 0 0 / 0.1)`
/// shadcn/ui spends at each elevation.
const SURFACE_SHADOW_INK: f32 = 0.1;

/// Ink of the hairline ring standing in for a popover's border.
///
/// shadcn/ui draws no border on a popup surface at all: its edge is a 1px
/// `rgb(0 0 0 / 0.1)` ring spent as a shadow layer. Because the ring is
/// translucent the shadow shows *through* it, which is what makes the edge read
/// as part of one grounded surface rather than as an outline with a separate
/// shadow below it. An opaque border cannot reproduce that — a border composites
/// over the element's own background, not over the shadow.
const POPOVER_RING_INK: f32 = 0.1;

/// The colour of a popup surface's hairline ring in this theme.
///
/// shadcn spends black on it in light mode and white in dark
/// (`oklch(1 0 0 / 10%)`), so it follows the foreground rather than the border
/// token: a fixed black ring would all but vanish on a dark surface.
///
pub(crate) fn popover_ring(cx: &App) -> Hsla {
    cx.theme().foreground.alpha(POPOVER_RING_INK)
}

/// shadcn/ui's popup surface shadow — a hairline `ring` plus `shadow-md` — at
/// `strength` of its full ink.
///
/// Callers animating a surface in pass a rising `strength`; a resting surface
/// passes `1.0`.
///
/// The two blurred layers use Tailwind's radii **halved**, which is the
/// conversion CSS requires and not a taste adjustment. CSS defines a box
/// shadow's blur radius as twice the gaussian's standard deviation, while GPUI's
/// shader takes the field as the deviation itself (`gaussian(y, sigma)`).
/// Copying Tailwind's `6px` and `4px` across therefore spreads the shadow over
/// twice the distance, which is why [`Styled::shadow_md`] reads as a wide grey
/// haze next to a browser's compact one.
///
/// Measured against shadcn's own render, this lands within a luminance step of
/// it the whole way down the falloff.
///
/// The ring is taken as a colour rather than read from the theme here so that an
/// animation can hold it across frames, where no `App` is in hand.
pub(crate) fn popover_shadow(ring: Hsla, strength: f32) -> Vec<BoxShadow> {
    let strength = strength.clamp(0., 1.);
    let ink = hsla(0., 0., 0., SURFACE_SHADOW_INK * strength);
    vec![
        // The ring, sitting in the 1px band outside the surface. No blur, so it
        // takes the shader's crisp path rather than the gaussian one.
        BoxShadow::new(px(0.), px(0.), ring.alpha(ring.a * strength))
            .blur_radius(px(0.))
            .spread_radius(px(1.)),
        BoxShadow::new(px(0.), px(4.), ink)
            .blur_radius(px(3.))
            .spread_radius(px(-1.)),
        BoxShadow::new(px(0.), px(2.), ink)
            .blur_radius(px(2.))
            .spread_radius(px(-2.)),
    ]
}

/// shadcn/ui's `shadow-lg`, the elevation it lifts a toast to, at `strength` of
/// its full ink.
///
/// A toast sits higher than a popover and is built differently: shadcn gives it
/// a real 1px border rather than the translucent ring it puts on a popup, so
/// there is no ring layer here. Its corner radius is left to the caller.
///
/// The radii are Tailwind's halved, for the reason [`popover_shadow`] explains.
pub(crate) fn toast_shadow(strength: f32) -> Vec<BoxShadow> {
    let ink = hsla(0., 0., 0., SURFACE_SHADOW_INK * strength.clamp(0., 1.));
    vec![
        BoxShadow::new(px(0.), px(10.), ink)
            .blur_radius(px(7.5))
            .spread_radius(px(-3.)),
        BoxShadow::new(px(0.), px(4.), ink)
            .blur_radius(px(3.))
            .spread_radius(px(-4.)),
    ]
}

/// shadcn/ui's `shadow-sm`, the elevation it spends on a control raised out of
/// the container it sits in — the active pill of a segmented tab bar — at full
/// ink.
///
/// Unlike a popover or a toast this surface is not floating over the page: it
/// sits *inside* a trough only a few pixels wider than itself, and that trough
/// clips. Both are reasons to keep the falloff tight — there is no room for a
/// wide one, and a wide one would read as grime against the trough wall rather
/// than as lift.
///
/// The radii are Tailwind's halved, for the reason [`popover_shadow`] explains:
/// CSS defines a box shadow's blur radius as twice the gaussian's standard
/// deviation, while GPUI's shader takes the field as the deviation itself
/// (`gaussian(y, sigma)`). Copying Tailwind's `3px` and `2px` across therefore
/// spreads the shadow over twice the distance, which is why
/// [`Styled::shadow_sm`] leaves a haze around a 24px pill where shadcn draws a
/// compact line.
pub(crate) fn raised_shadow() -> Vec<BoxShadow> {
    let ink = hsla(0., 0., 0., SURFACE_SHADOW_INK);
    vec![
        BoxShadow::new(px(0.), px(1.), ink).blur_radius(px(1.5)),
        BoxShadow::new(px(0.), px(1.), ink)
            .blur_radius(px(1.))
            .spread_radius(px(-1.)),
    ]
}

/// Finished styles that read the theme.
///
/// Separate from [`StyledExt`], which holds neutral helpers that make no
/// visual decisions. Everything here does: it reaches into the theme and
/// produces a specific look, which is why it belongs above the base layer.
pub trait ThemeStyled: Styled + Sized {
    /// Give this element the focus appearance the framework's own controls
    /// use: its border tinted with the focus colour, and the ring outside it.
    ///
    /// The ring is dropped when [`crate::Theme::focus_ring`] is off, leaving
    /// the tinted border — an application whose layout clips its containers can
    /// turn it off rather than finding room for the ring in each of them.
    ///
    /// Calling this turns the ring on; gate it with `when` for the conditions
    /// that decide whether the control shows one at all — its focus state,
    /// [`FocusableExt::focus_ring`], appearance, and so on.
    ///
    /// The ring sits outside the element's border, so an ancestor that clips
    /// its content will cut it off — leave it a few pixels of room, or don't
    /// clip.
    fn focus_ring_style(self, window: &Window, cx: &App) -> Self
    where
        Self: ParentElement;

    /// Give this element the surface, edge, shadow and radius of a popover.
    ///
    /// This is the one surface every popup shares — Popover, PopupMenu, Select,
    /// Combobox, DatePicker and the editor's hover popovers — so they cannot
    /// drift apart. See [`popover_shadow`] for what the shadow is modelled on.
    fn popover_style(self, cx: &App) -> Self;

    /// Round this element as far as its size allows — a circle if it is square,
    /// a pill if it is not — unless the theme squares its corners.
    ///
    /// Use this instead of [`gpui::Styled::rounded_full`] on anything the theme
    /// owns. A hardcoded `rounded_full` survives [`crate::Theme::radius`] being
    /// set to zero, which leaves avatars, badge dots and slider thumbs round in
    /// a UI that is square everywhere else. See [`crate::Theme::radius_full`].
    fn rounded_full_style(self, cx: &App) -> Self {
        self.rounded(cx.theme().radius_full())
    }
}

static GLASS_HUE_BITS: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(214.0_f32.to_bits());

/// Liquid Glass quality tier mirrored from the app shell:
/// `0` = Performance (opaque solid, 0 blur passes),
/// `1` = Balanced (GPU Kawase frosted blur),
/// `2` = Ultra (deep Kawase blur + curved SDF optical refraction + Fresnel rim).
static GLASS_QUALITY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(1);

/// Sets the active document hue (in degrees, 0..360) used to tint Liquid Glass popovers & menus
/// so Word (Blue), Excel (Green), PowerPoint (Coral), and PDF (Rose) stay color-harmonized.
pub fn set_glass_hue_deg(hue_deg: f32) {
    GLASS_HUE_BITS.store(hue_deg.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

/// Returns the active Liquid Glass tint hue in degrees.
pub fn glass_hue_deg() -> f32 {
    f32::from_bits(GLASS_HUE_BITS.load(std::sync::atomic::Ordering::Relaxed))
}

/// Updates the active Liquid Glass quality tier (`0` = Performance, `1` = Balanced, `2` = Ultra).
pub fn set_glass_quality(quality: u8) {
    GLASS_QUALITY.store(quality.min(2), std::sync::atomic::Ordering::Relaxed);
}

/// Returns the active Liquid Glass quality tier (`0`, `1`, or `2`).
pub fn glass_quality() -> u8 {
    GLASS_QUALITY.load(std::sync::atomic::Ordering::Relaxed)
}

impl<T: Styled + Sized> ThemeStyled for T {
    /// Draw the focus ring the framework's own controls use.
    ///
    /// Calling this turns the ring on; gate it with `when` for the conditions
    /// that decide whether the control shows one at all — its focus state,
    /// [`crate::FocusableExt::focus_ring`], appearance, and so on.
    ///
    /// The ring sits outside the element's border, so an ancestor that clips
    /// its content will cut it off — leave it a few pixels of room, or don't
    /// clip.
    fn focus_ring_style(self, window: &Window, cx: &App) -> Self
    where
        Self: ParentElement,
    {
        // The ring is painted outside the border, so a clipping ancestor cuts
        // it off. An application whose layout clips heavily turns it off in the
        // theme and keeps the tinted border, which takes no space.
        if !cx.theme().focus_ring {
            return self.border_color(cx.theme().ring);
        }

        focus_ring(
            self.border_color(cx.theme().ring),
            window,
            cx.theme().ring.alpha(FOCUS_RING_OPACITY),
        )
    }

    fn popover_style(self, cx: &App) -> Self {
        let theme = cx.theme();
        let is_dark = theme.mode.is_dark();
        let h = glass_hue_deg() / 360.0;
        let quality = glass_quality();
        let (a_top, a_bot) = match quality {
            0 => (1.0_f32, 1.0_f32),
            1 => if is_dark { (0.76, 0.72) } else { (0.74, 0.68) },
            _ => if is_dark { (0.62, 0.56) } else { (0.58, 0.48) },
        };
        let glass_bg = if is_dark {
            gpui::linear_gradient(
                145.0,
                gpui::linear_color_stop(gpui::hsla(h, 0.24, 0.20, a_top), 0.0),
                gpui::linear_color_stop(gpui::hsla(h, 0.22, 0.13, a_bot), 1.0),
            )
        } else {
            gpui::linear_gradient(
                145.0,
                gpui::linear_color_stop(gpui::hsla(h, 0.24, 0.99, a_top), 0.0),
                gpui::linear_color_stop(gpui::hsla(h, 0.36, 0.95, a_bot), 1.0),
            )
        };
        let shadows = if quality == 0 {
            vec![gpui::BoxShadow {
                color: gpui::hsla(h, 0.20, 0.10, if is_dark { 0.36 } else { 0.12 }),
                offset: gpui::point(px(0.), px(4.)),
                blur_radius: px(12.),
                spread_radius: px(0.),
                inset: false,
            }]
        } else if is_dark {
            vec![
                gpui::BoxShadow {
                    color: gpui::hsla(h, 0.35, 0.04, 0.52),
                    offset: gpui::point(px(0.), px(14.)),
                    blur_radius: px(32.),
                    spread_radius: px(-2.),
                    inset: false,
                },
                gpui::BoxShadow {
                    color: gpui::hsla(h, 0.30, 0.04, 0.34),
                    offset: gpui::point(px(0.), px(2.)),
                    blur_radius: px(6.),
                    spread_radius: px(0.),
                    inset: false,
                },
                gpui::BoxShadow {
                    color: gpui::hsla(h, 0.45, 0.78, 0.28),
                    offset: gpui::point(px(0.), px(0.)),
                    blur_radius: px(0.),
                    spread_radius: px(1.),
                    inset: false,
                },
            ]
        } else {
            vec![
                gpui::BoxShadow {
                    color: gpui::hsla(h, 0.36, 0.14, 0.16),
                    offset: gpui::point(px(0.), px(14.)),
                    blur_radius: px(32.),
                    spread_radius: px(-2.),
                    inset: false,
                },
                gpui::BoxShadow {
                    color: gpui::hsla(h, 0.30, 0.12, 0.09),
                    offset: gpui::point(px(0.), px(2.)),
                    blur_radius: px(6.),
                    spread_radius: px(0.),
                    inset: false,
                },
                gpui::BoxShadow {
                    color: gpui::hsla(0.0, 0.0, 1.0, if quality >= 2 { 0.85 } else { 0.65 }),
                    offset: gpui::point(px(0.), px(0.)),
                    blur_radius: px(0.),
                    spread_radius: px(1.),
                    inset: false,
                },
            ]
        };
        let border_style = match quality {
            0 => gpui::BorderStyle::Solid,
            1 => gpui::BorderStyle::LiquidGlass,
            _ => gpui::BorderStyle::LiquidGlassUltra,
        };
        self.bg(glass_bg)
            .border_style(border_style)
            .text_color(theme.popover_foreground)
            .shadow(shadows)
            .rounded(px(if quality >= 2 { 14. } else { 12. }))
    }
}

/// Paint only the outside band, preserving translucent control backgrounds.
pub(crate) fn focus_ring<T: Styled + ParentElement>(
    mut element: T,
    window: &Window,
    color: Hsla,
) -> T {
    let rem_size = window.rem_size();
    let style = element.style();
    let border_widths = Edges::<Pixels> {
        top: style
            .border_widths
            .top
            .map(|v| v.to_pixels(rem_size))
            .unwrap_or_default(),
        bottom: style
            .border_widths
            .bottom
            .map(|v| v.to_pixels(rem_size))
            .unwrap_or_default(),
        left: style
            .border_widths
            .left
            .map(|v| v.to_pixels(rem_size))
            .unwrap_or_default(),
        right: style
            .border_widths
            .right
            .map(|v| v.to_pixels(rem_size))
            .unwrap_or_default(),
    };
    let radius = Corners::<Pixels> {
        top_left: style
            .corner_radii
            .top_left
            .map(|v| v.to_pixels(rem_size))
            .unwrap_or_default(),
        top_right: style
            .corner_radii
            .top_right
            .map(|v| v.to_pixels(rem_size))
            .unwrap_or_default(),
        bottom_left: style
            .corner_radii
            .bottom_left
            .map(|v| v.to_pixels(rem_size))
            .unwrap_or_default(),
        bottom_right: style
            .corner_radii
            .bottom_right
            .map(|v| v.to_pixels(rem_size))
            .unwrap_or_default(),
    }
    .map(|value| *value + FOCUS_RING_WIDTH);
    let mut ring_style = StyleRefinement::default();
    ring_style.corner_radii.top_left = Some(radius.top_left.into());
    ring_style.corner_radii.top_right = Some(radius.top_right.into());
    ring_style.corner_radii.bottom_left = Some(radius.bottom_left.into());
    ring_style.corner_radii.bottom_right = Some(radius.bottom_right.into());
    let inset = FOCUS_RING_WIDTH;

    element.child(
        div()
            .flex_none()
            .absolute()
            .top(-(inset + border_widths.top))
            .left(-(inset + border_widths.left))
            .right(-(inset + border_widths.right))
            .bottom(-(inset + border_widths.bottom))
            .border(FOCUS_RING_WIDTH)
            .border_color(color)
            .refine_style(&ring_style),
    )
}
