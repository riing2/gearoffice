// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Configurable resource & security limits enforced on ACTUAL decompressed bytes and XML tokens.

/// Configurable bounds protecting against ZIP bombs, deeply nested XML, and runaway allocations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SecurityLimits {
    /// Maximum number of entries allowed in a ZIP Central Directory.
    pub max_entries: usize,
    /// Maximum Central Directory byte size.
    pub max_central_directory_bytes: u64,
    /// Maximum actual decompressed bytes allowed for a single entry read.
    pub max_entry_uncompressed_bytes: u64,
    /// Maximum actual decompressed bytes across a full package validation/copy.
    pub max_total_uncompressed_bytes: u64,
    /// Suspicious compression ratio threshold (only triggered above `min_ratio_check_bytes`).
    pub max_compression_ratio: u64,
    /// Minimum uncompressed size before compression ratio check triggers (avoids false positives on tiny XML).
    pub min_ratio_check_bytes: u64,
    /// Maximum byte size of a single XML tag or text token.
    pub max_xml_token_bytes: usize,
    /// Maximum XML element nesting depth.
    pub max_xml_depth: usize,
    /// Maximum attributes on a single XML start tag.
    pub max_xml_attributes: usize,
}

impl Default for SecurityLimits {
    fn default() -> Self {
        Self {
            max_entries: 100_000,
            max_central_directory_bytes: 64 * 1024 * 1024, // 64 MiB
            max_entry_uncompressed_bytes: 2 * 1024 * 1024 * 1024, // 2 GiB (allows large 500k-1M row sheets)
            max_total_uncompressed_bytes: 8 * 1024 * 1024 * 1024, // 8 GiB
            max_compression_ratio: 200,
            min_ratio_check_bytes: 64 * 1024 * 1024, // 64 MiB
            max_xml_token_bytes: 16 * 1024 * 1024, // 16 MiB
            max_xml_depth: 256,
            max_xml_attributes: 512,
        }
    }
}
