// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearShell 2.0 — Clean-Room Shell UI State, Liquid Glass Tokens & Ribbon Contracts (§2).
//!
//! Independent architectural models for Home Screen, Document Tabs, Context-Aware Ribbon,
//! Menus, Toolbars, Status Bar, Dialogs, Shortcuts, Accessibility, Printing, and Clipboard.
//! ZERO copied or renamed derivative `ibis-office-shell` UI code!

use gear_formats::DocumentDomain;

use crate::lifecycle::DocumentId;
use crate::services::{LiquidGlassAdaptiveMode, ThemeMode};

/// Brand accent palette dynamically adapting to the active Office module (`AGENTS.md` §12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModuleAccentPalette {
    pub primary_rgb: u32,
    pub accent_rgb: u32,
}

impl ModuleAccentPalette {
    pub fn for_domain(domain: Option<DocumentDomain>) -> Self {
        match domain {
            Some(DocumentDomain::Writer) => Self {
                primary_rgb: 0x2563EB,
                accent_rgb: 0x60A5FA,
            },
            Some(DocumentDomain::Spreadsheet) => Self {
                primary_rgb: 0x16834A,
                accent_rgb: 0x4ADE80,
            },
            Some(DocumentDomain::Presentation) => Self {
                primary_rgb: 0xEA580C,
                accent_rgb: 0xFB923C,
            },
            Some(DocumentDomain::Pdf) => Self {
                primary_rgb: 0xDC2626,
                accent_rgb: 0xF87171,
            },
            _ => Self {
                primary_rgb: 0x14243D,
                accent_rgb: 0x3B82F6,
            },
        }
    }

    pub const GEAR_AI: Self = Self {
        primary_rgb: 0x7C3AED,
        accent_rgb: 0xA78BFA,
    };
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabStripItem {
    pub doc_id: DocumentId,
    pub title: String,
    pub domain: DocumentDomain,
    pub dirty: bool,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RibbonTabModel {
    pub id: &'static str,
    pub label: &'static str,
    pub command_ids: Vec<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShellDialogKind {
    None,
    UnsavedChangesConfirm { doc_id: DocumentId },
    PasswordPrompt { file_name: String },
    ExternalModificationPrompt { doc_id: DocumentId },
    FormatConversionWarning { message: String },
    PrintDialog { doc_id: DocumentId },
}

#[derive(Clone, Debug)]
pub struct StatusBarModel {
    pub message: String,
    pub zoom_percent: u16,
    pub page_or_sheet_indicator: String,
    pub protection_badge: Option<String>,
}

impl Default for StatusBarModel {
    fn default() -> Self {
        Self {
            message: "Ready".to_string(),
            zoom_percent: 100,
            page_or_sheet_indicator: "Home".to_string(),
            protection_badge: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ShellWindowState {
    pub showing_home: bool,
    pub tabs: Vec<TabStripItem>,
    pub active_ribbon_tab: String,
    pub active_dialog: ShellDialogKind,
    pub status_bar: StatusBarModel,
    pub theme: ThemeMode,
    pub glass_mode: LiquidGlassAdaptiveMode,
    pub ai_panel_open: bool,
}

impl Default for ShellWindowState {
    fn default() -> Self {
        Self {
            showing_home: true,
            tabs: Vec::new(),
            active_ribbon_tab: "home".to_string(),
            active_dialog: ShellDialogKind::None,
            status_bar: StatusBarModel::default(),
            theme: ThemeMode::System,
            glass_mode: LiquidGlassAdaptiveMode::AdaptivePerformance,
            ai_panel_open: false,
        }
    }
}

impl ShellWindowState {
    /// Returns context-aware Ribbon tabs for the currently active document domain (§2).
    pub fn ribbon_tabs_for_domain(domain: Option<DocumentDomain>) -> Vec<RibbonTabModel> {
        let mut tabs = vec![RibbonTabModel {
            id: "file",
            label: "File",
            command_ids: vec!["file.new", "file.open", "file.save", "file.save-as", "file.print"],
        }];
        match domain {
            Some(DocumentDomain::Writer) => {
                tabs.push(RibbonTabModel {
                    id: "home",
                    label: "Home",
                    command_ids: vec!["edit.undo", "edit.redo", "writer.toggle-bold"],
                });
                tabs.push(RibbonTabModel {
                    id: "insert",
                    label: "Insert",
                    command_ids: vec!["writer.insert-table"],
                });
            }
            Some(DocumentDomain::Spreadsheet) => {
                tabs.push(RibbonTabModel {
                    id: "home",
                    label: "Home",
                    command_ids: vec!["edit.undo", "edit.redo", "sheet.fill-down"],
                });
                tabs.push(RibbonTabModel {
                    id: "formulas",
                    label: "Formulas",
                    command_ids: vec!["sheet.recalculate"],
                });
            }
            Some(DocumentDomain::Presentation) => {
                tabs.push(RibbonTabModel {
                    id: "home",
                    label: "Home",
                    command_ids: vec!["edit.undo", "edit.redo", "slide.new-slide"],
                });
            }
            Some(DocumentDomain::Pdf) => {
                tabs.push(RibbonTabModel {
                    id: "pdf",
                    label: "PDF Edit",
                    command_ids: vec!["edit.undo", "edit.redo", "pdf.edit-text-object", "pdf.redact-content"],
                });
            }
            _ => {}
        }
        tabs
    }
}
