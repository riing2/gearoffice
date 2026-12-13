// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Microsoft Word Spacing, Positioning, and Typographic Feature Semantics (§18).

use gear_model_primitives::{Emu, HalfPoint, Twip};

pub const NONBREAKING_SPACE: char = '\u{00A0}';
pub const NONBREAKING_HYPHEN: char = '\u{2011}';
pub const SOFT_HYPHEN: char = '\u{00AD}';

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VerticalAlignScript {
    Baseline,
    Superscript,
    Subscript,
}

impl Default for VerticalAlignScript {
    fn default() -> Self {
        Self::Baseline
    }
}

/// WordprocessingML run spacing and typographic positioning properties (`<w:rPr>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WordSpacingProps {
    /// Character spacing adjustment in Twips (positive = expanded, negative = condensed; `<w:spacing>`).
    pub char_spacing: Twip,
    /// Minimum font size (in HalfPoints) at which kerning activates (`<w:kern>`; `None` = off).
    pub kern_threshold: Option<HalfPoint>,
    /// Baseline shift in HalfPoints (`<w:position>`).
    pub baseline_shift: i32,
    /// Superscript / Subscript (`<w:vertAlign>`).
    pub vertical_script: VerticalAlignScript,
    /// Horizontal character scaling percentage (`100` = normal; `<w:w>`).
    pub horizontal_scale_pct: u16,
    /// Small caps (`<w:smallCaps>`).
    pub small_caps: bool,
    /// OpenType standard ligatures (`liga`; configurable, not hardcoded always-on).
    pub ligatures: bool,
    /// Default tab stop width in Twips (Word default = `720` twips = 0.5 inch).
    pub default_tab_stop: Twip,
    /// Word compatibility flag: `doNotExpandShiftReturn` (prevents stretching lines ending in `<w:br/>`).
    pub do_not_expand_shift_return: bool,
}

impl Default for WordSpacingProps {
    fn default() -> Self {
        Self {
            char_spacing: Twip(0),
            kern_threshold: None,
            baseline_shift: 0,
            vertical_script: VerticalAlignScript::Baseline,
            horizontal_scale_pct: 100,
            small_caps: false,
            ligatures: true,
            default_tab_stop: Twip(720),
            do_not_expand_shift_return: true,
        }
    }
}

impl WordSpacingProps {
    /// Returns whether OpenType `kern` feature should be enabled for `font_size`.
    #[inline]
    pub fn kerning_enabled_for(&self, font_size: HalfPoint) -> bool {
        self.kern_threshold.is_some_and(|min| font_size.0 >= min.0)
    }

    /// Effective font size accounting for Word's superscript/subscript scaling (~65%).
    #[inline]
    pub fn effective_font_size(&self, requested: HalfPoint) -> HalfPoint {
        match self.vertical_script {
            VerticalAlignScript::Baseline => requested,
            VerticalAlignScript::Superscript | VerticalAlignScript::Subscript => {
                HalfPoint(((requested.0 as f64) * 0.65).round().max(2.0) as u32)
            }
        }
    }

    /// Extra character spacing in EMU per glyph cluster.
    #[inline]
    pub fn char_spacing_emu(&self) -> Emu {
        self.char_spacing.to_emu().unwrap_or(Emu::ZERO)
    }

    /// Computes next tab stop position in EMU strictly greater than `current_x_emu`.
    pub fn next_tab_stop_emu(&self, current_x_emu: Emu, custom_stops: &[Emu]) -> Emu {
        for &stop in custom_stops {
            if stop.0 > current_x_emu.0 {
                return stop;
            }
        }
        let step = self.default_tab_stop.to_emu().unwrap_or(Emu(457_200)).0.max(1);
        let next = ((current_x_emu.0 / step) + 1) * step;
        Emu(next)
    }
}
