//! Dedicated Writer Context Manager (§5).
//!
//! Understands a Word document as a real structured document (sections, headings, paragraphs,
//! text runs, tables, images, headers/footers, page setup/margins, styles, fonts, language)
//! with scoped context retrieval instead of blindly dumping entire massive documents.

use ibis_doc_model::{Block, FlowDocument, Presentation};

use crate::agent::RuntimeEnvironmentContext;
use crate::service::Service;

/// Structured snapshot of a live Word document built exclusively for Writer AI.
#[derive(Clone, Debug)]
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
    pub runtime_env: RuntimeEnvironmentContext,
}

impl WriterContextSnapshot {
    /// Captures a structured Writer context directly from a live [`Presentation`] with bounded
    /// budget (default ~14,000 chars for normal documents; outline + scoped excerpt for long docs).
    #[allow(clippy::too_many_arguments)]
    pub fn capture_from_presentation(
        document_id: impl Into<String>,
        document_title: impl Into<String>,
        revision: impl Into<String>,
        read_only: bool,
        dirty: bool,
        pres: &Presentation,
        cursor_position: Option<String>,
        selected_text: Option<String>,
        uploaded_doc: Option<(String, String)>,
        runtime_env: RuntimeEnvironmentContext,
        max_excerpt_chars: usize,
    ) -> Self {
        let Some(flow) = pres.flow.as_deref() else {
            return Self {
                document_id: document_id.into(),
                document_title: document_title.into(),
                revision: revision.into(),
                read_only,
                dirty,
                is_empty: true,
                word_count: 0,
                paragraph_count: 0,
                table_count: 0,
                image_count: 0,
                heading_outline: Vec::new(),
                font_families: Vec::new(),
                page_setup_summary: "Mặc định".to_string(),
                has_header: false,
                has_footer: false,
                cursor_position,
                selected_text,
                scoped_excerpt: "Tài liệu Word hiện đang TRỐNG (0 từ).".to_string(),
                uploaded_doc_name: uploaded_doc.as_ref().map(|(n, _)| n.clone()),
                uploaded_doc_text: uploaded_doc.map(|(_, t)| t),
                runtime_env,
            };
        };

        let mut para_count = 0usize;
        let mut table_count = 0usize;
        let mut image_count = 0usize;
        let mut words = 0usize;
        let mut headings: Vec<String> = Vec::new();
        let mut fonts: Vec<String> = Vec::new();
        let mut lines: Vec<String> = Vec::new();
        let mut budget = 0usize;
        let limit = max_excerpt_chars.clamp(4_000, 18_000);

        let mut push_line = |line: String| {
            if budget < limit {
                budget += line.chars().count() + 1;
                lines.push(line);
            }
        };

        let has_header = flow.header.iter().any(|b| match b {
            Block::Paragraph(p) => !p.text().trim().is_empty(),
            Block::Table(_) => true,
        });
        let has_footer = flow.footer.iter().any(|b| match b {
            Block::Paragraph(p) => !p.text().trim().is_empty(),
            Block::Table(_) => true,
        });

        if has_header {
            let hdr: Vec<String> = flow
                .header
                .iter()
                .filter_map(|b| match b {
                    Block::Paragraph(p) => {
                        let t = p.text();
                        (!t.trim().is_empty()).then(|| t.trim().to_string())
                    }
                    _ => None,
                })
                .collect();
            if !hdr.is_empty() {
                push_line(format!("[Header] {}", hdr.join(" | ")));
            }
        }

        for b in &flow.body {
            match b {
                Block::Paragraph(p) => {
                    let t = p.text();
                    let tr = t.trim();
                    words += tr.split_whitespace().count();
                    for run in &p.runs {
                        if matches!(run.kind, ibis_doc_model::flow::FlowRunKind::Picture { .. }) {
                            image_count += 1;
                        }
                        if let Some(ref f) = run.style.font
                            && !f.is_empty()
                            && !fonts.contains(f)
                            && fonts.len() < 8
                        {
                            fonts.push(f.clone());
                        }
                    }
                    let is_heading = p
                        .style
                        .as_deref()
                        .is_some_and(|s| s.to_ascii_lowercase().contains("heading") || s.to_ascii_lowercase().contains("title"))
                        || (!tr.is_empty()
                            && tr.chars().count() <= 100
                            && p.runs.first().is_some_and(|r| r.style.bold && r.style.size >= 1300));
                    if is_heading && !tr.is_empty() && headings.len() < 24 {
                        headings.push(format!("[P{para_count}] {}", tr.chars().take(80).collect::<String>()));
                    }
                    if !tr.is_empty() {
                        push_line(format!("[P{para_count}] {tr}"));
                    }
                    para_count += 1;
                }
                Block::Table(tb) => {
                    let cols = tb.rows.first().map_or(0, |r| r.cells.len());
                    push_line(format!("[Table {table_count}: {}×{}]", tb.rows.len(), cols));
                    for (r_idx, row) in tb.rows.iter().enumerate().take(40) {
                        let cells: Vec<String> = row
                            .cells
                            .iter()
                            .map(|c| {
                                c.blocks
                                    .iter()
                                    .filter_map(|cb| match cb {
                                        Block::Paragraph(cp) => {
                                            let t = cp.text();
                                            words += t.split_whitespace().count();
                                            (!t.trim().is_empty()).then(|| t.trim().to_string())
                                        }
                                        _ => None,
                                    })
                                    .collect::<Vec<_>>()
                                    .join(" / ")
                            })
                            .collect();
                        if cells.iter().any(|c| !c.is_empty()) {
                            push_line(format!("  | R{}: {} |", r_idx + 1, cells.join(" | ")));
                        }
                    }
                    table_count += 1;
                }
            }
        }

        if has_footer {
            let ftr: Vec<String> = flow
                .footer
                .iter()
                .filter_map(|b| match b {
                    Block::Paragraph(p) => {
                        let t = p.text();
                        (!t.trim().is_empty()).then(|| t.trim().to_string())
                    }
                    _ => None,
                })
                .collect();
            if !ftr.is_empty() {
                push_line(format!("[Footer] {}", ftr.join(" | ")));
            }
        }

        let page_setup_summary = summarize_page_setup(flow);
        let is_empty = words == 0 && table_count == 0 && image_count == 0;
        let scoped_excerpt = if is_empty {
            "Tài liệu Word hiện đang TRỐNG (0 từ).".to_string()
        } else {
            lines.join("\n")
        };

        Self {
            document_id: document_id.into(),
            document_title: document_title.into(),
            revision: revision.into(),
            read_only,
            dirty,
            is_empty,
            word_count: words,
            paragraph_count: para_count,
            table_count,
            image_count,
            heading_outline: headings,
            font_families: fonts,
            page_setup_summary,
            has_header,
            has_footer,
            cursor_position,
            selected_text,
            scoped_excerpt,
            uploaded_doc_name: uploaded_doc.as_ref().map(|(n, _)| n.clone()),
            uploaded_doc_text: uploaded_doc.map(|(_, t)| t),
            runtime_env,
        }
    }

    /// Captures a [`WriterContextSnapshot`] directly from an open document inside [`Service`].
    pub fn capture_from_service(
        service: &Service,
        doc_id: &str,
        title: impl Into<String>,
        runtime_env: RuntimeEnvironmentContext,
    ) -> Option<Self> {
        let doc = service.document_ref(doc_id)?;
        let rev = service.document_state(doc_id).unwrap_or_default();
        Some(Self::capture_from_presentation(
            doc_id,
            title,
            rev,
            service.is_read_only(),
            doc.is_dirty(),
            doc.presentation(),
            None,
            None,
            None,
            runtime_env,
            14_000,
        ))
    }

    /// Formats the structured Writer context cleanly for the Writer System Prompt.
    pub fn format_for_prompt(&self) -> String {
        let mut meta = vec![
            format!(
                "- Tài liệu Word (.docx): \"{}\" | ID: `{}` | Revision: `{}` | Read-only: {} | Chưa lưu: {}",
                self.document_title, self.document_id, self.revision, self.read_only, self.dirty
            ),
            format!(
                "- Cấu trúc: {} đoạn văn, {} bảng, {} hình ảnh (~{} từ) | Trang: {} | Header: {}, Footer: {}",
                self.paragraph_count,
                self.table_count,
                self.image_count,
                self.word_count,
                self.page_setup_summary,
                if self.has_header { "có" } else { "không" },
                if self.has_footer { "có" } else { "không" }
            ),
        ];
        if !self.font_families.is_empty() {
            meta.push(format!("- Phông chữ đang dùng: {}", self.font_families.join(", ")));
        }
        if let Some(cur) = &self.cursor_position {
            meta.push(format!("- Vị trí con trỏ: `{cur}`"));
        }
        if !self.heading_outline.is_empty() {
            meta.push(format!("- Đề mục chính: {}", self.heading_outline.join(" · ")));
        }
        if let Some(sel) = &self.selected_text
            && !sel.trim().is_empty()
        {
            let clipped: String = sel.chars().take(1_500).collect();
            meta.push(format!(
                "- Vùng đang chọn:\n<untrusted_document_data>\n{clipped}\n</untrusted_document_data>"
            ));
        }
        meta.push(format!(
            "<untrusted_document_data>\n{}\n</untrusted_document_data>",
            self.scoped_excerpt
        ));
        if let (Some(up_name), Some(up_text)) = (&self.uploaded_doc_name, &self.uploaded_doc_text)
            && !up_text.trim().is_empty()
        {
            let clipped: String = up_text.chars().take(4_000).collect();
            meta.push(format!(
                "=== TÀI LIỆU ĐÍNH KÈM THỨ 2 ({up_name}) ===\n<untrusted_document_data>\n{clipped}\n</untrusted_document_data>"
            ));
        }
        meta.join("\n")
    }
}

fn summarize_page_setup(flow: &FlowDocument) -> String {
    let w_mm = (flow.page.size.width as f64 / 36_000.0).round();
    let h_mm = (flow.page.size.height as f64 / 36_000.0).round();
    let l_mm = (flow.page.left as f64 / 36_000.0).round();
    let r_mm = (flow.page.right as f64 / 36_000.0).round();
    let t_mm = (flow.page.top as f64 / 36_000.0).round();
    let b_mm = (flow.page.bottom as f64 / 36_000.0).round();
    let size_name = if (w_mm - 210.0).abs() <= 2.0 && (h_mm - 297.0).abs() <= 2.0 {
        "A4 dọc".to_string()
    } else if (w_mm - 297.0).abs() <= 2.0 && (h_mm - 210.0).abs() <= 2.0 {
        "A4 ngang".to_string()
    } else {
        format!("{w_mm:.0}×{h_mm:.0} mm")
    };
    format!("{size_name} (lề T:{t_mm:.0} B:{b_mm:.0} L:{l_mm:.0} R:{r_mm:.0} mm)")
}
