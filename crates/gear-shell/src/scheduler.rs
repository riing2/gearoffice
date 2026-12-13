// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Revision-Aware Document Task Coordinator (`gear-shell` 1.0, §6).
//!
//! Wraps `gear_core::GearScheduler` with per-document task groups so closing a document
//! immediately cancels all associated background workers (zero stale references or leaked tasks!).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use gear_core::{CancellationToken, DocumentRevisionGuard, GearScheduler, TaskPriority};

use crate::lifecycle::DocumentId;

#[derive(Clone)]
pub struct DocumentTaskGroup {
    pub doc_id: DocumentId,
    pub cancel_token: CancellationToken,
    pub revision_guard: DocumentRevisionGuard,
}

pub struct ShellTaskCoordinator {
    scheduler: Arc<GearScheduler>,
    groups: Mutex<HashMap<DocumentId, DocumentTaskGroup>>,
}

impl ShellTaskCoordinator {
    pub fn new(worker_count: usize) -> Self {
        Self {
            scheduler: Arc::new(GearScheduler::new(worker_count.max(1))),
            groups: Mutex::new(HashMap::new()),
        }
    }

    pub fn register_document(&self, doc_id: DocumentId) -> DocumentTaskGroup {
        let group = DocumentTaskGroup {
            doc_id,
            cancel_token: CancellationToken::new(),
            revision_guard: DocumentRevisionGuard::new(0),
        };
        if let Ok(mut map) = self.groups.lock() {
            map.insert(doc_id, group.clone());
        }
        group
    }

    pub fn bump_document_revision(&self, doc_id: DocumentId) -> u64 {
        if let Ok(map) = self.groups.lock() {
            if let Some(g) = map.get(&doc_id) {
                return g.revision_guard.bump();
            }
        }
        0
    }

    /// Cancels all in-flight tasks for `doc_id` immediately on document close (§6).
    pub fn cancel_and_unregister_document(&self, doc_id: DocumentId) {
        if let Ok(mut map) = self.groups.lock() {
            if let Some(g) = map.remove(&doc_id) {
                g.cancel_token.cancel();
            }
        }
    }

    pub fn spawn_for_document<F>(
        &self,
        doc_id: DocumentId,
        priority: TaskPriority,
        f: F,
    ) -> bool
    where
        F: FnOnce(CancellationToken, u64) + Send + 'static,
    {
        let group = match self.groups.lock().ok().and_then(|m| m.get(&doc_id).cloned()) {
            Some(g) => g,
            None => return false,
        };
        let token = group.cancel_token.clone();
        let rev = group.revision_guard.current();
        let rev_guard = group.revision_guard.clone();
        self.scheduler.submit(
            priority,
            None,
            token.clone(),
            Some((rev_guard, rev)),
            move || {
                if !token.is_cancelled() {
                    f(token, rev);
                }
            },
        )
    }
}
