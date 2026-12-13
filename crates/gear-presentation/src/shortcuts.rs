// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Unified PowerPoint Keyboard Shortcut Dispatcher (GearPresentation 2.0, §19).
//!
//! Handles Ctrl+S / Ctrl+Shift+S EVEN while editing text (never trapped by text input focus!),
//! respects IME composition, and unifies menu, ribbon, and keyboard actions.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PptShortcutModifiers {
    pub ctrl_or_cmd: bool,
    pub shift: bool,
    pub alt: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PptShortcutAction {
    Save,
    SaveAs,
    Undo,
    Redo,
    Copy,
    Paste,
    Cut,
    SelectAll,
    Duplicate,
    Delete,
    Escape,
    StartSlideshowFromFirst,
    StartSlideshowFromCurrent,
}

/// Resolves a keystroke in the PowerPoint editor context.
/// - `ime_composing`: never intercepts keys during active Vietnamese/CJK IME composition!
/// - `in_text_editor`: still allows `Ctrl+S`, `Ctrl+Shift+S`, and `Escape` cleanly!
pub fn resolve_ppt_shortcut(
    key: &str,
    mods: PptShortcutModifiers,
    in_text_editor: bool,
    ime_composing: bool,
) -> Option<PptShortcutAction> {
    if ime_composing {
        return None;
    }
    let k = key.to_ascii_lowercase();
    if mods.ctrl_or_cmd && !mods.alt {
        match k.as_str() {
            "s" => {
                return Some(if mods.shift {
                    PptShortcutAction::SaveAs
                } else {
                    PptShortcutAction::Save
                });
            }
            "z" if !in_text_editor => {
                return Some(if mods.shift {
                    PptShortcutAction::Redo
                } else {
                    PptShortcutAction::Undo
                });
            }
            "y" if !in_text_editor && !mods.shift => return Some(PptShortcutAction::Redo),
            "c" if !in_text_editor && !mods.shift => return Some(PptShortcutAction::Copy),
            "v" if !in_text_editor && !mods.shift => return Some(PptShortcutAction::Paste),
            "x" if !in_text_editor && !mods.shift => return Some(PptShortcutAction::Cut),
            "a" if !in_text_editor && !mods.shift => return Some(PptShortcutAction::SelectAll),
            "d" if !in_text_editor && !mods.shift => return Some(PptShortcutAction::Duplicate),
            _ => {}
        }
    }
    if !mods.ctrl_or_cmd && !mods.alt {
        match k.as_str() {
            "escape" => return Some(PptShortcutAction::Escape),
            "delete" | "backspace" if !in_text_editor && !mods.shift => {
                return Some(PptShortcutAction::Delete);
            }
            "f5" => {
                return Some(if mods.shift {
                    PptShortcutAction::StartSlideshowFromCurrent
                } else {
                    PptShortcutAction::StartSlideshowFromFirst
                });
            }
            _ => {}
        }
    }
    None
}
