// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Explicit Import / Export / Format Conversion Contract (`gear-formats` 1.0, §6).
//!
//! Enforces strict separation between:
//! - `NativeOpen` (preserves source format & path — e.g. ODS stays ODS, DOCX stays DOCX)
//! - `ImportAsNew` (opens legacy binary/template as untitled new document without overwriting source)
//! - `ExplicitConversion` (only when user explicitly confirms conversion + reviews feature-loss warnings)
//! - `Export` (writes a separate output artifact such as PDF/CSV without altering the source document)

use crate::registry::SourceFormat;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenDisposition {
    NativeOpen,
    ImportAsNew,
    ExplicitConversion,
    Export,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConversionWarning {
    pub code: &'static str,
    pub message: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConversionPlan {
    pub source: SourceFormat,
    pub target: SourceFormat,
    pub disposition: OpenDisposition,
    pub requires_user_confirmation: bool,
    pub overwrites_source_allowed: bool,
    pub warnings: Vec<ConversionWarning>,
}

/// Evaluates the safety contract for saving/converting `source` into `target` (§6).
pub fn plan_format_conversion(
    source: SourceFormat,
    target: SourceFormat,
    user_confirmed: bool,
) -> ConversionPlan {
    if source == target && !source.is_template() {
        return ConversionPlan {
            source,
            target,
            disposition: OpenDisposition::NativeOpen,
            requires_user_confirmation: false,
            overwrites_source_allowed: true,
            warnings: Vec::new(),
        };
    }

    let mut warnings = Vec::new();
    if matches!(
        (source, target),
        (SourceFormat::Docm, SourceFormat::Docx)
            | (SourceFormat::Xlsm, SourceFormat::Xlsx)
            | (SourceFormat::Pptm, SourceFormat::Pptx)
    ) {
        warnings.push(ConversionWarning {
            code: "MACRO_STRIP",
            message: "Converting from macro-enabled format will permanently remove VBA macros in the target file.",
        });
    }
    if matches!(target, SourceFormat::Csv | SourceFormat::Tsv) {
        warnings.push(ConversionWarning {
            code: "LOSSY_TEXT_GRID",
            message: "CSV/TSV only preserves the active sheet's raw values; formulas, styles, and other sheets will not be saved.",
        });
    }
    if matches!(target, SourceFormat::Txt) {
        warnings.push(ConversionWarning {
            code: "LOSSY_PLAIN_TEXT",
            message: "Plain TXT removes all formatting, tables, images, and layout structure.",
        });
    }
    if matches!(
        (source, target),
        (SourceFormat::Ods, SourceFormat::Xlsx)
            | (SourceFormat::Odt, SourceFormat::Docx)
            | (SourceFormat::Odp, SourceFormat::Pptx)
    ) {
        warnings.push(ConversionWarning {
            code: "ODF_TO_OOXML",
            message: "Converting OpenDocument to OOXML may alter ODF-specific styles or OpenFormula metadata.",
        });
    }

    let disposition = if target == SourceFormat::Pdf {
        OpenDisposition::Export
    } else if source.is_template()
        || matches!(source, SourceFormat::Doc | SourceFormat::Xls | SourceFormat::Ppt)
    {
        OpenDisposition::ImportAsNew
    } else {
        OpenDisposition::ExplicitConversion
    };

    ConversionPlan {
        source,
        target,
        disposition,
        requires_user_confirmation: !user_confirmed,
        // NEVER overwrite the source document during format conversion!
        overwrites_source_allowed: false,
        warnings,
    }
}
