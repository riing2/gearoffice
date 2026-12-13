// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! `gear-shell` 1.0 — Independent Office Application Shell Core.
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO direct or transitive `ibis-*` dependencies.
//! Does NOT depend on editable `ibis-doc-model::Presentation` as a universal document model.

pub mod commands;
pub mod lifecycle;
pub mod recovery;
pub mod scheduler;
pub mod services;
pub mod ui_shell;
pub mod workspace;

#[cfg(test)]
mod tests;

pub use commands::{
    CommandAvailability, CommandDescriptor, CommandDomain, CommandRouteOutcome, CommandRouter,
    ShortcutInputContext,
};
pub use lifecycle::{
    DocumentId, DocumentLifecycleManager, DocumentLifecycleState, DocumentSessionRecord,
    ExternalModificationState, RecentFileEntry, SaveDisposition,
};
pub use recovery::{GearGuard, GearRecoveryJournal, RecoveryEntry, SecurityAlert};
pub use scheduler::{DocumentTaskGroup, ShellTaskCoordinator};
pub use services::{
    AccessibilityConfig, AppDataPaths, LiquidGlassAdaptiveMode, NotificationItem,
    NotificationSeverity, SettingsStore, ShellServices, ThemeMode,
};
pub use ui_shell::{
    ModuleAccentPalette, RibbonTabModel, ShellDialogKind, ShellWindowState, StatusBarModel,
    TabStripItem,
};
pub use workspace::{
    CloseDecision, CloseRequestOutcome, CommandExecutionResult, NativeDocumentSession,
    NativeSpreadsheetBackend, NativeWorkspaceRouter, OdfCellTransaction, OpenedWorkspaceTab,
    SessionCapabilities, TabViewState,
};
