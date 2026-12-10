//! Dedicated Spreadsheet Verification Engine.
//!
//! Inspects live workbook invariants through [`SpreadsheetWorkbookPort`]:
//! - Worksheet count preservation (blocks accidental sheet loss unless `xlsx_delete_sheet` ran)
//! - Deduplication conservation (`input_rows == removed + remaining_rows`)
//! - Formula recalculation error audits (`#REF!`, `#DIV/0!`, `#VALUE!`, `#NAME?`)
//! - Target mutation verification

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::port::SpreadsheetWorkbookPort;
use crate::prompts::SpreadsheetTaskKind;
use crate::state::{SpreadsheetActionRecord, SpreadsheetActionStatus};

/// Postcondition verification verdict owned exclusively by Spreadsheet AI.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpreadsheetPostconditionReport {
    pub passed: bool,
    pub workbook_modified: bool,
    pub formula_errors_detected: usize,
    pub verified_facts: Vec<String>,
    pub unmet_reasons: Vec<String>,
}

/// Dedicated Spreadsheet Verification Engine.
#[derive(Clone, Debug, Default)]
pub struct SpreadsheetVerificationEngine;

impl SpreadsheetVerificationEngine {
    pub fn new() -> Self {
        Self
    }

    pub fn verify(
        &self,
        port: &dyn SpreadsheetWorkbookPort,
        task_kind: SpreadsheetTaskKind,
        actions: &[SpreadsheetActionRecord],
        initial_revision: &str,
        initial_sheet_count: usize,
        protect_worksheet_count: bool,
    ) -> SpreadsheetPostconditionReport {
        let after_rev = port.workbook_revision();
        let workbook_modified = after_rev != initial_revision
            || actions
                .iter()
                .any(|a| a.is_mutation && a.status == SpreadsheetActionStatus::Succeeded);

        let mut verified_facts = Vec::new();
        let mut unmet_reasons = Vec::new();
        let mut formula_errors_detected = 0usize;

        if workbook_modified {
            verified_facts.push(format!(
                "Workbook `{}` đã cập nhật từ revision `{initial_revision}` sang `{after_rev}`.",
                port.workbook_id()
            ));
        }

        if task_kind.expects_workbook_mutation() && !workbook_modified {
            unmet_reasons.push(
                "Yêu cầu chỉnh sửa/xử lý bảng tính nhưng chưa có thao tác ghi thành công nào vào workbook."
                    .to_string(),
            );
        }

        // 1. Protect against accidental worksheet loss.
        let deleted_sheet = actions
            .iter()
            .any(|a| a.tool == "xlsx_delete_sheet" && a.status == SpreadsheetActionStatus::Succeeded);
        let after_sheets = port.worksheet_count();
        if protect_worksheet_count && !deleted_sheet && after_sheets < initial_sheet_count {
            unmet_reasons.push(format!(
                "Phát hiện số lượng worksheet giảm bất thường ({initial_sheet_count} -> {after_sheets}) ngoài yêu cầu."
            ));
        }

        // 2. Verify deduplication conservation & formula audit.
        for rec in actions.iter().filter(|a| a.status == SpreadsheetActionStatus::Succeeded) {
            if rec.tool == "xlsx_remove_duplicates" {
                let removed = rec.result.get("removed").and_then(Value::as_u64).unwrap_or(0);
                let remaining = rec.result.get("remaining_rows").and_then(Value::as_u64);
                let input = rec.result.get("input_rows").and_then(Value::as_u64);
                if let (Some(rem), Some(inp)) = (remaining, input) {
                    if removed + rem != inp {
                        unmet_reasons.push(format!(
                            "Số dòng lọc trùng không khớp bảo toàn (đầu vào {inp} != đã xóa {removed} + còn lại {rem})."
                        ));
                    } else {
                        verified_facts.push(format!(
                            "Đã xác minh bảo toàn số bản ghi lọc trùng: {inp} đầu vào = {removed} xóa + {rem} giữ lại."
                        ));
                    }
                }
            }
            if rec.tool == "xlsx_fill_formula_column"
                && let Some(sheet_name) = rec.target_worksheet.as_deref()
            {
                let errs = port.count_sheet_formula_errors(sheet_name);
                formula_errors_detected += errs;
                if errs > 0 {
                    verified_facts.push(format!(
                        "Cảnh báo: phát hiện {errs} ô lỗi công thức trên `{sheet_name}` sau khi tính lại."
                    ));
                }
            }
        }

        SpreadsheetPostconditionReport {
            passed: unmet_reasons.is_empty(),
            workbook_modified,
            formula_errors_detected,
            verified_facts,
            unmet_reasons,
        }
    }
}
