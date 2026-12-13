// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Independent Authoritative PresentationML Document Model (ECMA-376 Part 1 §19).
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO direct or transitive `ibis-*` dependencies.
//! Uses exact EMU coordinates, stable node IDs, and preserves masters, layouts, themes,
//! shapes, groups, connectors, notes, comments, transitions, and animation timing trees.

use std::collections::HashMap;

use gear_model_primitives::{
    ColorSpec, DocumentId, Emu, HalfPoint, RectEmu, RevisionId, RgbColor, SizeEmu, StableNodeId,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAnchor {
    Top,
    Middle,
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAutoFit {
    None,
    Normal,
    Shape,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextVertical {
    Horizontal,
    Vertical,
    Vertical270,
    WordArtVertical,
}

/// Exact 2D shape transform in EMU (`<a:xfrm>`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShapeTransform {
    pub rect_emu: RectEmu,
    /// Rotation in 1/60,000th of a degree (ECMA-376 `rot` attribute).
    pub rotation_60000ths: i32,
    pub flip_h: bool,
    pub flip_v: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShapeFill {
    None,
    Solid { color: ColorSpec, alpha_100000ths: u32 },
    GradientPreserved(Vec<u8>),
    PictureRef { rel_id: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShapeLine {
    pub width_emu: Emu,
    pub color: Option<ColorSpec>,
    pub dash_preset: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShapeShadow {
    pub blur_radius_emu: Emu,
    pub distance_emu: Emu,
    pub direction_60000ths: i32,
    pub color: Option<ColorSpec>,
}

/// Percentage crop in 1/100,000ths (`<a:srcRect>`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageCrop {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlideTextRun {
    pub id: StableNodeId,
    pub text: String,
    pub font_family: Option<String>,
    pub font_size: Option<HalfPoint>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub color: Option<ColorSpec>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlideParagraph {
    pub id: StableNodeId,
    pub align: Option<String>,
    pub runs: Vec<SlideTextRun>,
}

impl SlideParagraph {
    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        for r in &self.runs {
            out.push_str(&r.text);
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextBody {
    pub anchor: TextAnchor,
    pub autofit: TextAutoFit,
    pub vertical: TextVertical,
    pub paragraphs: Vec<SlideParagraph>,
}

impl Default for TextBody {
    fn default() -> Self {
        Self {
            anchor: TextAnchor::Top,
            autofit: TextAutoFit::None,
            vertical: TextVertical::Horizontal,
            paragraphs: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlideTableCell {
    pub id: StableNodeId,
    pub grid_span: u16,
    pub row_span: u16,
    pub text: TextBody,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlideTableRow {
    pub height_emu: Emu,
    pub cells: Vec<SlideTableCell>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SlideShapeKind {
    TextBox {
        preset_geometry: Option<String>,
        text: TextBody,
    },
    Geometry {
        preset: String,
        custom_geometry_preserved: bool,
        text: Option<TextBody>,
    },
    Picture {
        rel_id: String,
        media_part: Option<String>,
        crop: ImageCrop,
    },
    Table {
        col_widths_emu: Vec<Emu>,
        rows: Vec<SlideTableRow>,
    },
    Chart {
        rel_id: String,
        chart_part: Option<String>,
    },
    Group {
        child_offset_emu: (Emu, Emu),
        child_ext_emu: SizeEmu,
        children: Vec<SlideShape>,
    },
    Connector {
        preset: String,
        start_shape_id: Option<u32>,
        end_shape_id: Option<u32>,
    },
    PreservedUnknown(Vec<u8>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlideShape {
    pub id: StableNodeId,
    /// Original `<p:cNvPr id="..."/>` for targeted XML patching.
    pub xml_shape_id: u32,
    pub name: String,
    pub transform: ShapeTransform,
    pub kind: SlideShapeKind,
    pub fill: Option<ShapeFill>,
    pub line: Option<ShapeLine>,
    pub shadow: Option<ShapeShadow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlideTransition {
    pub kind: String,
    pub duration_ms: Option<u32>,
    pub advance_on_click: bool,
    pub advance_after_ms: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlideComment {
    pub author_id: u32,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct SlideNode {
    pub id: StableNodeId,
    pub slide_index: usize,
    pub xml_slide_id: u32,
    pub rel_id: String,
    pub part_path: String,
    pub layout_part: Option<String>,
    pub notes_part: Option<String>,
    pub hidden: bool,
    /// Progressive loading flag: `false` until this slide's XML is parsed on demand!
    pub loaded: bool,
    pub shapes: Vec<SlideShape>,
    pub notes_text: Option<String>,
    pub comments: Vec<SlideComment>,
    pub transition: Option<SlideTransition>,
    pub has_animations_timing: bool,
}

#[derive(Clone, Debug)]
pub struct SlideMasterRef {
    pub rel_id: String,
    pub part_path: String,
    pub theme_part: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SlideLayoutRef {
    pub part_path: String,
    pub name: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct PresentationTheme {
    pub major_latin: Option<String>,
    pub minor_latin: Option<String>,
    pub colors: HashMap<String, RgbColor>,
}

/// Root authoritative PresentationML document model.
#[derive(Clone, Debug)]
pub struct PresentationDocument {
    pub id: DocumentId,
    pub revision: RevisionId,
    pub main_part: String,
    pub slide_size: SizeEmu,
    pub slides: Vec<SlideNode>,
    pub masters: Vec<SlideMasterRef>,
    pub layouts: Vec<SlideLayoutRef>,
    pub theme: PresentationTheme,
    pub has_vba: bool,
    pub has_digital_signatures: bool,
}

impl PresentationDocument {
    pub fn slide_count(&self) -> usize {
        self.slides.len()
    }

    pub fn loaded_slide_count(&self) -> usize {
        self.slides.iter().filter(|s| s.loaded).count()
    }
}

/// Capability gate separating native read / render / edit / save (§8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresentationCapabilityGate {
    pub native_read_supported: bool,
    pub native_render_supported: bool,
    pub native_edit_supported: bool,
    pub native_save_supported: bool,
    pub unsupported_reasons: Vec<String>,
}

impl PresentationCapabilityGate {
    pub fn evaluate(doc: &PresentationDocument) -> Self {
        let mut reasons = Vec::new();
        if doc.has_digital_signatures {
            reasons.push("presentation contains digital signatures".to_string());
        }
        if doc.slides.iter().any(|s| s.has_animations_timing) {
            reasons.push("slide timing/animation playback uses legacy fallback (preserved on save)".to_string());
        }
        if doc.slides.iter().any(|s| {
            s.shapes
                .iter()
                .any(|sh| matches!(sh.kind, SlideShapeKind::Chart { .. } | SlideShapeKind::PreservedUnknown(_)))
        }) {
            reasons.push("slide contains embedded chart or unknown drawing (preserved on save)".to_string());
        }
        Self {
            native_read_supported: true,
            native_render_supported: reasons.is_empty(),
            native_edit_supported: !doc.has_digital_signatures,
            native_save_supported: true,
            unsupported_reasons: reasons,
        }
    }
}
