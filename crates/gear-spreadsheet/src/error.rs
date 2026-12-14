// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Error types for `gear-spreadsheet`.

use std::fmt;

use gear_ooxml::PackageError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GearSpreadsheetError {
    Package(String),
    SheetOutOfRange(usize),
    SheetUnloaded(String),
    RangeNotLoaded { sheet: String, row: u32, col: u32 },
    MetadataIncomplete(String),
    WorkbookClosed,
    Cancelled,
    StaleGeneration,
    SourceModified(String),
    SaveFailed(String),
    ResourceLimit(String),
    InvalidOperation(String),
}

impl fmt::Display for GearSpreadsheetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Package(s) => write!(f, "OOXML package error: {s}"),
            Self::SheetOutOfRange(i) => write!(f, "Worksheet index {i} out of range"),
            Self::SheetUnloaded(s) => write!(f, "Cannot edit unloaded worksheet '{s}'"),
            Self::RangeNotLoaded { sheet, row, col } => {
                write!(f, "Cell ({row},{col}) in worksheet '{sheet}' is not yet loaded")
            }
            Self::MetadataIncomplete(s) => {
                write!(f, "Worksheet '{s}' metadata is not yet complete for safe editing")
            }
            Self::WorkbookClosed => write!(f, "Workbook is closed"),
            Self::Cancelled => write!(f, "Worksheet operation cancelled"),
            Self::StaleGeneration => write!(f, "Stale worksheet load generation discarded"),
            Self::SourceModified(s) => write!(f, "Source file modified externally: {s}"),
            Self::SaveFailed(s) => write!(f, "Save failed: {s}"),
            Self::ResourceLimit(s) => write!(f, "Resource limit exceeded: {s}"),
            Self::InvalidOperation(s) => write!(f, "Invalid spreadsheet operation: {s}"),
        }
    }
}

impl std::error::Error for GearSpreadsheetError {}

impl From<PackageError> for GearSpreadsheetError {
    fn from(err: PackageError) -> Self {
        match err {
            PackageError::SourceModified(s) => Self::SourceModified(s),
            PackageError::Cancelled(_) => Self::Cancelled,
            PackageError::SecurityLimit(s) => Self::ResourceLimit(s),
            other => Self::Package(other.to_string()),
        }
    }
}

impl From<std::io::Error> for GearSpreadsheetError {
    fn from(err: std::io::Error) -> Self {
        Self::SaveFailed(err.to_string())
    }
}
