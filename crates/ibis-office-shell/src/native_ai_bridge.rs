// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice contributors.
//! GearAI Native 2.0 Shell Bridge (`native_ai_bridge.rs`, §§2–10).
//!
//! Executes validated, revision-pinned, undoable native AI commands directly against:
//! - `gear_writer::NativeWordSession` (Writer AI, §4)
//! - `crate::native_pdf::NativePdfRuntime` (opt-in PDF AI, §7 — never fakes object edits!)
//!
//! ZERO `ibis-doc-model` mutation coupling on native paths!
//! NEVER reports `VerifiedToolResult::VerifiedSuccess` unless the mutation actually applied
//! and advanced the document revision!

#[cfg(not(target_family = "wasm"))]
use gear_ai_router::{PdfNativeAiCommand, WriterNativeAiCommand};
#[cfg(not(target_family = "wasm"))]
use gear_ai_transport::{
    DocumentTransactionReceipt, ValidatedCommand, VerifiedToolResult,
};
#[cfg(not(target_family = "wasm"))]
use gear_pdf::{PdfMutation, PdfRect};
#[cfg(not(target_family = "wasm"))]
use gear_pdf_ui::PdfEditOutcome;

/// Executes a validated `PdfNativeAiCommand` against `NativePdfRuntime` (§7, §9).
#[cfg(not(target_family = "wasm"))]
pub fn execute_native_pdf_ai_command(
    rt: &mut crate::native_pdf::NativePdfRuntime,
    validated: &ValidatedCommand<PdfNativeAiCommand>,
) -> VerifiedToolResult {
    let before_rev = rt.session.revision;
    if before_rev != validated.expected_revision {
        return VerifiedToolResult::Rejected {
            reason: format!(
                "PDF document revision mismatch (expected {}, actual {})",
                validated.expected_revision, before_rev
            ),
        };
    }

    match &validated.command {
        PdfNativeAiCommand::SummarizeSelectedPages { page_indices } => {
            let mut total_objs = 0usize;
            for &p in page_indices {
                if let Ok(objs) = rt.viewer.page_text_objects(&rt.session.doc, p, before_rev) {
                    total_objs += objs.len();
                }
            }
            VerifiedToolResult::ReadOnlyResult {
                summary: format!(
                    "Extracted {total_objs} text object(s) across {} authorized PDF page(s)",
                    page_indices.len()
                ),
            }
        }
        PdfNativeAiCommand::FindInSelectedPages {
            page_indices,
            query,
        } => {
            let hits: usize = rt
                .viewer
                .search_text(&rt.session.doc, query, false, 200)
                .into_iter()
                .filter(|h| page_indices.contains(&h.page_index))
                .count();
            VerifiedToolResult::ReadOnlyResult {
                summary: format!("Found {hits} match(es) within authorized PDF page scope"),
            }
        }
        PdfNativeAiCommand::AddNativeAnnotation {
            page_index,
            rect_pt,
            contents,
        } => {
            rt.session.queue_mutation(PdfMutation::AddTextAnnotation {
                page_index: *page_index,
                rect: PdfRect {
                    llx: rect_pt[0],
                    lly: rect_pt[1],
                    urx: rect_pt[2],
                    ury: rect_pt[3],
                },
                contents: contents.clone(),
            });
            for p in rt.session.take_invalidated_pages() {
                rt.viewer.cache.invalidate_page(p);
            }
            let after_rev = rt.session.revision;
            VerifiedToolResult::from_mutation_receipt(DocumentTransactionReceipt {
                transaction_id: format!("pdf_annot_r{after_rev}"),
                undoable: true,
                before_revision: before_rev,
                after_revision: after_rev,
                actually_applied: after_rev > before_rev,
                summary: format!("Added native PDF annotation on page {page_index}"),
            })
        }
        PdfNativeAiCommand::EditNativeTextObject {
            page_index,
            object_index,
            new_text,
        } => match crate::native_pdf::edit_native_pdf_text_object(
            rt,
            *page_index,
            *object_index,
            new_text.clone(),
        ) {
            Ok(PdfEditOutcome::AppliedObjectEdit { revision, .. }) => {
                VerifiedToolResult::from_mutation_receipt(DocumentTransactionReceipt {
                    transaction_id: format!("pdf_obj_edit_r{revision}"),
                    undoable: true,
                    before_revision: before_rev,
                    after_revision: revision,
                    actually_applied: revision > before_rev,
                    summary: format!(
                        "Edited source text object #{object_index} on PDF page {page_index}"
                    ),
                })
            }
            Ok(PdfEditOutcome::RequiresAnnotationMode { reason }) => {
                // §7: NEVER claim object edit if only an annotation/overlay is possible!
                VerifiedToolResult::Rejected {
                    reason: format!(
                        "In-place PDF object edit unsupported ({reason}); use explicit Annotation Mode instead"
                    ),
                }
            }
            Err(e) => VerifiedToolResult::Rejected {
                reason: e.to_string(),
            },
        },
    }
}

/// Validates a `WriterNativeAiCommand` against `NativeWordSession` revision & capability (§4, §9).
#[cfg(not(target_family = "wasm"))]
pub fn validate_native_writer_ai_revision(
    session: &gear_writer::NativeWordSession,
    validated: &ValidatedCommand<WriterNativeAiCommand>,
) -> Result<(), VerifiedToolResult> {
    if session.revision != validated.expected_revision {
        return Err(VerifiedToolResult::Rejected {
            reason: format!(
                "Writer document revision mismatch (expected {}, actual {})",
                validated.expected_revision, session.revision
            ),
        });
    }
    Ok(())
}
