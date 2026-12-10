// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! GearRecovery Atomic Save primitives shared across documents, AutoRecover, and settings.
//!
//! Guarantees crash-proof, power-loss-safe file replacement:
//! 1. Write full payload to a sibling temporary file (`.<name>.ibis-saving`).
//! 2. Flush data & metadata to stable storage via `File::sync_all()`.
//! 3. Atomically replace the target path (with brief Windows AV/indexer lock retry).
//! 4. On any error, clean up the temp file and leave the existing target untouched.

#[cfg(not(target_family = "wasm"))]
use std::io::Write as _;
#[cfg(not(target_family = "wasm"))]
use std::path::Path;

/// Write all `bytes` to `target` and flush through the OS storage stack via `sync_all`.
#[cfg(not(target_family = "wasm"))]
pub fn write_and_sync(target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(target)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

/// Atomically rename `from` over `to`, retrying brief transient Windows antivirus/indexer locks
/// before returning an error (leaving `to` untouched on failure).
#[cfg(not(target_family = "wasm"))]
pub fn rename_atomic(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    {
        for attempt in 0..3 {
            match std::fs::rename(from, to) {
                Ok(()) => return Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && attempt < 2 => {
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
                Err(e) => return Err(e),
            }
        }
    }
    std::fs::rename(from, to)
}

/// Whether a failed atomic rename beside the target should fall back to backup-then-write-in-place
/// (sync-folder clients such as OneDrive can occasionally move/remove the sibling temp file).
#[cfg(not(target_family = "wasm"))]
pub fn falls_back_to_writing_in_place(error: &std::io::Error) -> bool {
    error.kind() == std::io::ErrorKind::NotFound
}

/// Write `bytes` over `path` itself after taking a rollback backup copy (`.<name>.ibis-previous`).
/// If the backup copy cannot be created, nothing is written and `path` stays untouched.
#[cfg(not(target_family = "wasm"))]
pub fn write_in_place(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let copy = path.with_file_name(format!(".{name}.ibis-previous"));
    let existed = path.exists();
    if existed {
        std::fs::copy(path, &copy)?;
    }
    match write_and_sync(path, bytes) {
        Ok(()) => {
            let _ = std::fs::remove_file(&copy);
            Ok(())
        }
        Err(error) => {
            if existed && std::fs::copy(&copy, path).is_ok() {
                let _ = std::fs::remove_file(&copy);
            }
            Err(error)
        }
    }
}

/// Write `bytes` to a sibling temp file, flush via `sync_all`, and atomically rename over `path`.
#[cfg(not(target_family = "wasm"))]
pub fn write_replacing(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temporary = path.with_file_name(format!(".{name}.ibis-saving"));
    let moved = write_and_sync(&temporary, bytes).and_then(|()| rename_atomic(&temporary, path));
    let Err(error) = moved else {
        return Ok(());
    };
    let _ = std::fs::remove_file(&temporary);
    if !falls_back_to_writing_in_place(&error) {
        return Err(error);
    }
    write_in_place(path, bytes)
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;

    fn test_folder(name: &str) -> std::path::PathBuf {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/atomic-io-tests")
            .join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn atomic_replace_handles_unicode_vietnamese_and_japanese_paths() {
        let dir = test_folder("văn-bản-日本語");
        let path = dir.join("Báo cáo tài chính 2026.xlsx");
        write_replacing(&path, b"version-1-original").unwrap();
        write_replacing(&path, b"version-2-updated").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"version-2-updated");
        assert!(!dir.join(".Báo cáo tài chính 2026.xlsx.ibis-saving").exists());
    }

    #[test]
    fn failed_temp_write_preserves_original_file_untouched() {
        let dir = test_folder("preserve-on-error");
        let path = dir.join("important.docx");
        std::fs::write(&path, b"precious-original-data").unwrap();
        // Force temp file creation failure by occupying its exact name with a directory.
        std::fs::create_dir(dir.join(".important.docx.ibis-saving")).unwrap();
        let err = write_replacing(&path, b"new-payload");
        assert!(err.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"precious-original-data");
    }

    #[test]
    fn write_in_place_succeeds_and_removes_backup_or_aborts_cleanly_when_backup_blocked() {
        let dir = test_folder("in-place");
        let path = dir.join("sheet.xlsx");
        std::fs::write(&path, b"old").unwrap();
        write_in_place(&path, b"new").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        assert!(!dir.join(".sheet.xlsx.ibis-previous").exists());

        // Block backup creation -> original must remain untouched.
        std::fs::create_dir(dir.join(".sheet.xlsx.ibis-previous")).unwrap();
        assert!(write_in_place(&path, b"should-not-write").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
    }

    #[test]
    fn only_not_found_triggers_in_place_fallback() {
        use std::io::{Error, ErrorKind};
        assert!(falls_back_to_writing_in_place(&Error::from(ErrorKind::NotFound)));
        for kind in [
            ErrorKind::PermissionDenied,
            ErrorKind::StorageFull,
            ErrorKind::ReadOnlyFilesystem,
            ErrorKind::AlreadyExists,
            ErrorKind::Other,
        ] {
            assert!(!falls_back_to_writing_in_place(&Error::from(kind)), "{kind:?}");
        }
    }
}
