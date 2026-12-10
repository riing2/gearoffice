// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearOffice unified brand color system (`AGENTS.md` §12).

/// RGB hex color pair (`primary`, `accent`) for a GearOffice module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModuleBrandColors {
    pub primary_rgb: u32,
    pub accent_rgb: u32,
}

pub const GEAROFFICE_PRIMARY_RGB: u32 = 0x14243D;
pub const GEAROFFICE_SECONDARY_RGB: u32 = 0x243B55;
pub const GEAROFFICE_ACCENT_RGB: u32 = 0x3B82F6;

pub const WRITER_COLORS: ModuleBrandColors = ModuleBrandColors {
    primary_rgb: 0x2563EB,
    accent_rgb: 0x60A5FA,
};

pub const SPREADSHEET_COLORS: ModuleBrandColors = ModuleBrandColors {
    primary_rgb: 0x16834A,
    accent_rgb: 0x4ADE80,
};

pub const PRESENTATION_COLORS: ModuleBrandColors = ModuleBrandColors {
    primary_rgb: 0xEA580C,
    accent_rgb: 0xFB923C,
};

pub const AI_COLORS: ModuleBrandColors = ModuleBrandColors {
    primary_rgb: 0x7C3AED,
    accent_rgb: 0xA78BFA,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_brand_colors_are_distinct() {
        assert_ne!(WRITER_COLORS.primary_rgb, SPREADSHEET_COLORS.primary_rgb);
        assert_ne!(SPREADSHEET_COLORS.primary_rgb, PRESENTATION_COLORS.primary_rgb);
        assert_ne!(PRESENTATION_COLORS.primary_rgb, AI_COLORS.primary_rgb);
    }
}
