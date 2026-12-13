// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! `gear-model-primitives` — Independent Shared Neutral Document Primitives (ECMA-376).
//!
//! Provenance: VERIFIED INDEPENDENT — ZERO direct or transitive `ibis-*` dependencies.
//! Dependency chain: `gear-model-primitives -> gear-core`.
//!
//! Exact Office unit invariants (ECMA-376 Part 1):
//! - `1 inch = 914,400 EMU = 1,440 twips = 72 points = 144 half-points`
//! - `1 point = 12,700 EMU = 20 twips`
//! - `1 twip = 635 EMU`

use std::sync::atomic::{AtomicU64, Ordering};

pub const EMU_PER_INCH: i64 = 914_400;
pub const EMU_PER_POINT: i64 = 12_700;
pub const EMU_PER_TWIP: i64 = 635;
pub const EMU_PER_HALF_POINT: i64 = 6_350;
pub const TWIPS_PER_INCH: i64 = 1_440;
pub const TWIPS_PER_POINT: i64 = 20;

/// English Metric Unit (`1/914,400` inch), checked integer arithmetic.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Emu(pub i64);

/// Twentieth of a point (`1/1,440` inch = `635` EMU), standard WordprocessingML length unit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Twip(pub i64);

/// Half-point (`1/144` inch = `6,350` EMU), standard WordprocessingML `<w:sz>` font size unit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HalfPoint(pub u32);

impl Emu {
    pub const ZERO: Self = Self(0);
    pub const A4_WIDTH: Self = Self(7_560_310); // 210 mm ≈ 11,906 twips
    pub const A4_HEIGHT: Self = Self(10_692_130); // 297 mm ≈ 16,838 twips

    #[inline]
    pub const fn from_twips(twips: Twip) -> Option<Self> {
        match twips.0.checked_mul(EMU_PER_TWIP) {
            Some(v) => Some(Self(v)),
            None => None,
        }
    }

    #[inline]
    pub const fn from_points_int(pt: i64) -> Option<Self> {
        match pt.checked_mul(EMU_PER_POINT) {
            Some(v) => Some(Self(v)),
            None => None,
        }
    }

    #[inline]
    pub const fn from_half_points(hp: HalfPoint) -> Self {
        Self(hp.0 as i64 * EMU_PER_HALF_POINT)
    }

    #[inline]
    pub const fn to_twips_round(self) -> Twip {
        if self.0 >= 0 {
            Twip((self.0 + EMU_PER_TWIP / 2) / EMU_PER_TWIP)
        } else {
            Twip((self.0 - EMU_PER_TWIP / 2) / EMU_PER_TWIP)
        }
    }

    #[inline]
    pub fn to_points_f64(self) -> f64 {
        self.0 as f64 / EMU_PER_POINT as f64
    }

    #[inline]
    pub fn checked_add(self, rhs: Self) -> Option<Self> {
        self.0.checked_add(rhs.0).map(Self)
    }

    #[inline]
    pub fn checked_sub(self, rhs: Self) -> Option<Self> {
        self.0.checked_sub(rhs.0).map(Self)
    }
}

impl Twip {
    pub const A4_WIDTH: Self = Self(11_906);
    pub const A4_HEIGHT: Self = Self(16_838);
    pub const ONE_INCH: Self = Self(TWIPS_PER_INCH);

    #[inline]
    pub const fn to_emu(self) -> Option<Emu> {
        Emu::from_twips(self)
    }

    #[inline]
    pub fn to_points_f64(self) -> f64 {
        self.0 as f64 / TWIPS_PER_POINT as f64
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SizeEmu {
    pub width: Emu,
    pub height: Emu,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct RectEmu {
    pub x: Emu,
    pub y: Emu,
    pub width: Emu,
    pub height: Emu,
}

/// Exact 24-bit RGB color (`0xRRGGBB`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct RgbColor(pub u32);

impl RgbColor {
    pub const BLACK: Self = Self(0x000000);
    pub const WHITE: Self = Self(0xFFFFFF);

    pub fn from_hex(hex: &str) -> Option<Self> {
        let h = hex.trim().strip_prefix('#').unwrap_or(hex.trim());
        if h.len() == 6 {
            u32::from_str_radix(h, 16).ok().map(Self)
        } else if h.len() == 8 {
            u32::from_str_radix(h, 16).ok().map(|v| Self(v & 0x00FF_FFFF))
        } else {
            None
        }
    }

    pub fn to_hex(self) -> String {
        format!("{:06X}", self.0 & 0x00FF_FFFF)
    }
}

/// Neutral color reference preserving OOXML theme/tint semantics without premature flattening.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ColorSpec {
    Auto,
    Rgb(RgbColor),
    Theme {
        slot: String,
        tint: Option<u8>,
        shade: Option<u8>,
    },
}

/// Stable unique identity for documents, nodes, and resources (NEVER position/index!).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DocumentId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StableNodeId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ResourceId(pub u64);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RevisionId(pub u64);

static NEXT_DOC_ID: AtomicU64 = AtomicU64::new(1);
static NEXT_NODE_ID: AtomicU64 = AtomicU64::new(1);
static NEXT_RES_ID: AtomicU64 = AtomicU64::new(1);

impl DocumentId {
    pub fn next() -> Self {
        Self(NEXT_DOC_ID.fetch_add(1, Ordering::Relaxed))
    }
}

impl StableNodeId {
    pub fn next() -> Self {
        Self(NEXT_NODE_ID.fetch_add(1, Ordering::Relaxed))
    }
}

impl ResourceId {
    pub fn next() -> Self {
        Self(NEXT_RES_ID.fetch_add(1, Ordering::Relaxed))
    }
}

impl RevisionId {
    #[inline]
    pub const fn bump(self) -> Self {
        Self(self.0.saturating_add(1))
    }
}
