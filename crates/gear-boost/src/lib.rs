// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! `gear-boost` 3.0 + `GearApp` 1.0 — Unified Native Office Application Bootstrap &
//! Extreme Performance Architecture.
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO direct or transitive `ibis-*` dependencies.

pub mod app;
pub mod gpu_policy;
pub mod instrumentation;
pub mod memory;
pub mod packaging;
pub mod startup;

#[cfg(test)]
mod tests;

pub use app::GearAppBootstrap;
pub use gpu_policy::GpuRenderPolicy;
pub use instrumentation::{GearTestMetrics, PerformanceObjectives};
pub use memory::{GlobalMemoryArchitecture, MemoryPoolKind};
pub use packaging::SingleExePackagingManifest;
pub use startup::{OnDemandSubsystem, StartupOrchestrator, StartupStage};
