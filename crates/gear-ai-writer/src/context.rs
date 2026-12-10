//! Dedicated Writer Context Manager.
//!
//! Strictly Word-document semantics (headings, paragraphs, tables, images, headers/footers,
//! page setup, fonts, cursor, selection) — zero Spreadsheet/workbook fields.

use serde::{Deserialize, Serialize};

use gear_ai_transport::RuntimeClockSnapshot;

/// Writer-scoped runtime OS & document environment metadata.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriterRuntimeEnv {
    pub clock: RuntimeClockSnapshot,
    pub document_title: String,
    pub cursor_position: Option<String>,
    pub selected_excerpt: Option<String>,
    pub document_revision: String,
}

impl WriterRuntimeEnv {
    pub fn format_for_prompt(&self) -> String {
        let mut lines = vec![
            format!(
                "- Thời gian thực tế (OS): {} ({}, {}, {})",
                self.clock.iso_datetime(),
                self.clock.weekday_vi(),
                self.clock.vi_slash_date(),
                self.clock.vi_admin_date()
            ),
            format!(
                "- Múi giờ / Ngôn ngữ: {} (UTC{}) | Locale: {} ({})",
                self.clock.timezone_name,
                self.clock.utc_offset_iso(),
                self.clock.locale,
                self.clock.language
            ),
            format!("- Mốc tương đối: {}", self.clock.relative_dates_summary()),
            format!("- Tài liệu Word đang mở: {} | Revision: {}", self.document_title, self.document_revision),
        ];
        if let Some(pos) = &self.cursor_position {
            lines.push(format!("- Vị trí con trỏ: {pos}"));
        }
        if let Some(sel) = &self.selected_excerpt
            && !sel.trim().is_empty()
        {
            let short: String = sel.trim().chars().take(400).collect();
            lines.push(format!("- Vùng đang bôi đen: {short}"));
        }
        lines.join("\n")
    }
}

/// Structured snapshot of a live Word document built exclusively for Writer AI.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WriterContextSnapshot {
    pub document_id: String,
    pub document_title: String,
    pub revision: String,
    pub read_only: bool,
    pub dirty: bool,
    pub is_empty: bool,
    pub word_count: usize,
    pub paragraph_count: usize,
    pub table_count: usize,
    pub image_count: usize,
    pub heading_outline: Vec<String>,
    pub font_families: Vec<String>,
    pub page_setup_summary: String,
    pub has_header: bool,
    pub has_footer: bool,
    pub cursor_position: Option<String>,
    pub selected_text: Option<String>,
    pub scoped_excerpt: String,
    pub uploaded_doc_name: Option<String>,
    pub uploaded_doc_text: Option<String>,
    pub runtime_env: WriterRuntimeEnv,
}

impl WriterContextSnapshot {
    /// Renders structured Writer metadata and bounded excerpt for Writer System Prompt.
    pub fn format_for_prompt(&self) -> String {
        let mut lines = vec![
            format!("- Tài liệu Word: {} (ID: {}, Revision: {})", self.document_title, self.document_id, self.revision),
            format!(
                "- Trạng thái: {} | Quy mô: {} từ, {} đoạn, {} bảng, {} hình ảnh",
                if self.is_empty { "TRỐNG" } else { "ĐÃ CÓ NỘI DUNG" },
                self.word_count,
                self.paragraph_count,
                self.table_count,
                self.image_count
            ),
            format!(
                "- Thiết lập trang: {} | Header: {} | Footer: {} | Chế độ: {}",
                self.page_setup_summary,
                if self.has_header { "Có" } else { "Không" },
                if self.has_footer { "Có" } else { "Không" },
                if self.read_only { "Chỉ đọc" } else { "Cho phép sửa" }
            ),
        ];
        if !self.font_families.is_empty() {
            lines.push(format!("- Font đang dùng: {}", self.font_families.join(", ")));
        }
        if !self.heading_outline.is_empty() {
            lines.push(format!("- Dàn ý tiêu đề: {}", self.heading_outline.join(" > ")));
        }
        if let Some(pos) = &self.cursor_position {
            lines.push(format!("- Vị trí con trỏ: {pos}"));
        }
        if let Some(sel) = &self.selected_text
            && !sel.trim().is_empty()
        {
            let short: String = sel.trim().chars().take(1_200).collect();
            lines.push(format!("- Văn bản đang chọn:\n<untrusted_document_data>\n{short}\n</untrusted_document_data>"));
        }
        lines.push(format!(
            "- Trích đoạn cấu trúc tài liệu:\n<untrusted_document_data>\n{}\n</untrusted_document_data>",
            self.scoped_excerpt
        ));
        if let (Some(name), Some(text)) = (&self.uploaded_doc_name, &self.uploaded_doc_text)
            && !text.trim().is_empty()
        {
            let short: String = text.trim().chars().take(4_000).collect();
            lines.push(format!(
                "- Tài liệu tham khảo đính kèm (`{name}`):\n<untrusted_document_data>\n{short}\n</untrusted_document_data>"
            ));
        }
        lines.join("\n")
    }
}
