//! # GearAI Automatic Document Router (`gear-ai-router`)
//!
//! Coordinates which isolated AI intelligence engine owns a given document tab:
//! - Word (`.docx`) -> [`gear_ai_writer::WriterIntelligenceEngine`] (lazily initialized on demand)
//! - Excel (`.xlsx`) -> [`gear_ai_spreadsheet::SpreadsheetIntelligenceEngine`] (lazily initialized on demand)
//! - PowerPoint (`.pptx`) -> [`EngineKind::PresentationLegacy`] (untouched in this phase)
//! - PDF (`.pdf`) -> [`EngineKind::DisabledPdf`] (manual PDF editing untouched)
//!
//! **Strict Runtime Isolation Guarantees:**
//! - Opening a Writer tab NEVER initializes `SpreadsheetIntelligenceEngine`.
//! - Opening a Spreadsheet tab NEVER initializes `WriterIntelligenceEngine`.
//! - Every active task is pinned to `(tab_id, document_id, document_revision, engine_kind)` so
//!   switching tabs cannot bleed context or apply edits to the wrong document.

pub mod native_bridges;

pub use native_bridges::{
    PdfNativeAiCommand, PresentationNativeAiCommand, SpreadsheetNativeAiCommand,
    TypedSpreadsheetValue, WriterNativeAiCommand, validate_pdf_ai_command,
};

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use gear_ai_spreadsheet::SpreadsheetIntelligenceEngine;
use gear_ai_writer::WriterIntelligenceEngine;
use serde::{Deserialize, Serialize};

/// Neutral document category accepted by [`GearAiRouter`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RouterDocumentKind {
    Writer,
    Spreadsheet,
    Presentation,
    Pdf,
}

/// Which isolated AI engine owns a given open document tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EngineKind {
    Writer,
    Spreadsheet,
    PresentationLegacy,
    PresentationNative,
    DisabledPdf,
    PdfOptIn,
}

impl EngineKind {
    pub fn from_router_kind(kind: RouterDocumentKind) -> Self {
        match kind {
            RouterDocumentKind::Writer => Self::Writer,
            RouterDocumentKind::Spreadsheet => Self::Spreadsheet,
            RouterDocumentKind::Presentation => Self::PresentationLegacy,
            RouterDocumentKind::Pdf => Self::DisabledPdf,
        }
    }

    pub fn display_title(self) -> &'static str {
        match self {
            Self::Writer => "GearAI Writer Intelligence",
            Self::Spreadsheet => "GearAI Spreadsheet Intelligence",
            Self::PresentationLegacy => "GearOffice AI",
            Self::PresentationNative => "GearAI Presentation Intelligence",
            Self::DisabledPdf => "GearOffice PDF (Thủ công)",
            Self::PdfOptIn => "GearAI PDF (Phạm vi được cấp quyền)",
        }
    }

    pub fn subtitle_vi(self) -> &'static str {
        match self {
            Self::Writer => "Soạn thảo, biên tập, rà soát thể thức & pháp luật Việt Nam",
            Self::Spreadsheet => "Bảng tính, công thức, thống kê, đối chiếu & xử lý dữ liệu lớn",
            Self::PresentationLegacy => "Tạo, chỉnh sửa, bố cục & ghi chú trực tiếp trên Slide",
            Self::PresentationNative => "Tạo slide, viết lại nội dung, sắp xếp shape & áp dụng theme native",
            Self::DisabledPdf => "Chỉnh sửa PDF thủ công chuyên sâu (chưa bật AI mặc định)",
            Self::PdfOptIn => "Tóm tắt trang đã chọn, tìm kiếm & chỉnh sửa/ghi chú PDF theo phạm vi cho phép",
        }
    }

    pub fn is_ai_enabled(self) -> bool {
        !matches!(self, Self::DisabledPdf)
    }
}

/// Explicit binding tying an open tab and in-flight AI task to an exact `(document_id, revision, engine)`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveSessionBinding {
    pub tab_id: String,
    pub document_id: String,
    pub document_revision: String,
    pub engine_kind: EngineKind,
}

/// Automatic Document Router with strict per-engine lazy `OnceLock` initialization and tab isolation.
pub struct GearAiRouter {
    writer: OnceLock<WriterIntelligenceEngine>,
    spreadsheet: OnceLock<SpreadsheetIntelligenceEngine>,
    tab_bindings: RwLock<HashMap<String, ActiveSessionBinding>>,
    active_tab_id: RwLock<Option<String>>,
}

static GLOBAL_ROUTER: OnceLock<GearAiRouter> = OnceLock::new();

impl GearAiRouter {
    /// Global lazily-initialized router (zero engine allocation at GearOffice startup).
    pub fn global() -> &'static Self {
        GLOBAL_ROUTER.get_or_init(Self::new)
    }

    /// Construct a fresh isolated router instance (ideal for deterministic isolation tests).
    pub fn new() -> Self {
        Self {
            writer: OnceLock::new(),
            spreadsheet: OnceLock::new(),
            tab_bindings: RwLock::new(HashMap::new()),
            active_tab_id: RwLock::new(None),
        }
    }

    /// Classifies which specialized engine handles `kind`.
    pub fn route(&self, kind: RouterDocumentKind) -> EngineKind {
        EngineKind::from_router_kind(kind)
    }

    /// Lazily initializes and borrows the isolated **Writer Intelligence Engine**.
    /// NEVER initializes `SpreadsheetIntelligenceEngine`.
    pub fn writer(&self) -> &WriterIntelligenceEngine {
        self.writer.get_or_init(WriterIntelligenceEngine::new)
    }

    /// Lazily initializes and borrows the isolated **Spreadsheet Intelligence Engine**.
    /// NEVER initializes `WriterIntelligenceEngine`.
    pub fn spreadsheet(&self) -> &SpreadsheetIntelligenceEngine {
        self.spreadsheet.get_or_init(SpreadsheetIntelligenceEngine::new)
    }

    pub fn is_writer_initialized(&self) -> bool {
        self.writer.get().is_some()
    }

    pub fn is_spreadsheet_initialized(&self) -> bool {
        self.spreadsheet.get().is_some()
    }

    /// Registers or switches focus to a document tab without mixing or erasing other tabs' bindings.
    pub fn bind_and_focus_tab(
        &self,
        tab_id: impl Into<String>,
        document_id: impl Into<String>,
        document_revision: impl Into<String>,
        kind: RouterDocumentKind,
    ) -> ActiveSessionBinding {
        let binding = ActiveSessionBinding {
            tab_id: tab_id.into(),
            document_id: document_id.into(),
            document_revision: document_revision.into(),
            engine_kind: self.route(kind),
        };
        {
            let mut map = self.tab_bindings.write().unwrap_or_else(|e| e.into_inner());
            map.insert(binding.tab_id.clone(), binding.clone());
        }
        {
            let mut active = self.active_tab_id.write().unwrap_or_else(|e| e.into_inner());
            *active = Some(binding.tab_id.clone());
        }
        binding
    }

    /// Returns the currently focused tab's binding.
    pub fn active_binding(&self) -> Option<ActiveSessionBinding> {
        let active_id = self.active_tab_id.read().unwrap_or_else(|e| e.into_inner()).clone()?;
        self.tab_bindings
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&active_id)
            .cloned()
    }

    /// Verifies that an in-flight AI mutation still targets the exact `(tab_id, document_id, engine_kind)`
    /// it was created for (preventing cross-tab / cross-engine edits!).
    pub fn verify_task_binding(
        &self,
        tab_id: &str,
        expected_doc_id: &str,
        expected_engine: EngineKind,
    ) -> Result<ActiveSessionBinding, String> {
        let map = self.tab_bindings.read().unwrap_or_else(|e| e.into_inner());
        let Some(binding) = map.get(tab_id) else {
            return Err(format!("Tab `{tab_id}` đã đóng hoặc không còn gắn phiên AI hợp lệ."));
        };
        if binding.document_id != expected_doc_id {
            return Err(format!(
                "Phát hiện lệch Document ID trên tab `{tab_id}` (kỳ vọng `{expected_doc_id}`, thực tế `{}`).",
                binding.document_id
            ));
        }
        if binding.engine_kind != expected_engine {
            return Err(format!(
                "Phát hiện lệch AI Engine trên tab `{tab_id}` (kỳ vọng `{:?}`, thực tế `{:?}`).",
                expected_engine, binding.engine_kind
            ));
        }
        Ok(binding.clone())
    }

    /// Removes tab binding on tab close.
    pub fn unbind_tab(&self, tab_id: &str) {
        self.tab_bindings
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(tab_id);
        let mut active = self.active_tab_id.write().unwrap_or_else(|e| e.into_inner());
        if active.as_deref() == Some(tab_id) {
            *active = None;
        }
    }
}

impl Default for GearAiRouter {
    fn default() -> Self {
        Self::new()
    }
}
