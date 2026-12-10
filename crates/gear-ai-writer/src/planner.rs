//! Dedicated Writer Task Planner.
//!
//! Plans semantic Writer workflows (drafting, local editing, formatting, proofreading, legal review)
//! strictly in the Word domain without touching Spreadsheet/Excel concepts.

use crate::config::WriterAdaptiveTier;
use crate::prompts::{WriterOperationScope, WriterPromptPack, select_writer_packs};

/// One semantic step in a [`WriterTaskPlan`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriterTaskStep {
    pub step_label: &'static str,
    pub expected_tools: Vec<&'static str>,
    pub mutates_document: bool,
}

/// Structured Writer execution plan derived from prompt + live document state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriterTaskPlan {
    pub scope: WriterOperationScope,
    pub active_packs: Vec<WriterPromptPack>,
    pub recommended_tier: WriterAdaptiveTier,
    pub include_legal_tools: bool,
    pub steps: Vec<WriterTaskStep>,
}

/// Independent task planner owned strictly by Writer AI.
#[derive(Clone, Debug, Default)]
pub struct WriterTaskPlanner;

impl WriterTaskPlanner {
    pub fn new() -> Self {
        Self
    }

    pub fn plan(
        &self,
        user_prompt: &str,
        document_is_empty: bool,
        has_selection: bool,
    ) -> WriterTaskPlan {
        let (active_packs, scope, recommended_tier) =
            select_writer_packs(user_prompt, document_is_empty, has_selection);
        let include_legal_tools = active_packs.contains(&WriterPromptPack::LegalIntelligence)
            || active_packs.contains(&WriterPromptPack::AdministrativeWriting);

        let mut steps = Vec::new();
        match scope {
            WriterOperationScope::CreateDocument => {
                if include_legal_tools {
                    steps.push(WriterTaskStep {
                        step_label: "Kiểm tra căn cứ & thể thức pháp lý nếu cần",
                        expected_tools: vec!["legal_search", "legal_verify_citation"],
                        mutates_document: false,
                    });
                }
                steps.push(WriterTaskStep {
                    step_label: "Tạo tài liệu có cấu trúc ngữ nghĩa",
                    expected_tools: vec!["docx_create_structured_document"],
                    mutates_document: true,
                });
                steps.push(WriterTaskStep {
                    step_label: "Xác minh bố cục, chữ ký và không lộ marker",
                    expected_tools: vec!["docx_review_document"],
                    mutates_document: false,
                });
            }
            WriterOperationScope::EditExistingContent
            | WriterOperationScope::ReplaceSelection
            | WriterOperationScope::InsertContent => {
                steps.push(WriterTaskStep {
                    step_label: "Chỉnh sửa cục bộ giữ nguyên định dạng ngoài phạm vi",
                    expected_tools: vec![
                        "docx_replace_text",
                        "docx_insert_text",
                        "docx_delete_text",
                        "docx_insert_paragraph",
                        "docx_set_table_cell",
                    ],
                    mutates_document: true,
                });
            }
            WriterOperationScope::FormatDocument => {
                steps.push(WriterTaskStep {
                    step_label: "Cập nhật định dạng ngữ nghĩa ký tự / đoạn / trang",
                    expected_tools: vec![
                        "docx_set_run_format",
                        "docx_set_paragraph_format",
                        "docx_set_page_setup",
                    ],
                    mutates_document: true,
                });
            }
            WriterOperationScope::ReviewDocument => {
                let mut tools = vec!["docx_review_document"];
                if include_legal_tools {
                    tools.push("legal_review_document");
                }
                steps.push(WriterTaskStep {
                    step_label: "Rà soát chính tả, bố cục, thể thức và căn cứ pháp lý",
                    expected_tools: tools,
                    mutates_document: false,
                });
            }
            WriterOperationScope::AnswerQuestion => {
                steps.push(WriterTaskStep {
                    step_label: "Đọc đúng đoạn liên quan và trả lời trực tiếp",
                    expected_tools: vec!["docx_get_text", "docx_list_paragraphs"],
                    mutates_document: false,
                });
            }
        }

        WriterTaskPlan {
            scope,
            active_packs,
            recommended_tier,
            include_legal_tools,
            steps,
        }
    }
}
