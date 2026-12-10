//! Controlled GearEngine adapters connecting the strictly isolated crates
//! `gear-ai-writer` and `gear-ai-spreadsheet` to GearOffice's live `Service` (`ibis-doc-model` +
//! `ibis-calc` + `ibis-formats`) WITHOUT duplicating either the Document Engine or Calculation Engine.

use gear_ai_spreadsheet::{
    SpreadsheetContextSnapshot, SpreadsheetRuntimeEnv, SpreadsheetWorkbookPort, WorksheetMeta,
};
use gear_ai_transport::{
    RuntimeClockSnapshot, SystemClock, ToolAccess, ToolExecutionOutput, ToolSchemaSpec,
};
use gear_ai_writer::{
    WriterContextSnapshot, WriterDocumentPort, WriterDocumentReviewReport, WriterReviewFinding,
    WriterRuntimeEnv,
};
use ibis_doc_model::{Block, CellValue, GestureMark, ShapeKind};
use ibis_formats::Kind;
use serde_json::Value;

use crate::catalog::{Access, catalog};
use crate::service::Service;

fn export_raw_tool_catalog() -> Vec<ToolSchemaSpec> {
    catalog()
        .iter()
        .map(|tool| ToolSchemaSpec {
            name: tool.name.to_string(),
            description: tool.description.to_string(),
            access: match tool.access {
                Access::Read => ToolAccess::Read,
                Access::Edit => ToolAccess::Edit,
                Access::File => ToolAccess::File,
            },
            returns_content: tool.returns_content,
            undo_supported: tool.access == Access::Edit,
            schema: (tool.schema)(),
        })
        .collect()
}

fn convert_clock(c: &crate::clock::RuntimeClockSnapshot) -> RuntimeClockSnapshot {
    RuntimeClockSnapshot::from_parts(
        c.year,
        c.month,
        c.day,
        c.hour,
        c.minute,
        c.second,
        c.utc_offset_minutes,
        c.timezone_name.clone(),
        c.locale.clone(),
    )
}

/// Controlled GearEngine port binding `gear-ai-writer` to one live Word document in [`Service`].
pub struct ServiceWriterPort<'a> {
    service: &'a mut Service,
    doc_id: String,
    title: String,
    cursor_position: Option<String>,
    selected_text: Option<String>,
    clock: RuntimeClockSnapshot,
    tx_mark: Option<GestureMark>,
}

impl<'a> ServiceWriterPort<'a> {
    pub fn new(
        service: &'a mut Service,
        doc_id: impl Into<String>,
        title: impl Into<String>,
    ) -> Result<Self, String> {
        let id = doc_id.into();
        if service.document_kind(&id) != Some(Kind::Document) {
            return Err(format!(
                "ServiceWriterPort rejected `{id}`: expected Kind::Document, found {:?}.",
                service.document_kind(&id)
            ));
        }
        Ok(Self {
            service,
            doc_id: id,
            title: title.into(),
            cursor_position: None,
            selected_text: None,
            clock: SystemClock::now(),
            tx_mark: None,
        })
    }

    pub fn with_clock(mut self, clock: RuntimeClockSnapshot) -> Self {
        self.clock = clock;
        self
    }

    pub fn with_selection(mut self, cursor: Option<String>, selected: Option<String>) -> Self {
        self.cursor_position = cursor;
        self.selected_text = selected;
        self
    }
}

impl WriterDocumentPort for ServiceWriterPort<'_> {
    fn document_id(&self) -> &str {
        &self.doc_id
    }

    fn document_revision(&self) -> String {
        self.service.document_state(&self.doc_id).unwrap_or_default()
    }

    fn capture_context(&self, max_excerpt_chars: usize) -> WriterContextSnapshot {
        let env_clock = crate::clock::RuntimeClockSnapshot::from_parts(
            self.clock.year,
            self.clock.month,
            self.clock.day,
            self.clock.hour,
            self.clock.minute,
            self.clock.second,
            self.clock.utc_offset_minutes,
            self.clock.timezone_name.clone(),
            self.clock.locale.clone(),
        );
        let legacy_env =
            crate::agent::RuntimeEnvironmentContext::from_clock(&crate::clock::FixedClock(env_clock));
        let doc = self.service.document_ref(&self.doc_id);
        let snap = if let Some(d) = doc {
            crate::gear_ai::writer::context::WriterContextSnapshot::capture_from_presentation(
                self.doc_id.clone(),
                self.title.clone(),
                self.document_revision(),
                self.service.is_read_only(),
                d.is_dirty(),
                d.presentation(),
                self.cursor_position.clone(),
                self.selected_text.clone(),
                None,
                legacy_env,
                max_excerpt_chars,
            )
        } else {
            return WriterContextSnapshot {
                document_id: self.doc_id.clone(),
                document_title: self.title.clone(),
                revision: self.document_revision(),
                read_only: self.service.is_read_only(),
                dirty: false,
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
                cursor_position: self.cursor_position.clone(),
                selected_text: self.selected_text.clone(),
                scoped_excerpt: "Tài liệu Word hiện đang TRỐNG (0 từ).".to_string(),
                uploaded_doc_name: None,
                uploaded_doc_text: None,
                runtime_env: WriterRuntimeEnv {
                    clock: self.clock.clone(),
                    document_title: self.title.clone(),
                    cursor_position: self.cursor_position.clone(),
                    selected_excerpt: self.selected_text.clone(),
                    document_revision: self.document_revision(),
                },
            };
        };
        WriterContextSnapshot {
            document_id: snap.document_id,
            document_title: snap.document_title.clone(),
            revision: snap.revision.clone(),
            read_only: snap.read_only,
            dirty: snap.dirty,
            is_empty: snap.is_empty,
            word_count: snap.word_count,
            paragraph_count: snap.paragraph_count,
            table_count: snap.table_count,
            image_count: snap.image_count,
            heading_outline: snap.heading_outline,
            font_families: snap.font_families,
            page_setup_summary: snap.page_setup_summary,
            has_header: snap.has_header,
            has_footer: snap.has_footer,
            cursor_position: snap.cursor_position.clone(),
            selected_text: snap.selected_text.clone(),
            scoped_excerpt: snap.scoped_excerpt,
            uploaded_doc_name: snap.uploaded_doc_name,
            uploaded_doc_text: snap.uploaded_doc_text,
            runtime_env: WriterRuntimeEnv {
                clock: convert_clock(&snap.runtime_env.clock),
                document_title: snap.document_title,
                cursor_position: snap.cursor_position,
                selected_excerpt: snap.selected_text,
                document_revision: snap.revision,
            },
        }
    }

    fn raw_tool_catalog(&self) -> Vec<ToolSchemaSpec> {
        export_raw_tool_catalog()
    }

    fn execute_writer_tool(&mut self, tool_name: &str, mut args: Value) -> Result<ToolExecutionOutput, String> {
        if !gear_ai_writer::WriterToolRegistry::is_writer_domain_tool(tool_name) {
            return Err(format!("ServiceWriterPort blocked non-Writer tool `{tool_name}`."));
        }
        if let Some(obj) = args.as_object_mut() {
            obj.insert("document_id".to_string(), Value::String(self.doc_id.clone()));
            if let Some(rev) = self.service.document_state(&self.doc_id)
                && catalog().iter().any(|t| {
                    t.name == tool_name
                        && (t.schema)()
                            .get("properties")
                            .and_then(Value::as_object)
                            .is_some_and(|p| p.contains_key("expected_revision"))
                })
            {
                obj.insert("expected_revision".to_string(), Value::String(rev));
            }
        }
        let result = self
            .service
            .call(tool_name, &args)
            .map_err(|e| format!("{e:?}"))?;
        let rev_after = self.document_revision();
        Ok(ToolExecutionOutput {
            summary: format!("Đã thực thi `{tool_name}`"),
            result,
            revision_after: rev_after,
            affected_location: None,
        })
    }

    fn review_live_document(&self, user_prompt: Option<&str>) -> WriterDocumentReviewReport {
        let Some(doc) = self.service.document_ref(&self.doc_id) else {
            return WriterDocumentReviewReport::default();
        };
        let Some(flow) = doc.presentation().flow.as_deref() else {
            return WriterDocumentReviewReport::default();
        };
        let r = crate::gear_ai::writer::verify::review_flow_document(flow, user_prompt);
        WriterDocumentReviewReport {
            paragraph_count: r.paragraph_count,
            table_count: r.table_count,
            word_count: r.word_count,
            findings: r
                .findings
                .into_iter()
                .map(|f| WriterReviewFinding {
                    category: f.category.to_string(),
                    severity: f.severity.to_string(),
                    location: f.location,
                    paragraph_index: f.paragraph_index,
                    message: f.message,
                    excerpt: f.excerpt,
                    suggestion: f.suggestion,
                    safe_autofix: f.safe_autofix,
                })
                .collect(),
        }
    }

    fn count_leaked_control_markers(&self) -> usize {
        let Some(doc) = self.service.document_ref(&self.doc_id) else {
            return 0;
        };
        let Some(flow) = doc.presentation().flow.as_deref() else {
            return 0;
        };
        flow.body
            .iter()
            .filter(|b| match b {
                Block::Paragraph(p) => {
                    let t = p.text();
                    t.contains("[SPLIT_SIGN]")
                        || t.contains("[/SPLIT_SIGN]")
                        || t.contains("<｜DSML｜")
                        || t.contains("<|DSML|")
                }
                _ => false,
            })
            .count()
    }

    fn begin_undo_transaction(&mut self) -> Result<(), String> {
        let mark = self
            .service
            .begin_transaction(&self.doc_id)
            .map_err(|e| format!("{e:?}"))?;
        self.tx_mark = Some(mark);
        Ok(())
    }

    fn commit_undo_transaction(&mut self) -> Result<(), String> {
        if let Some(mark) = self.tx_mark.take() {
            let _ = self.service.commit_transaction(&self.doc_id, mark);
        }
        Ok(())
    }

    fn rollback_undo_transaction(&mut self) -> Result<bool, String> {
        if let Some(mark) = self.tx_mark.take() {
            return self
                .service
                .rollback_transaction(&self.doc_id, mark)
                .map_err(|e| format!("{e:?}"));
        }
        Ok(false)
    }
}

/// Controlled GearEngine port binding `gear-ai-spreadsheet` to one live Workbook in [`Service`].
pub struct ServiceSpreadsheetPort<'a> {
    service: &'a mut Service,
    wb_id: String,
    name: String,
    active_sheet: Option<String>,
    active_cell: Option<String>,
    selected_range: Option<String>,
    clock: RuntimeClockSnapshot,
    tx_mark: Option<GestureMark>,
}

impl<'a> ServiceSpreadsheetPort<'a> {
    pub fn new(
        service: &'a mut Service,
        wb_id: impl Into<String>,
        name: impl Into<String>,
    ) -> Result<Self, String> {
        let id = wb_id.into();
        if service.document_kind(&id) != Some(Kind::Workbook) {
            return Err(format!(
                "ServiceSpreadsheetPort rejected `{id}`: expected Kind::Workbook, found {:?}.",
                service.document_kind(&id)
            ));
        }
        Ok(Self {
            service,
            wb_id: id,
            name: name.into(),
            active_sheet: None,
            active_cell: None,
            selected_range: None,
            clock: SystemClock::now(),
            tx_mark: None,
        })
    }

    pub fn with_active_sheet(
        mut self,
        sheet: Option<String>,
        active_cell: Option<String>,
        selected_range: Option<String>,
    ) -> Self {
        self.active_sheet = sheet;
        self.active_cell = active_cell;
        self.selected_range = selected_range;
        self
    }
}

impl SpreadsheetWorkbookPort for ServiceSpreadsheetPort<'_> {
    fn workbook_id(&self) -> &str {
        &self.wb_id
    }

    fn workbook_revision(&self) -> String {
        self.service.document_state(&self.wb_id).unwrap_or_default()
    }

    fn worksheet_count(&self) -> usize {
        self.service
            .document_ref(&self.wb_id)
            .map_or(0, |d| d.presentation().slides.len())
    }

    fn capture_context(&self) -> SpreadsheetContextSnapshot {
        let env_clock = crate::clock::RuntimeClockSnapshot::from_parts(
            self.clock.year,
            self.clock.month,
            self.clock.day,
            self.clock.hour,
            self.clock.minute,
            self.clock.second,
            self.clock.utc_offset_minutes,
            self.clock.timezone_name.clone(),
            self.clock.locale.clone(),
        );
        let legacy_env =
            crate::agent::RuntimeEnvironmentContext::from_clock(&crate::clock::FixedClock(env_clock));
        let doc = self.service.document_ref(&self.wb_id);
        let snap = if let Some(d) = doc {
            crate::gear_ai::spreadsheet::context::SpreadsheetContextSnapshot::capture_from_presentation(
                self.wb_id.clone(),
                self.name.clone(),
                self.workbook_revision(),
                self.service.is_read_only(),
                d.is_dirty(),
                d.presentation(),
                self.active_sheet.clone(),
                self.active_cell.clone(),
                self.selected_range.clone(),
                legacy_env,
            )
        } else {
            let active = self.active_sheet.clone().unwrap_or_else(|| "Sheet1".to_string());
            return SpreadsheetContextSnapshot {
                workbook_id: self.wb_id.clone(),
                workbook_name: self.name.clone(),
                revision: self.workbook_revision(),
                read_only: self.service.is_read_only(),
                dirty: false,
                active_sheet: active.clone(),
                active_cell: self.active_cell.clone(),
                selected_range: self.selected_range.clone(),
                worksheets: Vec::new(),
                named_ranges: Vec::new(),
                active_sheet_sample_tsv: None,
                runtime_env: SpreadsheetRuntimeEnv {
                    clock: self.clock.clone(),
                    workbook_name: self.name.clone(),
                    active_sheet: active,
                    active_cell: self.active_cell.clone(),
                    selected_range: self.selected_range.clone(),
                    workbook_revision: self.workbook_revision(),
                },
            };
        };
        SpreadsheetContextSnapshot {
            workbook_id: snap.workbook_id,
            workbook_name: snap.workbook_name.clone(),
            revision: snap.revision.clone(),
            read_only: snap.read_only,
            dirty: snap.dirty,
            active_sheet: snap.active_sheet.clone(),
            active_cell: snap.active_cell.clone(),
            selected_range: snap.selected_range.clone(),
            worksheets: snap
                .worksheets
                .into_iter()
                .map(|w| WorksheetMeta {
                    index: w.index,
                    name: w.name,
                    visibility: w.visibility.to_string(),
                    used_range: w.used_range,
                    row_count: w.row_count,
                    col_count: w.col_count,
                    populated_cells: w.populated_cells,
                    formula_count: w.formula_count,
                    formula_error_count: w.formula_error_count,
                    first_data_row: w.first_data_row,
                    last_data_row: w.last_data_row,
                    headers: w
                        .headers
                        .into_iter()
                        .map(|(a, b, c)| (a, b, c.to_string()))
                        .collect(),
                    merge_count: w.merge_count,
                    hidden_rows: w.hidden_rows,
                    hidden_cols: w.hidden_cols,
                    has_autofilter: w.has_autofilter,
                    table_count: w.table_count,
                    pivot_count: w.pivot_count,
                    has_cross_sheet_refs: w.has_cross_sheet_refs,
                    summary_rows_detected: w.summary_rows_detected,
                })
                .collect(),
            named_ranges: snap.named_ranges,
            active_sheet_sample_tsv: snap.active_sheet_sample_tsv,
            runtime_env: SpreadsheetRuntimeEnv {
                clock: convert_clock(&snap.runtime_env.clock),
                workbook_name: snap.workbook_name,
                active_sheet: snap.active_sheet,
                active_cell: snap.active_cell,
                selected_range: snap.selected_range,
                workbook_revision: snap.revision,
            },
        }
    }

    fn raw_tool_catalog(&self) -> Vec<ToolSchemaSpec> {
        export_raw_tool_catalog()
    }

    fn execute_spreadsheet_tool(
        &mut self,
        tool_name: &str,
        mut args: Value,
    ) -> Result<ToolExecutionOutput, String> {
        if !gear_ai_spreadsheet::SpreadsheetToolRegistry::is_spreadsheet_domain_tool(tool_name) {
            return Err(format!(
                "ServiceSpreadsheetPort blocked non-Spreadsheet tool `{tool_name}`."
            ));
        }
        if let Some(obj) = args.as_object_mut() {
            obj.insert("document_id".to_string(), Value::String(self.wb_id.clone()));
            if let Some(rev) = self.service.document_state(&self.wb_id)
                && catalog().iter().any(|t| {
                    t.name == tool_name
                        && (t.schema)()
                            .get("properties")
                            .and_then(Value::as_object)
                            .is_some_and(|p| p.contains_key("expected_revision"))
                })
            {
                obj.insert("expected_revision".to_string(), Value::String(rev));
            }
        }
        let result = self
            .service
            .call(tool_name, &args)
            .map_err(|e| format!("{e:?}"))?;
        let rev_after = self.workbook_revision();
        let summary = if let Some(copied) = result.get("rows_copied").and_then(Value::as_u64) {
            format!("Đã thực thi `{tool_name}` ({copied} dòng)")
        } else {
            format!("Đã thực thi `{tool_name}`")
        };
        Ok(ToolExecutionOutput {
            result,
            revision_after: rev_after,
            summary,
            affected_location: args
                .get("target_range")
                .or_else(|| args.get("range"))
                .and_then(Value::as_str)
                .map(String::from),
        })
    }

    fn count_sheet_formula_errors(&self, sheet_name: &str) -> usize {
        let Some(doc) = self.service.document_ref(&self.wb_id) else {
            return 0;
        };
        let pres = doc.presentation();
        for (idx, slide) in pres.slides.iter().enumerate() {
            let name = slide.name.as_deref().or_else(|| {
                pres.workbook
                    .as_deref()
                    .and_then(|wb| wb.sheets.get(idx))
                    .map(|s| s.name.as_str())
            });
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

    fn begin_undo_transaction(&mut self) -> Result<(), String> {
        let mark = self
            .service
            .begin_transaction(&self.wb_id)
            .map_err(|e| format!("{e:?}"))?;
        self.tx_mark = Some(mark);
        Ok(())
    }

    fn commit_undo_transaction(&mut self) -> Result<(), String> {
        if let Some(mark) = self.tx_mark.take() {
            let _ = self.service.commit_transaction(&self.wb_id, mark);
        }
        Ok(())
    }

    fn rollback_undo_transaction(&mut self) -> Result<bool, String> {
        if let Some(mark) = self.tx_mark.take() {
            return self
                .service
                .rollback_transaction(&self.wb_id, mark)
                .map_err(|e| format!("{e:?}"));
        }
        Ok(false)
    }
}
