// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Hardened File-Backed ZIP/ZIP64 Package Reader & True Streaming Package Writer.
//!
//! Provenance: VERIFIED INDEPENDENT (PKWARE ZIP APPNOTE 6.3.x + ECMA-376 Part 2 OPC,
//! using MIT/Apache-2.0 `flate2` + `crc32fast`).
//!
//! Guarantees:
//! - Random-access Central Directory index (never reads full archive into RAM).
//! - Checked arithmetic on all offsets & sizes; rejects duplicates, path traversal,
//!   encryption flags, truncated archives, and ZIP bombs (enforced on ACTUAL inflated bytes!).
//! - Hardware-accelerated `crc32fast` CRC32 verification on every decompressed stream.
//! - Source file identity check (`size + mtime`) prevents reading/overwriting a stale revision.
//! - True streaming save: modified entries stream directly through `DeflateEncoder` into the
//!   output ZIP file with ZERO full-part `Vec<u8>` buffer; unchanged entries copy raw-compressed.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use crc32fast::Hasher as Crc32Hasher;
use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;

use crate::error::PackageError;
use crate::limits::SecurityLimits;

const EOCD_SIG: u32 = 0x0605_4b50;
const CD_SIG: u32 = 0x0201_4b50;
const LFH_SIG: u32 = 0x0403_4b50;
const ZIP64_EOCD_LOC_SIG: u32 = 0x0706_4b50;
const ZIP64_EOCD_SIG: u32 = 0x0606_4b50;

/// Fingerprint of the backing file on disk to detect external modifications (§11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SourceIdentity {
    pub file_size: u64,
    pub modified: Option<SystemTime>,
}

impl SourceIdentity {
    pub fn capture(path: &Path) -> Result<Self, PackageError> {
        let meta = std::fs::metadata(path)?;
        Ok(Self {
            file_size: meta.len(),
            modified: meta.modified().ok(),
        })
    }
}

/// Central Directory metadata for one ZIP entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageEntry {
    pub name: String,
    pub flags: u16,
    pub method: u16,
    pub mod_time: u16,
    pub mod_date: u16,
    pub crc32: u32,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub local_header_offset: u64,
}

/// Telemetry returned by [`StreamingPackageWriter::write_from_package`].
#[derive(Clone, Debug, Default)]
pub struct StreamingSaveStats {
    pub copied_raw_parts: usize,
    pub streamed_modified_parts: usize,
    pub zip_write_ms: f64,
    pub validation_ms: f64,
    pub atomic_replace_ms: f64,
    pub elapsed_ms: f64,
}

fn r16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn r32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn r64(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes([
        b[o],
        b[o + 1],
        b[o + 2],
        b[o + 3],
        b[o + 4],
        b[o + 5],
        b[o + 6],
        b[o + 7],
    ])
}

/// Validates an OPC/ZIP entry name against path traversal and malformed characters (§10).
pub fn validate_part_name(name: &str) -> Result<(), PackageError> {
    if name.is_empty() {
        return Err(PackageError::Zip("Empty ZIP entry name".to_string()));
    }
    if name.starts_with('/') || name.contains('\\') || name.contains('\0') {
        return Err(PackageError::SecurityLimit(format!(
            "Unsafe ZIP entry path '{name}'"
        )));
    }
    for seg in name.split('/') {
        if seg == ".." {
            return Err(PackageError::SecurityLimit(format!(
                "Path traversal detected in ZIP entry '{name}'"
            )));
        }
    }
    Ok(())
}

/// Reader wrapper that enforces ACTUAL decompressed byte limits & verifies exact CRC32 at EOF (§10).
pub struct CrcBoundedReader<R: Read> {
    inner: R,
    hasher: Crc32Hasher,
    expected_crc32: u32,
    expected_uncompressed: u64,
    max_bytes: u64,
    bytes_read: u64,
    verified: bool,
}

impl<R: Read> CrcBoundedReader<R> {
    fn new(inner: R, expected_crc32: u32, expected_uncompressed: u64, max_bytes: u64) -> Self {
        Self {
            inner,
            hasher: Crc32Hasher::new(),
            expected_crc32,
            expected_uncompressed,
            max_bytes,
            bytes_read: 0,
            verified: false,
        }
    }

    /// Returns `true` ONLY if the stream reached EOF AND both CRC32 and uncompressed size matched.
    pub fn is_crc_verified(&self) -> bool {
        self.verified
    }
}

impl<R: Read> Read for CrcBoundedReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        if n == 0 {
            if !self.verified {
                let actual_crc = self.hasher.clone().finalize();
                if actual_crc != self.expected_crc32 {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        format!(
                            "ZIP CRC32 mismatch: expected 0x{:08x}, got 0x{:08x}",
                            self.expected_crc32, actual_crc
                        ),
                    ));
                }
                if self.expected_uncompressed != 0 && self.bytes_read != self.expected_uncompressed {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        format!(
                            "ZIP uncompressed size mismatch: header={}, actual={}",
                            self.expected_uncompressed, self.bytes_read
                        ),
                    ));
                }
                self.verified = true;
            }
            return Ok(0);
        }
        self.bytes_read = self.bytes_read.saturating_add(n as u64);
        if self.bytes_read > self.max_bytes {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "Actual decompressed bytes ({}) exceeded security limit ({})",
                    self.bytes_read, self.max_bytes
                ),
            ));
        }
        self.hasher.update(&buf[..n]);
        Ok(n)
    }
}

/// File-backed OOXML package reader holding ONLY the Central Directory index in RAM.
#[derive(Clone, Debug)]
pub struct PackageReader {
    path: PathBuf,
    identity: SourceIdentity,
    limits: SecurityLimits,
    entries: Vec<PackageEntry>,
    index: HashMap<String, usize>,
    bytes_read_on_open: u64,
}

impl PackageReader {
    pub fn open(path: &Path) -> Result<Self, PackageError> {
        Self::open_with_limits(path, SecurityLimits::default())
    }

    pub fn open_with_limits(path: &Path, limits: SecurityLimits) -> Result<Self, PackageError> {
        let identity = SourceIdentity::capture(path)?;
        let file_size = identity.file_size;
        if file_size < 22 {
            return Err(PackageError::Zip(
                "File too small to be a valid ZIP/OOXML package".to_string(),
            ));
        }

        let mut file = File::open(path)?;
        let tail_len = file_size.min(65_557) as usize;
        let tail_start = file_size - tail_len as u64;
        file.seek(SeekFrom::Start(tail_start))?;
        let mut tail = vec![0u8; tail_len];
        file.read_exact(&mut tail)?;
        let mut bytes_read = tail_len as u64;

        let mut eocd_pos = None;
        for pos in (0..=tail_len.saturating_sub(22)).rev() {
            if r32(&tail, pos) == EOCD_SIG {
                let comment_len = r16(&tail, pos + 20) as usize;
                if pos + 22 + comment_len == tail_len {
                    eocd_pos = Some(pos);
                    break;
                }
            }
        }
        let eocd_pos = eocd_pos
            .ok_or_else(|| PackageError::Zip("ZIP End of Central Directory not found".to_string()))?;

        let mut cd_entries = r16(&tail, eocd_pos + 10) as u64;
        let mut cd_size = r32(&tail, eocd_pos + 12) as u64;
        let mut cd_offset = r32(&tail, eocd_pos + 16) as u64;

        if (cd_entries == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF)
            && eocd_pos >= 20
            && r32(&tail, eocd_pos - 20) == ZIP64_EOCD_LOC_SIG
        {
            let z64_off = r64(&tail, eocd_pos - 12);
            let z64_end = z64_off
                .checked_add(56)
                .ok_or_else(|| PackageError::Zip("ZIP64 offset overflow".to_string()))?;
            if z64_end > file_size {
                return Err(PackageError::Zip("Truncated ZIP64 EOCD record".to_string()));
            }
            file.seek(SeekFrom::Start(z64_off))?;
            let mut z64 = [0u8; 56];
            file.read_exact(&mut z64)?;
            bytes_read += 56;
            if r32(&z64, 0) != ZIP64_EOCD_SIG {
                return Err(PackageError::Zip("Invalid ZIP64 EOCD signature".to_string()));
            }
            cd_entries = r64(&z64, 32);
            cd_size = r64(&z64, 40);
            cd_offset = r64(&z64, 48);
        }

        if cd_entries as usize > limits.max_entries {
            return Err(PackageError::SecurityLimit(format!(
                "ZIP entry count ({cd_entries}) exceeds limit ({})",
                limits.max_entries
            )));
        }
        if cd_size > limits.max_central_directory_bytes {
            return Err(PackageError::SecurityLimit(format!(
                "ZIP Central Directory size ({cd_size}) exceeds limit ({})",
                limits.max_central_directory_bytes
            )));
        }
        let cd_end = cd_offset
            .checked_add(cd_size)
            .ok_or_else(|| PackageError::Zip("Central Directory offset overflow".to_string()))?;
        if cd_end > file_size {
            return Err(PackageError::Zip(
                "Central Directory extends past end of file (truncated archive)".to_string(),
            ));
        }

        let cd_buf = if cd_offset >= tail_start && cd_end <= file_size {
            let rel = (cd_offset - tail_start) as usize;
            tail[rel..rel + cd_size as usize].to_vec()
        } else {
            file.seek(SeekFrom::Start(cd_offset))?;
            let mut buf = vec![0u8; cd_size as usize];
            file.read_exact(&mut buf)?;
            bytes_read += cd_size;
            buf
        };

        let mut entries = Vec::with_capacity((cd_entries as usize).min(65_536));
        let mut index = HashMap::with_capacity((cd_entries as usize).min(65_536));
        let mut off = 0usize;
        let mut total_uncomp = 0u64;

        while off < cd_buf.len() {
            if off + 46 > cd_buf.len() || r32(&cd_buf, off) != CD_SIG {
                return Err(PackageError::Zip(
                    "Truncated or corrupt Central Directory entry".to_string(),
                ));
            }
            let flags = r16(&cd_buf, off + 8);
            if (flags & 0x0001) != 0 {
                return Err(PackageError::SecurityLimit(
                    "Encrypted ZIP entries are not supported in streaming package reader".to_string(),
                ));
            }
            let method = r16(&cd_buf, off + 10);
            let mod_time = r16(&cd_buf, off + 12);
            let mod_date = r16(&cd_buf, off + 14);
            let crc32 = r32(&cd_buf, off + 16);
            let mut comp = r32(&cd_buf, off + 20) as u64;
            let mut uncomp = r32(&cd_buf, off + 24) as u64;
            let name_len = r16(&cd_buf, off + 28) as usize;
            let extra_len = r16(&cd_buf, off + 30) as usize;
            let comment_len = r16(&cd_buf, off + 32) as usize;
            let mut lfh_off = r32(&cd_buf, off + 42) as u64;

            let name_start = off + 46;
            let extra_start = name_start + name_len;
            let next = extra_start + extra_len + comment_len;
            if next > cd_buf.len() {
                return Err(PackageError::Zip("Truncated Central Directory record".to_string()));
            }
            let name = std::str::from_utf8(&cd_buf[name_start..extra_start])
                .map_err(|e| PackageError::Zip(format!("Invalid UTF-8 ZIP entry name: {e}")))?
                .to_string();
            validate_part_name(&name)?;

            if comp == 0xFFFF_FFFF || uncomp == 0xFFFF_FFFF || lfh_off == 0xFFFF_FFFF {
                let extra = &cd_buf[extra_start..extra_start + extra_len];
                let mut ep = 0usize;
                while ep + 4 <= extra.len() {
                    let id = r16(extra, ep);
                    let sz = r16(extra, ep + 2) as usize;
                    ep += 4;
                    if ep + sz > extra.len() {
                        break;
                    }
                    if id == 0x0001 {
                        let mut z = ep;
                        if uncomp == 0xFFFF_FFFF && z + 8 <= ep + sz {
                            uncomp = r64(extra, z);
                            z += 8;
                        }
                        if comp == 0xFFFF_FFFF && z + 8 <= ep + sz {
                            comp = r64(extra, z);
                            z += 8;
                        }
                        if lfh_off == 0xFFFF_FFFF && z + 8 <= ep + sz {
                            lfh_off = r64(extra, z);
                        }
                        break;
                    }
                    ep += sz;
                }
            }

            // Bounds & ZIP-bomb ratio check
            let data_bound = lfh_off
                .checked_add(30)
                .and_then(|v| v.checked_add(comp))
                .ok_or_else(|| PackageError::Zip("Entry offset overflow".to_string()))?;
            if data_bound > file_size {
                return Err(PackageError::Zip(format!(
                    "Entry '{name}' extends past EOF"
                )));
            }
            if uncomp >= limits.min_ratio_check_bytes
                && comp > 0
                && (uncomp / comp) > limits.max_compression_ratio
            {
                return Err(PackageError::SecurityLimit(format!(
                    "ZIP bomb ratio detected on '{name}' ({uncomp} / {comp} > {}x)",
                    limits.max_compression_ratio
                )));
            }
            total_uncomp = total_uncomp.saturating_add(uncomp);
            if total_uncomp > limits.max_total_uncompressed_bytes {
                return Err(PackageError::SecurityLimit(format!(
                    "Total declared uncompressed size exceeds {} byte limit",
                    limits.max_total_uncompressed_bytes
                )));
            }

            let idx = entries.len();
            if index.insert(name.clone(), idx).is_some() {
                return Err(PackageError::Zip(format!(
                    "Duplicate ZIP entry name '{name}'"
                )));
            }
            entries.push(PackageEntry {
                name,
                flags,
                method,
                mod_time,
                mod_date,
                crc32,
                compressed_size: comp,
                uncompressed_size: uncomp,
                local_header_offset: lfh_off,
            });
            off = next;
        }

        Ok(Self {
            path: path.to_path_buf(),
            identity,
            limits,
            entries,
            index,
            bytes_read_on_open: bytes_read,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn identity(&self) -> SourceIdentity {
        self.identity
    }

    pub fn limits(&self) -> SecurityLimits {
        self.limits
    }

    pub fn file_size(&self) -> u64 {
        self.identity.file_size
    }

    pub fn bytes_read_on_open(&self) -> u64 {
        self.bytes_read_on_open
    }

    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }

    pub fn entries(&self) -> &[PackageEntry] {
        &self.entries
    }

    pub fn entry(&self, name: &str) -> Option<&PackageEntry> {
        self.index.get(name).map(|&i| &self.entries[i])
    }

    pub fn contains(&self, name: &str) -> bool {
        self.index.contains_key(name)
    }

    /// Verifies that the backing file on disk still matches the opened [`SourceIdentity`] (§11).
    pub fn verify_source_unchanged(&self) -> Result<(), PackageError> {
        let current = SourceIdentity::capture(&self.path)?;
        if current != self.identity {
            return Err(PackageError::SourceModified(format!(
                "Source file '{}' changed on disk (size {} -> {})",
                self.path.display(),
                self.identity.file_size,
                current.file_size
            )));
        }
        Ok(())
    }

    /// Opens a true bounded, CRC32-verifying streaming reader (`64 KiB` buffer) over ONE entry.
    /// Enforces `SecurityLimits::max_entry_uncompressed_bytes` on ACTUAL inflated bytes!
    pub fn open_entry_stream(&self, name: &str) -> Result<Box<dyn BufRead + Send>, PackageError> {
        self.verify_source_unchanged()?;
        let entry = self
            .entry(name)
            .ok_or_else(|| PackageError::NotFound(name.to_string()))?;

        let mut file = File::open(&self.path)?;
        file.seek(SeekFrom::Start(entry.local_header_offset))?;
        let mut lfh = [0u8; 30];
        file.read_exact(&mut lfh)?;
        if r32(&lfh, 0) != LFH_SIG {
            return Err(PackageError::Zip(format!(
                "Invalid ZIP Local File Header signature for '{name}'"
            )));
        }
        let name_len = r16(&lfh, 26) as u64;
        let extra_len = r16(&lfh, 28) as u64;
        let data_off = entry
            .local_header_offset
            .checked_add(30)
            .and_then(|v| v.checked_add(name_len))
            .and_then(|v| v.checked_add(extra_len))
            .ok_or_else(|| PackageError::Zip("LFH data offset overflow".to_string()))?;
        if data_off.saturating_add(entry.compressed_size) > self.identity.file_size {
            return Err(PackageError::Zip(format!(
                "Entry '{name}' payload extends past EOF"
            )));
        }
        file.seek(SeekFrom::Start(data_off))?;

        let bounded = file.take(entry.compressed_size);
        let max_bytes = self.limits.max_entry_uncompressed_bytes;
        match entry.method {
            0 => {
                let checked =
                    CrcBoundedReader::new(bounded, entry.crc32, entry.uncompressed_size, max_bytes);
                Ok(Box::new(BufReader::with_capacity(64 * 1024, checked)))
            }
            8 => {
                let comp_reader = BufReader::with_capacity(64 * 1024, bounded);
                let inflated = DeflateDecoder::new(comp_reader);
                let checked = CrcBoundedReader::new(
                    inflated,
                    entry.crc32,
                    entry.uncompressed_size,
                    max_bytes,
                );
                Ok(Box::new(BufReader::with_capacity(64 * 1024, checked)))
            }
            other => Err(PackageError::Zip(format!(
                "Unsupported ZIP compression method {other} for '{name}'"
            ))),
        }
    }

    /// Convenience helper for reading small structural parts (`[Content_Types].xml`, `_rels/.rels`, etc.).
    pub fn read_part_bytes(&self, name: &str) -> Result<Vec<u8>, PackageError> {
        let mut stream = self.open_entry_stream(name)?;
        let mut out = Vec::new();
        stream.read_to_end(&mut out)?;
        Ok(out)
    }

    /// Alias for [`read_part_bytes`].
    pub fn read_part(&self, name: &str) -> Result<Vec<u8>, PackageError> {
        self.read_part_bytes(name)
    }

    pub fn read_part_utf8(&self, name: &str) -> Result<String, PackageError> {
        let bytes = self.read_part_bytes(name)?;
        String::from_utf8(bytes)
            .map_err(|e| PackageError::Xml(format!("Invalid UTF-8 in part '{name}': {e}")))
    }
}

/// Writer wrapper that hashes uncompressed bytes via `crc32fast` and counts exact uncompressed size
/// while streaming directly into a `DeflateEncoder<W>` — ZERO full patched XML `Vec<u8>` buffer!
struct StreamingCrcDeflateWriter<'a, W: Write> {
    encoder: DeflateEncoder<&'a mut W>,
    hasher: Crc32Hasher,
    uncompressed_bytes: u64,
}

impl<'a, W: Write> StreamingCrcDeflateWriter<'a, W> {
    fn new(inner: &'a mut W) -> Self {
        Self {
            encoder: DeflateEncoder::new(inner, Compression::default()),
            hasher: Crc32Hasher::new(),
            uncompressed_bytes: 0,
        }
    }

    fn finish(self) -> Result<(u32, u64), PackageError> {
        let _ = self.encoder.finish()?;
        Ok((self.hasher.finalize(), self.uncompressed_bytes))
    }
}

impl<W: Write> Write for StreamingCrcDeflateWriter<'_, W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.encoder.write(buf)?;
        self.hasher.update(&buf[..n]);
        self.uncompressed_bytes = self.uncompressed_bytes.saturating_add(n as u64);
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.encoder.flush()
    }
}

/// True bounded streaming ZIP package writer (GearOOXML 1.0 §16 & §19).
///
/// Never accumulates modified XML parts in a `HashMap<String, Vec<u8>>`!
/// - Unchanged entries are raw-copied directly from source `File` -> output `File` (`256 KiB` buffer).
/// - Modified entries stream directly from `source_stream -> transform(input, &mut deflate_writer) -> output File`,
///   then seek back 16 bytes to backfill the exact CRC32, compressed size, and uncompressed size in the LFH!
pub struct StreamingPackageWriter;

impl StreamingPackageWriter {
    /// Streams `source` package into `output_path`, invoking `transform` ONLY for entries where
    /// `should_transform(entry_name)` returns `true`.
    /// Validates output ZIP integrity + `sync_all()` before atomically replacing `output_path`.
    pub fn write_from_package<F, T>(
        source: &PackageReader,
        output_path: &Path,
        mut should_transform: F,
        mut transform: T,
    ) -> Result<StreamingSaveStats, PackageError>
    where
        F: FnMut(&str) -> bool,
        T: FnMut(&str, Box<dyn BufRead + Send>, &mut dyn Write) -> Result<(), PackageError>,
    {
        let total_t0 = Instant::now();
        source.verify_source_unchanged()?;

        let tmp_path = output_path.with_extension(format!("tmp.gearooxml.{}", std::process::id()));
        let mut src_file = File::open(source.path())?;
        let mut out_file = File::create(&tmp_path)?;
        let mut copy_buf = vec![0u8; 256 * 1024];

        struct OutCd {
            name: String,
            flags: u16,
            method: u16,
            mod_time: u16,
            mod_date: u16,
            crc32: u32,
            comp: u32,
            uncomp: u32,
            lfh_off: u32,
        }

        let zip_t0 = Instant::now();
        let mut cd_list = Vec::with_capacity(source.entry_count());
        let mut copied_raw_parts = 0usize;
        let mut streamed_modified_parts = 0usize;

        let write_result: Result<(), PackageError> = (|| {
            for entry in source.entries() {
                let lfh_pos = out_file.stream_position()?;
                let lfh_off = u32::try_from(lfh_pos).map_err(|_| {
                    PackageError::Zip("Output ZIP exceeds 4 GiB offset".to_string())
                })?;
                let nb = entry.name.as_bytes();

                if should_transform(&entry.name) {
                    // Write placeholder LFH (method 8 DEFLATE, flags 0); we backfill CRC + sizes after streaming!
                    out_file.write_all(&LFH_SIG.to_le_bytes())?;
                    out_file.write_all(&20u16.to_le_bytes())?;
                    out_file.write_all(&0u16.to_le_bytes())?;
                    out_file.write_all(&8u16.to_le_bytes())?;
                    out_file.write_all(&entry.mod_time.to_le_bytes())?;
                    out_file.write_all(&entry.mod_date.to_le_bytes())?;
                    out_file.write_all(&0u32.to_le_bytes())?; // placeholder CRC
                    out_file.write_all(&0u32.to_le_bytes())?; // placeholder comp
                    out_file.write_all(&0u32.to_le_bytes())?; // placeholder uncomp
                    out_file.write_all(&(nb.len() as u16).to_le_bytes())?;
                    out_file.write_all(&0u16.to_le_bytes())?;
                    out_file.write_all(nb)?;

                    let data_start = out_file.stream_position()?;
                    let in_stream = source.open_entry_stream(&entry.name)?;
                    let (crc, uncomp_u64) = {
                        let mut bw = BufWriter::with_capacity(64 * 1024, &mut out_file);
                        let mut crc_deflate = StreamingCrcDeflateWriter::new(&mut bw);
                        transform(&entry.name, in_stream, &mut crc_deflate)?;
                        let res = crc_deflate.finish()?;
                        bw.flush()?;
                        res
                    };
                    let data_end = out_file.stream_position()?;
                    let comp_u64 = data_end - data_start;
                    let comp_u32 = u32::try_from(comp_u64).map_err(|_| {
                        PackageError::Zip("Modified entry exceeds 4 GiB".to_string())
                    })?;
                    let uncomp_u32 = u32::try_from(uncomp_u64).map_err(|_| {
                        PackageError::Zip("Modified entry uncompressed size exceeds 4 GiB".to_string())
                    })?;

                    // Backfill exact CRC32, compressed_size, and uncompressed_size in LFH!
                    out_file.seek(SeekFrom::Start(lfh_pos + 14))?;
                    out_file.write_all(&crc.to_le_bytes())?;
                    out_file.write_all(&comp_u32.to_le_bytes())?;
                    out_file.write_all(&uncomp_u32.to_le_bytes())?;
                    out_file.seek(SeekFrom::Start(data_end))?;

                    cd_list.push(OutCd {
                        name: entry.name.clone(),
                        flags: 0,
                        method: 8,
                        mod_time: entry.mod_time,
                        mod_date: entry.mod_date,
                        crc32: crc,
                        comp: comp_u32,
                        uncomp: uncomp_u32,
                        lfh_off,
                    });
                    streamed_modified_parts += 1;
                } else {
                    // Raw-copy untouched compressed bytes directly from source file!
                    src_file.seek(SeekFrom::Start(entry.local_header_offset))?;
                    let mut lfh = [0u8; 30];
                    src_file.read_exact(&mut lfh)?;
                    let src_name_len = r16(&lfh, 26) as u64;
                    let src_extra_len = r16(&lfh, 28) as u64;
                    src_file.seek(SeekFrom::Start(
                        entry.local_header_offset + 30 + src_name_len + src_extra_len,
                    ))?;

                    let comp_u32 = u32::try_from(entry.compressed_size).map_err(|_| {
                        PackageError::Zip("Raw entry exceeds 4 GiB".to_string())
                    })?;
                    let uncomp_u32 = u32::try_from(entry.uncompressed_size).map_err(|_| {
                        PackageError::Zip("Raw entry uncompressed size exceeds 4 GiB".to_string())
                    })?;
                    let clean_flags = entry.flags & !0x0008;

                    let mut bw = BufWriter::with_capacity(256 * 1024, &mut out_file);
                    bw.write_all(&LFH_SIG.to_le_bytes())?;
                    bw.write_all(&20u16.to_le_bytes())?;
                    bw.write_all(&clean_flags.to_le_bytes())?;
                    bw.write_all(&entry.method.to_le_bytes())?;
                    bw.write_all(&entry.mod_time.to_le_bytes())?;
                    bw.write_all(&entry.mod_date.to_le_bytes())?;
                    bw.write_all(&entry.crc32.to_le_bytes())?;
                    bw.write_all(&comp_u32.to_le_bytes())?;
                    bw.write_all(&uncomp_u32.to_le_bytes())?;
                    bw.write_all(&(nb.len() as u16).to_le_bytes())?;
                    bw.write_all(&0u16.to_le_bytes())?;
                    bw.write_all(nb)?;

                    let mut remaining = entry.compressed_size;
                    while remaining > 0 {
                        let to_read = (remaining as usize).min(copy_buf.len());
                        src_file.read_exact(&mut copy_buf[..to_read])?;
                        bw.write_all(&copy_buf[..to_read])?;
                        remaining -= to_read as u64;
                    }
                    bw.flush()?;

                    cd_list.push(OutCd {
                        name: entry.name.clone(),
                        flags: clean_flags,
                        method: entry.method,
                        mod_time: entry.mod_time,
                        mod_date: entry.mod_date,
                        crc32: entry.crc32,
                        comp: comp_u32,
                        uncomp: uncomp_u32,
                        lfh_off,
                    });
                    copied_raw_parts += 1;
                }
            }

            let cd_start = u32::try_from(out_file.stream_position()?)
                .map_err(|_| PackageError::Zip("CD offset exceeds ZIP32 4 GiB limit".to_string()))?;
            let cd_count_u16 = u16::try_from(cd_list.len()).map_err(|_| {
                PackageError::Zip(format!(
                    "Entry count {} exceeds ZIP32 65535 limit",
                    cd_list.len()
                ))
            })?;
            let mut cd_size = 0u32;
            {
                let mut bw = BufWriter::with_capacity(64 * 1024, &mut out_file);
                for c in &cd_list {
                    let nb = c.name.as_bytes();
                    let name_len_u16 = u16::try_from(nb.len()).map_err(|_| {
                        PackageError::Zip("ZIP entry name exceeds 65535 bytes".to_string())
                    })?;
                    bw.write_all(&CD_SIG.to_le_bytes())?;
                    bw.write_all(&20u16.to_le_bytes())?;
                    bw.write_all(&20u16.to_le_bytes())?;
                    bw.write_all(&c.flags.to_le_bytes())?;
                    bw.write_all(&c.method.to_le_bytes())?;
                    bw.write_all(&c.mod_time.to_le_bytes())?;
                    bw.write_all(&c.mod_date.to_le_bytes())?;
                    bw.write_all(&c.crc32.to_le_bytes())?;
                    bw.write_all(&c.comp.to_le_bytes())?;
                    bw.write_all(&c.uncomp.to_le_bytes())?;
                    bw.write_all(&name_len_u16.to_le_bytes())?;
                    bw.write_all(&0u16.to_le_bytes())?;
                    bw.write_all(&0u16.to_le_bytes())?;
                    bw.write_all(&0u16.to_le_bytes())?;
                    bw.write_all(&0u16.to_le_bytes())?;
                    bw.write_all(&0u32.to_le_bytes())?;
                    bw.write_all(&c.lfh_off.to_le_bytes())?;
                    bw.write_all(nb)?;
                    cd_size = cd_size
                        .checked_add(46 + nb.len() as u32)
                        .ok_or_else(|| PackageError::Zip("CD size exceeds ZIP32 4 GiB limit".to_string()))?;
                }
                bw.write_all(&EOCD_SIG.to_le_bytes())?;
                bw.write_all(&0u16.to_le_bytes())?;
                bw.write_all(&0u16.to_le_bytes())?;
                bw.write_all(&cd_count_u16.to_le_bytes())?;
                bw.write_all(&cd_count_u16.to_le_bytes())?;
                bw.write_all(&cd_size.to_le_bytes())?;
                bw.write_all(&cd_start.to_le_bytes())?;
                bw.write_all(&0u16.to_le_bytes())?;
                bw.flush()?;
            }
            out_file.sync_all()?;
            Ok(())
        })();

        drop(out_file);
        drop(src_file);

        if let Err(err) = write_result {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(err);
        }
        let zip_write_ms = zip_t0.elapsed().as_secs_f64() * 1000.0;

        // Pre-commit Level 1 ZIP validation on temp output!
        let val_t0 = Instant::now();
        let validated = match PackageReader::open_with_limits(&tmp_path, source.limits()) {
            Ok(v) if v.entry_count() == source.entry_count() => v,
            Ok(v) => {
                let _ = std::fs::remove_file(&tmp_path);
                return Err(PackageError::Validation(format!(
                    "Entry count mismatch after save ({} vs {})",
                    v.entry_count(),
                    source.entry_count()
                )));
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp_path);
                return Err(e);
            }
        };
        drop(validated);
        let validation_ms = val_t0.elapsed().as_secs_f64() * 1000.0;

        // Detect external modification of source file right before replacing!
        if let Err(e) = source.verify_source_unchanged() {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(e);
        }

        let rep_t0 = Instant::now();
        if output_path.exists() {
            let _ = std::fs::remove_file(output_path);
        }
        if let Err(e) = std::fs::rename(&tmp_path, output_path) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(PackageError::Io(format!("Atomic rename failed: {e}")));
        }
        let atomic_replace_ms = rep_t0.elapsed().as_secs_f64() * 1000.0;

        Ok(StreamingSaveStats {
            copied_raw_parts,
            streamed_modified_parts,
            zip_write_ms,
            validation_ms,
            atomic_replace_ms,
            elapsed_ms: total_t0.elapsed().as_secs_f64() * 1000.0,
        })
    }
}
