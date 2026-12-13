// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Multi-Office Native AI Command Contracts (`gear-ai-router` 2.0, §§4–7, §10).
//!
//! Zero `ibis-doc-model` dependencies! Each office module exposes typed, validated,
//! capability-checked commands routed to its authoritative native Gear engine:
//! - Writer -> `NativeWordSession` (§4)
//! - Spreadsheet -> Unified Workbook Runtime (§5)
//! - Presentation -> `gear-presentation-model` (§6)
//! - PDF -> `NativePdfSession` (opt-in, scope-restricted, never fakes object edits with overlays, §7)

use serde::{Deserialize, Serialize};

use gear_ai_transport::{
    ExecutionLocality, ExternalPayloadPolicy, ValidatedCommand,
};

/// Typed Writer AI commands targeting `NativeWordSession` (§4).
/// Preserves mixed formatting, selection scope, source nodes, and Unicode.
/// NEVER fabricates dates, places, legal citations, or numbers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WriterNativeAiCommand {
    InsertSelectedText {
        paragraph_index: usize,
        char_offset: usize,
        text: String,
    },
    RewriteSelectedText {
        paragraph_index: usize,
        start_char: usize,
        end_char: usize,
        replacement: String,
    },
    SummarizeSelection {
        start_paragraph: usize,
        end_paragraph: usize,
    },
    FormatDocument {
        paragraph_indices: Vec<usize>,
        font_family: Option<String>,
        font_size_half_pt: Option<u32>,
        alignment: Option<String>,
    },
    GenerateAdminDocument {
        template_kind: String,
        /// Explicit user-supplied fields only; missing fields MUST remain placeholders `[...]`!
        user_fields: Vec<(String, String)>,
    },
    CreateTable {
        after_paragraph: usize,
        rows: usize,
        cols: usize,
        headers: Vec<String>,
    },
    EditSupportedStyle {
        style_id: String,
        bold: Option<bool>,
        italic: Option<bool>,
    },
}

/// Typed Spreadsheet cell value preserving leading zeros, identifiers, dates, and formulas (§5).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TypedSpreadsheetValue {
    /// Explicitly stored as text so leading zeros (`"001234"`) and IDs are NEVER coerced to floats!
    TextPreservingLeadingZeros(String),
    Number(f64),
    Bool(bool),
    Formula(String),
    IsoDate(String),
    Empty,
}

/// Typed Spreadsheet AI commands targeting unified workbook runtime (§5).
/// Bulk operations execute LOCALLY without uploading hundreds of thousands of rows to DeepSeek!
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SpreadsheetNativeAiCommand {
    ReadRange {
        sheet_name: String,
        a1_range: String,
    },
    AnalyzeFormulas {
        sheet_name: String,
        a1_range: String,
    },
    SetTypedValues {
        sheet_name: String,
        updates: Vec<(String, TypedSpreadsheetValue)>,
    },
    FillRangeLocal {
        sheet_name: String,
        source_range: String,
        target_range: String,
    },
    FilterSortLocal {
        sheet_name: String,
        a1_range: String,
        sort_column_offset: usize,
        ascending: bool,
    },
    DeduplicateLocal {
        sheet_name: String,
        a1_range: String,
        key_column_offsets: Vec<usize>,
    },
    TransformDatesTextLocal {
        sheet_name: String,
        a1_range: String,
        transform_kind: String,
    },
    GenerateSupportedChart {
        sheet_name: String,
        data_range: String,
        chart_kind: String,
        title: String,
    },
}

impl SpreadsheetNativeAiCommand {
    /// Determines whether this command MUST run locally without sending rows to cloud AI (§5, §8).
    pub fn locality(&self, estimated_rows: usize, policy: &ExternalPayloadPolicy) -> ExecutionLocality {
        match self {
            Self::FillRangeLocal { .. }
            | Self::FilterSortLocal { .. }
            | Self::DeduplicateLocal { .. }
            | Self::TransformDatesTextLocal { .. } => ExecutionLocality::LocalOnly,
            _ if policy.should_execute_spreadsheet_locally(estimated_rows) => {
                ExecutionLocality::LocalOnly
            }
            _ => ExecutionLocality::ExternalDeepSeekApi,
        }
    }
}

/// Typed Presentation AI commands targeting `gear-presentation-model` (§6).
/// Never duplicates legacy slide models!
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PresentationNativeAiCommand {
    CreateSlide {
        after_slide_index: usize,
        layout_name: Option<String>,
        title: Option<String>,
    },
    RewriteSlideText {
        slide_index: usize,
        shape_id: String,
        new_text: String,
    },
    ArrangeShape {
        slide_index: usize,
        shape_id: String,
        x_emu: i64,
        y_emu: i64,
        cx_emu: i64,
        cy_emu: i64,
    },
    GenerateTableOrChart {
        slide_index: usize,
        kind: String,
        rows: Vec<Vec<String>>,
    },
    ApplyExistingTheme {
        theme_name: String,
    },
}

/// Typed PDF AI commands targeting `NativePdfSession` (§7).
/// Strictly opt-in & page-scoped; NEVER claims an object edit when only adding an annotation!
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PdfNativeAiCommand {
    SummarizeSelectedPages {
        page_indices: Vec<usize>,
    },
    FindInSelectedPages {
        page_indices: Vec<usize>,
        query: String,
    },
    AddNativeAnnotation {
        page_index: usize,
        rect_pt: [f64; 4],
        contents: String,
    },
    /// True source content-stream object edit (fails cleanly if encoding is unsupported;
    /// NEVER silently falls back to a white rectangle overlay!).
    EditNativeTextObject {
        page_index: usize,
        object_index: usize,
        new_text: String,
    },
}

/// Validates a PDF AI command against explicit user page-scope authorization (§7, §8).
pub fn validate_pdf_ai_command(
    cmd: PdfNativeAiCommand,
    document_id: impl Into<String>,
    expected_revision: u64,
    authorized_pages: &[usize],
) -> Result<ValidatedCommand<PdfNativeAiCommand>, String> {
    let target_pages: Vec<usize> = match &cmd {
        PdfNativeAiCommand::SummarizeSelectedPages { page_indices }
        | PdfNativeAiCommand::FindInSelectedPages { page_indices, .. } => page_indices.clone(),
        PdfNativeAiCommand::AddNativeAnnotation { page_index, .. }
        | PdfNativeAiCommand::EditNativeTextObject { page_index, .. } => vec![*page_index],
    };
    if target_pages.is_empty() {
        return Err("PDF AI command requires at least one explicitly selected page".to_string());
    }
    for p in &target_pages {
        if !authorized_pages.contains(p) {
            return Err(format!(
                "PDF page {p} is outside the user-authorized AI scope (privacy policy §7/§8)"
            ));
        }
    }
    let is_mutating = matches!(
        cmd,
        PdfNativeAiCommand::AddNativeAnnotation { .. }
            | PdfNativeAiCommand::EditNativeTextObject { .. }
    );
    Ok(ValidatedCommand {
        command: cmd,
        document_id: document_id.into(),
        expected_revision,
        is_mutating,
        requires_explicit_authorization: true,
    })
}
