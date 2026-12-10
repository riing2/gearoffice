// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! `gear-core` — 100% independently authored, zero-dependency core foundation crate for GearOffice.
//!
//! Provenance: INDEPENDENT (authored from scratch for GearOffice; zero `ibis-*` dependencies,
//! zero upstream ibisOffice code).

pub mod atomic_write;
pub mod brand;
pub mod loader;
pub mod memory;
pub mod perf;
pub mod product;
pub mod scheduler;
pub mod smart_zoom;

pub use loader::{DocumentLoadStage, LoadProgressSnapshot, ProgressiveLoadHandle};
pub use memory::{GearMemoryBudget, MemoryBudgetStats, MemoryPressure};
pub use scheduler::{
    CancellationToken, DocumentRevisionGuard, GearScheduler, SchedulerMetrics, TaskPriority,
};
