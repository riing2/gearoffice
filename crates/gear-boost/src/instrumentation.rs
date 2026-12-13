// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearTest Performance Instrumentation & Reference Objectives (`GearBoost` 3.0, §7, §8).
//!
//! Strictly separates target reference objectives from actually measured metrics.
//! Never reduces validation, layout accuracy, or document fidelity to game numbers!

#[derive(Clone, Debug, Default)]
pub struct GearTestMetrics {
    pub cold_startup_ms: Option<f64>,
    pub warm_startup_ms: Option<f64>,
    pub first_interactive_ms: Option<f64>,
    pub first_correct_document_paint_ms: Option<f64>,
    pub p95_keystroke_latency_ms: Option<f64>,
    pub p95_scroll_latency_ms: Option<f64>,
    pub p95_frame_time_ms: Option<f64>,
    pub idle_cpu_percent: Option<f64>,
    pub working_set_mb: Option<f64>,
    pub private_bytes_mb: Option<f64>,
    pub gpu_memory_mb: Option<f64>,
}

/// Reference performance objectives (§8 — targets, NOT claims of measured results!).
#[derive(Clone, Copy, Debug)]
pub struct PerformanceObjectives {
    pub warm_startup_target_ms: f64,
    pub cold_startup_target_ms: f64,
    pub home_ram_target_mb: f64,
    pub p95_frame_time_target_ms: f64,
    pub p95_input_latency_target_ms: f64,
    pub idle_cpu_target_percent: f64,
}

impl Default for PerformanceObjectives {
    fn default() -> Self {
        Self {
            warm_startup_target_ms: 300.0,
            cold_startup_target_ms: 800.0,
            home_ram_target_mb: 100.0,
            p95_frame_time_target_ms: 16.7,
            p95_input_latency_target_ms: 30.0,
            idle_cpu_target_percent: 0.5,
        }
    }
}
