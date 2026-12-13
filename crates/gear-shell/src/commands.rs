// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Neutral Capability-Aware Command Registry & Router (`gear-shell` 1.0, §3).
//!
//! Guarantees Writer commands NEVER route into Spreadsheet runtime, and unsupported commands
//! return `CommandAvailability::Disabled { reason }` cleanly!

use std::collections::HashMap;

use gear_formats::DocumentDomain;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommandDomain {
    Global,
    Writer,
    Spreadsheet,
    Presentation,
    Pdf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandDescriptor {
    pub id: &'static str,
    pub label: &'static str,
    pub domain: CommandDomain,
    pub shortcut: Option<&'static str>,
    pub requires_editable_session: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandAvailability {
    Enabled,
    Disabled { reason: String },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShortcutInputContext {
    pub modal_dialog_open: bool,
    pub in_text_input: bool,
    pub ime_composing: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandRouteOutcome {
    Dispatched {
        command_id: String,
        target_domain: DocumentDomain,
    },
    Rejected {
        command_id: String,
        reason: String,
    },
}

pub struct CommandRouter {
    commands: HashMap<&'static str, CommandDescriptor>,
}

impl Default for CommandRouter {
    fn default() -> Self {
        Self::with_builtin_commands()
    }
}

impl CommandRouter {
    pub fn with_builtin_commands() -> Self {
        let mut r = Self {
            commands: HashMap::new(),
        };
        for desc in [
            CommandDescriptor {
                id: "file.new",
                label: "New Document",
                domain: CommandDomain::Global,
                shortcut: Some("Ctrl+N"),
                requires_editable_session: false,
            },
            CommandDescriptor {
                id: "file.open",
                label: "Open",
                domain: CommandDomain::Global,
                shortcut: Some("Ctrl+O"),
                requires_editable_session: false,
            },
            CommandDescriptor {
                id: "file.save",
                label: "Save",
                domain: CommandDomain::Global,
                shortcut: Some("Ctrl+S"),
                requires_editable_session: true,
            },
            CommandDescriptor {
                id: "file.save-as",
                label: "Save As",
                domain: CommandDomain::Global,
                shortcut: Some("Ctrl+Shift+S"),
                requires_editable_session: false,
            },
            CommandDescriptor {
                id: "file.print",
                label: "Print",
                domain: CommandDomain::Global,
                shortcut: Some("Ctrl+P"),
                requires_editable_session: false,
            },
            CommandDescriptor {
                id: "file.close",
                label: "Close Tab",
                domain: CommandDomain::Global,
                shortcut: Some("Ctrl+W"),
                requires_editable_session: false,
            },
            CommandDescriptor {
                id: "view.zoom-in",
                label: "Zoom In",
                domain: CommandDomain::Global,
                shortcut: Some("Ctrl+="),
                requires_editable_session: false,
            },
            CommandDescriptor {
                id: "view.zoom-out",
                label: "Zoom Out",
                domain: CommandDomain::Global,
                shortcut: Some("Ctrl+-"),
                requires_editable_session: false,
            },
            CommandDescriptor {
                id: "view.zoom-reset",
                label: "Reset Zoom",
                domain: CommandDomain::Global,
                shortcut: Some("Ctrl+0"),
                requires_editable_session: false,
            },
            CommandDescriptor {
                id: "edit.undo",
                label: "Undo",
                domain: CommandDomain::Global,
                shortcut: Some("Ctrl+Z"),
                requires_editable_session: true,
            },
            CommandDescriptor {
                id: "edit.redo",
                label: "Redo",
                domain: CommandDomain::Global,
                shortcut: Some("Ctrl+Y"),
                requires_editable_session: true,
            },
            CommandDescriptor {
                id: "writer.toggle-bold",
                label: "Bold",
                domain: CommandDomain::Writer,
                shortcut: Some("Ctrl+B"),
                requires_editable_session: true,
            },
            CommandDescriptor {
                id: "writer.insert-table",
                label: "Insert Table",
                domain: CommandDomain::Writer,
                shortcut: None,
                requires_editable_session: true,
            },
            CommandDescriptor {
                id: "sheet.fill-down",
                label: "Fill Down",
                domain: CommandDomain::Spreadsheet,
                shortcut: Some("Ctrl+D"),
                requires_editable_session: true,
            },
            CommandDescriptor {
                id: "sheet.recalculate",
                label: "Recalculate Workbook",
                domain: CommandDomain::Spreadsheet,
                shortcut: Some("F9"),
                requires_editable_session: false,
            },
            CommandDescriptor {
                id: "slide.new-slide",
                label: "New Slide",
                domain: CommandDomain::Presentation,
                shortcut: Some("Ctrl+M"),
                requires_editable_session: true,
            },
            CommandDescriptor {
                id: "slide.next",
                label: "Next Slide",
                domain: CommandDomain::Presentation,
                shortcut: Some("PageDown"),
                requires_editable_session: false,
            },
            CommandDescriptor {
                id: "slide.prev",
                label: "Previous Slide",
                domain: CommandDomain::Presentation,
                shortcut: Some("PageUp"),
                requires_editable_session: false,
            },
            CommandDescriptor {
                id: "pdf.next-page",
                label: "Next PDF Page",
                domain: CommandDomain::Pdf,
                shortcut: Some("PageDown"),
                requires_editable_session: false,
            },
            CommandDescriptor {
                id: "pdf.prev-page",
                label: "Previous PDF Page",
                domain: CommandDomain::Pdf,
                shortcut: Some("PageUp"),
                requires_editable_session: false,
            },
            CommandDescriptor {
                id: "pdf.edit-text-object",
                label: "Edit PDF Text Object",
                domain: CommandDomain::Pdf,
                shortcut: None,
                requires_editable_session: true,
            },
            CommandDescriptor {
                id: "pdf.redact-content",
                label: "Redact PDF Content",
                domain: CommandDomain::Pdf,
                shortcut: None,
                requires_editable_session: true,
            },
        ] {
            r.commands.insert(desc.id, desc);
        }
        r
    }

    pub fn availability(
        &self,
        command_id: &str,
        active_domain: DocumentDomain,
        session_editable: bool,
    ) -> CommandAvailability {
        let Some(desc) = self.commands.get(command_id) else {
            return CommandAvailability::Disabled {
                reason: format!("unknown command '{command_id}'"),
            };
        };
        let domain_ok = match (desc.domain, active_domain) {
            (CommandDomain::Global, _) => true,
            (CommandDomain::Writer, DocumentDomain::Writer) => true,
            (CommandDomain::Spreadsheet, DocumentDomain::Spreadsheet) => true,
            (CommandDomain::Presentation, DocumentDomain::Presentation) => true,
            (CommandDomain::Pdf, DocumentDomain::Pdf) => true,
            _ => false,
        };
        if !domain_ok {
            return CommandAvailability::Disabled {
                reason: format!(
                    "command '{}' belongs to {:?} and cannot execute on {:?} runtime",
                    command_id, desc.domain, active_domain
                ),
            };
        }
        if desc.requires_editable_session && !session_editable {
            return CommandAvailability::Disabled {
                reason: format!("command '{command_id}' requires an editable native session"),
            };
        }
        CommandAvailability::Enabled
    }

    pub fn route(
        &self,
        command_id: &str,
        active_domain: DocumentDomain,
        session_editable: bool,
    ) -> CommandRouteOutcome {
        match self.availability(command_id, active_domain, session_editable) {
            CommandAvailability::Enabled => CommandRouteOutcome::Dispatched {
                command_id: command_id.to_string(),
                target_domain: active_domain,
            },
            CommandAvailability::Disabled { reason } => CommandRouteOutcome::Rejected {
                command_id: command_id.to_string(),
                reason,
            },
        }
    }

    pub fn all_descriptors(&self) -> Vec<&CommandDescriptor> {
        let mut list: Vec<&CommandDescriptor> = self.commands.values().collect();
        list.sort_by_key(|d| d.id);
        list
    }

    /// Unified keyboard shortcut resolver across Writer, Spreadsheet, Presentation, and PDF (§17).
    /// Respects modal dialogs, active Vietnamese/CJK IME composition, and inline text focus while
    /// guaranteeing `Ctrl+S` / `Ctrl+Shift+S` always route to the active document session.
    pub fn dispatch_keyboard_shortcut(
        &self,
        key: &str,
        ctrl_or_cmd: bool,
        shift: bool,
        alt: bool,
        active_domain: DocumentDomain,
        session_editable: bool,
        ctx: ShortcutInputContext,
    ) -> Option<CommandRouteOutcome> {
        if ctx.modal_dialog_open || ctx.ime_composing {
            return None;
        }
        let k = key.to_ascii_lowercase();
        let command_id = if ctrl_or_cmd && !alt {
            match k.as_str() {
                "s" if shift => Some("file.save-as"),
                "s" => Some("file.save"),
                "w" if !ctx.in_text_input => Some("file.close"),
                "=" | "+" => Some("view.zoom-in"),
                "-" => Some("view.zoom-out"),
                "0" => Some("view.zoom-reset"),
                "z" if !ctx.in_text_input && shift => Some("edit.redo"),
                "z" if !ctx.in_text_input => Some("edit.undo"),
                "y" if !ctx.in_text_input && !shift => Some("edit.redo"),
                _ => None,
            }
        } else {
            None
        }?;
        Some(self.route(command_id, active_domain, session_editable))
    }
}
