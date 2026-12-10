//! Dedicated Writer Error Recovery Policy.

use crate::config::WriterExecutionPolicy;
use crate::state::WriterAgentState;
use crate::verify::WriterPostconditionReport;

/// Action decided by [`WriterErrorRecovery`] when a step fails or postconditions are unmet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriterRecoveryAction {
    RetryWithFeedback(String),
    RollbackAndAbort(String),
    FailWithoutRollback(String),
}

/// Independent error-recovery controller owned exclusively by Writer AI.
#[derive(Clone, Debug, Default)]
pub struct WriterErrorRecovery;

impl WriterErrorRecovery {
    pub fn new() -> Self {
        Self
    }

    pub fn decide_on_unmet_postcondition(
        &self,
        state: &WriterAgentState,
        report: &WriterPostconditionReport,
        policy: &WriterExecutionPolicy,
    ) -> WriterRecoveryAction {
        let reasons = report.unmet_reasons.join(" | ");
        if state.auto_fix_retries < policy.max_auto_fix_retries {
            WriterRecoveryAction::RetryWithFeedback(format!(
                "[Xác minh hậu điều kiện Writer — CHƯA HOÀN TẤT] {reasons}\nHãy gọi trực tiếp công cụ `docx_*` phù hợp để hoàn tất chỉnh sửa đúng vị trí và loại bỏ mọi marker kỹ thuật."
            ))
        } else if state.has_successful_mutation() && report.leaked_control_markers > 0 {
            WriterRecoveryAction::RollbackAndAbort(format!(
                "Đã vượt số lần tự sửa tối đa của Writer AI ({}). Đã hoàn tác để bảo vệ tài liệu gốc. Chi tiết: {reasons}",
                policy.max_auto_fix_retries
            ))
        } else {
            WriterRecoveryAction::FailWithoutRollback(format!(
                "Writer AI chưa thể xác minh hoàn tất yêu cầu sau {} lần thử: {reasons}",
                policy.max_auto_fix_retries
            ))
        }
    }

    pub fn decide_on_provider_error(
        &self,
        state: &WriterAgentState,
        err: &str,
    ) -> WriterRecoveryAction {
        if state.has_successful_mutation() {
            WriterRecoveryAction::RollbackAndAbort(format!(
                "Kết nối AI gián đoạn giữa chừng khi đang chỉnh sửa Word ({err}). Đã hoàn tác giao dịch để giữ nguyên tài liệu."
            ))
        } else {
            WriterRecoveryAction::FailWithoutRollback(format!("Lỗi kết nối AI Writer: {err}"))
        }
    }
}
