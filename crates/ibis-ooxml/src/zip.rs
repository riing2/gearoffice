// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! ZIP archives as OOXML packages use them: reading the central directory
//! and stored or deflated entries, and writing an archive whose entries are
//! either copied as they were compressed or compressed anew.
//!
//! No encryption, no multi-disk archives, no ZIP64 (packages over 4 GiB are
//! rejected).

use std::sync::Arc;

use crate::Error;

const END_OF_CENTRAL_DIRECTORY: u32 = 0x0605_4b50;
const CENTRAL_DIRECTORY_HEADER: u32 = 0x0201_4b50;
const LOCAL_FILE_HEADER: u32 = 0x0403_4b50;

/// Stored (no compression).
pub const STORED: u16 = 0;
/// Deflate.
pub const DEFLATED: u16 = 8;

/// Maximum uncompressed size of a single ZIP entry (512 MiB) to defend against decompression bombs.
pub const MAX_ENTRY_UNCOMPRESSED: usize = 512 * 1024 * 1024;
/// Maximum total declared uncompressed size across all entries in a ZIP package (2 GiB).
pub const MAX_TOTAL_UNCOMPRESSED: u64 = 2 * 1024 * 1024 * 1024;
/// Entries larger than this threshold with an extreme inflation ratio are rejected as ZIP bombs.
const BOMB_RATIO_THRESHOLD_BYTES: usize = 32 * 1024 * 1024;
const MAX_SUSPICIOUS_RATIO: usize = 200;

/// Reject unsafe ZIP entry names (path traversal, absolute paths, Windows drive prefixes, NUL bytes).
pub fn validate_entry_name(name: &str) -> Result<(), Error> {
    if name.is_empty() {
        return Err(Error::new("空の ZIP エントリ名は許可されていません"));
    }
    if name.contains('\0') {
        return Err(Error::new("不正な NUL 文字を含む ZIP エントリ名です"));
    }
    if name.starts_with('/') || name.starts_with('\\') {
        return Err(Error::new(format!("絶対パスの ZIP エントリ名は許可されていません: {name}")));
    }
    let bytes = name.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(Error::new(format!("ドライブ指定を含む ZIP エントリ名は許可されていません: {name}")));
    }
    if name.split(['/', '\\']).any(|seg| seg == "..") {
        return Err(Error::new(format!("パストラバーサルを含む ZIP エントリ名は許可されていません: {name}")));
    }
    Ok(())
}

/// General purpose flag: sizes and CRC follow the data in a descriptor.
const FLAG_DATA_DESCRIPTOR: u16 = 1 << 3;
/// General purpose flag: the name is UTF-8.
const FLAG_UTF8: u16 = 1 << 11;

/// An entry's header fields, kept to write it back as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntryMeta {
    pub version_made_by: u16,
    pub version_needed: u16,
    pub flags: u16,
    pub time: u16,
    pub date: u16,
    pub internal_attributes: u16,
    pub external_attributes: u32,
}

impl EntryMeta {
    /// For a new entry: 1980-01-01 00:00, as Office writes, so that the same
    /// content always makes the same file.
    pub fn new() -> Self {
        Self { version_made_by: 20, version_needed: 20, flags: 0, time: 0, date: 0x0021, internal_attributes: 0, external_attributes: 0 }
    }
}

impl Default for EntryMeta {
    fn default() -> Self {
        Self::new()
    }
}

/// An entry of an archive that was read: where its compressed data is.
#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub method: u16,
    pub crc: u32,
    pub compressed_size: usize,
    pub size: usize,
    pub meta: EntryMeta,
    /// Offset of the compressed data in the archive.
    data_offset: usize,
    /// The local header (with name and extra field) as written.
    local_header: std::ops::Range<usize>,
    /// The data descriptor after the data, if any, as written.
    descriptor: std::ops::Range<usize>,
    /// The central directory record as written.
    central: std::ops::Range<usize>,
}

/// An archive read from bytes.
#[derive(Clone)]
pub struct Archive {
    data: Arc<[u8]>,
    /// In the order of the central directory.
    entries: Vec<Entry>,
    /// The archive's comment.
    comment: Vec<u8>,
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

impl Archive {
    pub fn new(data: Arc<[u8]>) -> Result<Self, Error> {
        let bad = || Error::new("ZIP 形式ではないか、壊れています");
        let d = &data[..];
        // The end record is 22 bytes plus a comment of up to 64 KiB.
        let search_from = d.len().saturating_sub(22 + 0xffff);
        let end = (search_from..d.len().saturating_sub(21))
            .rev()
            .find(|&i| u32_at(d, i) == Some(END_OF_CENTRAL_DIRECTORY))
            .ok_or_else(bad)?;
        let count = u16_at(d, end + 10).ok_or_else(bad)? as usize;
        let mut at = u32_at(d, end + 16).ok_or_else(bad)? as usize;
        if at == 0xffff_ffff || count == 0xffff {
            return Err(Error::new("ZIP64 形式には対応していません"));
        }
        let mut entries = Vec::with_capacity(count);
        let mut total_uncompressed: u64 = 0;
        for _ in 0..count {
            if u32_at(d, at) != Some(CENTRAL_DIRECTORY_HEADER) {
                return Err(bad());
            }
            let f16 = |offset: usize| at.checked_add(offset).and_then(|p| u16_at(d, p)).ok_or_else(bad);
            let f32 = |offset: usize| at.checked_add(offset).and_then(|p| u32_at(d, p)).ok_or_else(bad);
            let meta = EntryMeta {
                version_made_by: f16(4)?,
                version_needed: f16(6)?,
                flags: f16(8)?,
                time: f16(12)?,
                date: f16(14)?,
                internal_attributes: f16(36)?,
                external_attributes: f32(38)?,
            };
            let method = f16(10)?;
            let crc = f32(16)?;
            let compressed_size = f32(20)? as usize;
            let size = f32(24)? as usize;
            let name_len = f16(28)? as usize;
            let extra_len = f16(30)? as usize;
            let comment_len = f16(32)? as usize;
            let local = f32(42)? as usize;
            let name_start = at.checked_add(46).ok_or_else(bad)?;
            let name_end = name_start.checked_add(name_len).ok_or_else(bad)?;
            let name = d.get(name_start..name_end).ok_or_else(bad)?;
            let name = String::from_utf8_lossy(name).into_owned();
            validate_entry_name(&name)?;
            if size > MAX_ENTRY_UNCOMPRESSED {
                return Err(Error::new(format!("{name} の展開後サイズが上限を超えています（ZIP ボム保護）")));
            }
            if method == DEFLATED && size > BOMB_RATIO_THRESHOLD_BYTES && (compressed_size == 0 || size / compressed_size > MAX_SUSPICIOUS_RATIO) {
                return Err(Error::new(format!("{name} の圧縮率が異常です（ZIP ボム保護）")));
            }
            total_uncompressed = total_uncompressed
                .checked_add(size as u64)
                .filter(|&t| t <= MAX_TOTAL_UNCOMPRESSED)
                .ok_or_else(|| Error::new("アーカイブ全体の展開後サイズが上限を超えています（ZIP ボム保護）"))?;
            if u32_at(d, local) != Some(LOCAL_FILE_HEADER) {
                return Err(Error::new(format!("{name} の位置が正しくありません")));
            }
            // The local header repeats name and extra field with its own lengths.
            let local_name = local.checked_add(26).and_then(|p| u16_at(d, p)).ok_or_else(bad)? as usize;
            let local_extra = local.checked_add(28).and_then(|p| u16_at(d, p)).ok_or_else(bad)? as usize;
            let data_offset = local
                .checked_add(30)
                .and_then(|p| p.checked_add(local_name))
                .and_then(|p| p.checked_add(local_extra))
                .ok_or_else(bad)?;
            let data_end = data_offset.checked_add(compressed_size).ok_or_else(bad)?;
            if data_end > d.len() {
                return Err(Error::new(format!("{name} が途中で切れています")));
            }
            // A data descriptor: CRC and sizes, with or without its signature.
            let descriptor_len = if meta.flags & FLAG_DATA_DESCRIPTOR == 0 {
                0
            } else if u32_at(d, data_end) == Some(0x0807_4b50) {
                16
            } else {
                12
            };
            let central_len = 46usize
                .checked_add(name_len)
                .and_then(|n| n.checked_add(extra_len))
                .and_then(|n| n.checked_add(comment_len))
                .ok_or_else(bad)?;
            let central_end = at.checked_add(central_len).ok_or_else(bad)?;
            if central_end > d.len() {
                return Err(bad());
            }
            entries.push(Entry {
                name,
                method,
                crc,
                compressed_size,
                size,
                meta,
                data_offset,
                local_header: local..data_offset,
                descriptor: data_end..data_end.saturating_add(descriptor_len).min(d.len()),
                central: at..central_end,
            });
            at = central_end;
        }
        let comment_len = u16_at(d, end + 20).unwrap_or(0) as usize;
        let comment = d.get(end + 22..end + 22 + comment_len).unwrap_or(&[]).to_vec();
        Ok(Self { data, entries, comment })
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The archive's comment.
    pub fn comment(&self) -> &[u8] {
        &self.comment
    }

    /// The compressed bytes of `entry`, as stored.
    pub fn raw(&self, entry: &Entry) -> &[u8] {
        &self.data[entry.data_offset..entry.data_offset + entry.compressed_size]
    }

    /// The uncompressed bytes of `entry`.
    pub fn read(&self, entry: &Entry) -> Result<Vec<u8>, Error> {
        let bad = || Error::new(format!("{} を展開できません", entry.name));
        if entry.size > MAX_ENTRY_UNCOMPRESSED {
            return Err(Error::new(format!("{} の展開後サイズが上限を超えています（ZIP ボム保護）", entry.name)));
        }
        let raw = self.raw(entry);
        let bytes = match entry.method {
            STORED => raw.to_vec(),
            DEFLATED => {
                let limit = entry.size.min(MAX_ENTRY_UNCOMPRESSED).max(1);
                miniz_oxide::inflate::decompress_to_vec_with_limit(raw, limit).map_err(|_| bad())?
            }
            _ => return Err(Error::new(format!("{} の圧縮方式には対応していません", entry.name))),
        };
        if bytes.len() != entry.size {
            return Err(bad());
        }
        if entry.crc != 0 && crc32(&bytes) != entry.crc {
            return Err(Error::new(format!("{} の CRC-32 が一致しません（破損データ）", entry.name)));
        }
        Ok(bytes)
    }
}

/// Writes an archive, entry by entry.
pub struct Writer {
    out: Vec<u8>,
    central: Vec<u8>,
    count: usize,
    comment: Vec<u8>,
}

impl Writer {
    pub fn new() -> Self {
        Self { out: Vec::new(), central: Vec::new(), count: 0, comment: Vec::new() }
    }

    /// Set the archive's comment.
    pub fn set_comment(&mut self, comment: &[u8]) {
        self.comment = comment[..comment.len().min(0xffff)].to_vec();
    }

    /// Copy `entry` of `archive` exactly as it was written there: local
    /// header (with its extra field), data, data descriptor and central
    /// directory record (only its offset changes).
    pub fn copy(&mut self, archive: &Archive, entry: &Entry) -> Result<(), Error> {
        if self.out.len() > u32::MAX as usize {
            return Err(Error::new("4 GiB を超えるファイルは保存できません"));
        }
        let offset = self.out.len() as u32;
        let d = &archive.data;
        self.out.extend_from_slice(&d[entry.local_header.clone()]);
        self.out.extend_from_slice(archive.raw(entry));
        self.out.extend_from_slice(&d[entry.descriptor.clone()]);
        let start = self.central.len();
        self.central.extend_from_slice(&d[entry.central.clone()]);
        self.central[start + 42..start + 46].copy_from_slice(&offset.to_le_bytes());
        self.count += 1;
        Ok(())
    }

    /// Add an entry whose data is already compressed with `method`.
    #[allow(clippy::too_many_arguments)]
    pub fn add_raw(&mut self, name: &str, meta: EntryMeta, method: u16, crc: u32, size: usize, raw: &[u8]) -> Result<(), Error> {
        if self.out.len() > u32::MAX as usize || raw.len() > u32::MAX as usize || size > u32::MAX as usize {
            return Err(Error::new("4 GiB を超えるファイルは保存できません"));
        }
        // Sizes and CRC go in the headers; no data descriptor follows.
        let mut flags = meta.flags & !FLAG_DATA_DESCRIPTOR;
        if !name.is_ascii() {
            flags |= FLAG_UTF8;
        }
        let offset = self.out.len() as u32;
        let name_bytes = name.as_bytes();
        let o = &mut self.out;
        o.extend(LOCAL_FILE_HEADER.to_le_bytes());
        o.extend(meta.version_needed.to_le_bytes());
        o.extend(flags.to_le_bytes());
        o.extend(method.to_le_bytes());
        o.extend(meta.time.to_le_bytes());
        o.extend(meta.date.to_le_bytes());
        o.extend(crc.to_le_bytes());
        o.extend((raw.len() as u32).to_le_bytes());
        o.extend((size as u32).to_le_bytes());
        o.extend((name_bytes.len() as u16).to_le_bytes());
        o.extend(0u16.to_le_bytes());
        o.extend(name_bytes);
        o.extend(raw);

        let c = &mut self.central;
        c.extend(CENTRAL_DIRECTORY_HEADER.to_le_bytes());
        c.extend(meta.version_made_by.to_le_bytes());
        c.extend(meta.version_needed.to_le_bytes());
        c.extend(flags.to_le_bytes());
        c.extend(method.to_le_bytes());
        c.extend(meta.time.to_le_bytes());
        c.extend(meta.date.to_le_bytes());
        c.extend(crc.to_le_bytes());
        c.extend((raw.len() as u32).to_le_bytes());
        c.extend((size as u32).to_le_bytes());
        c.extend((name_bytes.len() as u16).to_le_bytes());
        c.extend(0u16.to_le_bytes()); // extra
        c.extend(0u16.to_le_bytes()); // comment
        c.extend(0u16.to_le_bytes()); // disk
        c.extend(meta.internal_attributes.to_le_bytes());
        c.extend(meta.external_attributes.to_le_bytes());
        c.extend(offset.to_le_bytes());
        c.extend(name_bytes);
        self.count += 1;
        Ok(())
    }

    /// Add an entry, compressing `data` with deflate (or storing it when it is empty).
    pub fn add(&mut self, name: &str, meta: EntryMeta, data: &[u8]) -> Result<(), Error> {
        let crc = crc32(data);
        // An empty entry, and the `mimetype` of an OpenDocument package (which the specification wants stored, so that the kind of
        // file can be told from its first bytes), are stored as they are.
        if data.is_empty() || name == "mimetype" {
            return self.add_raw(name, meta, STORED, crc, data.len(), data);
        }
        // A big part (a sheet of tens of thousands of cells) is compressed fast: saving it took seconds at level 6, for a few percent more size.
        let compressed = miniz_oxide::deflate::compress_to_vec(data, if data.len() > 2_000_000 { 1 } else { 6 });
        self.add_raw(name, meta, DEFLATED, crc, data.len(), &compressed)
    }

    pub fn finish(mut self) -> Result<Vec<u8>, Error> {
        if self.count > 0xfffe {
            return Err(Error::new("パーツが多すぎて保存できません"));
        }
        let offset = self.out.len() as u32;
        let size = self.central.len() as u32;
        self.out.extend_from_slice(&self.central);
        let o = &mut self.out;
        o.extend(END_OF_CENTRAL_DIRECTORY.to_le_bytes());
        o.extend(0u16.to_le_bytes());
        o.extend(0u16.to_le_bytes());
        o.extend((self.count as u16).to_le_bytes());
        o.extend((self.count as u16).to_le_bytes());
        o.extend(size.to_le_bytes());
        o.extend(offset.to_le_bytes());
        o.extend((self.comment.len() as u16).to_le_bytes());
        o.extend_from_slice(&self.comment);
        Ok(self.out)
    }
}

impl Default for Writer {
    fn default() -> Self {
        Self::new()
    }
}

/// CRC-32 (IEEE 802.3), as ZIP uses.
pub fn crc32(data: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let mut table = [0u32; 256];
        for (i, entry) in table.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            *entry = c;
        }
        table
    });
    let mut crc = 0xffff_ffffu32;
    for &b in data {
        crc = table[((crc ^ b as u32) & 0xff) as usize] ^ (crc >> 8);
    }
    crc ^ 0xffff_ffff
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_of_known_input() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn written_archive_reads_back() {
        let mut w = Writer::new();
        w.add("[Content_Types].xml", EntryMeta::new(), b"<Types/>").unwrap();
        w.add("a/\u{3042}.xml", EntryMeta::new(), &b"<x>hello hello hello</x>".repeat(50)).unwrap();
        w.add("empty", EntryMeta::new(), b"").unwrap();
        let bytes = w.finish().unwrap();
        let archive = Archive::new(bytes.into()).unwrap();
        let names: Vec<_> = archive.entries().iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["[Content_Types].xml", "a/\u{3042}.xml", "empty"]);
        assert_eq!(archive.read(&archive.entries()[1]).unwrap(), b"<x>hello hello hello</x>".repeat(50));
        assert_eq!(archive.entries()[1].method, DEFLATED);
        assert_eq!(archive.read(&archive.entries()[2]).unwrap(), b"");
    }

    #[test]
    fn raw_copy_keeps_the_bytes() {
        let mut w = Writer::new();
        w.add("x", EntryMeta { time: 0x1234, date: 0x5678, ..EntryMeta::new() }, &b"abc".repeat(100)).unwrap();
        let first = w.finish().unwrap();
        let a = Archive::new(first.clone().into()).unwrap();
        let e = &a.entries()[0];
        let mut w = Writer::new();
        w.add_raw(&e.name, e.meta, e.method, e.crc, e.size, a.raw(e)).unwrap();
        assert_eq!(w.finish().unwrap(), first);
    }

    #[test]
    fn verbatim_copy_keeps_extra_fields_and_descriptors() {
        // An entry with a padded local header and a data descriptor, as Excel writes.
        let mut z = Vec::new();
        let body = b"hello";
        let crc = crc32(body);
        z.extend(LOCAL_FILE_HEADER.to_le_bytes());
        z.extend([20, 0, 8, 0, 0, 0, 0, 0, 0, 0]); // version, flags (descriptor), method, time, date
        z.extend([0u8; 12]); // crc and sizes in the descriptor
        z.extend(1u16.to_le_bytes());
        z.extend(4u16.to_le_bytes());
        z.extend(b"a");
        z.extend([0u8; 4]);
        z.extend(body);
        z.extend(0x0807_4b50u32.to_le_bytes());
        z.extend(crc.to_le_bytes());
        z.extend(5u32.to_le_bytes());
        z.extend(5u32.to_le_bytes());
        let cd = z.len() as u32;
        z.extend(CENTRAL_DIRECTORY_HEADER.to_le_bytes());
        z.extend([20, 0, 20, 0, 8, 0, 0, 0, 0, 0, 0, 0]);
        z.extend(crc.to_le_bytes());
        z.extend(5u32.to_le_bytes());
        z.extend(5u32.to_le_bytes());
        z.extend(1u16.to_le_bytes());
        z.extend([0; 12]);
        z.extend(0u32.to_le_bytes());
        z.extend(b"a");
        let cd_len = z.len() as u32 - cd;
        z.extend(END_OF_CENTRAL_DIRECTORY.to_le_bytes());
        z.extend([0, 0, 0, 0, 1, 0, 1, 0]);
        z.extend(cd_len.to_le_bytes());
        z.extend(cd.to_le_bytes());
        z.extend(2u16.to_le_bytes());
        z.extend(b"hi");
        let a = Archive::new(z.clone().into()).unwrap();
        assert_eq!(a.read(&a.entries()[0]).unwrap(), body);
        let mut w = Writer::new();
        w.set_comment(a.comment());
        w.copy(&a, &a.entries()[0]).unwrap();
        assert_eq!(w.finish().unwrap(), z);
    }

    #[test]
    fn rejects_non_zip() {
        assert!(Archive::new(Arc::from(&b"not a zip file at all, just some text"[..])).is_err());
    }

    #[test]
    fn rejects_path_traversal_and_unsafe_entry_names() {
        for bad_name in ["../evil.xml", "word/../../evil.xml", "/etc/passwd", "\\Windows\\win.ini", "C:evil.xml", "word/a\0b.xml"] {
            let mut w = Writer::new();
            w.add(bad_name, EntryMeta::new(), b"<x/>").unwrap();
            let bytes = w.finish().unwrap();
            assert!(Archive::new(bytes.into()).is_err(), "must reject unsafe name {bad_name:?}");
        }
    }

    #[test]
    fn rejects_zip_bomb_oversized_and_extreme_ratio() {
        // Craft a valid deflated 16-byte stream whose central directory falsely claims 600 MiB uncompressed.
        let mut w = Writer::new();
        w.add("bomb.xml", EntryMeta::new(), &b"0".repeat(256)).unwrap();
        let mut bytes = w.finish().unwrap();
        // Patch uncompressed size in central directory (offset +24 from PK\x01\x02) to 600 MiB.
        let cd_pos = bytes.windows(4).position(|w| w == CENTRAL_DIRECTORY_HEADER.to_le_bytes()).unwrap();
        let huge: u32 = 600 * 1024 * 1024;
        bytes[cd_pos + 24..cd_pos + 28].copy_from_slice(&huge.to_le_bytes());
        assert!(Archive::new(bytes.clone().into()).is_err(), "must reject entry > 512 MiB");

        // Patch uncompressed size to 64 MiB (under 512 MiB, but > 200x compression ratio vs ~15 bytes compressed).
        let ratio_bomb: u32 = 64 * 1024 * 1024;
        bytes[cd_pos + 24..cd_pos + 28].copy_from_slice(&ratio_bomb.to_le_bytes());
        assert!(Archive::new(bytes.into()).is_err(), "must reject extreme compression ratio bomb");
    }

    #[test]
    fn detects_corrupted_crc32_on_read() {
        let mut w = Writer::new();
        w.add("word/document.xml", EntryMeta::new(), b"<w:document/>").unwrap();
        let mut bytes = w.finish().unwrap();
        // Flip a bit in the central directory CRC-32 (offset +16 from PK\x01\x02).
        let cd_pos = bytes.windows(4).position(|w| w == CENTRAL_DIRECTORY_HEADER.to_le_bytes()).unwrap();
        bytes[cd_pos + 16] ^= 0xff;
        let archive = Archive::new(bytes.into()).unwrap();
        assert!(archive.read(&archive.entries()[0]).is_err(), "must detect CRC-32 mismatch");
    }
}
