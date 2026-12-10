// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! OPC packages for writing: the parts of a file as read, changed in place
//! and written back.
//!
//! A [`Package`] keeps every part of the file it was opened from. A part
//! that is not touched is written back as its original compressed bytes; a
//! part that is changed is kept as a parsed [`xml::Document`] (which keeps
//! what it does not change, see [`crate::xml`]) or as new bytes.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::xml::{Document, NodeId};
use crate::zip::{Archive, Entry, EntryMeta, Writer, validate_entry_name};
use crate::Error;

pub const CONTENT_TYPES: &str = "[Content_Types].xml";
const CONTENT_TYPES_NS: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const RELATIONSHIPS_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

#[derive(Clone)]
enum Content {
    /// As read: entry `usize` of the archive.
    Original(usize),
    Bytes(Arc<[u8]>),
    Xml(Box<Document>),
}

#[derive(Clone)]
struct Part {
    name: String,
    meta: EntryMeta,
    content: Content,
}

/// Summary returned by [`Package::validate`] when an OPC package passes pre-save structural validation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ValidationReport {
    /// Non-fatal anomalies already present verbatim in the original opened archive.
    pub warnings: Vec<String>,
}

/// How [`Package::save`] writes the parts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SaveOptions {
    /// Parse every XML part and write it from its parts
    /// ([`Document::to_bytes_regenerated`]), changed or not. For tests: it
    /// shows that writing the tree keeps the meaning of every part.
    pub regenerate_xml: bool,
}

/// A relationship of a part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relationship {
    pub id: String,
    pub kind: String,
    /// As written in the relationships part (relative to the source part).
    pub target: String,
    pub external: bool,
}

impl Relationship {
    /// The part name the target names, resolved against `source` (the part
    /// whose relationship it is; "" for the package). `None` if external.
    pub fn target_part(&self, source: &str) -> Option<String> {
        (!self.external).then(|| resolve(dir_of(source), &self.target))
    }
}

#[derive(Clone)]
pub struct Package {
    archive: Archive,
    parts: Vec<Part>,
    index: HashMap<String, usize>,
}

impl Package {
    pub fn open(data: impl Into<Arc<[u8]>>) -> Result<Self, Error> {
        let archive = Archive::new(data.into())?;
        let mut parts = Vec::with_capacity(archive.entries().len());
        let mut index = HashMap::new();
        for (i, entry) in archive.entries().iter().enumerate() {
            if index.insert(entry.name.clone(), parts.len()).is_some() {
                return Err(Error::new(format!("{} が 2 つあります", entry.name)));
            }
            parts.push(Part { name: entry.name.clone(), meta: entry.meta, content: Content::Original(i) });
        }
        if !index.contains_key(CONTENT_TYPES) {
            return Err(Error::new("Office のファイルではありません（[Content_Types].xml がありません）"));
        }
        Ok(Self { archive, parts, index })
    }

    /// Part names (ZIP entry names, no leading slash) in the archive's order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.parts.iter().map(|p| p.name.as_str())
    }

    pub fn contains(&self, name: &str) -> bool {
        self.index.contains_key(name)
    }

    fn part(&self, name: &str) -> Result<&Part, Error> {
        self.index.get(name).map(|&i| &self.parts[i]).ok_or_else(|| Error::new(format!("{name} がありません")))
    }

    fn entry(&self, i: usize) -> &Entry {
        &self.archive.entries()[i]
    }

    /// The bytes of part `name`, uncompressed, as they would be saved now.
    pub fn read(&self, name: &str) -> Result<Vec<u8>, Error> {
        match &self.part(name)?.content {
            Content::Original(i) => self.archive.read(self.entry(*i)),
            Content::Bytes(b) => Ok(b.to_vec()),
            Content::Xml(doc) => Ok(doc.to_bytes()),
        }
    }

    /// Part `name`, parsed (a copy: changes to it are not saved).
    pub fn xml(&self, name: &str) -> Result<Document, Error> {
        match &self.part(name)?.content {
            Content::Xml(doc) => Ok((**doc).clone()),
            _ => Document::parse(&self.read(name)?).map_err(|e| Error::new(format!("{name}: {e}"))),
        }
    }

    /// Part `name`, parsed, to change: it is saved from the tree.
    pub fn xml_mut(&mut self, name: &str) -> Result<&mut Document, Error> {
        let i = *self.index.get(name).ok_or_else(|| Error::new(format!("{name} がありません")))?;
        if !matches!(self.parts[i].content, Content::Xml(_)) {
            let doc = self.xml(name)?;
            self.parts[i].content = Content::Xml(Box::new(doc));
        }
        match &mut self.parts[i].content {
            Content::Xml(doc) => Ok(doc),
            _ => unreachable!("just parsed"),
        }
    }

    /// Whether part `name` is changed (or new) since the package was opened.
    pub fn is_changed(&self, name: &str) -> bool {
        self.part(name).is_ok_and(|p| !matches!(p.content, Content::Original(_)))
    }

    /// Set the bytes of part `name`, adding it (at the end) if new. Its
    /// content type is not set here; see [`set_override`](Self::set_override).
    pub fn set_bytes(&mut self, name: &str, bytes: impl Into<Arc<[u8]>>) {
        let content = Content::Bytes(bytes.into());
        match self.index.get(name) {
            Some(&i) => self.parts[i].content = content,
            None => {
                self.index.insert(name.to_string(), self.parts.len());
                self.parts.push(Part { name: name.to_string(), meta: EntryMeta::new(), content });
            }
        }
    }

    /// Add a new XML part.
    pub fn set_xml(&mut self, name: &str, doc: Document) {
        self.set_bytes(name, Vec::new());
        let i = self.index[name];
        self.parts[i].content = Content::Xml(Box::new(doc));
    }

    /// Remove part `name` (and nothing else: its relationships part, content
    /// type override and the relationships to it are the caller's).
    pub fn remove(&mut self, name: &str) {
        if let Some(i) = self.index.remove(name) {
            self.parts.remove(i);
            for v in self.index.values_mut() {
                if *v > i {
                    *v -= 1;
                }
            }
        }
    }

    // ----- Content types --------------------------------------------------

    /// The content type of part `name`: its override, or the default of its extension.
    pub fn content_type(&self, name: &str) -> Result<Option<String>, Error> {
        let doc = self.xml(CONTENT_TYPES)?;
        let Some(root) = doc.root_element() else { return Ok(None) };
        let part_name = format!("/{name}");
        for o in doc.children_named(root, "Override") {
            if doc.attr(o, "PartName").is_some_and(|p| p.eq_ignore_ascii_case(&part_name)) {
                return Ok(doc.attr(o, "ContentType").map(str::to_string));
            }
        }
        let extension = name.rsplit_once('.').map_or("", |(_, e)| e);
        for d in doc.children_named(root, "Default") {
            if doc.attr(d, "Extension").is_some_and(|e| e.eq_ignore_ascii_case(extension)) {
                return Ok(doc.attr(d, "ContentType").map(str::to_string));
            }
        }
        Ok(None)
    }

    /// Give part `name` the content type `content_type` with an `Override`.
    pub fn set_override(&mut self, name: &str, content_type: &str) -> Result<(), Error> {
        let part_name = format!("/{name}");
        let doc = self.xml_mut(CONTENT_TYPES)?;
        let root = doc.root_element().ok_or_else(|| Error::new("[Content_Types].xml が空です"))?;
        let existing = doc.children_named(root, "Override").find(|&o| doc.attr(o, "PartName").is_some_and(|p| p.eq_ignore_ascii_case(&part_name)));
        let node = match existing {
            Some(o) => o,
            None => {
                let prefix = element_prefix(doc, root, CONTENT_TYPES_NS);
                let o = doc.append_element(root, &format!("{prefix}Override"));
                doc.set_attr(o, "PartName", &part_name);
                o
            }
        };
        doc.set_attr(node, "ContentType", content_type);
        Ok(())
    }

    /// Remove the `Override` of part `name`, if it has one.
    pub fn remove_override(&mut self, name: &str) -> Result<(), Error> {
        let part_name = format!("/{name}");
        let doc = self.xml_mut(CONTENT_TYPES)?;
        let Some(root) = doc.root_element() else { return Ok(()) };
        let found: Vec<NodeId> = doc.children_named(root, "Override").filter(|&o| doc.attr(o, "PartName").is_some_and(|p| p.eq_ignore_ascii_case(&part_name))).collect();
        for o in found {
            doc.detach(o);
        }
        Ok(())
    }

    /// Remove the `Default` of extension `extension` (no part name, no case), if it has one.
    pub fn remove_default(&mut self, extension: &str) -> Result<(), Error> {
        let doc = self.xml_mut(CONTENT_TYPES)?;
        let Some(root) = doc.root_element() else { return Ok(()) };
        let found: Vec<NodeId> = doc.children_named(root, "Default").filter(|&d| doc.attr(d, "Extension").is_some_and(|e| e.eq_ignore_ascii_case(extension))).collect();
        for d in found {
            doc.detach(d);
        }
        Ok(())
    }

    // ----- Relationships --------------------------------------------------

    /// The relationships of `source` ("" for the package), in document order.
    pub fn relationships(&self, source: &str) -> Result<Vec<Relationship>, Error> {
        let rels = relationships_part(source);
        if !self.contains(&rels) {
            return Ok(Vec::new());
        }
        let doc = self.xml(&rels)?;
        let Some(root) = doc.root_element() else { return Ok(Vec::new()) };
        Ok(doc
            .children_named(root, "Relationship")
            .filter_map(|r| {
                Some(Relationship {
                    id: doc.attr(r, "Id")?.to_string(),
                    kind: doc.attr(r, "Type")?.to_string(),
                    target: doc.attr(r, "Target")?.to_string(),
                    external: doc.attr(r, "TargetMode") == Some("External"),
                })
            })
            .collect())
    }

    /// Add a relationship from `source` to `target` (written as given,
    /// relative to `source`), returning its new id (`rIdN`, unused so far).
    /// The relationships part is made if there is none.
    pub fn add_relationship(&mut self, source: &str, kind: &str, target: &str, external: bool) -> Result<String, Error> {
        let rels = relationships_part(source);
        if !self.contains(&rels) {
            let mut doc = Document::new_with_declaration();
            let root = doc.append_element(Document::ROOT, "Relationships");
            doc.set_attr(root, "xmlns", RELATIONSHIPS_NS);
            self.set_xml(&rels, doc);
            let extension_default = self.content_type(&rels)?;
            if extension_default.is_none() {
                self.set_override(&rels, "application/vnd.openxmlformats-package.relationships+xml")?;
            }
        }
        let used: std::collections::HashSet<String> = self.relationships(source)?.into_iter().map(|r| r.id).collect();
        let id = (1..).map(|n| format!("rId{n}")).find(|id| !used.contains(id)).expect("an unused id");
        let doc = self.xml_mut(&rels)?;
        let root = doc.root_element().ok_or_else(|| Error::new(format!("{rels} が空です")))?;
        let prefix = element_prefix(doc, root, RELATIONSHIPS_NS);
        let r = doc.append_element(root, &format!("{prefix}Relationship"));
        doc.set_attr(r, "Id", &id);
        doc.set_attr(r, "Type", kind);
        doc.set_attr(r, "Target", target);
        if external {
            doc.set_attr(r, "TargetMode", "External");
        }
        Ok(id)
    }

    /// Remove relationship `id` of `source`.
    pub fn remove_relationship(&mut self, source: &str, id: &str) -> Result<(), Error> {
        let rels = relationships_part(source);
        if !self.contains(&rels) {
            return Ok(());
        }
        let doc = self.xml_mut(&rels)?;
        let Some(root) = doc.root_element() else { return Ok(()) };
        let found: Vec<NodeId> = doc.children_named(root, "Relationship").filter(|&r| doc.attr(r, "Id") == Some(id)).collect();
        for r in found {
            doc.detach(r);
        }
        Ok(())
    }

    /// Whether any part has been modified, added, removed, or reordered since the package was opened.
    pub fn is_modified(&self) -> bool {
        if self.parts.len() != self.archive.entries().len() {
            return true;
        }
        self.parts
            .iter()
            .enumerate()
            .any(|(i, p)| !matches!(p.content, Content::Original(orig) if orig == i))
    }

    // ----- Pre-save structural validation (ECMA-376 Part 2 OPC) -----------

    /// Validate structural integrity of this OPC package before writing bytes to disk:
    /// 1. All ZIP entry names are unique and safe (no path traversal, absolute paths, or NULs).
    /// 2. `[Content_Types].xml` exists, is well-formed XML with a `<Types>` root, and every
    ///    modified/added non-`.rels` part plus the main `officeDocument` part has a Content-Type.
    /// 3. `_rels/.rels` exists, is well-formed XML with a `<Relationships>` root, and its
    ///    `officeDocument` relationship resolves to an existing part in the package.
    /// 4. Every modified/added XML or `.rels` part (excluding legacy `.vml`) is well-formed XML.
    /// 5. Every modified/added `.rels` part (plus `_rels/.rels`) has unique relationship IDs and
    ///    all internal relationship targets exist in the package (pre-existing untouched anomalies
    ///    from original Office files are recorded in [`ValidationReport::warnings`]).
    /// 6. A package whose main part declares a macro-free Content-Type must not retain `vbaProject.bin`.
    pub fn validate(&self) -> Result<ValidationReport, Error> {
        let mut report = ValidationReport::default();

        // 1. Validate part names & build lookup sets (exact + lowercase + percent-decoded).
        let mut seen_exact: HashSet<&str> = HashSet::with_capacity(self.parts.len());
        let mut parts_lower: HashSet<String> = HashSet::with_capacity(self.parts.len());
        for part in &self.parts {
            validate_entry_name(&part.name)?;
            if !seen_exact.insert(part.name.as_str()) {
                return Err(Error::new(format!("重複するパーツ名があります: {}", part.name)));
            }
            parts_lower.insert(part.name.to_ascii_lowercase());
            let decoded = percent_decode(&part.name);
            if decoded != part.name {
                parts_lower.insert(decoded.to_ascii_lowercase());
            }
        }
        let has_part = |target: &str| -> bool {
            if self.index.contains_key(target) {
                return true;
            }
            let lower = target.to_ascii_lowercase();
            if parts_lower.contains(&lower) {
                return true;
            }
            let decoded = percent_decode(target).to_ascii_lowercase();
            parts_lower.contains(&decoded)
        };

        // 2. Validate `[Content_Types].xml`.
        if !self.contains(CONTENT_TYPES) {
            return Err(Error::new("OPC 検証失敗: [Content_Types].xml がありません"));
        }
        let ct_doc = self.xml(CONTENT_TYPES).map_err(|e| Error::new(format!("OPC 検証失敗: {e}")))?;
        let ct_root = ct_doc
            .root_element()
            .filter(|&r| ct_doc.local_name(r) == "Types")
            .ok_or_else(|| Error::new("OPC 検証失敗: [Content_Types].xml のルート要素が <Types> ではありません"))?;
        let mut overrides: HashMap<String, String> = HashMap::new();
        let mut defaults: HashMap<String, String> = HashMap::new();
        for o in ct_doc.children_named(ct_root, "Override") {
            if let (Some(pn), Some(ct)) = (ct_doc.attr(o, "PartName"), ct_doc.attr(o, "ContentType")) {
                overrides.insert(pn.to_ascii_lowercase(), ct.to_string());
            }
        }
        for d in ct_doc.children_named(ct_root, "Default") {
            if let (Some(ext), Some(ct)) = (ct_doc.attr(d, "Extension"), ct_doc.attr(d, "ContentType")) {
                defaults.insert(ext.to_ascii_lowercase(), ct.to_string());
            }
        }
        let resolve_ct = |name: &str| -> Option<&str> {
            let key = format!("/{}", name.to_ascii_lowercase());
            if let Some(ct) = overrides.get(&key) {
                return Some(ct.as_str());
            }
            let ext = name.rsplit_once('.').map_or("", |(_, e)| e).to_ascii_lowercase();
            defaults.get(&ext).map(String::as_str)
        };

        // 3. Validate `_rels/.rels` and find main `officeDocument` part.
        if !self.contains("_rels/.rels") {
            return Err(Error::new("OPC 検証失敗: _rels/.rels がありません"));
        }
        let root_rels_doc = self.xml("_rels/.rels").map_err(|e| Error::new(format!("OPC 検証失敗: {e}")))?;
        let root_rels_el = root_rels_doc
            .root_element()
            .filter(|&r| root_rels_doc.local_name(r) == "Relationships")
            .ok_or_else(|| Error::new("OPC 検証失敗: _rels/.rels のルート要素が <Relationships> ではありません"))?;
        let mut main_doc_part: Option<String> = None;
        let mut root_ids: HashSet<String> = HashSet::new();
        for r in root_rels_doc.children_named(root_rels_el, "Relationship") {
            let id = root_rels_doc.attr(r, "Id").filter(|s| !s.is_empty()).ok_or_else(|| Error::new("OPC 検証失敗: _rels/.rels に Id のない Relationship があります"))?;
            let kind = root_rels_doc.attr(r, "Type").filter(|s| !s.is_empty()).ok_or_else(|| Error::new("OPC 検証失敗: _rels/.rels に Type のない Relationship があります"))?;
            let target = root_rels_doc.attr(r, "Target").filter(|s| !s.is_empty()).ok_or_else(|| Error::new("OPC 検証失敗: _rels/.rels に Target のない Relationship があります"))?;
            if !root_ids.insert(id.to_string()) {
                return Err(Error::new(format!("OPC 検証失敗: _rels/.rels に重複する Id ({id}) があります")));
            }
            let external = root_rels_doc.attr(r, "TargetMode") == Some("External");
            if !external {
                let resolved = resolve("", target);
                if kind.ends_with("/officeDocument") {
                    if !has_part(&resolved) {
                        return Err(Error::new(format!("OPC 検証失敗: メイン文書パーツ {resolved} がパッケージ内に存在しません")));
                    }
                    main_doc_part = Some(resolved);
                } else if !has_part(&resolved) && self.is_changed("_rels/.rels") {
                    return Err(Error::new(format!("OPC 検証失敗: _rels/.rels の参照先 {resolved} が存在しません")));
                }
            }
        }
        let main_doc_part = main_doc_part.ok_or_else(|| Error::new("OPC 検証失敗: _rels/.rels に officeDocument 関係がありません"))?;
        let main_ct = resolve_ct(&main_doc_part)
            .ok_or_else(|| Error::new(format!("OPC 検証失敗: メイン文書パーツ {main_doc_part} の Content-Type がありません")))?;
        // Always verify the primary officeDocument XML part is well-formed (even on freshly opened packages).
        let main_doc_xml = self
            .xml(&main_doc_part)
            .map_err(|e| Error::new(format!("OPC 検証失敗: メイン文書パーツが不正な XML です ({e})")))?;
        if main_doc_xml.root_element().is_none() {
            return Err(Error::new(format!("OPC 検証失敗: メイン文書パーツ {main_doc_part} が空です")));
        }

        // 4. Validate every modified/added part (XML well-formedness & Content-Type coverage).
        let mut original_entry_names: Option<HashSet<&str>> = None;
        for part in &self.parts {
            if part.name == CONTENT_TYPES || part.name.ends_with('/') {
                continue;
            }
            let changed = !matches!(part.content, Content::Original(_));
            if changed {
                if !part.name.ends_with(".rels") && resolve_ct(&part.name).is_none() {
                    return Err(Error::new(format!("OPC 検証失敗: パーツ {} の Content-Type が定義されていません", part.name)));
                }
                let lower = part.name.to_ascii_lowercase();
                if lower.ends_with(".xml") || lower.ends_with(".rels") {
                    // Re-parse serialized bytes to guarantee what is written to ZIP is strictly well-formed XML.
                    let bytes = match &part.content {
                        Content::Xml(doc) => doc.to_bytes(),
                        Content::Bytes(b) => b.to_vec(),
                        Content::Original(_) => unreachable!(),
                    };
                    Document::parse(&bytes).map_err(|e| Error::new(format!("OPC 検証失敗: {} が不正な XML です ({e})", part.name)))?;
                }
            }
            // 5. Validate modified/added `.rels` parts AND check if any removed part broke an untouched `.rels`.
            if part.name.ends_with(".rels") && part.name != "_rels/.rels" {
                let check_rels = changed || self.parts.len() < self.archive.entries().len();
                if !check_rels {
                    continue;
                }
                let Some(source) = source_of_rels(&part.name) else { continue };
                let rels_doc = match self.xml(&part.name) {
                    Ok(d) => d,
                    Err(e) if changed => return Err(Error::new(format!("OPC 検証失敗: {e}"))),
                    Err(e) => {
                        report.warnings.push(format!("{}: {e}", part.name));
                        continue;
                    }
                };
                let Some(rels_root) = rels_doc.root_element().filter(|&r| rels_doc.local_name(r) == "Relationships") else {
                    if changed {
                        return Err(Error::new(format!("OPC 検証失敗: {} のルート要素が <Relationships> ではありません", part.name)));
                    }
                    continue;
                };
                let mut ids: HashSet<String> = HashSet::new();
                for r in rels_doc.children_named(rels_root, "Relationship") {
                    let Some(id) = rels_doc.attr(r, "Id").filter(|s| !s.is_empty()) else {
                        if changed {
                            return Err(Error::new(format!("OPC 検証失敗: {} に Id のない Relationship があります", part.name)));
                        }
                        continue;
                    };
                    if changed && !ids.insert(id.to_string()) {
                        return Err(Error::new(format!("OPC 検証失敗: {} に重複する Id ({id}) があります", part.name)));
                    }
                    let Some(target) = rels_doc.attr(r, "Target") else { continue };
                    let external = rels_doc.attr(r, "TargetMode") == Some("External");
                    if external || target.is_empty() || target.starts_with('#') {
                        continue;
                    }
                    let resolved = resolve(dir_of(&source), target);
                    if !resolved.is_empty() && !has_part(&resolved) {
                        // Distinguish newly broken references (ERROR) from pre-existing legacy broken targets in untouched Office files (warning).
                        let orig_names = original_entry_names.get_or_insert_with(|| {
                            self.archive.entries().iter().map(|e| e.name.as_str()).collect()
                        });
                        let target_existed_before = orig_names.contains(resolved.as_str())
                            || orig_names.iter().any(|n| n.eq_ignore_ascii_case(&resolved));
                        let rel_existed_verbatim = self.original_rel_exists(&part.name, id, target);
                        if target_existed_before || !rel_existed_verbatim {
                            return Err(Error::new(format!(
                                "OPC 検証失敗: {} ({id}) の参照先パーツ {resolved} が存在しません",
                                part.name
                            )));
                        }
                        report.warnings.push(format!("{} ({id}) の元の参照先 {resolved} は元ファイルにも存在しませんでした", part.name));
                    }
                }
            }
        }

        // 6. Macro consistency: macro-free standard OOXML main parts must not retain `vbaProject.bin`.
        let is_macro_free_office_main = main_ct.starts_with("application/vnd.openxmlformats-officedocument.")
            && main_ct.ends_with(".main+xml");
        if is_macro_free_office_main {
            if let Some(vba) = self.parts.iter().find(|p| p.name.rsplit('/').next().is_some_and(|b| b.eq_ignore_ascii_case("vbaProject.bin"))) {
                return Err(Error::new(format!(
                    "OPC 検証失敗: マクロなし形式 ({main_ct}) に {} が残っています",
                    vba.name
                )));
            }
        }

        Ok(report)
    }

    fn original_rel_exists(&self, rels_part: &str, id: &str, target: &str) -> bool {
        let Some(entry) = self.archive.entries().iter().find(|e| e.name == rels_part) else {
            return false;
        };
        let Ok(bytes) = self.archive.read(entry) else { return false };
        let Ok(doc) = Document::parse(&bytes) else { return false };
        let Some(root) = doc.root_element() else { return false };
        doc.children_named(root, "Relationship")
            .any(|r| doc.attr(r, "Id") == Some(id) && doc.attr(r, "Target") == Some(target))
    }

    // ----- Saving ---------------------------------------------------------

    /// The package as a ZIP archive.
    pub fn save(&self, options: SaveOptions) -> Result<Vec<u8>, Error> {
        let mut writer = Writer::new();
        writer.set_comment(self.archive.comment());
        for part in &self.parts {
            match &part.content {
                Content::Original(i) if options.regenerate_xml && is_xml_name(&part.name) => {
                    let entry = self.entry(*i);
                    let bytes = self.archive.read(entry)?;
                    match Document::parse(&bytes) {
                        Ok(doc) => writer.add(&part.name, part.meta, &doc.to_bytes_regenerated())?,
                        // Not well-formed (Excel's VML is not always): kept as it was.
                        Err(_) => writer.copy(&self.archive, entry)?,
                    }
                }
                Content::Original(i) => writer.copy(&self.archive, self.entry(*i))?,
                Content::Bytes(bytes) => writer.add(&part.name, part.meta, bytes)?,
                Content::Xml(doc) => {
                    let bytes = if options.regenerate_xml { doc.to_bytes_regenerated() } else { doc.to_bytes() };
                    writer.add(&part.name, part.meta, &bytes)?;
                }
            }
        }
        writer.finish()
    }
}

/// Whether a part with this name holds XML (by extension; content types
/// such as `…+xml` are always so named in Office files).
pub fn is_xml_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".xml") || lower.ends_with(".rels") || lower.ends_with(".vml")
}

/// The prefix (with its colon, or "") to name a new child of `parent` in
/// `namespace`.
fn element_prefix(doc: &Document, parent: NodeId, namespace: &str) -> String {
    match doc.lookup_prefix(parent, namespace) {
        Some(p) if p.is_empty() => String::new(),
        Some(p) => format!("{p}:"),
        None => String::new(),
    }
}

/// Inverse of [`relationships_part`]: returns the source part name for a `.rels` path.
fn source_of_rels(rels_name: &str) -> Option<String> {
    if rels_name == "_rels/.rels" {
        return Some(String::new());
    }
    let stem = rels_name.strip_suffix(".rels")?;
    if let Some((dir, file)) = stem.rsplit_once("/_rels/") {
        Some(format!("{dir}/{file}"))
    } else if let Some(file) = stem.strip_prefix("_rels/") {
        Some(file.to_string())
    } else {
        None
    }
}

fn percent_decode(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// The relationships part of `source` ("" for the package's own).
pub fn relationships_part(source: &str) -> String {
    match source.rfind('/') {
        Some(i) => format!("{}/_rels/{}.rels", &source[..i], &source[i + 1..]),
        None => format!("_rels/{source}.rels"),
    }
}

fn dir_of(part: &str) -> &str {
    part.rfind('/').map_or("", |i| &part[..i])
}

/// Resolve a relationship target against the directory of its source part.
pub fn resolve(dir: &str, target: &str) -> String {
    let target = target.split(['#', '?']).next().unwrap_or(target);
    let mut segments: Vec<&str> = Vec::new();
    let joined;
    let path = if let Some(absolute) = target.strip_prefix('/') {
        absolute
    } else if dir.is_empty() {
        target
    } else {
        joined = format!("{dir}/{target}");
        &joined
    };
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            s => segments.push(s),
        }
    }
    segments.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let mut w = Writer::new();
        w.add(CONTENT_TYPES, EntryMeta::new(), br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="doc"/></Types>"#).unwrap();
        w.add("_rels/.rels", EntryMeta::new(), br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="t/officeDocument" Target="word/document.xml"/></Relationships>"#).unwrap();
        w.add("word/document.xml", EntryMeta { time: 7, ..EntryMeta::new() }, b"<w:document xmlns:w=\"urn:w\"><w:body><w:t>a</w:t></w:body></w:document>").unwrap();
        w.add("word/media/image1.png", EntryMeta::new(), b"\x89PNG....").unwrap();
        w.finish().unwrap()
    }

    #[test]
    fn untouched_package_saves_identical() {
        let data = sample();
        let package = Package::open(data.clone()).unwrap();
        assert_eq!(package.save(SaveOptions::default()).unwrap(), data);
    }

    #[test]
    fn regenerated_package_keeps_every_part() {
        let data = sample();
        let package = Package::open(data).unwrap();
        let again = Package::open(package.save(SaveOptions { regenerate_xml: true }).unwrap()).unwrap();
        assert_eq!(again.names().collect::<Vec<_>>(), package.names().collect::<Vec<_>>());
        assert_eq!(again.read("word/media/image1.png").unwrap(), b"\x89PNG....");
    }

    #[test]
    fn changed_part_is_written_and_others_copied() {
        let mut package = Package::open(sample()).unwrap();
        let doc = package.xml_mut("word/document.xml").unwrap();
        let t = doc.descendants(Document::ROOT).into_iter().find(|&n| doc.local_name(n) == "t").unwrap();
        doc.set_text(t, "b");
        let saved = Package::open(package.save(SaveOptions::default()).unwrap()).unwrap();
        assert_eq!(saved.read("word/document.xml").unwrap(), b"<w:document xmlns:w=\"urn:w\"><w:body><w:t>b</w:t></w:body></w:document>");
        assert!(!saved.is_changed("word/document.xml"));
    }

    #[test]
    fn content_types_and_relationships() {
        let mut package = Package::open(sample()).unwrap();
        assert_eq!(package.content_type("word/document.xml").unwrap().as_deref(), Some("doc"));
        assert_eq!(package.content_type("word/styles.xml").unwrap().as_deref(), Some("application/xml"));
        package.set_bytes("word/styles.xml", &b"<w:styles xmlns:w=\"urn:w\"/>"[..]);
        package.set_override("word/styles.xml", "styles").unwrap();
        let id = package.add_relationship("word/document.xml", "t/styles", "styles.xml", false).unwrap();
        assert_eq!(id, "rId1");
        let rels = package.relationships("word/document.xml").unwrap();
        assert_eq!(rels[0].target_part("word/document.xml").as_deref(), Some("word/styles.xml"));
        let saved = Package::open(package.save(SaveOptions::default()).unwrap()).unwrap();
        assert_eq!(saved.content_type("word/styles.xml").unwrap().as_deref(), Some("styles"));
        assert_eq!(saved.relationships("word/document.xml").unwrap().len(), 1);
        let id2 = package.add_relationship("", "t/x", "x.xml", false).unwrap();
        assert_eq!(id2, "rId2");
    }

    #[test]
    fn resolves_targets() {
        assert_eq!(resolve("ppt/slides", "../media/image1.png"), "ppt/media/image1.png");
        assert_eq!(resolve("", "ppt/presentation.xml"), "ppt/presentation.xml");
        assert_eq!(resolve("ppt/slides", "/ppt/theme/theme1.xml"), "ppt/theme/theme1.xml");
        assert_eq!(relationships_part("ppt/slides/slide1.xml"), "ppt/slides/_rels/slide1.xml.rels");
        assert_eq!(relationships_part(""), "_rels/.rels");
    }

    #[test]
    fn validate_accepts_valid_package_and_rejects_corruption() {
        let pkg = Package::open(sample()).unwrap();
        assert!(pkg.validate().unwrap().warnings.is_empty());

        // 1. Dangling internal relationship added by edits must be rejected.
        let mut dangling = Package::open(sample()).unwrap();
        dangling.add_relationship("word/document.xml", "t/missing", "media/does_not_exist.png", false).unwrap();
        assert!(dangling.validate().is_err(), "dangling internal relationship must fail validation");

        // 2. Removing a referenced part without removing its relationship must be rejected.
        let mut broken = Package::open(sample()).unwrap();
        broken.add_relationship("word/document.xml", "t/image", "media/image1.png", false).unwrap();
        assert!(broken.validate().is_ok());
        broken.remove("word/media/image1.png");
        assert!(broken.validate().is_err(), "removing referenced media part must fail validation");

        // 3. Malformed XML written into a modified XML part must be rejected.
        let mut bad_xml = Package::open(sample()).unwrap();
        bad_xml.set_bytes("word/document.xml", &b"<w:document><w:body>"[..]);
        assert!(bad_xml.validate().is_err(), "malformed XML must fail validation");

        // 4. Added part with no Content-Type (unknown extension, no Override) must be rejected.
        let mut no_ct = Package::open(sample()).unwrap();
        no_ct.set_bytes("word/custom.unknownext", &b"payload"[..]);
        assert!(no_ct.validate().is_err(), "missing Content-Type for added part must fail validation");

        // 5. Macro-free main Content-Type with leftover vbaProject.bin must be rejected.
        let mut bad_macro = Package::open(sample()).unwrap();
        bad_macro.set_override("word/document.xml", "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml").unwrap();
        bad_macro.set_bytes("word/vbaProject.bin", &b"vba"[..]);
        bad_macro.set_override("word/vbaProject.bin", "application/vnd.ms-office.vbaProject").unwrap();
        assert!(bad_macro.validate().is_err(), "vbaProject.bin inside macro-free document must fail validation");
    }
}
