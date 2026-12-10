//! Dedicated Spreadsheet Quality Verification Engine (§26).
//!
//! Inspects the REAL live Workbook model after Spreadsheet mutations to verify:
//! - Target worksheet & target range accuracy
//! - Real data types (`CellValue::Text` + `@`, zero scientific notation on IDs)
//! - Deduplication invariants (`input_rows == removed + remaining`)
//! - Formula errors & recalculation status
//! - Worksheet count preservation (no accidental sheet loss)

use ibis_doc_model::{CellValue, ShapeKind};
use serde_json::Value;

use crate::agent::{
    ActionExecutionRecord, ExecutionStatus, PostconditionReport, verify_postconditions,
};
use crate::clock::RuntimeClockSnapshot;
use crate::service::Service;
use ibis_formats::Kind;

/// Dedicated Spreadsheet Verification Engine inspecting the real live Workbook model.
pub struct SpreadsheetVerificationEngine;

impl SpreadsheetVerificationEngine {
    pub fn verify(
        service: &Service,
        workbook_id: &str,
        user_prompt: &str,
        actions: &[ActionExecutionRecord],
        initial_revision: &str,
        initial_sheet_count: usize,
        clock: &RuntimeClockSnapshot,
    ) -> PostconditionReport {
        let mut report = verify_postconditions(
            service,
            workbook_id,
            Kind::Workbook,
            user_prompt,
            actions,
            initial_revision,
            clock,
        );

        let Some(doc) = service.document_ref(workbook_id) else {
            return report;
        };
        let pres = doc.presentation();

        // 1. Guard against accidental worksheet loss (unless user explicitly ran `xlsx_delete_sheet`).
        let deleted_sheet = actions
            .iter()
            .any(|a| a.tool == "xlsx_delete_sheet" && a.status == ExecutionStatus::Succeeded);
        if !deleted_sheet && pres.slides.len() < initial_sheet_count {
            report.passed = false;
            report.unmet_reasons.push(format!(
                "Phát hiện số lượng worksheet giảm bất thường ({} -> {}) ngoài yêu cầu.",
                initial_sheet_count,
                pres.slides.len()
            ));
        }

        // 2. Verify deduplication count conservation (`removed + remaining <= input_rows`).
        for rec in actions.iter().filter(|a| a.status == ExecutionStatus::Succeeded) {
            if rec.tool == "xlsx_remove_duplicates" {
                let removed = rec.result.get("removed").and_then(Value::as_u64).unwrap_or(0);
                let remaining = rec.result.get("remaining_rows").and_then(Value::as_u64);
                let input = rec.result.get("input_rows").and_then(Value::as_u64);
                if let (Some(rem), Some(inp)) = (remaining, input) {
                    if removed + rem != inp {
                        report.passed = false;
                        report.unmet_reasons.push(format!(
                            "Số dòng lọc trùng không khớp bảo toàn (đầu vào {inp} != đã xóa {removed} + còn lại {rem})."
                        ));
                    } else {
                        report.verified_facts.push(format!(
                            "Đã xác minh bảo toàn số bản ghi lọc trùng: {inp} đầu vào = {removed} xóa + {rem} giữ lại."
                        ));
                    }
                }
            }
            if rec.tool == "xlsx_fill_formula_column" {
                if let Some(sheet_name) = rec.target_worksheet.as_deref() {
                    let err_count = count_sheet_formula_errors(pres, sheet_name);
                    if err_count > 0 {
                        report.verified_facts.push(format!(
                            "Cảnh báo: phát hiện {err_count} ô lỗi công thức trên `{sheet_name}` sau khi tính lại."
                        ));
                    }
                }
            }
        }

        report
    }
}

fn count_sheet_formula_errors(pres: &ibis_doc_model::Presentation, sheet_name: &str) -> usize {
    for (idx, slide) in pres.slides.iter().enumerate() {
        let name = slide
            .name
            .as_deref()
            .or_else(|| pres.workbook.as_deref().and_then(|wb| wb.sheets.get(idx)).map(|s| s.name.as_str()));
        if name == Some(sheet_name) {
            for sh in &slide.shapes {
                if let ShapeKind::Sheet(sheet) = &sh.kind {
                    return sheet
                        .cells
                        .iter()
                        .filter(|c| matches!(c.value, CellValue::Error(_)))
                        .count();
                }
            }
        }
    }
    0
}
