// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearOffice performance budgets, bounded LRU cache primitive, and rolling frame-pacing telemetry.
//!
//! Zero external dependencies, zero background threads, zero idle timers, zero per-frame allocations.

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;

/// Target performance budgets for GearOffice desktop builds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PerformanceBudget {
    /// Target warm startup to first rendered frame (ms).
    pub warm_startup_ms: f64,
    /// Target cold startup to first rendered frame on NVMe SSD (ms).
    pub cold_startup_ms: f64,
    /// Target Home Screen working-set RAM ceiling (MB).
    pub home_ram_mb: f64,
    /// Target idle CPU percentage over a 10-second window (%).
    pub idle_cpu_percent: f64,
    /// Target frame time at 60 FPS (ms).
    pub frame_budget_60fps_ms: f64,
    /// Maximum cached PDF page scenes in memory.
    pub max_pdf_cached_scenes: usize,
    /// Maximum cached PDF GPU images in memory.
    pub max_pdf_cached_images: usize,
}

impl Default for PerformanceBudget {
    fn default() -> Self {
        Self {
            warm_startup_ms: 300.0,
            cold_startup_ms: 800.0,
            home_ram_mb: 160.0,
            idle_cpu_percent: 0.5,
            frame_budget_60fps_ms: 16.67,
            max_pdf_cached_scenes: 12,
            max_pdf_cached_images: 48,
        }
    }
}

/// Bounded LRU cache with hit/miss/eviction counters for document pages, textures, and layout tiles.
#[derive(Debug)]
pub struct BoundedLruCache<K, V> {
    capacity: usize,
    map: HashMap<K, V>,
    order: VecDeque<K>,
    hits: u64,
    misses: u64,
    evictions: u64,
}

impl<K: Eq + Hash + Clone, V> BoundedLruCache<K, V> {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            capacity: cap,
            map: HashMap::with_capacity(cap),
            order: VecDeque::with_capacity(cap),
            hits: 0,
            misses: 0,
            evictions: 0,
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn hits(&self) -> u64 {
        self.hits
    }

    pub fn misses(&self) -> u64 {
        self.misses
    }

    pub fn evictions(&self) -> u64 {
        self.evictions
    }

    pub fn get(&mut self, key: &K) -> Option<&V> {
        if self.map.contains_key(key) {
            self.hits += 1;
            self.touch(key);
            self.map.get(key)
        } else {
            self.misses += 1;
            None
        }
    }

    /// Inserts `(key, value)` and returns the evicted `(K, V)` if capacity was exceeded.
    pub fn insert(&mut self, key: K, value: V) -> Option<(K, V)> {
        if self.map.contains_key(&key) {
            self.touch(&key);
            self.map.insert(key, value);
            return None;
        }
        let evicted = if self.map.len() >= self.capacity {
            self.evict_oldest()
        } else {
            None
        };
        self.order.push_back(key.clone());
        self.map.insert(key, value);
        evicted
    }

    pub fn remove(&mut self, key: &K) -> Option<V> {
        let removed = self.map.remove(key);
        if removed.is_some() {
            if let Some(pos) = self.order.iter().position(|k| k == key) {
                self.order.remove(pos);
            }
        }
        removed
    }

    pub fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
    }

    fn touch(&mut self, key: &K) {
        if self.order.back() == Some(key) {
            return;
        }
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            if let Some(k) = self.order.remove(pos) {
                self.order.push_back(k);
            }
        }
    }

    fn evict_oldest(&mut self) -> Option<(K, V)> {
        while let Some(oldest) = self.order.pop_front() {
            if let Some(val) = self.map.remove(&oldest) {
                self.evictions += 1;
                return Some((oldest, val));
            }
        }
        None
    }
}

/// Rolling fixed-window frame pacing tracker (zero heap allocation after init, zero timers).
#[derive(Debug)]
pub struct FramePacingTracker {
    samples_ms: [f32; 64],
    count: usize,
    cursor: usize,
}

impl Default for FramePacingTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl FramePacingTracker {
    pub const fn new() -> Self {
        Self {
            samples_ms: [0.0; 64],
            count: 0,
            cursor: 0,
        }
    }

    pub fn record_ms(&mut self, frame_ms: f32) {
        self.samples_ms[self.cursor] = frame_ms.max(0.0);
        self.cursor = (self.cursor + 1) % self.samples_ms.len();
        if self.count < self.samples_ms.len() {
            self.count += 1;
        }
    }

    pub fn p95_ms(&self) -> f32 {
        if self.count == 0 {
            return 0.0;
        }
        let mut sorted = [0.0f32; 64];
        sorted[..self.count].copy_from_slice(&self.samples_ms[..self.count]);
        sorted[..self.count].sort_by(|a, b| a.total_cmp(b));
        let idx = ((self.count as f32 * 0.95).ceil() as usize).saturating_sub(1).min(self.count - 1);
        sorted[idx]
    }

    /// Returns `true` when rolling P95 frame time exceeds 20 ms (< 50 FPS), signaling
    /// adaptive visual quality downgrade on constrained GPUs.
    pub fn should_throttle_effects(&self) -> bool {
        self.count >= 8 && self.p95_ms() > 20.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_lru_cache_evicts_least_recently_used_and_tracks_metrics() {
        let mut cache = BoundedLruCache::new(3);
        assert_eq!(cache.insert(1, "p1"), None);
        assert_eq!(cache.insert(2, "p2"), None);
        assert_eq!(cache.insert(3, "p3"), None);
        assert_eq!(cache.get(&1), Some(&"p1"));
        assert_eq!(cache.get(&99), None);
        assert_eq!(cache.insert(4, "p4"), Some((2, "p2")));
        assert_eq!(cache.len(), 3);
        assert_eq!(cache.hits(), 1);
        assert_eq!(cache.misses(), 1);
        assert_eq!(cache.evictions(), 1);
    }

    #[test]
    fn frame_pacing_tracker_computes_p95_and_throttle_threshold() {
        let mut tracker = FramePacingTracker::new();
        for _ in 0..10 {
            tracker.record_ms(8.0);
        }
        assert!(!tracker.should_throttle_effects());
        for _ in 0..10 {
            tracker.record_ms(28.0);
        }
        assert!(tracker.p95_ms() >= 28.0);
        assert!(tracker.should_throttle_effects());
    }
}
