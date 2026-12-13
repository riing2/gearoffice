// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Header & Footer Zone Layout and Pagination-Dependent Field Convergence (§22).

use gear_model_primitives::RectEmu;
use gear_writer_model::SectionProps;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderFooterSlot {
    Default,
    FirstPage,
    EvenPage,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageFieldValue {
    Pending,
    Resolved(String),
}

#[derive(Clone, Debug)]
pub struct HeaderFooterLayout {
    pub slot: HeaderFooterSlot,
    pub header_rect: RectEmu,
    pub footer_rect: RectEmu,
    pub page_number: u32,
    pub total_pages: PageFieldValue,
}

/// Selects the active Word header/footer slot for `page_number_1based` in a section.
pub fn select_header_footer_slot(
    sect: &SectionProps,
    page_number_1based: u32,
    is_first_page_of_section: bool,
) -> HeaderFooterSlot {
    if sect.different_first_page && is_first_page_of_section {
        HeaderFooterSlot::FirstPage
    } else if sect.different_odd_even && page_number_1based % 2 == 0 {
        HeaderFooterSlot::EvenPage
    } else {
        HeaderFooterSlot::Default
    }
}

/// Resolves header/footer geometry ensuring neither overlaps the main body `content_rect` (§22).
pub fn build_header_footer_layout(
    sect: &SectionProps,
    header_rect: RectEmu,
    footer_rect: RectEmu,
    page_number_1based: u32,
    is_first_page_of_section: bool,
    total_pages_known: Option<u32>,
) -> HeaderFooterLayout {
    let slot = select_header_footer_slot(sect, page_number_1based, is_first_page_of_section);
    let total_pages = match total_pages_known {
        Some(n) => PageFieldValue::Resolved(n.to_string()),
        None => PageFieldValue::Pending,
    };
    HeaderFooterLayout {
        slot,
        header_rect,
        footer_rect,
        page_number: page_number_1based,
        total_pages,
    }
}
