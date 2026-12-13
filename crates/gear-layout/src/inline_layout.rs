// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Single-Source Inline Layout Stream Builder (`gear-layout` 1.0, §10, §26, §35).
//!
//! Converts `gear_writer_model::Paragraph` runs into a unified `ParagraphInlineStream`
//! shaped directly by `gear_typography::ShapingEngine` so layout and rendering ALWAYS
//! share the exact same glyph positions.

use gear_model_primitives::{Emu, HalfPoint, StableNodeId};
use gear_typography::{
    FontDatabase, FontDescriptor, FontStyle, FontWeight, ParagraphInlineStream, ShapedRun,
    ShapingEngine, TextDirection, WordSpacingProps,
};
use gear_writer_model::{InlineContent, Paragraph, WordStyleSheet};

/// Mapping from a paragraph-unified byte span back to its originating `StableNodeId` run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineRunMap {
    pub run_id: StableNodeId,
    pub run_index: usize,
    pub byte_start: usize,
    pub byte_end: usize,
    pub font_family: String,
    pub font_size: HalfPoint,
    pub bold: bool,
    pub italic: bool,
}

/// Prepared inline content for a single paragraph, ready for multi-run line breaking.
#[derive(Clone, Debug)]
pub struct PreparedParagraphInlines {
    pub paragraph_id: StableNodeId,
    pub stream: ParagraphInlineStream,
    pub run_maps: Vec<InlineRunMap>,
    pub has_page_break: bool,
    pub footnote_refs: Vec<u32>,
    pub default_line_height_emu: Emu,
    pub default_baseline_emu: Emu,
}

/// Shapes all runs of `paragraph` via `gear-typography` into a single-source inline stream.
pub fn prepare_paragraph_inlines(
    paragraph: &Paragraph,
    styles: &WordStyleSheet,
    font_db: &FontDatabase,
    direction: TextDirection,
    default_tab_stop_emu: Emu,
) -> PreparedParagraphInlines {
    let shaper = ShapingEngine::new(font_db);
    let mut stream = ParagraphInlineStream::new();
    let mut run_maps = Vec::with_capacity(paragraph.runs.len());
    let mut has_page_break = false;
    let mut footnote_refs = Vec::new();
    let mut max_line_h: i64 = 0;
    let mut max_baseline: i64 = 0;

    let para_style_id = paragraph.props.style_id.as_deref();
    let spacing = WordSpacingProps::default();

    for (run_index, run) in paragraph.runs.iter().enumerate() {
        let base_from_para = styles.resolve_run_props(para_style_id, &Default::default());
        let resolved = base_from_para.merged_with(&run.props);
        let family = resolved
            .font_ascii
            .clone()
            .unwrap_or_else(|| "Times New Roman".to_string());
        let font_size = resolved.font_size.unwrap_or(HalfPoint(24)); // 12pt fallback
        let bold = resolved.bold.unwrap_or(false);
        let italic = resolved.italic.unwrap_or(false);

        let mut desc = FontDescriptor::new(family.clone());
        if bold {
            desc.weight = FontWeight::BOLD;
        }
        if italic {
            desc.style = FontStyle::Italic;
        }

        for content in &run.content {
            match content {
                InlineContent::Text { text, .. } => {
                    let byte_start = stream.full_text.len();
                    let shaped: ShapedRun =
                        shaper.shape_run(text, &desc, font_size, direction, &spacing);
                    if let Some(m) = shaped.line_metrics {
                        max_line_h = max_line_h.max(m.single_line_height_emu.0);
                        max_baseline = max_baseline.max(m.baseline_emu.0);
                    }
                    let byte_end = byte_start + shaped.text.len();
                    stream.push_shaped_run(run_index, shaped);
                    run_maps.push(InlineRunMap {
                        run_id: run.id,
                        run_index,
                        byte_start,
                        byte_end,
                        font_family: family.clone(),
                        font_size,
                        bold,
                        italic,
                    });
                }
                InlineContent::Field { result, .. } => {
                    let byte_start = stream.full_text.len();
                    let shaped = shaper.shape_run(result, &desc, font_size, direction, &spacing);
                    if let Some(m) = shaped.line_metrics {
                        max_line_h = max_line_h.max(m.single_line_height_emu.0);
                        max_baseline = max_baseline.max(m.baseline_emu.0);
                    }
                    let byte_end = byte_start + shaped.text.len();
                    stream.push_shaped_run(run_index, shaped);
                    run_maps.push(InlineRunMap {
                        run_id: run.id,
                        run_index,
                        byte_start,
                        byte_end,
                        font_family: family.clone(),
                        font_size,
                        bold,
                        italic,
                    });
                }
                InlineContent::Tab => {
                    stream.push_tab(run_index, default_tab_stop_emu);
                }
                InlineContent::SoftBreak => {
                    stream.push_explicit_break(run_index);
                }
                InlineContent::PageBreak => {
                    has_page_break = true;
                }
                InlineContent::DrawingPlaceholder { .. } => {
                    // Default 1-inch square placeholder until full DrawingML extent is supplied.
                    stream.push_inline_object(run_index, Emu(914_400), Emu(914_400));
                }
                InlineContent::FootnoteRef(id) => {
                    footnote_refs.push(*id);
                }
            }
        }
    }

    // Empty paragraph still occupies one line height based on its resolved style font size!
    if max_line_h == 0 {
        let resolved = styles.resolve_run_props(para_style_id, &Default::default());
        let font_size = resolved.font_size.unwrap_or(HalfPoint(24));
        let em = (font_size.0 as i64) * gear_model_primitives::EMU_PER_HALF_POINT;
        max_line_h = (em * 115) / 100;
        max_baseline = (em * 85) / 100;
    }

    PreparedParagraphInlines {
        paragraph_id: paragraph.id,
        stream,
        run_maps,
        has_page_break,
        footnote_refs,
        default_line_height_emu: Emu(max_line_h),
        default_baseline_emu: Emu(max_baseline),
    }
}
