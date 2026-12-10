//! Dedicated Writer Verification & Multi-Category Document Review Engine.
//!
//! Strictly inspects Word document quality (zero leaked `[SPLIT_SIGN]` / DSML markers,
//! mutation evidence, duplicate content, spacing, placeholders) via [`WriterDocumentPort`].

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::port::WriterDocumentPort;
use crate::prompts::WriterOperationScope;
use crate::state::{WriterActionRecord, WriterActionStatus};

/// One structured real-location finding emitted during Writer document review.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriterReviewFinding {
    pub category: String,
    pub severity: String,
    pub location: String,
    pub paragraph_index: Option<usize>,
    pub message: String,
    pub excerpt: String,
    pub suggestion: String,
    pub safe_autofix: bool,
}

/// Complete real-location Writer Document Review report.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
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
            *by_category.entry(f.category.as_str()).or_insert(0) += 1;
        }
        json!({
            "paragraph_count": self.paragraph_count,
            "table_count": self.table_count,
            "word_count": self.word_count,
            "total_findings": self.findings.len(),
            "safe_autofix_count": self.findings.iter().filter(|f| f.safe_autofix).count(),
            "counts_by_category": by_category,
            "findings": self.findings,
        })
    }
}

/// Postcondition verification verdict owned exclusively by Writer AI.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriterPostconditionReport {
    pub passed: bool,
    pub document_modified: bool,
    pub leaked_control_markers: usize,
    pub verified_facts: Vec<String>,
    pub unmet_reasons: Vec<String>,
}

/// Dedicated Writer Verification Engine inspecting real live Word state through [`WriterDocumentPort`].
#[derive(Clone, Debug, Default)]
pub struct WriterVerificationEngine;

impl WriterVerificationEngine {
    pub fn new() -> Self {
        Self
    }

    pub fn verify(
        &self,
        port: &dyn WriterDocumentPort,
        scope: WriterOperationScope,
        actions: &[WriterActionRecord],
        initial_revision: &str,
        forbid_control_markers: bool,
    ) -> WriterPostconditionReport {
        let after_rev = port.document_revision();
        let document_modified = after_rev != initial_revision
            || actions
                .iter()
                .any(|a| a.is_mutation && a.status == WriterActionStatus::Succeeded);
        let leaked_control_markers = port.count_leaked_control_markers();

        let mut verified_facts = Vec::new();
        let mut unmet_reasons = Vec::new();

        if document_modified {
            verified_facts.push(format!(
                "Tài liệu Word `{}` đã cập nhật từ revision `{initial_revision}` sang `{after_rev}`.",
                port.document_id()
            ));
        }

        if scope.requires_document_mutation() && !document_modified {
            unmet_reasons.push(
                "Yêu cầu chỉnh sửa/soạn thảo Word nhưng chưa có thao tác ghi thành công nào vào tài liệu."
                    .to_string(),
            );
        }

        if forbid_control_markers && leaked_control_markers > 0 {
            unmet_reasons.push(format!(
                "Phát hiện {leaked_control_markers} đoạn Word còn chứa marker kỹ thuật nội bộ ([SPLIT_SIGN] hoặc DSML)."
            ));
        }

        let failed_mutations = actions
            .iter()
            .filter(|a| a.is_mutation && a.status != WriterActionStatus::Succeeded)
            .count();
        if failed_mutations > 0 && !document_modified {
            unmet_reasons.push(format!(
                "Có {failed_mutations} lệnh chỉnh sửa Writer thất bại hoặc bị chặn."
            ));
        }

        if !scope.requires_document_mutation()
            && actions.iter().any(|a| {
                a.status == WriterActionStatus::Succeeded
                    && matches!(a.tool.as_str(), "docx_review_document" | "legal_review_document")
            })
        {
            verified_facts.push("Đã rà soát tài liệu Word trên mô hình tài liệu thực tế.".to_string());
        }

        WriterPostconditionReport {
            passed: unmet_reasons.is_empty(),
            document_modified,
            leaked_control_markers,
            verified_facts,
            unmet_reasons,
        }
    }
}
