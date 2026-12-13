// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Independent Flow-Based WordprocessingML Document Model (ECMA-376 Part 1 §17).
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO direct or transitive `ibis-*` dependencies.
//! Distinguishes unspecified vs inherited vs explicit formatting (`Option<T>`), preserves
//! nested tables, section breaks, headers/footers, fields, numbering, and unknown XML markup.

use std::collections::{HashMap, HashSet};

use gear_model_primitives::{ColorSpec, DocumentId, HalfPoint, RevisionId, StableNodeId, Twip};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageOrientation {
    Portrait,
    Landscape,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionBreakType {
    NextPage,
    Continuous,
    EvenPage,
    OddPage,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SectionProps {
    pub page_width: Twip,
    pub page_height: Twip,
    pub orientation: PageOrientation,
    pub margin_top: Twip,
    pub margin_bottom: Twip,
    pub margin_left: Twip,
    pub margin_right: Twip,
    pub gutter: Twip,
    pub header_dist: Twip,
    pub footer_dist: Twip,
    pub break_type: SectionBreakType,
    pub columns: u16,
    pub different_first_page: bool,
    pub different_odd_even: bool,
}

impl Default for SectionProps {
    fn default() -> Self {
        Self {
            page_width: Twip::A4_WIDTH,
            page_height: Twip::A4_HEIGHT,
            orientation: PageOrientation::Portrait,
            margin_top: Twip::ONE_INCH,
            margin_bottom: Twip::ONE_INCH,
            margin_left: Twip::ONE_INCH,
            margin_right: Twip::ONE_INCH,
            gutter: Twip(0),
            header_dist: Twip(720),
            footer_dist: Twip(720),
            break_type: SectionBreakType::NextPage,
            columns: 1,
            different_first_page: false,
            different_odd_even: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParagraphAlign {
    Left,
    Center,
    Right,
    Justify,
    Distribute,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NumberingRef {
    pub num_id: u32,
    pub ilvl: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParagraphProps {
    pub style_id: Option<String>,
    pub align: Option<ParagraphAlign>,
    pub space_before: Option<Twip>,
    pub space_after: Option<Twip>,
    pub line_spacing: Option<Twip>,
    pub indent_left: Option<Twip>,
    pub indent_right: Option<Twip>,
    pub indent_first_line: Option<Twip>,
    pub indent_hanging: Option<Twip>,
    pub keep_with_next: Option<bool>,
    pub keep_lines: Option<bool>,
    pub page_break_before: Option<bool>,
    pub widow_control: Option<bool>,
    pub numbering: Option<NumberingRef>,
}

/// Run formatting preserving unspecified (`None`) vs explicit (`Some(true/false)`) semantics!
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunProps {
    pub style_id: Option<String>,
    pub font_ascii: Option<String>,
    pub font_east_asia: Option<String>,
    pub font_cs: Option<String>,
    pub font_size: Option<HalfPoint>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<String>,
    pub strike: Option<bool>,
    pub color: Option<ColorSpec>,
    pub highlight: Option<String>,
    pub lang: Option<String>,
}

impl RunProps {
    /// Merges `over` onto `self` (child overrides parent only where `Some`).
    pub fn merged_with(&self, over: &Self) -> Self {
        Self {
            style_id: over.style_id.clone().or_else(|| self.style_id.clone()),
            font_ascii: over.font_ascii.clone().or_else(|| self.font_ascii.clone()),
            font_east_asia: over.font_east_asia.clone().or_else(|| self.font_east_asia.clone()),
            font_cs: over.font_cs.clone().or_else(|| self.font_cs.clone()),
            font_size: over.font_size.or(self.font_size),
            bold: over.bold.or(self.bold),
            italic: over.italic.or(self.italic),
            underline: over.underline.clone().or_else(|| self.underline.clone()),
            strike: over.strike.or(self.strike),
            color: over.color.clone().or_else(|| self.color.clone()),
            highlight: over.highlight.clone().or_else(|| self.highlight.clone()),
            lang: over.lang.clone().or_else(|| self.lang.clone()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InlineContent {
    Text { text: String, preserve_space: bool },
    Tab,
    SoftBreak,
    PageBreak,
    DrawingPlaceholder { rel_id: Option<String>, raw_xml: Vec<u8> },
    Field { instruction: String, result: String },
    FootnoteRef(u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub id: StableNodeId,
    pub props: RunProps,
    pub content: Vec<InlineContent>,
}

impl Run {
    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        for c in &self.content {
            match c {
                InlineContent::Text { text, .. } => out.push_str(text),
                InlineContent::Tab => out.push('\t'),
                InlineContent::SoftBreak => out.push('\n'),
                InlineContent::Field { result, .. } => out.push_str(result),
                _ => {}
            }
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paragraph {
    pub id: StableNodeId,
    /// 0-based body paragraph index in source XML (for targeted lossless patching).
    pub source_index: usize,
    pub props: ParagraphProps,
    pub runs: Vec<Run>,
    pub section_break: Option<SectionProps>,
}

impl Paragraph {
    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        for r in &self.runs {
            out.push_str(&r.plain_text());
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerticalMerge {
    Restart,
    Continue,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableCell {
    pub id: StableNodeId,
    pub grid_span: u16,
    pub v_merge: Option<VerticalMerge>,
    pub width: Option<Twip>,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableRow {
    pub id: StableNodeId,
    pub is_header: bool,
    pub cant_split: bool,
    pub cells: Vec<TableCell>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordTable {
    pub id: StableNodeId,
    pub grid_cols: Vec<Twip>,
    pub rows: Vec<TableRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Paragraph(Paragraph),
    Table(WordTable),
    PreservedUnknown(Vec<u8>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordStyleDef {
    pub style_id: String,
    pub name: Option<String>,
    pub kind: String, // "paragraph" | "character" | "table" | "numbering"
    pub based_on: Option<String>,
    pub p_props: ParagraphProps,
    pub r_props: RunProps,
}

/// Word style sheet supporting `basedOn` cascade with cycle detection (§22).
#[derive(Clone, Debug, Default)]
pub struct WordStyleSheet {
    pub doc_defaults_r: RunProps,
    pub doc_defaults_p: ParagraphProps,
    pub styles: HashMap<String, WordStyleDef>,
}

impl WordStyleSheet {
    /// Resolves effective [`RunProps`] following `basedOn` chain while guarding against cycles.
    pub fn resolve_run_props(&self, style_id: Option<&str>, direct: &RunProps) -> RunProps {
        let mut chain = Vec::new();
        let mut visited = HashSet::new();
        let mut cur = style_id;
        while let Some(id) = cur {
            if !visited.insert(id) {
                break; // Cycle detected!
            }
            if let Some(def) = self.styles.get(id) {
                chain.push(&def.r_props);
                cur = def.based_on.as_deref();
            } else {
                break;
            }
        }
        let mut acc = self.doc_defaults_r.clone();
        for layer in chain.into_iter().rev() {
            acc = acc.merged_with(layer);
        }
        acc.merged_with(direct)
    }
}

/// Root independent flow-based Word document model.
#[derive(Clone, Debug)]
pub struct WriterDocument {
    pub id: DocumentId,
    pub revision: RevisionId,
    pub main_part: String,
    pub body: Vec<Block>,
    pub final_section: SectionProps,
    pub styles: WordStyleSheet,
    pub has_track_changes: bool,
    pub has_comments: bool,
    pub has_vba: bool,
}

impl WriterDocument {
    pub fn paragraph_count(&self) -> usize {
        self.body
            .iter()
            .filter(|b| matches!(b, Block::Paragraph(_)))
            .count()
    }

    pub fn table_count(&self) -> usize {
        self.body
            .iter()
            .filter(|b| matches!(b, Block::Table(_)))
            .count()
    }
}
