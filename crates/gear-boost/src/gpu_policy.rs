// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GPU Adaptive Performance Policy (`GearBoost` 3.0, §5).
//!
//! Enforces batched draw calls, texture reuse, visible region clipping, partial repaint,
//! bounded glyph atlas, zero continuous repaint when idle, and adaptive Liquid Glass settings.

use gear_shell::LiquidGlassAdaptiveMode;

#[derive(Clone, Debug, PartialEq)]
pub struct GpuRenderPolicy {
    pub batch_draw_commands: bool,
    pub reuse_textures: bool,
    pub clip_visible_regions: bool,
    pub partial_repaint_only: bool,
    pub continuous_repaint_when_idle: bool,
    pub glyph_atlas_budget_bytes: usize,
    pub blur_radius_px: f32,
    pub enable_specular_refraction: bool,
    pub enable_spring_animations: bool,
}

impl GpuRenderPolicy {
    pub fn for_mode(mode: LiquidGlassAdaptiveMode) -> Self {
        match mode {
            LiquidGlassAdaptiveMode::FullVisualQuality => Self {
                batch_draw_commands: true,
                reuse_textures: true,
                clip_visible_regions: true,
                partial_repaint_only: true,
                continuous_repaint_when_idle: false,
                glyph_atlas_budget_bytes: 32 * 1024 * 1024,
                blur_radius_px: 20.0,
                enable_specular_refraction: true,
                enable_spring_animations: true,
            },
            LiquidGlassAdaptiveMode::AdaptivePerformance => Self {
                batch_draw_commands: true,
                reuse_textures: true,
                clip_visible_regions: true,
                partial_repaint_only: true,
                continuous_repaint_when_idle: false,
                glyph_atlas_budget_bytes: 24 * 1024 * 1024,
                blur_radius_px: 14.0,
                enable_specular_refraction: true,
                enable_spring_animations: true,
            },
            LiquidGlassAdaptiveMode::ReducedTransparency => Self {
                batch_draw_commands: true,
                reuse_textures: true,
                clip_visible_regions: true,
                partial_repaint_only: true,
                continuous_repaint_when_idle: false,
                glyph_atlas_budget_bytes: 16 * 1024 * 1024,
                blur_radius_px: 0.0,
                enable_specular_refraction: false,
                enable_spring_animations: true,
            },
            LiquidGlassAdaptiveMode::ReducedMotion => Self {
                batch_draw_commands: true,
                reuse_textures: true,
                clip_visible_regions: true,
                partial_repaint_only: true,
                continuous_repaint_when_idle: false,
                glyph_atlas_budget_bytes: 24 * 1024 * 1024,
                blur_radius_px: 12.0,
                enable_specular_refraction: false,
                enable_spring_animations: false,
            },
            LiquidGlassAdaptiveMode::MaximumPerformance => Self {
                batch_draw_commands: true,
                reuse_textures: true,
                clip_visible_regions: true,
                partial_repaint_only: true,
                continuous_repaint_when_idle: false,
                glyph_atlas_budget_bytes: 12 * 1024 * 1024,
                blur_radius_px: 0.0,
                enable_specular_refraction: false,
                enable_spring_animations: false,
            },
        }
    }
}
