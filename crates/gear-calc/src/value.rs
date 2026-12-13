// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Exact Calculation Value Model for `gear-calc`.

use std::sync::Arc;

use crate::error::CalcError;

/// Exact calculation value distinguishing Blank, EmptyString, Number, Text, Boolean, Error,
/// and PendingDependency (unloaded cross-sheet reference — NEVER coerced to fake 0!).
#[derive(Clone, Debug, PartialEq)]
pub enum CalcValue {
    Blank,
    EmptyString,
    Number(f64),
    Text(Arc<str>),
    Boolean(bool),
    Error(CalcError),
    PendingDependency(usize),
}

impl CalcValue {
    #[inline]
    pub fn text(s: impl AsRef<str>) -> Self {
        let s = s.as_ref();
        if s.is_empty() {
            Self::EmptyString
        } else {
            Self::Text(Arc::from(s))
        }
    }

    #[inline]
    pub fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
    }

    #[inline]
    pub fn is_pending(&self) -> bool {
        matches!(self, Self::PendingDependency(_))
    }

    #[inline]
    pub fn is_blank(&self) -> bool {
        matches!(self, Self::Blank)
    }

    pub fn as_str_slice(&self) -> Option<&str> {
        match self {
            Self::EmptyString => Some(""),
            Self::Text(s) => Some(s.as_ref()),
            _ => None,
        }
    }
}
