// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearEngine 2.0 Adaptive Bounded Memory Manager (`GearMemoryBudget`).
//!
//! Enforces strict byte budgets across document resource caches (decoded images, page textures,
//! layout caches, search indexes) with active-document priority protection, LRU eviction under
//! memory pressure, and deterministic full reclamation when a document closes.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

/// Current memory pressure tier derived from tracked cache bytes vs configured budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MemoryPressure {
    /// Below 75% of budget: normal caching & controlled prefetch permitted.
    Normal,
    /// 75%–95% of budget: pause speculative prefetch, evict oldest inactive entries.
    Elevated,
    /// Above 95% of budget: aggressively evict inactive caches while protecting active document.
    Critical,
}

#[derive(Clone, Debug)]
struct ResourceEntry {
    doc_id: String,
    key: String,
    bytes: usize,
    last_touch: u64,
    pinned: bool,
}

/// Telemetry snapshot of [`GearMemoryBudget`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryBudgetStats {
    pub budget_bytes: usize,
    pub used_bytes: usize,
    pub peak_bytes: usize,
    pub entry_count: usize,
    pub eviction_count: usize,
    pub pressure: Option<MemoryPressure>,
}

/// Adaptive bounded memory manager protecting active documents and preventing RAM spikes.
pub struct GearMemoryBudget {
    budget_bytes: usize,
    used_bytes: usize,
    peak_bytes: usize,
    eviction_count: usize,
    active_document_id: Option<String>,
    entries: HashMap<(String, String), ResourceEntry>,
    clock: AtomicU64,
}

impl GearMemoryBudget {
    pub fn new(budget_bytes: usize) -> Self {
        Self {
            budget_bytes: budget_bytes.max(1024),
            used_bytes: 0,
            peak_bytes: 0,
            eviction_count: 0,
            active_document_id: None,
            entries: HashMap::new(),
            clock: AtomicU64::new(1),
        }
    }

    pub fn set_active_document(&mut self, doc_id: Option<String>) {
        self.active_document_id = doc_id;
    }

    pub fn pressure(&self) -> MemoryPressure {
        let ratio = (self.used_bytes as f64) / (self.budget_bytes as f64);
        if ratio >= 0.95 {
            MemoryPressure::Critical
        } else if ratio >= 0.75 {
            MemoryPressure::Elevated
        } else {
            MemoryPressure::Normal
        }
    }

    /// Returns `true` when controlled speculative prefetching is safe under current memory pressure.
    pub fn allows_prefetch(&self) -> bool {
        self.pressure() == MemoryPressure::Normal
    }

    /// Registers or updates a cached resource's byte cost, evicting least-recently-used unpinned
    /// entries (preferring inactive documents first!) whenever `used_bytes > budget_bytes`.
    /// Returns the list of `(doc_id, key)` entries that were evicted so callers drop their backing buffers.
    pub fn track_resource(
        &mut self,
        doc_id: impl Into<String>,
        key: impl Into<String>,
        bytes: usize,
        pinned: bool,
    ) -> Vec<(String, String)> {
        let d = doc_id.into();
        let k = key.into();
        let touch = self.clock.fetch_add(1, Ordering::Relaxed);
        let id = (d.clone(), k.clone());

        if let Some(prev) = self.entries.remove(&id) {
            self.used_bytes = self.used_bytes.saturating_sub(prev.bytes);
        }
        self.used_bytes = self.used_bytes.saturating_add(bytes);
        self.entries.insert(
            id,
            ResourceEntry {
                doc_id: d,
                key: k,
                bytes,
                last_touch: touch,
                pinned,
            },
        );
        self.peak_bytes = self.peak_bytes.max(self.used_bytes);
        self.evict_to_budget()
    }

    /// Marks an existing resource as recently used.
    pub fn touch(&mut self, doc_id: &str, key: &str) {
        if let Some(e) = self.entries.get_mut(&(doc_id.to_string(), key.to_string())) {
            e.last_touch = self.clock.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Deterministically releases all cached resources owned by `doc_id` when a document closes.
    pub fn reclaim_document(&mut self, doc_id: &str) -> usize {
        let keys: Vec<(String, String)> = self
            .entries
            .keys()
            .filter(|(d, _)| d == doc_id)
            .cloned()
            .collect();
        let mut freed = 0usize;
        for k in keys {
            if let Some(e) = self.entries.remove(&k) {
                freed = freed.saturating_add(e.bytes);
                self.used_bytes = self.used_bytes.saturating_sub(e.bytes);
            }
        }
        if self.active_document_id.as_deref() == Some(doc_id) {
            self.active_document_id = None;
        }
        freed
    }

    fn evict_to_budget(&mut self) -> Vec<(String, String)> {
        let mut evicted = Vec::new();
        while self.used_bytes > self.budget_bytes {
            // Prefer evicting unpinned entries from INACTIVE documents first, then oldest active unpinned.
            let candidate = self
                .entries
                .values()
                .filter(|e| !e.pinned)
                .min_by_key(|e| {
                    let is_active = self.active_document_id.as_deref() == Some(e.doc_id.as_str());
                    (is_active, e.last_touch)
                })
                .map(|e| (e.doc_id.clone(), e.key.clone()));

            let Some(victim_key) = candidate else {
                break;
            };
            if let Some(victim) = self.entries.remove(&victim_key) {
                self.used_bytes = self.used_bytes.saturating_sub(victim.bytes);
                self.eviction_count += 1;
                evicted.push(victim_key);
            }
        }
        evicted
    }

    pub fn stats(&self) -> MemoryBudgetStats {
        MemoryBudgetStats {
            budget_bytes: self.budget_bytes,
            used_bytes: self.used_bytes,
            peak_bytes: self.peak_bytes,
            entry_count: self.entries.len(),
            eviction_count: self.eviction_count,
            pressure: Some(self.pressure()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_budget_evicts_inactive_docs_before_active_and_reclaims_on_close() {
        let mut mem = GearMemoryBudget::new(10_000);
        mem.set_active_document(Some("active-doc".into()));

        assert!(mem.track_resource("bg-doc", "img1", 4_000, false).is_empty());
        assert!(mem.track_resource("active-doc", "page1", 4_000, false).is_empty());
        assert_eq!(mem.pressure(), MemoryPressure::Elevated);
        assert!(!mem.allows_prefetch());

        // Adding 4,000 more bytes exceeds 10,000 budget -> MUST evict `bg-doc/img1` first, keeping `active-doc/page1`!
        let evicted = mem.track_resource("active-doc", "page2", 4_000, false);
        assert_eq!(evicted, vec![("bg-doc".to_string(), "img1".to_string())]);
        assert_eq!(mem.stats().used_bytes, 8_000);

        // Closing active-doc reclaims 100% of its resources cleanly.
        let freed = mem.reclaim_document("active-doc");
        assert_eq!(freed, 8_000);
        assert_eq!(mem.stats().used_bytes, 0);
        assert_eq!(mem.stats().entry_count, 0);
    }
}
