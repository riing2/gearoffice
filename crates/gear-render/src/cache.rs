// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Bounded Memory-Budget Display List Cache (`gear-render` 1.0, §13).

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use gear_model_primitives::{DocumentId, RevisionId};

use crate::display_list::PageDisplayList;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DisplayListCacheKey {
    pub document_id: DocumentId,
    pub document_revision: RevisionId,
    pub page_index: usize,
    pub page_revision: u64,
    pub font_env_version: u64,
}

/// Bounded display list cache enforcing both entry count and estimated byte budget!
pub struct DisplayListCache {
    max_entries: usize,
    max_bytes: usize,
    current_bytes: usize,
    entries: HashMap<DisplayListCacheKey, Arc<PageDisplayList>>,
    order: VecDeque<DisplayListCacheKey>,
    hits: u64,
    misses: u64,
}

impl Default for DisplayListCache {
    fn default() -> Self {
        Self::new(32, 32 * 1024 * 1024) // 32 pages / 32 MiB ceiling
    }
}

impl DisplayListCache {
    pub fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            max_entries: max_entries.max(1),
            max_bytes: max_bytes.max(64 * 1024),
            current_bytes: 0,
            entries: HashMap::new(),
            order: VecDeque::new(),
            hits: 0,
            misses: 0,
        }
    }

    pub fn get(&mut self, key: &DisplayListCacheKey) -> Option<Arc<PageDisplayList>> {
        if let Some(hit) = self.entries.get(key).cloned() {
            self.hits += 1;
            Some(hit)
        } else {
            self.misses += 1;
            None
        }
    }

    pub fn insert(&mut self, key: DisplayListCacheKey, list: Arc<PageDisplayList>) {
        if let Some(prev) = self.entries.remove(&key) {
            self.current_bytes = self.current_bytes.saturating_sub(prev.estimated_bytes);
            self.order.retain(|k| k != &key);
        }
        while !self.entries.is_empty()
            && (self.entries.len() >= self.max_entries
                || self.current_bytes.saturating_add(list.estimated_bytes) > self.max_bytes)
        {
            if let Some(old_key) = self.order.pop_front() {
                if let Some(old) = self.entries.remove(&old_key) {
                    self.current_bytes = self.current_bytes.saturating_sub(old.estimated_bytes);
                }
            } else {
                break;
            }
        }
        self.current_bytes = self.current_bytes.saturating_add(list.estimated_bytes);
        self.entries.insert(key, list);
        self.order.push_back(key);
    }

    pub fn invalidate_document(&mut self, doc_id: DocumentId) {
        self.entries.retain(|k, v| {
            if k.document_id == doc_id {
                self.current_bytes = self.current_bytes.saturating_sub(v.estimated_bytes);
                false
            } else {
                true
            }
        });
        self.order.retain(|k| k.document_id != doc_id);
    }

    pub fn current_bytes(&self) -> usize {
        self.current_bytes
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn hit_rate(&self) -> f64 {
        let total = self.hits + self.misses;
        if total == 0 {
            0.0
        } else {
            (self.hits as f64) / (total as f64)
        }
    }
}
