// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Synthetic tests for `gear-boost` 3.0 + `GearApp` 1.0 (NOT VERIFIED in SOURCE_ONLY mode).

use crate::app::GearAppBootstrap;
use crate::memory::{GlobalMemoryArchitecture, MemoryPoolKind};
use crate::startup::StartupStage;

#[test]
fn minimal_startup_initializes_zero_heavy_engines() {
    let mut app = GearAppBootstrap::bootstrap_minimal();
    assert_eq!(app.startup.initialized_count(), 0);
    app.mark_interactive_home_ready();
    assert_eq!(app.startup.current_stage(), StartupStage::InteractiveHome);
    assert_eq!(app.startup.initialized_count(), 0);
    assert!(!app.gpu_policy.continuous_repaint_when_idle);
    assert_eq!(app.packaging.executable_name, "GearOffice.exe");
}

#[test]
fn memory_eviction_never_touches_undo_or_document_models() {
    let mut mem = GlobalMemoryArchitecture::with_desktop_defaults();
    mem.record_usage(MemoryPoolKind::DocumentModels, 10_000_000);
    mem.record_usage(MemoryPoolKind::UndoHistory, 5_000_000);
    mem.record_usage(MemoryPoolKind::XmlZipBuffers, 4_000_000);
    mem.record_usage(MemoryPoolKind::ImageCache, 8_000_000);

    let candidates = mem.eviction_candidates();
    assert_eq!(candidates[0], MemoryPoolKind::XmlZipBuffers);
    assert_eq!(candidates[1], MemoryPoolKind::ImageCache);
    assert!(!candidates.contains(&MemoryPoolKind::UndoHistory));
    assert!(!candidates.contains(&MemoryPoolKind::DocumentModels));
}
