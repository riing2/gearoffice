// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Error types for `gear-pdf` 1.0.

use std::fmt;

#[derive(Debug)]
pub enum PdfError {
    Io(std::io::Error),
    Malformed(String),
    SecurityLimit(String),
    Encrypted(String),
    CyclicReference(u32),
    UnsupportedFilter(String),
    MutationOutOfRange(String),
    SourceConflict(String),
    ValidationFailed(String),
    SignedDocumentModificationBlocked,
    /// Object-level text edit cannot be performed safely without risking corrupted glyph encoding.
    /// Callers must surface this clearly or offer explicitly labeled Annotation Mode instead of
    /// silently drawing a background-colored rectangle over original text.
    UnsupportedObjectEdit(String),
}

impl fmt::Display for PdfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "PDF I/O error: {e}"),
            Self::Malformed(m) => write!(f, "malformed PDF: {m}"),
            Self::SecurityLimit(m) => write!(f, "PDF security limit exceeded: {m}"),
            Self::Encrypted(m) => write!(f, "encrypted PDF requires valid credentials: {m}"),
            Self::CyclicReference(obj) => write!(f, "cyclic PDF indirect reference at object {obj}"),
            Self::UnsupportedFilter(name) => write!(f, "unsupported PDF stream filter: {name}"),
            Self::MutationOutOfRange(m) => write!(f, "PDF mutation target out of range: {m}"),
            Self::SourceConflict(m) => write!(f, "source PDF modified externally: {m}"),
            Self::ValidationFailed(m) => write!(f, "staged PDF validation failed: {m}"),
            Self::SignedDocumentModificationBlocked => write!(
                f,
                "PDF contains digital signatures; modifying signed content will invalidate signatures"
            ),
            Self::UnsupportedObjectEdit(reason) => write!(
                f,
                "cannot safely edit PDF text object in place: {reason}"
            ),
        }
    }
}

impl std::error::Error for PdfError {}

impl From<std::io::Error> for PdfError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}
