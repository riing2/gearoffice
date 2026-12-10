//! Minimal update module active when the upstream `ibis-office-updater` crate is excluded
//! from GearOffice builds (`UPSTREAM_UPDATES = false`).
//! Preserves settings toggles and local file SHA-256 verification without linking upstream updater code.

use std::path::Path;
use std::process::Command;

use gpui_kit::App;

use crate::settings;

const CHECK_KEY: &str = "app.check-updates";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManualKind {
    Translocated,
    Flatpak,
    Source,
    Other,
}

pub(crate) fn check_enabled() -> bool {
    settings::get(CHECK_KEY).as_deref() != Some("0")
}

pub(crate) fn set_check_enabled(on: bool) {
    settings::set(CHECK_KEY, if on { "1" } else { "0" });
}

pub(crate) fn reveal_log(_cx: &mut App) {}

pub fn available_version() -> Option<String> {
    None
}

pub(crate) fn offer_again(_cx: &mut App) {}

pub fn check_now(_cx: &mut App) {}

pub fn start(_cx: &mut App) {}

pub(crate) fn check_for_start_window(_cx: &mut App) {}

pub(crate) fn remove_leftover_backup() {}

/// Computes lowercase 64-hex SHA-256 of a local file via the OS hash tool (used by `font_setup.rs`).
pub(crate) fn sha256_of(file: &Path) -> Result<String, String> {
    let mut cmd = {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let mut c = Command::new("certutil");
            c.args(["-hashfile"]).arg(file).arg("SHA256");
            c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
            c
        }
        #[cfg(target_os = "linux")]
        {
            let mut c = Command::new("sha256sum");
            c.arg(file);
            c
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let mut c = Command::new("shasum");
            c.args(["-a", "256"]).arg(file);
            c
        }
    };
    let output = cmd.output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout
        .lines()
        .find_map(|line| {
            let first = line.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
            let joined = line.split_whitespace().collect::<String>().to_ascii_lowercase();
            [first, joined]
                .into_iter()
                .find(|w| w.len() == 64 && w.bytes().all(|b| b.is_ascii_hexdigit()))
        })
        .ok_or_else(|| format!("no sha256 hash in output: {stdout}"))
}
