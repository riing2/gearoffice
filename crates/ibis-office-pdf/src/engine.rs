// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice.
//! GearOffice Native PDF Content Editing Engine — document model, intelligent text-block
//! detection (char/word/line/paragraph/table-cell/rotated), page content classification
//! (NativeText / EditableHybrid / ScannedImageOnly / SearchableOcr / VectorOutlinedText),
//! protection inspection, image/shape object state, and lossless Undo/Redo snapshots.

use std::collections::{HashMap, HashSet};

use ibis_pdf::cos::ObjectId;
use ibis_pdf::scene::{DisplayCmd, PageScene, PathCmd, PdfRect};

use crate::font_fidelity::FontSubstitutionNotice;

/// Active tool mode inside GearOffice PDF Editor (distinct responsibilities per spec §3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PdfEditTool {
    /// Standard viewer & text selection/copy mode.
    #[default]
    Select,
    /// Native in-place editing of existing PDF text objects.
    EditText,
    /// Explicit addition of a brand-new text object (separate from EditText).
    AddText,
    /// Select, move, resize, or delete floating images / stamps / vector objects.
    MoveImage,
    /// Insert a new image XObject onto the page.
    InsertImage,
    /// Insert a vector shape (rectangle / line / ellipse) onto the page.
    InsertShape,
    /// Delete existing text objects cleanly from the PDF content stream.
    EraseText,
}

/// Horizontal text alignment within an editable PDF text block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PdfTextAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// Semantic classification of a PDF page's content layer (spec §8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageContentKind {
    /// Pure native vector text & paths without full-page scan raster.
    NativeText,
    /// Native text combined with embedded graphics/images/stamps.
    EditableHybrid,
    /// Full-page scanned image with no text layer (native text edit blocked).
    ScannedImageOnly,
    /// Scanned image overlaid with an invisible OCR text layer (`Tr == 3`).
    SearchableOcr,
    /// Text converted to vector curve outlines (no PDF text objects; native edit blocked).
    VectorOutlinedText,
}

impl PageContentKind {
    pub fn is_native_editable(self) -> bool {
        matches!(self, Self::NativeText | Self::EditableHybrid)
    }

    pub fn is_image_only(self) -> bool {
        matches!(self, Self::ScannedImageOnly | Self::VectorOutlinedText)
    }

    pub fn label_vi(self) -> &'static str {
        match self {
            Self::NativeText => "PDF văn bản gốc",
            Self::EditableHybrid => "PDF văn bản & hình ảnh",
            Self::ScannedImageOnly => "PDF scan (chỉ hình ảnh)",
            Self::SearchableOcr => "PDF scan có lớp OCR ẩn",
            Self::VectorOutlinedText => "PDF chữ đã outline vector",
        }
    }
}

/// Granular structural kind of an editable text block (spec §6).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextBlockKind {
    #[default]
    Line,
    Paragraph,
    TableCell,
    RotatedText,
    AddedText,
}

/// Protection, encryption, and digital signature status of the open PDF (spec §12).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PdfProtectionStatus {
    pub is_signed: bool,
    pub signature_count: usize,
    pub signer_names: Vec<String>,
    /// `/Perms /DocMDP` certification level (1 = no changes, 2 = forms/sign, 3 = annots/forms/sign).
    pub doc_mdp_level: Option<i64>,
    /// `/AcroForm /SigFlags` bitmask.
    pub sig_flags: i64,
    pub is_encrypted: bool,
    /// True if unencrypted or `/Encrypt /P` bit 4 (`0x0008`) permits content modification.
    pub allows_modification: bool,
}

impl PdfProtectionStatus {
    pub fn requires_save_copy_for_edit(&self) -> bool {
        self.is_signed || self.doc_mdp_level.is_some() || (self.is_encrypted && !self.allows_modification)
    }

    pub fn warning_banner_vi(&self) -> Option<String> {
        if self.is_signed {
            let signers = if self.signer_names.is_empty() {
                format!("{} chữ ký số", self.signature_count)
            } else {
                format!("{} chữ ký số ({})", self.signature_count, self.signer_names.join(", "))
            };
            let cert_note = match self.doc_mdp_level {
                Some(1) => " — tài liệu đã chứng thực khóa chỉnh sửa (DocMDP P=1).",
                Some(lvl) => return Some(format!(
                    "PDF có {signers} (DocMDP P={lvl}). Chỉnh sửa sẽ làm mất hiệu lực chữ ký số; hãy dùng \"Lưu bản sao không chữ ký\" để giữ nguyên bản gốc."
                )),
                None => ". Chỉnh sửa sẽ làm mất hiệu lực chữ ký số; hãy dùng \"Lưu bản sao không chữ ký\" để bảo toàn tài liệu gốc.",
            };
            Some(format!("PDF có {signers}{cert_note}"))
        } else if self.is_encrypted && !self.allows_modification {
            Some("PDF đang được bảo vệ quyền chỉnh sửa (Encrypted /P). Không được phép ghi đè trực tiếp; chỉ có thể xem hoặc lưu bản sao nếu được phép.".to_string())
        } else {
            None
        }
    }
}

/// Structured warning emitted during content stream rewriting.
#[derive(Clone, Debug, PartialEq)]
pub enum PdfEditWarning {
    FontSubstitution(FontSubstitutionNotice),
    UnmatchedTextBlock {
        page_index: usize,
        block_id: usize,
        original_text: String,
    },
    PotentialOverlap {
        page_index: usize,
        block_id: usize,
        neighbor_block_id: usize,
        message: String,
    },
    SignedDocumentRequiresCopy {
        signature_count: usize,
    },
}

/// Diagnostics collected during a PDF rewrite pass.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PdfEditDiagnostics {
    pub warnings: Vec<PdfEditWarning>,
    pub matched_blocks: usize,
    pub added_blocks: usize,
    pub deleted_blocks: usize,
    pub modified_xobjects: usize,
}

impl PdfEditDiagnostics {
    pub fn font_substitutions(&self) -> Vec<&FontSubstitutionNotice> {
        self.warnings
            .iter()
            .filter_map(|w| match w {
                PdfEditWarning::FontSubstitution(n) => Some(n),
                _ => None,
            })
            .collect()
    }

    pub fn summary_vi(&self) -> Option<String> {
        if self.warnings.is_empty() {
            return None;
        }
        let mut parts = Vec::new();
        for w in &self.warnings {
            match w {
                PdfEditWarning::FontSubstitution(n) => parts.push(format!(
                    "Font '{}' thiếu glyph → dùng '{}'",
                    n.original_font, n.substituted_font
                )),
                PdfEditWarning::UnmatchedTextBlock { original_text, .. } => parts.push(format!(
                    "Không tìm thấy đối tượng văn bản gốc cho '{}'",
                    original_text.chars().take(24).collect::<String>()
                )),
                PdfEditWarning::PotentialOverlap { message, .. } => parts.push(message.clone()),
                PdfEditWarning::SignedDocumentRequiresCopy { signature_count } => parts.push(format!(
                    "PDF có {signature_count} chữ ký số — cần Lưu bản sao"
                )),
            }
        }
        Some(parts.join(" • "))
    }
}

/// Low-level text operator span extracted directly from a PDF content stream (or Form XObject).
#[derive(Clone, Debug, PartialEq)]
pub struct StreamTextSpan {
    pub op_index: usize,
    pub source_xobject_id: Option<ObjectId>,
    pub decoded_text: String,
    pub page_bounds: PdfRect,
    pub baseline_page: (f32, f32),
    pub user_origin: (f64, f64),
    pub text_matrix: [f64; 6],
    pub font_resource_name: Vec<u8>,
    pub raw_base_font: String,
    pub font_family: String,
    pub font_detected: bool,
    pub is_subset: bool,
    pub bold: bool,
    pub italic: bool,
    pub font_size_pt: f32,
    pub fill_rgba: [u8; 4],
    pub opacity: f32,
    pub char_space_pt: f32,
    pub word_space_pt: f32,
    pub horizontal_scale_pct: f32,
    pub angle_deg: f32,
    pub render_mode: i64,
}

/// Low-level image `Do` operator extracted from a PDF content stream.
#[derive(Clone, Debug, PartialEq)]
pub struct StreamImageDo {
    pub op_index: usize,
    pub source_xobject_id: Option<ObjectId>,
    pub resource_name: Vec<u8>,
    pub ctm: [f64; 6],
    pub page_bounds: PdfRect,
}

/// Explicit structural classification of a selectable PDF page object (§6).
/// Never infers legal meaning or stamp identity solely from image color, size, or position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PdfObjectKind {
    /// Independent raster image XObject in a content stream (`/Subtype /Image`).
    RasterImage,
    /// Explicit PDF stamp annotation in page `/Annots` (`/Subtype /Stamp`).
    StampAnnotation,
    /// Non-signature annotation in page `/Annots` (e.g., `/FreeText`, `/Highlight`, `/Ink`).
    OtherAnnotation { subtype: String },
    /// Digital signature widget (`/Subtype /Widget` with `/FT /Sig` or `/V` signature dictionary).
    /// Distinguished from editable stamps; modifying/removing invalidates cryptographic verification.
    DigitalSignatureField,
    /// Form XObject invocation in a content stream (`/Subtype /Form`).
    FormXObject,
    /// Full-page background raster image (`>= 65%` page area on native/hybrid page).
    PageBackgroundImage,
    /// Flattened scanned page image with no independent editable object layers.
    EmbeddedScanImage,
}

impl Default for PdfObjectKind {
    fn default() -> Self {
        Self::RasterImage
    }
}

impl PdfObjectKind {
    pub fn is_stamp_annotation(&self) -> bool {
        matches!(self, Self::StampAnnotation)
    }

    pub fn is_removable_annotation(&self) -> bool {
        matches!(self, Self::StampAnnotation | Self::OtherAnnotation { .. })
    }

    pub fn is_removable_image(&self) -> bool {
        matches!(self, Self::RasterImage | Self::FormXObject)
    }

    pub fn is_signature_field(&self) -> bool {
        matches!(self, Self::DigitalSignatureField)
    }

    pub fn is_flattened_or_background(&self) -> bool {
        matches!(self, Self::PageBackgroundImage | Self::EmbeddedScanImage)
    }

    pub fn label_vi(&self) -> &'static str {
        match self {
            Self::RasterImage => "Hình ảnh",
            Self::StampAnnotation => "Dấu (Stamp Annotation)",
            Self::OtherAnnotation { .. } => "Chú thích (Annotation)",
            Self::DigitalSignatureField => "Chữ ký số",
            Self::FormXObject => "Đối tượng đồ họa (Form XObject)",
            Self::PageBackgroundImage => "Ảnh nền trang",
            Self::EmbeddedScanImage => "Ảnh scan đã gộp lớp",
        }
    }
}

/// Filter controlling which selected PDF object classes are deleted (§7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdfObjectDeletionFilter {
    /// Delete ONLY selected stamp annotations (`/Subtype /Stamp`); preserve images & text.
    StampsOnly,
    /// Delete ONLY selected raster images / Form XObjects; preserve stamp annotations & text.
    ImagesOnly,
    /// Delete BOTH selected stamp annotations and selected raster images / Form XObjects.
    StampsAndImages,
    /// Delete selected editable annotations (stamp + other) and selected images.
    AnnotationsAndImages,
}

/// Outcome report of a user-initiated PDF object deletion (§7–§10).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PdfObjectDeletionReport {
    pub deleted_stamps: usize,
    pub deleted_images: usize,
    pub deleted_other_annotations: usize,
    pub skipped_signatures: usize,
    pub skipped_flattened_or_background: usize,
    pub notice: Option<String>,
}

impl PdfObjectDeletionReport {
    pub fn total_deleted(&self) -> usize {
        self.deleted_stamps + self.deleted_images + self.deleted_other_annotations
    }
}

/// Low-level PDF page `/Annots` entry extracted directly from the PDF object tree.
#[derive(Clone, Debug, PartialEq)]
pub struct StreamAnnotationInfo {
    pub annot_index: usize,
    pub object_id: Option<ObjectId>,
    pub subtype: String,
    pub is_signature_field: bool,
    pub page_bounds: PdfRect,
    pub stamp_name: Option<String>,
    pub contents: Option<String>,
}

/// Summary of content-stream and `/Annots` analysis for one page.
#[derive(Clone, Debug, Default)]
pub struct PageStreamInfo {
    pub text_spans: Vec<StreamTextSpan>,
    pub image_dos: Vec<StreamImageDo>,
    pub annotations: Vec<StreamAnnotationInfo>,
    pub has_invisible_ocr_text: bool,
    pub visible_text_span_count: usize,
}

/// A detected or newly added text block on a PDF page.
#[derive(Clone, Debug, PartialEq)]
pub struct EditableTextBlock {
    pub id: usize,
    pub bounds_pt: PdfRect,
    pub original_text: String,
    pub edited_text: String,
    pub font_size_pt: f32,
    pub font_family: String,
    pub bold: bool,
    pub italic: bool,
    pub align: PdfTextAlign,
    pub deleted: bool,
    /// True ONLY for explicit `AddText` blocks (never for existing PDF text).
    pub is_new: bool,
    pub kind: TextBlockKind,
    /// Original RGBA color extracted from the PDF graphics state.
    pub text_color: [u8; 4],
    pub char_space_pt: f32,
    pub word_space_pt: f32,
    pub horizontal_scale_pct: f32,
    pub baseline_pt: (f32, f32),
    pub angle_deg: f32,
    pub line_height_pt: f32,
    pub opacity: f32,
    pub original_font_name: Option<String>,
    pub font_detected: bool,
    pub font_is_subset: bool,
    pub font_resource_name: Option<Vec<u8>>,
    pub source_xobject_id: Option<ObjectId>,
    /// Exact content-stream operator indices matched to this block (in page stream or Form XObject).
    pub stream_op_indices: Vec<usize>,
    /// True if this block came from an invisible OCR layer (`Tr == 3`).
    pub is_ocr_invisible: bool,
    /// Original style snapshot to detect whether the user explicitly altered font style.
    pub original_font_family: String,
    pub original_bold: bool,
    pub original_italic: bool,
    pub original_font_size_pt: f32,
    pub original_text_color: [u8; 4],
}

impl EditableTextBlock {
    pub fn is_modified(&self) -> bool {
        self.is_new
            || self.deleted
            || self.edited_text != self.original_text
            || self.font_family != self.original_font_family
            || self.bold != self.original_bold
            || self.italic != self.original_italic
            || (self.font_size_pt - self.original_font_size_pt).abs() > 0.05
            || self.text_color != self.original_text_color
    }

    pub fn style_changed(&self) -> bool {
        self.font_family != self.original_font_family
            || self.bold != self.original_bold
            || self.italic != self.original_italic
    }

    /// Display name shown in the toolbar (honest: never fakes "Times New Roman" if unknown).
    pub fn display_font_label(&self) -> String {
        if !self.font_detected && !self.is_new && self.font_family == self.original_font_family {
            "Không xác định".to_string()
        } else if self.font_family.is_empty() {
            "Không xác định".to_string()
        } else {
            self.font_family.clone()
        }
    }
}

/// A detected selectable PDF object (raster image, stamp annotation, other annotation,
/// Form XObject, or digital signature widget) on a PDF page.
#[derive(Clone, Debug, PartialEq)]
pub struct FloatingStamp {
    pub id: usize,
    pub kind: PdfObjectKind,
    pub display_cmd_indices: Vec<usize>,
    pub bounds_pt: PdfRect,
    pub offset_x_pt: f32,
    pub offset_y_pt: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub rotation_deg: f32,
    pub label: String,
    pub deleted: bool,
    pub xobject_name: Option<Vec<u8>>,
    pub stream_op_index: Option<usize>,
    pub source_xobject_id: Option<ObjectId>,
    pub annot_index: Option<usize>,
    pub annot_object_id: Option<ObjectId>,
}

impl FloatingStamp {
    pub fn current_bounds(&self) -> PdfRect {
        let w = self.bounds_pt.width() * self.scale_x;
        let h = self.bounds_pt.height() * self.scale_y;
        let x0 = self.bounds_pt.x0 + self.offset_x_pt;
        let y0 = self.bounds_pt.y0 + self.offset_y_pt;
        PdfRect {
            x0,
            y0,
            x1: x0 + w,
            y1: y0 + h,
        }
    }

    pub fn is_modified(&self) -> bool {
        self.deleted
            || self.offset_x_pt.abs() > 0.01
            || self.offset_y_pt.abs() > 0.01
            || (self.scale_x - 1.0).abs() > 0.005
            || (self.scale_y - 1.0).abs() > 0.005
            || self.rotation_deg.abs() > 0.05
    }
}

/// Newly inserted raster image XObject on a page.
#[derive(Clone, Debug, PartialEq)]
pub struct AddedImageObject {
    pub id: usize,
    pub bounds_pt: PdfRect,
    pub width_px: u32,
    pub height_px: u32,
    pub rgba: Vec<u8>,
    pub rotation_deg: f32,
    pub opacity: f32,
    pub deleted: bool,
}

/// Vector shape kind supported for native PDF object insertion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdfShapeKind {
    Rectangle,
    Line,
    Ellipse,
}

/// Newly inserted vector shape object on a page.
#[derive(Clone, Debug, PartialEq)]
pub struct AddedShapeObject {
    pub id: usize,
    pub kind: PdfShapeKind,
    pub bounds_pt: PdfRect,
    pub stroke_rgba: Option<[u8; 4]>,
    pub fill_rgba: Option<[u8; 4]>,
    pub stroke_width_pt: f32,
    pub opacity: f32,
    pub deleted: bool,
}

/// Detected table cell grid rectangles on a page (from horizontal & vertical ruling paths).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageEditLayer {
    pub page_index: usize,
    /// `true` ONLY when this layer has been fully analyzed from the page's `PageScene` +
    /// content stream; `false` for temporary/synthetic layers created by `AddText`/`AddImage`
    /// before full page analysis has run.
    pub analyzed: bool,
    pub kind: PageContentKind,
    pub text_blocks: Vec<EditableTextBlock>,
    pub stamps: Vec<FloatingStamp>,
    pub added_images: Vec<AddedImageObject>,
    pub added_shapes: Vec<AddedShapeObject>,
    pub table_cell_rects: Vec<PdfRect>,
    pub vector_glyph_path_count: usize,
}

impl Default for PageContentKind {
    fn default() -> Self {
        Self::NativeText
    }
}

/// Asynchronous analysis lifecycle for a single PDF page's edit layer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PageAnalysisState {
    #[default]
    Idle,
    Loading {
        revision: u64,
        request_id: u64,
    },
    Ready,
    Error(String),
}

/// Full session state holding non-destructive edits, revision-aware Undo/Redo history with
/// saved checkpoint tracking, and protection status.
#[derive(Clone, Debug, Default)]
pub struct PdfEditSession {
    /// Stable monotonic document identity used to cancel/discard stale background analysis results.
    pub document_id: u64,
    /// Monotonic edit/reload revision used to discard stale background analysis results.
    pub revision: u64,
    next_analysis_request_id: u64,
    pub pages: HashMap<usize, PageEditLayer>,
    /// Per-page async edit-layer analysis status (`Idle` / `Loading` / `Ready` / `Error`).
    pub page_analysis_states: HashMap<usize, PageAnalysisState>,
    pub active_tool: PdfEditTool,
    pub selected_stamp: Option<(usize, usize)>,
    /// Multi-object selection list `(page_index, object_id)` synchronized with `selected_stamp`.
    pub selected_objects: Vec<(usize, usize)>,
    pub selected_text_block: Option<(usize, usize)>,
    pub protection: PdfProtectionStatus,
    pub last_diagnostics: PdfEditDiagnostics,
    undo_stack: Vec<HashMap<usize, PageEditLayer>>,
    redo_stack: Vec<HashMap<usize, PageEditLayer>>,
    /// Undo stack depth at the most recent successful Save (preserves Undo/Redo across Save, §2).
    saved_undo_depth: Option<usize>,
    /// Snapshot of `pages` at the most recent successful Save for exact dirty-state comparison.
    saved_pages: Option<HashMap<usize, PageEditLayer>>,
    /// Pages that were modified on the last live preview sync, so Undo reverting a page back
    /// to unmodified still invalidates its cached GPU/scene/text state (§3).
    last_synced_pages: HashSet<usize>,
}

impl PdfEditSession {
    pub fn new() -> Self {
        static NEXT_DOC_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Self {
            document_id: NEXT_DOC_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            revision: 0,
            next_analysis_request_id: 1,
            pages: HashMap::new(),
            page_analysis_states: HashMap::new(),
            active_tool: PdfEditTool::Select,
            selected_stamp: None,
            selected_objects: Vec::new(),
            selected_text_block: None,
            protection: PdfProtectionStatus::default(),
            last_diagnostics: PdfEditDiagnostics::default(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            saved_undo_depth: Some(0),
            saved_pages: None,
            last_synced_pages: HashSet::new(),
        }
    }

    /// Marks the current state as saved WITHOUT clearing Undo/Redo history (§2).
    /// Allows `Edit -> Save -> Undo -> Save -> Redo` with exact dirty-state tracking.
    pub fn mark_saved_preserving_history(&mut self, new_protection: PdfProtectionStatus) {
        self.protection = new_protection;
        self.saved_undo_depth = Some(self.undo_stack.len());
        self.saved_pages = Some(self.pages.clone());
        self.last_diagnostics = PdfEditDiagnostics::default();
    }

    /// Returns `true` when the session differs from its last saved checkpoint (§2).
    /// Undoing back to the saved checkpoint returns `false`; undoing past a save returns `true`!
    pub fn is_dirty_since_save(&self) -> bool {
        if self.saved_undo_depth == Some(self.undo_stack.len()) {
            if let Some(ref sp) = self.saved_pages {
                return sp != &self.pages;
            }
            return self.has_modifications();
        }
        true
    }

    /// Computes the exact union of pages modified previously and pages modified now,
    /// ensuring Undo reverting a page back to clean STILL invalidates its viewer/GPU cache (§3).
    pub fn take_pages_needing_invalidation(&mut self) -> Vec<usize> {
        let curr: HashSet<usize> = self.modified_pages().into_iter().collect();
        let prev = std::mem::replace(&mut self.last_synced_pages, curr.clone());
        let mut union: Vec<usize> = prev.union(&curr).copied().collect();
        union.sort_unstable();
        union
    }

    /// Full reset rebind used ONLY when switching base PDF bytes (e.g., signed PDF -> unsigned copy).
    pub fn rebind_after_save(&mut self, new_protection: PdfProtectionStatus) {
        self.pages.clear();
        self.selected_stamp = None;
        self.selected_objects.clear();
        self.selected_text_block = None;
        self.protection = new_protection;
        self.last_diagnostics = PdfEditDiagnostics::default();
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.saved_undo_depth = Some(0);
        self.saved_pages = None;
        self.last_synced_pages.clear();
    }

    /// Selects a single PDF object or toggles it in the multi-selection set when `additive` is true.
    pub fn select_object(&mut self, page_index: usize, object_id: usize, additive: bool) {
        let key = (page_index, object_id);
        if additive {
            if let Some(pos) = self.selected_objects.iter().position(|&k| k == key) {
                self.selected_objects.remove(pos);
            } else {
                self.selected_objects.push(key);
            }
            self.selected_stamp = self.selected_objects.last().copied();
        } else {
            self.selected_objects.clear();
            self.selected_objects.push(key);
            self.selected_stamp = Some(key);
        }
    }

    pub fn clear_object_selection(&mut self) {
        self.selected_objects.clear();
        self.selected_stamp = None;
    }

    /// Returns all currently selected `(page_index, object_id)` pairs (including legacy `selected_stamp`).
    pub fn active_selected_objects(&self) -> Vec<(usize, usize)> {
        if !self.selected_objects.is_empty() {
            self.selected_objects.clone()
        } else if let Some(single) = self.selected_stamp {
            vec![single]
        } else {
            Vec::new()
        }
    }

    /// Counts `(stamps, images, signatures)` among the currently selected objects.
    pub fn selected_object_counts(&self) -> (usize, usize, usize) {
        let mut stamps = 0usize;
        let mut images = 0usize;
        let mut signatures = 0usize;
        for (page, id) in self.active_selected_objects() {
            if let Some(obj) = self
                .pages
                .get(&page)
                .and_then(|l| l.stamps.iter().find(|s| s.id == id && !s.deleted))
            {
                if obj.kind.is_stamp_annotation() {
                    stamps += 1;
                } else if obj.kind.is_removable_image() {
                    images += 1;
                } else if obj.kind.is_signature_field() {
                    signatures += 1;
                }
            }
        }
        (stamps, images, signatures)
    }

    /// Explicitly deletes ONLY the selected objects matching `filter` in one atomic Undo step (§7–§10).
    /// - Never deletes unselected images, text, vector graphics, or objects on other pages.
    /// - Never deletes `DigitalSignatureField` objects (reports explicit authenticity warning).
    /// - Never deletes `PageBackgroundImage` or `EmbeddedScanImage` (reports flattened-scan notice).
    pub fn delete_selected_objects(
        &mut self,
        filter: PdfObjectDeletionFilter,
    ) -> PdfObjectDeletionReport {
        let targets = self.active_selected_objects();
        let mut report = PdfObjectDeletionReport::default();
        if targets.is_empty() {
            return report;
        }

        // Pre-classify targets before mutating so we never push a no-op Undo snapshot.
        let mut to_delete: Vec<(usize, usize, PdfObjectKind)> = Vec::new();
        for (page, id) in &targets {
            let Some(layer) = self.pages.get(page) else {
                continue;
            };
            let Some(obj) = layer.stamps.iter().find(|s| s.id == *id && !s.deleted) else {
                continue;
            };
            if obj.kind.is_signature_field() {
                report.skipped_signatures += 1;
                continue;
            }
            if obj.kind.is_flattened_or_background() {
                report.skipped_flattened_or_background += 1;
                continue;
            }
            let matches = match filter {
                PdfObjectDeletionFilter::StampsOnly => obj.kind.is_stamp_annotation(),
                PdfObjectDeletionFilter::ImagesOnly => obj.kind.is_removable_image(),
                PdfObjectDeletionFilter::StampsAndImages => {
                    obj.kind.is_stamp_annotation() || obj.kind.is_removable_image()
                }
                PdfObjectDeletionFilter::AnnotationsAndImages => {
                    obj.kind.is_removable_annotation() || obj.kind.is_removable_image()
                }
            };
            if matches {
                to_delete.push((*page, *id, obj.kind.clone()));
            }
        }

        if !to_delete.is_empty() {
            self.push_undo_snapshot();
            for (page, id, kind) in to_delete {
                if let Some(layer) = self.pages.get_mut(&page)
                    && let Some(obj) = layer.stamps.iter_mut().find(|s| s.id == id)
                {
                    obj.deleted = true;
                    match kind {
                        PdfObjectKind::StampAnnotation => report.deleted_stamps += 1,
                        PdfObjectKind::RasterImage | PdfObjectKind::FormXObject => {
                            report.deleted_images += 1
                        }
                        PdfObjectKind::OtherAnnotation { .. } => {
                            report.deleted_other_annotations += 1
                        }
                        _ => {}
                    }
                }
            }
            // Remove deleted items from selection, preserving any unselected/skipped ones.
            self.selected_objects.retain(|&(p, id)| {
                self.pages
                    .get(&p)
                    .and_then(|l| l.stamps.iter().find(|s| s.id == id))
                    .is_some_and(|s| !s.deleted)
            });
            self.selected_stamp = self.selected_objects.last().copied();
        }

        let mut notes = Vec::new();
        if report.skipped_signatures > 0 {
            notes.push(format!(
                "Đã bỏ qua {} chữ ký số để bảo toàn tính xác thực tài liệu (không tự động xóa chữ ký số).",
                report.skipped_signatures
            ));
        }
        if report.skipped_flattened_or_background > 0 {
            notes.push(
                "Tài liệu/ảnh nền đã gộp lớp (flattened scan), không có lớp đối tượng độc lập để xóa — giữ nguyên ảnh gốc."
                    .to_string(),
            );
        }
        if report.total_deleted() == 0 && notes.is_empty() {
            notes.push(match filter {
                PdfObjectDeletionFilter::StampsOnly => {
                    "Không có dấu (Stamp Annotation) nào trong vùng đang chọn.".to_string()
                }
                PdfObjectDeletionFilter::ImagesOnly => {
                    "Không có hình ảnh độc lập nào trong vùng đang chọn.".to_string()
                }
                _ => "Không có đối tượng hợp lệ nào để xóa trong vùng đang chọn.".to_string(),
            });
        }
        if !notes.is_empty() {
            report.notice = Some(notes.join(" "));
        }
        report
    }

    /// Record the current editable layer state on the Undo stack (call before mutating).
    pub fn push_undo_snapshot(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        // If we branched off from an earlier point before the saved checkpoint, invalidate checkpoint.
        if let Some(saved_depth) = self.saved_undo_depth
            && self.undo_stack.len() < saved_depth
        {
            self.saved_undo_depth = None;
            self.saved_pages = None;
        }
        self.undo_stack.push(self.pages.clone());
        if self.undo_stack.len() > 64 {
            self.undo_stack.remove(0);
            if let Some(d) = self.saved_undo_depth {
                self.saved_undo_depth = d.checked_sub(1);
            }
        }
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        let cur = std::mem::replace(&mut self.pages, prev);
        self.redo_stack.push(cur);
        self.revision = self.revision.wrapping_add(1);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let cur = std::mem::replace(&mut self.pages, next);
        self.undo_stack.push(cur);
        self.revision = self.revision.wrapping_add(1);
        true
    }

    /// Pure off-thread builder for [`PageEditLayer`] (runs on worker thread without holding session lock).
    pub fn build_page_edit_layer(
        page_index: usize,
        scene: &PageScene,
        stream_info: &PageStreamInfo,
    ) -> PageEditLayer {
        let table_cell_rects = detect_table_cells(scene);
        let vector_glyph_path_count = count_glyph_like_vector_paths(scene);
        let kind = classify_page_kind(scene, stream_info, vector_glyph_path_count);
        let mut text_blocks = detect_text_blocks(scene, stream_info, &table_cell_rects);
        if kind == PageContentKind::SearchableOcr {
            for b in &mut text_blocks {
                b.is_ocr_invisible = true;
            }
        }
        let stamps = detect_floating_stamps(scene, stream_info, kind);
        PageEditLayer {
            page_index,
            analyzed: true,
            kind,
            text_blocks,
            stamps,
            added_images: Vec::new(),
            added_shapes: Vec::new(),
            table_cell_rects,
            vector_glyph_path_count,
        }
    }

    /// Merges a freshly analyzed [`PageEditLayer`] into `self.pages[idx]` WITHOUT losing
    /// any user-added text blocks (`is_new`), added images, added shapes, or Undo history.
    fn merge_analyzed_layer(&mut self, mut analyzed: PageEditLayer) {
        let idx = analyzed.page_index;
        analyzed.analyzed = true;
        if let Some(existing) = self.pages.get(&idx) {
            if existing.analyzed {
                return;
            }
            let added_images = existing.added_images.clone();
            let added_shapes = existing.added_shapes.clone();
            let user_added_blocks: Vec<EditableTextBlock> = existing
                .text_blocks
                .iter()
                .filter(|b| b.is_new)
                .cloned()
                .collect();
            let mut next_id = analyzed
                .text_blocks
                .iter()
                .map(|b| b.id)
                .max()
                .map_or(0, |m| m + 1);
            for mut b in user_added_blocks {
                let old_id = b.id;
                b.id = next_id;
                next_id += 1;
                if self.selected_text_block == Some((idx, old_id)) {
                    self.selected_text_block = Some((idx, b.id));
                }
                analyzed.text_blocks.push(b);
            }
            analyzed.added_images = added_images;
            analyzed.added_shapes = added_shapes;
        }
        self.pages.insert(idx, analyzed);
    }

    /// Current async analysis state of `page_index`.
    ///
    /// - Returns `Ready` ONLY when `pages[page_index].analyzed == true` (NEVER treats a
    ///   temporary `AddText`-only layer as `Ready`!).
    /// - Automatically treats stale `Loading { revision, .. }` from an older revision as `Idle`
    ///   so editing page A never leaves page B stuck in `Loading`.
    pub fn page_analysis_state(&self, page_index: usize) -> PageAnalysisState {
        if self.pages.get(&page_index).is_some_and(|l| l.analyzed) {
            return PageAnalysisState::Ready;
        }
        match self.page_analysis_states.get(&page_index) {
            Some(PageAnalysisState::Loading { revision, .. }) if *revision != self.revision => {
                PageAnalysisState::Idle
            }
            Some(PageAnalysisState::Ready) => PageAnalysisState::Idle,
            Some(other) => other.clone(),
            None => PageAnalysisState::Idle,
        }
    }

    /// Mark `page_index` as `Loading` if it is currently `Idle` or `Error`, returning
    /// `(document_id, revision, request_id)`.
    /// Returns `None` if already `Ready` (fully analyzed) or actively `Loading` at `self.revision`.
    pub fn begin_page_analysis(&mut self, page_index: usize) -> Option<(u64, u64, u64)> {
        if self.pages.get(&page_index).is_some_and(|l| l.analyzed) {
            self.page_analysis_states.insert(page_index, PageAnalysisState::Ready);
            return None;
        }
        if matches!(
            self.page_analysis_states.get(&page_index),
            Some(PageAnalysisState::Loading { revision, .. }) if *revision == self.revision
        ) {
            return None;
        }
        let request_id = self.next_analysis_request_id;
        self.next_analysis_request_id = self.next_analysis_request_id.wrapping_add(1).max(1);
        self.page_analysis_states.insert(
            page_index,
            PageAnalysisState::Loading {
                revision: self.revision,
                request_id,
            },
        );
        Some((self.document_id, self.revision, request_id))
    }

    /// Commit an off-thread [`PageEditLayer`], merging cleanly with any user-added text/images/shapes.
    ///
    /// - Rejects if `document_id` changed (tab switch / document reload).
    /// - Even if another page was edited while this page was analyzing (`expected_rev != self.revision`),
    ///   merges cleanly as long as this page itself is not yet analyzed and only has unanalyzed/added edits;
    ///   otherwise clears any matching `Loading` marker so the page can retry without getting stuck!
    pub fn commit_page_analysis(
        &mut self,
        expected_doc_id: u64,
        expected_rev: u64,
        expected_req_id: u64,
        layer: PageEditLayer,
    ) -> bool {
        if self.document_id != expected_doc_id {
            return false;
        }
        let idx = layer.page_index;
        if self.pages.get(&idx).is_some_and(|l| l.analyzed) {
            self.page_analysis_states.insert(idx, PageAnalysisState::Ready);
            return false;
        }
        if expected_rev != self.revision {
            // If this page itself has no conflicting analyzed edits (e.g. user edited page A while
            // analyzing page B, or ran AddText on page B), merge safely without losing user edits!
            let safe_to_merge = self
                .pages
                .get(&idx)
                .is_none_or(|l| !l.analyzed && l.text_blocks.iter().all(|b| b.is_new));
            if !safe_to_merge {
                self.clear_loading_if_matching(expected_doc_id, expected_req_id, idx);
                return false;
            }
        }
        self.merge_analyzed_layer(layer);
        self.page_analysis_states.insert(idx, PageAnalysisState::Ready);
        true
    }

    /// Clean up a `Loading` state on cancellation, panic, or scheduler rejection so the page
    /// never gets stuck and can immediately retry on next interaction.
    pub fn clear_loading_if_matching(
        &mut self,
        expected_doc_id: u64,
        expected_req_id: u64,
        page_index: usize,
    ) {
        if self.document_id != expected_doc_id {
            return;
        }
        if matches!(
            self.page_analysis_states.get(&page_index),
            Some(PageAnalysisState::Loading { request_id, .. }) if *request_id == expected_req_id
        ) {
            self.page_analysis_states.insert(page_index, PageAnalysisState::Idle);
        }
    }

    /// Record a non-fatal page analysis failure, clearing `Loading` so the user can retry.
    pub fn fail_page_analysis(
        &mut self,
        expected_doc_id: u64,
        expected_req_id: u64,
        page_index: usize,
        err: String,
    ) {
        if self.document_id != expected_doc_id {
            return;
        }
        let matches_req = matches!(
            self.page_analysis_states.get(&page_index),
            Some(PageAnalysisState::Loading { request_id, .. }) if *request_id == expected_req_id
        );
        if matches_req {
            self.page_analysis_states.insert(page_index, PageAnalysisState::Error(err));
        }
    }

    /// Analyze a page using only its `PageScene` (backward-compatible entrypoint).
    pub fn analyze_page(&mut self, page_index: usize, scene: &PageScene) {
        self.analyze_page_with_stream_info(page_index, scene, &PageStreamInfo::default());
    }

    /// Analyze a page combining `hayro-interpret`'s `PageScene` with exact PDF content-stream
    /// font, color, spacing, matrix, OCR (`Tr == 3`), and image `Do` metadata.
    pub fn analyze_page_with_stream_info(
        &mut self,
        page_index: usize,
        scene: &PageScene,
        stream_info: &PageStreamInfo,
    ) {
        if self.pages.get(&page_index).is_some_and(|l| l.analyzed) {
            self.page_analysis_states.insert(page_index, PageAnalysisState::Ready);
            return;
        }
        let layer = Self::build_page_edit_layer(page_index, scene, stream_info);
        self.merge_analyzed_layer(layer);
        self.page_analysis_states.insert(page_index, PageAnalysisState::Ready);
    }

    /// Force re-analysis of a page (discarding cached unedited analysis).
    pub fn invalidate_page_analysis(&mut self, page_index: usize) {
        self.pages.remove(&page_index);
        self.page_analysis_states.remove(&page_index);
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn page(&self, page_index: usize) -> Option<&PageEditLayer> {
        self.pages.get(&page_index)
    }

    pub fn page_mut(&mut self, page_index: usize) -> Option<&mut PageEditLayer> {
        self.pages.get_mut(&page_index)
    }

    /// Hit-test floating stamps/images on `page_index` at page coordinates `(x_pt, y_pt)`.
    pub fn hit_test_stamp(&self, page_index: usize, x_pt: f32, y_pt: f32) -> Option<usize> {
        let layer = self.pages.get(&page_index)?;
        for stamp in layer.stamps.iter().rev() {
            if stamp.deleted {
                continue;
            }
            let r = stamp.current_bounds();
            let pad = 6.0;
            if x_pt >= r.x0 - pad
                && x_pt <= r.x1 + pad
                && y_pt >= r.y0 - pad
                && y_pt <= r.y1 + pad
            {
                return Some(stamp.id);
            }
        }
        None
    }

    /// Hit-test editable text blocks on `page_index` at page coordinates `(x_pt, y_pt)`.
    pub fn hit_test_text_block(&self, page_index: usize, x_pt: f32, y_pt: f32) -> Option<usize> {
        let layer = self.pages.get(&page_index)?;
        let mut best: Option<(f32, usize)> = None;
        for block in &layer.text_blocks {
            if block.deleted {
                continue;
            }
            let r = block.bounds_pt;
            let pad = 3.0;
            if x_pt >= r.x0 - pad
                && x_pt <= r.x1 + pad
                && y_pt >= r.y0 - pad
                && y_pt <= r.y1 + pad
            {
                let cx = (r.x0 + r.x1) * 0.5;
                let cy = (r.y0 + r.y1) * 0.5;
                let dist = (x_pt - cx).hypot(y_pt - cy);
                if best.is_none_or(|(b, _)| dist < b) {
                    best = Some((dist, block.id));
                }
            }
        }
        best.map(|(_, id)| id)
    }

    /// Select an existing block covering `[start_char..=end_char]`, OR create a surgical
    /// sub-block (for single-character / single-word / substring editing inside a line!).
    pub fn select_or_create_block_from_range(
        &mut self,
        page_index: usize,
        scene: &PageScene,
        start_char: usize,
        end_char: usize,
    ) -> Option<usize> {
        self.select_or_create_block_from_range_with_stream(
            page_index,
            scene,
            &PageStreamInfo::default(),
            start_char,
            end_char,
        )
    }

    pub fn select_or_create_block_from_range_with_stream(
        &mut self,
        page_index: usize,
        scene: &PageScene,
        stream_info: &PageStreamInfo,
        start_char: usize,
        end_char: usize,
    ) -> Option<usize> {
        let chars = &scene.text_index.chars;
        if chars.is_empty() {
            return None;
        }
        let a = start_char.min(end_char).min(chars.len() - 1);
        let b = start_char.max(end_char).min(chars.len() - 1);
        let mut x0 = f32::INFINITY;
        let mut y0 = f32::INFINITY;
        let mut x1 = f32::NEG_INFINITY;
        let mut y1 = f32::NEG_INFINITY;
        let mut text = String::new();
        for i in a..=b {
            let c = &chars[i];
            if i > a && !scene.text_index.same_line(i - 1, i) {
                text.push('\n');
            }
            text.push(c.ch);
            x0 = x0.min(c.rect_pt.x0);
            y0 = y0.min(c.rect_pt.y0);
            x1 = x1.max(c.rect_pt.x1);
            y1 = y1.max(c.rect_pt.y1);
        }
        let bounds = PdfRect { x0, y0, x1, y1 };
        let layer = self.pages.get_mut(&page_index)?;

        // If an existing block matches this exact text & bounds closely, reuse it.
        if let Some(existing) = layer.text_blocks.iter().find(|blk| {
            !blk.deleted
                && !blk.is_new
                && blk.original_text == text
                && rects_overlap_significantly(blk.bounds_pt, bounds)
        }) {
            return Some(existing.id);
        }

        // Otherwise create a surgical sub-selection block inheriting exact stream style
        // from the overlapping stream span(s) or enclosing block!
        let matched_spans = find_overlapping_spans(bounds, &stream_info.text_spans);
        let parent_block = layer
            .text_blocks
            .iter()
            .find(|blk| !blk.deleted && !blk.is_new && rects_intersect(blk.bounds_pt, bounds))
            .cloned();

        let id = layer.text_blocks.iter().map(|b| b.id).max().map_or(0, |m| m + 1);
        let block = build_block_from_spans_and_parent(
            id,
            bounds,
            text,
            &matched_spans,
            parent_block.as_ref(),
            TextBlockKind::Line,
        );
        layer.text_blocks.push(block);
        Some(id)
    }

    /// Explicitly add a brand-new text object (`AddText` mode — separate from `EditText`).
    #[allow(clippy::too_many_arguments)]
    pub fn add_text_block(
        &mut self,
        page_index: usize,
        x_pt: f32,
        y_pt: f32,
        text: String,
        font_family: String,
        font_size_pt: f32,
        bold: bool,
        italic: bool,
        text_color: [u8; 4],
    ) -> usize {
        self.push_undo_snapshot();
        let layer = self.pages.entry(page_index).or_insert_with(|| PageEditLayer {
            page_index,
            kind: PageContentKind::NativeText,
            ..Default::default()
        });
        let id = layer.text_blocks.iter().map(|b| b.id).max().map_or(0, |m| m + 1);
        let est_w = (text.chars().count().max(4) as f32 * font_size_pt * 0.55).max(60.0);
        let line_count = text.lines().count().max(1) as f32;
        let line_height = (font_size_pt * 1.25).max(font_size_pt + 2.0);
        let h = line_height * line_count;
        let bounds_pt = PdfRect {
            x0: x_pt,
            y0: y_pt,
            x1: x_pt + est_w,
            y1: y_pt + h,
        };
        let baseline_pt = (x_pt, y_pt + font_size_pt * 0.85);
        layer.text_blocks.push(EditableTextBlock {
            id,
            bounds_pt,
            original_text: String::new(),
            edited_text: text,
            font_size_pt,
            font_family: font_family.clone(),
            bold,
            italic,
            align: PdfTextAlign::Left,
            deleted: false,
            is_new: true,
            kind: TextBlockKind::AddedText,
            text_color,
            char_space_pt: 0.0,
            word_space_pt: 0.0,
            horizontal_scale_pct: 100.0,
            baseline_pt,
            angle_deg: 0.0,
            line_height_pt: line_height,
            opacity: 1.0,
            original_font_name: None,
            font_detected: true,
            font_is_subset: false,
            font_resource_name: None,
            source_xobject_id: None,
            stream_op_indices: Vec::new(),
            is_ocr_invisible: false,
            original_font_family: font_family,
            original_bold: bold,
            original_italic: italic,
            original_font_size_pt: font_size_pt,
            original_text_color: text_color,
        });
        self.selected_text_block = Some((page_index, id));
        id
    }

    /// Insert a new image object onto `page_index`.
    pub fn insert_image(
        &mut self,
        page_index: usize,
        bounds_pt: PdfRect,
        width_px: u32,
        height_px: u32,
        rgba: Vec<u8>,
    ) -> usize {
        self.push_undo_snapshot();
        let layer = self.pages.entry(page_index).or_insert_with(|| PageEditLayer {
            page_index,
            kind: PageContentKind::EditableHybrid,
            ..Default::default()
        });
        let id = layer.added_images.iter().map(|i| i.id).max().map_or(0, |m| m + 1);
        layer.added_images.push(AddedImageObject {
            id,
            bounds_pt,
            width_px,
            height_px,
            rgba,
            rotation_deg: 0.0,
            opacity: 1.0,
            deleted: false,
        });
        id
    }

    /// Insert a new vector shape/line onto `page_index`.
    pub fn insert_shape(&mut self, page_index: usize, mut shape: AddedShapeObject) -> usize {
        self.push_undo_snapshot();
        let layer = self.pages.entry(page_index).or_insert_with(|| PageEditLayer {
            page_index,
            kind: PageContentKind::EditableHybrid,
            ..Default::default()
        });
        let id = layer.added_shapes.iter().map(|s| s.id).max().map_or(0, |m| m + 1);
        shape.id = id;
        layer.added_shapes.push(shape);
        id
    }

    pub fn translate_stamp(&mut self, page_index: usize, stamp_id: usize, dx_pt: f32, dy_pt: f32) {
        if let Some(layer) = self.pages.get_mut(&page_index)
            && let Some(stamp) = layer.stamps.iter_mut().find(|s| s.id == stamp_id)
        {
            stamp.offset_x_pt += dx_pt;
            stamp.offset_y_pt += dy_pt;
        }
    }

    pub fn resize_stamp(&mut self, page_index: usize, stamp_id: usize, scale_x: f32, scale_y: f32) {
        if let Some(layer) = self.pages.get_mut(&page_index)
            && let Some(stamp) = layer.stamps.iter_mut().find(|s| s.id == stamp_id)
        {
            stamp.scale_x = scale_x.clamp(0.1, 10.0);
            stamp.scale_y = scale_y.clamp(0.1, 10.0);
        }
    }

    pub fn delete_stamp(&mut self, page_index: usize, stamp_id: usize) -> bool {
        let can_delete = self
            .pages
            .get(&page_index)
            .and_then(|l| l.stamps.iter().find(|s| s.id == stamp_id && !s.deleted))
            .is_some_and(|s| !s.kind.is_signature_field() && !s.kind.is_flattened_or_background());
        if !can_delete {
            return false;
        }
        self.push_undo_snapshot();
        if let Some(layer) = self.pages.get_mut(&page_index)
            && let Some(stamp) = layer.stamps.iter_mut().find(|s| s.id == stamp_id)
        {
            stamp.deleted = true;
            self.selected_objects.retain(|&k| k != (page_index, stamp_id));
            if self.selected_stamp == Some((page_index, stamp_id)) {
                self.selected_stamp = self.selected_objects.last().copied();
            }
            return true;
        }
        false
    }

    pub fn delete_text_block(&mut self, page_index: usize, block_id: usize) -> bool {
        self.push_undo_snapshot();
        if let Some(layer) = self.pages.get_mut(&page_index)
            && let Some(block) = layer.text_blocks.iter_mut().find(|b| b.id == block_id)
        {
            block.deleted = true;
            if self.selected_text_block == Some((page_index, block_id)) {
                self.selected_text_block = None;
            }
            return true;
        }
        false
    }

    /// Build a `(display_cmd_index -> (dx, dy))` map for live stamp drag preview.
    pub fn stamp_offset_map(&self, page_index: usize) -> HashMap<usize, (f32, f32)> {
        let mut map = HashMap::new();
        if let Some(layer) = self.pages.get(&page_index) {
            for stamp in &layer.stamps {
                if stamp.deleted {
                    for &idx in &stamp.display_cmd_indices {
                        map.insert(idx, (100_000.0, 100_000.0));
                    }
                } else if stamp.offset_x_pt.abs() > 0.01 || stamp.offset_y_pt.abs() > 0.01 {
                    for &idx in &stamp.display_cmd_indices {
                        map.insert(idx, (stamp.offset_x_pt, stamp.offset_y_pt));
                    }
                }
            }
        }
        map
    }

    pub fn has_modifications(&self) -> bool {
        self.pages.values().any(|layer| {
            layer.text_blocks.iter().any(EditableTextBlock::is_modified)
                || layer.stamps.iter().any(FloatingStamp::is_modified)
                || layer.added_images.iter().any(|i| !i.deleted)
                || layer.added_shapes.iter().any(|s| !s.deleted)
        })
    }

    /// Returns the 0-based indices of pages that currently have live modifications.
    pub fn modified_pages(&self) -> Vec<usize> {
        self.pages
            .iter()
            .filter_map(|(&page_idx, layer)| {
                let dirty = layer.text_blocks.iter().any(EditableTextBlock::is_modified)
                    || layer.stamps.iter().any(FloatingStamp::is_modified)
                    || layer.added_images.iter().any(|i| !i.deleted)
                    || layer.added_shapes.iter().any(|s| !s.deleted);
                dirty.then_some(page_idx)
            })
            .collect()
    }
}

/// Classify a PDF page accurately into NativeText / EditableHybrid / ScannedImageOnly /
/// SearchableOcr / VectorOutlinedText (spec §8).
pub fn classify_page_kind(
    scene: &PageScene,
    stream_info: &PageStreamInfo,
    vector_glyph_path_count: usize,
) -> PageContentKind {
    let (page_w, page_h) = scene.info.render_dimensions();
    let page_area = (page_w * page_h).max(1.0);
    let mut largest_img_ratio = 0.0f32;
    let mut has_any_image = false;

    for cmd in &scene.display_list {
        if let DisplayCmd::DrawImage { bounds, .. } = cmd {
            has_any_image = true;
            let area = bounds.width() * bounds.height();
            largest_img_ratio = largest_img_ratio.max(area / page_area);
        }
    }

    let has_indexed_chars = !scene.text_index.chars.is_empty();
    let has_visible_stream_text = stream_info.visible_text_span_count > 0;

    // Case 1: Invisible OCR text (`Tr == 3`) overlaid on a large scanned page image.
    if stream_info.has_invisible_ocr_text && !has_visible_stream_text && largest_img_ratio >= 0.45 {
        return PageContentKind::SearchableOcr;
    }

    // Case 2: No text characters at all.
    if !has_indexed_chars && stream_info.text_spans.is_empty() {
        if largest_img_ratio >= 0.35 || (has_any_image && vector_glyph_path_count < 25) {
            return PageContentKind::ScannedImageOnly;
        }
        if vector_glyph_path_count >= 25 {
            return PageContentKind::VectorOutlinedText;
        }
        if has_any_image {
            return PageContentKind::ScannedImageOnly;
        }
        return PageContentKind::NativeText;
    }

    // Case 3: Has real text layer.
    if has_any_image {
        PageContentKind::EditableHybrid
    } else {
        PageContentKind::NativeText
    }
}

/// Count small filled vector paths typical of outlined text (glyph curves converted to paths).
fn count_glyph_like_vector_paths(scene: &PageScene) -> usize {
    if !scene.text_index.chars.is_empty() {
        return 0;
    }
    let mut count = 0usize;
    for cmd in &scene.display_list {
        if let DisplayCmd::DrawPath {
            bounds,
            commands,
            fill_rgba: Some(_),
            ..
        } = cmd
        {
            let w = bounds.width();
            let h = bounds.height();
            // Typical outlined glyph: 2..36 pt wide/tall with >= 5 curve/line segments.
            if (1.5..=40.0).contains(&w) && (3.0..=40.0).contains(&h) && commands.len() >= 5 {
                count += 1;
            }
        }
    }
    count
}

/// Detect table cell rectangles from horizontal and vertical ruling segments in `scene.display_list`.
pub fn detect_table_cells(scene: &PageScene) -> Vec<PdfRect> {
    let mut h_lines: Vec<(f32, f32, f32)> = Vec::new(); // (y, x0, x1)
    let mut v_lines: Vec<(f32, f32, f32)> = Vec::new(); // (x, y0, y1)

    for cmd in &scene.display_list {
        match cmd {
            DisplayCmd::DrawRect { rect, .. } => {
                let w = rect.width();
                let h = rect.height();
                if w > 24.0 && h <= 3.0 {
                    h_lines.push(((rect.y0 + rect.y1) * 0.5, rect.x0, rect.x1));
                } else if h > 12.0 && w <= 3.0 {
                    v_lines.push(((rect.x0 + rect.x1) * 0.5, rect.y0, rect.y1));
                } else if w > 24.0 && h > 10.0 && w < scene.info.crop_box.width() * 0.9 {
                    // Boxed table cell rectangle.
                    h_lines.push((rect.y0, rect.x0, rect.x1));
                    h_lines.push((rect.y1, rect.x0, rect.x1));
                    v_lines.push((rect.x0, rect.y0, rect.y1));
                    v_lines.push((rect.x1, rect.y0, rect.y1));
                }
            }
            DisplayCmd::DrawPath {
                bounds, commands, ..
            } => {
                let mut cur = (0.0f32, 0.0f32);
                let mut start = (0.0f32, 0.0f32);
                for seg in commands {
                    match *seg {
                        PathCmd::MoveTo(x, y) => {
                            cur = (x, y);
                            start = (x, y);
                        }
                        PathCmd::LineTo(x, y) => {
                            classify_segment(cur, (x, y), &mut h_lines, &mut v_lines);
                            cur = (x, y);
                        }
                        PathCmd::Close => {
                            classify_segment(cur, start, &mut h_lines, &mut v_lines);
                            cur = start;
                        }
                        _ => {}
                    }
                }
                // Thin stroked/filled bounding box fallback
                if commands.len() <= 6 {
                    let w = bounds.width();
                    let h = bounds.height();
                    if w > 24.0 && h <= 2.5 {
                        h_lines.push(((bounds.y0 + bounds.y1) * 0.5, bounds.x0, bounds.x1));
                    } else if h > 12.0 && w <= 2.5 {
                        v_lines.push(((bounds.x0 + bounds.x1) * 0.5, bounds.y0, bounds.y1));
                    }
                }
            }
            _ => {}
        }
    }

    if h_lines.len() < 2 || v_lines.len() < 2 {
        return Vec::new();
    }

    let mut ys: Vec<f32> = h_lines.iter().map(|l| l.0).collect();
    let mut xs: Vec<f32> = v_lines.iter().map(|l| l.0).collect();
    dedup_coords(&mut ys, 2.5);
    dedup_coords(&mut xs, 2.5);
    if ys.len() < 2 || xs.len() < 2 || ys.len() * xs.len() > 2500 {
        return Vec::new();
    }

    let mut cells = Vec::new();
    for wy in ys.windows(2) {
        let (y0, y1) = (wy[0], wy[1]);
        if y1 - y0 < 8.0 {
            continue;
        }
        for wx in xs.windows(2) {
            let (x0, x1) = (wx[0], wx[1]);
            if x1 - x0 < 12.0 {
                continue;
            }
            // Verify at least top/bottom or left/right border exists near this cell.
            let has_top = h_lines
                .iter()
                .any(|&(y, lx0, lx1)| (y - y0).abs() <= 3.0 && lx0 <= x0 + 4.0 && lx1 >= x1 - 4.0);
            let has_bot = h_lines
                .iter()
                .any(|&(y, lx0, lx1)| (y - y1).abs() <= 3.0 && lx0 <= x0 + 4.0 && lx1 >= x1 - 4.0);
            let has_left = v_lines
                .iter()
                .any(|&(x, ly0, ly1)| (x - x0).abs() <= 3.0 && ly0 <= y0 + 4.0 && ly1 >= y1 - 4.0);
            let has_right = v_lines
                .iter()
                .any(|&(x, ly0, ly1)| (x - x1).abs() <= 3.0 && ly0 <= y0 + 4.0 && ly1 >= y1 - 4.0);
            if (has_top || has_bot) && (has_left || has_right) {
                cells.push(PdfRect { x0, y0, x1, y1 });
            }
        }
    }
    cells
}

fn classify_segment(
    a: (f32, f32),
    b: (f32, f32),
    h_lines: &mut Vec<(f32, f32, f32)>,
    v_lines: &mut Vec<(f32, f32, f32)>,
) {
    let dx = (b.0 - a.0).abs();
    let dy = (b.1 - a.1).abs();
    if dx > 16.0 && dy <= 1.5 {
        h_lines.push(((a.1 + b.1) * 0.5, a.0.min(b.0), a.0.max(b.0)));
    } else if dy > 10.0 && dx <= 1.5 {
        v_lines.push(((a.0 + b.0) * 0.5, a.1.min(b.1), a.1.max(b.1)));
    }
}

fn dedup_coords(vals: &mut Vec<f32>, tol: f32) {
    vals.sort_by(|a, b| a.total_cmp(b));
    let mut out: Vec<f32> = Vec::new();
    for v in vals.drain(..) {
        if let Some(last) = out.last_mut() {
            if (v - *last).abs() <= tol {
                *last = (*last + v) * 0.5;
                continue;
            }
        }
        out.push(v);
    }
    *vals = out;
}

/// Detect editable text blocks (respecting lines, columns, table cells, rotated text,
/// and enriching each block with real PDF font, color, matrix, and operator indices).
fn detect_text_blocks(
    scene: &PageScene,
    stream_info: &PageStreamInfo,
    table_cells: &[PdfRect],
) -> Vec<EditableTextBlock> {
    // Primary path: if we have real content-stream text spans with decoded text,
    // group contiguous spans on the same baseline/rotation/cell/style into accurate blocks!
    if !stream_info.text_spans.is_empty() {
        let blocks = detect_blocks_from_stream_spans(&stream_info.text_spans, table_cells);
        if !blocks.is_empty() {
            return blocks;
        }
    }

    // Fallback path: group `scene.text_index.chars` (e.g., if `analyze_page` was called without stream_info).
    detect_blocks_from_char_boxes(scene, stream_info, table_cells)
}

fn detect_blocks_from_stream_spans(
    spans: &[StreamTextSpan],
    table_cells: &[PdfRect],
) -> Vec<EditableTextBlock> {
    let mut indices: Vec<usize> = spans
        .iter()
        .enumerate()
        .filter(|(_, s)| !s.decoded_text.trim().is_empty())
        .map(|(i, _)| i)
        .collect();
    if indices.is_empty() {
        return Vec::new();
    }

    // Strict total-order sort top-to-bottom, then cluster into visual lines and sort each line
    // left-to-right. NEVER use an epsilon-tolerance comparator inside `sort_by` (violates
    // transitivity on mixed font sizes like Kanji + multi-line cells and panics in Rust driftsort!).
    indices.sort_by(|&a, &b| {
        spans[a]
            .baseline_page
            .1
            .total_cmp(&spans[b].baseline_page.1)
            .then_with(|| spans[a].page_bounds.x0.total_cmp(&spans[b].page_bounds.x0))
            .then_with(|| a.cmp(&b))
    });
    let mut ordered_indices: Vec<usize> = Vec::with_capacity(indices.len());
    let mut line_buf: Vec<usize> = Vec::new();
    for idx in indices {
        let cur = &spans[idx];
        let same_line = line_buf.first().is_some_and(|&first_idx| {
            let first = &spans[first_idx];
            let tol = first.font_size_pt.max(cur.font_size_pt).max(8.0) * 0.45;
            (first.baseline_page.1 - cur.baseline_page.1).abs() <= tol
                && (first.angle_deg - cur.angle_deg).abs() <= 5.0
        });
        if same_line {
            line_buf.push(idx);
        } else {
            if !line_buf.is_empty() {
                line_buf.sort_by(|&a, &b| {
                    spans[a]
                        .page_bounds
                        .x0
                        .total_cmp(&spans[b].page_bounds.x0)
                        .then_with(|| a.cmp(&b))
                });
                ordered_indices.append(&mut line_buf);
            }
            line_buf.push(idx);
        }
    }
    if !line_buf.is_empty() {
        line_buf.sort_by(|&a, &b| {
            spans[a]
                .page_bounds
                .x0
                .total_cmp(&spans[b].page_bounds.x0)
                .then_with(|| a.cmp(&b))
        });
        ordered_indices.append(&mut line_buf);
    }
    let indices = ordered_indices;

    let mut groups: Vec<Vec<usize>> = Vec::new();
    for idx in indices {
        let cur = &spans[idx];
        let cur_cell = containing_cell_index(cur.page_bounds, table_cells);
        let mut merged = false;

        if let Some(group) = groups.last_mut() {
            let prev = &spans[*group.last().unwrap()];
            let prev_cell = containing_cell_index(prev.page_bounds, table_cells);
            let same_source = prev.source_xobject_id == cur.source_xobject_id;
            let same_angle = (prev.angle_deg - cur.angle_deg).abs() <= 2.0;
            let same_render_mode = prev.render_mode == cur.render_mode;
            let base_tol = prev.font_size_pt.max(cur.font_size_pt).max(8.0) * 0.35;
            let same_baseline = (prev.baseline_page.1 - cur.baseline_page.1).abs() <= base_tol;
            let gap_x = cur.page_bounds.x0 - prev.page_bounds.x1;
            let max_gap = prev.font_size_pt.max(cur.font_size_pt).max(8.0) * 1.4;
            let same_cell = cur_cell == prev_cell;
            let same_style = prev.font_family == cur.font_family
                && prev.bold == cur.bold
                && prev.italic == cur.italic
                && (prev.font_size_pt - cur.font_size_pt).abs() <= 0.8
                && prev.fill_rgba == cur.fill_rgba;

            if same_source
                && same_angle
                && same_render_mode
                && same_baseline
                && same_cell
                && same_style
                && gap_x >= -prev.font_size_pt * 0.5
                && gap_x <= max_gap
            {
                group.push(idx);
                merged = true;
            }
        }
        if !merged {
            groups.push(vec![idx]);
        }
    }

    let mut blocks = Vec::with_capacity(groups.len());
    for (id, group) in groups.into_iter().enumerate() {
        let first = &spans[group[0]];
        let mut bounds = first.page_bounds;
        let mut text = String::new();
        let mut op_indices = Vec::with_capacity(group.len());

        for (k, &s_idx) in group.iter().enumerate() {
            let sp = &spans[s_idx];
            if k > 0 {
                let prev = &spans[group[k - 1]];
                let gap = sp.page_bounds.x0 - prev.page_bounds.x1;
                if gap > sp.font_size_pt.max(8.0) * 0.22
                    && !text.ends_with(' ')
                    && !sp.decoded_text.starts_with(' ')
                {
                    text.push(' ');
                }
            }
            text.push_str(&sp.decoded_text);
            bounds.x0 = bounds.x0.min(sp.page_bounds.x0);
            bounds.y0 = bounds.y0.min(sp.page_bounds.y0);
            bounds.x1 = bounds.x1.max(sp.page_bounds.x1);
            bounds.y1 = bounds.y1.max(sp.page_bounds.y1);
            op_indices.push(sp.op_index);
        }

        let trimmed = text.trim_end().to_string();
        if trimmed.is_empty() {
            continue;
        }
        let in_cell = containing_cell_index(bounds, table_cells).is_some();
        let kind = if first.angle_deg.abs() > 1.0 {
            TextBlockKind::RotatedText
        } else if in_cell {
            TextBlockKind::TableCell
        } else {
            TextBlockKind::Line
        };

        blocks.push(EditableTextBlock {
            id,
            bounds_pt: bounds,
            original_text: trimmed.clone(),
            edited_text: trimmed,
            font_size_pt: first.font_size_pt.clamp(4.0, 144.0),
            font_family: first.font_family.clone(),
            bold: first.bold,
            italic: first.italic,
            align: PdfTextAlign::Left,
            deleted: false,
            is_new: false,
            kind,
            text_color: first.fill_rgba,
            char_space_pt: first.char_space_pt,
            word_space_pt: first.word_space_pt,
            horizontal_scale_pct: first.horizontal_scale_pct,
            baseline_pt: first.baseline_page,
            angle_deg: first.angle_deg,
            line_height_pt: (first.font_size_pt * 1.25).max(first.font_size_pt + 2.0),
            opacity: first.opacity,
            original_font_name: (!first.raw_base_font.is_empty()).then(|| first.raw_base_font.clone()),
            font_detected: first.font_detected,
            font_is_subset: first.is_subset,
            font_resource_name: Some(first.font_resource_name.clone()),
            source_xobject_id: first.source_xobject_id,
            stream_op_indices: op_indices,
            is_ocr_invisible: first.render_mode == 3,
            original_font_family: first.font_family.clone(),
            original_bold: first.bold,
            original_italic: first.italic,
            original_font_size_pt: first.font_size_pt.clamp(4.0, 144.0),
            original_text_color: first.fill_rgba,
        });
    }
    blocks
}

fn detect_blocks_from_char_boxes(
    scene: &PageScene,
    stream_info: &PageStreamInfo,
    table_cells: &[PdfRect],
) -> Vec<EditableTextBlock> {
    let chars = &scene.text_index.chars;
    if chars.is_empty() {
        return Vec::new();
    }

    let mut blocks = Vec::new();
    let mut cur_text = String::new();
    let mut cur_rect: Option<PdfRect> = None;
    let mut cur_h_sum = 0.0f32;
    let mut cur_h_cnt = 0usize;

    let flush = |blocks: &mut Vec<EditableTextBlock>,
                 text: &mut String,
                 rect: &mut Option<PdfRect>,
                 h_sum: &mut f32,
                 h_cnt: &mut usize| {
        let trimmed = text.trim().to_string();
        if !trimmed.is_empty()
            && let Some(bounds) = *rect
        {
            let avg_h = if *h_cnt > 0 { *h_sum / *h_cnt as f32 } else { bounds.height() };
            let font_size_pt = (avg_h * 0.92).clamp(6.0, 96.0);
            let matched = find_overlapping_spans(bounds, &stream_info.text_spans);
            let in_cell = containing_cell_index(bounds, table_cells).is_some();
            let kind = if in_cell {
                TextBlockKind::TableCell
            } else {
                TextBlockKind::Line
            };
            let id = blocks.len();
            let mut blk = build_block_from_spans_and_parent(id, bounds, trimmed, &matched, None, kind);
            if matched.is_empty() {
                blk.font_size_pt = font_size_pt;
                blk.original_font_size_pt = font_size_pt;
                blk.line_height_pt = (font_size_pt * 1.25).max(font_size_pt + 2.0);
            }
            blocks.push(blk);
        }
        text.clear();
        *rect = None;
        *h_sum = 0.0;
        *h_cnt = 0;
    };

    for (i, ch) in chars.iter().enumerate() {
        if i > 0 {
            let prev = &chars[i - 1];
            let same_line = scene.text_index.same_line(i - 1, i);
            let gap_x = ch.rect_pt.x0 - prev.rect_pt.x1;
            let same_cell = containing_cell_index(ch.rect_pt, table_cells)
                == containing_cell_index(prev.rect_pt, table_cells);
            let line_h = prev.rect_pt.height().max(ch.rect_pt.height()).max(8.0);
            let big_column_gap = gap_x > line_h * 1.6 || gap_x < -line_h * 1.5;

            if !same_line || !same_cell || big_column_gap {
                flush(&mut blocks, &mut cur_text, &mut cur_rect, &mut cur_h_sum, &mut cur_h_cnt);
            } else if gap_x > line_h * 0.25 && !cur_text.ends_with(' ') && ch.ch != ' ' {
                cur_text.push(' ');
            }
        }
        cur_text.push(ch.ch);
        cur_rect = Some(match cur_rect {
            None => ch.rect_pt,
            Some(r) => PdfRect {
                x0: r.x0.min(ch.rect_pt.x0),
                y0: r.y0.min(ch.rect_pt.y0),
                x1: r.x1.max(ch.rect_pt.x1),
                y1: r.y1.max(ch.rect_pt.y1),
            },
        });
        cur_h_sum += ch.rect_pt.height();
        cur_h_cnt += 1;
    }
    flush(&mut blocks, &mut cur_text, &mut cur_rect, &mut cur_h_sum, &mut cur_h_cnt);
    blocks
}

fn build_block_from_spans_and_parent(
    id: usize,
    bounds: PdfRect,
    text: String,
    matched_spans: &[&StreamTextSpan],
    parent: Option<&EditableTextBlock>,
    default_kind: TextBlockKind,
) -> EditableTextBlock {
    if let Some(sp) = matched_spans.first() {
        let op_indices: Vec<usize> = matched_spans.iter().map(|s| s.op_index).collect();
        return EditableTextBlock {
            id,
            bounds_pt: bounds,
            original_text: text.clone(),
            edited_text: text,
            font_size_pt: sp.font_size_pt.clamp(4.0, 144.0),
            font_family: sp.font_family.clone(),
            bold: sp.bold,
            italic: sp.italic,
            align: PdfTextAlign::Left,
            deleted: false,
            is_new: false,
            kind: if sp.angle_deg.abs() > 1.0 {
                TextBlockKind::RotatedText
            } else {
                default_kind
            },
            text_color: sp.fill_rgba,
            char_space_pt: sp.char_space_pt,
            word_space_pt: sp.word_space_pt,
            horizontal_scale_pct: sp.horizontal_scale_pct,
            baseline_pt: (bounds.x0, sp.baseline_page.1),
            angle_deg: sp.angle_deg,
            line_height_pt: (sp.font_size_pt * 1.25).max(sp.font_size_pt + 2.0),
            opacity: sp.opacity,
            original_font_name: (!sp.raw_base_font.is_empty()).then(|| sp.raw_base_font.clone()),
            font_detected: sp.font_detected,
            font_is_subset: sp.is_subset,
            font_resource_name: Some(sp.font_resource_name.clone()),
            source_xobject_id: sp.source_xobject_id,
            stream_op_indices: op_indices,
            is_ocr_invisible: sp.render_mode == 3,
            original_font_family: sp.font_family.clone(),
            original_bold: sp.bold,
            original_italic: sp.italic,
            original_font_size_pt: sp.font_size_pt.clamp(4.0, 144.0),
            original_text_color: sp.fill_rgba,
        };
    }

    if let Some(p) = parent {
        let mut blk = p.clone();
        blk.id = id;
        blk.bounds_pt = bounds;
        blk.original_text = text.clone();
        blk.edited_text = text;
        blk.baseline_pt = (bounds.x0, p.baseline_pt.1);
        blk.deleted = false;
        blk.is_new = false;
        return blk;
    }

    let font_size_pt = (bounds.height() * 0.88).clamp(6.0, 72.0);
    EditableTextBlock {
        id,
        bounds_pt: bounds,
        original_text: text.clone(),
        edited_text: text,
        font_size_pt,
        font_family: String::new(),
        bold: false,
        italic: false,
        align: PdfTextAlign::Left,
        deleted: false,
        is_new: false,
        kind: default_kind,
        text_color: [0, 0, 0, 255],
        char_space_pt: 0.0,
        word_space_pt: 0.0,
        horizontal_scale_pct: 100.0,
        baseline_pt: (bounds.x0, bounds.y1 - font_size_pt * 0.15),
        angle_deg: 0.0,
        line_height_pt: (font_size_pt * 1.25).max(font_size_pt + 2.0),
        opacity: 1.0,
        original_font_name: None,
        font_detected: false,
        font_is_subset: false,
        font_resource_name: None,
        source_xobject_id: None,
        stream_op_indices: Vec::new(),
        is_ocr_invisible: false,
        original_font_family: String::new(),
        original_bold: false,
        original_italic: false,
        original_font_size_pt: font_size_pt,
        original_text_color: [0, 0, 0, 255],
    }
}

/// Multi-signal structural classification of a `DrawImage` command (§3).
/// NEVER uses image area alone: combines page content kind, z-order relative to text/vector
/// content, margin coverage on both axes, and image dimensions.
fn classify_draw_image_kind(
    cmd_index: usize,
    first_text_cmd_index: Option<usize>,
    bounds: PdfRect,
    page_w: f32,
    page_h: f32,
    page_kind: PageContentKind,
) -> PdfObjectKind {
    let w = bounds.width();
    let h = bounds.height();
    let page_area = (page_w * page_h).max(1.0);
    let area_ratio = (w * h) / page_area;
    let width_ratio = w / page_w.max(1.0);
    let height_ratio = h / page_h.max(1.0);
    let spans_full_page = width_ratio >= 0.88 && height_ratio >= 0.88;
    let is_behind_text = first_text_cmd_index.is_none_or(|t_idx| cmd_index < t_idx);

    if page_kind == PageContentKind::ScannedImageOnly && (spans_full_page || area_ratio >= 0.70) {
        return PdfObjectKind::EmbeddedScanImage;
    }
    if spans_full_page && area_ratio >= 0.85 && is_behind_text {
        return PdfObjectKind::PageBackgroundImage;
    }
    PdfObjectKind::RasterImage
}

/// Detect selectable PDF objects with explicit multi-signal structural classification (§3 & §6):
/// - Independent raster images (including large standalone charts/diagrams!) -> `RasterImage`
/// - Full-page background layers behind text -> excluded from deletable images (`PageBackgroundImage`)
/// - Flattened full-page scan rasters -> excluded from deletable images (`EmbeddedScanImage`)
/// - Explicit `/Annots` entries with `/Subtype /Stamp` -> `StampAnnotation`
/// - Digital signature widgets (`/FT /Sig`) -> `DigitalSignatureField` (protected)
/// - Other editable annotations (`/FreeText`, `/Ink`, `/Highlight`, etc.) -> `OtherAnnotation`
fn detect_floating_stamps(
    scene: &PageScene,
    stream_info: &PageStreamInfo,
    page_kind: PageContentKind,
) -> Vec<FloatingStamp> {
    let (page_w, page_h) = scene.info.render_dimensions();
    let first_text_cmd_index = scene.display_list.iter().position(|cmd| {
        !matches!(cmd, DisplayCmd::DrawImage { .. }) && !scene.text_index.chars.is_empty()
    });
    let mut objects = Vec::new();
    let mut next_id = 0usize;
    let mut image_num = 0usize;

    // 1. Content-stream images classified via multi-signal rules (not area alone!).
    for (idx, cmd) in scene.display_list.iter().enumerate() {
        if let DisplayCmd::DrawImage { bounds, .. } = cmd {
            let w = bounds.width();
            let h = bounds.height();
            if w < 8.0 || h < 8.0 {
                continue;
            }
            let img_kind =
                classify_draw_image_kind(idx, first_text_cmd_index, *bounds, page_w, page_h, page_kind);
            if img_kind.is_flattened_or_background() {
                continue;
            }
            let matched_do = stream_info
                .image_dos
                .iter()
                .find(|d| rects_overlap_significantly(d.page_bounds, *bounds));
            image_num += 1;
            objects.push(FloatingStamp {
                id: next_id,
                kind: img_kind,
                display_cmd_indices: vec![idx],
                bounds_pt: *bounds,
                offset_x_pt: 0.0,
                offset_y_pt: 0.0,
                scale_x: 1.0,
                scale_y: 1.0,
                rotation_deg: 0.0,
                label: format!("Hình ảnh #{image_num}"),
                deleted: false,
                xobject_name: matched_do.map(|d| d.resource_name.clone()),
                stream_op_index: matched_do.map(|d| d.op_index),
                source_xobject_id: matched_do.and_then(|d| d.source_xobject_id),
                annot_index: None,
                annot_object_id: None,
            });
            next_id += 1;
        }
    }

    // 2. Explicit PDF `/Annots` entries (Stamp annotations, Digital Signature widgets, Other annotations).
    let mut stamp_num = 0usize;
    let mut sig_num = 0usize;
    let mut annot_num = 0usize;
    for annot in &stream_info.annotations {
        if annot.page_bounds.width() < 2.0 || annot.page_bounds.height() < 2.0 {
            continue;
        }
        let (kind, label) = if annot.is_signature_field {
            sig_num += 1;
            (
                PdfObjectKind::DigitalSignatureField,
                format!("Chữ ký số #{sig_num}"),
            )
        } else if annot.subtype.eq_ignore_ascii_case("Stamp") {
            stamp_num += 1;
            let suffix = annot
                .stamp_name
                .as_deref()
                .map(|n| format!(" ({n})"))
                .unwrap_or_default();
            (
                PdfObjectKind::StampAnnotation,
                format!("Dấu #{stamp_num}{suffix}"),
            )
        } else if annot.subtype.eq_ignore_ascii_case("Link")
            || annot.subtype.eq_ignore_ascii_case("Popup")
        {
            continue;
        } else {
            annot_num += 1;
            (
                PdfObjectKind::OtherAnnotation {
                    subtype: annot.subtype.clone(),
                },
                format!("Chú thích {} #{annot_num}", annot.subtype),
            )
        };
        objects.push(FloatingStamp {
            id: next_id,
            kind,
            display_cmd_indices: Vec::new(),
            bounds_pt: annot.page_bounds,
            offset_x_pt: 0.0,
            offset_y_pt: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            rotation_deg: 0.0,
            label,
            deleted: false,
            xobject_name: None,
            stream_op_index: None,
            source_xobject_id: None,
            annot_index: Some(annot.annot_index),
            annot_object_id: annot.object_id,
        });
        next_id += 1;
    }

    objects
}

fn containing_cell_index(rect: PdfRect, cells: &[PdfRect]) -> Option<usize> {
    let cx = (rect.x0 + rect.x1) * 0.5;
    let cy = (rect.y0 + rect.y1) * 0.5;
    cells
        .iter()
        .position(|c| cx >= c.x0 - 2.0 && cx <= c.x1 + 2.0 && cy >= c.y0 - 2.0 && cy <= c.y1 + 2.0)
}

fn find_overlapping_spans<'a>(rect: PdfRect, spans: &'a [StreamTextSpan]) -> Vec<&'a StreamTextSpan> {
    spans
        .iter()
        .filter(|s| {
            let ix0 = s.page_bounds.x0.max(rect.x0);
            let iy0 = s.page_bounds.y0.max(rect.y0);
            let ix1 = s.page_bounds.x1.min(rect.x1);
            let iy1 = s.page_bounds.y1.min(rect.y1);
            if ix1 <= ix0 || iy1 <= iy0 {
                return false;
            }
            let min_w = s.page_bounds.width().min(rect.width()).max(1.0);
            let min_h = s.page_bounds.height().min(rect.height()).max(1.0);
            (ix1 - ix0) >= (min_w * 0.25).min(2.0) && (iy1 - iy0) >= (min_h * 0.25).min(2.0)
        })
        .collect()
}

pub fn rects_intersect(a: PdfRect, b: PdfRect) -> bool {
    a.x0 <= b.x1 + 2.0 && a.x1 >= b.x0 - 2.0 && a.y0 <= b.y1 + 2.0 && a.y1 >= b.y0 - 2.0
}

pub fn rects_overlap_significantly(a: PdfRect, b: PdfRect) -> bool {
    let ix0 = a.x0.max(b.x0);
    let iy0 = a.y0.max(b.y0);
    let ix1 = a.x1.min(b.x1);
    let iy1 = a.y1.min(b.y1);
    if ix1 <= ix0 || iy1 <= iy0 {
        return false;
    }
    let inter = (ix1 - ix0) * (iy1 - iy0);
    let min_area = (a.width() * a.height()).min(b.width() * b.height()).max(1.0);
    inter / min_area >= 0.45
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() && c != '\n' && c != '\r' && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

/// Export the active PDF (including native edits) into a clean OOXML `.docx` package.
pub fn convert_pdf_to_docx(
    viewer: &mut crate::PdfViewerState,
    session: &mut PdfEditSession,
) -> Result<Vec<u8>, String> {
    use ibis_formats::ibis_ooxml::zip::{EntryMeta, Writer};

    let page_count = viewer.pages.len();
    let mut body = String::new();
    for p in 0..page_count {
        if let Ok(scene) = viewer.page_scene(p) {
            let stream_info = viewer.page_stream_info(p).unwrap_or_default();
            session.analyze_page_with_stream_info(p, &scene, &stream_info);
        }
        if p > 0 {
            body.push_str(r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#);
        }
        if let Some(layer) = session.pages.get(&p) {
            for blk in &layer.text_blocks {
                if blk.deleted || blk.edited_text.trim().is_empty() {
                    continue;
                }
                let sz = (blk.font_size_pt * 2.0).round() as u32;
                let family = if blk.font_family.is_empty() {
                    "Times New Roman"
                } else {
                    &blk.font_family
                };
                for line in blk.edited_text.lines() {
                    body.push_str("<w:p><w:r><w:rPr>");
                    body.push_str(&format!(
                        r#"<w:rFonts w:ascii="{f}" w:hAnsi="{f}" w:cs="{f}"/><w:sz w:val="{sz}"/><w:szCs w:val="{sz}"/>"#,
                        f = xml_escape(family)
                    ));
                    if blk.bold {
                        body.push_str("<w:b/>");
                    }
                    if blk.italic {
                        body.push_str("<w:i/>");
                    }
                    body.push_str("</w:rPr><w:t xml:space=\"preserve\">");
                    body.push_str(&xml_escape(line));
                    body.push_str("</w:t></w:r></w:p>");
                }
            }
        }
    }
    if body.is_empty() {
        body.push_str("<w:p/>");
    }

    let document_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>{body}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/></w:sectPr></w:body>
</w:document>"#
    );

    let mut w = Writer::new();
    let meta = EntryMeta::default();
    w.add(
        "[Content_Types].xml",
        meta,
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#,
    )
    .map_err(|e| e.to_string())?;
    w.add(
        "_rels/.rels",
        meta,
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#,
    )
    .map_err(|e| e.to_string())?;
    w.add("word/document.xml", meta, document_xml.as_bytes())
        .map_err(|e| e.to_string())?;
    w.finish().map_err(|e| e.to_string())
}

/// Export detected text rows/columns from the active PDF into a clean OOXML `.xlsx` workbook.
pub fn convert_pdf_to_xlsx(
    viewer: &mut crate::PdfViewerState,
    session: &mut PdfEditSession,
) -> Result<Vec<u8>, String> {
    use ibis_formats::ibis_ooxml::zip::{EntryMeta, Writer};

    let page_count = viewer.pages.len();
    let mut sheet_rows = String::new();
    let mut row_num = 1usize;

    for p in 0..page_count {
        if let Ok(scene) = viewer.page_scene(p) {
            let stream_info = viewer.page_stream_info(p).unwrap_or_default();
            session.analyze_page_with_stream_info(p, &scene, &stream_info);
        }
        let Some(layer) = session.pages.get(&p) else {
            continue;
        };
        let mut active: Vec<&EditableTextBlock> = layer
            .text_blocks
            .iter()
            .filter(|b| !b.deleted && !b.edited_text.trim().is_empty())
            .collect();
        active.sort_by(|a, b| {
            a.baseline_pt
                .1
                .total_cmp(&b.baseline_pt.1)
                .then_with(|| a.bounds_pt.x0.total_cmp(&b.bounds_pt.x0))
        });

        let mut rows: Vec<Vec<&EditableTextBlock>> = Vec::new();
        for blk in active {
            if let Some(last_row) = rows.last_mut() {
                let first = last_row[0];
                let tol = first.font_size_pt.max(blk.font_size_pt).max(8.0) * 0.5;
                if (first.baseline_pt.1 - blk.baseline_pt.1).abs() <= tol {
                    last_row.push(blk);
                    continue;
                }
            }
            rows.push(vec![blk]);
        }
        for row in &mut rows {
            row.sort_by(|a, b| a.bounds_pt.x0.total_cmp(&b.bounds_pt.x0));
        }

        for row in rows {
            sheet_rows.push_str(&format!(r#"<row r="{row_num}">"#));
            for (c_idx, blk) in row.iter().enumerate() {
                let col_letter = col_index_to_letters(c_idx);
                let cell_ref = format!("{col_letter}{row_num}");
                let val = blk.edited_text.trim();
                if let Ok(num) = val.replace(',', "").parse::<f64>() {
                    sheet_rows.push_str(&format!(r#"<c r="{cell_ref}"><v>{num}</v></c>"#));
                } else {
                    sheet_rows.push_str(&format!(
                        r#"<c r="{cell_ref}" t="inlineStr"><is><t>{}</t></is></c>"#,
                        xml_escape(val)
                    ));
                }
            }
            sheet_rows.push_str("</row>");
            row_num += 1;
        }
    }

    let sheet_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>{sheet_rows}</sheetData>
</worksheet>"#
    );

    let mut w = Writer::new();
    let meta = EntryMeta::default();
    w.add(
        "[Content_Types].xml",
        meta,
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
</Types>"#,
    )
    .map_err(|e| e.to_string())?;
    w.add(
        "_rels/.rels",
        meta,
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#,
    )
    .map_err(|e| e.to_string())?;
    w.add(
        "xl/workbook.xml",
        meta,
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets><sheet name="PDF Data" sheetId="1" r:id="rId1"/></sheets>
</workbook>"#,
    )
    .map_err(|e| e.to_string())?;
    w.add(
        "xl/_rels/workbook.xml.rels",
        meta,
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
</Relationships>"#,
    )
    .map_err(|e| e.to_string())?;
    w.add("xl/worksheets/sheet1.xml", meta, sheet_xml.as_bytes())
        .map_err(|e| e.to_string())?;
    w.finish().map_err(|e| e.to_string())
}

fn col_index_to_letters(mut idx: usize) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, (b'A' + (idx % 26) as u8) as char);
        if idx < 26 {
            break;
        }
        idx = idx / 26 - 1;
    }
    s
}
