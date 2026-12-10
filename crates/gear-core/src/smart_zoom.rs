// Copyright (c) 2026 GearOffice Contributors (2Gear).
//! Smart Document Zoom & Viewport Display Policy (100% GearOffice-original, zero upstream dependencies).
//!
//! Ensures Writer, Spreadsheet, Presentation, and PDF documents open at a crisp, DPI-aware
//! comfortable reading scale without modifying OOXML file metadata or overriding manual zoom.

pub const ZOOM_POLICY_KEY: &str = "zoom.policy";
pub const ZOOM_WRITER_DEFAULT_KEY: &str = "zoom.writer_default";
pub const ZOOM_WRITER_FIT_WIDTH_KEY: &str = "zoom.writer_fit_width";
pub const ZOOM_SPREADSHEET_DEFAULT_KEY: &str = "zoom.spreadsheet_default";

pub const MIN_SMART_ZOOM: f32 = 0.25;
pub const MAX_SMART_ZOOM: f32 = 4.00;
pub const WRITER_COMFORT_MIN: f32 = 1.10;
pub const WRITER_COMFORT_MAX: f32 = 1.35;
pub const DEFAULT_WRITER_PERCENT: u16 = 120;
pub const DEFAULT_SPREADSHEET_PERCENT: u16 = 120;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SmartZoomPolicy {
    #[default]
    AutoSmart,
    AlwaysDefault,
    RestoreLast,
    UseDocumentZoom,
}

impl SmartZoomPolicy {
    pub fn as_key(self) -> &'static str {
        match self {
            Self::AutoSmart => "auto",
            Self::AlwaysDefault => "default",
            Self::RestoreLast => "restore_last",
            Self::UseDocumentZoom => "document",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key.trim().to_lowercase().as_str() {
            "default" | "always_default" => Self::AlwaysDefault,
            "restore" | "restore_last" => Self::RestoreLast,
            "document" | "file" | "use_document_zoom" => Self::UseDocumentZoom,
            _ => Self::AutoSmart,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmartZoomKind {
    Writer,
    Spreadsheet,
    Presentation,
    Pdf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SmartZoomConfig {
    pub policy: SmartZoomPolicy,
    pub writer_default_percent: u16,
    pub writer_fit_width: bool,
    pub spreadsheet_default_percent: u16,
}

impl Default for SmartZoomConfig {
    fn default() -> Self {
        Self {
            policy: SmartZoomPolicy::AutoSmart,
            writer_default_percent: DEFAULT_WRITER_PERCENT,
            writer_fit_width: true,
            spreadsheet_default_percent: DEFAULT_SPREADSHEET_PERCENT,
        }
    }
}

impl SmartZoomConfig {
    /// Loads Smart Zoom preferences from any key-value store callback (decoupled from storage backend).
    pub fn load_from(mut get: impl FnMut(&str) -> Option<String>) -> Self {
        let mut cfg = Self::default();
        if let Some(p) = get(ZOOM_POLICY_KEY) {
            cfg.policy = SmartZoomPolicy::from_key(&p);
        }
        if let Some(w) = get(ZOOM_WRITER_DEFAULT_KEY)
            && let Ok(pct) = w.trim().parse::<u16>()
        {
            cfg.writer_default_percent = pct.clamp(80, 200);
        }
        if let Some(fw) = get(ZOOM_WRITER_FIT_WIDTH_KEY) {
            cfg.writer_fit_width = !matches!(fw.trim().to_lowercase().as_str(), "0" | "false" | "off");
        }
        if let Some(s) = get(ZOOM_SPREADSHEET_DEFAULT_KEY)
            && let Ok(pct) = s.trim().parse::<u16>()
        {
            cfg.spreadsheet_default_percent = pct.clamp(100, 150);
        }
        cfg
    }

    /// Saves Smart Zoom preferences to any key-value store callback (never alters document XML).
    pub fn save_to(&self, mut set: impl FnMut(&str, &str)) {
        set(ZOOM_POLICY_KEY, self.policy.as_key());
        set(ZOOM_WRITER_DEFAULT_KEY, &self.writer_default_percent.clamp(80, 200).to_string());
        set(ZOOM_WRITER_FIT_WIDTH_KEY, if self.writer_fit_width { "true" } else { "false" });
        set(
            ZOOM_SPREADSHEET_DEFAULT_KEY,
            &self.spreadsheet_default_percent.clamp(100, 150).to_string(),
        );
    }

    pub fn writer_fallback_zoom(self) -> f32 {
        (self.writer_default_percent.clamp(80, 200) as f32 / 100.0).clamp(MIN_SMART_ZOOM, MAX_SMART_ZOOM)
    }

    pub fn spreadsheet_default_zoom(self) -> f32 {
        (self.spreadsheet_default_percent.clamp(100, 150) as f32 / 100.0).clamp(MIN_SMART_ZOOM, MAX_SMART_ZOOM)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SmartZoomInput {
    pub kind: SmartZoomKind,
    pub viewport_width_px: Option<f32>,
    pub page_width_px_at_100: Option<f32>,
    pub file_zoom_percent: Option<u16>,
    pub file_fit: bool,
    pub last_user_zoom: Option<Option<f32>>,
    pub current_zoom: Option<f32>,
    pub user_set_zoom: bool,
    pub config: SmartZoomConfig,
}

pub fn compute_smart_zoom(input: SmartZoomInput) -> Option<f32> {
    if input.user_set_zoom {
        return input.current_zoom;
    }
    match input.kind {
        SmartZoomKind::Writer => compute_writer_zoom(input),
        SmartZoomKind::Spreadsheet => compute_spreadsheet_zoom(input),
        SmartZoomKind::Presentation => compute_presentation_zoom(input),
        SmartZoomKind::Pdf => {
            if let Some(Some(z)) = input.last_user_zoom
                && input.config.policy == SmartZoomPolicy::RestoreLast
            {
                return Some(z.clamp(MIN_SMART_ZOOM, MAX_SMART_ZOOM));
            }
            Some(compute_writer_fit_width(input).unwrap_or(1.15))
        }
    }
}

fn compute_writer_fit_width(input: SmartZoomInput) -> Option<f32> {
    let vp = input.viewport_width_px.filter(|w| w.is_finite() && *w > 240.0)?;
    let page_w = input.page_width_px_at_100.filter(|w| w.is_finite() && *w > 100.0)?;
    let usable = (vp - 64.0).max(200.0);
    let raw_fit = usable / page_w;
    let min_scale = if raw_fit < WRITER_COMFORT_MIN {
        raw_fit.clamp(0.85, WRITER_COMFORT_MIN)
    } else {
        WRITER_COMFORT_MIN
    };
    let snapped = (raw_fit.clamp(min_scale, WRITER_COMFORT_MAX) * 20.0).round() / 20.0;
    Some(snapped.clamp(MIN_SMART_ZOOM, MAX_SMART_ZOOM))
}

fn compute_writer_zoom(input: SmartZoomInput) -> Option<f32> {
    match input.config.policy {
        SmartZoomPolicy::UseDocumentZoom => {
            if input.file_zoom_percent.is_none() && input.file_fit {
                None
            } else if let Some(pct) = input.file_zoom_percent {
                Some((pct as f32 / 100.0).clamp(MIN_SMART_ZOOM, MAX_SMART_ZOOM))
            } else {
                Some(input.config.writer_fallback_zoom())
            }
        }
        SmartZoomPolicy::RestoreLast => {
            if let Some(last) = input.last_user_zoom {
                last.map(|z| z.clamp(MIN_SMART_ZOOM, MAX_SMART_ZOOM))
            } else {
                Some(input.config.writer_fallback_zoom())
            }
        }
        SmartZoomPolicy::AlwaysDefault => Some(input.config.writer_fallback_zoom()),
        SmartZoomPolicy::AutoSmart => {
            if let Some(pct) = input.file_zoom_percent
                && (115..=160).contains(&pct)
            {
                return Some((pct as f32 / 100.0).clamp(MIN_SMART_ZOOM, MAX_SMART_ZOOM));
            }
            if input.config.writer_fit_width
                && let Some(fit) = compute_writer_fit_width(input)
            {
                return Some(fit);
            }
            Some(input.config.writer_fallback_zoom().clamp(WRITER_COMFORT_MIN, WRITER_COMFORT_MAX))
        }
    }
}

fn compute_spreadsheet_zoom(input: SmartZoomInput) -> Option<f32> {
    let default_z = input.config.spreadsheet_default_zoom();
    match input.config.policy {
        SmartZoomPolicy::UseDocumentZoom => {
            Some((input.file_zoom_percent.unwrap_or(100) as f32 / 100.0).clamp(MIN_SMART_ZOOM, MAX_SMART_ZOOM))
        }
        SmartZoomPolicy::RestoreLast => {
            if let Some(Some(z)) = input.last_user_zoom {
                Some(z.clamp(MIN_SMART_ZOOM, MAX_SMART_ZOOM))
            } else {
                Some(default_z)
            }
        }
        SmartZoomPolicy::AlwaysDefault => Some(default_z),
        SmartZoomPolicy::AutoSmart => match input.file_zoom_percent {
            None | Some(100) => Some(default_z),
            Some(pct) => Some((pct as f32 / 100.0).clamp(0.65, 2.0)),
        },
    }
}

fn compute_presentation_zoom(input: SmartZoomInput) -> Option<f32> {
    match input.config.policy {
        SmartZoomPolicy::UseDocumentZoom => input
            .file_zoom_percent
            .map(|pct| (pct as f32 / 100.0).clamp(MIN_SMART_ZOOM, MAX_SMART_ZOOM)),
        SmartZoomPolicy::RestoreLast => input.last_user_zoom.unwrap_or(None),
        SmartZoomPolicy::AutoSmart | SmartZoomPolicy::AlwaysDefault => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writer_auto_smart_uses_comfortable_reading_band() {
        let cfg = SmartZoomConfig::default();
        let z = compute_smart_zoom(SmartZoomInput {
            kind: SmartZoomKind::Writer,
            viewport_width_px: Some(1500.0),
            page_width_px_at_100: Some(794.0),
            file_zoom_percent: Some(100),
            file_fit: false,
            last_user_zoom: None,
            current_zoom: None,
            user_set_zoom: false,
            config: cfg,
        })
        .expect("Writer zoom");
        assert!((1.10..=1.35).contains(&z), "got {z}");
    }

    #[test]
    fn writer_narrow_viewport_fits_without_clipping() {
        let z = compute_smart_zoom(SmartZoomInput {
            kind: SmartZoomKind::Writer,
            viewport_width_px: Some(820.0),
            page_width_px_at_100: Some(794.0),
            file_zoom_percent: Some(100),
            file_fit: false,
            last_user_zoom: None,
            current_zoom: None,
            user_set_zoom: false,
            config: SmartZoomConfig::default(),
        })
        .unwrap();
        assert!((0.85..=1.05).contains(&z), "got {z}");
    }

    #[test]
    fn spreadsheet_elevates_default_100_to_120_and_honors_custom() {
        let cfg = SmartZoomConfig::default();
        assert_eq!(
            compute_smart_zoom(SmartZoomInput {
                kind: SmartZoomKind::Spreadsheet,
                viewport_width_px: Some(1600.0),
                page_width_px_at_100: None,
                file_zoom_percent: Some(100),
                file_fit: false,
                last_user_zoom: None,
                current_zoom: None,
                user_set_zoom: false,
                config: cfg,
            }),
            Some(1.20)
        );
        assert_eq!(
            compute_smart_zoom(SmartZoomInput {
                kind: SmartZoomKind::Spreadsheet,
                viewport_width_px: Some(1600.0),
                page_width_px_at_100: None,
                file_zoom_percent: Some(140),
                file_fit: false,
                last_user_zoom: None,
                current_zoom: None,
                user_set_zoom: false,
                config: cfg,
            }),
            Some(1.40)
        );
    }

    #[test]
    fn manual_zoom_is_never_overridden() {
        assert_eq!(
            compute_smart_zoom(SmartZoomInput {
                kind: SmartZoomKind::Writer,
                viewport_width_px: Some(820.0),
                page_width_px_at_100: Some(794.0),
                file_zoom_percent: Some(100),
                file_fit: false,
                last_user_zoom: None,
                current_zoom: Some(1.50),
                user_set_zoom: true,
                config: SmartZoomConfig::default(),
            }),
            Some(1.50)
        );
    }
}
