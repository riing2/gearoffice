// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Hardened Progressive PDF Reader (`gear-pdf` 1.0, §2, §3, §4).
//!
//! - Validates `%PDF-` header, `startxref`, classic `xref` tables, trailer `/Root`/`/Encrypt`/`/Info`,
//!   and incremental `/Prev` revisions.
//! - Guards against cyclic indirect references (`HashSet<ObjRef>`), excessive recursion depth,
//!   object count overflow, and FlateDecode zip bombs (`max_decompressed_stream_bytes` & ratio).
//! - NEVER executes JavaScript/OpenAction or bypasses encryption permissions!
//! - Progressive: indexes pages on open without decoding page streams or images until requested.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::sync::atomic::AtomicBool;

use flate2::read::ZlibDecoder;

use crate::cos::{
    CosObject, ObjRef, PdfCapabilityGate, PdfMetadata, PdfPageIndexEntry, PdfRect,
};
use crate::error::PdfError;
use crate::limits::{PdfSecurityLimits, PdfSourceIdentity};
use crate::render::{GearPdfNativeRenderer, GearPdfPageDisplayList};

#[derive(Clone, Debug)]
pub struct PdfDocument {
    pub path: PathBuf,
    pub version: String,
    pub source_identity: PdfSourceIdentity,
    pub limits: PdfSecurityLimits,
    pub xref_offsets: HashMap<u32, u64>,
    pub trailer_size: u32,
    pub root_ref: ObjRef,
    pub pages_root_ref: Option<ObjRef>,
    pub info_ref: Option<ObjRef>,
    pub encrypt_ref: Option<ObjRef>,
    pub startxref_offset: u64,
    pub incremental_revision_count: usize,
    pub metadata: PdfMetadata,
    pub pages: Vec<PdfPageIndexEntry>,
    pub capabilities: PdfCapabilityGate,
    raw_bytes: Arc<[u8]>,
    password: Option<String>,
    /// Persistent parsed `GearPdfNativeRenderer` initialized at most once per document (§7).
    /// Avoids re-parsing the PDF for every page request and holds zero document-wide locks.
    cached_renderer: Arc<OnceLock<Result<Arc<GearPdfNativeRenderer>, String>>>,
}

impl PdfDocument {
    /// Opens a PDF progressively: parses header, xref chain, catalog, metadata, and page index
    /// WITHOUT decoding page content streams or embedded images (§4).
    pub fn open(path: &Path) -> Result<Self, PdfError> {
        Self::open_with_password(path, None, PdfSecurityLimits::default())
    }

    pub fn open_with_limits(path: &Path, limits: PdfSecurityLimits) -> Result<Self, PdfError> {
        Self::open_with_password(path, None, limits)
    }

    /// Opens a PDF with optional user password, supporting classic XRef tables, PDF 1.5+ XRef
    /// streams, Hybrid XRef, Object Streams (`/ObjStm`), and password-protected PDFs (§2 & §3).
    /// NEVER bypasses encryption permissions when password is missing or invalid.
    pub fn open_with_password(
        path: &Path,
        password: Option<&str>,
        limits: PdfSecurityLimits,
    ) -> Result<Self, PdfError> {
        let source_identity = PdfSourceIdentity::capture(path)?;
        if source_identity.file_size > limits.max_file_bytes {
            return Err(PdfError::SecurityLimit(format!(
                "file size {} exceeds limit {}",
                source_identity.file_size, limits.max_file_bytes
            )));
        }
        let raw_vec = std::fs::read(path)?;
        if !raw_vec.starts_with(b"%PDF-") {
            return Err(PdfError::Malformed("missing %PDF- header".to_string()));
        }
        let version = raw_vec
            .iter()
            .skip(5)
            .take(8)
            .take_while(|&&b| b != b'\r' && b != b'\n')
            .copied()
            .collect::<Vec<u8>>();
        let version = String::from_utf8_lossy(&version).trim().to_string();
        let raw_bytes: Arc<[u8]> = Arc::from(raw_vec);

        let startxref_offset = find_startxref(&raw_bytes)?;
        let classic_res = parse_xref_chain(&raw_bytes, startxref_offset, limits);

        // PDF 1.5+ XRef streams, Object Streams (/ObjStm), or encrypted PDFs with valid password:
        // handled independently via `GearPdfNativeRenderer` (hayro-syntax + hayro-interpret, Apache-2.0).
        let (xref_offsets, trailer, rev_count) = match classic_res {
            Ok(parsed) => parsed,
            Err(classic_err) => {
                let renderer = GearPdfNativeRenderer::open(raw_bytes.clone(), password).map_err(
                    |render_err| match render_err {
                        PdfError::Encrypted(_) => render_err,
                        _ => classic_err,
                    },
                )?;
                let mut pages = Vec::with_capacity(renderer.page_count());
                for idx in 0..renderer.page_count() {
                    let (w, h) = renderer.page_dimensions(idx).unwrap_or((612.0, 792.0));
                    pages.push(PdfPageIndexEntry {
                        page_index: idx,
                        page_ref: ObjRef { obj_num: (idx as u32) + 1, gen_num: 0 },
                        media_box: PdfRect {
                            llx: 0.0,
                            lly: 0.0,
                            urx: w as f64,
                            ury: h as f64,
                        },
                        crop_box: None,
                        rotate_degrees: 0,
                        content_refs: Vec::new(),
                        has_annotations: false,
                    });
                }
                let has_sigs = raw_bytes.windows(10).any(|w| w == b"/ByteRange")
                    || raw_bytes.windows(10).any(|w| w == b"/SigFlags ");
                let has_js = raw_bytes.windows(11).any(|w| w == b"/OpenAction")
                    || raw_bytes.windows(11).any(|w| w == b"/JavaScript");
                let has_acroform = raw_bytes.windows(9).any(|w| w == b"/AcroForm");
                let is_encrypted = raw_bytes.windows(8).any(|w| w == b"/Encrypt");
                let mut unsupported_reasons = Vec::new();
                if has_sigs {
                    unsupported_reasons.push("document contains digital signatures".to_string());
                }
                if has_js {
                    unsupported_reasons
                        .push("JavaScript/OpenAction detected and disabled by security policy".to_string());
                }
                return Ok(Self {
                    path: path.to_path_buf(),
                    version,
                    source_identity,
                    limits,
                    xref_offsets: HashMap::new(),
                    trailer_size: 0,
                    root_ref: ObjRef { obj_num: 1, gen_num: 0 },
                    pages_root_ref: None,
                    info_ref: None,
                    encrypt_ref: None,
                    startxref_offset,
                    incremental_revision_count: 1,
                    metadata: PdfMetadata::default(),
                    pages,
                    capabilities: PdfCapabilityGate {
                        native_read_supported: true,
                        native_render_supported: true,
                        native_edit_supported: false,
                        native_save_supported: false,
                        is_encrypted,
                        has_digital_signatures: has_sigs,
                        has_javascript_or_actions: has_js,
                        has_acroform,
                        unsupported_reasons,
                    },
                    raw_bytes,
                    password: password.map(ToString::to_string),
                    cached_renderer: {
                        let cell = Arc::new(OnceLock::new());
                        let _ = cell.set(Ok(Arc::new(renderer)));
                        cell
                    },
                });
            }
        };

        let trailer_size = trailer
            .dict_get("Size")
            .and_then(CosObject::as_i64)
            .unwrap_or(xref_offsets.len() as i64 + 1) as u32;
        let encrypt_ref = trailer.dict_get("Encrypt").and_then(CosObject::as_ref);
        let is_encrypted = trailer.dict_get("Encrypt").is_some();
        if is_encrypted {
            // Security requirement (§3): never bypass encryption without valid credentials!
            if password.is_none_or(str::is_empty) {
                return Err(PdfError::Encrypted(
                    "PDF is encrypted (/Encrypt present); password authentication required"
                        .to_string(),
                ));
            }
            let renderer = GearPdfNativeRenderer::open(raw_bytes.clone(), password)?;
            let mut pages = Vec::with_capacity(renderer.page_count());
            for idx in 0..renderer.page_count() {
                let (w, h) = renderer.page_dimensions(idx).unwrap_or((612.0, 792.0));
                pages.push(PdfPageIndexEntry {
                    page_index: idx,
                    page_ref: ObjRef { obj_num: (idx as u32) + 1, gen_num: 0 },
                    media_box: PdfRect {
                        llx: 0.0,
                        lly: 0.0,
                        urx: w as f64,
                        ury: h as f64,
                    },
                    crop_box: None,
                    rotate_degrees: 0,
                    content_refs: Vec::new(),
                    has_annotations: false,
                });
            }
            return Ok(Self {
                path: path.to_path_buf(),
                version,
                source_identity,
                limits,
                xref_offsets,
                trailer_size,
                root_ref: ObjRef { obj_num: 1, gen_num: 0 },
                pages_root_ref: None,
                info_ref: None,
                encrypt_ref,
                startxref_offset,
                incremental_revision_count: rev_count,
                metadata: PdfMetadata::default(),
                pages,
                capabilities: PdfCapabilityGate {
                    native_read_supported: true,
                    native_render_supported: true,
                    native_edit_supported: false,
                    native_save_supported: false,
                    is_encrypted: true,
                    has_digital_signatures: false,
                    has_javascript_or_actions: false,
                    has_acroform: false,
                    unsupported_reasons: vec![
                        "encrypted PDF opened with user password (read/render only)".to_string(),
                    ],
                },
                raw_bytes,
                password: password.map(ToString::to_string),
                cached_renderer: {
                    let cell = Arc::new(OnceLock::new());
                    let _ = cell.set(Ok(Arc::new(renderer)));
                    cell
                },
            });
        }

        let root_ref = trailer
            .dict_get("Root")
            .and_then(CosObject::as_ref)
            .ok_or_else(|| PdfError::Malformed("trailer missing /Root reference".to_string()))?;
        let info_ref = trailer.dict_get("Info").and_then(CosObject::as_ref);
        let cached_renderer: Arc<OnceLock<Result<Arc<GearPdfNativeRenderer>, String>>> =
            Arc::new(OnceLock::new());
        let native_render_ok = match GearPdfNativeRenderer::open(raw_bytes.clone(), password) {
            Ok(r) => {
                let _ = cached_renderer.set(Ok(Arc::new(r)));
                true
            }
            Err(e) => {
                let _ = cached_renderer.set(Err(e.to_string()));
                false
            }
        };

        let mut doc = Self {
            path: path.to_path_buf(),
            version,
            source_identity,
            limits,
            xref_offsets,
            trailer_size,
            root_ref,
            pages_root_ref: None,
            info_ref,
            encrypt_ref,
            startxref_offset,
            incremental_revision_count: rev_count,
            metadata: PdfMetadata::default(),
            pages: Vec::new(),
            capabilities: PdfCapabilityGate {
                native_read_supported: true,
                native_render_supported: native_render_ok,
                native_edit_supported: true,
                native_save_supported: true,
                is_encrypted: false,
                has_digital_signatures: false,
                has_javascript_or_actions: false,
                has_acroform: false,
                unsupported_reasons: Vec::new(),
            },
            raw_bytes,
            password: password.map(ToString::to_string),
            cached_renderer,
        };

        // Detect JavaScript / OpenAction / AcroForm / Digital Signatures safely without executing!
        let catalog = doc.read_object(root_ref)?;
        let has_js = catalog.dict_get("OpenAction").is_some()
            || catalog.dict_get("AA").is_some()
            || catalog
                .dict_get("Names")
                .and_then(|n| doc.resolve_obj(n).ok())
                .is_some_and(|n| n.dict_get("JavaScript").is_some());
        let has_acroform = catalog.dict_get("AcroForm").is_some();
        let has_sigs = doc.raw_bytes.windows(10).any(|w| w == b"/ByteRange")
            || doc.raw_bytes.windows(10).any(|w| w == b"/SigFlags ");

        doc.capabilities.has_javascript_or_actions = has_js;
        doc.capabilities.has_acroform = has_acroform;
        doc.capabilities.has_digital_signatures = has_sigs;
        if has_sigs {
            doc.capabilities
                .unsupported_reasons
                .push("document contains digital signatures".to_string());
        }
        if has_js {
            doc.capabilities
                .unsupported_reasons
                .push("JavaScript/OpenAction detected and disabled by security policy".to_string());
        }

        if let Some(iref) = info_ref {
            if let Ok(info) = doc.read_object(iref) {
                doc.metadata.title = dict_str(&info, "Title");
                doc.metadata.author = dict_str(&info, "Author");
                doc.metadata.subject = dict_str(&info, "Subject");
                doc.metadata.creator = dict_str(&info, "Creator");
                doc.metadata.producer = dict_str(&info, "Producer");
            }
        }

        if let Some(pages_ref) = catalog.dict_get("Pages").and_then(CosObject::as_ref) {
            doc.pages_root_ref = Some(pages_ref);
            let mut visited = HashSet::new();
            let mut pages = Vec::new();
            doc.collect_pages(pages_ref, PdfRect::default(), 0, &mut visited, &mut pages, 0)?;
            doc.pages = pages;
        }

        Ok(doc)
    }

    pub fn raw_bytes(&self) -> &[u8] {
        &self.raw_bytes
    }

    /// Shared immutable source bytes (zero-copy clone for lazy rendering & viewer caching).
    pub fn shared_bytes(&self) -> Arc<[u8]> {
        self.raw_bytes.clone()
    }

    /// Lazily renders a single page into a neutral `GearPdfPageDisplayList` using the persistent
    /// `GearPdfNativeRenderer` (`hayro-interpret` 0.7, Apache-2.0) — NEVER re-parses the PDF per page (§7)!
    pub fn render_page_native(
        &self,
        page_index: usize,
        cancel: Option<&AtomicBool>,
    ) -> Result<GearPdfPageDisplayList, PdfError> {
        let renderer_res = self.cached_renderer.get_or_init(|| {
            GearPdfNativeRenderer::open(self.raw_bytes.clone(), self.password.as_deref())
                .map(Arc::new)
                .map_err(|e| e.to_string())
        });
        let renderer = renderer_res
            .as_ref()
            .map_err(|msg| PdfError::Malformed(msg.clone()))?;
        renderer.render_page(page_index, cancel)
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// Reads an indirect object by `ObjRef` using the parsed `xref` table.
    pub fn read_object(&self, obj_ref: ObjRef) -> Result<CosObject, PdfError> {
        let &off = self.xref_offsets.get(&obj_ref.obj_num).ok_or_else(|| {
            PdfError::Malformed(format!("object {} not found in xref", obj_ref.obj_num))
        })?;
        let slice = self
            .raw_bytes
            .get(off as usize..)
            .ok_or_else(|| PdfError::Malformed("xref offset out of bounds".to_string()))?;
        let mut p = Lexer::new(slice);
        let _num = p.read_int()?;
        let _gen = p.read_int()?;
        p.expect_keyword(b"obj")?;
        let obj = p.parse_object(0, self.limits.max_recursion_depth)?;
        Ok(obj)
    }

    pub fn resolve_obj(&self, obj: &CosObject) -> Result<CosObject, PdfError> {
        let mut cur = obj.clone();
        let mut visited = HashSet::new();
        let mut depth = 0usize;
        while let CosObject::Reference(r) = cur {
            if !visited.insert(r) {
                return Err(PdfError::CyclicReference(r.obj_num));
            }
            depth += 1;
            if depth > self.limits.max_recursion_depth {
                return Err(PdfError::SecurityLimit(
                    "indirect reference chain exceeded max_recursion_depth".to_string(),
                ));
            }
            cur = self.read_object(r)?;
        }
        Ok(cur)
    }

    /// On-demand decompression of a single page's content stream(s) with strict zip-bomb bounds (§3, §4).
    pub fn decode_page_content_stream(&self, page_index: usize) -> Result<Vec<u8>, PdfError> {
        let page = self
            .pages
            .get(page_index)
            .ok_or_else(|| PdfError::MutationOutOfRange(format!("page {page_index} out of range")))?;
        let mut combined = Vec::new();
        for &cref in &page.content_refs {
            let obj = self.read_object(cref)?;
            if let CosObject::Stream { dict, raw_data } = obj {
                let decoded = decode_stream(&dict, &raw_data, self.limits)?;
                if combined.len().saturating_add(decoded.len())
                    > self.limits.max_decompressed_stream_bytes
                {
                    return Err(PdfError::SecurityLimit(
                        "combined page content stream exceeds memory limit".to_string(),
                    ));
                }
                combined.extend_from_slice(&decoded);
                combined.push(b'\n');
            }
        }
        Ok(combined)
    }

    fn collect_pages(
        &self,
        node_ref: ObjRef,
        inherited_box: PdfRect,
        inherited_rotate: i32,
        visited: &mut HashSet<ObjRef>,
        out: &mut Vec<PdfPageIndexEntry>,
        depth: usize,
    ) -> Result<(), PdfError> {
        if !visited.insert(node_ref) {
            return Err(PdfError::CyclicReference(node_ref.obj_num));
        }
        if depth > self.limits.max_recursion_depth {
            return Err(PdfError::SecurityLimit("page tree depth exceeded".to_string()));
        }
        let obj = self.read_object(node_ref)?;
        let media_box = obj
            .dict_get("MediaBox")
            .and_then(parse_pdf_rect)
            .unwrap_or(inherited_box);
        let rotate = obj
            .dict_get("Rotate")
            .and_then(CosObject::as_i64)
            .map(|r| r as i32)
            .unwrap_or(inherited_rotate);

        match obj.dict_get("Type").and_then(CosObject::as_name) {
            Some("Pages") => {
                if let Some(kids) = obj.dict_get("Kids").and_then(CosObject::as_array) {
                    for k in kids {
                        if let Some(kr) = k.as_ref() {
                            self.collect_pages(kr, media_box, rotate, visited, out, depth + 1)?;
                        }
                    }
                }
            }
            Some("Page") => {
                if out.len() >= self.limits.max_pages {
                    return Err(PdfError::SecurityLimit("max_pages exceeded".to_string()));
                }
                let crop_box = obj.dict_get("CropBox").and_then(parse_pdf_rect);
                let mut content_refs = Vec::new();
                if let Some(c) = obj.dict_get("Contents") {
                    match c {
                        CosObject::Reference(r) => content_refs.push(*r),
                        CosObject::Array(arr) => {
                            for item in arr {
                                if let Some(r) = item.as_ref() {
                                    content_refs.push(r);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                let has_annotations = obj.dict_get("Annots").is_some();
                out.push(PdfPageIndexEntry {
                    page_index: out.len(),
                    page_ref: node_ref,
                    media_box,
                    crop_box,
                    rotate_degrees: rotate,
                    content_refs,
                    has_annotations,
                });
            }
            _ => {}
        }
        Ok(())
    }
}

pub fn decode_stream(
    dict: &[(String, CosObject)],
    raw_data: &[u8],
    limits: PdfSecurityLimits,
) -> Result<Vec<u8>, PdfError> {
    let filter = dict
        .iter()
        .find_map(|(k, v)| (k == "Filter").then_some(v))
        .and_then(CosObject::as_name);

    match filter {
        None => {
            if raw_data.len() > limits.max_decompressed_stream_bytes {
                return Err(PdfError::SecurityLimit("raw stream exceeds limit".to_string()));
            }
            Ok(raw_data.to_vec())
        }
        Some("FlateDecode") => {
            let mut dec = ZlibDecoder::new(raw_data);
            let mut out = Vec::new();
            let mut chunk = [0u8; 8192];
            let max_allowed = limits
                .max_decompressed_stream_bytes
                .min(raw_data.len().max(1024).saturating_mul(limits.max_decompression_ratio));
            loop {
                let n = dec
                    .read(&mut chunk)
                    .map_err(|e| PdfError::Malformed(format!("FlateDecode failed: {e}")))?;
                if n == 0 {
                    break;
                }
                if out.len().saturating_add(n) > max_allowed {
                    return Err(PdfError::SecurityLimit(
                        "FlateDecode exceeded decompression budget / ratio".to_string(),
                    ));
                }
                out.extend_from_slice(&chunk[..n]);
            }
            Ok(out)
        }
        Some(other) => Err(PdfError::UnsupportedFilter(other.to_string())),
    }
}

fn find_startxref(bytes: &[u8]) -> Result<u64, PdfError> {
    let tail_start = bytes.len().saturating_sub(2048);
    let tail = &bytes[tail_start..];
    let pos = tail
        .windows(9)
        .rposition(|w| w == b"startxref")
        .ok_or_else(|| PdfError::Malformed("missing startxref marker".to_string()))?;
    let after = &tail[pos + 9..];
    let s = String::from_utf8_lossy(after);
    let num_str = s
        .split_whitespace()
        .next()
        .ok_or_else(|| PdfError::Malformed("missing startxref byte offset".to_string()))?;
    num_str
        .parse::<u64>()
        .map_err(|_| PdfError::Malformed("invalid startxref offset".to_string()))
}

fn parse_xref_chain(
    bytes: &[u8],
    initial_offset: u64,
    limits: PdfSecurityLimits,
) -> Result<(HashMap<u32, u64>, CosObject, usize), PdfError> {
    let mut offsets: HashMap<u32, u64> = HashMap::new();
    let mut first_trailer: Option<CosObject> = None;
    let mut visited_xrefs = HashSet::new();
    let mut cur_off = Some(initial_offset);
    let mut rev_count = 0usize;

    while let Some(off) = cur_off {
        if !visited_xrefs.insert(off) {
            return Err(PdfError::Malformed("cyclic /Prev xref chain".to_string()));
        }
        rev_count += 1;
        if rev_count > limits.max_recursion_depth {
            return Err(PdfError::SecurityLimit("too many incremental revisions".to_string()));
        }
        let slice = bytes
            .get(off as usize..)
            .ok_or_else(|| PdfError::Malformed("xref offset out of file bounds".to_string()))?;
        let mut lex = Lexer::new(slice);
        lex.skip_ws();
        if !lex.starts_with(b"xref") {
            return Err(PdfError::Malformed(
                "cross-reference stream (PDF 1.5+) or invalid xref at startxref".to_string(),
            ));
        }
        lex.pos += 4;
        loop {
            lex.skip_ws();
            if lex.starts_with(b"trailer") {
                lex.pos += 7;
                break;
            }
            let first_obj = lex.read_int()? as u32;
            let count = lex.read_int()? as u32;
            for i in 0..count {
                let entry_off = lex.read_int()? as u64;
                let _gen = lex.read_int()?;
                lex.skip_ws();
                let flag = lex.next_byte().ok_or_else(|| PdfError::Malformed("truncated xref".to_string()))?;
                if flag == b'n' {
                    if offsets.len() >= limits.max_objects {
                        return Err(PdfError::SecurityLimit("max_objects exceeded".to_string()));
                    }
                    // Newer revision takes precedence over older `/Prev` revisions!
                    offsets.entry(first_obj + i).or_insert(entry_off);
                }
            }
        }
        let trailer = lex.parse_object(0, limits.max_recursion_depth)?;
        cur_off = trailer
            .dict_get("Prev")
            .and_then(CosObject::as_i64)
            .map(|v| v as u64);
        if first_trailer.is_none() {
            first_trailer = Some(trailer);
        }
    }

    let trailer = first_trailer
        .ok_or_else(|| PdfError::Malformed("missing PDF trailer dictionary".to_string()))?;
    Ok((offsets, trailer, rev_count))
}

fn parse_pdf_rect(obj: &CosObject) -> Option<PdfRect> {
    let arr = obj.as_array()?;
    if arr.len() < 4 {
        return None;
    }
    Some(PdfRect {
        llx: arr[0].as_f64()?,
        lly: arr[1].as_f64()?,
        urx: arr[2].as_f64()?,
        ury: arr[3].as_f64()?,
    })
}

fn dict_str(obj: &CosObject, key: &str) -> Option<String> {
    match obj.dict_get(key)? {
        CosObject::LiteralString(b) | CosObject::HexString(b) => {
            Some(String::from_utf8_lossy(b).into_owned())
        }
        _ => None,
    }
}

struct Lexer<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Lexer<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn starts_with(&self, pat: &[u8]) -> bool {
        self.data.get(self.pos..).is_some_and(|s| s.starts_with(pat))
    }

    fn next_byte(&mut self) -> Option<u8> {
        let b = *self.data.get(self.pos)?;
        self.pos += 1;
        Some(b)
    }

    fn peek(&self) -> Option<u8> {
        self.data.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n' | 0x0C | 0x00) {
                self.pos += 1;
            } else if b == b'%' {
                while let Some(c) = self.next_byte() {
                    if c == b'\n' || c == b'\r' {
                        break;
                    }
                }
            } else {
                break;
            }
        }
    }

    fn expect_keyword(&mut self, kw: &[u8]) -> Result<(), PdfError> {
        self.skip_ws();
        if self.starts_with(kw) {
            self.pos += kw.len();
            Ok(())
        } else {
            Err(PdfError::Malformed(format!(
                "expected keyword {}",
                String::from_utf8_lossy(kw)
            )))
        }
    }

    fn read_token(&mut self) -> String {
        self.skip_ws();
        let start = self.pos;
        while let Some(b) = self.peek() {
            if matches!(
                b,
                b' ' | b'\t' | b'\r' | b'\n' | 0x0C | b'<' | b'>' | b'[' | b']' | b'(' | b')' | b'/'
            ) {
                break;
            }
            self.pos += 1;
        }
        String::from_utf8_lossy(&self.data[start..self.pos]).into_owned()
    }

    fn read_int(&mut self) -> Result<i64, PdfError> {
        let tok = self.read_token();
        tok.parse::<i64>()
            .map_err(|_| PdfError::Malformed(format!("expected integer, got '{tok}'")))
    }

    fn parse_object(&mut self, depth: usize, max_depth: usize) -> Result<CosObject, PdfError> {
        if depth > max_depth {
            return Err(PdfError::SecurityLimit("COS object nesting too deep".to_string()));
        }
        self.skip_ws();
        if self.starts_with(b"<<") {
            self.pos += 2;
            let mut entries = Vec::new();
            loop {
                self.skip_ws();
                if self.starts_with(b">>") {
                    self.pos += 2;
                    break;
                }
                let key = match self.parse_object(depth + 1, max_depth)? {
                    CosObject::Name(n) => n,
                    _ => return Err(PdfError::Malformed("dict key must be Name".to_string())),
                };
                let val = self.parse_object(depth + 1, max_depth)?;
                entries.push((key, val));
            }
            let saved = self.pos;
            self.skip_ws();
            if self.starts_with(b"stream") {
                self.pos += 6;
                if self.starts_with(b"\r\n") {
                    self.pos += 2;
                } else if self.starts_with(b"\n") {
                    self.pos += 1;
                }
                let length = entries
                    .iter()
                    .find_map(|(k, v)| (k == "Length").then_some(v))
                    .and_then(CosObject::as_i64)
                    .map(|v| v.max(0) as usize);
                let data_start = self.pos;
                let data_end = if let Some(len) = length {
                    data_start.saturating_add(len).min(self.data.len())
                } else {
                    self.data[data_start..]
                        .windows(9)
                        .position(|w| w == b"endstream")
                        .map(|rel| data_start + rel)
                        .unwrap_or(self.data.len())
                };
                let raw_data = self.data[data_start..data_end].to_vec();
                self.pos = data_end;
                return Ok(CosObject::Stream {
                    dict: entries,
                    raw_data,
                });
            }
            self.pos = saved;
            return Ok(CosObject::Dict(entries));
        }

        match self.peek() {
            Some(b'/') => {
                self.pos += 1;
                let name = self.read_token();
                Ok(CosObject::Name(name))
            }
            Some(b'[') => {
                self.pos += 1;
                let mut items = Vec::new();
                loop {
                    self.skip_ws();
                    if self.peek() == Some(b']') {
                        self.pos += 1;
                        break;
                    }
                    items.push(self.parse_object(depth + 1, max_depth)?);
                }
                Ok(CosObject::Array(items))
            }
            Some(b'(') => {
                self.pos += 1;
                let mut out = Vec::new();
                let mut parens = 1usize;
                while let Some(b) = self.next_byte() {
                    if b == b'\\' {
                        if let Some(esc) = self.next_byte() {
                            out.push(esc);
                        }
                    } else if b == b'(' {
                        parens += 1;
                        out.push(b);
                    } else if b == b')' {
                        parens -= 1;
                        if parens == 0 {
                            break;
                        }
                        out.push(b);
                    } else {
                        out.push(b);
                    }
                }
                Ok(CosObject::LiteralString(out))
            }
            Some(b'<') => {
                self.pos += 1;
                let start = self.pos;
                while let Some(b) = self.next_byte() {
                    if b == b'>' {
                        break;
                    }
                }
                Ok(CosObject::HexString(
                    self.data[start..self.pos.saturating_sub(1)].to_vec(),
                ))
            }
            _ => {
                let tok = self.read_token();
                match tok.as_str() {
                    "null" => Ok(CosObject::Null),
                    "true" => Ok(CosObject::Bool(true)),
                    "false" => Ok(CosObject::Bool(false)),
                    _ => {
                        if let Ok(n) = tok.parse::<i64>() {
                            // Lookahead for indirect reference `N G R`
                            let saved = self.pos;
                            let t2 = self.read_token();
                            let t3 = self.read_token();
                            if t3 == "R" {
                                if let Ok(gen_num) = t2.parse::<u16>() {
                                    return Ok(CosObject::Reference(ObjRef {
                                        obj_num: n as u32,
                                        gen_num,
                                    }));
                                }
                            }
                            self.pos = saved;
                            Ok(CosObject::Integer(n))
                        } else if let Ok(f) = tok.parse::<f64>() {
                            Ok(CosObject::Real(f))
                        } else {
                            Err(PdfError::Malformed(format!("unexpected COS token '{tok}'")))
                        }
                    }
                }
            }
        }
    }
}
