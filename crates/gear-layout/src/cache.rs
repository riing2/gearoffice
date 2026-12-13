// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Bounded Hot/Warm/Cold Page Layout Cache (`gear-layout` 1.0, §32).

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use gear_model_primitives::{DocumentId, RevisionId};

use crate::pagination::PageSnapshot;

#[derive(Clone, Copy, Debug)]
pub struct PageCacheLimits {
    pub max_hot_pages: usize,
}

impl Default for PageCacheLimits {
    fn default() -> Self {
        Self { max_hot_pages: 16 }
    }
}

/// Bounded revision-aware cache for visible (hot) and nearby (warm) pages.
pub struct PageLayoutCache {
    limits: PageCacheLimits,
    document_id: Option<DocumentId>,
    revision: RevisionId,
    hot_pages: HashMap<usize, Arc<PageSnapshot>>,
    lru_order: VecDeque<usize>,
    hits: u64,
    misses: u64,
}

impl Default for PageLayoutCache {
    fn default() -> Self {
        Self::new(PageCacheLimits::default())
    }
}

impl PageLayoutCache {
    pub fn new(limits: PageCacheLimits) -> Self {
        Self {
            limits,
            document_id: None,
            revision: RevisionId(0),
            hot_pages: HashMap::new(),
            lru_order: VecDeque::new(),
            hits: 0,
            misses: 0,
        }
    }

    pub fn sync_revision(&mut self, doc_id: DocumentId, rev: RevisionId) {
        if self.document_id != Some(doc_id) || self.revision != rev {
            self.hot_pages.clear();
            self.lru_order.clear();
            self.document_id = Some(doc_id);
            self.revision = rev;
        }
    }

    pub fn get(&mut self, page_index: usize) -> Option<Arc<PageSnapshot>> {
        if let Some(p) = self.hot_pages.get(&page_index).cloned() {
            self.hits += 1;
            Some(p)
        } else {
            self.misses += 1;
            None
        }
    }

    pub fn insert(&mut self, page_index: usize, page: Arc<PageSnapshot>) {
        if !self.hot_pages.contains_key(&page_index) {
            while self.hot_pages.len() >= self.limits.max_hot_pages.max(1) {
                if let Some(evict) = self.lru_order.pop_front() {
                    self.hot_pages.remove(&evict);
                } else {
                    break;
                }
            }
            self.lru_order.push_back(page_index);
        }
        self.hot_pages.insert(page_index, page);
    }

    pub fn invalidate_from_page(&mut self, start_page_index: usize) -> usize {
        let before = self.hot_pages.len();
        self.hot_pages.retain(|&idx, _| idx < start_page_index);
        self.lru_order.retain(|&idx| idx < start_page_index);
        before.saturating_sub(self.hot_pages.len())
    }

    pub fn hit_rate(&self) -> f64 {
        let total = self.hits + self.misses;
        if total == 0 {
            0.0
        } else {
            (self.hits as f64) / (total as f64)
        }
    }

    pub fn len(&self) -> usize {
        self.hot_pages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.hot_pages.is_empty()
    }
}
