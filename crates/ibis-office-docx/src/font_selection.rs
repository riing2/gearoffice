// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! Font properties of selected characters, using the same script slots as document rendering.
use ibis_doc_model::FlowRunStyle;

const DEFAULT_FONT: &str = "游明朝";

pub(crate) fn clicked_offset(offset: usize, at_selection_end: bool, length: usize) -> usize {
    if at_selection_end { offset.min(length) } else { offset.saturating_add(1).min(length) }
}

pub(crate) fn caret_font(style: &FlowRunStyle, character: char) -> String {
    style.font_for(character).unwrap_or(DEFAULT_FONT).to_string()
}

pub(crate) fn selected_fonts(style: &FlowRunStyle, text: &str, from: usize, to: usize) -> Vec<(String, u32)> {
    let mut result: Vec<(String, u32)> = Vec::new();
    for character in text.chars().skip(from).take(to.saturating_sub(from)) {
        let font = style.font_for(character).unwrap_or(DEFAULT_FONT);
        let size = style.size_for(character);
        if !result.iter().any(|(name, points)| name == font && *points == size) {
            result.push((font.to_string(), size));
        }
    }
    result
}

pub(crate) fn common_font(items: &[(String, u32)]) -> Option<String> {
    let (first, _) = items.first()?;
    Some(if items.iter().all(|(font, _)| font == first) { first.clone() } else { String::new() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_doc_model::{RunChange, RunFormat};

    #[test]
    fn clicking_reformatted_selection_keeps_new_font_and_size_at_its_start() {
        use ibis_doc_model::*;
        let at = FlowPos::new(1, 0);
        let mut doc = FlowDocument { body: vec![Block::Paragraph(FlowParagraph { id: 1, ..Default::default() })], ..Default::default() };
        flow_command::apply_to(&mut doc, FlowCommand::InsertText { at, text: "Old Việt Nam".into(), format: None }).unwrap();
        for change in [RunChange::Font("Arial".into()), RunChange::Size(1800)] {
            flow_command::apply_to(&mut doc, FlowCommand::SetRunFormat { from: FlowPos::new(1,4), to: FlowPos::new(1,12), change }).unwrap();
        }
        let p = flow_command::paragraph(&doc,1).unwrap();
        for (position, end) in [(4,false),(7,false),(12,true)] {
            let (_,_,style) = p.format_at(clicked_offset(position,end,p.len()));
            assert_eq!(caret_font(&style,'V'),"Arial");
            assert_eq!(style.size_for('V'),1800);
            assert_eq!(style.size_for('م'),1800);
        }
        assert_ne!(caret_font(&p.format_at(4).2,'V'),"Arial");
    }

    fn style() -> FlowRunStyle {
        FlowRunStyle { font: Some("Times New Roman".into()), h_ansi_font: Some("Times New Roman".into()), east_asian_font: Some("Yu Gothic".into()), cs_font: Some("Traditional Arabic".into()), size: 1100, cs_size: Some(1400), ..Default::default() }
    }

    #[test]
    fn vietnamese_selection_uses_latin_font_despite_east_asian_default() {
        let text = "Tiếng Việt 日本語";
        let values = selected_fonts(&style(), text, 0, "Tiếng Việt".chars().count());
        assert_eq!(common_font(&values).as_deref(), Some("Times New Roman"));
        assert_eq!(caret_font(&style(), 'ệ'), "Times New Roman");
    }

    #[test]
    fn latin_font_change_updates_label_and_keeps_cjk_font() {
        let mut format = RunFormat { font: Some("Times New Roman".into()), h_ansi_font: Some("Times New Roman".into()), east_asian_font: Some("Yu Gothic".into()), ..Default::default() };
        RunChange::Font("Arial".into()).apply(&mut format);
        let style = format.style();
        assert_eq!(common_font(&selected_fonts(&style, "Việt Nam", 0, 8)).as_deref(), Some("Arial"));
        assert_eq!(caret_font(&style, '日'), "Yu Gothic");
    }

    #[test]
    fn mixed_scripts_and_fonts_have_blank_label() {
        assert_eq!(common_font(&selected_fonts(&style(), "A日", 0, 2)).as_deref(), Some(""));
        assert_eq!(common_font(&[("Arial".into(), 1100), ("Calibri".into(), 1100)]).as_deref(), Some(""));
        assert_eq!(common_font(&[("Arial".into(), 1100), ("Arial".into(), 1400)]).as_deref(), Some("Arial"));
    }

    #[test]
    fn unicode_offsets_and_complex_script_size_follow_selection() {
        assert_eq!(selected_fonts(&style(), "Aم日", 1, 2), vec![("Traditional Arabic".into(), 1400)]);
        assert_eq!(selected_fonts(&style(), "Aم日", 2, 3), vec![("Yu Gothic".into(), 1100)]);
        assert!(selected_fonts(&style(), "abc", 2, 1).is_empty());
    }
}
