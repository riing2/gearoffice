// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Error types for `gear-writer-formats` 1.1.

use std::fmt;

use gear_ooxml::PackageError;

#[derive(Debug)]
pub enum WriterFormatError {
    Package(PackageError),
    Io(std::io::Error),
    InvalidDocument(String),
    UnsupportedFormat(String),
    SourceConflict(String),
    ValidationFailed(String),
    MutationOutOfRange(String),
    ProtectedInlineBoundary(String),
    SignedDocumentModificationBlocked,
}

impl fmt::Display for WriterFormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Package(e) => write!(f, "OOXML package error: {e}"),
            Self::Io(e) => write!(f, "I/O error: {e}"),
            Self::InvalidDocument(m) => write!(f, "invalid WordprocessingML document: {m}"),
            Self::UnsupportedFormat(m) => write!(f, "unsupported Word format: {m}"),
            Self::SourceConflict(m) => write!(f, "source document changed on disk: {m}"),
            Self::ValidationFailed(m) => write!(f, "output package validation failed: {m}"),
            Self::MutationOutOfRange(m) => write!(f, "mutation target out of range: {m}"),
            Self::ProtectedInlineBoundary(m) => {
                write!(f, "mutation crosses protected or multi-run inline boundary: {m}")
            }
            Self::SignedDocumentModificationBlocked => write!(
                f,
                "document contains digital signatures; modifying signed content will invalidate signatures"
            ),
        }
    }
}

impl std::error::Error for WriterFormatError {}

impl From<PackageError> for WriterFormatError {
    fn from(e: PackageError) -> Self {
        Self::Package(e)
    }
}

impl From<std::io::Error> for WriterFormatError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}
