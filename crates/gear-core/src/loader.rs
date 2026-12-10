// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearEngine 2.0 Progressive Document Loading State Machine (`gear_core::loader`).
//!
//! Tracks real, non-fabricated loading stages (`Opening -> StructureReady -> FirstContentReady ->
//! InteractiveReady -> PartiallyLoaded / Calculating -> FullyReady | Cancelled | Failed`)
//! with cooperative cancellation and revision guards.

use std::sync::{Arc, RwLock};
use std::time::Instant;

use crate::scheduler::CancellationToken;

/// Explicit 9-state progressive loading lifecycle (Section 7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentLoadStage {
    Opening,
    StructureReady,
    FirstContentReady,
    InteractiveReady,
    PartiallyLoaded,
    Calculating,
    FullyReady,
    Cancelled,
    Failed(String),
}

impl DocumentLoadStage {
    pub fn can_interact(&self) -> bool {
        matches!(
            self,
            Self::InteractiveReady | Self::PartiallyLoaded | Self::Calculating | Self::FullyReady
        )
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::FullyReady | Self::Cancelled | Self::Failed(_))
    }

    pub fn label_vi(&self) -> &'static str {
        match self {
            Self::Opening => "Đang nhận diện định dạng tài liệu…",
            Self::StructureReady => "Đã đọc cấu trúc tài liệu",
            Self::FirstContentReady => "Đã nạp nội dung hiển thị đầu tiên",
            Self::InteractiveReady => "Sẵn sàng tương tác",
            Self::PartiallyLoaded => "Đang tiếp tục nạp các phần còn lại ở nền…",
            Self::Calculating => "Đang tính toán công thức…",
            Self::FullyReady => "Tài liệu đã sẵn sàng hoàn toàn",
            Self::Cancelled => "Đã hủy mở tài liệu",
            Self::Failed(_) => "Không thể mở tài liệu",
        }
    }
}

/// Real work-grounded progress snapshot (never fabricates fake percentages!).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadProgressSnapshot {
    pub stage: DocumentLoadStage,
    pub detail_vi: String,
    pub completed_units: usize,
    pub total_units: Option<usize>,
    pub elapsed_ms: u64,
    pub can_interact: bool,
    pub can_edit_active_region: bool,
    pub cancellable: bool,
}

/// Shared handle allowing UI to observe progressive load state or cancel cleanly.
#[derive(Clone)]
pub struct ProgressiveLoadHandle {
    started: Instant,
    cancel: CancellationToken,
    snapshot: Arc<RwLock<LoadProgressSnapshot>>,
}

impl ProgressiveLoadHandle {
    pub fn new() -> Self {
        let cancel = CancellationToken::new();
        let initial = LoadProgressSnapshot {
            stage: DocumentLoadStage::Opening,
            detail_vi: DocumentLoadStage::Opening.label_vi().to_string(),
            completed_units: 0,
            total_units: None,
            elapsed_ms: 0,
            can_interact: false,
            can_edit_active_region: false,
            cancellable: true,
        };
        Self {
            started: Instant::now(),
            cancel,
            snapshot: Arc::new(RwLock::new(initial)),
        }
    }

    pub fn cancellation_token(&self) -> CancellationToken {
        self.cancel.clone()
    }

    pub fn cancel(&self) {
        self.cancel.cancel();
        self.update(DocumentLoadStage::Cancelled, "Người dùng đã hủy quá trình mở tài liệu.", 0, None, false);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    pub fn update(
        &self,
        stage: DocumentLoadStage,
        detail_vi: impl Into<String>,
        completed_units: usize,
        total_units: Option<usize>,
        can_edit_active_region: bool,
    ) {
        let can_interact = stage.can_interact();
        let cancellable = !stage.is_terminal();
        let elapsed_ms = self.started.elapsed().as_millis() as u64;
        if let Ok(mut guard) = self.snapshot.write() {
            *guard = LoadProgressSnapshot {
                stage,
                detail_vi: detail_vi.into(),
                completed_units,
                total_units,
                elapsed_ms,
                can_interact,
                can_edit_active_region,
                cancellable,
            };
        }
    }

    pub fn snapshot(&self) -> LoadProgressSnapshot {
        self.snapshot
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

impl Default for ProgressiveLoadHandle {
    fn default() -> Self {
        Self::new()
    }
}
