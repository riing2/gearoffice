// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Shared GearOffice Liquid Glass & Fluent Design System Tokens (`crates/gear-app/src/theme.rs`).
//!
//! Strictly separates decorative chrome palette from document canvas colors so document rendering
//! accuracy is NEVER altered by Liquid Glass transparency or theme mode (§3).

use gear_formats::DocumentDomain;
use gear_shell::{LiquidGlassAdaptiveMode, ModuleAccentPalette, ThemeMode};
use gpui_kit::{Rgba, rgb};

#[derive(Clone, Copy, Debug)]
pub struct DesignTokens {
    pub dark: bool,
    pub accent_primary: Rgba,
    pub accent_soft: Rgba,
    pub chrome_bg: Rgba,
    pub surface: Rgba,
    pub surface_elevated: Rgba,
    pub border: Rgba,
    pub text_primary: Rgba,
    pub text_muted: Rgba,
    pub radius_sm: f32,
    pub radius_md: f32,
    pub radius_lg: f32,
    pub reduce_motion: bool,
}

impl DesignTokens {
    pub fn resolve(
        theme: ThemeMode,
        glass_mode: LiquidGlassAdaptiveMode,
        domain: Option<DocumentDomain>,
    ) -> Self {
        let dark = matches!(theme, ThemeMode::Dark);
        let palette = ModuleAccentPalette::for_domain(domain);
        let reduce_motion = matches!(
            glass_mode,
            LiquidGlassAdaptiveMode::ReducedMotion | LiquidGlassAdaptiveMode::MaximumPerformance
        );
        Self {
            dark,
            accent_primary: rgb(palette.primary_rgb),
            accent_soft: rgb(palette.accent_rgb),
            chrome_bg: if dark { rgb(0x0B1220) } else { rgb(0xF1F5F9) },
            surface: if dark { rgb(0x162033) } else { rgb(0xFFFFFF) },
            surface_elevated: if dark { rgb(0x1E293B) } else { rgb(0xF8FAFC) },
            border: if dark { rgb(0x334155) } else { rgb(0xCBD5E1) },
            text_primary: if dark { rgb(0xF8FAFC) } else { rgb(0x0F172A) },
            text_muted: if dark { rgb(0x94A3B8) } else { rgb(0x475569) },
            radius_sm: 4.0,
            radius_md: 8.0,
            radius_lg: 12.0,
            reduce_motion,
        }
    }
}
