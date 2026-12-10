// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice contributors.
//! GearEngine 2.0 — Progressive Random-Access Document Loader (Stages 1–6).
//!
//! Enables instant Stage 1 file identification and Stage 2 structural metadata
//! extraction (all worksheet names, IDs, visibility, active sheet, slide count,
//! document properties, macro/signature presence) on 100 MB–1 GB+ OOXML files
//! via random-access `std::fs::File` seeks into the ZIP Central Directory and
//! targeted single-entry DEFLATE reads — without loading media payloads or
//! unvisited parts into RAM.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Instant;

use gear_core::{DocumentLoadStage, ProgressiveLoadHandle};

use crate::Error;
use crate::save::Opened;

const EOCD_SIG: u32 = 0x0605_4b50;
const CD_SIG: u32 = 0x0201_4b50;
const LFH_SIG: u32 = 0x0403_4b50;
const ZIP64_EOCD_LOC_SIG: u32 = 0x0706_4b50;
const ZIP64_EOCD_SIG: u32 = 0x0606_4b50;

const TRANSITIONAL_OFFICE_DOC: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
const STRICT_OFFICE_DOC: &str =
    "http://purl.oclc.org/ooxml/officeDocument/relationships/officeDocument";

/// High-level format detected during Stage 1 without reading the full file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdentifiedFormat {
    Docx,
    Docm,
    Xlsx,
    Xlsm,
    Pptx,
    Pptm,
    Pdf,
    LegacyBinary,
    Csv,
    Unknown,
}

/// Worksheet visibility state per ECMA-376 §18.18.68 `ST_SheetState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorksheetVisibility {
    Visible,
    Hidden,
    VeryHidden,
}

/// Lightweight metadata for a single worksheet extracted in Stage 2.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorksheetMeta {
    pub name: String,
    pub sheet_id: u32,
    pub rel_id: String,
    pub target_part: Option<String>,
    pub visibility: WorksheetVisibility,
    pub is_active: bool,
}

/// Stage 1 result: fast file identification & ZIP Central Directory inventory.
#[derive(Clone, Debug)]
pub struct FileIdentification {
    pub format: IdentifiedFormat,
    pub file_size_bytes: u64,
    pub entry_count: usize,
    pub total_compressed_bytes: u64,
    pub total_uncompressed_bytes: u64,
    pub media_entry_count: usize,
    pub media_compressed_bytes: u64,
    pub has_macros: bool,
    pub has_digital_signatures: bool,
    pub has_custom_xml: bool,
    pub is_zip_bomb_suspect: bool,
    /// Exact bytes read from disk during Stage 1 (proves bounded I/O on large files).
    pub bytes_read_from_disk: u64,
    pub elapsed_ms: f64,
}

/// Stage 2 result: document structure extracted via targeted random-access reads.
#[derive(Clone, Debug)]
pub struct DocumentStructureSnapshot {
    pub identification: FileIdentification,
    pub main_part: Option<String>,
    pub worksheets: Vec<WorksheetMeta>,
    pub slide_count: Option<usize>,
    pub declared_page_count: Option<u32>,
    pub declared_word_count: Option<u32>,
    pub title: Option<String>,
    /// Exact cumulative bytes read from disk across Stage 1 + Stage 2.
    pub bytes_read_from_disk: u64,
    pub elapsed_ms: f64,
}

/// Complete staged open result with exact real per-stage timings.
pub struct StagedOpenResult {
    pub structure: DocumentStructureSnapshot,
    pub opened: Opened,
    pub stage1_ms: f64,
    pub stage2_ms: f64,
    pub full_open_ms: f64,
    pub total_ms: f64,
}

#[derive(Clone, Debug)]
struct CdEntry {
    name: String,
    method: u16,
    compressed_size: u64,
    uncompressed_size: u64,
    local_header_offset: u64,
}

fn read_u16_le(buf: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([buf[off], buf[off + 1]])
}

fn read_u32_le(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

fn read_u64_le(buf: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        buf[off],
        buf[off + 1],
        buf[off + 2],
        buf[off + 3],
        buf[off + 4],
        buf[off + 5],
        buf[off + 6],
        buf[off + 7],
    ])
}

/// Parse the ZIP Central Directory from an open file using ONLY tail seeks.
/// Never reads compressed entry payloads!
fn read_zip_central_directory(
    file: &mut File,
    file_size: u64,
) -> Result<(Vec<CdEntry>, u64), Error> {
    if file_size < 22 {
        return Err(Error::new("File too small to be a ZIP/OOXML package"));
    }
    let tail_len = file_size.min(65_557) as usize;
    let tail_start = file_size - tail_len as u64;
    file.seek(SeekFrom::Start(tail_start))
        .map_err(|e| Error::new(format!("Seek failed: {e}")))?;
    let mut tail = vec![0u8; tail_len];
    file.read_exact(&mut tail)
        .map_err(|e| Error::new(format!("Read tail failed: {e}")))?;
    let mut bytes_read = tail_len as u64;

    // Locate End of Central Directory (EOCD) scanning backwards.
    let mut eocd_pos = None;
    for pos in (0..=tail_len.saturating_sub(22)).rev() {
        if read_u32_le(&tail, pos) == EOCD_SIG {
            let comment_len = read_u16_le(&tail, pos + 20) as usize;
            if pos + 22 + comment_len == tail_len {
                eocd_pos = Some(pos);
                break;
            }
        }
    }
    let eocd_pos = eocd_pos.ok_or_else(|| Error::new("ZIP End of Central Directory not found"))?;

    let mut cd_entries = read_u16_le(&tail, eocd_pos + 10) as u64;
    let mut cd_size = read_u32_le(&tail, eocd_pos + 12) as u64;
    let mut cd_offset = read_u32_le(&tail, eocd_pos + 16) as u64;

    // Support ZIP64 if any field is sentinel (0xFFFF / 0xFFFF_FFFF) and locator exists.
    if (cd_entries == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF)
        && eocd_pos >= 20
        && read_u32_le(&tail, eocd_pos - 20) == ZIP64_EOCD_LOC_SIG
    {
        let z64_eocd_off = read_u64_le(&tail, eocd_pos - 12);
        if z64_eocd_off + 56 <= file_size {
            file.seek(SeekFrom::Start(z64_eocd_off))
                .map_err(|e| Error::new(format!("ZIP64 seek failed: {e}")))?;
            let mut z64 = [0u8; 56];
            file.read_exact(&mut z64)
                .map_err(|e| Error::new(format!("ZIP64 read failed: {e}")))?;
            bytes_read += 56;
            if read_u32_le(&z64, 0) == ZIP64_EOCD_SIG {
                cd_entries = read_u64_le(&z64, 32);
                cd_size = read_u64_le(&z64, 40);
                cd_offset = read_u64_le(&z64, 48);
            }
        }
    }

    if cd_offset.saturating_add(cd_size) > file_size {
        return Err(Error::new("Corrupt ZIP Central Directory bounds"));
    }
    // Cap Central Directory read to 64 MiB for safety against malformed archives.
    if cd_size > 64 * 1024 * 1024 {
        return Err(Error::new("ZIP Central Directory exceeds safety limit"));
    }

    let cd_buf = if cd_offset >= tail_start && (cd_offset + cd_size) <= file_size {
        let rel = (cd_offset - tail_start) as usize;
        tail[rel..rel + cd_size as usize].to_vec()
    } else {
        file.seek(SeekFrom::Start(cd_offset))
            .map_err(|e| Error::new(format!("CD seek failed: {e}")))?;
        let mut buf = vec![0u8; cd_size as usize];
        file.read_exact(&mut buf)
            .map_err(|e| Error::new(format!("CD read failed: {e}")))?;
        bytes_read += cd_size;
        buf
    };

    let mut entries = Vec::with_capacity((cd_entries as usize).min(65_536));
    let mut off = 0usize;
    while off + 46 <= cd_buf.len() {
        if read_u32_le(&cd_buf, off) != CD_SIG {
            break;
        }
        let method = read_u16_le(&cd_buf, off + 10);
        let mut comp_size = read_u32_le(&cd_buf, off + 20) as u64;
        let mut uncomp_size = read_u32_le(&cd_buf, off + 24) as u64;
        let name_len = read_u16_le(&cd_buf, off + 28) as usize;
        let extra_len = read_u16_le(&cd_buf, off + 30) as usize;
        let comment_len = read_u16_le(&cd_buf, off + 32) as usize;
        let mut local_off = read_u32_le(&cd_buf, off + 42) as u64;

        let name_start = off + 46;
        let extra_start = name_start + name_len;
        let next = extra_start + extra_len + comment_len;
        if next > cd_buf.len() {
            break;
        }
        let name = String::from_utf8_lossy(&cd_buf[name_start..extra_start]).into_owned();

        // Parse ZIP64 extended information extra field (header ID 0x0001) if needed.
        if comp_size == 0xFFFF_FFFF || uncomp_size == 0xFFFF_FFFF || local_off == 0xFFFF_FFFF {
            let extra = &cd_buf[extra_start..extra_start + extra_len];
            let mut ep = 0usize;
            while ep + 4 <= extra.len() {
                let id = read_u16_le(extra, ep);
                let sz = read_u16_le(extra, ep + 2) as usize;
                ep += 4;
                if ep + sz > extra.len() {
                    break;
                }
                if id == 0x0001 {
                    let mut z = ep;
                    if uncomp_size == 0xFFFF_FFFF && z + 8 <= ep + sz {
                        uncomp_size = read_u64_le(extra, z);
                        z += 8;
                    }
                    if comp_size == 0xFFFF_FFFF && z + 8 <= ep + sz {
                        comp_size = read_u64_le(extra, z);
                        z += 8;
                    }
                    if local_off == 0xFFFF_FFFF && z + 8 <= ep + sz {
                        local_off = read_u64_le(extra, z);
                    }
                    break;
                }
                ep += sz;
            }
        }

        entries.push(CdEntry {
            name,
            method,
            compressed_size: comp_size,
            uncompressed_size: uncomp_size,
            local_header_offset: local_off,
        });
        off = next;
    }

    Ok((entries, bytes_read))
}

/// Read and inflate a single entry from the ZIP file via random-access `Seek`.
fn read_single_zip_entry(
    file: &mut File,
    entry: &CdEntry,
    max_uncompressed_bytes: u64,
) -> Result<(Vec<u8>, u64), Error> {
    if entry.uncompressed_size > max_uncompressed_bytes {
        return Err(Error::new(format!(
            "Entry '{}' exceeds Stage 2 structural read cap ({} bytes)",
            entry.name, entry.uncompressed_size
        )));
    }
    file.seek(SeekFrom::Start(entry.local_header_offset))
        .map_err(|e| Error::new(format!("LFH seek failed: {e}")))?;
    let mut lfh = [0u8; 30];
    file.read_exact(&mut lfh)
        .map_err(|e| Error::new(format!("LFH read failed: {e}")))?;
    if read_u32_le(&lfh, 0) != LFH_SIG {
        return Err(Error::new("Invalid ZIP Local File Header signature"));
    }
    let lfh_name_len = read_u16_le(&lfh, 26) as u64;
    let lfh_extra_len = read_u16_le(&lfh, 28) as u64;
    let data_offset = entry.local_header_offset + 30 + lfh_name_len + lfh_extra_len;

    file.seek(SeekFrom::Start(data_offset))
        .map_err(|e| Error::new(format!("Entry payload seek failed: {e}")))?;
    let mut compressed = vec![0u8; entry.compressed_size as usize];
    file.read_exact(&mut compressed)
        .map_err(|e| Error::new(format!("Entry payload read failed: {e}")))?;
    let bytes_read = 30 + entry.compressed_size;

    let decoded = match entry.method {
        0 => compressed,
        8 => miniz_oxide::inflate::decompress_to_vec(&compressed)
            .map_err(|e| Error::new(format!("DEFLATE error on '{}': {e:?}", entry.name)))?,
        other => {
            return Err(Error::new(format!(
                "Unsupported ZIP compression method {other} for '{}'",
                entry.name
            )))
        }
    };
    Ok((decoded, bytes_read))
}

fn is_media_part(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("/media/")
        || lower.starts_with("media/")
        || lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".webp")
        || lower.ends_with(".mp4")
        || lower.ends_with(".wav")
        || lower.ends_with(".emf")
        || lower.ends_with(".wmf")
        || lower.ends_with(".bin")
}

fn classify_ooxml_from_entries(entries: &[CdEntry], has_macros: bool) -> IdentifiedFormat {
    let mut has_word = false;
    let mut has_xl = false;
    let mut has_ppt = false;
    for e in entries {
        if e.name.eq_ignore_ascii_case("word/document.xml") || e.name.starts_with("word/") {
            has_word = true;
        } else if e.name.eq_ignore_ascii_case("xl/workbook.xml") || e.name.starts_with("xl/") {
            has_xl = true;
        } else if e.name.eq_ignore_ascii_case("ppt/presentation.xml") || e.name.starts_with("ppt/")
        {
            has_ppt = true;
        }
    }
    if has_xl {
        if has_macros {
            IdentifiedFormat::Xlsm
        } else {
            IdentifiedFormat::Xlsx
        }
    } else if has_word {
        if has_macros {
            IdentifiedFormat::Docm
        } else {
            IdentifiedFormat::Docx
        }
    } else if has_ppt {
        if has_macros {
            IdentifiedFormat::Pptm
        } else {
            IdentifiedFormat::Pptx
        }
    } else {
        IdentifiedFormat::Unknown
    }
}

fn resolve_opc_target(base_dir: &str, target: &str) -> String {
    if let Some(stripped) = target.strip_prefix('/') {
        return stripped.to_string();
    }
    let mut parts: Vec<&str> = base_dir.split('/').filter(|s| !s.is_empty()).collect();
    for seg in target.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

/// **Stage 1** — Fast random-access file identification & ZIP Central Directory inventory.
///
/// Reads ONLY the file magic header and ZIP Central Directory (typically a few KiB),
/// even on 100 MB–1 GB+ documents. Never reads or decompresses media payloads.
pub fn identify_file_fast(path: &Path) -> Result<FileIdentification, Error> {
    let (id, _) = identify_file_fast_with_cd(path)?;
    Ok(id)
}

fn identify_file_fast_with_cd(
    path: &Path,
) -> Result<(FileIdentification, Option<(File, Vec<CdEntry>)>), Error> {
    let start = Instant::now();
    let mut file = File::open(path).map_err(|e| Error::new(format!("Cannot open file: {e}")))?;
    let file_size = file
        .metadata()
        .map_err(|e| Error::new(format!("Cannot stat file: {e}")))?
        .len();

    let mut magic = [0u8; 8];
    let n = file
        .read(&mut magic)
        .map_err(|e| Error::new(format!("Cannot read file header: {e}")))?;
    let mut bytes_read = n as u64;

    // PDF magic
    if n >= 5 && &magic[..5] == b"%PDF-" {
        return Ok((
            FileIdentification {
                format: IdentifiedFormat::Pdf,
                file_size_bytes: file_size,
                entry_count: 0,
                total_compressed_bytes: file_size,
                total_uncompressed_bytes: file_size,
                media_entry_count: 0,
                media_compressed_bytes: 0,
                has_macros: false,
                has_digital_signatures: false,
                has_custom_xml: false,
                is_zip_bomb_suspect: false,
                bytes_read_from_disk: bytes_read,
                elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
            },
            None,
        ));
    }

    // Legacy OLE2 Compound File Binary (.doc/.xls/.ppt or encrypted OOXML)
    if n >= 8 && magic == [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1] {
        return Ok((
            FileIdentification {
                format: IdentifiedFormat::LegacyBinary,
                file_size_bytes: file_size,
                entry_count: 0,
                total_compressed_bytes: file_size,
                total_uncompressed_bytes: file_size,
                media_entry_count: 0,
                media_compressed_bytes: 0,
                has_macros: false,
                has_digital_signatures: false,
                has_custom_xml: false,
                is_zip_bomb_suspect: false,
                bytes_read_from_disk: bytes_read,
                elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
            },
            None,
        ));
    }

    // ZIP / OOXML magic ("PK\x03\x04" or "PK\x05\x06")
    if n >= 4 && magic[0] == b'P' && magic[1] == b'K' && (magic[2] == 3 || magic[2] == 5) {
        let (entries, cd_bytes) = read_zip_central_directory(&mut file, file_size)?;
        bytes_read += cd_bytes;

        let mut total_comp = 0u64;
        let mut total_uncomp = 0u64;
        let mut media_count = 0usize;
        let mut media_comp = 0u64;
        let mut has_macros = false;
        let mut has_sigs = false;
        let mut has_custom_xml = false;

        for e in &entries {
            total_comp = total_comp.saturating_add(e.compressed_size);
            total_uncomp = total_uncomp.saturating_add(e.uncompressed_size);
            let lower = e.name.to_ascii_lowercase();
            if lower.ends_with("vbaproject.bin") {
                has_macros = true;
            }
            if lower.starts_with("_xmlsignatures/") {
                has_sigs = true;
            }
            if lower.starts_with("customxml/") {
                has_custom_xml = true;
            }
            if is_media_part(&e.name) {
                media_count += 1;
                media_comp = media_comp.saturating_add(e.compressed_size);
            }
        }

        let format = classify_ooxml_from_entries(&entries, has_macros);
        let is_zip_bomb_suspect = total_uncomp > 512 * 1024 * 1024
            && total_comp > 0
            && (total_uncomp / total_comp) > 100;

        let id = FileIdentification {
            format,
            file_size_bytes: file_size,
            entry_count: entries.len(),
            total_compressed_bytes: total_comp,
            total_uncompressed_bytes: total_uncomp,
            media_entry_count: media_count,
            media_compressed_bytes: media_comp,
            has_macros,
            has_digital_signatures: has_sigs,
            has_custom_xml,
            is_zip_bomb_suspect,
            bytes_read_from_disk: bytes_read,
            elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
        };
        return Ok((id, Some((file, entries))));
    }

    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase());
    let format = match ext.as_deref() {
        Some("csv") | Some("tsv") => IdentifiedFormat::Csv,
        _ => IdentifiedFormat::Unknown,
    };

    Ok((
        FileIdentification {
            format,
            file_size_bytes: file_size,
            entry_count: 0,
            total_compressed_bytes: file_size,
            total_uncompressed_bytes: file_size,
            media_entry_count: 0,
            media_compressed_bytes: 0,
            has_macros: false,
            has_digital_signatures: false,
            has_custom_xml: false,
            is_zip_bomb_suspect: false,
            bytes_read_from_disk: bytes_read,
            elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
        },
        None,
    ))
}

/// **Stage 2** — Fast structural skeleton extraction using targeted random-access reads.
///
/// Extracts ALL worksheet names/IDs/visibility/active tab (XLSX/XLSM), slide count (PPTX/PPTM),
/// or core/app metadata (DOCX/DOCM) in milliseconds — reading only a few KiB even from a 100 MB+ file.
pub fn load_structure_fast(path: &Path) -> Result<DocumentStructureSnapshot, Error> {
    let start = Instant::now();
    let (id, zip_handle) = identify_file_fast_with_cd(path)?;
    let mut bytes_read = id.bytes_read_from_disk;

    let Some((mut file, entries)) = zip_handle else {
        return Ok(DocumentStructureSnapshot {
            identification: id,
            main_part: None,
            worksheets: Vec::new(),
            slide_count: None,
            declared_page_count: None,
            declared_word_count: None,
            title: None,
            bytes_read_from_disk: bytes_read,
            elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
        });
    };

    let by_name: HashMap<&str, &CdEntry> = entries.iter().map(|e| (e.name.as_str(), e)).collect();
    const STRUCTURAL_CAP: u64 = 16 * 1024 * 1024; // 16 MiB cap for structural XML

    let mut read_xml_part = |name: &str| -> Option<String> {
        let entry = by_name.get(name)?;
        let (bytes, r) = read_single_zip_entry(&mut file, entry, STRUCTURAL_CAP).ok()?;
        bytes_read += r;
        String::from_utf8(bytes).ok()
    };

    // 1. Parse root `_rels/.rels` to resolve the real main Office document part.
    let mut main_part = None;
    if let Some(rels_xml) = read_xml_part("_rels/.rels") {
        if let Ok(doc) = roxmltree::Document::parse(&rels_xml) {
            for node in doc.descendants().filter(|n| n.has_tag_name("Relationship")) {
                let kind = node.attribute("Type").unwrap_or("");
                if kind == TRANSITIONAL_OFFICE_DOC || kind == STRICT_OFFICE_DOC {
                    if let Some(target) = node.attribute("Target") {
                        main_part = Some(resolve_opc_target("", target));
                        break;
                    }
                }
            }
        }
    }

    let mut worksheets = Vec::new();
    let mut slide_count = None;
    let mut declared_page_count = None;
    let mut declared_word_count = None;
    let mut title = None;

    // 2. Parse workbook structure (ALL sheets, visibility, active tab, rel target)
    if matches!(id.format, IdentifiedFormat::Xlsx | IdentifiedFormat::Xlsm) {
        let wb_part = main_part
            .clone()
            .unwrap_or_else(|| "xl/workbook.xml".to_string());
        let wb_dir = wb_part.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
        let wb_file = wb_part
            .rsplit_once('/')
            .map(|(_, f)| f)
            .unwrap_or(&wb_part);
        let wb_rels_part = if wb_dir.is_empty() {
            format!("_rels/{wb_file}.rels")
        } else {
            format!("{wb_dir}/_rels/{wb_file}.rels")
        };

        let mut rel_targets: HashMap<String, String> = HashMap::new();
        if let Some(wb_rels_xml) = read_xml_part(&wb_rels_part) {
            if let Ok(doc) = roxmltree::Document::parse(&wb_rels_xml) {
                for node in doc.descendants().filter(|n| n.has_tag_name("Relationship")) {
                    if let (Some(rid), Some(target)) =
                        (node.attribute("Id"), node.attribute("Target"))
                    {
                        rel_targets.insert(rid.to_string(), resolve_opc_target(wb_dir, target));
                    }
                }
            }
        }

        if let Some(wb_xml) = read_xml_part(&wb_part) {
            if let Ok(doc) = roxmltree::Document::parse(&wb_xml) {
                let active_tab: usize = doc
                    .descendants()
                    .find(|n| n.has_tag_name("workbookView"))
                    .and_then(|n| n.attribute("activeTab"))
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);

                for (idx, sheet) in doc
                    .descendants()
                    .filter(|n| n.has_tag_name("sheet"))
                    .enumerate()
                {
                    let name = sheet.attribute("name").unwrap_or("").to_string();
                    let sheet_id = sheet
                        .attribute("sheetId")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or((idx + 1) as u32);
                    let rel_id = sheet
                        .attributes()
                        .find(|a| a.name() == "id")
                        .map(|a| a.value().to_string())
                        .unwrap_or_default();
                    let visibility = match sheet.attribute("state") {
                        Some("hidden") => WorksheetVisibility::Hidden,
                        Some("veryHidden") => WorksheetVisibility::VeryHidden,
                        _ => WorksheetVisibility::Visible,
                    };
                    let target_part = rel_targets.get(&rel_id).cloned();
                    worksheets.push(WorksheetMeta {
                        name,
                        sheet_id,
                        rel_id,
                        target_part,
                        visibility,
                        is_active: idx == active_tab,
                    });
                }
            }
        }
    }

    // 3. Parse presentation slide count
    if matches!(id.format, IdentifiedFormat::Pptx | IdentifiedFormat::Pptm) {
        let ppt_part = main_part
            .clone()
            .unwrap_or_else(|| "ppt/presentation.xml".to_string());
        if let Some(ppt_xml) = read_xml_part(&ppt_part) {
            if let Ok(doc) = roxmltree::Document::parse(&ppt_xml) {
                slide_count = Some(
                    doc.descendants()
                        .filter(|n| n.has_tag_name("sldId"))
                        .count(),
                );
            }
        }
    }

    // 4. Parse docProps/app.xml & docProps/core.xml for page/word count and title
    if let Some(app_xml) = read_xml_part("docProps/app.xml") {
        if let Ok(doc) = roxmltree::Document::parse(&app_xml) {
            for node in doc.descendants() {
                if node.has_tag_name("Pages") {
                    declared_page_count = node.text().and_then(|t| t.trim().parse().ok());
                } else if node.has_tag_name("Words") {
                    declared_word_count = node.text().and_then(|t| t.trim().parse().ok());
                } else if node.has_tag_name("Slides") && slide_count.is_none() {
                    slide_count = node.text().and_then(|t| t.trim().parse().ok());
                }
            }
        }
    }
    if let Some(core_xml) = read_xml_part("docProps/core.xml") {
        if let Ok(doc) = roxmltree::Document::parse(&core_xml) {
            for node in doc.descendants() {
                if node.has_tag_name("title") {
                    if let Some(t) = node.text().map(str::trim).filter(|s| !s.is_empty()) {
                        title = Some(t.to_string());
                        break;
                    }
                }
            }
        }
    }

    Ok(DocumentStructureSnapshot {
        identification: id,
        main_part,
        worksheets,
        slide_count,
        declared_page_count,
        declared_word_count,
        title,
        bytes_read_from_disk: bytes_read,
        elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
    })
}

/// **Stages 1–6** — Progressive Staged Document Open with Cooperative Cancellation.
///
/// Updates [`ProgressiveLoadHandle`] with honest real work units (never fake percentages)
/// across `Opening` -> `StructureReady` -> `FirstContentReady` -> `InteractiveReady` -> `FullyReady`.
pub fn open_progressive_staged(
    path: &Path,
    handle: &ProgressiveLoadHandle,
) -> Result<StagedOpenResult, Error> {
    let total_start = Instant::now();
    handle.update(
        DocumentLoadStage::Opening,
        "Stage 1: Identifying package structure",
        0,
        None,
        false,
    );

    if handle.is_cancelled() {
        handle.cancel();
        return Err(Error::new("Document open cancelled"));
    }

    let s2_start = Instant::now();
    let structure = match load_structure_fast(path) {
        Ok(s) => s,
        Err(e) => {
            handle.update(
                DocumentLoadStage::Failed(e.to_string()),
                e.to_string(),
                0,
                None,
                false,
            );
            return Err(e);
        }
    };
    let stage1_ms = structure.identification.elapsed_ms;
    let stage2_ms = s2_start.elapsed().as_secs_f64() * 1000.0;

    if structure.identification.is_zip_bomb_suspect {
        let msg = "Blocked unsafe archive with extreme decompression ratio";
        handle.update(DocumentLoadStage::Failed(msg.to_string()), msg, 0, None, false);
        return Err(Error::new(msg));
    }

    let total_units = if !structure.worksheets.is_empty() {
        Some(structure.worksheets.len())
    } else if let Some(slides) = structure.slide_count {
        Some(slides)
    } else {
        Some(structure.identification.entry_count)
    };

    handle.update(
        DocumentLoadStage::StructureReady,
        format!(
            "Stage 2 ready ({:.1} ms, {} KiB read)",
            stage2_ms,
            structure.bytes_read_from_disk / 1024
        ),
        0,
        total_units,
        false,
    );

    if handle.is_cancelled() {
        handle.cancel();
        return Err(Error::new("Document open cancelled"));
    }

    let full_start = Instant::now();
    let raw_bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            let msg = format!("Failed to read file bytes: {e}");
            handle.update(DocumentLoadStage::Failed(msg.clone()), msg.clone(), 0, None, false);
            return Err(Error::new(msg));
        }
    };

    if handle.is_cancelled() {
        handle.cancel();
        return Err(Error::new("Document open cancelled"));
    }

    handle.update(
        DocumentLoadStage::FirstContentReady,
        "Stage 3: Parsing primary document content",
        0,
        total_units,
        false,
    );

    let opened = match crate::save::open(raw_bytes) {
        Ok(o) => o,
        Err(e) => {
            handle.update(
                DocumentLoadStage::Failed(e.to_string()),
                e.to_string(),
                0,
                None,
                false,
            );
            return Err(e);
        }
    };

    if handle.is_cancelled() {
        handle.cancel();
        return Err(Error::new("Document open cancelled"));
    }

    let full_open_ms = full_start.elapsed().as_secs_f64() * 1000.0;
    let done_units = total_units.unwrap_or(1);
    handle.update(
        DocumentLoadStage::InteractiveReady,
        "Stage 4: Interactive model ready",
        done_units,
        total_units,
        true,
    );
    handle.update(
        DocumentLoadStage::FullyReady,
        format!(
            "Document ready ({:.1} ms total)",
            total_start.elapsed().as_secs_f64() * 1000.0
        ),
        done_units,
        total_units,
        true,
    );

    Ok(StagedOpenResult {
        structure,
        opened,
        stage1_ms,
        stage2_ms,
        full_open_ms,
        total_ms: total_start.elapsed().as_secs_f64() * 1000.0,
    })
}
