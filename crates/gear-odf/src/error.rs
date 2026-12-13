// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Error types for `gear-odf` 1.0.

use std::fmt;

#[derive(Debug)]
pub enum OdfError {
    Io(std::io::Error),
    Package(String),
    InvalidFormat(String),
    Encrypted(String),
    Xml(String),
    ResourceLimit(String),
    ArithmeticOverflow(String),
    OutOfBounds(String),
}

impl fmt::Display for OdfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "ODF I/O error: {e}"),
            Self::Package(s) => write!(f, "ODF package error: {s}"),
            Self::InvalidFormat(s) => write!(f, "Invalid ODF format: {s}"),
            Self::Encrypted(s) => write!(f, "Encrypted ODF package: {s}"),
            Self::Xml(s) => write!(f, "ODF XML error: {s}"),
            Self::ResourceLimit(s) => write!(f, "ODF resource limit exceeded: {s}"),
            Self::ArithmeticOverflow(s) => write!(f, "ODF repeat arithmetic overflow: {s}"),
            Self::OutOfBounds(s) => write!(f, "ODF coordinate out of bounds: {s}"),
        }
    }
}

impl std::error::Error for OdfError {}

impl From<std::io::Error> for OdfError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}
