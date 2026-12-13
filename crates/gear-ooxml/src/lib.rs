// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! `gear-ooxml` — Independent Native Office Open XML Package, ZIP/ZIP64,
//! Hardened Namespace-Aware Streaming XML, OPC Relationship, and Lossless
//! Streaming Save Engine for GearOffice.
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO direct or transitive `ibis-*` dependencies.

pub mod error;
pub mod limits;
pub mod opc;
pub mod validation;
pub mod xml;
pub mod zip;

pub use error::PackageError;
pub use limits::SecurityLimits;
pub use opc::{
    ContentTypes, OfficeDocumentKind, REL_OFFICE_DOC_STRICT, REL_OFFICE_DOC_TRANSITIONAL,
    Relationship, detect_office_kind, read_relationships, rels_part_for,
    resolve_main_document_part, resolve_opc_target,
};
pub use validation::{ValidationReport, validate_package_level2};
pub use xml::{
    BorrowedEvent, NS_OPC_CONTENT_TYPES, NS_OPC_RELATIONSHIPS, NS_PRESENTATIONML_STRICT,
    NS_PRESENTATIONML_TRANSITIONAL, NS_SPREADSHEETML_STRICT, NS_SPREADSHEETML_TRANSITIONAL,
    NS_WORDPROCESSINGML_STRICT, NS_WORDPROCESSINGML_TRANSITIONAL, NamespaceId, XmlAttr, XmlEvent,
    XmlScratch, XmlStreamReader, escape_xml_attr, escape_xml_text, is_spreadsheetml_ns,
    local_name_str, tag_prefix_str, unescape_xml_entities, unescape_xml_entities_into,
    validate_xml_well_formed,
};
pub use zip::{
    PackageEntry, PackageReader, SourceIdentity, StreamingPackageWriter, StreamingSaveStats,
    validate_part_name,
};
