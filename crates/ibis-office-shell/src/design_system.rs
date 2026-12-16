// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! gearOffice GPUI Design System (`DesignTokens` & `GearTheme`).
//!
//! Centralized macOS Sequoia / Apple iWork-inspired visual tokens supporting
//! reactive Light and Dark mode switching with translucent Inspector surfaces,
//! 1px hairline borders, format accents, and soft shadows.

use std::sync::atomic::{AtomicU8, Ordering};

use gpui_kit::*;
use ibis_formats::Kind;

const PERFORMANCE_SETTING_KEY: &str = "app.performance_mode";
/// Cached performance mode (0 = uninitialized, 1 = Auto, 2 = HighQuality, 3 = Performance).
static PERFORMANCE_CACHE: AtomicU8 = AtomicU8::new(0);

/// Adaptive visual & animation quality tier for desktop and battery-constrained hardware.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PerformanceMode {
    /// Adaptive Performance (Default): crisp balanced GPU effects, zero idle overhead.
    Auto,
    /// Full Visual Quality: Ultra Liquid Glass, dual-pass shadows, and smooth cursor halo.
    HighQuality,
    /// Reduced Transparency: opaque surfaces without backdrop blur while preserving animations.
    ReducedTransparency,
    /// Reduced Motion: disables spring animations and cursor halo while keeping glass surfaces.
    ReducedMotion,
    /// Maximum Performance: disables blur, multi-pass shadows, and non-essential animations.
    Performance,
}

impl PerformanceMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::HighQuality => "high",
            Self::ReducedTransparency => "reduced_transparency",
            Self::ReducedMotion => "reduced_motion",
            Self::Performance => "performance",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim() {
            "high" => Self::HighQuality,
            "reduced_transparency" => Self::ReducedTransparency,
            "reduced_motion" => Self::ReducedMotion,
            "performance" => Self::Performance,
            _ => Self::Auto,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Adaptive Performance (Mặc định)",
            Self::HighQuality => "Full Visual Quality (Liquid Glass)",
            Self::ReducedTransparency => "Reduced Transparency",
            Self::ReducedMotion => "Reduced Motion",
            Self::Performance => "Maximum Performance (Tiết kiệm GPU)",
        }
    }

    fn code(self) -> u8 {
        match self {
            Self::Auto => 1,
            Self::HighQuality => 2,
            Self::Performance => 3,
            Self::ReducedTransparency => 4,
            Self::ReducedMotion => 5,
        }
    }

    fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Auto),
            2 => Some(Self::HighQuality),
            3 => Some(Self::Performance),
            4 => Some(Self::ReducedTransparency),
            5 => Some(Self::ReducedMotion),
            _ => None,
        }
    }
}

/// Active UI color scheme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorScheme {
    Light,
    Dark,
}

impl ColorScheme {
    /// Returns the active color scheme from the global chrome appearance state.
    pub fn current() -> Self {
        if crate::palette::is_dark() {
            Self::Dark
        } else {
            Self::Light
        }
    }
}

/// Surface colors for windows, unified toolbars, canvas backdrop, cards, and floating inspectors.
#[derive(Clone, Copy, Debug)]
pub struct SurfaceTokens {
    pub window_bg: Hsla,
    pub titlebar: Hsla,
    pub toolbar: Hsla,
    pub canvas_bg: Hsla,
    pub elevated: Hsla,
    pub elevated_hover: Hsla,
    /// Translucent macOS-style floating Inspector surface.
    pub inspector: Hsla,
    pub inspector_header: Hsla,
    pub popover: Hsla,
    pub pill_bg: Hsla,
    pub pill_hover: Hsla,
}

/// Text hierarchy tokens.
#[derive(Clone, Copy, Debug)]
pub struct TextTokens {
    pub primary: Hsla,
    pub secondary: Hsla,
    pub tertiary: Hsla,
    pub on_accent: Hsla,
}

/// 1px hairline borders and dividers.
#[derive(Clone, Copy, Debug)]
pub struct BorderTokens {
    pub hairline: Hsla,
    pub subtle: Hsla,
    pub strong: Hsla,
    pub focus_ring: Hsla,
}

/// Interactive accent and document-format identity colors.
#[derive(Clone, Copy, Debug)]
pub struct AccentTokens {
    pub primary: Hsla,
    pub primary_hover: Hsla,
    pub primary_active: Hsla,
    pub primary_soft: Hsla,
    pub document: Hsla,
    pub workbook: Hsla,
    pub presentation: Hsla,
    pub pdf: Hsla,
}

/// Consistent macOS layout spacing & sizing tokens (in logical pixels).
#[derive(Clone, Copy, Debug)]
pub struct SpacingTokens {
    pub titlebar_height: f32,
    pub toolbar_height: f32,
    pub inspector_margin: f32,
    pub inspector_min_width: f32,
    pub card_padding: f32,
}

/// Unified Nested Capsule Design System tokens for Liquid Glass Toolbar controls
/// (`Button`, `IconButton`, `Dropdown`, `FontPicker`, `NumberInput`, `SegmentedControl`).
///
/// Invariant: ALL states (`idle`, `hover`, `selected`, `focus`, `disabled`) keep the EXACT
/// same `control_height`, `inner_radius`, and `1px` border box so controls NEVER shift
/// position or size on hover/selection/focus across Word, Excel, PowerPoint, and PDF.
#[derive(Clone, Copy, Debug)]
pub struct NestedCapsuleTokens {
    pub outer_radius: f32,
    pub inner_radius: f32,
    pub control_height: f32,
    pub transition_ms: u64,
    pub idle_bg: Hsla,
    pub field_bg: Hsla,
    pub hover_bg: Hsla,
    pub selected_bg: Hsla,
    pub idle_border: Hsla,
    pub field_border: Hsla,
    pub selected_border: Hsla,
    pub focus_border: Hsla,
    pub fg_primary: Hsla,
    pub fg_secondary: Hsla,
    pub fg_selected: Hsla,
    pub fg_disabled: Hsla,
}

impl GearTheme {
    /// Returns the shared Nested Capsule tokens for the current Light/Dark scheme.
    pub fn nested_capsule(scheme: ColorScheme) -> NestedCapsuleTokens {
        match scheme {
            ColorScheme::Light => NestedCapsuleTokens {
                outer_radius: 12.0,
                inner_radius: 8.0,
                control_height: 28.0,
                transition_ms: 135,
                idle_bg: gpui::transparent_black(),
                field_bg: gpui::rgba(0x0F172A_08).into(),
                hover_bg: gpui::rgba(0x0F172A_12).into(),
                selected_bg: gpui::rgba(0x2563EB_1F).into(),
                idle_border: gpui::transparent_black(),
                field_border: gpui::rgba(0x0F172A_18).into(),
                selected_border: gpui::rgba(0x2563EB_4D).into(),
                focus_border: gpui::rgb(0x2563EB).into(),
                fg_primary: gpui::rgb(0x0F172A).into(),
                fg_secondary: gpui::rgb(0x475569).into(),
                fg_selected: gpui::rgb(0x1D4ED8).into(),
                fg_disabled: gpui::rgba(0x475569_73).into(),
            },
            ColorScheme::Dark => NestedCapsuleTokens {
                outer_radius: 12.0,
                inner_radius: 8.0,
                control_height: 28.0,
                transition_ms: 135,
                idle_bg: gpui::transparent_black(),
                field_bg: gpui::rgba(0xFFFFFF_0E).into(),
                hover_bg: gpui::rgba(0xFFFFFF_1A).into(),
                selected_bg: gpui::rgba(0x3B82F6_33).into(),
                idle_border: gpui::transparent_black(),
                field_border: gpui::rgba(0xFFFFFF_22).into(),
                selected_border: gpui::rgba(0x60A5FA_66).into(),
                focus_border: gpui::rgb(0x60A5FA).into(),
                fg_primary: gpui::rgb(0xF8FAFC).into(),
                fg_secondary: gpui::rgb(0xCBD5E1).into(),
                fg_selected: gpui::rgb(0x93C5FD).into(),
                fg_disabled: gpui::rgba(0xCBD5E1_66).into(),
            },
        }
    }
}

/// Corner radii tokens.
#[derive(Clone, Copy, Debug)]
pub struct RadiusTokens {
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub inspector: f32,
    pub pill: f32,
}

/// Liquid Glass surface, frosted specular rim/glaze, header pill, and 3-tier (`basic` / `vip` / `promax`) tokens.
#[derive(Clone, Copy, Debug)]
pub struct LiquidGlassTokens {
    pub base: Hsla,
    pub card: Hsla,
    pub pill_bg: Hsla,
    pub pill_border: Hsla,
    pub glaze: Hsla,
    pub rim_bright: Hsla,
    pub rim_soft: Hsla,
    pub tier_basic_bg: Hsla,
    pub tier_basic_border: Hsla,
    pub tier_vip_bg: Hsla,
    pub tier_vip_border: Hsla,
    pub tier_promax_bg: Hsla,
    pub tier_promax_border: Hsla,
}

/// Standardized Liquid Glass material tiers shared across all GearOffice chrome components.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassLevel {
    /// Icon buttons and low-emphasis controls.
    Subtle,
    /// Seamless single-row toolbar, title bar, menu bar, status bar.
    Regular,
    /// Popups, dropdowns, context menus, floating sidebars.
    Elevated,
    /// GearAI hero triggers and active states.
    Accent,
    /// High-contrast solid surfaces (document paper & high-contrast fallback).
    Solid,
    /// Disabled controls.
    Disabled,
}

/// Semantic material roles for GearOffice Liquid Glass Pro 3-layer visual hierarchy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterialRole {
    /// Layer 1: Calm neutral workspace canvas surrounding documents.
    Background,
    /// Layer 1: High-contrast solid paper / spreadsheet / slide / PDF content surface.
    ContentSurface,
    /// Layer 2: Primary application chrome (title bar, menu bar, toolbar, status bar).
    RegularGlass,
    /// Layer 2/3: Floating inspectors, sidebars, Home cards, and ribbon islands.
    ElevatedGlass,
    /// Layer 3: Popovers, dropdown menus, and context menus.
    FloatingGlass,
    /// Layer 3: Interactive pills, capsules, and active module triggers.
    InteractiveGlass,
    /// Layer 3: Modal dialogs, settings, and alerts with high legibility.
    ModalSurface,
    /// High-contrast opaque fallback for Reduced Transparency / Maximum Performance.
    OpaqueAccessible,
}

/// Resolved GPU-accelerated Liquid Glass surface configuration for a given [`GlassLevel`].
#[derive(Clone, Debug)]
pub struct GlassMaterial {
    pub bg: Hsla,
    pub border: Hsla,
    pub shadows: Vec<gpui::BoxShadow>,
    pub radius: f32,
}

/// Complete design token snapshot for a given [`ColorScheme`].
#[derive(Clone, Copy, Debug)]
pub struct DesignTokens {
    pub scheme: ColorScheme,
    pub surfaces: SurfaceTokens,
    pub text: TextTokens,
    pub borders: BorderTokens,
    pub accents: AccentTokens,
    pub spacing: SpacingTokens,
    pub radii: RadiusTokens,
}

/// Entry point for reading gearOffice's reactive macOS design tokens.
pub struct GearTheme;

fn hex_hsla(hex: u32, alpha: f32) -> Hsla {
    let mut color: Hsla = gpui::rgb(hex).into();
    color.a = alpha;
    color
}

impl GearTheme {
    /// Reads the cached [`PerformanceMode`] with zero per-frame allocations or disk I/O.
    pub fn performance_mode() -> PerformanceMode {
        if let Some(cached) = PerformanceMode::from_code(PERFORMANCE_CACHE.load(Ordering::Relaxed)) {
            return cached;
        }
        let mode = crate::settings::get(PERFORMANCE_SETTING_KEY)
            .map_or(PerformanceMode::Auto, |v| PerformanceMode::parse(&v));
        PERFORMANCE_CACHE.store(mode.code(), Ordering::Relaxed);
        Self::sync_component_glass_quality(mode);
        mode
    }

    fn sync_component_glass_quality(mode: PerformanceMode) {
        let q = match mode {
            PerformanceMode::Performance | PerformanceMode::ReducedTransparency => 0,
            PerformanceMode::Auto | PerformanceMode::ReducedMotion => 1,
            PerformanceMode::HighQuality => 2,
        };
        gpui_kit::component::set_glass_quality(q);
    }

    /// Returns the GPU Liquid Glass [`gpui::BorderStyle`] for the active performance tier:
    /// - `Performance` / `ReducedTransparency`: `BorderStyle::Solid` (0 blur passes)
    /// - `Auto` / `ReducedMotion`: `BorderStyle::LiquidGlass` (Dual-Kawase GPU blur + soft Fresnel rim)
    /// - `HighQuality`: `BorderStyle::LiquidGlassUltra` (deep 5-pass Dual-Kawase blur + optical SDF refraction)
    pub fn glass_border_style() -> gpui::BorderStyle {
        match Self::performance_mode() {
            PerformanceMode::Performance | PerformanceMode::ReducedTransparency => gpui::BorderStyle::Solid,
            PerformanceMode::Auto | PerformanceMode::ReducedMotion => gpui::BorderStyle::LiquidGlass,
            PerformanceMode::HighQuality => gpui::BorderStyle::LiquidGlassUltra,
        }
    }

    /// Returns a lighter frosted glass style for nested cards inside an already-refracted Liquid Glass sheet.
    pub fn nested_glass_border_style() -> gpui::BorderStyle {
        match Self::performance_mode() {
            PerformanceMode::Performance | PerformanceMode::ReducedTransparency => gpui::BorderStyle::Solid,
            PerformanceMode::Auto | PerformanceMode::ReducedMotion | PerformanceMode::HighQuality => gpui::BorderStyle::LiquidGlass,
        }
    }

    /// Returns the Windows DWM backdrop appearance matching a [`PerformanceMode`].
    pub fn window_background_for(mode: PerformanceMode) -> gpui_kit::WindowBackgroundAppearance {
        match mode {
            PerformanceMode::Performance | PerformanceMode::ReducedTransparency => gpui_kit::WindowBackgroundAppearance::Opaque,
            PerformanceMode::Auto | PerformanceMode::ReducedMotion => gpui_kit::WindowBackgroundAppearance::MicaAltBackdrop,
            PerformanceMode::HighQuality => gpui_kit::WindowBackgroundAppearance::Blurred,
        }
    }

    /// Whether Ultra Liquid Glass mode (Fresnel cyan refraction + vivid liquid backdrop + Desktop Acrylic) is active.
    pub fn is_ultra_glass() -> bool {
        Self::performance_mode() == PerformanceMode::HighQuality
    }

    /// Persists and applies a new [`PerformanceMode`], updating Windows DWM backdrop live on all open windows.
    pub fn set_performance_mode(mode: PerformanceMode, cx: &mut App) {
        crate::settings::set(PERFORMANCE_SETTING_KEY, mode.as_str());
        PERFORMANCE_CACHE.store(mode.code(), Ordering::Relaxed);
        Self::sync_component_glass_quality(mode);
        let bg = Self::window_background_for(mode);
        for handle in cx.windows() {
            let _ = handle.update(cx, |_, window, _| {
                window.set_background_appearance(bg);
            });
        }
        cx.refresh_windows();
    }

    /// Whether multi-pass shadows and translucent inspector surfaces are active.
    /// Returns `false` in `Performance` and `ReducedTransparency` modes to eliminate GPU overdraw.
    pub fn visual_effects_enabled() -> bool {
        !matches!(
            Self::performance_mode(),
            PerformanceMode::Performance | PerformanceMode::ReducedTransparency
        )
    }

    /// Combines OS `Reduce Motion` with gearOffice's `Performance` and `ReducedMotion` modes.
    pub fn effective_reduce_motion(os_reduce_motion: bool) -> bool {
        os_reduce_motion
            || matches!(
                Self::performance_mode(),
                PerformanceMode::Performance | PerformanceMode::ReducedMotion
            )
    }

    /// Resolves a centralized [`GlassMaterial`] adapted to the active [`PerformanceMode`] quality tier.
    pub fn glass_material(level: GlassLevel, scheme: ColorScheme) -> GlassMaterial {
        let mode = Self::performance_mode();
        let is_dark = matches!(scheme, ColorScheme::Dark);
        let perf = matches!(mode, PerformanceMode::Performance | PerformanceMode::ReducedTransparency);
        let ultra = mode == PerformanceMode::HighQuality;

        let inset_rim = |alpha: f32| gpui::BoxShadow {
            color: hex_hsla(0xffffff, if is_dark { alpha * 0.22 } else { alpha }),
            offset: point(px(0.), px(1.5)),
            blur_radius: px(2.0),
            spread_radius: px(0.),
            inset: true,
        };
        let cyan_fresnel = |alpha: f32| gpui::BoxShadow {
            color: hex_hsla(0x38bdf8, if is_dark { alpha * 0.65 } else { alpha }),
            offset: point(px(0.), px(-1.5)),
            blur_radius: px(4.5),
            spread_radius: px(0.),
            inset: true,
        };
        let drop_shadow = |y: f32, blur: f32, alpha: f32| gpui::BoxShadow {
            color: hex_hsla(if is_dark { 0x000000 } else { 0x152238 }, if is_dark { alpha * 2.2 } else { alpha }),
            offset: point(px(0.), px(y)),
            blur_radius: px(blur),
            spread_radius: px(0.),
            inset: false,
        };
        let cyan_halo = |y: f32, blur: f32, alpha: f32| gpui::BoxShadow {
            color: hex_hsla(0x007aff, if is_dark { alpha * 1.4 } else { alpha }),
            offset: point(px(0.), px(y)),
            blur_radius: px(blur),
            spread_radius: px(0.),
            inset: false,
        };

        match level {
            GlassLevel::Subtle => GlassMaterial {
                bg: hex_hsla(if is_dark { 0xffffff } else { 0xffffff }, if perf { 0.14 } else if is_dark { 0.07 } else if ultra { 0.42 } else { 0.56 }),
                border: hex_hsla(if is_dark { 0xffffff } else { 0xcbd5e1 }, if is_dark { 0.12 } else if ultra { 0.72 } else { 0.60 }),
                shadows: if perf {
                    vec![]
                } else if ultra {
                    vec![inset_rim(0.70)]
                } else {
                    vec![inset_rim(0.40)]
                },
                radius: 8.0,
            },
            GlassLevel::Regular => GlassMaterial {
                bg: hex_hsla(
                    if is_dark { 0x1c1e22 } else { 0xffffff },
                    if perf { 0.99 } else if is_dark { if ultra { 0.42 } else { 0.54 } } else if ultra { 0.36 } else { 0.48 },
                ),
                border: hex_hsla(
                    if is_dark { 0xffffff } else { 0xffffff },
                    if perf { 1.0 } else if is_dark { if ultra { 0.20 } else { 0.14 } } else if ultra { 0.82 } else { 0.72 },
                ),
                shadows: if perf {
                    vec![]
                } else if ultra {
                    vec![inset_rim(0.75), drop_shadow(6.0, 18.0, 0.09), drop_shadow(1.0, 3.0, 0.05)]
                } else {
                    vec![inset_rim(0.55), drop_shadow(4.0, 12.0, 0.07)]
                },
                radius: if ultra { 16.0 } else { 14.0 },
            },
            GlassLevel::Elevated => GlassMaterial {
                bg: hex_hsla(
                    if is_dark { 0x1e2025 } else { 0xffffff },
                    if perf { 0.99 } else if is_dark { if ultra { 0.46 } else { 0.58 } } else if ultra { 0.40 } else { 0.52 },
                ),
                border: hex_hsla(
                    if is_dark { 0xffffff } else { 0xffffff },
                    if perf { 1.0 } else if is_dark { if ultra { 0.22 } else { 0.16 } } else if ultra { 0.86 } else { 0.78 },
                ),
                shadows: if perf {
                    vec![drop_shadow(2.0, 8.0, 0.10)]
                } else if ultra {
                    vec![
                        inset_rim(0.85),
                        drop_shadow(10.0, 28.0, 0.13),
                        drop_shadow(2.0, 6.0, 0.06),
                    ]
                } else {
                    vec![
                        inset_rim(0.65),
                        drop_shadow(6.0, 18.0, 0.10),
                        drop_shadow(1.5, 4.0, 0.05),
                    ]
                },
                radius: if ultra { 18.0 } else { 16.0 },
            },
            GlassLevel::Accent => GlassMaterial {
                bg: hex_hsla(0x2563eb, if is_dark { 0.28 } else if ultra { 0.16 } else { 0.12 }),
                border: hex_hsla(0x38bdf8, if is_dark { 0.50 } else if ultra { 0.65 } else { 0.45 }),
                shadows: if perf {
                    vec![]
                } else if ultra {
                    vec![cyan_halo(3.0, 12.0, 0.18), inset_rim(0.75), cyan_fresnel(0.28)]
                } else {
                    vec![drop_shadow(2.0, 8.0, 0.07), inset_rim(0.50)]
                },
                radius: 10.0,
            },
            GlassLevel::Solid => GlassMaterial {
                bg: hex_hsla(if is_dark { 0x242a36 } else { 0xffffff }, 1.0),
                border: hex_hsla(if is_dark { 0x374151 } else { 0xd6dfec }, 1.0),
                shadows: vec![drop_shadow(2.0, 10.0, 0.08)],
                radius: 0.0,
            },
            GlassLevel::Disabled => GlassMaterial {
                bg: hex_hsla(if is_dark { 0x1e232e } else { 0xeef2f7 }, 0.60),
                border: hex_hsla(if is_dark { 0xffffff } else { 0xcbd5e1 }, 0.30),
                shadows: vec![],
                radius: 8.0,
            },
        }
    }

    /// Resolves a semantic [`MaterialRole`] into a concrete [`GlassMaterial`] adapted to
    /// the current [`PerformanceMode`], [`ColorScheme`], and optional document [`Kind`].
    pub fn material(role: MaterialRole, scheme: ColorScheme, kind: Option<Kind>) -> GlassMaterial {
        let mode = Self::performance_mode();
        let perf = matches!(mode, PerformanceMode::Performance | PerformanceMode::ReducedTransparency);
        let is_dark = matches!(scheme, ColorScheme::Dark);
        if perf && !matches!(role, MaterialRole::ContentSurface) {
            return GlassMaterial {
                bg: hex_hsla(if is_dark { 0x1e232e } else { 0xf6f8fb }, 1.0),
                border: hex_hsla(if is_dark { 0x333c4d } else { 0xd0d8e5 }, 1.0),
                shadows: if matches!(role, MaterialRole::FloatingGlass | MaterialRole::ModalSurface) {
                    vec![gpui::BoxShadow {
                        color: hex_hsla(0x000000, if is_dark { 0.38 } else { 0.10 }),
                        offset: point(px(0.), px(4.)),
                        blur_radius: px(12.),
                        spread_radius: px(0.),
                        inset: false,
                    }]
                } else {
                    vec![]
                },
                radius: match role {
                    MaterialRole::Background => 0.0,
                    MaterialRole::ModalSurface | MaterialRole::ElevatedGlass | MaterialRole::FloatingGlass => 14.0,
                    MaterialRole::InteractiveGlass => 10.0,
                    _ => 8.0,
                },
            };
        }
        match role {
            MaterialRole::Background => GlassMaterial {
                bg: hex_hsla(if is_dark { 0x14171f } else { 0xeef2f7 }, 1.0),
                border: gpui::transparent_black(),
                shadows: vec![],
                radius: 0.0,
            },
            MaterialRole::ContentSurface => Self::glass_material(GlassLevel::Solid, scheme),
            MaterialRole::RegularGlass => Self::glass_material(GlassLevel::Regular, scheme),
            MaterialRole::ElevatedGlass => Self::glass_material(GlassLevel::Elevated, scheme),
            MaterialRole::FloatingGlass => {
                let mut m = Self::glass_material(GlassLevel::Elevated, scheme);
                m.bg = hex_hsla(if is_dark { 0x242a36 } else { 0xffffff }, if is_dark { 0.92 } else { 0.94 });
                m.radius = 12.0;
                m
            }
            MaterialRole::InteractiveGlass => {
                let mut m = Self::glass_material(GlassLevel::Accent, scheme);
                if let Some(k) = kind {
                    let tokens = Self::for_scheme(scheme);
                    let accent = Self::format_accent(&tokens, k);
                    let mut bg = accent;
                    bg.a = if is_dark { 0.24 } else { 0.13 };
                    let mut border = accent;
                    border.a = if is_dark { 0.55 } else { 0.42 };
                    m.bg = bg;
                    m.border = border;
                }
                m
            }
            MaterialRole::ModalSurface => GlassMaterial {
                bg: hex_hsla(if is_dark { 0x282f3d } else { 0xffffff }, if is_dark { 0.96 } else { 0.97 }),
                border: hex_hsla(if is_dark { 0xffffff } else { 0xd0d8e5 }, if is_dark { 0.14 } else { 0.90 }),
                shadows: Self::liquid_glass_shadow(scheme),
                radius: 14.0,
            },
            MaterialRole::OpaqueAccessible => GlassMaterial {
                bg: hex_hsla(if is_dark { 0x1e232e } else { 0xffffff }, 1.0),
                border: hex_hsla(if is_dark { 0x475569 } else { 0x94a3b8 }, 1.0),
                shadows: vec![],
                radius: 10.0,
            },
        }
    }

    /// Neutral Apple Pearl White / Silver Gray (Light) & Graphite / Obsidian (Dark) workspace backdrop.
    /// Zero pastel blue/purple wash — lets optical glass lenses and document content stand out naturally.
    pub fn workspace_gradient(scheme: ColorScheme) -> Background {
        let mode = Self::performance_mode();
        match (scheme, mode) {
            (ColorScheme::Light, PerformanceMode::Performance | PerformanceMode::ReducedTransparency) => gpui::rgb(0xf2f3f5).into(),
            (ColorScheme::Light, PerformanceMode::Auto | PerformanceMode::ReducedMotion) => gpui::linear_gradient(
                145.0,
                gpui::linear_color_stop(gpui::rgb(0xf5f6f8), 0.0),
                gpui::linear_color_stop(gpui::rgb(0xe8eaef), 1.0),
            ),
            (ColorScheme::Light, PerformanceMode::HighQuality) => gpui::linear_gradient(
                140.0,
                gpui::linear_color_stop(gpui::rgb(0xf7f8fa), 0.0),
                gpui::linear_color_stop(gpui::rgb(0xe5e7ec), 1.0),
            ),
            (ColorScheme::Dark, PerformanceMode::Performance | PerformanceMode::ReducedTransparency) => gpui::rgb(0x161719).into(),
            (ColorScheme::Dark, PerformanceMode::Auto | PerformanceMode::ReducedMotion) => gpui::linear_gradient(
                145.0,
                gpui::linear_color_stop(gpui::rgb(0x141517), 0.0),
                gpui::linear_color_stop(gpui::rgb(0x1c1d21), 1.0),
            ),
            (ColorScheme::Dark, PerformanceMode::HighQuality) => gpui::linear_gradient(
                140.0,
                gpui::linear_color_stop(gpui::rgb(0x121316), 0.0),
                gpui::linear_color_stop(gpui::rgb(0x1d1f24), 1.0),
            ),
        }
    }

    /// Renders the full-window neutral Apple Liquid Glass translucent veil over native Windows 11 Desktop Acrylic blur.
    pub fn render_ultra_liquid_backdrop(scheme: ColorScheme) -> AnyElement {
        let is_dark = matches!(scheme, ColorScheme::Dark);
        let glass_veil = if is_dark {
            gpui::linear_gradient(
                145.0,
                gpui::linear_color_stop(gpui::rgba(0x131417_7A), 0.0),
                gpui::linear_color_stop(gpui::rgba(0x1B1C20_6E), 1.0),
            )
        } else {
            gpui::linear_gradient(
                145.0,
                gpui::linear_color_stop(gpui::rgba(0xF7F8FA_5C), 0.0),
                gpui::linear_color_stop(gpui::rgba(0xECEDF0_4D), 1.0),
            )
        };

        div()
            .absolute()
            .inset_0()
            .bg(glass_veil)
            .into_any_element()
    }

    /// Returns the active [`DesignTokens`] matching the current Light/Dark mode.
    pub fn current() -> DesignTokens {
        Self::for_scheme(ColorScheme::current())
    }

    /// Builds the complete token set for an explicit [`ColorScheme`].
    pub fn for_scheme(scheme: ColorScheme) -> DesignTokens {
        let spacing = SpacingTokens {
            titlebar_height: 38.0,
            toolbar_height: 44.0,
            inspector_margin: 8.0,
            inspector_min_width: 300.0,
            card_padding: 16.0,
        };
        let radii = RadiusTokens {
            sm: 6.0,
            md: 10.0,
            lg: 14.0,
            inspector: 14.0,
            pill: 999.0,
        };

        let effects = Self::visual_effects_enabled();
        let glass_alpha = if effects { 0.72 } else { 1.0 };
        let header_alpha = if effects { 0.68 } else { 1.0 };
        let bar_alpha = if effects { 0.76 } else { 1.0 };
        let window_alpha = if effects { 0.72 } else { 1.0 };

        match scheme {
            ColorScheme::Light => DesignTokens {
                scheme,
                surfaces: SurfaceTokens {
                    window_bg: hex_hsla(0xf3f4f6, window_alpha),
                    titlebar: hex_hsla(0xf6f7f9, header_alpha),
                    toolbar: hex_hsla(0xffffff, bar_alpha),
                    canvas_bg: hex_hsla(0xf1f2f5, 1.0),
                    elevated: hex_hsla(0xffffff, 1.0),
                    elevated_hover: hex_hsla(0xf5f6f8, 1.0),
                    inspector: hex_hsla(0xf9fafb, glass_alpha),
                    inspector_header: hex_hsla(0xf6f7f9, header_alpha),
                    popover: hex_hsla(0xffffff, if effects { 0.92 } else { 1.0 }),
                    pill_bg: hex_hsla(0xe7e9ee, 0.78),
                    pill_hover: hex_hsla(0xdcdfe6, 0.88),
                },
                text: TextTokens {
                    primary: hex_hsla(0x111318, 1.0),
                    secondary: hex_hsla(0x525760, 1.0),
                    tertiary: hex_hsla(0x828894, 1.0),
                    on_accent: hex_hsla(0xffffff, 1.0),
                },
                borders: BorderTokens {
                    hairline: hex_hsla(0xd6d9e0, 0.90),
                    subtle: hex_hsla(0xe5e7ec, 0.90),
                    strong: hex_hsla(0xc0c5ce, 1.0),
                    focus_ring: hex_hsla(0x2563eb, 0.55),
                },
                accents: AccentTokens {
                    primary: hex_hsla(0x2563eb, 1.0),
                    primary_hover: hex_hsla(0x1d4ed8, 1.0),
                    primary_active: hex_hsla(0x1e40af, 1.0),
                    primary_soft: hex_hsla(0xe8f1ff, 1.0),
                    document: hex_hsla(0x2563eb, 1.0),
                    workbook: hex_hsla(0x16834b, 1.0),
                    presentation: hex_hsla(0xd65a32, 1.0),
                    pdf: hex_hsla(0xd83650, 1.0),
                },
                spacing,
                radii,
            },
            ColorScheme::Dark => DesignTokens {
                scheme,
                surfaces: SurfaceTokens {
                    window_bg: hex_hsla(0x151618, window_alpha),
                    titlebar: hex_hsla(0x1a1b1f, header_alpha),
                    toolbar: hex_hsla(0x1f2126, bar_alpha),
                    canvas_bg: hex_hsla(0x151618, 1.0),
                    elevated: hex_hsla(0x24262c, 1.0),
                    elevated_hover: hex_hsla(0x2d3037, 1.0),
                    inspector: hex_hsla(0x1e2025, glass_alpha),
                    inspector_header: hex_hsla(0x1a1b1f, header_alpha),
                    popover: hex_hsla(0x23252b, if effects { 0.90 } else { 1.0 }),
                    pill_bg: hex_hsla(0x2a2d34, 0.80),
                    pill_hover: hex_hsla(0x363a43, 0.90),
                },
                text: TextTokens {
                    primary: hex_hsla(0xf3f4f6, 1.0),
                    secondary: hex_hsla(0xa6abb5, 1.0),
                    tertiary: hex_hsla(0x737985, 1.0),
                    on_accent: hex_hsla(0xffffff, 1.0),
                },
                borders: BorderTokens {
                    hairline: hex_hsla(0xffffff, 0.11),
                    subtle: hex_hsla(0xffffff, 0.07),
                    strong: hex_hsla(0xffffff, 0.18),
                    focus_ring: hex_hsla(0x5b9bff, 0.65),
                },
                accents: AccentTokens {
                    primary: hex_hsla(0x5b9bff, 1.0),
                    primary_hover: hex_hsla(0x7ab0ff, 1.0),
                    primary_active: hex_hsla(0x3b82f6, 1.0),
                    primary_soft: hex_hsla(0x1b2b44, 1.0),
                    document: hex_hsla(0x5b9bff, 1.0),
                    workbook: hex_hsla(0x34d399, 1.0),
                    presentation: hex_hsla(0xfb8c5b, 1.0),
                    pdf: hex_hsla(0xfb5b75, 1.0),
                },
                spacing,
                radii,
            },
        }
    }

    /// Format accent color for `.docx`, `.xlsx`, `.pptx`, or `.pdf`.
    pub fn format_accent(tokens: &DesignTokens, kind: Kind) -> Hsla {
        match kind {
            Kind::Document => tokens.accents.document,
            Kind::Workbook => tokens.accents.workbook,
            Kind::Presentation => tokens.accents.presentation,
            Kind::Pdf => tokens.accents.pdf,
        }
    }

    /// Subtle translucent tint derived from the active module accent for pills, active tabs, and chips.
    pub fn format_accent_soft(scheme: ColorScheme, kind: Kind) -> Hsla {
        let tokens = Self::for_scheme(scheme);
        let mut c = Self::format_accent(&tokens, kind);
        c.a = match scheme {
            ColorScheme::Light => 0.12,
            ColorScheme::Dark => 0.22,
        };
        c
    }

    /// Refined 135° Liquid Glass capsule gradient keyed to the active module accent
    /// (Word Sapphire Blue, Excel Emerald Green, PowerPoint Warm Coral, PDF Ruby Rose).
    pub fn format_accent_gradient(scheme: ColorScheme, kind: Kind) -> Background {
        let (start, end) = match (scheme, kind) {
            (ColorScheme::Light, Kind::Document) => (0x3b82f6, 0x2563eb),
            (ColorScheme::Light, Kind::Workbook) => (0x1e9d5b, 0x16834b),
            (ColorScheme::Light, Kind::Presentation) => (0xe56c43, 0xd65a32),
            (ColorScheme::Light, Kind::Pdf) => (0xe54660, 0xd83650),
            (ColorScheme::Dark, Kind::Document) => (0x3b82f6, 0x2563eb),
            (ColorScheme::Dark, Kind::Workbook) => (0x16a34a, 0x15803d),
            (ColorScheme::Dark, Kind::Presentation) => (0xea6a3c, 0xc94f26),
            (ColorScheme::Dark, Kind::Pdf) => (0xe13d58, 0xc82b45),
        };
        gpui::linear_gradient(
            135.0,
            gpui::linear_color_stop(gpui::rgb(start), 0.0),
            gpui::linear_color_stop(gpui::rgb(end), 1.0),
        )
    }

    /// Signature module-tinted Liquid Glass Top Header / Titlebar surface `(background, bottom_border)`:
    /// Word (Sapphire Blue), Excel (Emerald Green), PowerPoint (Warm Coral), PDF (Ruby Rose).
    /// Active in Auto, HighQuality (translucent over DWM Acrylic), and Performance modes so each app
    /// keeps its unmistakable brand identity instead of turning flat white.
    pub fn header_surface(scheme: ColorScheme, kind: Kind) -> (Hsla, Hsla) {
        let a = if !Self::visual_effects_enabled() {
            1.0
        } else if Self::is_ultra_glass() {
            match scheme {
                ColorScheme::Light => 0.92,
                ColorScheme::Dark => 0.90,
            }
        } else {
            match scheme {
                ColorScheme::Light => 0.96,
                ColorScheme::Dark => 0.94,
            }
        };
        // Rich Microsoft Office-inspired module header colors (Word Blue, Excel Green, PowerPoint Orange, PDF Red)
        match (scheme, kind) {
            (ColorScheme::Light, Kind::Document) => (hex_hsla(0x185abd, a), hex_hsla(0x124799, 0.90)),
            (ColorScheme::Light, Kind::Workbook) => (hex_hsla(0x107c41, a), hex_hsla(0x0b5d30, 0.90)),
            (ColorScheme::Light, Kind::Presentation) => (hex_hsla(0xc43e1c, a), hex_hsla(0x9b2f14, 0.90)),
            (ColorScheme::Light, Kind::Pdf) => (hex_hsla(0xb91c1c, a), hex_hsla(0x991b1b, 0.90)),
            (ColorScheme::Dark, Kind::Document) => (hex_hsla(0x123e8a, a), hex_hsla(0x1e3a8a, 0.90)),
            (ColorScheme::Dark, Kind::Workbook) => (hex_hsla(0x0b562d, a), hex_hsla(0x065f46, 0.90)),
            (ColorScheme::Dark, Kind::Presentation) => (hex_hsla(0x8f2b11, a), hex_hsla(0x7c2d12, 0.90)),
            (ColorScheme::Dark, Kind::Pdf) => (hex_hsla(0x7f1d1d, a), hex_hsla(0x881337, 0.90)),
        }
    }

    /// Lighter transitional module-tinted Liquid Glass Menu Bar directly below the Titlebar,
    /// flowing smoothly into the neutral pearl/graphite workspace and floating optical glass toolbar.
    pub fn menubar_surface(scheme: ColorScheme, kind: Kind) -> Hsla {
        let a = if !Self::visual_effects_enabled() {
            1.0
        } else if Self::is_ultra_glass() {
            match scheme {
                ColorScheme::Light => 0.50,
                ColorScheme::Dark => 0.56,
            }
        } else {
            match scheme {
                ColorScheme::Light => 0.78,
                ColorScheme::Dark => 0.80,
            }
        };
        match (scheme, kind) {
            (ColorScheme::Light, Kind::Document) => hex_hsla(0xe8f1fe, a),
            (ColorScheme::Light, Kind::Workbook) => hex_hsla(0xe4f9ee, a),
            (ColorScheme::Light, Kind::Presentation) => hex_hsla(0xfff3e6, a),
            (ColorScheme::Light, Kind::Pdf) => hex_hsla(0xfff0f2, a),
            (ColorScheme::Dark, Kind::Document) => hex_hsla(0x162244, a),
            (ColorScheme::Dark, Kind::Workbook) => hex_hsla(0x0a382c, a),
            (ColorScheme::Dark, Kind::Presentation) => hex_hsla(0x36160c, a),
            (ColorScheme::Dark, Kind::Pdf) => hex_hsla(0x3a0c1a, a),
        }
    }

    /// Syncs the active Liquid Glass hue across the shell and `gpui-component` popovers/menus
    /// so Word (Blue 214°), Excel (Green 148°), PowerPoint (Coral 16°), and PDF (Rose 354°) match seamlessly.
    pub fn set_active_kind(kind: Option<Kind>) {
        let hue = match kind {
            Some(Kind::Workbook) => 148.0,
            Some(Kind::Presentation) => 16.0,
            Some(Kind::Pdf) => 354.0,
            Some(Kind::Document) | None => 214.0,
        };
        gpui_kit::component::set_glass_hue_deg(hue);
    }

    /// True macOS-style Liquid Glass diagonal refraction gradient harmonized with the active app hue.
    /// Opaque iPhone-style frosted Liquid Glass gradient (140° luminous pearl/obsidian sheen,
    /// `alpha = 1.0` so document text underneath NEVER bleeds through dialogs, panels, or popovers).
    pub fn liquid_glass_gradient(scheme: ColorScheme) -> gpui::Background {
        if !Self::visual_effects_enabled() {
            return Self::liquid_glass(scheme).base.into();
        }
        let h = gpui_kit::component::glass_hue_deg() / 360.0;
        match scheme {
            ColorScheme::Light => gpui::linear_gradient(
                140.0,
                gpui::linear_color_stop(hsla(h, 0.28, 0.99, 1.0), 0.0),
                gpui::linear_color_stop(hsla(h, 0.42, 0.945, 1.0), 1.0),
            ),
            ColorScheme::Dark => gpui::linear_gradient(
                140.0,
                gpui::linear_color_stop(hsla(h, 0.24, 0.21, 1.0), 0.0),
                gpui::linear_color_stop(hsla(h, 0.22, 0.13, 1.0), 1.0),
            ),
        }
    }

    /// Glossy top-to-bottom Liquid Glass capsule gradient for header pills & floating chips.
    pub fn liquid_glass_pill_gradient(scheme: ColorScheme) -> gpui::Background {
        if !Self::visual_effects_enabled() {
            return Self::liquid_glass(scheme).pill_bg.into();
        }
        let ultra = Self::is_ultra_glass();
        let h = gpui_kit::component::glass_hue_deg() / 360.0;
        match scheme {
            ColorScheme::Light => gpui::linear_gradient(
                180.0,
                gpui::linear_color_stop(hsla(0.0, 0.0, 1.0, if ultra { 0.56 } else { 0.74 }), 0.0),
                gpui::linear_color_stop(hsla(h, 0.45, 0.95, if ultra { 0.36 } else { 0.56 }), 1.0),
            ),
            ColorScheme::Dark => gpui::linear_gradient(
                180.0,
                gpui::linear_color_stop(hsla(h, 0.26, 0.26, if ultra { 0.52 } else { 0.68 }), 0.0),
                gpui::linear_color_stop(hsla(h, 0.24, 0.14, if ultra { 0.38 } else { 0.54 }), 1.0),
            ),
        }
    }

    /// Liquid Glass surface tokens with clearly visible frosted translucency, specular rim
    /// highlights, top refraction glaze, and 3-tier (`basic` / `vip` / `promax`) glass tints.
    pub fn liquid_glass(scheme: ColorScheme) -> LiquidGlassTokens {
        let effects = Self::visual_effects_enabled();
        let (base_a, card_a, pill_a) = if effects { (0.78, 0.72, 0.72) } else { (1.0, 1.0, 1.0) };
        match scheme {
            ColorScheme::Light => LiquidGlassTokens {
                base: hsla(213.0 / 360.0, 0.42, 0.96, base_a),
                card: hsla(210.0 / 360.0, 0.30, 0.99, card_a),
                pill_bg: hsla(0.0, 0.0, 1.0, pill_a),
                pill_border: hsla(0.0, 0.0, 1.0, if effects { 0.85 } else { 1.0 }),
                glaze: hsla(0.0, 0.0, 1.0, if effects { 0.34 } else { 0.0 }),
                rim_bright: hsla(0.0, 0.0, 1.0, 0.92),
                rim_soft: hsla(214.0 / 360.0, 0.42, 0.56, 0.36),
                tier_basic_bg: hsla(215.0 / 360.0, 0.16, 0.55, 0.15),
                tier_basic_border: hsla(215.0 / 360.0, 0.22, 0.45, 0.32),
                tier_vip_bg: hsla(215.0 / 360.0, 0.88, 0.58, 0.18),
                tier_vip_border: hsla(215.0 / 360.0, 0.88, 0.50, 0.48),
                tier_promax_bg: hsla(38.0 / 360.0, 0.92, 0.55, 0.20),
                tier_promax_border: hsla(38.0 / 360.0, 0.88, 0.46, 0.52),
            },
            ColorScheme::Dark => LiquidGlassTokens {
                base: hsla(222.0 / 360.0, 0.24, 0.14, base_a),
                card: hsla(220.0 / 360.0, 0.20, 0.19, card_a),
                pill_bg: hsla(220.0 / 360.0, 0.22, 0.16, if effects { 0.62 } else { 1.0 }),
                pill_border: hsla(210.0 / 360.0, 0.45, 0.88, if effects { 0.22 } else { 0.30 }),
                glaze: hsla(210.0 / 360.0, 0.50, 0.96, if effects { 0.08 } else { 0.0 }),
                rim_bright: hsla(210.0 / 360.0, 0.45, 0.96, 0.30),
                rim_soft: hsla(212.0 / 360.0, 0.38, 0.78, 0.24),
                tier_basic_bg: hsla(215.0 / 360.0, 0.18, 0.70, 0.16),
                tier_basic_border: hsla(215.0 / 360.0, 0.20, 0.80, 0.28),
                tier_vip_bg: hsla(215.0 / 360.0, 0.88, 0.60, 0.22),
                tier_vip_border: hsla(215.0 / 360.0, 0.92, 0.68, 0.52),
                tier_promax_bg: hsla(38.0 / 360.0, 0.92, 0.55, 0.22),
                tier_promax_border: hsla(38.0 / 360.0, 0.94, 0.62, 0.56),
            },
        }
    }

    /// Layered ambient + contact shadow for floating Liquid Glass panels & modals.
    /// In Adaptive (`Auto`) mode uses a single lightweight shadow pass to minimize GPU overdraw;
    /// full dual-pass deep ambient + contact shadows are reserved for `HighQuality`.
    pub fn liquid_glass_shadow(scheme: ColorScheme) -> Vec<BoxShadow> {
        if !Self::visual_effects_enabled() {
            return Vec::new();
        }
        let (ambient_a, contact_a) = match scheme {
            ColorScheme::Light => (0.16, 0.10),
            ColorScheme::Dark => (0.46, 0.30),
        };
        if !Self::is_ultra_glass() {
            return vec![BoxShadow {
                color: hsla(215.0 / 360.0, 0.35, 0.12, ambient_a),
                offset: point(px(0.), px(8.)),
                blur_radius: px(18.),
                spread_radius: px(-1.),
                inset: false,
            }];
        }
        vec![
            BoxShadow {
                color: hsla(215.0 / 360.0, 0.38, 0.12, ambient_a),
                offset: point(px(0.), px(14.)),
                blur_radius: px(32.),
                spread_radius: px(-2.),
                inset: false,
            },
            BoxShadow {
                color: hsla(215.0 / 360.0, 0.32, 0.10, contact_a),
                offset: point(px(0.), px(2.)),
                blur_radius: px(6.),
                spread_radius: px(0.),
                inset: false,
            },
        ]
    }

    /// Crisp floating glass shadow for header control pills & title capsule.
    pub fn liquid_glass_pill_shadow(scheme: ColorScheme) -> Vec<BoxShadow> {
        if !Self::visual_effects_enabled() {
            return Vec::new();
        }
        let drop_a = match scheme {
            ColorScheme::Light => 0.14,
            ColorScheme::Dark => 0.36,
        };
        vec![BoxShadow {
            color: hsla(215.0 / 360.0, 0.38, 0.12, drop_a),
            offset: point(px(0.), px(3.)),
            blur_radius: px(10.),
            spread_radius: px(0.),
            inset: false,
        }]
    }

    /// Soft macOS drop shadow for the floating right-hand Inspector panel.
    /// Single-pass in Adaptive mode, dual-pass in Full Visual Quality, empty in Performance mode.
    pub fn inspector_shadow(scheme: ColorScheme) -> Vec<BoxShadow> {
        if !Self::visual_effects_enabled() {
            return Vec::new();
        }
        let alpha = match scheme {
            ColorScheme::Light => 0.10,
            ColorScheme::Dark => 0.36,
        };
        if !Self::is_ultra_glass() {
            return vec![BoxShadow {
                color: hsla(0.0, 0.0, 0.0, alpha),
                offset: point(px(0.), px(4.)),
                blur_radius: px(14.),
                spread_radius: px(0.),
                inset: false,
            }];
        }
        vec![
            BoxShadow {
                color: hsla(0.0, 0.0, 0.0, alpha),
                offset: point(px(0.), px(6.)),
                blur_radius: px(20.),
                spread_radius: px(0.),
                inset: false,
            },
            BoxShadow {
                color: hsla(0.0, 0.0, 0.0, alpha * 0.5),
                offset: point(px(0.), px(1.)),
                blur_radius: px(3.),
                spread_radius: px(0.),
                inset: false,
            },
        ]
    }

    /// Subtle elevation shadow for Welcome screen quick-create cards.
    /// Returns an empty list in `Performance` mode.
    pub fn card_shadow(scheme: ColorScheme) -> Vec<BoxShadow> {
        if !Self::visual_effects_enabled() {
            return Vec::new();
        }
        let alpha = match scheme {
            ColorScheme::Light => 0.06,
            ColorScheme::Dark => 0.28,
        };
        vec![BoxShadow {
            color: hsla(0.0, 0.0, 0.0, alpha),
            offset: point(px(0.), px(2.)),
            blur_radius: px(10.),
            spread_radius: px(0.),
            inset: false,
        }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn light_and_dark_tokens_are_distinct_and_translucent_for_inspector() {
        let light = GearTheme::for_scheme(ColorScheme::Light);
        let dark = GearTheme::for_scheme(ColorScheme::Dark);
        assert_ne!(light.surfaces.window_bg, dark.surfaces.window_bg);
        assert_ne!(light.text.primary, dark.text.primary);
        assert!(light.surfaces.inspector.a > 0.6 && light.surfaces.inspector.a <= 1.0);
        assert!(dark.surfaces.inspector.a > 0.6 && dark.surfaces.inspector.a <= 1.0);
        assert_eq!(light.radii.inspector, 14.0);
    }

    #[::core::prelude::v1::test]
    fn format_accents_map_all_four_office_kinds_distinctly() {
        for scheme in [ColorScheme::Light, ColorScheme::Dark] {
            let tokens = GearTheme::for_scheme(scheme);
            let doc = GearTheme::format_accent(&tokens, Kind::Document);
            let wb = GearTheme::format_accent(&tokens, Kind::Workbook);
            let ppt = GearTheme::format_accent(&tokens, Kind::Presentation);
            let pdf = GearTheme::format_accent(&tokens, Kind::Pdf);
            assert_ne!(doc, wb);
            assert_ne!(wb, ppt);
            assert_ne!(ppt, pdf);
            assert_ne!(doc, pdf);
        }
    }

    #[::core::prelude::v1::test]
    fn material_roles_resolve_cleanly_for_light_and_dark() {
        for scheme in [ColorScheme::Light, ColorScheme::Dark] {
            let bg = GearTheme::material(MaterialRole::Background, scheme, None);
            let content = GearTheme::material(MaterialRole::ContentSurface, scheme, None);
            let modal = GearTheme::material(MaterialRole::ModalSurface, scheme, Some(Kind::Pdf));
            let interactive = GearTheme::material(MaterialRole::InteractiveGlass, scheme, Some(Kind::Workbook));
            assert_eq!(bg.bg.a, 1.0);
            assert_eq!(content.bg.a, 1.0);
            assert!(modal.bg.a >= 0.95);
            assert!(interactive.bg.a > 0.0 && interactive.bg.a < 0.5);
        }
    }
}
