// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearEngine 2.0 Priority Task Scheduler (`GearScheduler`).
//!
//! Provides a bounded, event-driven worker pool (zero busy-waiting, zero thread-per-document leaks)
//! with strict 5-level priority queues (`P0..P4`), cooperative cancellation, revision-aware task
//! guards, and task deduplication.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering as AtomicOrd};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

/// 5-tier task priority matching GearEngine 2.0 scheduling policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum TaskPriority {
    /// Keyboard/mouse input, cursor, selection, visible viewport updates.
    P0Interactive = 0,
    /// Active page, active worksheet, active slide/PDF rendering.
    P1ActiveDocument = 1,
    /// User-triggered search, filter, sort, batch edit, save.
    P2UserProcessing = 2,
    /// Controlled nearby page/sheet/thumbnail prefetch.
    P3Predictive = 3,
    /// Indexing, cache maintenance, font discovery, cleanup.
    P4Maintenance = 4,
}

/// Cooperative cancellation handle shared across UI and worker threads.
#[derive(Clone, Debug, Default)]
pub struct CancellationToken(Arc<AtomicBool>);

impl CancellationToken {
    pub fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }

    pub fn cancel(&self) {
        self.0.store(true, AtomicOrd::Release);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(AtomicOrd::Acquire)
    }
}

/// Monotonic document revision counter preventing stale worker outputs from mutating newer state.
#[derive(Clone, Debug, Default)]
pub struct DocumentRevisionGuard(Arc<AtomicU64>);

impl DocumentRevisionGuard {
    pub fn new(initial: u64) -> Self {
        Self(Arc::new(AtomicU64::new(initial)))
    }

    pub fn current(&self) -> u64 {
        self.0.load(AtomicOrd::Acquire)
    }

    pub fn bump(&self) -> u64 {
        self.0.fetch_add(1, AtomicOrd::AcqRel) + 1
    }

    pub fn is_current(&self, expected: u64) -> bool {
        self.current() == expected
    }
}

struct QueuedTask {
    priority: TaskPriority,
    seq: u64,
    dedup_key: Option<String>,
    cancel: CancellationToken,
    revision_guard: Option<(DocumentRevisionGuard, u64)>,
    work: Box<dyn FnOnce() + Send + 'static>,
}

impl PartialEq for QueuedTask {
    fn eq(&self, other: &Self) -> bool {
        self.priority == other.priority && self.seq == other.seq
    }
}
impl Eq for QueuedTask {}

impl PartialOrd for QueuedTask {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

// BinaryHeap is a max-heap: lower `TaskPriority` discriminant (P0 < P4) and lower `seq` (FIFO) win.
impl Ord for QueuedTask {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .priority
            .cmp(&self.priority)
            .then_with(|| other.seq.cmp(&self.seq))
    }
}

struct QueueState {
    heap: BinaryHeap<QueuedTask>,
    dedup_keys: HashSet<String>,
    shutdown: bool,
    paused: bool,
}

/// Live telemetry snapshot of [`GearScheduler`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SchedulerMetrics {
    pub worker_count: usize,
    pub submitted: usize,
    pub completed: usize,
    pub cancelled: usize,
    pub stale_dropped: usize,
    pub deduplicated: usize,
    pub pending: usize,
}

/// Bounded, priority-ordered, zero-busy-wait background scheduler for GearEngine 2.0.
pub struct GearScheduler {
    state: Arc<(Mutex<QueueState>, Condvar)>,
    workers: Vec<JoinHandle<()>>,
    seq: AtomicU64,
    submitted: Arc<AtomicUsize>,
    completed: Arc<AtomicUsize>,
    cancelled: Arc<AtomicUsize>,
    stale_dropped: Arc<AtomicUsize>,
    deduplicated: Arc<AtomicUsize>,
}

impl GearScheduler {
    /// Creates a bounded worker pool leaving ample CPU headroom for the GPUI Main Thread.
    pub fn new(worker_count: usize) -> Self {
        let count = worker_count.clamp(1, 8);
        let state = Arc::new((
            Mutex::new(QueueState {
                heap: BinaryHeap::new(),
                dedup_keys: HashSet::new(),
                shutdown: false,
                paused: false,
            }),
            Condvar::new(),
        ));
        let submitted = Arc::new(AtomicUsize::new(0));
        let completed = Arc::new(AtomicUsize::new(0));
        let cancelled = Arc::new(AtomicUsize::new(0));
        let stale_dropped = Arc::new(AtomicUsize::new(0));
        let deduplicated = Arc::new(AtomicUsize::new(0));

        let mut workers = Vec::with_capacity(count);
        for idx in 0..count {
            let st = Arc::clone(&state);
            let done_cnt = Arc::clone(&completed);
            let cancel_cnt = Arc::clone(&cancelled);
            let stale_cnt = Arc::clone(&stale_dropped);
            let handle = thread::Builder::new()
                .name(format!("gear-worker-{idx}"))
                .spawn(move || loop {
                    let task = {
                        let (lock, cv) = &*st;
                        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                        while (guard.heap.is_empty() || guard.paused) && !guard.shutdown {
                            guard = cv.wait(guard).unwrap_or_else(|e| e.into_inner());
                        }
                        if guard.shutdown && guard.heap.is_empty() {
                            return;
                        }
                        let Some(t) = guard.heap.pop() else {
                            continue;
                        };
                        if let Some(ref key) = t.dedup_key {
                            guard.dedup_keys.remove(key);
                        }
                        t
                    };

                    if task.cancel.is_cancelled() {
                        cancel_cnt.fetch_add(1, AtomicOrd::Relaxed);
                        continue;
                    }
                    if let Some((ref rev, expected)) = task.revision_guard
                        && !rev.is_current(expected)
                    {
                        stale_cnt.fetch_add(1, AtomicOrd::Relaxed);
                        continue;
                    }

                    (task.work)();
                    done_cnt.fetch_add(1, AtomicOrd::Relaxed);
                })
                .expect("spawn gear-worker thread");
            workers.push(handle);
        }

        Self {
            state,
            workers,
            seq: AtomicU64::new(1),
            submitted,
            completed,
            cancelled,
            stale_dropped,
            deduplicated,
        }
    }

    /// Recommended production worker count (`min(cpus / 2, 4).max(2)` to protect UI responsiveness).
    pub fn default_bounded() -> Self {
        let cpus = thread::available_parallelism().map_or(4, |n| n.get());
        Self::new((cpus / 2).clamp(2, 4))
    }

    /// Pauses or resumes dequeuing (useful for deterministic priority ordering tests or memory pressure).
    pub fn set_paused(&self, paused: bool) {
        let (lock, cv) = &*self.state;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        guard.paused = paused;
        if !paused {
            cv.notify_all();
        }
    }

    /// Enqueues a prioritized task. Returns `false` if deduplicated by `dedup_key` or shutting down.
    pub fn submit(
        &self,
        priority: TaskPriority,
        dedup_key: Option<String>,
        cancel: CancellationToken,
        revision_guard: Option<(DocumentRevisionGuard, u64)>,
        work: impl FnOnce() + Send + 'static,
    ) -> bool {
        let (lock, cv) = &*self.state;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        if guard.shutdown {
            return false;
        }
        if let Some(ref key) = dedup_key {
            if !guard.dedup_keys.insert(key.clone()) {
                self.deduplicated.fetch_add(1, AtomicOrd::Relaxed);
                return false;
            }
        }
        let seq = self.seq.fetch_add(1, AtomicOrd::Relaxed);
        guard.heap.push(QueuedTask {
            priority,
            seq,
            dedup_key,
            cancel,
            revision_guard,
            work: Box::new(work),
        });
        self.submitted.fetch_add(1, AtomicOrd::Relaxed);
        cv.notify_one();
        true
    }

    pub fn metrics(&self) -> SchedulerMetrics {
        let (lock, _) = &*self.state;
        let pending = lock.lock().unwrap_or_else(|e| e.into_inner()).heap.len();
        SchedulerMetrics {
            worker_count: self.workers.len(),
            submitted: self.submitted.load(AtomicOrd::Relaxed),
            completed: self.completed.load(AtomicOrd::Relaxed),
            cancelled: self.cancelled.load(AtomicOrd::Relaxed),
            stale_dropped: self.stale_dropped.load(AtomicOrd::Relaxed),
            deduplicated: self.deduplicated.load(AtomicOrd::Relaxed),
            pending,
        }
    }
}

impl Drop for GearScheduler {
    fn drop(&mut self) {
        {
            let (lock, cv) = &*self.state;
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            guard.shutdown = true;
            guard.paused = false;
            cv.notify_all();
        }
        for handle in self.workers.drain(..) {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn scheduler_enforces_priority_cancellation_revision_and_dedup() {
        let sched = GearScheduler::new(1);
        sched.set_paused(true);

        let order = Arc::new(Mutex::new(Vec::new()));
        let rev = DocumentRevisionGuard::new(1);
        let cancelled_tok = CancellationToken::new();
        cancelled_tok.cancel();

        // Enqueue P4 first, then P0, plus a cancelled task, a stale-revision task, and a duplicate key.
        let o1 = Arc::clone(&order);
        assert!(sched.submit(
            TaskPriority::P4Maintenance,
            Some("index-doc1".into()),
            CancellationToken::new(),
            None,
            move || o1.lock().unwrap().push("P4"),
        ));
        // Duplicate key must be coalesced
        assert!(!sched.submit(
            TaskPriority::P4Maintenance,
            Some("index-doc1".into()),
            CancellationToken::new(),
            None,
            || {},
        ));
        // Cancelled task must be skipped
        let o_cancel = Arc::clone(&order);
        assert!(sched.submit(
            TaskPriority::P1ActiveDocument,
            None,
            cancelled_tok,
            None,
            move || o_cancel.lock().unwrap().push("CANCELLED"),
        ));
        // Stale revision task (captured rev 1, then bumped to 2) must be dropped!
        let o_stale = Arc::clone(&order);
        assert!(sched.submit(
            TaskPriority::P1ActiveDocument,
            None,
            CancellationToken::new(),
            Some((rev.clone(), 1)),
            move || o_stale.lock().unwrap().push("STALE"),
        ));
        rev.bump();

        // P0 must preempt queued P4!
        let o2 = Arc::clone(&order);
        assert!(sched.submit(
            TaskPriority::P0Interactive,
            None,
            CancellationToken::new(),
            Some((rev.clone(), 2)),
            move || o2.lock().unwrap().push("P0"),
        ));

        sched.set_paused(false);
        for _ in 0..100 {
            let m = sched.metrics();
            if m.completed + m.cancelled + m.stale_dropped >= m.submitted {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }

        let executed = order.lock().unwrap().clone();
        assert_eq!(executed, vec!["P0", "P4"]);
        let m = sched.metrics();
        assert_eq!(m.completed, 2);
        assert_eq!(m.cancelled, 1);
        assert_eq!(m.stale_dropped, 1);
        assert_eq!(m.deduplicated, 1);
    }
}
