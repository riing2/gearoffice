// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Unified `GearAppBootstrap` Entry Coordinator (`GearApp` 1.0, §1).
//!
//! Combines `GearShell` (lifecycle, commands, services, GearRecovery, GearGuard, task coordinator)
//! and `GearBoost` (staged startup, global memory budgets, GPU adaptive policy, GearTest metrics)
//! as internal subsystems of the single `GearOffice.exe` application.

use gear_shell::{
    CommandRouter, DocumentLifecycleManager, GearGuard, GearRecoveryJournal, ShellServices,
    ShellTaskCoordinator,
};

use crate::gpu_policy::GpuRenderPolicy;
use crate::instrumentation::{GearTestMetrics, PerformanceObjectives};
use crate::memory::GlobalMemoryArchitecture;
use crate::packaging::SingleExePackagingManifest;
use crate::startup::{StartupOrchestrator, StartupStage};

pub struct GearAppBootstrap {
    pub startup: StartupOrchestrator,
    pub lifecycle: DocumentLifecycleManager,
    pub commands: CommandRouter,
    pub services: ShellServices,
    pub recovery: GearRecoveryJournal,
    pub guard: GearGuard,
    pub tasks: ShellTaskCoordinator,
    pub memory: GlobalMemoryArchitecture,
    pub gpu_policy: GpuRenderPolicy,
    pub metrics: GearTestMetrics,
    pub objectives: PerformanceObjectives,
    pub packaging: SingleExePackagingManifest,
}

impl GearAppBootstrap {
    /// Minimal process bootstrap (Stage 1) — initializes ZERO document engines or AI models!
    pub fn bootstrap_minimal() -> Self {
        let startup = StartupOrchestrator::begin();
        let services = ShellServices::default();
        let recovery = GearRecoveryJournal::new(services.paths.recovery_dir.clone());
        let gpu_policy = GpuRenderPolicy::for_mode(services.settings.graphics_mode);
        let worker_count = std::thread::available_parallelism()
            .map(|n| (n.get() / 2).clamp(2, 8))
            .unwrap_or(2);
        Self {
            startup,
            lifecycle: DocumentLifecycleManager::new(),
            commands: CommandRouter::with_builtin_commands(),
            services,
            recovery,
            guard: GearGuard::default(),
            tasks: ShellTaskCoordinator::new(worker_count),
            memory: GlobalMemoryArchitecture::with_desktop_defaults(),
            gpu_policy,
            metrics: GearTestMetrics::default(),
            objectives: PerformanceObjectives::default(),
            packaging: SingleExePackagingManifest::default(),
        }
    }

    pub fn mark_interactive_home_ready(&mut self) {
        self.startup.advance_to(StartupStage::WindowCreation);
        self.startup.advance_to(StartupStage::InteractiveHome);
    }
}
