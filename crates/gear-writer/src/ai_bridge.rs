// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Selection-Aware GearAI Writer Command Bridge (`gear-writer` 1.0, §8).
//!
//! Guarantees:
//! - AI reads ONLY the minimal selection / active paragraph context (never dumps entire
//!   private documents unnecessarily).
//! - Every AI mutation routes through the exact same validated `NativeWordSession::execute()`
//!   transactional & undoable command API as user edits.
//! - NEVER reports success if a mutation fails or is blocked by `LayoutCapabilityGate`!

use gear_model_primitives::{ColorSpec, HalfPoint};
use gear_typography::FontDatabase;
use gear_writer_model::ParagraphAlign;

use crate::commands::{WriterCommand, WriterError};
use crate::selection::Selection;
use crate::session::NativeWordSession;

/// Minimal selection-scoped context provided to GearAI Writer.
#[derive(Clone, Debug)]
pub struct AiWordSelectionContext {
    pub selection: Selection,
    pub selected_text: Option<String>,
    pub active_paragraph_index: usize,
    pub active_paragraph_text: Option<String>,
    pub can_edit_natively: bool,
    pub document_revision: u64,
}

/// Structured, validated AI actions allowed on `NativeWordSession`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AiWordAction {
    ReplaceSelectionText(String),
    ReplaceRunText {
        body_paragraph_index: usize,
        run_index: usize,
        start_byte: usize,
        end_byte: usize,
        replacement: String,
    },
    FormatActiveRun {
        bold: Option<bool>,
        italic: Option<bool>,
        font_size: Option<HalfPoint>,
        font_ascii: Option<String>,
        color: Option<ColorSpec>,
    },
    AlignActiveParagraph(ParagraphAlign),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiActionResult {
    pub succeeded: bool,
    pub new_revision: u64,
    pub message: String,
}

/// Captures minimal selection-aware context without cloning the whole document.
pub fn capture_ai_context(session: &NativeWordSession) -> AiWordSelectionContext {
    let active_p = session.selection.focus.body_paragraph_index;
    AiWordSelectionContext {
        selection: session.selection,
        selected_text: session.copy_selected_text(),
        active_paragraph_index: active_p,
        active_paragraph_text: session.paragraph_plain_text(active_p),
        can_edit_natively: session.can_edit_natively(),
        document_revision: session.document.revision.0,
    }
}

/// Executes a validated AI action strictly within selection/target scope as an undoable transaction.
/// Returns `Err(WriterError)` (never false success!) if the mutation is out of range or blocked.
pub fn execute_ai_word_action(
    session: &mut NativeWordSession,
    action: AiWordAction,
    font_db: &FontDatabase,
) -> Result<AiActionResult, WriterError> {
    if !session.can_edit_natively() {
        return Err(WriterError::ReadOnlyCapabilityBlocked(
            session.capability_gate.unsupported_reasons.clone(),
        ));
    }

    let cmd = match action {
        AiWordAction::ReplaceSelectionText(text) => {
            let (s, e) = session.selection.ordered();
            if s.body_paragraph_index != e.body_paragraph_index || s.run_index != e.run_index {
                return Err(WriterError::InvalidTarget(
                    "AI ReplaceSelectionText currently requires selection within a single run to preserve mixed formatting"
                        .to_string(),
                ));
            }
            WriterCommand::ReplaceRunRange {
                body_paragraph_index: s.body_paragraph_index,
                run_index: s.run_index,
                start_byte: s.byte_offset,
                end_byte: e.byte_offset,
                replacement: text,
            }
        }
        AiWordAction::ReplaceRunText {
            body_paragraph_index,
            run_index,
            start_byte,
            end_byte,
            replacement,
        } => WriterCommand::ReplaceRunRange {
            body_paragraph_index,
            run_index,
            start_byte,
            end_byte,
            replacement,
        },
        AiWordAction::FormatActiveRun {
            bold,
            italic,
            font_size,
            font_ascii,
            color,
        } => {
            let pos = session.selection.focus;
            WriterCommand::SetRunFormatting {
                body_paragraph_index: pos.body_paragraph_index,
                run_index: pos.run_index,
                bold,
                italic,
                font_size,
                font_ascii,
                color,
            }
        }
        AiWordAction::AlignActiveParagraph(align) => WriterCommand::SetParagraphAlignment {
            body_paragraph_index: session.selection.focus.body_paragraph_index,
            align,
        },
    };

    session.execute(cmd, font_db)?;
    Ok(AiActionResult {
        succeeded: true,
        new_revision: session.document.revision.0,
        message: "AI mutation applied as undoable native transaction".to_string(),
    })
}
