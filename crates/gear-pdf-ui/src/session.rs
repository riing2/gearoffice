// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Authoritative Native PDF Session (`gear-pdf-ui` 1.0, §1, §3, §4, §5, §6).
//!
//! - `gear_pdf::PdfDocument` is the single authoritative document model.
//! - Every object-level text edit is validated BEFORE queueing so unsafe font/encoding edits
//!   explicitly return `PdfEditOutcome::RequiresAnnotationMode` rather than painting a fake
//!   background-colored rectangle over original text.
//! - Failed saves preserve both the original file on disk AND all unsaved edits in memory.
//! - Successful saves rebind `PdfDocument` and `source_identity` so repeated Ctrl+S and Save As
//!   work reliably across multiple revisions.
//! - Privacy: `PdfPrivacyPolicy::default()` forbids sending PDF content to DeepSeek AI and
//!   forbids logging confidential document text.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use gear_pdf::{
    EditableTextObject, PdfCapabilityGate, PdfChangeset, PdfDocument, PdfError, PdfMutation,
    PdfSaveReport, PdfSourceIdentity, RedactionPlan, RedactionReport,
    apply_redaction_and_rewrite_transactional, encode_replacement_text,
    extract_editable_text_objects, save_pdf_changeset_transactional,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfPrivacyPolicy {
    /// NEVER send PDF content to DeepSeek or cloud AI by default (§6).
    pub send_pdf_to_ai_by_default: bool,
    /// NEVER log confidential PDF text strings to stdout/files (§6).
    pub log_confidential_content: bool,
    /// Prefer local OCR implementation when user explicitly invokes OCR (§6).
    pub prefer_local_ocr: bool,
}

impl Default for PdfPrivacyPolicy {
    fn default() -> Self {
        Self {
            send_pdf_to_ai_by_default: false,
            log_confidential_content: false,
            prefer_local_ocr: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PdfEditOutcome {
    /// Source content-stream text object was updated cleanly without overlays.
    AppliedObjectEdit { page_index: usize, revision: u64 },
    /// Object cannot be safely edited in-place; caller should inform user or explicitly offer
    /// labeled Annotation Mode instead of pretending to edit source text.
    RequiresAnnotationMode { reason: String },
}

pub struct NativePdfSession {
    pub doc: PdfDocument,
    pub path: PathBuf,
    pub revision: u64,
    pub pending_changeset: PdfChangeset,
    undo_stack: Vec<PdfMutation>,
    redo_stack: Vec<PdfMutation>,
    pub invalidated_pages: HashSet<usize>,
    pub privacy: PdfPrivacyPolicy,
}

impl NativePdfSession {
    /// Opens a PDF progressively via `gear_pdf::PdfDocument::open`.
    pub fn open(path: &Path) -> Result<Self, PdfError> {
        Self::open_with_password(path, None)
    }

    /// Opens a PDF progressively with an optional user password (supports XRef streams,
    /// Object Streams, and password-protected PDFs without bypassing permissions).
    pub fn open_with_password(path: &Path, password: Option<&str>) -> Result<Self, PdfError> {
        let doc = PdfDocument::open_with_password(
            path,
            password,
            gear_pdf::PdfSecurityLimits::default(),
        )?;
        Ok(Self {
            path: path.to_path_buf(),
            doc,
            revision: 0,
            pending_changeset: PdfChangeset::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            invalidated_pages: HashSet::new(),
            privacy: PdfPrivacyPolicy::default(),
        })
    }

    /// Lazily renders `page_index` via `GearPdfNativeRenderer` with cooperative cancellation.
    pub fn render_page_native(
        &self,
        page_index: usize,
        cancel: Option<&std::sync::atomic::AtomicBool>,
    ) -> Result<gear_pdf::GearPdfPageDisplayList, PdfError> {
        self.doc.render_page_native(page_index, cancel)
    }

    pub fn capabilities(&self) -> &PdfCapabilityGate {
        &self.doc.capabilities
    }

    pub fn source_identity(&self) -> &PdfSourceIdentity {
        &self.doc.source_identity
    }

    pub fn page_count(&self) -> usize {
        self.doc.pages.len()
    }

    pub fn is_dirty(&self) -> bool {
        !self.pending_changeset.is_empty()
    }

    /// Inspects editable text objects on `page_index` on demand (never decodes whole PDF).
    pub fn inspect_page_text_objects(
        &self,
        page_index: usize,
    ) -> Result<Vec<EditableTextObject>, PdfError> {
        let decoded = self.doc.decode_page_content_stream(page_index)?;
        Ok(extract_editable_text_objects(&decoded, None))
    }

    /// Attempts a true object-level text edit on `page_index` at `object_index` (§3).
    /// NEVER fakes deletion with a background-colored rectangle!
    pub fn edit_text_object(
        &mut self,
        page_index: usize,
        object_index: usize,
        new_text: String,
    ) -> Result<PdfEditOutcome, PdfError> {
        let objects = self.inspect_page_text_objects(page_index)?;
        let Some(target) = objects.get(object_index) else {
            return Err(PdfError::MutationOutOfRange(format!(
                "text object {object_index} not found on page {page_index}"
            )));
        };
        if !target.is_safely_editable {
            return Ok(PdfEditOutcome::RequiresAnnotationMode {
                reason: target
                    .edit_block_reason
                    .clone()
                    .unwrap_or_else(|| "font encoding is not safely reversible".to_string()),
            });
        }
        if let Err(reason) = encode_replacement_text(&new_text, None) {
            return Ok(PdfEditOutcome::RequiresAnnotationMode { reason });
        }

        self.queue_mutation(PdfMutation::EditTextObject {
            page_index,
            object_index,
            new_text,
        });
        Ok(PdfEditOutcome::AppliedObjectEdit {
            page_index,
            revision: self.revision,
        })
    }

    /// Queues any validated `PdfMutation` (AddText, Highlight, FormField, Rotate, Crop, Watermark, etc.).
    pub fn queue_mutation(&mut self, mutation: PdfMutation) {
        if let Some(page_idx) = affected_page_of(&mutation) {
            self.invalidated_pages.insert(page_idx);
        } else {
            for i in 0..self.doc.pages.len() {
                self.invalidated_pages.insert(i);
            }
        }
        self.pending_changeset.push(mutation.clone());
        self.undo_stack.push(mutation);
        self.redo_stack.clear();
        self.revision = self.revision.saturating_add(1);
    }

    pub fn undo(&mut self) -> bool {
        let Some(last) = self.undo_stack.pop() else {
            return false;
        };
        self.pending_changeset.mutations.pop();
        if let Some(page_idx) = affected_page_of(&last) {
            self.invalidated_pages.insert(page_idx);
        }
        self.redo_stack.push(last);
        self.revision = self.revision.saturating_add(1);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        if let Some(page_idx) = affected_page_of(&next) {
            self.invalidated_pages.insert(page_idx);
        }
        self.pending_changeset.push(next.clone());
        self.undo_stack.push(next);
        self.revision = self.revision.saturating_add(1);
        true
    }

    pub fn take_invalidated_pages(&mut self) -> Vec<usize> {
        let mut pages: Vec<usize> = self.invalidated_pages.drain().collect();
        pages.sort_unstable();
        pages
    }

    /// Transactional Save / Save As (§5):
    /// - On failure: original file is untouched AND `pending_changeset` remains intact!
    /// - On success: reloads authoritative `PdfDocument` and rebinds `source_identity` & `path`
    ///   so repeated `Ctrl+S` saves work reliably!
    pub fn save_transactional(
        &mut self,
        dst_path: Option<&Path>,
    ) -> Result<PdfSaveReport, PdfError> {
        let target = dst_path.unwrap_or(self.path.as_path()).to_path_buf();
        let report = save_pdf_changeset_transactional(
            &self.path,
            &target,
            &self.pending_changeset,
            Some(&self.doc.source_identity),
        )?;

        // Rebind authoritative document state for repeated saves!
        let reloaded = PdfDocument::open(&target)?;
        self.doc = reloaded;
        self.path = target;
        self.pending_changeset.mutations.clear();
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.invalidated_pages.clear();
        self.revision = self.revision.saturating_add(1);
        Ok(report)
    }

    /// Executes real content-stream redaction and full single-revision rewrite (§4).
    /// Purges prior incremental revisions so redacted strings are not left in `/Prev`.
    pub fn redact_and_save_transactional(
        &mut self,
        dst_path: Option<&Path>,
        plan: &RedactionPlan,
    ) -> Result<RedactionReport, PdfError> {
        if !self.pending_changeset.is_empty() {
            return Err(PdfError::ValidationFailed(
                "save or discard pending edits before running full-file redaction scrub"
                    .to_string(),
            ));
        }
        let target = dst_path.unwrap_or(self.path.as_path()).to_path_buf();
        let report = apply_redaction_and_rewrite_transactional(
            &self.path,
            &target,
            plan,
            Some(&self.doc.source_identity),
        )?;
        let reloaded = PdfDocument::open(&target)?;
        self.doc = reloaded;
        self.path = target;
        self.invalidated_pages.clear();
        for p in &report.scrubbed_pages {
            self.invalidated_pages.insert(*p);
        }
        self.revision = self.revision.saturating_add(1);
        Ok(report)
    }
}

fn affected_page_of(m: &PdfMutation) -> Option<usize> {
    match m {
        PdfMutation::RotatePage { page_index, .. }
        | PdfMutation::AddTextAnnotation { page_index, .. }
        | PdfMutation::ReplaceContentStreamLiteral { page_index, .. }
        | PdfMutation::EditTextObject { page_index, .. }
        | PdfMutation::AddText { page_index, .. }
        | PdfMutation::AddHighlightAnnotation { page_index, .. }
        | PdfMutation::CropPage { page_index, .. }
        | PdfMutation::AddWatermark { page_index, .. }
        | PdfMutation::RemoveImageXObject { page_index, .. } => Some(*page_index),
        PdfMutation::ReorderPages { .. }
        | PdfMutation::DeletePage { .. }
        | PdfMutation::InsertBlankPage { .. }
        | PdfMutation::SetMetadata { .. }
        | PdfMutation::SetFormFieldValue { .. } => None,
    }
}
