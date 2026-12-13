// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Neutral Document Display List (`gear-render` 1.0, §8, §9).
//!
//! 100% independent of GPUI and `ibis-office-render`.
//! Uses exact integer EMU page coordinates so zoom ONLY scales at the GPU adapter boundary
//! without altering logical document geometry.

use gear_model_primitives::{DocumentId, Emu, HalfPoint, RectEmu, RevisionId, RgbColor, StableNodeId};
use gear_typography::{FontFaceId, TextDirection};

/// Single pre-positioned glyph inside a `DrawGlyphRun` command (directly from `GearTypography`!).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PositionedGlyph {
    pub glyph_id: u32,
    pub cluster_byte_offset: usize,
    pub x_emu: Emu,
    pub y_emu: Emu,
    pub advance_emu: Emu,
    pub is_missing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextDecorationKind {
    Underline,
    DoubleUnderline,
    WavyUnderline,
    Strikethrough,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageWrapMode {
    Inline,
    Square,
    Tight,
    Through,
    TopAndBottom,
    BehindText,
    InFrontOfText,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawingAnchorKind {
    Inline,
    PageAnchored,
    ParagraphAnchored,
    MarginAnchored,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageCropMilli {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

/// Neutral platform-agnostic render commands in exact EMU page coordinates (§8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenderCommand {
    DrawRectangle {
        source_node: Option<StableNodeId>,
        rect_emu: RectEmu,
        fill_color: RgbColor,
        alpha_u8: u8,
    },
    DrawBorder {
        source_node: Option<StableNodeId>,
        x0_emu: Emu,
        y0_emu: Emu,
        x1_emu: Emu,
        y1_emu: Emu,
        thickness_emu: Emu,
        color: RgbColor,
    },
    DrawGlyphRun {
        source_node: StableNodeId,
        face_id: FontFaceId,
        font_size: HalfPoint,
        direction: TextDirection,
        color: RgbColor,
        baseline_y_emu: Emu,
        glyphs: Vec<PositionedGlyph>,
    },
    DrawTextDecoration {
        source_node: StableNodeId,
        kind: TextDecorationKind,
        rect_emu: RectEmu,
        color: RgbColor,
    },
    DrawImage {
        source_node: StableNodeId,
        resource_key: String,
        rect_emu: RectEmu,
        crop: ImageCropMilli,
        wrap_mode: ImageWrapMode,
        anchor_kind: DrawingAnchorKind,
        z_order: i32,
        rotation_milli_deg: i32,
    },
    DrawPath {
        source_node: Option<StableNodeId>,
        points_emu: Vec<(Emu, Emu)>,
        stroke_width_emu: Emu,
        color: RgbColor,
    },
    PushClip {
        rect_emu: RectEmu,
    },
    PopClip,
    Transform {
        translate_x_emu: Emu,
        translate_y_emu: Emu,
        scale_milli: u32,
    },
    SelectionHighlight {
        rect_emu: RectEmu,
        color: RgbColor,
        alpha_u8: u8,
    },
    Caret {
        rect_emu: RectEmu,
        color: RgbColor,
    },
}

/// Cached immutable display list for one physical page (excluding transient caret/selection overlay
/// so moving the caret NEVER rebuilds the page display list, §13!).
#[derive(Clone, Debug)]
pub struct PageDisplayList {
    pub document_id: DocumentId,
    pub document_revision: RevisionId,
    pub page_index: usize,
    pub page_number: u32,
    pub page_revision: u64,
    pub page_width_emu: Emu,
    pub page_height_emu: Emu,
    pub commands: Vec<RenderCommand>,
    pub estimated_bytes: usize,
}

impl PageDisplayList {
    pub fn recompute_estimated_bytes(&mut self) {
        let mut bytes = std::mem::size_of::<Self>()
            + self.commands.len() * std::mem::size_of::<RenderCommand>();
        for cmd in &self.commands {
            if let RenderCommand::DrawGlyphRun { glyphs, .. } = cmd {
                bytes += glyphs.len() * std::mem::size_of::<PositionedGlyph>();
            }
        }
        self.estimated_bytes = bytes;
    }
}

/// Lightweight per-frame transient overlay (caret + selection highlights) composited on top
/// of a cached `PageDisplayList` with ZERO page rebuild!
#[derive(Clone, Debug, Default)]
pub struct PageInteractionOverlay {
    pub page_index: usize,
    pub commands: Vec<RenderCommand>,
}
