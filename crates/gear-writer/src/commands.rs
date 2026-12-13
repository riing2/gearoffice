// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Validated Native Word Edit Commands & Errors (`gear-writer` 1.0, §16, §19, §21, §28).

use std::fmt;

use gear_model_primitives::{ColorSpec, HalfPoint};
use gear_writer_formats::WriterFormatError;
use gear_writer_model::ParagraphAlign;

use crate::selection::{DocumentPosition, NavigationKind, Selection};

#[derive(Debug)]
pub enum WriterError {
    ReadOnlyCapabilityBlocked(Vec<String>),
    UnsupportedStructuralEdit(String),
    InvalidTarget(String),
    Format(WriterFormatError),
}

impl fmt::Display for WriterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReadOnlyCapabilityBlocked(reasons) => {
                write!(f, "native editing blocked by capability gate: {}", reasons.join("; "))
            }
            Self::UnsupportedStructuralEdit(msg) => {
                write!(f, "structural edit not yet supported by lossless serializer: {msg}")
            }
            Self::InvalidTarget(msg) => write!(f, "invalid edit target: {msg}"),
            Self::Format(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for WriterError {}

impl From<WriterFormatError> for WriterError {
    fn from(e: WriterFormatError) -> Self {
        Self::Format(e)
    }
}

/// Unified command set shared by UI ribbon/keyboard actions AND GearAI Writer (§16, §28).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriterCommand {
    InsertText {
        text: String,
        coalesce: bool,
    },
    Backspace,
    DeleteForward,
    ReplaceRunRange {
        body_paragraph_index: usize,
        run_index: usize,
        start_byte: usize,
        end_byte: usize,
        replacement: String,
    },
    SetRunFormatting {
        body_paragraph_index: usize,
        run_index: usize,
        bold: Option<bool>,
        italic: Option<bool>,
        font_size: Option<HalfPoint>,
        font_ascii: Option<String>,
        color: Option<ColorSpec>,
    },
    SetParagraphAlignment {
        body_paragraph_index: usize,
        align: ParagraphAlign,
    },
    /// Structural edits explicitly represented so callers receive a clear
    /// `UnsupportedStructuralEdit` error until full structural DOCX serialization is verified!
    SplitParagraph,
    MergeParagraph,
    SetSelection(Selection),
    Navigate {
        kind: NavigationKind,
        extend_selection: bool,
    },
    ImeUpdateComposition {
        anchor: DocumentPosition,
        preedit: String,
        cursor_range: Option<(usize, usize)>,
    },
    ImeCommitComposition,
    ImeCancelComposition,
    PastePlainText(String),
    Undo,
    Redo,
}
