// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Unified Format Registry & Content-First Signature Detection (`gear-formats` 1.0, §1, §2).
//!
//! NEVER determines source format solely from editor kind or file extension!
//! Guarantees ODS is never misidentified as XLSX even if renamed.

use std::path::Path;

use crate::legacy::{OleLegacyKind, inspect_ole_cfb_header};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SourceFormat {
    // OOXML Word
    Docx,
    Docm,
    Dotx,
    Dotm,
    // OOXML Excel
    Xlsx,
    Xlsm,
    Xltx,
    Xltm,
    // OOXML PowerPoint
    Pptx,
    Pptm,
    Ppsx,
    Ppsm,
    Potx,
    Potm,
    // PDF & Fixed-Layout
    Pdf,
    Xps,
    // OpenDocument (GearODF 2.0)
    Ods,
    Ots,
    Odt,
    Ott,
    Odp,
    Otp,
    // Legacy Office & Text
    Doc,
    Xls,
    Ppt,
    Rtf,
    Csv,
    Tsv,
    Html,
    Txt,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentDomain {
    Writer,
    Spreadsheet,
    Presentation,
    Pdf,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeBackend {
    GearWriter,
    GearSpreadsheet,
    GearOdf,
    GearPresentation,
    GearPdf,
    GearLegacyImport,
    LegacyFallback,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtectionState {
    None,
    EncryptedOoxml,
    EncryptedPdf,
    EncryptedOdf,
    EncryptedOle,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormatCapability {
    pub format: SourceFormat,
    pub domain: DocumentDomain,
    pub preferred_backend: RuntimeBackend,
    pub native_read: bool,
    pub native_render: bool,
    pub native_edit: bool,
    pub native_save: bool,
    pub import_supported: bool,
    pub export_supported: bool,
    pub is_template: bool,
    pub has_macro_container: bool,
    pub unsupported_notes: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormatDetectionResult {
    pub format: SourceFormat,
    pub domain: DocumentDomain,
    pub backend: RuntimeBackend,
    pub protection: ProtectionState,
    pub detected_by_signature: bool,
    pub capability: FormatCapability,
}

impl SourceFormat {
    pub fn extension(&self) -> &'static str {
        match self {
            Self::Docx => "docx",
            Self::Docm => "docm",
            Self::Dotx => "dotx",
            Self::Dotm => "dotm",
            Self::Xlsx => "xlsx",
            Self::Xlsm => "xlsm",
            Self::Xltx => "xltx",
            Self::Xltm => "xltm",
            Self::Pptx => "pptx",
            Self::Pptm => "pptm",
            Self::Ppsx => "ppsx",
            Self::Ppsm => "ppsm",
            Self::Potx => "potx",
            Self::Potm => "potm",
            Self::Pdf => "pdf",
            Self::Xps => "xps",
            Self::Ods => "ods",
            Self::Ots => "ots",
            Self::Odt => "odt",
            Self::Ott => "ott",
            Self::Odp => "odp",
            Self::Otp => "otp",
            Self::Doc => "doc",
            Self::Xls => "xls",
            Self::Ppt => "ppt",
            Self::Rtf => "rtf",
            Self::Csv => "csv",
            Self::Tsv => "tsv",
            Self::Html => "html",
            Self::Txt => "txt",
            Self::Unknown => "",
        }
    }

    pub fn is_template(&self) -> bool {
        matches!(
            self,
            Self::Dotx
                | Self::Dotm
                | Self::Xltx
                | Self::Xltm
                | Self::Potx
                | Self::Potm
                | Self::Ots
                | Self::Ott
                | Self::Otp
        )
    }
}

pub fn format_capability(format: SourceFormat) -> FormatCapability {
    use DocumentDomain::*;
    use RuntimeBackend::*;
    match format {
        SourceFormat::Docx | SourceFormat::Docm | SourceFormat::Dotx | SourceFormat::Dotm => {
            FormatCapability {
                format,
                domain: Writer,
                preferred_backend: GearWriter,
                native_read: true,
                native_render: true,
                native_edit: true,
                native_save: !format.is_template(),
                import_supported: true,
                export_supported: true,
                is_template: format.is_template(),
                has_macro_container: matches!(format, SourceFormat::Docm | SourceFormat::Dotm),
                unsupported_notes: "Complex DrawingML/SmartArt/Track Changes fall back safely to legacy Word engine",
            }
        }
        SourceFormat::Xlsx | SourceFormat::Xlsm | SourceFormat::Xltx | SourceFormat::Xltm => {
            FormatCapability {
                format,
                domain: Spreadsheet,
                preferred_backend: GearSpreadsheet,
                native_read: true,
                native_render: true,
                native_edit: true,
                native_save: !format.is_template(),
                import_supported: true,
                export_supported: true,
                is_template: format.is_template(),
                has_macro_container: matches!(format, SourceFormat::Xlsm | SourceFormat::Xltm),
                unsupported_notes: "PivotTables/Charts/VBA payloads preserved losslessly; VBA not auto-executed",
            }
        }
        SourceFormat::Pptx
        | SourceFormat::Pptm
        | SourceFormat::Ppsx
        | SourceFormat::Ppsm
        | SourceFormat::Potx
        | SourceFormat::Potm => FormatCapability {
            format,
            domain: Presentation,
            preferred_backend: GearPresentation,
            native_read: true,
            native_render: false,
            native_edit: true,
            native_save: !format.is_template(),
            import_supported: true,
            export_supported: false,
            is_template: format.is_template(),
            has_macro_container: matches!(
                format,
                SourceFormat::Pptm | SourceFormat::Ppsm | SourceFormat::Potm
            ),
            unsupported_notes: "Visual slide rendering remains on legacy renderer until GearPresentation GPU adapter",
        },
        SourceFormat::Pdf => FormatCapability {
            format,
            domain: Pdf,
            preferred_backend: GearPdf,
            native_read: true,
            native_render: false,
            native_edit: true,
            native_save: true,
            import_supported: true,
            export_supported: true,
            is_template: false,
            has_macro_container: false,
            unsupported_notes: "PDF 1.5+ XRef streams, encrypted PDFs, and GPU rendering fall back to legacy ibis-pdf",
        },
        SourceFormat::Xps => FormatCapability {
            format,
            domain: Pdf,
            preferred_backend: GearLegacyImport,
            native_read: true,
            native_render: false,
            native_edit: false,
            native_save: false,
            import_supported: true,
            export_supported: false,
            is_template: false,
            has_macro_container: false,
            unsupported_notes: "GearFormats 2.0 progressive OpenXPS/XPS reader; visual rendering falls back to ibis-xps",
        },
        SourceFormat::Ods | SourceFormat::Ots => FormatCapability {
            format,
            domain: Spreadsheet,
            preferred_backend: GearOdf,
            native_read: true,
            native_render: true,
            native_edit: true,
            native_save: format == SourceFormat::Ods,
            import_supported: true,
            export_supported: true,
            is_template: format == SourceFormat::Ots,
            has_macro_container: false,
            unsupported_notes: "Native ODS/OTS streaming + lossless transactional save; NEVER converted to XLSX implicitly",
        },
        SourceFormat::Odt | SourceFormat::Ott => FormatCapability {
            format,
            domain: Writer,
            preferred_backend: GearOdf,
            native_read: true,
            native_render: false,
            native_edit: true,
            native_save: format == SourceFormat::Odt,
            import_supported: true,
            export_supported: false,
            is_template: format == SourceFormat::Ott,
            has_macro_container: false,
            unsupported_notes: "GearODF 2.1 native ODT reader + transactional ODT saver; visual rendering falls back safely without forcing DOCX",
        },
        SourceFormat::Odp | SourceFormat::Otp => FormatCapability {
            format,
            domain: Presentation,
            preferred_backend: GearOdf,
            native_read: true,
            native_render: false,
            native_edit: true,
            native_save: format == SourceFormat::Odp,
            import_supported: true,
            export_supported: false,
            is_template: format == SourceFormat::Otp,
            has_macro_container: false,
            unsupported_notes: "GearODF 2.1 native ODP reader + transactional ODP saver; visual rendering falls back safely without forcing PPTX",
        },
        SourceFormat::Doc | SourceFormat::Xls | SourceFormat::Ppt => FormatCapability {
            format,
            domain: match format {
                SourceFormat::Doc => Writer,
                SourceFormat::Xls => Spreadsheet,
                _ => Presentation,
            },
            preferred_backend: LegacyFallback,
            native_read: false,
            native_render: false,
            native_edit: false,
            native_save: false,
            import_supported: true,
            export_supported: false,
            is_template: false,
            has_macro_container: true,
            unsupported_notes: "OLE/CFB legacy binary format: import-only (binary writer not implemented; requires explicit Save As to modern format)",
        },
        SourceFormat::Rtf | SourceFormat::Html | SourceFormat::Txt => FormatCapability {
            format,
            domain: Writer,
            preferred_backend: GearLegacyImport,
            native_read: true,
            native_render: false,
            native_edit: false,
            native_save: format == SourceFormat::Txt,
            import_supported: true,
            export_supported: true,
            is_template: false,
            has_macro_container: false,
            unsupported_notes: "Independent bounded reader; external HTML resources/scripts are never fetched or executed",
        },
        SourceFormat::Csv | SourceFormat::Tsv => FormatCapability {
            format,
            domain: Spreadsheet,
            preferred_backend: GearLegacyImport,
            native_read: true,
            native_render: true,
            native_edit: true,
            native_save: true,
            import_supported: true,
            export_supported: true,
            is_template: false,
            has_macro_container: false,
            unsupported_notes: "Single-sheet delimited text; formulas/styles/multiple sheets are not representable in CSV/TSV",
        },
        SourceFormat::Unknown => FormatCapability {
            format,
            domain: Unknown,
            preferred_backend: LegacyFallback,
            native_read: false,
            native_render: false,
            native_edit: false,
            native_save: false,
            import_supported: false,
            export_supported: false,
            is_template: false,
            has_macro_container: false,
            unsupported_notes: "Unrecognized file format",
        },
    }
}

/// Content-first format detection from a file on disk (§1).
pub fn detect_format_from_file(path: &Path) -> std::io::Result<FormatDetectionResult> {
    // Read up to 64 KiB header/prefix for fast signature & ZIP/OLE probing (bounded memory).
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut buf = vec![0u8; 65_536];
    let n = f.read(&mut buf)?;
    buf.truncate(n);

    // If ZIP container, also inspect central directory / mimetype via gear-ooxml PackageReader
    // so large ZIPs whose mimetype or [Content_Types].xml is past 64 KiB are still accurately identified!
    if buf.starts_with(b"PK\x03\x04") {
        if let Ok(pkg) = gear_ooxml::PackageReader::open(path) {
            if let Some(res) = detect_zip_package(&pkg, path) {
                return Ok(res);
            }
        }
    }

    Ok(detect_format_from_bytes(&buf, Some(path)))
}

fn detect_zip_package(
    pkg: &gear_ooxml::PackageReader,
    path: &Path,
) -> Option<FormatDetectionResult> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    // 1. Check OpenDocument `mimetype` FIRST — guarantees ODS/ODT/ODP are NEVER confused with OOXML!
    if pkg.entry("mimetype").is_some() {
        if let Ok(bytes) = pkg.read_part_bytes("mimetype") {
            let mt = String::from_utf8_lossy(&bytes).trim().to_string();
            let fmt = match mt.as_str() {
                gear_odf::MIMETYPE_ODS => Some(SourceFormat::Ods),
                gear_odf::MIMETYPE_OTS => Some(SourceFormat::Ots),
                gear_odf::MIMETYPE_ODT => Some(SourceFormat::Odt),
                gear_odf::MIMETYPE_OTT => Some(SourceFormat::Ott),
                gear_odf::MIMETYPE_ODP => Some(SourceFormat::Odp),
                gear_odf::MIMETYPE_OTP => Some(SourceFormat::Otp),
                _ => None,
            };
            if let Some(format) = fmt {
                let encrypted = pkg
                    .read_part_bytes("META-INF/manifest.xml")
                    .ok()
                    .is_some_and(|m| m.windows(15).any(|w| w == b"encryption-data"));
                return Some(build_result(
                    format,
                    if encrypted {
                        ProtectionState::EncryptedOdf
                    } else {
                        ProtectionState::None
                    },
                    true,
                ));
            }
        }
    }

    // 2. OOXML Package detection via actual parts + macro payload (`vbaProject.bin`).
    let has_word = pkg.entry("word/document.xml").is_some();
    let has_excel = pkg.entry("xl/workbook.xml").is_some();
    let has_ppt = pkg.entry("ppt/presentation.xml").is_some();
    let has_vba = pkg.entry("word/vbaProject.bin").is_some()
        || pkg.entry("xl/vbaProject.bin").is_some()
        || pkg.entry("ppt/vbaProject.bin").is_some();

    let fmt = if has_word {
        match (ext.as_str(), has_vba) {
            ("dotm", _) => SourceFormat::Dotm,
            ("dotx", false) => SourceFormat::Dotx,
            (_, true) | ("docm", _) => SourceFormat::Docm,
            _ => SourceFormat::Docx,
        }
    } else if has_excel {
        match (ext.as_str(), has_vba) {
            ("xltm", _) => SourceFormat::Xltm,
            ("xltx", false) => SourceFormat::Xltx,
            (_, true) | ("xlsm", _) => SourceFormat::Xlsm,
            _ => SourceFormat::Xlsx,
        }
    } else if has_ppt {
        match (ext.as_str(), has_vba) {
            ("potm", _) => SourceFormat::Potm,
            ("potx", false) => SourceFormat::Potx,
            ("ppsm", _) => SourceFormat::Ppsm,
            ("ppsx", false) => SourceFormat::Ppsx,
            (_, true) | ("pptm", _) => SourceFormat::Pptm,
            _ => SourceFormat::Pptx,
        }
    } else {
        return None;
    };

    Some(build_result(fmt, ProtectionState::None, true))
}

/// Content-first signature detection from a byte prefix (§1).
pub fn detect_format_from_bytes(bytes: &[u8], path_hint: Option<&Path>) -> FormatDetectionResult {
    let ext = path_hint
        .and_then(|p| p.extension())
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    // 1. PDF (`%PDF-`)
    if bytes.starts_with(b"%PDF-") || bytes.windows(5).take(1024).any(|w| w == b"%PDF-") {
        let encrypted = bytes.windows(8).any(|w| w == b"/Encrypt");
        return build_result(
            SourceFormat::Pdf,
            if encrypted {
                ProtectionState::EncryptedPdf
            } else {
                ProtectionState::None
            },
            true,
        );
    }

    // 2. OLE / CFB Compound Binary (`D0 CF 11 E0 A1 B1 1A E1`)
    if let Some(ole) = inspect_ole_cfb_header(bytes) {
        if ole.has_encrypted_package {
            let fmt = match ext.as_str() {
                "xlsx" | "xlsm" => SourceFormat::Xlsx,
                "pptx" | "pptm" => SourceFormat::Pptx,
                _ => SourceFormat::Docx,
            };
            return build_result(fmt, ProtectionState::EncryptedOoxml, true);
        }
        let fmt = match ole.detected_kind {
            OleLegacyKind::WordDoc => SourceFormat::Doc,
            OleLegacyKind::ExcelXls => SourceFormat::Xls,
            OleLegacyKind::PowerPointPpt => SourceFormat::Ppt,
            OleLegacyKind::Unknown => match ext.as_str() {
                "doc" => SourceFormat::Doc,
                "xls" => SourceFormat::Xls,
                "ppt" => SourceFormat::Ppt,
                _ => SourceFormat::Unknown,
            },
        };
        return build_result(fmt, ProtectionState::None, true);
    }

    // 3. ZIP-based ODF/OOXML prefix check (when called without file path)
    if bytes.starts_with(b"PK\x03\x04") {
        if bytes.windows(gear_odf::MIMETYPE_ODS.len()).any(|w| w == gear_odf::MIMETYPE_ODS.as_bytes()) {
            return build_result(SourceFormat::Ods, ProtectionState::None, true);
        }
        if bytes.windows(gear_odf::MIMETYPE_OTS.len()).any(|w| w == gear_odf::MIMETYPE_OTS.as_bytes()) {
            return build_result(SourceFormat::Ots, ProtectionState::None, true);
        }
        if bytes.windows(gear_odf::MIMETYPE_ODT.len()).any(|w| w == gear_odf::MIMETYPE_ODT.as_bytes()) {
            return build_result(SourceFormat::Odt, ProtectionState::None, true);
        }
        if bytes.windows(gear_odf::MIMETYPE_ODP.len()).any(|w| w == gear_odf::MIMETYPE_ODP.as_bytes()) {
            return build_result(SourceFormat::Odp, ProtectionState::None, true);
        }
        if bytes.windows(17).any(|w| w == b"word/document.xml") {
            return build_result(SourceFormat::Docx, ProtectionState::None, true);
        }
        if bytes.windows(15).any(|w| w == b"xl/workbook.xml") {
            return build_result(SourceFormat::Xlsx, ProtectionState::None, true);
        }
        if bytes.windows(20).any(|w| w == b"ppt/presentation.xml") {
            return build_result(SourceFormat::Pptx, ProtectionState::None, true);
        }
    }

    // 4. RTF (`{\rtf`)
    let trimmed = bytes.iter().position(|b| !b.is_ascii_whitespace()).map(|i| &bytes[i..]).unwrap_or(bytes);
    if trimmed.starts_with(b"{\\rtf") {
        return build_result(SourceFormat::Rtf, ProtectionState::None, true);
    }

    // 5. HTML (`<!doctype html` / `<html`)
    let prefix_lower = String::from_utf8_lossy(&trimmed[..trimmed.len().min(64)]).to_ascii_lowercase();
    if prefix_lower.starts_with("<!doctype html") || prefix_lower.starts_with("<html") {
        return build_result(SourceFormat::Html, ProtectionState::None, true);
    }

    // 6. Extension-assisted text formats (CSV / TSV / TXT)
    let fallback = match ext.as_str() {
        "csv" => SourceFormat::Csv,
        "tsv" => SourceFormat::Tsv,
        "txt" | "md" | "log" => SourceFormat::Txt,
        "htm" | "html" => SourceFormat::Html,
        "rtf" => SourceFormat::Rtf,
        "ods" => SourceFormat::Ods,
        "ots" => SourceFormat::Ots,
        "odt" => SourceFormat::Odt,
        "ott" => SourceFormat::Ott,
        "odp" => SourceFormat::Odp,
        "otp" => SourceFormat::Otp,
        "docx" => SourceFormat::Docx,
        "docm" => SourceFormat::Docm,
        "xlsx" => SourceFormat::Xlsx,
        "xlsm" => SourceFormat::Xlsm,
        "pptx" => SourceFormat::Pptx,
        "pptm" => SourceFormat::Pptm,
        "pdf" => SourceFormat::Pdf,
        "xps" | "oxps" => SourceFormat::Xps,
        _ => SourceFormat::Unknown,
    };
    build_result(fallback, ProtectionState::None, false)
}

fn build_result(
    format: SourceFormat,
    protection: ProtectionState,
    detected_by_signature: bool,
) -> FormatDetectionResult {
    let capability = format_capability(format);
    FormatDetectionResult {
        format,
        domain: capability.domain,
        backend: capability.preferred_backend,
        protection,
        detected_by_signature,
        capability,
    }
}
