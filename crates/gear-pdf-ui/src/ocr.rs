// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Local-first OCR integration contract (`gear-pdf-ui` 1.0, §4, §6).
//!
//! Privacy rules:
//! - OCR is strictly opt-in and local-first (`allow_cloud_ocr = false` by default).
//! - NEVER automatically modifies the source PDF on disk.
//! - NEVER sends PDF page content or images to DeepSeek or external AI endpoints.

use gear_pdf::PdfRect;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalOcrPolicy {
    pub prefer_local_engine: bool,
    pub allow_cloud_ocr: bool,
    pub modify_source_automatically: bool,
}

impl Default for LocalOcrPolicy {
    fn default() -> Self {
        Self {
            prefer_local_engine: true,
            allow_cloud_ocr: false,
            modify_source_automatically: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LocalOcrWord {
    pub text: String,
    pub bounds_pt: PdfRect,
    pub confidence: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LocalOcrPageResult {
    pub page_index: usize,
    pub words: Vec<LocalOcrWord>,
    pub engine_name: String,
}

/// Optional local OCR backend adapter (e.g. Windows.Media.Ocr / local Tesseract).
pub trait LocalOcrAdapter {
    fn engine_name(&self) -> &str;
    fn recognize_page_rgba(
        &self,
        page_index: usize,
        width_px: u32,
        height_px: u32,
        rgba_bytes: &[u8],
    ) -> Result<LocalOcrPageResult, String>;
}
