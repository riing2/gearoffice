// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! Future-Proof Compatibility Layer (`AGENTS.md` §10 / P4).
//!
//! Provides version-agnostic compatibility profiles, OPC package capability
//! detection (detecting Strict OOXML, VBA macros, digital signatures, external
//! links, Power Query / Data Model, `mc:AlternateContent`, `mc:Ignorable`,
//! `extLst` URIs, unknown parts, and unsupported future `_xlfn.*` formulas),
//! and an extensible handler registry for future XML, drawing, and rendering
//! extensions.
//!
//! No behavior is hardcoded to a single Office release (e.g. Office 2024):
//! unrecognized namespaces, extension lists, and future formula functions
//! default to lossless preservation (`ExtensionOutcome::PreserveOriginal`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock, RwLock};

use ibis_ooxml::{Package, XmlDocument};

/// Version-aware compatibility mode for reading, inspecting, and saving OOXML packages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CompatibilityProfile {
    /// ISO/IEC 29500 Strict (`http://purl.oclc.org/ooxml/...`).
    Ecma376Strict,
    /// ECMA-376 / ISO 29500 Transitional (`http://schemas.openxmlformats.org/...`).
    OfficeTransitional,
    /// Transitional plus modern Microsoft Office extensions (`w14`–`w16`, `p14`–`p159`, `x14`–`xr`, `_xlfn.*`).
    OfficeModern,
    /// Default GearEngine mode: accepts Strict, Transitional, Modern, and unknown future
    /// Office schemas while preserving unrecognized parts, extensions, and cached values verbatim.
    #[default]
    FuturePreserving,
}

/// High-level category of a detected OOXML capability or future extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FeatureCategory {
    StrictOoxml,
    VbaMacros,
    DigitalSignature,
    ExternalLink,
    PowerQueryOrDataModel,
    MarkupCompatibility,
    ExtensionList,
    FutureFormula,
    CustomXml,
    EmbeddedObject,
    SmartArt,
    ActiveXControl,
    UnknownPart,
}

/// How GearEngine handles a detected feature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeatureStatus {
    /// Fully supported natively by GearEngine.
    Supported,
    /// Preserved losslessly inside the OPC package without destructive conversion.
    PreservedReadOnly,
    /// Rendered via `mc:Fallback` while keeping the original `mc:Choice` intact.
    FallbackUsed,
}

/// One capability or compatibility finding discovered in an OOXML package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetectedFeature {
    pub category: FeatureCategory,
    pub status: FeatureStatus,
    pub part: String,
    pub detail: String,
}

/// Structured capability and future-compatibility report for an opened OOXML package.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CapabilityReport {
    pub detected_profile: CompatibilityProfile,
    pub is_strict_ooxml: bool,
    pub has_macros: bool,
    pub has_digital_signatures: bool,
    pub has_external_links: bool,
    pub has_power_query_or_data_model: bool,
    pub has_alternate_content: bool,
    pub ignorable_prefixes: Vec<String>,
    pub extension_uris: Vec<String>,
    pub unsupported_future_formulas: Vec<String>,
    pub unknown_parts: Vec<String>,
    pub features: Vec<DetectedFeature>,
}

impl CapabilityReport {
    /// Returns `true` when editing the document requires warning the user about
    /// non-executed or signature-sensitive features that GearEngine preserves read-only.
    pub fn requires_caution_on_edit(&self) -> bool {
        self.has_macros
            || self.has_digital_signatures
            || self.has_power_query_or_data_model
            || !self.unsupported_future_formulas.is_empty()
    }

    /// Human-readable compatibility notices suitable for status bars, logs, or save dialogs.
    pub fn warnings(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.has_digital_signatures {
            out.push("Digital signature detected: saving edits may invalidate existing signatures.".to_string());
        }
        if self.has_macros {
            out.push("VBA macro project detected: preserved verbatim on macro-enabled save; automatic execution is disabled.".to_string());
        }
        if self.has_power_query_or_data_model {
            out.push("Power Query / Data Model detected: original data parts are preserved, but query refresh is not executed.".to_string());
        }
        if !self.unsupported_future_formulas.is_empty() {
            out.push(format!(
                "Unsupported future/extension Excel formula(s) detected ({}): original formula syntax and cached values will be preserved.",
                self.unsupported_future_formulas.join(", ")
            ));
        }
        if self.has_external_links {
            out.push("External workbook or hyperlink targets detected: preserved without automatic network fetch.".to_string());
        }
        out
    }
}

/// Inspect an OPC [`Package`] and produce a [`CapabilityReport`] without modifying the package.
pub fn inspect_package(pkg: &Package) -> CapabilityReport {
    let mut report = CapabilityReport::default();
    let mut ignorable_set = BTreeSet::new();
    let mut ext_uri_set = BTreeSet::new();
    let mut future_formula_set = BTreeSet::new();
    let mut saw_modern_ns = false;

    let part_names: Vec<String> = pkg.names().map(str::to_string).collect();

    for name in &part_names {
        let lower = name.to_ascii_lowercase();

        // 1. Structural part-path checks (fast, no XML parse needed).
        if lower.ends_with("vbaproject.bin")
            || lower.ends_with("vbadata.xml")
            || lower.ends_with("vbaprojectsignature.bin")
        {
            report.has_macros = true;
            report.features.push(DetectedFeature {
                category: FeatureCategory::VbaMacros,
                status: FeatureStatus::PreservedReadOnly,
                part: name.clone(),
                detail: "VBA macro binary/metadata part".to_string(),
            });
        } else if lower.starts_with("_xmlsignatures/") {
            report.has_digital_signatures = true;
            report.features.push(DetectedFeature {
                category: FeatureCategory::DigitalSignature,
                status: FeatureStatus::PreservedReadOnly,
                part: name.clone(),
                detail: "OPC digital signature part".to_string(),
            });
        } else if lower.starts_with("xl/model/") || lower.contains("datamashup") {
            report.has_power_query_or_data_model = true;
            report.features.push(DetectedFeature {
                category: FeatureCategory::PowerQueryOrDataModel,
                status: FeatureStatus::PreservedReadOnly,
                part: name.clone(),
                detail: "Power Query / Power Pivot Data Model part".to_string(),
            });
        } else if lower.starts_with("xl/externallinks/") {
            report.has_external_links = true;
            report.features.push(DetectedFeature {
                category: FeatureCategory::ExternalLink,
                status: FeatureStatus::PreservedReadOnly,
                part: name.clone(),
                detail: "External workbook link part".to_string(),
            });
        } else if lower.contains("/activex/") {
            report.features.push(DetectedFeature {
                category: FeatureCategory::ActiveXControl,
                status: FeatureStatus::PreservedReadOnly,
                part: name.clone(),
                detail: "ActiveX control part".to_string(),
            });
        } else if lower.contains("/diagrams/") {
            report.features.push(DetectedFeature {
                category: FeatureCategory::SmartArt,
                status: FeatureStatus::PreservedReadOnly,
                part: name.clone(),
                detail: "SmartArt diagram part".to_string(),
            });
        } else if lower.starts_with("customxml/") {
            // Check whether customXml embeds Power Query DataMashup payload.
            if lower.ends_with(".xml")
                && let Ok(bytes) = pkg.read(name)
                && let Ok(text) = std::str::from_utf8(&bytes)
                && text.contains("DataMashup")
            {
                report.has_power_query_or_data_model = true;
                report.features.push(DetectedFeature {
                    category: FeatureCategory::PowerQueryOrDataModel,
                    status: FeatureStatus::PreservedReadOnly,
                    part: name.clone(),
                    detail: "Power Query DataMashup in customXml".to_string(),
                });
            } else {
                report.unknown_parts.push(name.clone());
                report.features.push(DetectedFeature {
                    category: FeatureCategory::CustomXml,
                    status: FeatureStatus::PreservedReadOnly,
                    part: name.clone(),
                    detail: "Custom XML part".to_string(),
                });
            }
        } else if lower.contains("/embeddings/") {
            report.unknown_parts.push(name.clone());
            report.features.push(DetectedFeature {
                category: FeatureCategory::EmbeddedObject,
                status: FeatureStatus::PreservedReadOnly,
                part: name.clone(),
                detail: "Embedded binary/OLE object".to_string(),
            });
        } else if is_unrecognized_top_level_part(&lower) {
            report.unknown_parts.push(name.clone());
            report.features.push(DetectedFeature {
                category: FeatureCategory::UnknownPart,
                status: FeatureStatus::PreservedReadOnly,
                part: name.clone(),
                detail: "Unrecognized future or third-party OPC part".to_string(),
            });
        }

        // 2. Inspect .rels parts for Strict OOXML, external links, macros, and signatures.
        if lower.ends_with(".rels") {
            if let Ok(doc) = pkg.xml(name) {
                inspect_rels_xml(&doc, name, &mut report);
            }
            continue;
        }

        // 3. Inspect XML document/workbook/slide parts for Strict OOXML, mc:Ignorable,
        //    mc:AlternateContent, extLst extension URIs, and future _xlfn.* formulas.
        if lower.ends_with(".xml") && should_scan_xml_part(&lower) {
            if let Ok(doc) = pkg.xml(name) {
                inspect_content_xml(
                    &doc,
                    name,
                    lower.starts_with("xl/worksheets/"),
                    &mut report,
                    &mut ignorable_set,
                    &mut ext_uri_set,
                    &mut future_formula_set,
                    &mut saw_modern_ns,
                );
            }
        }
    }

    report.ignorable_prefixes = ignorable_set.into_iter().collect();
    report.extension_uris = ext_uri_set.into_iter().collect();
    report.unsupported_future_formulas = future_formula_set.into_iter().collect();
    report.unknown_parts.sort();

    report.detected_profile = if report.is_strict_ooxml {
        CompatibilityProfile::Ecma376Strict
    } else if !report.unsupported_future_formulas.is_empty()
        || !report.unknown_parts.is_empty()
        || report.has_power_query_or_data_model
    {
        CompatibilityProfile::FuturePreserving
    } else if saw_modern_ns || report.has_alternate_content || !report.extension_uris.is_empty() {
        CompatibilityProfile::OfficeModern
    } else {
        CompatibilityProfile::OfficeTransitional
    };

    report
}

fn is_unrecognized_top_level_part(lower: &str) -> bool {
    if lower == "[content_types].xml" || lower.starts_with("_rels/") || lower.starts_with("_xmlsignatures/") {
        return false;
    }
    let top = lower.split('/').next().unwrap_or("");
    !matches!(top, "word" | "xl" | "ppt" | "docprops" | "customxml")
}

fn should_scan_xml_part(lower: &str) -> bool {
    lower == "word/document.xml"
        || lower == "word/styles.xml"
        || lower == "word/settings.xml"
        || lower == "xl/workbook.xml"
        || lower.starts_with("xl/worksheets/")
        || lower == "ppt/presentation.xml"
        || lower.starts_with("ppt/slides/")
}

fn inspect_rels_xml(doc: &XmlDocument, part_name: &str, report: &mut CapabilityReport) {
    let Some(root) = doc.root_element() else { return };
    for rel in doc.children_named(root, "Relationship") {
        let rel_type = doc.attr(rel, "Type").unwrap_or("");
        let target = doc.attr(rel, "Target").unwrap_or("");
        let target_mode = doc.attr(rel, "TargetMode").unwrap_or("");

        if rel_type.contains("purl.oclc.org/ooxml/") {
            report.is_strict_ooxml = true;
        }
        if rel_type.contains("vbaProject") {
            report.has_macros = true;
        }
        if rel_type.contains("digital-signature") {
            report.has_digital_signatures = true;
        }
        if target_mode.eq_ignore_ascii_case("External") {
            report.has_external_links = true;
            report.features.push(DetectedFeature {
                category: FeatureCategory::ExternalLink,
                status: FeatureStatus::PreservedReadOnly,
                part: part_name.to_string(),
                detail: target.to_string(),
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn inspect_content_xml(
    doc: &XmlDocument,
    part_name: &str,
    is_worksheet: bool,
    report: &mut CapabilityReport,
    ignorable_set: &mut BTreeSet<String>,
    ext_uri_set: &mut BTreeSet<String>,
    future_formula_set: &mut BTreeSet<String>,
    saw_modern_ns: &mut bool,
) {
    let Some(root) = doc.root_element() else { return };

    // Inspect root XML namespaces and mc:Ignorable prefixes.
    for attr in doc.attributes(root) {
        if attr.name == "xmlns" || attr.name.starts_with("xmlns:") {
            if attr.value.contains("purl.oclc.org/ooxml/") {
                report.is_strict_ooxml = true;
            }
            if attr.value.contains("schemas.microsoft.com/office/") {
                *saw_modern_ns = true;
            }
        }
        let local = attr.name.rsplit_once(':').map_or(attr.name.as_str(), |(_, l)| l);
        if local == "Ignorable" {
            for pfx in attr.value.split_whitespace() {
                ignorable_set.insert(pfx.to_string());
            }
        }
    }

    for node in doc.descendants(root) {
        if !doc.is_element(node) {
            continue;
        }
        let local = doc.local_name(node);
        match local {
            "AlternateContent" => {
                report.has_alternate_content = true;
                let requires = doc
                    .child(node, "Choice")
                    .and_then(|c| doc.attr(c, "Requires"))
                    .unwrap_or("")
                    .to_string();
                let has_fallback = doc.child(node, "Fallback").is_some();
                report.features.push(DetectedFeature {
                    category: FeatureCategory::MarkupCompatibility,
                    status: if has_fallback { FeatureStatus::FallbackUsed } else { FeatureStatus::PreservedReadOnly },
                    part: part_name.to_string(),
                    detail: if requires.is_empty() {
                        "mc:AlternateContent".to_string()
                    } else {
                        format!("mc:AlternateContent Requires=\"{requires}\"")
                    },
                });
            }
            "ext" => {
                if let Some(uri) = doc.attr(node, "uri") {
                    if ext_uri_set.insert(uri.to_string()) {
                        report.features.push(DetectedFeature {
                            category: FeatureCategory::ExtensionList,
                            status: if global_handler_registry().supports(uri) {
                                FeatureStatus::Supported
                            } else {
                                FeatureStatus::PreservedReadOnly
                            },
                            part: part_name.to_string(),
                            detail: uri.to_string(),
                        });
                    }
                }
            }
            "f" if is_worksheet => {
                let formula_text = doc.text(node);
                scan_unsupported_future_formulas(&formula_text, part_name, future_formula_set, &mut report.features);
            }
            _ => {}
        }
    }

    if report.is_strict_ooxml
        && !report.features.iter().any(|f| f.category == FeatureCategory::StrictOoxml)
    {
        report.features.push(DetectedFeature {
            category: FeatureCategory::StrictOoxml,
            status: FeatureStatus::Supported,
            part: part_name.to_string(),
            detail: "ISO/IEC 29500 Strict OOXML namespace".to_string(),
        });
    }
}

/// Scans a worksheet `<f>` formula string for `_xlfn.*`, `_xlws.*`, or `_xludf.*`
/// function calls that are not currently implemented or registered in `ibis_calc`.
fn scan_unsupported_future_formulas(
    formula_text: &str,
    part_name: &str,
    seen: &mut BTreeSet<String>,
    features: &mut Vec<DetectedFeature>,
) {
    let bytes = formula_text.as_bytes();
    let mut i = 0;
    let mut in_quotes = false;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            in_quotes = !in_quotes;
            i += 1;
            continue;
        }
        if in_quotes {
            i += 1;
            continue;
        }
        if b == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.') {
                i += 1;
            }
            // Must be followed by '(' to be a function call.
            let mut j = i;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'(' {
                let token = &formula_text[start..i];
                let upper = token.to_ascii_uppercase();
                let bare = upper
                    .strip_prefix("_XLFN._XLWS.")
                    .or_else(|| upper.strip_prefix("_XLFN."))
                    .or_else(|| upper.strip_prefix("_XLWS."))
                    .or_else(|| upper.strip_prefix("_XLUDF."));
                if let Some(bare_name) = bare
                    && !bare_name.is_empty()
                    && ibis_calc::functions::lookup(bare_name).is_none()
                {
                    if seen.insert(token.to_string()) {
                        features.push(DetectedFeature {
                            category: FeatureCategory::FutureFormula,
                            status: FeatureStatus::PreservedReadOnly,
                            part: part_name.to_string(),
                            detail: token.to_string(),
                        });
                    }
                }
            }
        } else {
            i += 1;
        }
    }
}

// ---------------------------------------------------------------------------
// Extensible Compatibility Handler Registry (AGENTS.md §10)
// ---------------------------------------------------------------------------

/// Subsystem domain handled by an [`ExtensionHandler`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandlerKind {
    XmlExtension,
    DrawingExtension,
    RenderingExtension,
}

/// Context passed when dispatching an OOXML extension (`<ext uri="...">` or namespace)
/// to a registered [`ExtensionHandler`].
#[derive(Clone, Copy, Debug)]
pub struct ExtensionContext<'a> {
    pub part_name: &'a str,
    pub extension_uri: &'a str,
    pub xml_snippet: &'a str,
}

/// Result of dispatching an extension to [`CompatibilityHandlerRegistry`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExtensionOutcome {
    /// Extension was recognized and handled, yielding a normalized description or payload.
    Handled(String),
    /// Extension is not actively transformed; preserve original XML/binary bytes verbatim.
    PreserveOriginal,
    /// Caller should render the sibling `mc:Fallback` while keeping original `mc:Choice`.
    UseFallback,
}

/// Pluggable handler for future Office XML, drawing, or rendering extensions.
pub trait ExtensionHandler: Send + Sync {
    fn id(&self) -> &str;
    fn kind(&self) -> HandlerKind;
    fn extension_uri(&self) -> &str;
    fn handle(&self, ctx: &ExtensionContext<'_>) -> ExtensionOutcome;
}

/// Thread-safe registry mapping OOXML extension URIs to pluggable [`ExtensionHandler`]s.
#[derive(Default)]
pub struct CompatibilityHandlerRegistry {
    handlers: RwLock<BTreeMap<String, Arc<dyn ExtensionHandler>>>,
}

impl CompatibilityHandlerRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register (or replace) a handler for its [`ExtensionHandler::extension_uri`].
    pub fn register(&self, handler: Arc<dyn ExtensionHandler>) {
        let uri = handler.extension_uri().to_string();
        let mut map = self.handlers.write().unwrap_or_else(|e| e.into_inner());
        map.insert(uri, handler);
    }

    /// Remove a handler by extension URI. Returns `true` if one was present.
    pub fn unregister(&self, extension_uri: &str) -> bool {
        let mut map = self.handlers.write().unwrap_or_else(|e| e.into_inner());
        map.remove(extension_uri).is_some()
    }

    /// Whether an active handler is registered for `extension_uri`.
    pub fn supports(&self, extension_uri: &str) -> bool {
        let map = self.handlers.read().unwrap_or_else(|e| e.into_inner());
        map.contains_key(extension_uri)
    }

    /// Dispatch an extension payload. Unknown URIs safely return [`ExtensionOutcome::PreserveOriginal`].
    pub fn dispatch(&self, ctx: &ExtensionContext<'_>) -> ExtensionOutcome {
        let handler = {
            let map = self.handlers.read().unwrap_or_else(|e| e.into_inner());
            map.get(ctx.extension_uri).cloned()
        };
        match handler {
            Some(h) => h.handle(ctx),
            None => ExtensionOutcome::PreserveOriginal,
        }
    }

    /// Lists all registered extension URIs in sorted order.
    pub fn registered_uris(&self) -> Vec<String> {
        let map = self.handlers.read().unwrap_or_else(|e| e.into_inner());
        map.keys().cloned().collect()
    }
}

static GLOBAL_REGISTRY: OnceLock<CompatibilityHandlerRegistry> = OnceLock::new();

/// Process-wide default [`CompatibilityHandlerRegistry`] used by GearEngine.
pub fn global_handler_registry() -> &'static CompatibilityHandlerRegistry {
    GLOBAL_REGISTRY.get_or_init(CompatibilityHandlerRegistry::new)
}
