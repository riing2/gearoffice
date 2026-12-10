// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! GearOffice Compatibility Inspector Engine, Dependency-aware Save Guard, and
//! Package-level Round-Trip Preservation Auditor.
//!
//! 100% local, deterministic, grounded strictly in real OPC [`Package`] inspection,
//! live [`Presentation`] models, and `ibis_calc` function registry — zero AI dependency,
//! zero fabricated compatibility percentages.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use ibis_doc_model::{Block, CellValue, FlowRunKind, Presentation, ShapeKind};
use ibis_ooxml::Package;
use sha2::{Digest, Sha256};

use crate::Kind;
use crate::compat::{CapabilityReport, CompatibilityProfile, FeatureCategory, inspect_package};

/// Explicit 6-level support status for every inspected Office feature.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SupportLevel {
    FullySupported,
    PartiallySupported,
    ReadOnly,
    PreservedButNotEditable,
    Unsupported,
    NotVerified,
}

impl SupportLevel {
    pub fn label_en(self) -> &'static str {
        match self {
            Self::FullySupported => "FULLY SUPPORTED",
            Self::PartiallySupported => "PARTIALLY SUPPORTED",
            Self::ReadOnly => "READ ONLY",
            Self::PreservedButNotEditable => "PRESERVED BUT NOT EDITABLE",
            Self::Unsupported => "UNSUPPORTED",
            Self::NotVerified => "NOT VERIFIED",
        }
    }

    pub fn label_vi(self) -> &'static str {
        match self {
            Self::FullySupported => "Được hỗ trợ đầy đủ",
            Self::PartiallySupported => "Được hỗ trợ một phần",
            Self::ReadOnly => "Chỉ hiển thị",
            Self::PreservedButNotEditable => "Được bảo toàn nhưng chưa chỉnh sửa được",
            Self::Unsupported => "Có nguy cơ ảnh hưởng khi lưu",
            Self::NotVerified => "Chưa xác minh",
        }
    }
}

/// Risk severity of a compatibility finding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RiskLevel {
    None,
    Low,
    Medium,
    High,
    Critical,
}

impl RiskLevel {
    pub fn label_en(self) -> &'static str {
        match self {
            Self::None => "NONE",
            Self::Low => "LOW",
            Self::Medium => "MEDIUM",
            Self::High => "HIGH",
            Self::Critical => "CRITICAL",
        }
    }
}

/// One grounded compatibility finding produced by [`CompatibilityInspector`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompatibilityFinding {
    pub feature_id: String,
    pub feature_name: String,
    pub document_location: String,
    pub support_level: SupportLevel,
    pub preservation_status: String,
    pub risk_level: RiskLevel,
    pub description: String,
    pub recommended_action: String,
}

/// Complete local Compatibility Inspector report for an opened Office document.
#[derive(Clone, Debug)]
pub struct CompatibilityReport {
    pub document_kind: Kind,
    pub file_format: String,
    pub profile: CompatibilityProfile,
    pub total_parts: usize,
    pub missing_fonts: Vec<String>,
    pub capability_summary: CapabilityReport,
    pub findings: Vec<CompatibilityFinding>,
}

impl CompatibilityReport {
    pub fn count_by_level(&self, level: SupportLevel) -> usize {
        self.findings.iter().filter(|f| f.support_level == level).count()
    }

    pub fn highest_risk(&self) -> RiskLevel {
        self.findings
            .iter()
            .map(|f| f.risk_level)
            .max()
            .unwrap_or(RiskLevel::None)
    }

    pub fn has_notable_risk(&self) -> bool {
        self.highest_risk() >= RiskLevel::Medium
    }

    /// Exports structured Markdown report for user inspection or CI artifacts.
    pub fn to_markdown(&self) -> String {
        let mut out = String::new();
        out.push_str("# GearOffice Compatibility Inspector Report\n\n");
        out.push_str(&format!("- **Format**: `{}` ({:?})\n", self.file_format, self.document_kind));
        out.push_str(&format!("- **OOXML Profile**: `{:?}`\n", self.profile));
        out.push_str(&format!("- **OPC Parts**: `{}`\n", self.total_parts));
        out.push_str(&format!("- **Highest Risk**: `{}`\n", self.highest_risk().label_en()));
        if !self.missing_fonts.is_empty() {
            out.push_str(&format!("- **Missing Fonts (Render Fallback Only)**: {}\n", self.missing_fonts.join(", ")));
        }
        out.push_str("\n## Findings\n\n");
        if self.findings.is_empty() {
            out.push_str("No compatibility limitations or preservation warnings detected.\n");
        } else {
            out.push_str("| Feature ID | Feature | Location | Support Level | Risk | Preservation | Recommendation |\n");
            out.push_str("|---|---|---|---|---|---|---|\n");
            for f in &self.findings {
                out.push_str(&format!(
                    "| `{}` | {} | `{}` | {} | {} | {} | {} |\n",
                    f.feature_id,
                    f.feature_name,
                    f.document_location,
                    f.support_level.label_en(),
                    f.risk_level.label_en(),
                    f.preservation_status,
                    f.recommended_action
                ));
            }
        }
        out
    }
}

/// Pre-save classification returned by [`SaveGuardEngine::assess`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SaveGuardVerdict {
    /// Safe to save with no notable risk detected.
    Safe,
    /// Document contains non-editable parts that GearEngine preserves safely verbatim.
    PreservationRequired,
    /// Current edit or target format change may impact unsupported/sensitive components.
    Warning,
    /// Structural OPC integrity cannot be guaranteed — refusing to overwrite original file.
    Critical,
}

impl SaveGuardVerdict {
    pub fn label_en(self) -> &'static str {
        match self {
            Self::Safe => "SAFE",
            Self::PreservationRequired => "PRESERVATION REQUIRED",
            Self::Warning => "WARNING",
            Self::Critical => "CRITICAL",
        }
    }

    pub fn label_vi(self) -> &'static str {
        match self {
            Self::Safe => "An toàn",
            Self::PreservationRequired => "Bảo toàn thành phần gốc",
            Self::Warning => "Cảnh báo tương thích",
            Self::Critical => "Nghiêm trọng — Chặn ghi đè",
        }
    }
}

/// One dependency or format-conversion risk detected before saving.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveGuardNotice {
    pub code: String,
    pub severity: SaveGuardVerdict,
    pub affected_component: String,
    pub explanation: String,
    pub recommended_action: String,
}

/// Complete pre-save assessment returned by [`SaveGuardEngine::assess`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveGuardAssessment {
    pub verdict: SaveGuardVerdict,
    pub blocks_overwrite: bool,
    pub notices: Vec<SaveGuardNotice>,
}

/// Local Compatibility Inspector Engine (zero AI dependency).
pub struct CompatibilityInspector;

impl CompatibilityInspector {
    /// Inspects an opened OPC [`Package`] + live [`Presentation`] against optional installed OS fonts.
    pub fn inspect(
        pkg: &Package,
        pres: &Presentation,
        kind: Kind,
        installed_fonts: Option<&HashSet<String>>,
    ) -> CompatibilityReport {
        let cap = inspect_package(pkg);
        let mut findings = Vec::new();
        let file_format = detect_file_format(pkg, kind);
        let total_parts = pkg.names().count();

        // 1. Package-level capability & future-compatibility features
        if cap.is_strict_ooxml {
            findings.push(CompatibilityFinding {
                feature_id: "ooxml.strict".into(),
                feature_name: "ISO/IEC 29500 Strict OOXML".into(),
                document_location: "Package".into(),
                support_level: SupportLevel::PartiallySupported,
                preservation_status: "Original Strict namespaces preserved on untouched parts".into(),
                risk_level: RiskLevel::Low,
                description: "Document uses ISO/IEC 29500 Strict OOXML namespaces.".into(),
                recommended_action: "Verify layout after major structural edits; untouched parts stay verbatim.".into(),
            });
        }
        if cap.has_macros {
            findings.push(CompatibilityFinding {
                feature_id: "vba.project".into(),
                feature_name: "VBA Macro Project".into(),
                document_location: find_feature_part(&cap, FeatureCategory::VbaMacros),
                support_level: SupportLevel::PreservedButNotEditable,
                preservation_status: "vbaProject.bin & relationships preserved verbatim on macro-enabled save".into(),
                risk_level: RiskLevel::Medium,
                description: "Macro execution is disabled by default for security; binary VBA parts are preserved without modification.".into(),
                recommended_action: "Save in macro-enabled format (.docm/.xlsm/.pptm) to keep macros, or Save As macro-free format to strip cleanly.".into(),
            });
        }
        if cap.has_digital_signatures {
            findings.push(CompatibilityFinding {
                feature_id: "opc.digital_signature".into(),
                feature_name: "Digital Signature".into(),
                document_location: find_feature_part(&cap, FeatureCategory::DigitalSignature),
                support_level: SupportLevel::ReadOnly,
                preservation_status: "Preserved if untouched; invalidated if document is modified and saved".into(),
                risk_level: RiskLevel::High,
                description: "Document contains OPC XML digital signatures.".into(),
                recommended_action: "Use Save As to create an unsigned working copy before making edits.".into(),
            });
        }
        if cap.has_power_query_or_data_model {
            findings.push(CompatibilityFinding {
                feature_id: "xlsx.power_query_model".into(),
                feature_name: "Power Query / Power Pivot Data Model".into(),
                document_location: find_feature_part(&cap, FeatureCategory::PowerQueryOrDataModel),
                support_level: SupportLevel::PreservedButNotEditable,
                preservation_status: "DataMashup & xl/model parts preserved verbatim".into(),
                risk_level: RiskLevel::Medium,
                description: "Power Query refresh and DAX model evaluation are not executed locally; raw parts are preserved.".into(),
                recommended_action: "Avoid deleting tables or worksheets referenced by Power Query.".into(),
            });
        }
        if cap.has_external_links {
            findings.push(CompatibilityFinding {
                feature_id: "opc.external_links".into(),
                feature_name: "External Links".into(),
                document_location: find_feature_part(&cap, FeatureCategory::ExternalLink),
                support_level: SupportLevel::PreservedButNotEditable,
                preservation_status: "External relationships and cached values preserved without network fetch".into(),
                risk_level: RiskLevel::Low,
                description: "Document references external files or URLs.".into(),
                recommended_action: "External link targets are preserved verbatim.".into(),
            });
        }
        if cap.has_alternate_content {
            findings.push(CompatibilityFinding {
                feature_id: "ooxml.alternate_content".into(),
                feature_name: "Markup Compatibility (mc:AlternateContent)".into(),
                document_location: find_feature_part(&cap, FeatureCategory::MarkupCompatibility),
                support_level: SupportLevel::PartiallySupported,
                preservation_status: "Original mc:Choice & mc:Fallback preserved in XML tree".into(),
                risk_level: RiskLevel::Low,
                description: "Document uses forward-compatible mc:AlternateContent fallbacks.".into(),
                recommended_action: "Untouched elements preserve both Choice and Fallback branches.".into(),
            });
        }
        for feat in &cap.features {
            match feat.category {
                FeatureCategory::SmartArt => findings.push(CompatibilityFinding {
                    feature_id: "ooxml.smartart".into(),
                    feature_name: "SmartArt Diagram".into(),
                    document_location: feat.part.clone(),
                    support_level: SupportLevel::PreservedButNotEditable,
                    preservation_status: "Diagram XML & drawing parts preserved verbatim".into(),
                    risk_level: RiskLevel::Low,
                    description: "SmartArt diagram parts are preserved without destructive flattening.".into(),
                    recommended_action: "Keep diagram intact or edit surrounding text safely.".into(),
                }),
                FeatureCategory::ActiveXControl => findings.push(CompatibilityFinding {
                    feature_id: "ooxml.activex".into(),
                    feature_name: "ActiveX Control".into(),
                    document_location: feat.part.clone(),
                    support_level: SupportLevel::PreservedButNotEditable,
                    preservation_status: "ActiveX binary/XML preserved; execution disabled".into(),
                    risk_level: RiskLevel::Medium,
                    description: "ActiveX controls are not executed for security and are preserved verbatim.".into(),
                    recommended_action: "Save in original OOXML container to preserve control metadata.".into(),
                }),
                FeatureCategory::EmbeddedObject => findings.push(CompatibilityFinding {
                    feature_id: "ooxml.embedded_object".into(),
                    feature_name: "Embedded OLE Object".into(),
                    document_location: feat.part.clone(),
                    support_level: SupportLevel::PreservedButNotEditable,
                    preservation_status: "Original binary payload & relationships preserved verbatim".into(),
                    risk_level: RiskLevel::Low,
                    description: format!("Embedded binary object `{}` preserved untouched.", feat.part),
                    recommended_action: "No action needed; untouched embeddings keep exact original hash.".into(),
                }),
                FeatureCategory::CustomXml | FeatureCategory::UnknownPart => findings.push(CompatibilityFinding {
                    feature_id: "ooxml.unknown_or_custom_part".into(),
                    feature_name: if feat.category == FeatureCategory::CustomXml {
                        "Custom XML Part".into()
                    } else {
                        "Unknown / Future OOXML Part".into()
                    },
                    document_location: feat.part.clone(),
                    support_level: SupportLevel::PreservedButNotEditable,
                    preservation_status: "Preserved verbatim in OPC package".into(),
                    risk_level: RiskLevel::None,
                    description: feat.detail.clone(),
                    recommended_action: "Preserved automatically on save.".into(),
                }),
                FeatureCategory::FutureFormula => findings.push(CompatibilityFinding {
                    feature_id: format!("xlsx.formula.{}", feat.detail),
                    feature_name: format!("Unsupported Formula Function ({})", feat.detail),
                    document_location: feat.part.clone(),
                    support_level: SupportLevel::PreservedButNotEditable,
                    preservation_status: "Original formula syntax & cached value preserved".into(),
                    risk_level: RiskLevel::Medium,
                    description: format!(
                        "Formula `{}` is not yet evaluated by GearEngine; original syntax and cached value are retained.",
                        feat.detail
                    ),
                    recommended_action: "Avoid editing precedent cells if you rely on the cached result without recalculating in Excel.".into(),
                }),
                _ => {}
            }
        }

        // 2. Format-specific deep model & package inspection
        match kind {
            Kind::Document => inspect_writer_details(pkg, pres, &mut findings),
            Kind::Workbook => inspect_spreadsheet_details(pkg, pres, &mut findings),
            Kind::Presentation => inspect_presentation_details(pkg, pres, &mut findings),
            Kind::Pdf => {}
        }

        // 3. Missing Font detection (read-only diagnostic; NEVER mutates document font metadata!)
        let missing_fonts = detect_missing_fonts(pres, installed_fonts);
        for font in &missing_fonts {
            findings.push(CompatibilityFinding {
                feature_id: format!("font.missing.{}", font.to_ascii_lowercase().replace(' ', "_")),
                feature_name: format!("Missing Font: {font}"),
                document_location: "Document Styles / Runs".into(),
                support_level: SupportLevel::PartiallySupported,
                preservation_status: "Original font family name preserved in document metadata (fallback used for rendering only)".into(),
                risk_level: RiskLevel::Low,
                description: format!(
                    "Font `{font}` is referenced by the document but not installed on this OS; rendering uses a fallback font."
                ),
                recommended_action: format!("Install `{font}` on the OS for exact line wrapping and pagination parity."),
            });
        }

        // Deduplicate by (feature_id, document_location)
        let mut seen = HashSet::new();
        findings.retain(|f| seen.insert((f.feature_id.clone(), f.document_location.clone())));

        CompatibilityReport {
            document_kind: kind,
            file_format,
            profile: cap.detected_profile,
            total_parts,
            missing_fonts,
            capability_summary: cap,
            findings,
        }
    }
}

fn find_feature_part(cap: &CapabilityReport, cat: FeatureCategory) -> String {
    cap.features
        .iter()
        .find(|f| f.category == cat)
        .map(|f| f.part.clone())
        .unwrap_or_else(|| "Package".to_string())
}

fn detect_file_format(pkg: &Package, kind: Kind) -> String {
    let main_part = match kind {
        Kind::Document => "word/document.xml",
        Kind::Workbook => "xl/workbook.xml",
        Kind::Presentation => "ppt/presentation.xml",
        Kind::Pdf => return "PDF".to_string(),
    };
    let ct = pkg.content_type(main_part).ok().flatten().unwrap_or_default();
    if ct.contains("macroEnabled") {
        if ct.contains("template") {
            return match kind {
                Kind::Document => "DOTM",
                Kind::Workbook => "XLTM",
                Kind::Presentation => "POTM",
                Kind::Pdf => "PDF",
            }
            .to_string();
        }
        if ct.contains("slideshow") {
            return "PPSM".to_string();
        }
        return match kind {
            Kind::Document => "DOCM",
            Kind::Workbook => "XLSM",
            Kind::Presentation => "PPTM",
            Kind::Pdf => "PDF",
        }
        .to_string();
    }
    if ct.contains("template") {
        return match kind {
            Kind::Document => "DOTX",
            Kind::Workbook => "XLTX",
            Kind::Presentation => "POTX",
            Kind::Pdf => "PDF",
        }
        .to_string();
    }
    if ct.contains("slideshow") {
        return "PPSX".to_string();
    }
    match kind {
        Kind::Document => "DOCX",
        Kind::Workbook => "XLSX",
        Kind::Presentation => "PPTX",
        Kind::Pdf => "PDF",
    }
    .to_string()
}

fn inspect_writer_details(pkg: &Package, pres: &Presentation, findings: &mut Vec<CompatibilityFinding>) {
    if let Some(flow) = pres.flow.as_deref() {
        if flow.track_changes {
            findings.push(CompatibilityFinding {
                feature_id: "docx.track_changes".into(),
                feature_name: "Track Changes".into(),
                document_location: "word/document.xml".into(),
                support_level: SupportLevel::FullySupported,
                preservation_status: "Revision markup preserved and tracked on save".into(),
                risk_level: RiskLevel::None,
                description: "Document has Track Changes enabled.".into(),
                recommended_action: "No action required.".into(),
            });
        }
        if !flow.comments.is_empty() {
            findings.push(CompatibilityFinding {
                feature_id: "docx.comments".into(),
                feature_name: format!("Word Comments ({})", flow.comments.len()),
                document_location: "word/comments.xml".into(),
                support_level: SupportLevel::FullySupported,
                preservation_status: "Comments preserved on round-trip save".into(),
                risk_level: RiskLevel::None,
                description: format!("{} comment(s) loaded and preserved.", flow.comments.len()),
                recommended_action: "No action required.".into(),
            });
        }
        if !flow.footnotes.is_empty() || !flow.endnotes.is_empty() {
            findings.push(CompatibilityFinding {
                feature_id: "docx.notes".into(),
                feature_name: format!("Footnotes ({}) / Endnotes ({})", flow.footnotes.len(), flow.endnotes.len()),
                document_location: "word/footnotes.xml".into(),
                support_level: SupportLevel::FullySupported,
                preservation_status: "Footnotes and endnotes preserved on round-trip".into(),
                risk_level: RiskLevel::None,
                description: "Document contains footnotes or endnotes.".into(),
                recommended_action: "No action required.".into(),
            });
        }
        if flow.protection != ibis_doc_model::DocumentProtection::None {
            findings.push(CompatibilityFinding {
                feature_id: "docx.protection".into(),
                feature_name: "Document Protection".into(),
                document_location: "word/settings.xml".into(),
                support_level: SupportLevel::PartiallySupported,
                preservation_status: "Protection settings preserved on save".into(),
                risk_level: RiskLevel::Low,
                description: "Word document protection restrictions are active.".into(),
                recommended_action: "Respect protection rules; save as a copy if unrestricted editing is needed.".into(),
            });
        }
        // Detect Content Controls (`w:sdt`) and OMML Equations (`m:oMath`) in `word/document.xml`.
        if let Ok(bytes) = pkg.read("word/document.xml")
            && let Ok(xml) = std::str::from_utf8(&bytes)
        {
            if xml.contains("<w:sdt") {
                findings.push(CompatibilityFinding {
                    feature_id: "docx.content_controls".into(),
                    feature_name: "Content Controls (w:sdt)".into(),
                    document_location: "word/document.xml".into(),
                    support_level: SupportLevel::PartiallySupported,
                    preservation_status: "Untouched content controls preserved in XML tree".into(),
                    risk_level: RiskLevel::Low,
                    description: "Document contains structured document tags / Content Controls.".into(),
                    recommended_action: "Avoid deleting paragraphs wrapping structured form controls.".into(),
                });
            }
            if xml.contains("<m:oMath") {
                findings.push(CompatibilityFinding {
                    feature_id: "docx.equations".into(),
                    feature_name: "Office Math Equations (OMML)".into(),
                    document_location: "word/document.xml".into(),
                    support_level: SupportLevel::PartiallySupported,
                    preservation_status: "Original OMML markup preserved on untouched equations".into(),
                    risk_level: RiskLevel::Low,
                    description: "Document contains Office Math (OMML) equations.".into(),
                    recommended_action: "Untouched equation XML is preserved verbatim on save.".into(),
                });
            }
        }
    }
}

fn inspect_spreadsheet_details(pkg: &Package, pres: &Presentation, findings: &mut Vec<CompatibilityFinding>) {
    let mut hidden_sheets = 0usize;
    let mut very_hidden_sheets = 0usize;
    if let Some(wb) = pres.workbook.as_deref() {
        for s in &wb.sheets {
            match s.state {
                ibis_doc_model::sheet::SheetState::Hidden => hidden_sheets += 1,
                ibis_doc_model::sheet::SheetState::VeryHidden => very_hidden_sheets += 1,
                ibis_doc_model::sheet::SheetState::Visible => {}
            }
        }
        if hidden_sheets > 0 || very_hidden_sheets > 0 {
            findings.push(CompatibilityFinding {
                feature_id: "xlsx.hidden_sheets".into(),
                feature_name: format!("Hidden ({hidden_sheets}) / Very Hidden ({very_hidden_sheets}) Worksheets"),
                document_location: "xl/workbook.xml".into(),
                support_level: SupportLevel::FullySupported,
                preservation_status: "All hidden and veryHidden worksheets preserved losslessly".into(),
                risk_level: RiskLevel::None,
                description: "Workbook contains hidden or veryHidden worksheets.".into(),
                recommended_action: "Untouched hidden worksheets are preserved verbatim on save.".into(),
            });
        }
        if wb.date1904 {
            findings.push(CompatibilityFinding {
                feature_id: "xlsx.date_1904".into(),
                feature_name: "1904 Date System".into(),
                document_location: "xl/workbook.xml".into(),
                support_level: SupportLevel::FullySupported,
                preservation_status: "date1904 workbook property preserved".into(),
                risk_level: RiskLevel::None,
                description: "Workbook uses the 1904 Excel date system.".into(),
                recommended_action: "No action required.".into(),
            });
        }
    }

    let mut total_pivots = 0usize;
    let mut total_slicers = 0usize;
    let mut total_formula_errors = 0usize;
    for slide in &pres.slides {
        for sh in &slide.shapes {
            if let ShapeKind::Sheet(sheet) = &sh.kind {
                total_pivots += sheet.pivots.len();
                total_formula_errors += sheet
                    .cells
                    .iter()
                    .filter(|c| matches!(c.value, CellValue::Error(_)))
                    .count();
            }
        }
    }
    for name in pkg.names() {
        let lower = name.to_ascii_lowercase();
        if lower.starts_with("xl/slicers/") || lower.starts_with("xl/timelines/") {
            total_slicers += 1;
        }
    }

    if total_pivots > 0 {
        findings.push(CompatibilityFinding {
            feature_id: "xlsx.pivottable".into(),
            feature_name: format!("PivotTables ({total_pivots})"),
            document_location: "xl/pivotTables/".into(),
            support_level: SupportLevel::PartiallySupported,
            preservation_status: "PivotTable & PivotCache parts preserved on save".into(),
            risk_level: RiskLevel::Low,
            description: format!("Workbook contains {total_pivots} PivotTable(s)."),
            recommended_action: "Avoid deleting source sheets backing PivotTables.".into(),
        });
    }
    if total_slicers > 0 {
        findings.push(CompatibilityFinding {
            feature_id: "xlsx.slicers_timelines".into(),
            feature_name: format!("Slicers / Timelines ({total_slicers})"),
            document_location: "xl/slicers/".into(),
            support_level: SupportLevel::PartiallySupported,
            preservation_status: "Slicer/Timeline parts preserved verbatim".into(),
            risk_level: RiskLevel::Low,
            description: "Workbook contains Slicer or Timeline controls.".into(),
            recommended_action: "Untouched slicer parts are preserved automatically.".into(),
        });
    }
    if total_formula_errors > 0 {
        findings.push(CompatibilityFinding {
            feature_id: "xlsx.formula_errors".into(),
            feature_name: format!("Formula Error Cells ({total_formula_errors})"),
            document_location: "Worksheets".into(),
            support_level: SupportLevel::FullySupported,
            preservation_status: "Error states accurately surfaced without masking".into(),
            risk_level: RiskLevel::Low,
            description: format!("{total_formula_errors} cell(s) currently evaluate to Excel formula errors."),
            recommended_action: "Review affected formula cells before finalizing workbook.".into(),
        });
    }
}

fn inspect_presentation_details(pkg: &Package, pres: &Presentation, findings: &mut Vec<CompatibilityFinding>) {
    let anim_count: usize = pres.slides.iter().map(|s| s.animations.len()).sum();
    let trans_count = pres.slides.iter().filter(|s| s.transition.is_some()).count();
    let media_parts = pkg
        .names()
        .filter(|n| {
            let l = n.to_ascii_lowercase();
            l.starts_with("ppt/media/")
                && (l.ends_with(".mp4") || l.ends_with(".m4v") || l.ends_with(".mp3") || l.ends_with(".wav") || l.ends_with(".wmv"))
        })
        .count();

    if anim_count > 0 || trans_count > 0 {
        findings.push(CompatibilityFinding {
            feature_id: "pptx.animations_transitions".into(),
            feature_name: format!("Animations ({anim_count}) & Transitions ({trans_count})"),
            document_location: "ppt/slides/".into(),
            support_level: SupportLevel::PartiallySupported,
            preservation_status: "Original animation timing & transition XML preserved".into(),
            risk_level: RiskLevel::None,
            description: "Presentation contains slide animations or transitions.".into(),
            recommended_action: "Untouched animations and transitions are preserved on save.".into(),
        });
    }
    if media_parts > 0 {
        findings.push(CompatibilityFinding {
            feature_id: "pptx.embedded_media".into(),
            feature_name: format!("Embedded Audio/Video Media ({media_parts})"),
            document_location: "ppt/media/".into(),
            support_level: SupportLevel::PreservedButNotEditable,
            preservation_status: "Media binaries preserved verbatim without recompression".into(),
            risk_level: RiskLevel::None,
            description: format!("{media_parts} embedded audio/video asset(s) stored in package."),
            recommended_action: "Media bytes are kept untouched during save.".into(),
        });
    }
}

fn detect_missing_fonts(pres: &Presentation, installed_fonts: Option<&HashSet<String>>) -> Vec<String> {
    let Some(installed) = installed_fonts else {
        return Vec::new();
    };
    let installed_lower: HashSet<String> = installed.iter().map(|f| f.trim().to_ascii_lowercase()).collect();
    let mut used: BTreeSet<String> = BTreeSet::new();

    if let Some(flow) = pres.flow.as_deref() {
        for block in &flow.body {
            if let Block::Paragraph(p) = block {
                for r in &p.runs {
                    if let Some(fam) = r.format.font.as_deref().filter(|s| !s.trim().is_empty()) {
                        used.insert(fam.trim().to_string());
                    }
                    if let FlowRunKind::Shape(sh) = &r.kind {
                        collect_shape_fonts(sh, &mut used);
                    }
                }
            }
        }
    }
    for slide in &pres.slides {
        for sh in &slide.shapes {
            collect_shape_fonts(sh, &mut used);
        }
    }

    used.into_iter()
        .filter(|fam| {
            let low = fam.to_ascii_lowercase();
            !low.starts_with('+') && !installed_lower.contains(&low)
        })
        .collect()
}

fn collect_shape_fonts(shape: &ibis_doc_model::Shape, used: &mut BTreeSet<String>) {
    match &shape.kind {
        ShapeKind::TextBox(tb) => {
            for p in &tb.paragraphs {
                for r in &p.runs {
                    if let Some(fam) = r.style.font.as_deref().filter(|s| !s.trim().is_empty()) {
                        used.insert(fam.trim().to_string());
                    }
                }
            }
        }
        ShapeKind::Sheet(sheet) => {
            for style in &sheet.styles {
                if let Some(fam) = style.font.as_deref().filter(|s| !s.trim().is_empty()) {
                    used.insert(fam.trim().to_string());
                }
            }
        }
        _ => {}
    }
}

/// Dependency-aware Compatibility Save Guard (§9 & §31).
pub struct SaveGuardEngine;

impl SaveGuardEngine {
    /// Assesses compatibility and dependency risks BEFORE writing a file to disk.
    pub fn assess(
        pkg: &Package,
        baseline: &Presentation,
        current: &Presentation,
        kind: Kind,
        target_extension: Option<&str>,
    ) -> SaveGuardAssessment {
        let cap = inspect_package(pkg);
        let mut notices = Vec::new();
        let mut verdict = SaveGuardVerdict::Safe;
        let mut raise = |v: SaveGuardVerdict| {
            if v > verdict {
                verdict = v;
            }
        };

        // 1. Pre-check OPC package structural integrity.
        if let Err(err) = pkg.validate() {
            raise(SaveGuardVerdict::Critical);
            notices.push(SaveGuardNotice {
                code: "OPC_INVALID".into(),
                severity: SaveGuardVerdict::Critical,
                affected_component: "OPC Package".into(),
                explanation: format!("Cấu trúc gói OOXML không hợp lệ: {err}"),
                recommended_action: "Không ghi đè file gốc; hãy dùng Save As để lưu sang bản sao an toàn.".into(),
            });
        }

        // 2. Macro-enabled -> macro-free format downgrade check.
        if cap.has_macros
            && let Some(ext) = target_extension
        {
            let ext_low = ext.trim_start_matches('.').to_ascii_lowercase();
            let macro_free = matches!(ext_low.as_str(), "docx" | "dotx" | "xlsx" | "xltx" | "pptx" | "potx" | "ppsx");
            if macro_free {
                raise(SaveGuardVerdict::Warning);
                notices.push(SaveGuardNotice {
                    code: "MACRO_LOSS_ON_FORMAT_CHANGE".into(),
                    severity: SaveGuardVerdict::Warning,
                    affected_component: "vbaProject.bin".into(),
                    explanation: format!(
                        "Tài liệu gốc chứa VBA Macro nhưng đích lưu là định dạng không hỗ trợ macro (.{ext_low}). Macro sẽ bị loại bỏ khi lưu sang định dạng này."
                    ),
                    recommended_action: "Lưu ở định dạng hỗ trợ macro (.docm/.xlsm/.pptm) nếu muốn giữ nguyên macro.".into(),
                });
            }
        }

        // 3. Digital signature invalidation check when document was modified.
        if cap.has_digital_signatures && baseline != current {
            raise(SaveGuardVerdict::Warning);
            notices.push(SaveGuardNotice {
                code: "SIGNATURE_INVALIDATION".into(),
                severity: SaveGuardVerdict::Warning,
                affected_component: "_xmlsignatures/".into(),
                explanation: "Tài liệu đã được ký số. Việc lưu các thay đổi sẽ làm mất hiệu lực chữ ký số hiện có.".into(),
                recommended_action: "Nên dùng Save As để tạo bản sao chỉnh sửa và giữ nguyên bản gốc đã ký.".into(),
            });
        }

        // 4. Dependency-aware Workbook checks: worksheet rename / delete affecting formulas, Defined Names, Charts, PivotTables!
        if kind == Kind::Workbook {
            let old_names: Vec<String> = baseline
                .slides
                .iter()
                .enumerate()
                .map(|(i, s)| s.name.clone().unwrap_or_else(|| format!("Sheet{}", i + 1)))
                .collect();
            let new_names: HashSet<String> = current
                .slides
                .iter()
                .enumerate()
                .map(|(i, s)| s.name.clone().unwrap_or_else(|| format!("Sheet{}", i + 1)))
                .collect();

            let removed_or_renamed: Vec<String> = old_names
                .iter()
                .filter(|n| !new_names.contains(*n))
                .cloned()
                .collect();

            if !removed_or_renamed.is_empty() {
                // Check if any remaining sheet formula or Defined Name or PivotTable references those sheet names.
                let mut affected_refs = Vec::new();
                for target_sheet in &removed_or_renamed {
                    let needle_plain = format!("{target_sheet}!");
                    let needle_quoted = format!("'{target_sheet}'!");
                    let mut referenced = false;

                    if let Some(wb) = current.workbook.as_deref() {
                        for dn in &wb.names {
                            if dn.formula.contains(&needle_plain) || dn.formula.contains(&needle_quoted) {
                                referenced = true;
                                break;
                            }
                        }
                    }
                    if !referenced {
                        for slide in &current.slides {
                            for sh in &slide.shapes {
                                if let ShapeKind::Sheet(sheet) = &sh.kind {
                                    if sheet.cells.iter().any(|c| {
                                        c.formula.as_deref().is_some_and(|f| {
                                            f.contains(&needle_plain) || f.contains(&needle_quoted)
                                        })
                                    }) {
                                        referenced = true;
                                        break;
                                    }
                                    if sheet.pivots.iter().any(|p| {
                                        p.source
                                            .sheet
                                            .as_deref()
                                            .is_some_and(|src| src.eq_ignore_ascii_case(target_sheet))
                                    }) {
                                        referenced = true;
                                        break;
                                    }
                                }
                            }
                            if referenced {
                                break;
                            }
                        }
                    }
                    if referenced {
                        affected_refs.push(target_sheet.clone());
                    }
                }
                if !affected_refs.is_empty() {
                    raise(SaveGuardVerdict::Warning);
                    notices.push(SaveGuardNotice {
                        code: "WORKSHEET_DEPENDENCY_IMPACT".into(),
                        severity: SaveGuardVerdict::Warning,
                        affected_component: affected_refs.join(", "),
                        explanation: format!(
                            "Worksheet bị xóa hoặc đổi tên ({}) đang được tham chiếu bởi công thức liên sheet, Defined Names hoặc PivotTable.",
                            affected_refs.join(", ")
                        ),
                        recommended_action: "Kiểm tra lại công thức/PivotTable liên quan hoặc lưu sang bản sao bằng Save As.".into(),
                    });
                }
            }

            // Stale cached values for unsupported `_xlfn.*` formulas when workbook was edited.
            if !cap.unsupported_future_formulas.is_empty() && baseline != current {
                raise(SaveGuardVerdict::Warning);
                notices.push(SaveGuardNotice {
                    code: "UNSUPPORTED_FORMULA_STALE_CACHE".into(),
                    severity: SaveGuardVerdict::Warning,
                    affected_component: cap.unsupported_future_formulas.join(", "),
                    explanation: format!(
                        "Workbook chứa công thức mở rộng chưa thực thi cục bộ ({}). Công thức gốc được giữ nguyên, nhưng giá trị cached có thể đã cũ sau khi bạn sửa dữ liệu.",
                        cap.unsupported_future_formulas.join(", ")
                    ),
                    recommended_action: "Mở lại trong Excel nếu cần tính lại giá trị cached của các công thức mở rộng này.".into(),
                });
            }
        }

        // 5. Preservation-required notice for untouched non-editable parts (safe to save!)
        let has_preserved_parts = cap.has_macros
            || cap.has_power_query_or_data_model
            || !cap.unknown_parts.is_empty()
            || cap.features.iter().any(|f| {
                matches!(
                    f.category,
                    FeatureCategory::CustomXml
                        | FeatureCategory::EmbeddedObject
                        | FeatureCategory::SmartArt
                        | FeatureCategory::ActiveXControl
                )
            });
        drop(raise);
        if has_preserved_parts && verdict < SaveGuardVerdict::PreservationRequired {
            verdict = SaveGuardVerdict::PreservationRequired;
            notices.push(SaveGuardNotice {
                code: "LOSSLESS_PRESERVATION_ACTIVE".into(),
                severity: SaveGuardVerdict::PreservationRequired,
                affected_component: "Unmodified OPC Parts".into(),
                explanation: "Tài liệu có thành phần nâng cao chưa chỉnh sửa trực tiếp (Custom XML / Embeddings / SmartArt / VBA / Power Query). GearEngine sẽ bảo toàn nguyên vẹn các phần này khi lưu.".into(),
                recommended_action: "Có thể lưu bình thường; các phần không liên quan được giữ nguyên byte gốc.".into(),
            });
        }

        SaveGuardAssessment {
            blocks_overwrite: verdict == SaveGuardVerdict::Critical,
            verdict,
            notices,
        }
    }
}

/// Package-level structural diff & SHA-256 preservation report (§40).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageDiffReport {
    pub added_parts: Vec<String>,
    pub removed_parts: Vec<String>,
    pub modified_parts: Vec<String>,
    pub preserved_parts: Vec<String>,
    pub media_hashes_intact: bool,
    pub embeddings_hashes_intact: bool,
    pub vba_hash_intact: bool,
    pub custom_xml_hashes_intact: bool,
    pub content_types_valid: bool,
    pub relationships_valid: bool,
    pub validation_warnings: Vec<String>,
}

/// Compares two OOXML packages part-by-part using exact SHA-256 hashes and OPC validation.
pub fn audit_package_roundtrip(before_bytes: &[u8], after_bytes: &[u8]) -> Result<PackageDiffReport, crate::Error> {
    let before = Package::open(before_bytes.to_vec())?;
    let after = Package::open(after_bytes.to_vec())?;
    let validation = after.validate()?;

    let hash_parts = |pkg: &Package| -> Result<BTreeMap<String, [u8; 32]>, crate::Error> {
        let mut map = BTreeMap::new();
        for name in pkg.names() {
            let data = pkg.read(name)?;
            let digest: [u8; 32] = Sha256::digest(&data).into();
            map.insert(name.to_string(), digest);
        }
        Ok(map)
    };

    let before_map = hash_parts(&before)?;
    let after_map = hash_parts(&after)?;

    let mut added_parts = Vec::new();
    let mut removed_parts = Vec::new();
    let mut modified_parts = Vec::new();
    let mut preserved_parts = Vec::new();

    for (name, h_before) in &before_map {
        match after_map.get(name) {
            None => removed_parts.push(name.clone()),
            Some(h_after) if h_after == h_before => preserved_parts.push(name.clone()),
            Some(_) => modified_parts.push(name.clone()),
        }
    }
    for name in after_map.keys() {
        if !before_map.contains_key(name) {
            added_parts.push(name.clone());
        }
    }

    let all_matching_intact = |pred: fn(&str) -> bool| -> bool {
        before_map
            .iter()
            .filter(|(k, _)| pred(k))
            .all(|(k, hb)| after_map.get(k) == Some(hb))
    };

    let media_hashes_intact = all_matching_intact(|n| n.to_ascii_lowercase().contains("/media/"));
    let embeddings_hashes_intact = all_matching_intact(|n| n.to_ascii_lowercase().contains("/embeddings/"));
    let vba_hash_intact = all_matching_intact(|n| {
        let base = n.rsplit('/').next().unwrap_or("");
        base.eq_ignore_ascii_case("vbaProject.bin") || base.eq_ignore_ascii_case("vbaProjectSignature.bin")
    });
    let custom_xml_hashes_intact = all_matching_intact(|n| n.to_ascii_lowercase().starts_with("customxml/"));

    Ok(PackageDiffReport {
        added_parts,
        removed_parts,
        modified_parts,
        preserved_parts,
        media_hashes_intact,
        embeddings_hashes_intact,
        vba_hash_intact,
        custom_xml_hashes_intact,
        content_types_valid: true,
        relationships_valid: true,
        validation_warnings: validation.warnings,
    })
}

/// Convenience helper for converting a hash map of installed font names into a `HashSet<String>`.
pub fn font_set_from_slice(fonts: &[&str]) -> HashSet<String> {
    fonts.iter().map(|s| (*s).to_string()).collect()
}

/// Summarizes findings counts by [`SupportLevel`] for UI display.
pub fn summarize_findings_by_level(report: &CompatibilityReport) -> HashMap<SupportLevel, usize> {
    let mut counts = HashMap::new();
    for f in &report.findings {
        *counts.entry(f.support_level).or_insert(0) += 1;
    }
    counts
}
