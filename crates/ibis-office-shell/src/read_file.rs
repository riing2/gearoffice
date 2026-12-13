// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! Reading a file for editing (on a thread of its own), with its password if it has one.

use crate::timing;

/// A file read for editing: its model, and what saving it needs.
#[cfg(not(target_family = "wasm"))]
pub struct Loaded {
    pub presentation: ibis_doc_model::Presentation,
    pub source: std::sync::Arc<ibis_formats::Source>,
    /// The password a protected file was opened with: saving protects it again.
    pub password: Option<String>,
    pub jtd_original: Option<Vec<u8>>,
    pub jtd_gallery: bool,
    pub(crate) csv_stream: Option<std::sync::mpsc::Receiver<ibis_formats::CsvProgressiveChunk>>,
    /// GearSpreadsheet 1.0: authoritative file-backed workbook engine attached when opening
    /// eligible `.xlsx`/`.xlsm` workbooks (zero eager `std::fs::read` when `native_backend_active`).
    pub lazy_workbook: Option<std::sync::Arc<ibis_formats::LazyWorkbookStore>>,
    /// Authoritative native session carrying `workbook_id`, `GearWorkbook`, `GearCalcEngine`,
    /// and per-sheet UI projection tracking (prevents destructive save on unprojected sheets!).
    pub native_session: Option<std::sync::Arc<crate::native_sheet::NativeWorkbookSession>>,
    /// True when this workbook was opened directly via the native `GearSpreadsheet` path
    /// (bypassing legacy `std::fs::read` + full `Presentation` deserialization).
    pub native_backend_active: bool,
}

/// What `read_file` says when the file is protected and needs its password.
pub const NEEDS_PASSWORD: &str = "\u{1}needs-password";
/// What it says when the password given is not the file's.
pub const WRONG_PASSWORD: &str = "\u{1}wrong-password";

/// The file at `path`, read and parsed. Its pictures and fonts start
/// decoding on other threads (`preload`).
#[cfg(not(target_family = "wasm"))]
pub fn read_file(path: &std::path::Path) -> Result<Loaded, String> {
    read_file_with(path, None)
}

/// As `read_file`; `password` opens a protected file (パスワードを使用して暗号化).
#[cfg(not(target_family = "wasm"))]
pub fn read_file_with(path: &std::path::Path, password: Option<&str>) -> Result<Loaded, String> {
    catch_read_panic(path, || read_file_unguarded(path, password))
}

/// Run `read` for the file at `path`. One file's reader going wrong must close that file only: every window shares this
/// process, so a panic here would take the other open documents with it (review 0.8.5, C1). The panic is caught and becomes
/// this file's open error. (No `panic = "abort"` is set anywhere in the workspace, so the unwind reaches this frame.)
#[cfg(not(target_family = "wasm"))]
pub fn catch_read_panic<T>(path: &std::path::Path, read: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).unwrap_or_else(|payload| {
        let what = payload.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| payload.downcast_ref::<String>().cloned()).unwrap_or_default();
        log::error!("{}: the reader panicked: {what}", path.display());
        note_open_failed(path);
        Err(crate::i18n::text("file.read-crashed").to_string())
    })
}

#[cfg(not(target_family = "wasm"))]
fn read_file_unguarded(path: &std::path::Path, password: Option<&str>) -> Result<Loaded, String> {
    timing::mark_read_start();
    let read_t0 = crate::clock::Instant::now();
    ibis_formats::progress::clear_stage_detail();
    // GearSpreadsheet 1.0 Production Vertical Slice: capability-gated native open BEFORE any
    // eager `std::fs::read(path)`! Handles both native `.xlsx`/`.xlsm` and large `.ods` files
    // via zero-DOM streaming conversion. Falls through cleanly to legacy path if unsupported.
    if password.is_none() {
        if let Some(native_res) = crate::native_sheet::try_open_native_xlsx(path) {
            return native_res;
        }
        if let Some(ods_res) = crate::native_sheet::try_open_native_ods(path) {
            return ods_res;
        }
        // GearWriter Formats 1.0 + GearTypography 1.0 production read-only inspection hook
        // for DOCX/DOCM/DOTX/DOTM (preserves legacy Word editor rendering & pagination untouched).
        let _native_word_inspection = crate::native_writer::inspect_word_document_native(path);
    }
    let lazy_workbook = progressive_structure_preview(path);
    let mut data = std::fs::read(path).map_err(|e| e.to_string())?;
    #[cfg(feature = "legacy-jtd")]
    if path.extension().and_then(|e| e.to_str()).is_some_and(ibis_jtd::is_extension) || ibis_jtd::is_jtd(&data) {
        let (presentation, jtd_gallery) = crate::jtd_preview::read(&data)?;
        let blank = ibis_formats::blank_file(ibis_formats::Kind::Document).map_err(|e| e.to_string())?;
        let source = ibis_formats::open(blank).map_err(|e| e.to_string())?.source;
        crate::render::preload::Preload::start_for_next(&presentation);
        return Ok(Loaded { presentation, source: std::sync::Arc::new(source), password: None, csv_stream: None, jtd_original: Some(data), jtd_gallery, lazy_workbook: None, native_session: None, native_backend_active: false });
    }
    if crate::fixed_layout::is_fixed_layout(path.extension().and_then(|e| e.to_str()), &data) {
        let opened = crate::fixed_layout::open_fixed_layout_with_password(data.into(), password)?;
        return Ok(Loaded {
            presentation: opened.presentation,
            source: std::sync::Arc::new(opened.source),
            password: password.map(str::to_string),
            csv_stream: None,
            jtd_original: None,
            jtd_gallery: false,
            lazy_workbook: None,
            native_session: None,
            native_backend_active: false,
        });
    }
    let read_fs_ms = read_t0.elapsed().as_secs_f64() * 1000.0;
    timing::mark("read");
    let mut used = None;
    if ibis_formats::is_encrypted(&data) {
        let Some(password) = password else { return Err(NEEDS_PASSWORD.to_string()) };
        data = ibis_formats::decrypt(&data, password).map_err(|e| if e == ibis_formats::DecryptError::WrongPassword { WRONG_PASSWORD.to_string() } else { e.to_string() })?;
        used = Some(password.to_string());
    }
    let open_t0 = crate::clock::Instant::now();
    // An old binary file (.xls, .ppt, .doc): read by its content, not by its extension.
    let is_legacy_binary = ibis_formats::is_legacy_binary(&data);
    let external_document_format = ibis_formats::docx_convert::DocxConvertFormat::from_path(path);
    // A DPC E/F or RECEIPTC file is a plain text file by its name (EF....txt): taken by what is in it, a sheet, not the text of a document.
    let external_document_format = external_document_format.filter(|f| *f != ibis_formats::docx_convert::DocxConvertFormat::Txt || !(ibis_formats::dpc::is_dpc_ef(&data) || ibis_formats::uke::is_uke(&data)));
    let open_result = if let Some(law_md) = ibis_formats::lawtext::path_input_to_markdown(path, &data).map_err(|e| {
        note_open_failed(path);
        e.to_string()
    })? {
        ibis_formats::markdown::open_markdown_with_base_dir(law_md.into_bytes(), path.parent()).map(|opened| (opened, None))
    } else if let Some(dicom_md) = ibis_formats::dicom::input_to_markdown(&data).map_err(|e| {
        note_open_failed(path);
        e.to_string()
    })? {
        ibis_formats::markdown::open_markdown_with_base_dir(dicom_md.into_bytes(), path.parent()).map(|opened| (opened, None))
    } else if let Some(fhir_md) = ibis_formats::fhir::input_to_markdown(&data).map_err(|e| {
        note_open_failed(path);
        e.to_string()
    })? {
        ibis_formats::markdown::open_markdown_with_base_dir(fhir_md.into_bytes(), path.parent()).map(|opened| (opened, None))
    } else if external_document_format == Some(ibis_formats::docx_convert::DocxConvertFormat::Markdown) {
        ibis_formats::markdown::open_markdown_with_base_dir(data, path.parent()).map(|opened| (opened, None))
    } else if let Some(format) = external_document_format {
        (if format == ibis_formats::docx_convert::DocxConvertFormat::Odt { ibis_odf::import_odt(&data) } else { ibis_formats::docx_convert::import_docx_format(&data, format) }).map(|opened| (opened, None))
    } else {
        // The volatile cells calculated again on open (CELL("filename") among them) need the file's path.
        ibis_calc::eval::convert::with_opening_file(Some(path.to_string_lossy().into_owned()), || ibis_odf::open_progressive_with(data, 100_000, crate::settings_dialog::csv_font().as_ref()))
    };
    let (opened, csv_stream) = open_result.map_err(|e| {
        note_open_failed(path);
        e.to_string()
    })?;
    for (_, driver) in crate::format::drivers() {
        driver.note_opened(path);
    }
    let mut opened = opened;
    opened.presentation.opened_from_legacy = is_legacy_binary;
    let open_ms = open_t0.elapsed().as_secs_f64() * 1000.0;
    timing::mark("parsed");
    let total_file_ms = read_t0.elapsed().as_secs_f64() * 1000.0;
    eprintln!("GearOffice timing: read_file total: {total_file_ms:.1} ms (fs::read: {read_fs_ms:.1} ms, open: {open_ms:.1} ms)");
    crate::render::preload::Preload::start_for_next(&opened.presentation);
    Ok(Loaded { presentation: opened.presentation, source: std::sync::Arc::new(opened.source), password: used, csv_stream, jtd_original: None, jtd_gallery: false, lazy_workbook, native_session: None, native_backend_active: false })
}

/// Files at least this large get a GearEngine 2.0 Stage 1/2 structure read before the full read.
#[cfg(not(target_family = "wasm"))]
const PROGRESSIVE_PREVIEW_MIN_BYTES: u64 = 8 * 1024 * 1024;

/// GearEngine 2.0 / GearSheet 2.2 Stage 1 + Stage 2: for a large OOXML file, read only its ZIP
/// central directory and structural parts (random access, typically < 128 KiB even for 100 MB+)
/// so the loading box reports real facts while opening. For eligible `.xlsx`/`.xlsm` workbooks,
/// also attaches a file-backed [`ibis_formats::LazyWorkbookStore`] handle and logs why legacy
/// `Presentation` fallback is still invoked until `SlideEditor` consumes `LazyWorkbookStore` directly.
#[cfg(not(target_family = "wasm"))]
fn progressive_structure_preview(path: &std::path::Path) -> Option<std::sync::Arc<ibis_formats::LazyWorkbookStore>> {
    let Ok(meta) = std::fs::metadata(path) else { return None };
    if meta.len() < PROGRESSIVE_PREVIEW_MIN_BYTES {
        return None;
    }
    let structure = match ibis_formats::load_structure_fast(path) {
        Ok(s) => s,
        Err(e) => {
            log::debug!("{}: structure preview skipped: {e}", path.display());
            return None;
        }
    };
    let id = &structure.identification;
    if id.is_zip_bomb_suspect {
        log::warn!(
            "{}: archive declares {} bytes uncompressed from {} compressed; the reader's own limits apply",
            path.display(),
            id.total_uncompressed_bytes,
            id.total_compressed_bytes
        );
    }
    if let Some(detail) = describe_structure(&structure) {
        ibis_formats::progress::set_stage_detail(detail);
    }
    eprintln!(
        "GearOffice timing: structure preview {:.1} ms ({} B read of {} B, {} entries)",
        structure.elapsed_ms, structure.bytes_read_from_disk, id.file_size_bytes, id.entry_count
    );
    if matches!(
        id.format,
        ibis_formats::IdentifiedFormat::Xlsx | ibis_formats::IdentifiedFormat::Xlsm
    ) {
        match ibis_formats::LazyWorkbookStore::open(path, 256 * 1024 * 1024) {
            Ok(store) => {
                log::info!(
                    "GearSheet 2.2: attached FileBackedPackage/LazyWorkbookStore ({} sheets) for {}; legacy Presentation model fallback active for full GPUI grid compatibility",
                    store.sheet_count(),
                    path.display()
                );
                return Some(std::sync::Arc::new(store));
            }
            Err(e) => {
                log::debug!("{}: LazyWorkbookStore attach skipped: {e}", path.display());
            }
        }
    }
    None
}

/// The loading box's detail line for `structure` (format, count of sheets/slides/pages, size).
#[cfg(not(target_family = "wasm"))]
fn describe_structure(structure: &ibis_formats::DocumentStructureSnapshot) -> Option<String> {
    use ibis_formats::IdentifiedFormat as F;
    let id = &structure.identification;
    let format = match id.format {
        F::Docx => "DOCX",
        F::Docm => "DOCM",
        F::Xlsx => "XLSX",
        F::Xlsm => "XLSM",
        F::Pptx => "PPTX",
        F::Pptm => "PPTM",
        _ => return None,
    };
    let size = format!("{:.1} MB", id.file_size_bytes as f64 / (1024.0 * 1024.0));
    let args = |count: &dyn std::fmt::Display| -> String {
        let key = match id.format {
            F::Xlsx | F::Xlsm => "_shell.loading-detail-sheets",
            F::Pptx | F::Pptm => "_shell.loading-detail-slides",
            _ => "_shell.loading-detail-pages",
        };
        crate::i18n::format(key, &[("format", &format), ("count", count), ("size", &size)])
    };
    match id.format {
        F::Xlsx | F::Xlsm if !structure.worksheets.is_empty() => Some(args(&structure.worksheets.len())),
        F::Pptx | F::Pptm if structure.slide_count.is_some() => Some(args(&structure.slide_count.unwrap_or(0))),
        F::Docx | F::Docm if structure.declared_page_count.is_some() => Some(args(&structure.declared_page_count.unwrap_or(0))),
        _ => Some(crate::i18n::format("_shell.loading-detail", &[("format", &format), ("size", &size)])),
    }
}

/// Tell every format that the file at `path` could not be parsed (in the order of their registration, as they were told
/// before the shell was a crate of its own: the workbook's, then the document's).
fn note_open_failed(path: &std::path::Path) {
    for (_, driver) in crate::format::drivers() {
        driver.note_open_failed(path);
    }
}

/// Let the queries of a workbook read the files their sources name (`Excel.Workbook(File.Contents(path))`): the model has no file reader of
/// its own, so it is given this one (the app's, which reads every format). Called once at start; the browser reads no files.
#[cfg(not(target_family = "wasm"))]
pub fn register_query_workbook_loader() {
    ibis_doc_model::query::set_workbook_loader(|path| read_file(std::path::Path::new(path)).map(|loaded| loaded.presentation));
}
