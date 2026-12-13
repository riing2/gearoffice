// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Safe Object-Aware Incremental PDF Mutation & Transactional Save (`gear-pdf` 1.0, §7, §8).
//!
//! Pipeline:
//! Source identity snapshot -> `PdfChangeset` -> Object-aware COS updates appended as a valid
//! ISO 32000 incremental revision (`xref` + `trailer /Prev` + `startxref` + `%%EOF`) into an
//! isolated staging file -> Full re-parse validation (`PdfDocument::open(&staging_path)`)
//! -> Source conflict recheck -> Atomic replacement (`gear_core::atomic_write::replace_file`).
//!
//! NEVER uses white-rectangle visual overlays to claim content was edited!
//! NEVER silently modifies signed PDFs without explicit `allow_invalidate_signatures`!

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use crate::cos::{CosObject, ObjRef, PdfRect};
use crate::error::PdfError;
use crate::limits::PdfSourceIdentity;
use crate::reader::PdfDocument;
use crate::text::{encode_replacement_text, extract_editable_text_objects};

#[derive(Clone, Debug, PartialEq)]
pub enum PdfMutation {
    RotatePage {
        page_index: usize,
        delta_degrees: i32,
    },
    ReorderPages {
        new_order: Vec<usize>,
    },
    DeletePage {
        page_index: usize,
    },
    SetMetadata {
        title: Option<String>,
        author: Option<String>,
        subject: Option<String>,
    },
    AddTextAnnotation {
        page_index: usize,
        rect: PdfRect,
        contents: String,
    },
    /// Object-aware literal replacement inside a page's actual content stream (NOT an overlay!).
    ReplaceContentStreamLiteral {
        page_index: usize,
        old_literal: String,
        new_literal: String,
    },
    /// Exact object-level text edit by `object_index` inside a page's decoded content stream (§3).
    /// Replaces the true source `Tj` literal bytes — NEVER draws a white rectangle or leaves
    /// original text underneath! Fails with `UnsupportedObjectEdit` if glyph encoding is unsafe.
    EditTextObject {
        page_index: usize,
        object_index: usize,
        new_text: String,
    },
    /// Appends a new real `BT..ET` text object into the page content stream (§4).
    AddText {
        page_index: usize,
        tx: f64,
        ty: f64,
        font_name: String,
        font_size: f64,
        text: String,
    },
    /// Adds a `/Highlight` annotation with `/QuadPoints` and RGB color (§4).
    AddHighlightAnnotation {
        page_index: usize,
        rect: PdfRect,
        contents: Option<String>,
        color_rgb: [f64; 3],
    },
    /// Updates an AcroForm field object's `/V` value (§4).
    SetFormFieldValue {
        field_ref: ObjRef,
        new_value: String,
    },
    /// Inserts a blank page with explicit `/MediaBox` into `/Pages /Kids` (§4).
    InsertBlankPage {
        at_index: usize,
        media_box: PdfRect,
    },
    /// Sets `/CropBox` on the target page (§4).
    CropPage {
        page_index: usize,
        crop_box: PdfRect,
    },
    /// Appends a non-destructive text watermark operator into the page content stream (§4).
    AddWatermark {
        page_index: usize,
        text: String,
        font_size: f64,
    },
    /// Removes an image XObject invocation (`/<name> Do`) from the page content stream (§4).
    RemoveImageXObject {
        page_index: usize,
        xobject_name: String,
    },
}

#[derive(Clone, Debug, Default)]
pub struct PdfChangeset {
    pub mutations: Vec<PdfMutation>,
    pub allow_invalidate_signatures: bool,
}

impl PdfChangeset {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, m: PdfMutation) {
        self.mutations.push(m);
    }

    pub fn is_empty(&self) -> bool {
        self.mutations.is_empty()
    }
}

#[derive(Clone, Debug)]
pub struct PdfSaveReport {
    pub applied_mutations: usize,
    pub incremental_objects_written: usize,
    pub output_bytes: u64,
    pub new_source_identity: PdfSourceIdentity,
}

/// Applies `changeset` as an ISO 32000 incremental update, validates the staged PDF by re-parsing
/// it with `PdfDocument::open`, rechecks source identity, and atomically replaces `dst_path`!
pub fn save_pdf_changeset_transactional(
    src_path: &Path,
    dst_path: &Path,
    changeset: &PdfChangeset,
    expected_identity: Option<&PdfSourceIdentity>,
) -> Result<PdfSaveReport, PdfError> {
    let doc = PdfDocument::open(src_path)?;
    if let Some(expected) = expected_identity {
        if doc.source_identity != *expected {
            return Err(PdfError::SourceConflict(format!(
                "{} changed externally since it was opened",
                src_path.display()
            )));
        }
    }
    if doc.capabilities.has_digital_signatures
        && !changeset.is_empty()
        && !changeset.allow_invalidate_signatures
    {
        return Err(PdfError::SignedDocumentModificationBlocked);
    }

    let mut updated_objects: BTreeMap<u32, CosObject> = BTreeMap::new();
    let mut next_obj_num = doc.trailer_size.max(
        doc.xref_offsets
            .keys()
            .copied()
            .max()
            .unwrap_or(0)
            .saturating_add(1),
    );
    let mut new_info_ref = doc.info_ref;

    for m in &changeset.mutations {
        match m {
            PdfMutation::RotatePage {
                page_index,
                delta_degrees,
            } => {
                let page_entry = doc.pages.get(*page_index).ok_or_else(|| {
                    PdfError::MutationOutOfRange(format!("page {page_index} out of range"))
                })?;
                let mut page_obj = updated_objects
                    .get(&page_entry.page_ref.obj_num)
                    .cloned()
                    .unwrap_or(doc.read_object(page_entry.page_ref)?);
                let new_rot = (page_entry.rotate_degrees + delta_degrees).rem_euclid(360);
                set_dict_entry(&mut page_obj, "Rotate", CosObject::Integer(new_rot as i64));
                updated_objects.insert(page_entry.page_ref.obj_num, page_obj);
            }
            PdfMutation::ReorderPages { new_order } => {
                let pages_ref = doc.pages_root_ref.ok_or_else(|| {
                    PdfError::Malformed("PDF missing /Pages root object".to_string())
                })?;
                if new_order.len() != doc.pages.len() {
                    return Err(PdfError::MutationOutOfRange(
                        "ReorderPages length must match total page count".to_string(),
                    ));
                }
                let mut kids = Vec::with_capacity(new_order.len());
                for &idx in new_order {
                    let p = doc.pages.get(idx).ok_or_else(|| {
                        PdfError::MutationOutOfRange(format!("page index {idx} out of range"))
                    })?;
                    kids.push(CosObject::Reference(p.page_ref));
                }
                let mut pages_obj = updated_objects
                    .get(&pages_ref.obj_num)
                    .cloned()
                    .unwrap_or(doc.read_object(pages_ref)?);
                set_dict_entry(&mut pages_obj, "Kids", CosObject::Array(kids));
                set_dict_entry(
                    &mut pages_obj,
                    "Count",
                    CosObject::Integer(new_order.len() as i64),
                );
                updated_objects.insert(pages_ref.obj_num, pages_obj);
            }
            PdfMutation::DeletePage { page_index } => {
                let pages_ref = doc.pages_root_ref.ok_or_else(|| {
                    PdfError::Malformed("PDF missing /Pages root object".to_string())
                })?;
                if *page_index >= doc.pages.len() || doc.pages.len() <= 1 {
                    return Err(PdfError::MutationOutOfRange(format!(
                        "cannot delete page {page_index} (page count = {})",
                        doc.pages.len()
                    )));
                }
                let kids: Vec<CosObject> = doc
                    .pages
                    .iter()
                    .enumerate()
                    .filter(|&(i, _)| i != *page_index)
                    .map(|(_, p)| CosObject::Reference(p.page_ref))
                    .collect();
                let mut pages_obj = updated_objects
                    .get(&pages_ref.obj_num)
                    .cloned()
                    .unwrap_or(doc.read_object(pages_ref)?);
                set_dict_entry(&mut pages_obj, "Count", CosObject::Integer(kids.len() as i64));
                set_dict_entry(&mut pages_obj, "Kids", CosObject::Array(kids));
                updated_objects.insert(pages_ref.obj_num, pages_obj);
            }
            PdfMutation::SetMetadata {
                title,
                author,
                subject,
            } => {
                let iref = match new_info_ref {
                    Some(r) => r,
                    None => {
                        let r = ObjRef {
                            obj_num: next_obj_num,
                            gen_num: 0,
                        };
                        next_obj_num += 1;
                        new_info_ref = Some(r);
                        r
                    }
                };
                let mut info_obj = updated_objects
                    .get(&iref.obj_num)
                    .cloned()
                    .or_else(|| doc.read_object(iref).ok())
                    .unwrap_or_else(|| CosObject::Dict(Vec::new()));
                if let Some(t) = title {
                    set_dict_entry(&mut info_obj, "Title", CosObject::LiteralString(t.as_bytes().to_vec()));
                }
                if let Some(a) = author {
                    set_dict_entry(&mut info_obj, "Author", CosObject::LiteralString(a.as_bytes().to_vec()));
                }
                if let Some(s) = subject {
                    set_dict_entry(&mut info_obj, "Subject", CosObject::LiteralString(s.as_bytes().to_vec()));
                }
                updated_objects.insert(iref.obj_num, info_obj);
            }
            PdfMutation::AddTextAnnotation {
                page_index,
                rect,
                contents,
            } => {
                let page_entry = doc.pages.get(*page_index).ok_or_else(|| {
                    PdfError::MutationOutOfRange(format!("page {page_index} out of range"))
                })?;
                let annot_num = next_obj_num;
                next_obj_num += 1;
                let annot_obj = CosObject::Dict(vec![
                    ("Type".to_string(), CosObject::Name("Annot".to_string())),
                    ("Subtype".to_string(), CosObject::Name("Text".to_string())),
                    (
                        "Rect".to_string(),
                        CosObject::Array(vec![
                            CosObject::Real(rect.llx),
                            CosObject::Real(rect.lly),
                            CosObject::Real(rect.urx),
                            CosObject::Real(rect.ury),
                        ]),
                    ),
                    (
                        "Contents".to_string(),
                        CosObject::LiteralString(contents.as_bytes().to_vec()),
                    ),
                ]);
                updated_objects.insert(annot_num, annot_obj);

                let mut page_obj = updated_objects
                    .get(&page_entry.page_ref.obj_num)
                    .cloned()
                    .unwrap_or(doc.read_object(page_entry.page_ref)?);
                let mut annots = page_obj
                    .dict_get("Annots")
                    .and_then(CosObject::as_array)
                    .map(|a| a.to_vec())
                    .unwrap_or_default();
                annots.push(CosObject::Reference(ObjRef {
                    obj_num: annot_num,
                    gen_num: 0,
                }));
                set_dict_entry(&mut page_obj, "Annots", CosObject::Array(annots));
                updated_objects.insert(page_entry.page_ref.obj_num, page_obj);
            }
            PdfMutation::ReplaceContentStreamLiteral {
                page_index,
                old_literal,
                new_literal,
            } => {
                let page_entry = doc.pages.get(*page_index).ok_or_else(|| {
                    PdfError::MutationOutOfRange(format!("page {page_index} out of range"))
                })?;
                let Some(&content_ref) = page_entry.content_refs.first() else {
                    return Err(PdfError::MutationOutOfRange(format!(
                        "page {page_index} has no content stream"
                    )));
                };
                let decoded = doc.decode_page_content_stream(*page_index)?;
                let text = String::from_utf8_lossy(&decoded).into_owned();
                let needle = format!("({})", escape_pdf_literal(old_literal));
                if !text.contains(&needle) {
                    return Err(PdfError::MutationOutOfRange(format!(
                        "literal '{old_literal}' not found in page {page_index} content stream"
                    )));
                }
                let replaced = text.replacen(
                    &needle,
                    &format!("({})", escape_pdf_literal(new_literal)),
                    1,
                );
                let new_bytes = replaced.into_bytes();
                let stream_obj = CosObject::Stream {
                    dict: vec![(
                        "Length".to_string(),
                        CosObject::Integer(new_bytes.len() as i64),
                    )],
                    raw_data: new_bytes,
                };
                updated_objects.insert(content_ref.obj_num, stream_obj);
            }
            PdfMutation::EditTextObject {
                page_index,
                object_index,
                new_text,
            } => {
                let page_entry = doc.pages.get(*page_index).ok_or_else(|| {
                    PdfError::MutationOutOfRange(format!("page {page_index} out of range"))
                })?;
                let Some(&content_ref) = page_entry.content_refs.first() else {
                    return Err(PdfError::UnsupportedObjectEdit(format!(
                        "page {page_index} has no editable content stream"
                    )));
                };
                let encoded = encode_replacement_text(new_text, None)
                    .map_err(PdfError::UnsupportedObjectEdit)?;
                let decoded = current_page_stream_bytes(&doc, &updated_objects, *page_index, content_ref)?;
                let objects = extract_editable_text_objects(&decoded, None);
                let target = objects.get(*object_index).ok_or_else(|| {
                    PdfError::MutationOutOfRange(format!(
                        "text object {object_index} not found on page {page_index}"
                    ))
                })?;
                if !target.is_safely_editable {
                    return Err(PdfError::UnsupportedObjectEdit(
                        target
                            .edit_block_reason
                            .clone()
                            .unwrap_or_else(|| "glyph mapping is incomplete".to_string()),
                    ));
                }
                let mut literal = Vec::with_capacity(encoded.len() + 4);
                literal.push(b'(');
                for &b in &encoded {
                    if matches!(b, b'(' | b')' | b'\\') {
                        literal.push(b'\\');
                    }
                    literal.push(b);
                }
                literal.push(b')');
                let mut patched = decoded;
                patched.splice(target.operand_byte_range.clone(), literal);
                updated_objects.insert(
                    content_ref.obj_num,
                    CosObject::Stream {
                        dict: vec![(
                            "Length".to_string(),
                            CosObject::Integer(patched.len() as i64),
                        )],
                        raw_data: patched,
                    },
                );
            }
            PdfMutation::AddText {
                page_index,
                tx,
                ty,
                font_name,
                font_size,
                text,
            } => {
                let page_entry = doc.pages.get(*page_index).ok_or_else(|| {
                    PdfError::MutationOutOfRange(format!("page {page_index} out of range"))
                })?;
                let Some(&content_ref) = page_entry.content_refs.first() else {
                    return Err(PdfError::MutationOutOfRange(format!(
                        "page {page_index} has no content stream"
                    )));
                };
                let encoded = encode_replacement_text(text, None)
                    .map_err(PdfError::UnsupportedObjectEdit)?;
                let mut patched =
                    current_page_stream_bytes(&doc, &updated_objects, *page_index, content_ref)?;
                let escaped = escape_pdf_literal(&String::from_utf8_lossy(&encoded));
                let snippet = format!(
                    "\nBT\n/{font_name} {font_size} Tf\n{tx} {ty} Td\n({escaped}) Tj\nET\n"
                );
                patched.extend_from_slice(snippet.as_bytes());
                updated_objects.insert(
                    content_ref.obj_num,
                    CosObject::Stream {
                        dict: vec![(
                            "Length".to_string(),
                            CosObject::Integer(patched.len() as i64),
                        )],
                        raw_data: patched,
                    },
                );
            }
            PdfMutation::AddHighlightAnnotation {
                page_index,
                rect,
                contents,
                color_rgb,
            } => {
                let page_entry = doc.pages.get(*page_index).ok_or_else(|| {
                    PdfError::MutationOutOfRange(format!("page {page_index} out of range"))
                })?;
                let annot_num = next_obj_num;
                next_obj_num += 1;
                let mut entries = vec![
                    ("Type".to_string(), CosObject::Name("Annot".to_string())),
                    (
                        "Subtype".to_string(),
                        CosObject::Name("Highlight".to_string()),
                    ),
                    (
                        "Rect".to_string(),
                        CosObject::Array(vec![
                            CosObject::Real(rect.llx),
                            CosObject::Real(rect.lly),
                            CosObject::Real(rect.urx),
                            CosObject::Real(rect.ury),
                        ]),
                    ),
                    (
                        "QuadPoints".to_string(),
                        CosObject::Array(vec![
                            CosObject::Real(rect.llx),
                            CosObject::Real(rect.ury),
                            CosObject::Real(rect.urx),
                            CosObject::Real(rect.ury),
                            CosObject::Real(rect.llx),
                            CosObject::Real(rect.lly),
                            CosObject::Real(rect.urx),
                            CosObject::Real(rect.lly),
                        ]),
                    ),
                    (
                        "C".to_string(),
                        CosObject::Array(vec![
                            CosObject::Real(color_rgb[0]),
                            CosObject::Real(color_rgb[1]),
                            CosObject::Real(color_rgb[2]),
                        ]),
                    ),
                ];
                if let Some(c) = contents {
                    entries.push((
                        "Contents".to_string(),
                        CosObject::LiteralString(c.as_bytes().to_vec()),
                    ));
                }
                updated_objects.insert(annot_num, CosObject::Dict(entries));
                let mut page_obj = updated_objects
                    .get(&page_entry.page_ref.obj_num)
                    .cloned()
                    .unwrap_or(doc.read_object(page_entry.page_ref)?);
                let mut annots = page_obj
                    .dict_get("Annots")
                    .and_then(CosObject::as_array)
                    .map(|a| a.to_vec())
                    .unwrap_or_default();
                annots.push(CosObject::Reference(ObjRef {
                    obj_num: annot_num,
                    gen_num: 0,
                }));
                set_dict_entry(&mut page_obj, "Annots", CosObject::Array(annots));
                updated_objects.insert(page_entry.page_ref.obj_num, page_obj);
            }
            PdfMutation::SetFormFieldValue {
                field_ref,
                new_value,
            } => {
                let mut field_obj = updated_objects
                    .get(&field_ref.obj_num)
                    .cloned()
                    .unwrap_or(doc.read_object(*field_ref)?);
                set_dict_entry(
                    &mut field_obj,
                    "V",
                    CosObject::LiteralString(new_value.as_bytes().to_vec()),
                );
                updated_objects.insert(field_ref.obj_num, field_obj);
            }
            PdfMutation::InsertBlankPage {
                at_index,
                media_box,
            } => {
                let pages_ref = doc.pages_root_ref.ok_or_else(|| {
                    PdfError::Malformed("PDF missing /Pages root object".to_string())
                })?;
                let content_num = next_obj_num;
                next_obj_num += 1;
                let page_num = next_obj_num;
                next_obj_num += 1;
                updated_objects.insert(
                    content_num,
                    CosObject::Stream {
                        dict: vec![("Length".to_string(), CosObject::Integer(0))],
                        raw_data: Vec::new(),
                    },
                );
                updated_objects.insert(
                    page_num,
                    CosObject::Dict(vec![
                        ("Type".to_string(), CosObject::Name("Page".to_string())),
                        ("Parent".to_string(), CosObject::Reference(pages_ref)),
                        (
                            "MediaBox".to_string(),
                            CosObject::Array(vec![
                                CosObject::Real(media_box.llx),
                                CosObject::Real(media_box.lly),
                                CosObject::Real(media_box.urx),
                                CosObject::Real(media_box.ury),
                            ]),
                        ),
                        (
                            "Contents".to_string(),
                            CosObject::Reference(ObjRef {
                                obj_num: content_num,
                                gen_num: 0,
                            }),
                        ),
                    ]),
                );
                let mut pages_obj = updated_objects
                    .get(&pages_ref.obj_num)
                    .cloned()
                    .unwrap_or(doc.read_object(pages_ref)?);
                let mut kids: Vec<CosObject> = doc
                    .pages
                    .iter()
                    .map(|p| CosObject::Reference(p.page_ref))
                    .collect();
                let insert_pos = (*at_index).min(kids.len());
                kids.insert(
                    insert_pos,
                    CosObject::Reference(ObjRef {
                        obj_num: page_num,
                        gen_num: 0,
                    }),
                );
                set_dict_entry(&mut pages_obj, "Count", CosObject::Integer(kids.len() as i64));
                set_dict_entry(&mut pages_obj, "Kids", CosObject::Array(kids));
                updated_objects.insert(pages_ref.obj_num, pages_obj);
            }
            PdfMutation::CropPage {
                page_index,
                crop_box,
            } => {
                let page_entry = doc.pages.get(*page_index).ok_or_else(|| {
                    PdfError::MutationOutOfRange(format!("page {page_index} out of range"))
                })?;
                let mut page_obj = updated_objects
                    .get(&page_entry.page_ref.obj_num)
                    .cloned()
                    .unwrap_or(doc.read_object(page_entry.page_ref)?);
                set_dict_entry(
                    &mut page_obj,
                    "CropBox",
                    CosObject::Array(vec![
                        CosObject::Real(crop_box.llx),
                        CosObject::Real(crop_box.lly),
                        CosObject::Real(crop_box.urx),
                        CosObject::Real(crop_box.ury),
                    ]),
                );
                updated_objects.insert(page_entry.page_ref.obj_num, page_obj);
            }
            PdfMutation::AddWatermark {
                page_index,
                text,
                font_size,
            } => {
                let page_entry = doc.pages.get(*page_index).ok_or_else(|| {
                    PdfError::MutationOutOfRange(format!("page {page_index} out of range"))
                })?;
                let Some(&content_ref) = page_entry.content_refs.first() else {
                    return Err(PdfError::MutationOutOfRange(format!(
                        "page {page_index} has no content stream"
                    )));
                };
                let encoded = encode_replacement_text(text, None)
                    .map_err(PdfError::UnsupportedObjectEdit)?;
                let mut patched =
                    current_page_stream_bytes(&doc, &updated_objects, *page_index, content_ref)?;
                let escaped = escape_pdf_literal(&String::from_utf8_lossy(&encoded));
                let cx = page_entry.media_box.width_pt() * 0.25;
                let cy = page_entry.media_box.height_pt() * 0.45;
                let snippet = format!(
                    "\nq\n0.75 0.75 0.75 rg\nBT\n/F1 {font_size} Tf\n0.707 0.707 -0.707 0.707 {cx:.1} {cy:.1} Tm\n({escaped}) Tj\nET\nQ\n"
                );
                patched.extend_from_slice(snippet.as_bytes());
                updated_objects.insert(
                    content_ref.obj_num,
                    CosObject::Stream {
                        dict: vec![(
                            "Length".to_string(),
                            CosObject::Integer(patched.len() as i64),
                        )],
                        raw_data: patched,
                    },
                );
            }
            PdfMutation::RemoveImageXObject {
                page_index,
                xobject_name,
            } => {
                let page_entry = doc.pages.get(*page_index).ok_or_else(|| {
                    PdfError::MutationOutOfRange(format!("page {page_index} out of range"))
                })?;
                let Some(&content_ref) = page_entry.content_refs.first() else {
                    return Err(PdfError::MutationOutOfRange(format!(
                        "page {page_index} has no content stream"
                    )));
                };
                let decoded =
                    current_page_stream_bytes(&doc, &updated_objects, *page_index, content_ref)?;
                let text = String::from_utf8_lossy(&decoded).into_owned();
                let op = format!("/{xobject_name} Do");
                if !text.contains(&op) {
                    return Err(PdfError::MutationOutOfRange(format!(
                        "image XObject operator '{op}' not found on page {page_index}"
                    )));
                }
                let replaced = text.replace(&op, "");
                let new_bytes = replaced.into_bytes();
                updated_objects.insert(
                    content_ref.obj_num,
                    CosObject::Stream {
                        dict: vec![(
                            "Length".to_string(),
                            CosObject::Integer(new_bytes.len() as i64),
                        )],
                        raw_data: new_bytes,
                    },
                );
            }
        }
    }

    // Build staging file = verbatim original bytes + ISO 32000 incremental update!
    let staging_path = dst_path.with_extension(format!("staging.gearpdf.{}", std::process::id()));
    let mut out = doc.raw_bytes().to_vec();
    if !out.ends_with(b"\n") {
        out.push(b'\n');
    }

    let mut new_offsets: BTreeMap<u32, u64> = BTreeMap::new();
    for (&obj_num, obj) in &updated_objects {
        new_offsets.insert(obj_num, out.len() as u64);
        write!(out, "{obj_num} 0 obj\n")?;
        serialize_cos(&mut out, obj)?;
        out.extend_from_slice(b"\nendobj\n");
    }

    let new_xref_off = out.len() as u64;
    out.extend_from_slice(b"xref\n");
    for (&obj_num, &off) in &new_offsets {
        write!(out, "{obj_num} 1\n{off:010} 00000 n \n")?;
    }

    let final_size = next_obj_num.max(doc.trailer_size);
    write!(
        out,
        "trailer\n<< /Size {final_size} /Root {} {} R /Prev {}",
        doc.root_ref.obj_num, doc.root_ref.gen_num, doc.startxref_offset
    )?;
    if let Some(iref) = new_info_ref {
        write!(out, " /Info {} {} R", iref.obj_num, iref.gen_num)?;
    }
    write!(out, " >>\nstartxref\n{new_xref_off}\n%%EOF\n")?;

    {
        let mut f = std::fs::File::create(&staging_path)?;
        f.write_all(&out)?;
        f.sync_all()?;
    }

    // Validate staged PDF by re-parsing it BEFORE atomic replacement!
    if let Err(e) = PdfDocument::open(&staging_path) {
        let _ = std::fs::remove_file(&staging_path);
        return Err(PdfError::ValidationFailed(format!(
            "staged incremental PDF failed re-parse validation: {e}"
        )));
    }

    // Recheck source conflict immediately before atomic replacement!
    if let Ok(now_id) = PdfSourceIdentity::capture(src_path) {
        if now_id != doc.source_identity {
            let _ = std::fs::remove_file(&staging_path);
            return Err(PdfError::SourceConflict(
                "source PDF changed on disk during save".to_string(),
            ));
        }
    }

    if let Err(err) = gear_core::atomic_write::replace_file(&staging_path, dst_path) {
        let _ = std::fs::remove_file(&staging_path);
        return Err(PdfError::Io(err));
    }

    let new_source_identity = PdfSourceIdentity::capture(dst_path)?;
    Ok(PdfSaveReport {
        applied_mutations: changeset.mutations.len(),
        incremental_objects_written: updated_objects.len(),
        output_bytes: out.len() as u64,
        new_source_identity,
    })
}

fn current_page_stream_bytes(
    doc: &PdfDocument,
    updated_objects: &BTreeMap<u32, CosObject>,
    page_index: usize,
    content_ref: ObjRef,
) -> Result<Vec<u8>, PdfError> {
    if let Some(CosObject::Stream { raw_data, .. }) = updated_objects.get(&content_ref.obj_num) {
        return Ok(raw_data.clone());
    }
    doc.decode_page_content_stream(page_index)
}

pub(crate) fn serialize_cos_public(out: &mut Vec<u8>, obj: &CosObject) -> std::io::Result<()> {
    serialize_cos(out, obj)
}

fn set_dict_entry(obj: &mut CosObject, key: &str, val: CosObject) {
    if let CosObject::Dict(entries) | CosObject::Stream { dict: entries, .. } = obj {
        if let Some((_, existing)) = entries.iter_mut().find(|(k, _)| k == key) {
            *existing = val;
        } else {
            entries.push((key.to_string(), val));
        }
    }
}

fn escape_pdf_literal(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            _ => out.push(ch),
        }
    }
    out
}

fn serialize_cos(out: &mut Vec<u8>, obj: &CosObject) -> std::io::Result<()> {
    match obj {
        CosObject::Null => out.extend_from_slice(b"null"),
        CosObject::Bool(b) => out.extend_from_slice(if *b { b"true" } else { b"false" }),
        CosObject::Integer(v) => write!(out, "{v}")?,
        CosObject::Real(v) => write!(out, "{v}")?,
        CosObject::Name(n) => write!(out, "/{n}")?,
        CosObject::LiteralString(b) => {
            out.push(b'(');
            for &byte in b {
                if matches!(byte, b'(' | b')' | b'\\') {
                    out.push(b'\\');
                }
                out.push(byte);
            }
            out.push(b')');
        }
        CosObject::HexString(b) => {
            out.push(b'<');
            out.extend_from_slice(b);
            out.push(b'>');
        }
        CosObject::Array(items) => {
            out.push(b'[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(b' ');
                }
                serialize_cos(out, item)?;
            }
            out.push(b']');
        }
        CosObject::Dict(entries) => {
            out.extend_from_slice(b"<<");
            for (k, v) in entries {
                write!(out, " /{k} ")?;
                serialize_cos(out, v)?;
            }
            out.extend_from_slice(b" >>");
        }
        CosObject::Stream { dict, raw_data } => {
            out.extend_from_slice(b"<<");
            for (k, v) in dict {
                write!(out, " /{k} ")?;
                serialize_cos(out, v)?;
            }
            out.extend_from_slice(b" >>\nstream\n");
            out.extend_from_slice(raw_data);
            out.extend_from_slice(b"\nendstream");
        }
        CosObject::Reference(r) => write!(out, "{} {} R", r.obj_num, r.gen_num)?,
    }
    Ok(())
}
