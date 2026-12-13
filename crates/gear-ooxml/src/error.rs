// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Typed errors for `gear-ooxml` (zero legacy `ibis-*` dependencies).

use std::fmt;

/// Error categories produced by `gear-ooxml` package, ZIP, XML, OPC, and validation layers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackageError {
    Io(String),
    Zip(String),
    SecurityLimit(String),
    Xml(String),
    Opc(String),
    Validation(String),
    SourceModified(String),
    Cancelled(String),
    NotFound(String),
}

impl PackageError {
    pub fn message(&self) -> &str {
        match self {
            Self::Io(s)
            | Self::Zip(s)
            | Self::SecurityLimit(s)
            | Self::Xml(s)
            | Self::Opc(s)
            | Self::Validation(s)
            | Self::SourceModified(s)
            | Self::Cancelled(s)
            | Self::NotFound(s) => s,
        }
    }
}

impl fmt::Display for PackageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(s) => write!(f, "I/O error: {s}"),
            Self::Zip(s) => write!(f, "ZIP error: {s}"),
            Self::SecurityLimit(s) => write!(f, "Security limit exceeded: {s}"),
            Self::Xml(s) => write!(f, "XML error: {s}"),
            Self::Opc(s) => write!(f, "OPC error: {s}"),
            Self::Validation(s) => write!(f, "Validation error: {s}"),
            Self::SourceModified(s) => write!(f, "Source file modified: {s}"),
            Self::Cancelled(s) => write!(f, "Operation cancelled: {s}"),
            Self::NotFound(s) => write!(f, "Part not found: {s}"),
        }
    }
}

impl std::error::Error for PackageError {}

impl From<std::io::Error> for PackageError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e.to_string())
    }
}
