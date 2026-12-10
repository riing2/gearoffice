// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! Thin settings adapter re-exporting GearOffice's independent `gear_core::smart_zoom` engine.

pub use gear_core::smart_zoom::*;

/// Loads persistent Smart Zoom preferences from `ibis-office-base::settings`.
pub fn load_config() -> SmartZoomConfig {
    SmartZoomConfig::load_from(crate::settings::get)
}

/// Saves persistent Smart Zoom preferences into `ibis-office-base::settings`.
pub fn save_config(cfg: &SmartZoomConfig) {
    cfg.save_to(crate::settings::set);
}
