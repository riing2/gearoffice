// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Staged Startup Architecture (`GearBoost` 3.0, §2).
//!
//! Enforces strict lazy initialization:
//! - NEVER initializes Word, Spreadsheet, Presentation, PDF, Font Database, and AI together!
//! - NEVER uses a splash screen to hide slow startup!

use std::collections::HashSet;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum StartupStage {
    MinimalProcessInit,
    WindowCreation,
    InteractiveHome,
    LazyServices,
    OnDemandDocumentEngine,
    OptionalBackgroundInit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OnDemandSubsystem {
    WriterEngine,
    SpreadsheetEngine,
    PresentationEngine,
    PdfEngine,
    FontDatabase,
    GearAiRouter,
}

pub struct StartupOrchestrator {
    started_at: Instant,
    current_stage: StartupStage,
    stage_timings_ms: Vec<(StartupStage, f64)>,
    initialized_subsystems: HashSet<OnDemandSubsystem>,
}

impl Default for StartupOrchestrator {
    fn default() -> Self {
        Self::begin()
    }
}

impl StartupOrchestrator {
    pub fn begin() -> Self {
        Self {
            started_at: Instant::now(),
            current_stage: StartupStage::MinimalProcessInit,
            stage_timings_ms: vec![(StartupStage::MinimalProcessInit, 0.0)],
            initialized_subsystems: HashSet::new(),
        }
    }

    pub fn advance_to(&mut self, stage: StartupStage) {
        if stage > self.current_stage {
            self.current_stage = stage;
            let elapsed_ms = self.started_at.elapsed().as_secs_f64() * 1000.0;
            self.stage_timings_ms.push((stage, elapsed_ms));
        }
    }

    pub fn mark_subsystem_initialized(&mut self, sub: OnDemandSubsystem) {
        self.initialized_subsystems.insert(sub);
    }

    pub fn is_subsystem_initialized(&self, sub: OnDemandSubsystem) -> bool {
        self.initialized_subsystems.contains(&sub)
    }

    pub fn current_stage(&self) -> StartupStage {
        self.current_stage
    }

    pub fn initialized_count(&self) -> usize {
        self.initialized_subsystems.len()
    }

    pub fn stage_timings_ms(&self) -> &[(StartupStage, f64)] {
        &self.stage_timings_ms
    }
}
