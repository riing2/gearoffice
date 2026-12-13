// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Independent Application Services (`gear-shell` 1.0, §4).
//!
//! Replaces legacy shell service silos with clean, reusable contracts backed by `gear-core`:
//! Settings, AppData, Localization, Theme/Liquid Glass Adaptive Mode, Accessibility, Notifications.

use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiquidGlassAdaptiveMode {
    AdaptivePerformance,
    FullVisualQuality,
    ReducedTransparency,
    ReducedMotion,
    MaximumPerformance,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessibilityConfig {
    pub high_contrast: bool,
    pub reduced_motion: bool,
    pub screen_reader_hints: bool,
}

impl Default for AccessibilityConfig {
    fn default() -> Self {
        Self {
            high_contrast: false,
            reduced_motion: false,
            screen_reader_hints: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct AppDataPaths {
    pub config_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub recovery_dir: PathBuf,
}

impl AppDataPaths {
    pub fn resolve_default() -> Self {
        let base = std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("XDG_DATA_HOME"))
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join(gear_core::product::NAME);
        Self {
            config_dir: base.join("config"),
            cache_dir: base.join("cache"),
            recovery_dir: base.join("recovery"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct SettingsStore {
    pub locale: String,
    pub theme: ThemeMode,
    pub graphics_mode: LiquidGlassAdaptiveMode,
    pub accessibility: AccessibilityConfig,
    pub autosave_interval_secs: u64,
    pub custom_kv: HashMap<String, String>,
}

impl Default for SettingsStore {
    fn default() -> Self {
        Self {
            locale: "vi-VN".to_string(),
            theme: ThemeMode::System,
            graphics_mode: LiquidGlassAdaptiveMode::AdaptivePerformance,
            accessibility: AccessibilityConfig::default(),
            autosave_interval_secs: 60,
            custom_kv: HashMap::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationSeverity {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationItem {
    pub severity: NotificationSeverity,
    pub message: String,
}

pub struct ShellServices {
    pub paths: AppDataPaths,
    pub settings: SettingsStore,
    pub notifications: Vec<NotificationItem>,
}

impl Default for ShellServices {
    fn default() -> Self {
        Self {
            paths: AppDataPaths::resolve_default(),
            settings: SettingsStore::default(),
            notifications: Vec::new(),
        }
    }
}

impl ShellServices {
    pub fn notify(&mut self, severity: NotificationSeverity, message: impl Into<String>) {
        self.notifications.push(NotificationItem {
            severity,
            message: message.into(),
        });
        if self.notifications.len() > 64 {
            self.notifications.remove(0);
        }
    }
}
