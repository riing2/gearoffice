// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! True Streaming, Transactional, Pre-Replacement-Validated ODF Patcher (`gear-odf` 1.1, §§6–7).
//!
//! Guarantees:
//! - **ZERO monolithic `patched_content: Vec<u8>` and ZERO monolithic `out_zip: Vec<u8>`!**
//!   Streams patched `content.xml` directly through `DeflateEncoder` into a sibling temp file on disk.
//! - Writes `mimetype` as the **FIRST UNCOMPRESSED (STORED, method 0)** ZIP entry per OASIS ODF 1.2/1.3.
//! - Copies all untouched parts (`META-INF/manifest.xml`, `styles.xml`, `meta.xml`, `settings.xml`,
//!   embedded media, custom XML) **byte-for-byte**.
//! - Handles edits BEYOND the existing XML row range by emitting compressed empty row filler before `</table:table>`.
//! - **Pre-Replacement Validation Gate (P0):**
//!   1. Verifies `patched_cells == edits.len()` (no dropped mutations!).
//!   2. Validates `tmp_ods` via `OdfPackage::open`, `mimetype` entry 0 method 0, CRC32 + streaming XML well-formedness!
//!   3. Verifies source conflict stamp (if saving in-place, aborts if `src_ods` changed externally mid-save!).
//!   4. ONLY THEN atomically replaces `dst_ods` (leaving original file byte-for-byte intact on ANY error!).

use std::collections::{BTreeMap, HashMap};
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use crc32fast::Hasher as Crc32Hasher;
use flate2::Compression;
use flate2::write::DeflateEncoder;
use gear_ooxml::{
    BorrowedEvent, XmlScratch, XmlStreamReader, escape_xml_attr, escape_xml_text, local_name_str,
};

use crate::error::OdfError;
use crate::formula::translate_a1_to_openformula;
use crate::package::{MIMETYPE_ODS, OdfPackage};
use crate::repeated::OdfCellValue;

static TMP_SAVE_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
pub struct OdfCellEdit {
    pub sheet_index: usize,
    pub row: u32,
    pub col: u32,
    pub value: OdfCellValue,
    pub formula: Option<String>,
}

#[derive(Clone, Debug)]
pub struct OdfSaveStats {
    pub untouched_parts_copied: usize,
    pub patched_cells: usize,
    pub output_bytes: u64,
    pub pre_replace_validated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceFileStamp {
    pub len: u64,
    pub modified: Option<SystemTime>,
}

impl SourceFileStamp {
    pub fn capture(path: &Path) -> Result<Self, OdfError> {
        let meta = std::fs::metadata(path)?;
        Ok(Self {
            len: meta.len(),
            modified: meta.modified().ok(),
        })
    }
}

struct ZipRec {
    name: String,
    method: u16,
    crc32: u32,
    comp: u32,
    uncomp: u32,
    lfh_off: u32,
}

/// Streaming ZIP writer backed directly by a buffered disk file (ZERO full-archive RAM buffer!).
struct StreamingDiskZip {
    file: BufWriter<File>,
    recs: Vec<ZipRec>,
}

impl StreamingDiskZip {
    fn create(path: &Path) -> Result<Self, OdfError> {
        let f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?;
        Ok(Self {
            file: BufWriter::with_capacity(256 * 1024, f),
            recs: Vec::new(),
        })
    }

    fn checked_u32(val: u64, what: &str) -> Result<u32, OdfError> {
        u32::try_from(val).map_err(|_| {
            OdfError::ResourceLimit(format!("{what} ({val} bytes) exceeds 4 GiB ZIP32 limit"))
        })
    }

    fn write_entry_bytes(
        &mut self,
        name: &str,
        data: &[u8],
        compress: bool,
    ) -> Result<(), OdfError> {
        self.file.flush()?;
        let lfh_off = Self::checked_u32(self.file.stream_position()?, "ZIP LFH offset")?;
        let uncomp = Self::checked_u32(data.len() as u64, "ZIP entry uncompressed size")?;
        let crc = crc32fast::hash(data);
        let nb = name.as_bytes();
        let (method, payload): (u16, Vec<u8>) = if compress {
            let mut enc =
                DeflateEncoder::new(Vec::with_capacity(data.len() / 3 + 64), Compression::fast());
            enc.write_all(data)?;
            (8u16, enc.finish()?)
        } else {
            (0u16, data.to_vec())
        };
        let comp = Self::checked_u32(payload.len() as u64, "ZIP entry compressed size")?;

        self.write_lfh(nb, method, crc, comp, uncomp)?;
        self.file.write_all(&payload)?;

        self.recs.push(ZipRec {
            name: name.to_string(),
            method,
            crc32: crc,
            comp,
            uncomp,
            lfh_off,
        });
        Ok(())
    }

    /// Streams an arbitrary-sized DEFLATE entry (e.g. 70+ MB `content.xml`) directly to disk
    /// with a running CRC32 hasher and back-patches the Local File Header sizes/CRC on completion!
    fn write_streamed_deflate_entry<F>(
        &mut self,
        name: &str,
        producer: F,
    ) -> Result<usize, OdfError>
    where
        F: FnOnce(&mut dyn Write) -> Result<usize, OdfError>,
    {
        self.file.flush()?;
        let lfh_off = Self::checked_u32(self.file.stream_position()?, "ZIP LFH offset")?;
        let nb = name.as_bytes();
        // Write placeholder LFH (crc/comp/uncomp = 0), then stream DEFLATE directly to disk
        self.write_lfh(nb, 8, 0, 0, 0)?;
        self.file.flush()?;
        let data_start = self.file.stream_position()?;

        let (count, crc, uncomp_bytes) = {
            let mut writer = StreamingDeflateCrcWriter {
                encoder: DeflateEncoder::new(&mut self.file, Compression::fast()),
                hasher: Crc32Hasher::new(),
                uncomp_bytes: 0,
            };
            let count = producer(&mut writer)?;
            let crc = writer.hasher.finalize();
            let uncomp_bytes = writer.uncomp_bytes;
            let _ = writer.encoder.finish()?;
            (count, crc, uncomp_bytes)
        };
        let uncomp = Self::checked_u32(uncomp_bytes, "Streamed XML uncompressed size")?;
        self.file.flush()?;

        let data_end = self.file.stream_position()?;
        let comp = Self::checked_u32(data_end - data_start, "Streamed XML compressed size")?;

        // Back-patch CRC32 + comp + uncomp in Local File Header at `lfh_off + 14`
        self.file.seek(SeekFrom::Start(lfh_off as u64 + 14))?;
        self.file.write_all(&crc.to_le_bytes())?;
        self.file.write_all(&comp.to_le_bytes())?;
        self.file.write_all(&uncomp.to_le_bytes())?;
        self.file.seek(SeekFrom::Start(data_end))?;

        self.recs.push(ZipRec {
            name: name.to_string(),
            method: 8,
            crc32: crc,
            comp,
            uncomp,
            lfh_off,
        });
        Ok(count)
    }

    fn write_lfh(
        &mut self,
        nb: &[u8],
        method: u16,
        crc: u32,
        comp: u32,
        uncomp: u32,
    ) -> Result<(), OdfError> {
        self.file.write_all(&0x0403_4b50u32.to_le_bytes())?;
        self.file.write_all(&20u16.to_le_bytes())?;
        self.file.write_all(&0u16.to_le_bytes())?;
        self.file.write_all(&method.to_le_bytes())?;
        self.file.write_all(&0u16.to_le_bytes())?;
        self.file.write_all(&0u16.to_le_bytes())?;
        self.file.write_all(&crc.to_le_bytes())?;
        self.file.write_all(&comp.to_le_bytes())?;
        self.file.write_all(&uncomp.to_le_bytes())?;
        self.file.write_all(&(nb.len() as u16).to_le_bytes())?;
        self.file.write_all(&0u16.to_le_bytes())?;
        self.file.write_all(nb)?;
        Ok(())
    }

    fn finish_and_sync(mut self) -> Result<u64, OdfError> {
        self.file.flush()?;
        let cd_off = Self::checked_u32(self.file.stream_position()?, "ZIP CD offset")?;
        let mut cd_len = 0u64;
        for r in &self.recs {
            let nb = r.name.as_bytes();
            self.file.write_all(&0x0201_4b50u32.to_le_bytes())?;
            self.file.write_all(&20u16.to_le_bytes())?;
            self.file.write_all(&20u16.to_le_bytes())?;
            self.file.write_all(&0u16.to_le_bytes())?;
            self.file.write_all(&r.method.to_le_bytes())?;
            self.file.write_all(&0u16.to_le_bytes())?;
            self.file.write_all(&0u16.to_le_bytes())?;
            self.file.write_all(&r.crc32.to_le_bytes())?;
            self.file.write_all(&r.comp.to_le_bytes())?;
            self.file.write_all(&r.uncomp.to_le_bytes())?;
            self.file.write_all(&(nb.len() as u16).to_le_bytes())?;
            self.file.write_all(&0u16.to_le_bytes())?;
            self.file.write_all(&0u16.to_le_bytes())?;
            self.file.write_all(&0u16.to_le_bytes())?;
            self.file.write_all(&0u16.to_le_bytes())?;
            self.file.write_all(&0u32.to_le_bytes())?;
            self.file.write_all(&r.lfh_off.to_le_bytes())?;
            self.file.write_all(nb)?;
            cd_len += 46 + nb.len() as u64;
        }
        let cd_len_u32 = Self::checked_u32(cd_len, "ZIP CD length")?;
        let count_u16 = u16::try_from(self.recs.len())
            .map_err(|_| OdfError::ResourceLimit("ZIP entry count exceeds 65,535".into()))?;
        self.file.write_all(&0x0605_4b50u32.to_le_bytes())?;
        self.file.write_all(&0u16.to_le_bytes())?;
        self.file.write_all(&0u16.to_le_bytes())?;
        self.file.write_all(&count_u16.to_le_bytes())?;
        self.file.write_all(&count_u16.to_le_bytes())?;
        self.file.write_all(&cd_len_u32.to_le_bytes())?;
        self.file.write_all(&cd_off.to_le_bytes())?;
        self.file.write_all(&0u16.to_le_bytes())?;
        self.file.flush()?;
        let total = self.file.stream_position()?;
        let inner = self
            .file
            .into_inner()
            .map_err(|e| OdfError::Io(e.into_error()))?;
        inner.sync_all()?;
        Ok(total)
    }
}

struct StreamingDeflateCrcWriter<'a, W: Write> {
    encoder: DeflateEncoder<&'a mut W>,
    hasher: Crc32Hasher,
    uncomp_bytes: u64,
}

impl<'a, W: Write> Write for StreamingDeflateCrcWriter<'a, W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.encoder.write(buf)?;
        self.hasher.update(&buf[..n]);
        self.uncomp_bytes = self.uncomp_bytes.saturating_add(n as u64);
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.encoder.flush()
    }
}

fn unique_sibling_tmp(dst: &Path) -> PathBuf {
    let parent = dst
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let seq = TMP_SAVE_SEQ.fetch_add(1, Ordering::Relaxed);
    parent.join(format!(
        ".gearodf_tx_{}_{}.ods.tmp",
        std::process::id(),
        seq
    ))
}

fn validate_staged_ods_package(tmp_ods: &Path) -> Result<(), OdfError> {
    let pkg = OdfPackage::open(tmp_ods)?;
    let entries = pkg.reader().entries();
    if entries.is_empty() || entries[0].name != "mimetype" || entries[0].method != 0 {
        return Err(OdfError::InvalidFormat(
            "Staged ODS failed ODF packaging rule: 'mimetype' must be entry 0 STORED (method 0)"
                .into(),
        ));
    }
    // Stream-validate `content.xml` CRC32 + XML well-formedness (ZERO DOM!)
    let stream = pkg
        .reader()
        .open_entry_stream("content.xml")
        .map_err(|e| OdfError::Package(e.to_string()))?;
    let mut xml = XmlStreamReader::with_limits(stream, pkg.reader().limits());
    let mut scratch = XmlScratch::new();
    loop {
        match xml
            .next_borrowed(&mut scratch)
            .map_err(|e| OdfError::Xml(format!("Staged content.xml validation failed: {e}")))?
        {
            BorrowedEvent::Eof => break,
            _ => {}
        }
    }
    Ok(())
}

fn atomic_replace_from_staged(tmp_ods: &Path, dst_ods: &Path) -> Result<(), OdfError> {
    if !dst_ods.exists() {
        return std::fs::rename(tmp_ods, dst_ods).map_err(OdfError::Io);
    }
    #[cfg(windows)]
    {
        // Move existing destination to a unique sibling backup, rename staged file into place,
        // and strictly check rollback error if the rename fails (NEVER silently ignore rollback!).
        let backup = unique_sibling_tmp(dst_ods);
        std::fs::rename(dst_ods, &backup)?;
        match std::fs::rename(tmp_ods, dst_ods) {
            Ok(()) => {
                let _ = std::fs::remove_file(&backup);
                Ok(())
            }
            Err(replace_err) => match std::fs::rename(&backup, dst_ods) {
                Ok(()) => Err(OdfError::Io(replace_err)),
                Err(rollback_err) => Err(OdfError::Package(format!(
                    "Atomic replace failed ({replace_err}) AND rollback from backup '{}' failed ({rollback_err}); original file preserved at '{}'",
                    backup.display(),
                    backup.display()
                ))),
            },
        }
    }
    #[cfg(not(windows))]
    {
        std::fs::rename(tmp_ods, dst_ods).map_err(OdfError::Io)
    }
}

/// Lossless, True-Streaming, Transactional ODS Patcher (`gear-odf` 1.1).
///
/// Validates the staged temporary `.ods` (ZIP/CRC32, `mimetype` STORED first, streaming XML
/// well-formedness, mutation count equality, and source conflict check) **BEFORE** atomic
/// replacement — guaranteeing the original file remains byte-for-byte untouched on ANY error!
pub fn patch_ods_cells_lossless(
    src_ods: &Path,
    dst_ods: &Path,
    edits: &[OdfCellEdit],
) -> Result<OdfSaveStats, OdfError> {
    patch_ods_cells_transactional(src_ods, dst_ods, edits, None)
}

/// Same as [`patch_ods_cells_lossless`] with optional expected [`SourceFileStamp`] for external
/// modification conflict detection when saving in-place.
pub fn patch_ods_cells_transactional(
    src_ods: &Path,
    dst_ods: &Path,
    edits: &[OdfCellEdit],
    expected_stamp: Option<SourceFileStamp>,
) -> Result<OdfSaveStats, OdfError> {
    let initial_stamp = SourceFileStamp::capture(src_ods)?;
    if let Some(exp) = expected_stamp {
        if initial_stamp != exp {
            return Err(OdfError::Package(
                "Source ODS file was modified externally; aborting save to prevent overwrite"
                    .into(),
            ));
        }
    }

    let pkg = OdfPackage::open(src_ods)?;

    // Fast path: zero edits -> copy raw bytes atomically without re-encoding
    if edits.is_empty() {
        let raw = std::fs::read(src_ods)?;
        gear_core::atomic_write::write_atomic(dst_ods, &raw).map_err(OdfError::Io)?;
        return Ok(OdfSaveStats {
            untouched_parts_copied: pkg.reader().entries().len(),
            patched_cells: 0,
            output_bytes: raw.len() as u64,
            pre_replace_validated: true,
        });
    }

    // Deduplicate edits by (sheet_index, row, col) (last edit wins)
    let mut edits_by_sheet: HashMap<usize, BTreeMap<u32, BTreeMap<u32, &OdfCellEdit>>> =
        HashMap::new();
    for e in edits {
        edits_by_sheet
            .entry(e.sheet_index)
            .or_default()
            .entry(e.row)
            .or_default()
            .insert(e.col, e);
    }
    let expected_unique_edits: usize = edits_by_sheet
        .values()
        .flat_map(|rows| rows.values())
        .map(|cols| cols.len())
        .sum();

    let tmp_ods = unique_sibling_tmp(dst_ods);

    let staged_res = (|| -> Result<(usize, usize, u64), OdfError> {
        let mut zip = StreamingDiskZip::create(&tmp_ods)?;

        // 1. `mimetype` MUST be entry 0 and UNCOMPRESSED (STORED, method 0)!
        let mt_bytes = pkg.mimetype.as_deref().unwrap_or(MIMETYPE_ODS).as_bytes();
        zip.write_entry_bytes("mimetype", mt_bytes, false)?;

        // 2. Copy all untouched entries verbatim
        let mut untouched = 0usize;
        for entry in pkg.reader().entries() {
            if entry.name == "mimetype" || entry.name == "content.xml" {
                continue;
            }
            let bytes = pkg
                .reader()
                .read_part_bytes(&entry.name)
                .map_err(|e| OdfError::Package(e.to_string()))?;
            zip.write_entry_bytes(&entry.name, &bytes, entry.method != 0)?;
            untouched += 1;
        }

        // 3. Stream-patch `content.xml` directly into DEFLATE on disk (ZERO full Vec<u8>!)
        let content_stream = pkg
            .reader()
            .open_entry_stream("content.xml")
            .map_err(|e| OdfError::Package(e.to_string()))?;
        let limits = pkg.reader().limits();
        let patched_cells = zip.write_streamed_deflate_entry("content.xml", |out| {
            stream_patch_content_xml(content_stream, limits, &edits_by_sheet, out)
        })?;

        let output_bytes = zip.finish_and_sync()?;
        Ok((untouched + 1, patched_cells, output_bytes))
    })();

    let (untouched_parts_copied, patched_cells, output_bytes) = match staged_res {
        Ok(v) => v,
        Err(e) => {
            let _ = std::fs::remove_file(&tmp_ods);
            return Err(e);
        }
    };

    // Drop open handle to `src_ods` BEFORE Windows atomic replacement!
    drop(pkg);

    // 4. Mutation Completeness Verification (P0!)
    if patched_cells != expected_unique_edits {
        let _ = std::fs::remove_file(&tmp_ods);
        return Err(OdfError::Package(format!(
            "Mutation verification failed: applied {patched_cells} of {expected_unique_edits} requested cell edits; original file preserved untouched"
        )));
    }

    // 5. Pre-Replacement Structural & CRC32 Validation (P0!)
    if let Err(e) = validate_staged_ods_package(&tmp_ods) {
        let _ = std::fs::remove_file(&tmp_ods);
        return Err(e);
    }

    // 6. Source Conflict Check before atomic replacement when saving in-place
    if src_ods == dst_ods {
        let current_stamp = SourceFileStamp::capture(src_ods)?;
        if current_stamp != initial_stamp {
            let _ = std::fs::remove_file(&tmp_ods);
            return Err(OdfError::Package(
                "Source ODS file changed externally during save; aborted before replace".into(),
            ));
        }
    }

    // 7. Atomic Replacement (ONLY after all validations pass!)
    if let Err(e) = atomic_replace_from_staged(&tmp_ods, dst_ods) {
        let _ = std::fs::remove_file(&tmp_ods);
        return Err(e);
    }

    Ok(OdfSaveStats {
        untouched_parts_copied,
        patched_cells,
        output_bytes,
        pre_replace_validated: true,
    })
}

fn render_edited_cell_xml(edit: &OdfCellEdit, style_attr: Option<&str>) -> String {
    let mut out = String::with_capacity(96);
    out.push_str("<table:table-cell");
    if let Some(st) = style_attr {
        out.push_str(" table:style-name=\"");
        out.push_str(&escape_xml_attr(st));
        out.push('"');
    }
    if let Some(ref f) = edit.formula {
        let of_formula = translate_a1_to_openformula(f);
        out.push_str(" table:formula=\"");
        out.push_str(&escape_xml_attr(&of_formula));
        out.push('"');
    }
    match &edit.value {
        OdfCellValue::Blank => {
            out.push_str("/>");
        }
        OdfCellValue::Text(s) => {
            out.push_str(" office:value-type=\"string\"><text:p>");
            out.push_str(&escape_xml_text(s));
            out.push_str("</text:p></table:table-cell>");
        }
        OdfCellValue::Number { raw, .. } => {
            out.push_str(" office:value-type=\"float\" office:value=\"");
            out.push_str(&escape_xml_attr(raw));
            out.push_str("\"><text:p>");
            out.push_str(&escape_xml_text(raw));
            out.push_str("</text:p></table:table-cell>");
        }
        OdfCellValue::Percentage { raw, .. } => {
            out.push_str(" office:value-type=\"percentage\" office:value=\"");
            out.push_str(&escape_xml_attr(raw));
            out.push_str("\"><text:p>");
            out.push_str(&escape_xml_text(raw));
            out.push_str("</text:p></table:table-cell>");
        }
        OdfCellValue::Currency { raw, currency, .. } => {
            out.push_str(" office:value-type=\"currency\" office:value=\"");
            out.push_str(&escape_xml_attr(raw));
            out.push('"');
            if let Some(c) = currency {
                out.push_str(" office:currency=\"");
                out.push_str(&escape_xml_attr(c));
                out.push('"');
            }
            out.push_str("><text:p>");
            out.push_str(&escape_xml_text(raw));
            out.push_str("</text:p></table:table-cell>");
        }
        OdfCellValue::Date { iso, .. } => {
            out.push_str(" office:value-type=\"date\" office:date-value=\"");
            out.push_str(&escape_xml_attr(iso));
            out.push_str("\"><text:p>");
            out.push_str(&escape_xml_text(iso));
            out.push_str("</text:p></table:table-cell>");
        }
        OdfCellValue::Time { iso } => {
            out.push_str(" office:value-type=\"time\" office:time-value=\"");
            out.push_str(&escape_xml_attr(iso));
            out.push_str("\"><text:p>");
            out.push_str(&escape_xml_text(iso));
            out.push_str("</text:p></table:table-cell>");
        }
        OdfCellValue::Boolean(b) => {
            let bv = if *b { "true" } else { "false" };
            let txt = if *b { "TRUE" } else { "FALSE" };
            out.push_str(" office:value-type=\"boolean\" office:boolean-value=\"");
            out.push_str(bv);
            out.push_str("\"><text:p>");
            out.push_str(txt);
            out.push_str("</text:p></table:table-cell>");
        }
        OdfCellValue::Error(e) => {
            out.push_str(" office:value-type=\"string\"><text:p>");
            out.push_str(&escape_xml_text(e));
            out.push_str("</text:p></table:table-cell>");
        }
    }
    out
}

fn write_start_tag_to(
    out: &mut dyn Write,
    scratch: &XmlScratch,
    is_empty: bool,
) -> Result<(), OdfError> {
    out.write_all(b"<")?;
    out.write_all(scratch.qname().as_bytes())?;
    for i in 0..scratch.attr_count() {
        out.write_all(b" ")?;
        out.write_all(scratch.attr_name(i).as_bytes())?;
        out.write_all(b"=\"")?;
        out.write_all(scratch.attr_raw_value(i).as_bytes())?;
        out.write_all(b"\"")?;
    }
    if is_empty {
        out.write_all(b"/>")?;
    } else {
        out.write_all(b">")?;
    }
    Ok(())
}

/// Streams `content.xml` directly to `out: &mut dyn Write` (e.g. `StreamingDeflateCrcWriter`),
/// splitting repeated rows/cols ONLY at edited cells and appending any out-of-range edits before `</table:table>`!
fn stream_patch_content_xml<R: std::io::BufRead>(
    reader: R,
    limits: gear_ooxml::SecurityLimits,
    edits_by_sheet: &HashMap<usize, BTreeMap<u32, BTreeMap<u32, &OdfCellEdit>>>,
    out: &mut dyn Write,
) -> Result<usize, OdfError> {
    out.write_all(br#"<?xml version="1.0" encoding="UTF-8"?>"#)?;
    let mut xml = XmlStreamReader::with_limits(reader, limits);
    let mut scratch = XmlScratch::new();

    let mut sheet_idx = 0usize;
    let mut table_depth = 0usize;
    let mut row_idx = 0u32;
    let mut patched_count = 0usize;
    // Full lexical XML namespace scope stack (outer -> inner) so `patch_row_cells_xml` preserves
    // EVERY in-scope `xmlns` / `xmlns:*` declared on root, body, spreadsheet, table, row-group, or row!
    let mut ns_stack: Vec<Vec<(String, String)>> = Vec::with_capacity(16);

    let mut capturing_row = false;
    let mut cap_row_start = 0u32;
    let mut cap_row_repeat = 1u32;
    let mut cap_row_open_attrs: Vec<(String, String)> = Vec::new();
    let mut cap_row_scoped_xmlns = String::new();
    let mut cap_row_inner: Vec<u8> = Vec::new();
    let mut cap_depth = 0usize;

    let flatten_ns_scope = |stack: &[Vec<(String, String)>], extra_attrs: &[(String, String)]| -> String {
        let mut active: BTreeMap<&str, &str> = BTreeMap::new();
        for frame in stack {
            for (k, v) in frame {
                active.insert(k.as_str(), v.as_str());
            }
        }
        for (k, v) in extra_attrs {
            if k == "xmlns" || k.starts_with("xmlns:") {
                active.insert(k.as_str(), v.as_str());
            }
        }
        let mut s = String::new();
        for (k, v) in active {
            s.push(' ');
            s.push_str(k);
            s.push_str("=\"");
            s.push_str(v);
            s.push('"');
        }
        s
    };

    loop {
        let ev = xml
            .next_borrowed(&mut scratch)
            .map_err(|e| OdfError::Xml(e.to_string()))?;
        match ev {
            BorrowedEvent::Eof => break,
            BorrowedEvent::Text => {
                if capturing_row {
                    cap_row_inner.extend_from_slice(scratch.text_raw().as_bytes());
                } else {
                    out.write_all(scratch.text_raw().as_bytes())?;
                }
            }
            BorrowedEvent::Start { .. } | BorrowedEvent::Empty { .. } => {
                let is_empty = matches!(ev, BorrowedEvent::Empty { .. });
                let loc = scratch.local_name();

                if capturing_row {
                    write_start_tag_to(&mut cap_row_inner, &scratch, is_empty)?;
                    if !is_empty {
                        cap_depth += 1;
                    }
                    continue;
                }

                // Collect lexical `xmlns` / `xmlns:*` declarations on this start element
                let mut elem_ns: Vec<(String, String)> = Vec::new();
                for i in 0..scratch.attr_count() {
                    let an = scratch.attr_name(i);
                    if an == "xmlns" || an.starts_with("xmlns:") {
                        elem_ns.push((an.to_string(), scratch.attr_raw_value(i).to_string()));
                    }
                }

                if loc == "table" {
                    if table_depth == 0 {
                        row_idx = 0;
                        if is_empty {
                            // Empty `<table:table .../>` that has edits -> expand to open/close and emit edits!
                            if let Some(rows_map) = edits_by_sheet.get(&sheet_idx) {
                                write_start_tag_to(out, &scratch, false)?;
                                patched_count += emit_trailing_new_rows(out, 0, rows_map)?;
                                out.write_all(b"</")?;
                                out.write_all(scratch.qname().as_bytes())?;
                                out.write_all(b">")?;
                            } else {
                                write_start_tag_to(out, &scratch, true)?;
                            }
                            sheet_idx += 1;
                        } else {
                            table_depth = 1;
                            ns_stack.push(elem_ns);
                            write_start_tag_to(out, &scratch, false)?;
                        }
                    } else {
                        if !is_empty {
                            table_depth += 1;
                            ns_stack.push(elem_ns);
                        }
                        write_start_tag_to(out, &scratch, is_empty)?;
                    }
                    continue;
                }

                if loc == "table-row" && table_depth == 1 {
                    let mut rep = 1u32;
                    for i in 0..scratch.attr_count() {
                        if local_name_str(scratch.attr_name(i)) == "number-rows-repeated" {
                            rep = scratch.attr_raw_value(i).parse().unwrap_or(1);
                            break;
                        }
                    }
                    let row_end = row_idx.saturating_add(rep);
                    let intersects = edits_by_sheet
                        .get(&sheet_idx)
                        .is_some_and(|rows| rows.range(row_idx..row_end).next().is_some());

                    if intersects {
                        cap_row_start = row_idx;
                        cap_row_repeat = rep;
                        cap_row_open_attrs.clear();
                        for i in 0..scratch.attr_count() {
                            cap_row_open_attrs.push((
                                scratch.attr_name(i).to_string(),
                                scratch.attr_raw_value(i).to_string(),
                            ));
                        }
                        cap_row_scoped_xmlns = flatten_ns_scope(&ns_stack, &cap_row_open_attrs);
                        cap_row_inner.clear();
                        if is_empty {
                            let rows_map = &edits_by_sheet[&sheet_idx];
                            patched_count += emit_split_patched_rows(
                                out,
                                cap_row_start,
                                cap_row_repeat,
                                &cap_row_open_attrs,
                                &cap_row_inner,
                                rows_map,
                                &cap_row_scoped_xmlns,
                                limits,
                            )?;
                            row_idx = row_end;
                        } else {
                            capturing_row = true;
                            cap_depth = 0;
                        }
                        continue;
                    }

                    if !is_empty {
                        ns_stack.push(elem_ns);
                    }
                    write_start_tag_to(out, &scratch, is_empty)?;
                    if is_empty {
                        row_idx = row_end;
                    } else {
                        cap_row_repeat = rep;
                    }
                    continue;
                }

                if !is_empty {
                    ns_stack.push(elem_ns);
                }
                write_start_tag_to(out, &scratch, is_empty)?;
            }
            BorrowedEvent::End { .. } => {
                let loc = scratch.local_name();
                if capturing_row {
                    if cap_depth == 0 && loc == "table-row" {
                        capturing_row = false;
                        let rows_map = &edits_by_sheet[&sheet_idx];
                        patched_count += emit_split_patched_rows(
                            out,
                            cap_row_start,
                            cap_row_repeat,
                            &cap_row_open_attrs,
                            &cap_row_inner,
                            rows_map,
                            &cap_row_scoped_xmlns,
                            limits,
                        )?;
                        row_idx = cap_row_start.saturating_add(cap_row_repeat);
                    } else {
                        cap_depth = cap_depth.saturating_sub(1);
                        cap_row_inner.extend_from_slice(b"</");
                        cap_row_inner.extend_from_slice(scratch.qname().as_bytes());
                        cap_row_inner.push(b'>');
                    }
                    continue;
                }

                ns_stack.pop();

                // Append any out-of-range edits (`row >= row_idx`) before closing top-level `</table:table>`!
                if loc == "table" && table_depth > 0 {
                    if table_depth == 1 {
                        if let Some(rows_map) = edits_by_sheet.get(&sheet_idx) {
                            patched_count += emit_trailing_new_rows(out, row_idx, rows_map)?;
                        }
                        sheet_idx += 1;
                    }
                    table_depth -= 1;
                } else if loc == "table-row" && table_depth == 1 {
                    row_idx = row_idx.saturating_add(cap_row_repeat);
                    cap_row_repeat = 1;
                }

                out.write_all(b"</")?;
                out.write_all(scratch.qname().as_bytes())?;
                out.write_all(b">")?;
            }
            _ => {}
        }
    }

    Ok(patched_count)
}

fn emit_trailing_new_rows(
    out: &mut dyn Write,
    start_row: u32,
    rows_map: &BTreeMap<u32, BTreeMap<u32, &OdfCellEdit>>,
) -> Result<usize, OdfError> {
    let mut cursor = start_row;
    let mut patched = 0usize;
    for (&edit_row, col_edits) in rows_map.range(start_row..) {
        if cursor < edit_row {
            let gap = edit_row - cursor;
            if gap == 1 {
                out.write_all(b"<table:table-row><table:table-cell/></table:table-row>")?;
            } else {
                write!(
                    out,
                    "<table:table-row table:number-rows-repeated=\"{gap}\"><table:table-cell/></table:table-row>"
                )?;
            }
        }
        out.write_all(b"<table:table-row>")?;
        let mut col_cursor = 0u32;
        for (&edit_col, edit) in col_edits {
            if col_cursor < edit_col {
                let cgap = edit_col - col_cursor;
                if cgap == 1 {
                    out.write_all(b"<table:table-cell/>")?;
                } else {
                    write!(
                        out,
                        "<table:table-cell table:number-columns-repeated=\"{cgap}\"/>"
                    )?;
                }
            }
            out.write_all(render_edited_cell_xml(edit, None).as_bytes())?;
            patched += 1;
            col_cursor = edit_col + 1;
        }
        out.write_all(b"</table:table-row>")?;
        cursor = edit_row + 1;
    }
    Ok(patched)
}

fn write_row_open_with_repeat(
    out: &mut dyn Write,
    attrs: &[(String, String)],
    repeat: u32,
) -> Result<(), OdfError> {
    out.write_all(b"<table:table-row")?;
    for (k, v) in attrs {
        if local_name_str(k) == "number-rows-repeated" {
            continue;
        }
        write!(out, " {k}=\"{v}\"")?;
    }
    if repeat > 1 {
        write!(out, " table:number-rows-repeated=\"{repeat}\"")?;
    }
    out.write_all(b">")?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn emit_split_patched_rows(
    out: &mut dyn Write,
    row_start: u32,
    row_repeat: u32,
    row_attrs: &[(String, String)],
    row_inner: &[u8],
    sheet_edits: &BTreeMap<u32, BTreeMap<u32, &OdfCellEdit>>,
    root_xmlns: &str,
    limits: gear_ooxml::SecurityLimits,
) -> Result<usize, OdfError> {
    let row_end = row_start.saturating_add(row_repeat);
    let mut cursor = row_start;
    let mut patched = 0usize;

    for (&edit_row, col_edits) in sheet_edits.range(row_start..row_end) {
        if cursor < edit_row {
            write_row_open_with_repeat(out, row_attrs, edit_row - cursor)?;
            out.write_all(row_inner)?;
            out.write_all(b"</table:table-row>")?;
        }
        write_row_open_with_repeat(out, row_attrs, 1)?;
        patched += patch_row_cells_xml(row_inner, col_edits, root_xmlns, limits, out)?;
        out.write_all(b"</table:table-row>")?;
        cursor = edit_row + 1;
    }

    if cursor < row_end {
        write_row_open_with_repeat(out, row_attrs, row_end - cursor)?;
        out.write_all(row_inner)?;
        out.write_all(b"</table:table-row>")?;
    }
    Ok(patched)
}

fn patch_row_cells_xml(
    row_inner: &[u8],
    col_edits: &BTreeMap<u32, &OdfCellEdit>,
    root_xmlns: &str,
    limits: gear_ooxml::SecurityLimits,
    out: &mut dyn Write,
) -> Result<usize, OdfError> {
    let mut wrapped = Vec::with_capacity(row_inner.len() + root_xmlns.len() + 256);
    if root_xmlns.is_empty() {
        wrapped.extend_from_slice(
            br#"<r xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0">"#,
        );
    } else {
        wrapped.extend_from_slice(b"<r");
        wrapped.extend_from_slice(root_xmlns.as_bytes());
        wrapped.push(b'>');
    }
    wrapped.extend_from_slice(row_inner);
    wrapped.extend_from_slice(b"</r>");

    let mut xml = XmlStreamReader::with_limits(std::io::Cursor::new(wrapped), limits);
    let mut scratch = XmlScratch::new();
    let mut col_idx = 0u32;
    let mut patched = 0usize;
    let mut depth = 0usize;

    let mut cap_cell = false;
    let mut cap_cell_start = 0u32;
    let mut cap_cell_rep = 1u32;
    let mut cap_cell_style: Option<String> = None;
    let mut cap_cell_attrs: Vec<(String, String)> = Vec::new();
    let mut cap_cell_inner: Vec<u8> = Vec::new();
    let mut cap_cell_depth = 0usize;

    loop {
        let ev = xml
            .next_borrowed(&mut scratch)
            .map_err(|e| OdfError::Xml(e.to_string()))?;
        match ev {
            BorrowedEvent::Eof => break,
            BorrowedEvent::Text => {
                if cap_cell {
                    cap_cell_inner.extend_from_slice(scratch.text_raw().as_bytes());
                } else if depth > 0 {
                    out.write_all(scratch.text_raw().as_bytes())?;
                }
            }
            BorrowedEvent::Start { .. } | BorrowedEvent::Empty { .. } => {
                let is_empty = matches!(ev, BorrowedEvent::Empty { .. });
                let loc = scratch.local_name();

                if depth == 0 && loc == "r" {
                    if !is_empty {
                        depth = 1;
                    }
                    continue;
                }

                if cap_cell {
                    write_start_tag_to(&mut cap_cell_inner, &scratch, is_empty)?;
                    if !is_empty {
                        cap_cell_depth += 1;
                    }
                    continue;
                }

                if depth == 1 && (loc == "table-cell" || loc == "covered-table-cell") {
                    let mut rep = 1u32;
                    let mut st_name = None;
                    for i in 0..scratch.attr_count() {
                        match local_name_str(scratch.attr_name(i)) {
                            "number-columns-repeated" => {
                                rep = scratch.attr_raw_value(i).parse().unwrap_or(1);
                            }
                            "style-name" => {
                                st_name = Some(scratch.attr_raw_value(i).to_string());
                            }
                            _ => {}
                        }
                    }
                    let col_end = col_idx.saturating_add(rep);
                    let intersects = col_edits.range(col_idx..col_end).next().is_some();

                    if intersects {
                        cap_cell_start = col_idx;
                        cap_cell_rep = rep;
                        cap_cell_style = st_name;
                        cap_cell_attrs.clear();
                        for i in 0..scratch.attr_count() {
                            cap_cell_attrs.push((
                                scratch.attr_name(i).to_string(),
                                scratch.attr_raw_value(i).to_string(),
                            ));
                        }
                        cap_cell_inner.clear();
                        if is_empty {
                            patched += emit_split_patched_cells(
                                out,
                                cap_cell_start,
                                cap_cell_rep,
                                cap_cell_style.as_deref(),
                                &cap_cell_attrs,
                                &cap_cell_inner,
                                col_edits,
                            )?;
                            col_idx = col_end;
                        } else {
                            cap_cell = true;
                            cap_cell_depth = 0;
                        }
                        continue;
                    }

                    write_start_tag_to(out, &scratch, is_empty)?;
                    if is_empty {
                        col_idx = col_end;
                    } else {
                        cap_cell_rep = rep;
                        depth += 1;
                    }
                    continue;
                }

                write_start_tag_to(out, &scratch, is_empty)?;
                if !is_empty {
                    depth += 1;
                }
            }
            BorrowedEvent::End { .. } => {
                let loc = scratch.local_name();
                if cap_cell {
                    if cap_cell_depth == 0 && (loc == "table-cell" || loc == "covered-table-cell") {
                        cap_cell = false;
                        patched += emit_split_patched_cells(
                            out,
                            cap_cell_start,
                            cap_cell_rep,
                            cap_cell_style.as_deref(),
                            &cap_cell_attrs,
                            &cap_cell_inner,
                            col_edits,
                        )?;
                        col_idx = cap_cell_start.saturating_add(cap_cell_rep);
                    } else {
                        cap_cell_depth = cap_cell_depth.saturating_sub(1);
                        cap_cell_inner.extend_from_slice(b"</");
                        cap_cell_inner.extend_from_slice(scratch.qname().as_bytes());
                        cap_cell_inner.push(b'>');
                    }
                    continue;
                }
                if depth == 1 && loc == "r" {
                    depth = 0;
                    continue;
                }
                out.write_all(b"</")?;
                out.write_all(scratch.qname().as_bytes())?;
                out.write_all(b">")?;
                depth = depth.saturating_sub(1);
                if depth == 1 && (loc == "table-cell" || loc == "covered-table-cell") {
                    col_idx = col_idx.saturating_add(cap_cell_rep);
                    cap_cell_rep = 1;
                }
            }
            _ => {}
        }
    }

    for (&edit_col, edit) in col_edits.range(col_idx..) {
        if col_idx < edit_col {
            let gap = edit_col - col_idx;
            if gap == 1 {
                out.write_all(b"<table:table-cell/>")?;
            } else {
                write!(
                    out,
                    "<table:table-cell table:number-columns-repeated=\"{gap}\"/>"
                )?;
            }
        }
        out.write_all(render_edited_cell_xml(edit, None).as_bytes())?;
        patched += 1;
        col_idx = edit_col + 1;
    }

    Ok(patched)
}

fn write_cell_with_repeat(
    out: &mut dyn Write,
    attrs: &[(String, String)],
    inner: &[u8],
    repeat: u32,
) -> Result<(), OdfError> {
    out.write_all(b"<table:table-cell")?;
    for (k, v) in attrs {
        if local_name_str(k) == "number-columns-repeated" {
            continue;
        }
        write!(out, " {k}=\"{v}\"")?;
    }
    if repeat > 1 {
        write!(out, " table:number-columns-repeated=\"{repeat}\"")?;
    }
    if inner.is_empty() {
        out.write_all(b"/>")?;
    } else {
        out.write_all(b">")?;
        out.write_all(inner)?;
        out.write_all(b"</table:table-cell>")?;
    }
    Ok(())
}

fn emit_split_patched_cells(
    out: &mut dyn Write,
    col_start: u32,
    col_rep: u32,
    style_name: Option<&str>,
    attrs: &[(String, String)],
    inner: &[u8],
    col_edits: &BTreeMap<u32, &OdfCellEdit>,
) -> Result<usize, OdfError> {
    let col_end = col_start.saturating_add(col_rep);
    let mut cursor = col_start;
    let mut patched = 0usize;

    for (&edit_col, edit) in col_edits.range(col_start..col_end) {
        if cursor < edit_col {
            write_cell_with_repeat(out, attrs, inner, edit_col - cursor)?;
        }
        out.write_all(render_edited_cell_xml(edit, style_name).as_bytes())?;
        patched += 1;
        cursor = edit_col + 1;
    }

    if cursor < col_end {
        write_cell_with_repeat(out, attrs, inner, col_end - cursor)?;
    }
    Ok(patched)
}
