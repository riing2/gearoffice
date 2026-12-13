// Copyright (c) 2026 GearOffice Contributors (2Gear).
//! Clean-room crash-safe atomic file writer.
//!
//! Provenance: INDEPENDENT — implemented strictly from Rust `std::fs` and Win32 `ReplaceFileW`
//! public specifications (`learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-replacefilew`).
//! Zero upstream ibisOffice code.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Atomically writes `data` to `target` without ever truncating an existing destination in place:
/// 1. Creates a uniquely named sibling temporary file with `create_new(true)`.
/// 2. Writes all bytes and calls `sync_all()` to flush file data and metadata to disk.
/// 3. Atomically replaces `target` (`ReplaceFileW` on Windows when `target` exists; `fs::rename`
///    otherwise).
/// 4. Cleans up the sibling temporary file on any failure so the original file remains intact.
pub fn write_atomic(target: &Path, data: &[u8]) -> io::Result<()> {
    let parent = target.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let tmp_path = unique_sibling_temp(parent, target)?;

    let write_res = (|| -> io::Result<()> {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp_path)?;
        file.write_all(data)?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = replace_file(&tmp_path, target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(())
}

fn unique_sibling_temp(parent: &Path, target: &Path) -> io::Result<PathBuf> {
    let stem = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("gearoffice");
    let pid = std::process::id();
    for _ in 0..64 {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{stem}.gear-tmp-{pid}-{seq}"));
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "unable to allocate unique atomic temporary file",
    ))
}

#[cfg(windows)]
pub fn replace_file(tmp: &Path, target: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;

    if !target.exists() {
        return fs::rename(tmp, target);
    }

    const REPLACEFILE_WRITE_THROUGH: u32 = 0x0000_0001;
    const REPLACEFILE_IGNORE_MERGE_ERRORS: u32 = 0x0000_0002;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn ReplaceFileW(
            lp_replaced_file_name: *const u16,
            lp_replacement_file_name: *const u16,
            lp_backup_file_name: *const u16,
            dw_replace_flags: u32,
            lp_exclude: *mut core::ffi::c_void,
            lp_reserved: *mut core::ffi::c_void,
        ) -> i32;
    }

    let to_wide = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().chain(Some(0)).collect() };
    let dst_w = to_wide(target);
    let src_w = to_wide(tmp);
    // SAFETY: `dst_w` and `src_w` are NUL-terminated UTF-16 buffers valid for the duration of the call;
    // optional backup/reserved pointers are null as permitted by the Win32 ReplaceFileW specification.
    let ok = unsafe {
        ReplaceFileW(
            dst_w.as_ptr(),
            src_w.as_ptr(),
            core::ptr::null(),
            REPLACEFILE_WRITE_THROUGH | REPLACEFILE_IGNORE_MERGE_ERRORS,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
        )
    };
    if ok != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(windows))]
pub fn replace_file(tmp: &Path, target: &Path) -> io::Result<()> {
    fs::rename(tmp, target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_atomic_creates_and_replaces_without_leaving_temp_files() {
        let dir = std::env::temp_dir().join(format!("gear_core_atomic_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("document.docx");

        write_atomic(&target, b"version-1").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"version-1");

        write_atomic(&target, b"version-2-updated").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"version-2-updated");

        let entries: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .collect();
        assert_eq!(entries.len(), 1, "no temporary files may remain after atomic replace");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_atomic_handles_unicode_vietnamese_filename() {
        let dir = std::env::temp_dir().join(format!("gear_core_atomic_vi_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("Đơn xin việc — Bản chính.docx");

        write_atomic(&target, "Nội dung tiếng Việt đầy đủ dấu".as_bytes()).unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "Nội dung tiếng Việt đầy đủ dấu");

        let _ = fs::remove_dir_all(&dir);
    }
}
