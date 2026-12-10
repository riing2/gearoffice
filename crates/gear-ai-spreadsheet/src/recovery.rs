//! Dedicated Spreadsheet Error Recovery Policy.

use crate::config::SpreadsheetExecutionPolicy;
use crate::state::SpreadsheetAgentState;
use crate::verify::SpreadsheetPostconditionReport;

/// Action decided by [`SpreadsheetErrorRecovery`] when a step fails or invariants break.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpreadsheetRecoveryAction {
    RetryWithFeedback(String),
    RollbackAndAbort(String),
    FailWithoutRollback(String),
}

/// Independent error-recovery controller owned exclusively by Spreadsheet AI.
#[derive(Clone, Debug, Default)]
pub struct SpreadsheetErrorRecovery;

impl SpreadsheetErrorRecovery {
    pub fn new() -> Self {
        Self
    }

    pub fn decide_on_unmet_postcondition(
        &self,
        state: &SpreadsheetAgentState,
        report: &SpreadsheetPostconditionReport,
        policy: &SpreadsheetExecutionPolicy,
    ) -> SpreadsheetRecoveryAction {
        let reasons = report.unmet_reasons.join(" | ");
        if state.auto_fix_retries < policy.max_auto_fix_retries {
            SpreadsheetRecoveryAction::RetryWithFeedback(format!(
                "[Xác minh hậu điều kiện Spreadsheet — CHƯA HOÀN TẤT] {reasons}\nHãy gọi trực tiếp công cụ `xlsx_*` hàng loạt phù hợp để hoàn tất cập nhật dữ liệu và bảo toàn toàn bộ worksheet."
            ))
        } else if state.has_successful_mutation() {
            SpreadsheetRecoveryAction::RollbackAndAbort(format!(
                "Spreadsheet AI không thể thỏa điều kiện toàn vẹn workbook sau {} lần thử. Đã hoàn tác để bảo vệ dữ liệu gốc. Chi tiết: {reasons}",
                policy.max_auto_fix_retries
            ))
        } else {
            SpreadsheetRecoveryAction::FailWithoutRollback(format!(
                "Spreadsheet AI chưa thể xác minh hoàn tất yêu cầu: {reasons}"
            ))
        }
    }

    pub fn decide_on_provider_error(
        &self,
        state: &SpreadsheetAgentState,
        err: &str,
    ) -> SpreadsheetRecoveryAction {
        if state.has_successful_mutation() {
            SpreadsheetRecoveryAction::RollbackAndAbort(format!(
                "Kết nối AI gián đoạn giữa chừng khi đang cập nhật bảng tính ({err}). Đã hoàn tác để bảo toàn dữ liệu."
            ))
        } else {
            SpreadsheetRecoveryAction::FailWithoutRollback(format!("Lỗi kết nối AI Spreadsheet: {err}"))
        }
    }
}
