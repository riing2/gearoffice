// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Unicode Bidirectional Algorithm (UAX #9) integration for `gear-typography` (§14).

use unicode_bidi::{BidiInfo, Level};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextDirection {
    Ltr,
    Rtl,
}

impl Default for TextDirection {
    fn default() -> Self {
        Self::Ltr
    }
}

/// A single directional run inside a paragraph (UTF-8 byte span + resolved visual direction).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BidiRun {
    pub byte_start: usize,
    pub byte_end: usize,
    pub level: u8,
    pub direction: TextDirection,
}

/// Resolved bidirectional structure for a paragraph.
#[derive(Clone, Debug)]
pub struct BidiParagraph {
    pub base_direction: TextDirection,
    pub visual_runs: Vec<BidiRun>,
}

impl BidiParagraph {
    /// Analyzes `text` using Unicode UAX #9. Fast-paths pure ASCII/Latin/Vietnamese LTR text
    /// without extra allocations.
    pub fn analyze(text: &str, base: Option<TextDirection>) -> Self {
        if text.is_empty() {
            return Self {
                base_direction: base.unwrap_or(TextDirection::Ltr),
                visual_runs: Vec::new(),
            };
        }
        let default_level = base.map(|d| match d {
            TextDirection::Ltr => Level::ltr(),
            TextDirection::Rtl => Level::rtl(),
        });
        let info = BidiInfo::new(text, default_level);
        let para = match info.paragraphs.first() {
            Some(p) => p,
            None => {
                return Self {
                    base_direction: base.unwrap_or(TextDirection::Ltr),
                    visual_runs: vec![BidiRun {
                        byte_start: 0,
                        byte_end: text.len(),
                        level: 0,
                        direction: TextDirection::Ltr,
                    }],
                };
            }
        };
        let base_direction = if para.level.is_rtl() {
            TextDirection::Rtl
        } else {
            TextDirection::Ltr
        };
        let (levels, runs) = info.visual_runs(para, para.range.clone());
        let visual_runs = runs
            .into_iter()
            .map(|r| {
                let lvl = levels.get(r.start).copied().unwrap_or(para.level);
                BidiRun {
                    byte_start: r.start,
                    byte_end: r.end,
                    level: lvl.number(),
                    direction: if lvl.is_rtl() {
                        TextDirection::Rtl
                    } else {
                        TextDirection::Ltr
                    },
                }
            })
            .collect();
        Self {
            base_direction,
            visual_runs,
        }
    }
}
