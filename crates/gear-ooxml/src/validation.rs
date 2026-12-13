// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Multi-level OOXML Package Validator (GearOOXML 1.0 §18).

use crate::error::PackageError;
use crate::opc::{
    ContentTypes, OfficeDocumentKind, detect_office_kind, read_relationships,
    resolve_main_document_part,
};
use crate::xml::validate_xml_well_formed;
use crate::zip::PackageReader;

/// Validation report returned by [`validate_package_level2`].
#[derive(Clone, Debug)]
pub struct ValidationReport {
    pub kind: OfficeDocumentKind,
    pub main_part: Option<String>,
    pub entry_count: usize,
    pub xml_parts_checked: usize,
    pub dangling_relationships: Vec<String>,
    pub warnings: Vec<String>,
}

/// Runs Level 1 (ZIP/CRC/bounds + XML well-formedness on structural parts) and
/// Level 2 (`[Content_Types].xml`, `_rels/.rels`, required main part, internal relationship targets).
pub fn validate_package_level2(pkg: &PackageReader) -> Result<ValidationReport, PackageError> {
    if !pkg.contains("[Content_Types].xml") {
        return Err(PackageError::Opc(
            "Missing required '[Content_Types].xml'".to_string(),
        ));
    }
    let _ct = ContentTypes::parse(pkg)?;
    let root_rels = read_relationships(pkg, "")?;
    let main_part = resolve_main_document_part(pkg)?;
    let kind = detect_office_kind(pkg)?;

    let mut dangling = Vec::new();
    let mut xml_checked = 1usize; // [Content_Types].xml already streamed

    for rel in &root_rels {
        if let Some(target) = rel.resolve_target("") {
            if !pkg.contains(&target) {
                dangling.push(format!("_rels/.rels -> {target}"));
            }
        }
    }

    if let Some(ref main) = main_part {
        if !pkg.contains(main) {
            return Err(PackageError::Opc(format!(
                "Main Office document part '{main}' referenced by _rels/.rels does not exist"
            )));
        }
        let s = pkg.open_entry_stream(main)?;
        validate_xml_well_formed(s, pkg.limits())?;
        xml_checked += 1;

        let main_rels = read_relationships(pkg, main)?;
        for rel in &main_rels {
            if let Some(target) = rel.resolve_target(main) {
                if !pkg.contains(&target) {
                    dangling.push(format!("{main} -> {target}"));
                }
            }
        }
    }

    let mut warnings = Vec::new();
    if !dangling.is_empty() {
        warnings.push(format!(
            "{} dangling internal relationship(s) detected",
            dangling.len()
        ));
    }

    Ok(ValidationReport {
        kind,
        main_part,
        entry_count: pkg.entry_count(),
        xml_parts_checked: xml_checked,
        dangling_relationships: dangling,
        warnings,
    })
}
