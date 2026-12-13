// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Global Subsystem Memory Budgets & Priority Cold-Cache Eviction (`GearBoost` 3.0, §3).
//!
//! Covers all 10 core subsystems: DocumentModels, XmlZipBuffers, SharedStrings, FormulaGraphs,
//! FontCaches, LayoutSnapshots, ImageCache, GlyphAtlas, GpuTextures, and UndoHistory.
//!
//! NON-NEGOTIABLE RULE (§3): NEVER evict `UndoHistory` or unsaved edits to free RAM!

use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MemoryPoolKind {
    DocumentModels,
    XmlZipBuffers,
    SharedStrings,
    FormulaGraphs,
    FontCaches,
    LayoutSnapshots,
    ImageCache,
    GlyphAtlas,
    GpuTextures,
    UndoHistory,
}

#[derive(Clone, Copy, Debug)]
pub struct PoolBudget {
    pub cap_bytes: usize,
    pub used_bytes: usize,
    /// Higher eviction priority = evicted FIRST under memory pressure. `None` = NEVER evict!
    pub eviction_priority: Option<u8>,
}

pub struct GlobalMemoryArchitecture {
    pools: HashMap<MemoryPoolKind, PoolBudget>,
}

impl Default for GlobalMemoryArchitecture {
    fn default() -> Self {
        Self::with_desktop_defaults()
    }
}

impl GlobalMemoryArchitecture {
    pub fn with_desktop_defaults() -> Self {
        use MemoryPoolKind::*;
        let mut pools = HashMap::new();
        let specs = [
            (DocumentModels, 256 * 1024 * 1024, None),
            (UndoHistory, 64 * 1024 * 1024, None), // NEVER trade unsaved edits/undo for RAM!
            (FormulaGraphs, 128 * 1024 * 1024, Some(10)),
            (SharedStrings, 128 * 1024 * 1024, Some(20)),
            (FontCaches, 48 * 1024 * 1024, Some(30)),
            (GlyphAtlas, 32 * 1024 * 1024, Some(40)),
            (LayoutSnapshots, 48 * 1024 * 1024, Some(60)),
            (GpuTextures, 96 * 1024 * 1024, Some(70)),
            (ImageCache, 96 * 1024 * 1024, Some(80)),
            (XmlZipBuffers, 32 * 1024 * 1024, Some(90)),
        ];
        for (kind, cap, prio) in specs {
            pools.insert(
                kind,
                PoolBudget {
                    cap_bytes: cap,
                    used_bytes: 0,
                    eviction_priority: prio,
                },
            );
        }
        Self { pools }
    }

    pub fn record_usage(&mut self, kind: MemoryPoolKind, used_bytes: usize) {
        if let Some(p) = self.pools.get_mut(&kind) {
            p.used_bytes = used_bytes;
        }
    }

    pub fn total_used_bytes(&self) -> usize {
        self.pools.values().map(|p| p.used_bytes).sum()
    }

    /// Returns evictable cold pools ordered from highest eviction priority to lowest.
    /// Guaranteed NEVER to include `DocumentModels` or `UndoHistory`!
    pub fn eviction_candidates(&self) -> Vec<MemoryPoolKind> {
        let mut list: Vec<(u8, MemoryPoolKind)> = self
            .pools
            .iter()
            .filter_map(|(&kind, b)| {
                let prio = b.eviction_priority?;
                (b.used_bytes > 0).then_some((prio, kind))
            })
            .collect();
        list.sort_by(|a, b| b.0.cmp(&a.0));
        list.into_iter().map(|(_, k)| k).collect()
    }

    pub fn pool(&self, kind: MemoryPoolKind) -> Option<PoolBudget> {
        self.pools.get(&kind).copied()
    }
}
