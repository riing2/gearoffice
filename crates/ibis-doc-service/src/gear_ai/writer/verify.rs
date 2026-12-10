//! Dedicated Writer Quality Verification & Multi-Category Document Review Engine (§12 & §13).
//!
//! Inspects the REAL `FlowDocument` model (never trusts LLM prose) to detect:
//! - Leaked technical markers (`[SPLIT_SIGN]`, `[/SPLIT_SIGN]`, `||`, `[2col]`)
//! - Duplicate headings / duplicate paragraphs with exact `[P#]` locations
//! - Spelling & spacing anomalies (double spaces, stray spaces before punctuation)
//! - Unfilled placeholders (`[...]`, `___`)
//! - Date consistency vs OS clock
//! - Broken signature layout / Justify anomalies / non-target content preservation

use std::collections::HashMap;

use ibis_doc_model::{Block, FlowDocument};
use serde_json::{Value, json};

use crate::agent::{
    ActionExecutionRecord, ExecutionStatus, PostconditionReport, is_mutation_intent,
    verify_postconditions,
};
use crate::clock::RuntimeClockSnapshot;
use crate::service::Service;
use ibis_formats::Kind;

/// One structured real-location finding emitted by [`review_flow_document`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriterReviewFinding {
    pub category: &'static str,
    pub severity: &'static str,
    pub location: String,
    pub paragraph_index: Option<usize>,
    pub message: String,
    pub excerpt: String,
    pub suggestion: String,
    pub safe_autofix: bool,
}

/// Complete real-location Writer Document Review report (§12).
#[derive(Clone, Debug, Default)]
pub struct WriterDocumentReviewReport {
    pub paragraph_count: usize,
    pub table_count: usize,
    pub word_count: usize,
    pub findings: Vec<WriterReviewFinding>,
}

impl WriterDocumentReviewReport {
    pub fn to_json(&self) -> Value {
        let mut by_category: HashMap<&str, usize> = HashMap::new();
        for f in &self.findings {
            *by_category.entry(f.category).or_insert(0) += 1;
        }
        json!({
            "paragraph_count": self.paragraph_count,
            "table_count": self.table_count,
            "word_count": self.word_count,
            "total_findings": self.findings.len(),
            "safe_autofix_count": self.findings.iter().filter(|f| f.safe_autofix).count(),
            "counts_by_category": by_category,
            "findings": self.findings.iter().map(|f| json!({
                "category": f.category,
                "severity": f.severity,
                "location": f.location,
                "paragraph_index": f.paragraph_index,
                "message": f.message,
                "excerpt": f.excerpt,
                "suggestion": f.suggestion,
                "safe_autofix": f.safe_autofix,
            })).collect::<Vec<_>>(),
        })
    }
}

/// Inspects a live [`FlowDocument`] locally in Rust across spelling/spacing, structure,
/// placeholders, duplicate paragraphs, and formatting quality (§12).
pub fn review_flow_document(
    flow: &FlowDocument,
    user_prompt: Option<&str>,
) -> WriterDocumentReviewReport {
    let mut report = WriterDocumentReviewReport::default();
    let mut seen_paras: HashMap<String, usize> = HashMap::new();
    let mut para_idx = 0usize;

    // 1. Run existing structured-document Quality Gate (markers, duplicate headings, Justify, ungrounded PII).
    let q_report = crate::structured_doc::inspect_flow_document_quality(flow, user_prompt, None);
    for issue in q_report.issues {
        let sev = match issue.severity {
            crate::structured_doc::QualitySeverity::Critical => "error",
            crate::structured_doc::QualitySeverity::Warning => "warning",
        };
        report.findings.push(WriterReviewFinding {
            category: "structure_format",
            severity: sev,
            location: "Tài liệu".to_string(),
            paragraph_index: None,
            message: issue.message,
            excerpt: String::new(),
            suggestion: "Chỉnh sửa lại cấu trúc hoặc định dạng đoạn tương ứng.".to_string(),
            safe_autofix: false,
        });
    }

    // 2. Scan every paragraph with exact `[P#]` location.
    for block in &flow.body {
        match block {
            Block::Paragraph(p) => {
                let raw = p.text();
                let trimmed = raw.trim();
                report.word_count += trimmed.split_whitespace().count();
                let loc = format!("Đoạn P{para_idx}");
                let excerpt: String = trimmed.chars().take(90).collect();

                if !trimmed.is_empty() {
                    // Double / excessive inline spaces (excluding indentation)
                    if trimmed.contains("  ") {
                        report.findings.push(WriterReviewFinding {
                            category: "spelling_spacing",
                            severity: "warning",
                            location: loc.clone(),
                            paragraph_index: Some(para_idx),
                            message: "Phát hiện nhiều dấu cách liên tiếp trong đoạn văn.".to_string(),
                            excerpt: excerpt.clone(),
                            suggestion: "Gộp các khoảng trắng thừa thành 1 dấu cách chuẩn.".to_string(),
                            safe_autofix: true,
                        });
                    }
                    // Stray space before Vietnamese punctuation (` ,` ` .` ` ;` ` :`)
                    if trimmed.contains(" ,")
                        || trimmed.contains(" .")
                        || trimmed.contains(" ;")
                        || trimmed.contains(" ?")
                        || trimmed.contains(" !")
                    {
                        report.findings.push(WriterReviewFinding {
                            category: "spelling_spacing",
                            severity: "warning",
                            location: loc.clone(),
                            paragraph_index: Some(para_idx),
                            message: "Có khoảng trắng thừa trước dấu câu (.,;?!).".to_string(),
                            excerpt: excerpt.clone(),
                            suggestion: "Xóa khoảng trắng ngay trước dấu câu.".to_string(),
                            safe_autofix: true,
                        });
                    }
                    // Unfilled template placeholders (`[Họ và tên]`, `......`, `____`)
                    if (trimmed.contains('[') && trimmed.contains(']') && !trimmed.starts_with("[P"))
                        || trimmed.contains("....")
                        || trimmed.contains("____")
                    {
                        report.findings.push(WriterReviewFinding {
                            category: "missing_info",
                            severity: "info",
                            location: loc.clone(),
                            paragraph_index: Some(para_idx),
                            message: "Phát hiện trường thông tin còn bỏ trống / placeholder cần điền.".to_string(),
                            excerpt: excerpt.clone(),
                            suggestion: "Điền thông tin thực tế trước khi ban hành chính thức.".to_string(),
                            safe_autofix: false,
                        });
                    }
                    // Exact duplicate non-trivial paragraph (> 24 chars)
                    let norm_key = trimmed.to_lowercase();
                    if trimmed.chars().count() >= 24 {
                        if let Some(&first_idx) = seen_paras.get(&norm_key) {
                            report.findings.push(WriterReviewFinding {
                                category: "duplicate_content",
                                severity: "warning",
                                location: loc.clone(),
                                paragraph_index: Some(para_idx),
                                message: format!("Nội dung trùng hoàn toàn với Đoạn P{first_idx}."),
                                excerpt: excerpt.clone(),
                                suggestion: "Kiểm tra và xóa đoạn bị lặp nếu không chủ ý.".to_string(),
                                safe_autofix: false,
                            });
                        } else {
                            seen_paras.insert(norm_key, para_idx);
                        }
                    }
                }
                para_idx += 1;
            }
            Block::Table(tb) => {
                report.table_count += 1;
                for row in &tb.rows {
                    for cell in &row.cells {
                        for cb in &cell.blocks {
                            if let Block::Paragraph(cp) = cb {
                                report.word_count += cp.text().split_whitespace().count();
                            }
                        }
                    }
                }
            }
        }
    }
    report.paragraph_count = para_idx;
    report
}

/// Dedicated Writer Postcondition Verification Engine (§13).
pub struct WriterVerificationEngine;

impl WriterVerificationEngine {
    /// Inspects the REAL live Word `FlowDocument` after Writer actions execute.
    pub fn verify(
        service: &Service,
        doc_id: &str,
        user_prompt: &str,
        actions: &[ActionExecutionRecord],
        initial_revision: &str,
        clock: &RuntimeClockSnapshot,
    ) -> PostconditionReport {
        let mut report = verify_postconditions(
            service,
            doc_id,
            Kind::Document,
            user_prompt,
            actions,
            initial_revision,
            clock,
        );

        // Additional Writer-specific safety verification: ensure ZERO leaked technical markers in body!
        if let Some(doc) = service.document_ref(doc_id)
            && let Some(flow) = doc.presentation().flow.as_deref()
        {
            let mut leaked_markers = 0usize;
            for b in &flow.body {
                if let Block::Paragraph(p) = b {
                    let t = p.text();
                    if t.contains("[SPLIT_SIGN]")
                        || t.contains("[/SPLIT_SIGN]")
                        || t.contains("<｜DSML｜")
                        || t.contains("<|DSML|")
                    {
                        leaked_markers += 1;
                    }
                }
            }
            if leaked_markers > 0 {
                report.passed = false;
                report.unmet_reasons.push(format!(
                    "Phát hiện {leaked_markers} đoạn Word còn chứa marker kỹ thuật nội bộ ([SPLIT_SIGN] hoặc DSML)."
                ));
            }
        }

        // If the turn only ran `docx_review_document` / `legal_review_document` on a review request, mark passed cleanly.
        if !is_mutation_intent(user_prompt)
            && actions.iter().any(|a| {
                a.status == ExecutionStatus::Succeeded
                    && matches!(a.tool.as_str(), "docx_review_document" | "legal_review_document")
            })
        {
            report.passed = true;
        }
        report
    }
}
