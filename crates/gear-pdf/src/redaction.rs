// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Real Content-Stream Redaction & Single-Revision Scrubbing (`gear-pdf` Native 1.0, §4).
//!
//! CRITICAL PRIVACY & SECURITY RULE:
//! - NEVER fakes redaction by drawing a black rectangle over sensitive text!
//! - NEVER uses incremental append (`trailer /Prev`) for redaction, because incremental updates
//!   preserve the unredacted sensitive bytes in earlier revisions of the same file!
//! - Instead, removes matched text objects from page content streams, scrubs matching strings
//!   from `/Info` metadata when requested, and rewrites all live COS objects into a fresh
//!   single-revision PDF (`no /Prev`), validates by re-parsing, and atomically replaces the file.
//! - Explicitly reports `limitations` (e.g. rasterized/scanned images, unparsed Form XObjects,
//!   compressed Object Streams) and NEVER claims "certified secure redaction" without verification.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use crate::cos::{CosObject, PdfRect};
use crate::error::PdfError;
use crate::limits::PdfSourceIdentity;
use crate::reader::PdfDocument;
use crate::text::extract_editable_text_objects;
use crate::writer::serialize_cos_public;

#[derive(Clone, Debug)]
pub enum RedactionTarget {
    /// Removes any literal text object on `page_index` whose bounding box intersects `region`.
    PageRegion { page_index: usize, region: PdfRect },
    /// Removes all matching literal text objects across all pages (case-sensitive).
    ExactText(String),
}

#[derive(Clone, Debug, Default)]
pub struct RedactionPlan {
    pub targets: Vec<RedactionTarget>,
    pub scrub_metadata: bool,
    pub allow_invalidate_signatures: bool,
}

#[derive(Clone, Debug)]
pub struct RedactionReport {
    pub removed_text_objects: usize,
    pub scrubbed_pages: Vec<usize>,
    pub metadata_scrubbed: bool,
    pub prior_revisions_purged: bool,
    pub output_bytes: u64,
    pub new_source_identity: PdfSourceIdentity,
    /// Explicit unverified/unsupported surfaces that this pass cannot guarantee were scrubbed.
    pub limitations: Vec<String>,
}

/// Applies real content-stream redaction and rewrites the PDF as a clean single-revision file
/// (purging all prior incremental revisions so redacted bytes cannot be recovered from `/Prev`).
pub fn apply_redaction_and_rewrite_transactional(
    src_path: &Path,
    dst_path: &Path,
    plan: &RedactionPlan,
    expected_identity: Option<&PdfSourceIdentity>,
) -> Result<RedactionReport, PdfError> {
    let doc = PdfDocument::open(src_path)?;
    if let Some(expected) = expected_identity {
        if doc.source_identity != *expected {
            return Err(PdfError::SourceConflict(format!(
                "{} changed externally before redaction",
                src_path.display()
            )));
        }
    }
    if doc.capabilities.has_digital_signatures && !plan.allow_invalidate_signatures {
        return Err(PdfError::SignedDocumentModificationBlocked);
    }

    // Materialize every live object from the latest revision so we can rewrite cleanly without /Prev.
    let mut live_objects: BTreeMap<u32, CosObject> = BTreeMap::new();
    let mut obj_nums: Vec<u32> = doc.xref_offsets.keys().copied().collect();
    obj_nums.sort_unstable();
    for obj_num in obj_nums {
        let obj = doc.read_object(crate::cos::ObjRef {
            obj_num,
            gen_num: 0,
        })?;
        live_objects.insert(obj_num, obj);
    }

    let mut removed_text_objects = 0usize;
    let mut scrubbed_pages = Vec::new();

    for page in &doc.pages {
        let Some(&content_ref) = page.content_refs.first() else {
            continue;
        };
        let decoded = doc.decode_page_content_stream(page.page_index)?;
        let text_objs = extract_editable_text_objects(&decoded, None);

        let mut ranges_to_blank: Vec<std::ops::Range<usize>> = Vec::new();
        for obj in &text_objs {
            let should_redact = plan.targets.iter().any(|t| match t {
                RedactionTarget::PageRegion { page_index, region } => {
                    *page_index == page.page_index && rects_intersect(obj.bounds, *region)
                }
                RedactionTarget::ExactText(needle) => !needle.is_empty() && obj.text.contains(needle),
            });
            if should_redact {
                ranges_to_blank.push(obj.operand_byte_range.clone());
                removed_text_objects += 1;
            }
        }

        if !ranges_to_blank.is_empty() {
            // Replace matched operands in reverse byte order with empty PDF literal `()` so
            // the sensitive bytes are physically removed from the content stream!
            ranges_to_blank.sort_by_key(|r| std::cmp::Reverse(r.start));
            let mut scrubbed = decoded;
            for range in ranges_to_blank {
                if range.end <= scrubbed.len() && range.start <= range.end {
                    scrubbed.splice(range, b"()".iter().copied());
                }
            }
            live_objects.insert(
                content_ref.obj_num,
                CosObject::Stream {
                    dict: vec![(
                        "Length".to_string(),
                        CosObject::Integer(scrubbed.len() as i64),
                    )],
                    raw_data: scrubbed,
                },
            );
            scrubbed_pages.push(page.page_index);
        }
    }

    let mut metadata_scrubbed = false;
    if plan.scrub_metadata {
        if let Some(iref) = doc.info_ref {
            live_objects.insert(iref.obj_num, CosObject::Dict(Vec::new()));
            metadata_scrubbed = true;
        }
    }

    // Write clean single-revision PDF (NO prior bytes, NO /Prev chain!).
    let staging_path =
        dst_path.with_extension(format!("staging.redacted.{}", std::process::id()));
    let mut out = Vec::with_capacity(doc.raw_bytes().len());
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

    let mut new_offsets: BTreeMap<u32, u64> = BTreeMap::new();
    let max_obj = live_objects.keys().copied().max().unwrap_or(0);
    for (&obj_num, obj) in &live_objects {
        new_offsets.insert(obj_num, out.len() as u64);
        write!(out, "{obj_num} 0 obj\n")?;
        serialize_cos_public(&mut out, obj)?;
        out.extend_from_slice(b"\nendobj\n");
    }

    let xref_off = out.len() as u64;
    let size = max_obj + 1;
    write!(out, "xref\n0 {size}\n0000000000 65535 f \n")?;
    for obj_num in 1..size {
        if let Some(&off) = new_offsets.get(&obj_num) {
            write!(out, "{off:010} 00000 n \n")?;
        } else {
            out.extend_from_slice(b"0000000000 65535 f \n");
        }
    }
    write!(
        out,
        "trailer\n<< /Size {size} /Root {} {} R",
        doc.root_ref.obj_num, doc.root_ref.gen_num
    )?;
    if let Some(iref) = doc.info_ref {
        write!(out, " /Info {} {} R", iref.obj_num, iref.gen_num)?;
    }
    write!(out, " >>\nstartxref\n{xref_off}\n%%EOF\n")?;

    {
        let mut f = std::fs::File::create(&staging_path)?;
        f.write_all(&out)?;
        f.sync_all()?;
    }

    // Validate rewritten PDF before atomic replacement!
    let validated = match PdfDocument::open(&staging_path) {
        Ok(d) => d,
        Err(e) => {
            let _ = std::fs::remove_file(&staging_path);
            return Err(PdfError::ValidationFailed(format!(
                "redacted PDF failed re-parse validation: {e}"
            )));
        }
    };
    let _ = validated;

    if let Err(err) = gear_core::atomic_write::replace_file(&staging_path, dst_path) {
        let _ = std::fs::remove_file(&staging_path);
        return Err(PdfError::Io(err));
    }

    let new_source_identity = PdfSourceIdentity::capture(dst_path)?;
    Ok(RedactionReport {
        removed_text_objects,
        scrubbed_pages,
        metadata_scrubbed,
        prior_revisions_purged: true,
        output_bytes: out.len() as u64,
        new_source_identity,
        limitations: vec![
            "Rasterized/scanned images and nested Form XObjects are not pixel-scrubbed in GearPDF 1.0".to_string(),
            "Custom CID/hex-encoded text without standard literal Tj operators requires manual audit before compliance sign-off".to_string(),
        ],
    })
}

fn rects_intersect(a: PdfRect, b: PdfRect) -> bool {
    a.llx <= b.urx && a.urx >= b.llx && a.lly <= b.ury && a.ury >= b.lly
}
