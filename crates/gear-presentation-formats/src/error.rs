// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Error types for `gear-presentation-formats` 1.0.

use std::fmt;

use gear_ooxml::PackageError;

#[derive(Debug)]
pub enum PresentationFormatError {
    Package(PackageError),
    Io(std::io::Error),
    InvalidPresentation(String),
    SourceConflict(String),
    ValidationFailed(String),
    MutationOutOfRange(String),
    SignedPresentationBlocked,
}

impl fmt::Display for PresentationFormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Package(e) => write!(f, "OOXML package error: {e}"),
            Self::Io(e) => write!(f, "I/O error: {e}"),
            Self::InvalidPresentation(m) => write!(f, "invalid PresentationML package: {m}"),
            Self::SourceConflict(m) => write!(f, "source presentation changed on disk: {m}"),
            Self::ValidationFailed(m) => write!(f, "output presentation validation failed: {m}"),
            Self::MutationOutOfRange(m) => write!(f, "presentation mutation target out of range: {m}"),
            Self::SignedPresentationBlocked => write!(
                f,
                "presentation contains digital signatures; modifying signed content will invalidate signatures"
            ),
        }
    }
}

impl std::error::Error for PresentationFormatError {}

impl From<PackageError> for PresentationFormatError {
    fn from(e: PackageError) -> Self {
        Self::Package(e)
    }
}

impl From<std::io::Error> for PresentationFormatError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}
