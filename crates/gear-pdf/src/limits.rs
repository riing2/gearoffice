// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Security Limits & Source File Identity for Hardened PDF Opening (`gear-pdf` 1.0, §3, §8).

use std::path::Path;
use std::time::UNIX_EPOCH;

use crate::error::PdfError;

/// Strict defensive bounds protecting against zip bombs, cyclic object graphs, and memory exhaustion.
#[derive(Clone, Copy, Debug)]
pub struct PdfSecurityLimits {
    pub max_file_bytes: u64,
    pub max_objects: usize,
    pub max_recursion_depth: usize,
    pub max_decompressed_stream_bytes: usize,
    pub max_decompression_ratio: usize,
    pub max_pages: usize,
}

impl Default for PdfSecurityLimits {
    fn default() -> Self {
        Self {
            max_file_bytes: 256 * 1024 * 1024, // 256 MiB
            max_objects: 500_000,
            max_recursion_depth: 64,
            max_decompressed_stream_bytes: 32 * 1024 * 1024, // 32 MiB per stream
            max_decompression_ratio: 100,
            max_pages: 50_000,
        }
    }
}

/// File size + modification timestamp used to detect external modifications before atomic save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfSourceIdentity {
    pub file_size: u64,
    pub modified_nanos: u128,
}

impl PdfSourceIdentity {
    pub fn capture(path: &Path) -> Result<Self, PdfError> {
        let meta = std::fs::metadata(path)?;
        let modified_nanos = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        Ok(Self {
            file_size: meta.len(),
            modified_nanos,
        })
    }
}
