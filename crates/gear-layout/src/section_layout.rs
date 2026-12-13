// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Section Geometry & Break Semantics (`gear-layout` 1.0, §19, §20).

use gear_model_primitives::{Emu, SizeEmu, Twip};
use gear_writer_model::{PageOrientation, SectionBreakType, SectionProps};

use crate::geometry::{MarginsEmu, PageGeometry};

/// Resolves exact physical page dimensions and margins from `SectionProps` without altering source setup.
pub fn page_geometry_from_section(
    sect: &SectionProps,
    page_number_1based: u32,
    mirror_margins: bool,
) -> PageGeometry {
    let w_emu = sect.page_width.to_emu().unwrap_or(Emu::A4_WIDTH);
    let h_emu = sect.page_height.to_emu().unwrap_or(Emu::A4_HEIGHT);
    let page_size = match sect.orientation {
        PageOrientation::Portrait => SizeEmu {
            width: w_emu,
            height: h_emu,
        },
        PageOrientation::Landscape => {
            if w_emu >= h_emu {
                SizeEmu {
                    width: w_emu,
                    height: h_emu,
                }
            } else {
                SizeEmu {
                    width: h_emu,
                    height: w_emu,
                }
            }
        }
    };
    let margins = MarginsEmu {
        top: sect.margin_top.to_emu().unwrap_or(Emu(914_400)),
        bottom: sect.margin_bottom.to_emu().unwrap_or(Emu(914_400)),
        left: sect.margin_left.to_emu().unwrap_or(Emu(914_400)),
        right: sect.margin_right.to_emu().unwrap_or(Emu(914_400)),
        gutter: sect.gutter.to_emu().unwrap_or(Emu::ZERO),
        header_dist: sect.header_dist.to_emu().unwrap_or(Emu(457_200)),
        footer_dist: sect.footer_dist.to_emu().unwrap_or(Emu(457_200)),
    };
    let col_spacing = Twip(720).to_emu().unwrap_or(Emu(457_200)); // 0.5 in default column gap
    let is_even = page_number_1based % 2 == 0;
    PageGeometry::new(
        page_size,
        margins,
        sect.columns.max(1),
        col_spacing,
        is_even,
        mirror_margins,
    )
}

/// Computes how many pages a section break advances from `current_page_1based`.
pub fn pages_to_advance_for_section_break(
    break_type: SectionBreakType,
    current_page_1based: u32,
) -> u32 {
    match break_type {
        SectionBreakType::Continuous => 0,
        SectionBreakType::NextPage => 1,
        SectionBreakType::OddPage => {
            if (current_page_1based + 1) % 2 == 1 {
                1
            } else {
                2
            }
        }
        SectionBreakType::EvenPage => {
            if (current_page_1based + 1) % 2 == 0 {
                1
            } else {
                2
            }
        }
    }
}
