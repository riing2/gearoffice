//! # GearAI Integrated UI Layer (`gear-ai-ui`)
//!
//! Pure-Rust UI state controllers, engine-specific Liquid Glass themes, segregated quick actions,
//! and tab-isolated chat/timeline view models consumed by GearOffice's GPUI shell (`ibis-office-shell`).
//!
//! Guarantees at the UI boundary:
//! - Writer tabs receive ONLY Writer theme (`#2563EB`), Writer quick actions, and Writer session feed.
//! - Spreadsheet tabs receive ONLY Spreadsheet theme (`#16834A`), Spreadsheet quick actions, and Spreadsheet session feed.
//! - Switching document tabs preserves each tab's isolated UI conversation without cross-bleeding.
//! - PDF tabs report `DisabledPdf` cleanly so manual PDF editing stays untouched.

use std::collections::HashMap;

use gear_ai_router::{ActiveSessionBinding, EngineKind, RouterDocumentKind};
use serde::{Deserialize, Serialize};

pub mod ids;
pub mod markdown;
pub mod store;
pub mod streaming;
pub mod timeline;

pub use ids::{DocumentId, MessageId, StepId, TurnId};
pub use markdown::{IncrementalMarkdownCache, MdBlock, MdInline, parse_inline_spans, parse_markdown_blocks};
pub use store::{ChatCitation, ChatEvent, ChatMessage, ChatRole, ChatStore, DocumentChatThread, TurnStatus};
pub use streaming::{FrameDeltaBatcher, StreamDeltaFilter};
pub use timeline::{
    AgentTimeline, TimelineStep, TimelineStepStatus, WriterProgressSnapshot, WriterProgressStage,
    WriterStageState,
};

/// Module-aware Liquid Glass color palette aligned with GearOffice Brand Identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct AiUiThemeSpec {
    pub engine: EngineKind,
    pub primary_hex: u32,
    pub accent_hex: u32,
    pub badge_label: &'static str,
    pub placeholder_vi: &'static str,
}

impl AiUiThemeSpec {
    pub fn for_engine(engine: EngineKind) -> Self {
        match engine {
            EngineKind::Writer => Self {
                engine,
                primary_hex: 0x2563EB,
                accent_hex: 0x60A5FA,
                badge_label: "Writer AI",
                placeholder_vi: "Yêu cầu soạn thảo, chỉnh sửa, định dạng hoặc rà soát văn bản…",
            },
            EngineKind::Spreadsheet => Self {
                engine,
                primary_hex: 0x16834A,
                accent_hex: 0x4ADE80,
                badge_label: "Spreadsheet AI",
                placeholder_vi: "Yêu cầu công thức, sao chép cột, thống kê, lọc trùng hoặc đối chiếu…",
            },
            EngineKind::PresentationLegacy | EngineKind::PresentationNative => Self {
                engine,
                primary_hex: 0xEA580C,
                accent_hex: 0xFB923C,
                badge_label: "Slide AI",
                placeholder_vi: "Yêu cầu chỉnh sửa nội dung hoặc bố cục slide…",
            },
            EngineKind::DisabledPdf => Self {
                engine,
                primary_hex: 0x64748B,
                accent_hex: 0x94A3B8,
                badge_label: "PDF Thủ công",
                placeholder_vi: "Trình chỉnh sửa PDF đang chạy ở chế độ chỉnh sửa thủ công chuyên sâu.",
            },
            EngineKind::PdfOptIn => Self {
                engine,
                primary_hex: 0xDC2626,
                accent_hex: 0xF87171,
                badge_label: "PDF AI (Phạm vi cấp quyền)",
                placeholder_vi: "Tóm tắt trang đã chọn, tìm kiếm hoặc thêm ghi chú PDF…",
            },
        }
    }
}

/// Strictly domain-segregated quick action chip shown in the GearOffice AI panel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AiQuickActionChip {
    pub id: &'static str,
    pub label_vi: &'static str,
    pub prompt_vi: &'static str,
    pub engine: EngineKind,
}

/// Returns ONLY quick-action chips belonging to `engine` (zero cross-domain leakage!).
pub fn quick_actions_for_engine(engine: EngineKind) -> Vec<AiQuickActionChip> {
    match engine {
        EngineKind::Writer => vec![
            AiQuickActionChip {
                id: "writer_review",
                label_vi: "Rà soát văn bản",
                prompt_vi: "Rà soát toàn bộ văn bản: lỗi chính tả, khoảng trắng, bố cục, lặp đoạn và thể thức.",
                engine,
            },
            AiQuickActionChip {
                id: "writer_format_admin",
                label_vi: "Chuẩn hóa thể thức",
                prompt_vi: "Kiểm tra và chuẩn hóa thể thức trình bày, font chữ và căn lề của văn bản.",
                engine,
            },
            AiQuickActionChip {
                id: "writer_summarize",
                label_vi: "Tóm tắt nội dung",
                prompt_vi: "Tóm tắt các ý chính của văn bản hiện tại ngắn gọn, súc tích.",
                engine,
            },
        ],
        EngineKind::Spreadsheet => vec![
            AiQuickActionChip {
                id: "sheet_profile",
                label_vi: "Phân tích bảng",
                prompt_vi: "Phân tích cấu trúc toàn bộ bảng tính, số dòng, kiểu dữ liệu và các bất thường.",
                engine,
            },
            AiQuickActionChip {
                id: "sheet_audit_formulas",
                label_vi: "Kiểm tra công thức",
                prompt_vi: "Kiểm tra toàn bộ công thức trên workbook và liệt kê các ô bị lỗi (#REF!, #DIV/0!, #VALUE!, #NAME?).",
                engine,
            },
            AiQuickActionChip {
                id: "sheet_dedup_check",
                label_vi: "Tìm bản ghi trùng",
                prompt_vi: "Tìm các bản ghi bị trùng lặp trên sheet đang mở và thống kê số lượng.",
                engine,
            },
        ],
        EngineKind::PresentationLegacy | EngineKind::PresentationNative => vec![AiQuickActionChip {
            id: "slide_outline",
            label_vi: "Tóm tắt slide",
            prompt_vi: "Tóm tắt nội dung chính của bài thuyết trình hiện tại.",
            engine,
        }],
        EngineKind::PdfOptIn => vec![AiQuickActionChip {
            id: "pdf_summarize_pages",
            label_vi: "Tóm tắt trang đã chọn",
            prompt_vi: "Tóm tắt nội dung các trang PDF trong phạm vi được cấp quyền.",
            engine,
        }],
        EngineKind::DisabledPdf => Vec::new(),
    }
}

/// One UI message bubble stored inside an isolated per-tab session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiUiMessage {
    pub is_user: bool,
    pub text: String,
    pub steps_count: usize,
    pub elapsed_ms: u64,
    pub failed: bool,
}

/// Isolated UI session owned by exactly one `(tab_id, document_id, engine_kind)`.
#[derive(Clone, Debug, Serialize)]
pub struct AiUiTabSession {
    pub binding: ActiveSessionBinding,
    pub theme: AiUiThemeSpec,
    pub messages: Vec<AiUiMessage>,
    pub draft_input: String,
}

impl AiUiTabSession {
    pub fn new(binding: ActiveSessionBinding) -> Self {
        let theme = AiUiThemeSpec::for_engine(binding.engine_kind);
        Self {
            binding,
            theme,
            messages: Vec::new(),
            draft_input: String::new(),
        }
    }
}

/// Manages strictly isolated UI sessions across all open GearOffice document tabs.
#[derive(Clone, Debug, Default)]
pub struct AiUiSessionStore {
    sessions: HashMap<String, AiUiTabSession>,
    active_tab_id: Option<String>,
}

impl AiUiSessionStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Switches or opens a document tab session, preserving all other tabs' isolated feeds.
    pub fn activate_tab(
        &mut self,
        tab_id: impl Into<String>,
        document_id: impl Into<String>,
        revision: impl Into<String>,
        kind: RouterDocumentKind,
    ) -> &AiUiTabSession {
        let tid = tab_id.into();
        let did = document_id.into();
        let rev = revision.into();
        let engine = EngineKind::from_router_kind(kind);

        let needs_reset = self.sessions.get(&tid).is_some_and(|s| {
            s.binding.document_id != did || s.binding.engine_kind != engine
        });
        if needs_reset {
            self.sessions.remove(&tid);
        }

        self.sessions
            .entry(tid.clone())
            .and_modify(|s| s.binding.document_revision = rev.clone())
            .or_insert_with(|| {
                AiUiTabSession::new(ActiveSessionBinding {
                    tab_id: tid.clone(),
                    document_id: did,
                    document_revision: rev,
                    engine_kind: engine,
                })
            });
        self.active_tab_id = Some(tid.clone());
        self.sessions.get(&tid).expect("session inserted")
    }

    pub fn active_session(&self) -> Option<&AiUiTabSession> {
        let id = self.active_tab_id.as_deref()?;
        self.sessions.get(id)
    }

    /// Appends a message ONLY if `tab_id` still matches `(expected_doc_id, expected_engine)`.
    pub fn push_message_verified(
        &mut self,
        tab_id: &str,
        expected_doc_id: &str,
        expected_engine: EngineKind,
        msg: AiUiMessage,
    ) -> Result<(), String> {
        let Some(sess) = self.sessions.get_mut(tab_id) else {
            return Err(format!("Tab `{tab_id}` không tồn tại."));
        };
        if sess.binding.document_id != expected_doc_id || sess.binding.engine_kind != expected_engine {
            return Err(format!(
                "Từ chối ghi tin nhắn chéo tab/engine trên `{tab_id}` (doc `{}` vs `{expected_doc_id}`).",
                sess.binding.document_id
            ));
        }
        sess.messages.push(msg);
        Ok(())
    }

    pub fn close_tab(&mut self, tab_id: &str) {
        self.sessions.remove(tab_id);
        if self.active_tab_id.as_deref() == Some(tab_id) {
            self.active_tab_id = None;
        }
    }
}
