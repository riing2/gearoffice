// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Progressive PresentationML Reader (`gear-presentation-formats` 1.0, §3, §4, §7).
//!
//! Stage 1: `open_presentation_metadata()` parses ONLY OPC metadata, slide list, slide size,
//! and master references (`loaded = false` on slides, ZERO image decoding!).
//! Stage 2: `load_slide_content()` parses a single visible slide's XML on demand!

use std::collections::HashMap;
use std::path::Path;

use gear_model_primitives::{
    DocumentId, Emu, HalfPoint, RevisionId, SizeEmu, StableNodeId,
};
use gear_ooxml::{
    BorrowedEvent, PackageReader, XmlScratch, XmlStreamReader, local_name_str, read_relationships,
    unescape_xml_entities_into,
};
use gear_presentation_model::{
    ImageCrop, PresentationDocument, PresentationTheme, ShapeTransform, SlideMasterRef, SlideNode,
    SlideParagraph, SlideShape, SlideShapeKind, SlideTextRun, SlideTransition, TextAnchor,
    TextAutoFit, TextBody, TextVertical,
};

use crate::error::PresentationFormatError;
use crate::package::PresentationPackageIndex;

/// Stage 1 progressive open: loads metadata & slide order without parsing slide XML or media (§7).
pub fn open_presentation_metadata(
    path: &Path,
) -> Result<(PresentationPackageIndex, PresentationDocument), PresentationFormatError> {
    let pkg = PackageReader::open(path)?;
    let index = PresentationPackageIndex::inspect(&pkg)?;

    let slides: Vec<SlideNode> = index
        .slide_entries
        .iter()
        .enumerate()
        .map(|(slide_index, entry)| {
            let mut layout_part = None;
            let mut notes_part = None;
            if let Ok(rels) = read_relationships(&pkg, &entry.part_path) {
                for r in rels {
                    if r.rel_type.ends_with("/slideLayout") {
                        layout_part = r.resolve_target(&entry.part_path);
                    } else if r.rel_type.ends_with("/notesSlide") {
                        notes_part = r.resolve_target(&entry.part_path);
                    }
                }
            }
            SlideNode {
                id: StableNodeId::next(),
                slide_index,
                xml_slide_id: entry.xml_slide_id,
                rel_id: entry.rel_id.clone(),
                part_path: entry.part_path.clone(),
                layout_part,
                notes_part,
                hidden: false,
                loaded: false,
                shapes: Vec::new(),
                notes_text: None,
                comments: Vec::new(),
                transition: None,
                has_animations_timing: false,
            }
        })
        .collect();

    let masters = index
        .master_parts
        .iter()
        .map(|(rel_id, part_path)| SlideMasterRef {
            rel_id: rel_id.clone(),
            part_path: part_path.clone(),
            theme_part: index.theme_parts.first().cloned(),
        })
        .collect();

    let doc = PresentationDocument {
        id: DocumentId::next(),
        revision: RevisionId(1),
        main_part: index.main_part.clone(),
        slide_size: SizeEmu {
            width: Emu(index.slide_width_emu),
            height: Emu(index.slide_height_emu),
        },
        slides,
        masters,
        layouts: Vec::new(),
        theme: PresentationTheme::default(),
        has_vba: index.vba_part.is_some(),
        has_digital_signatures: index.has_digital_signatures,
    };

    Ok((index, doc))
}

/// Stage 2 on-demand single-slide XML loader (shapes, transforms, rotation/flip, text bodies,
/// picture relationships + crop, transitions, and animation timing presence).
pub fn load_slide_content(
    pkg: &PackageReader,
    slide: &mut SlideNode,
) -> Result<(), PresentationFormatError> {
    if slide.loaded {
        return Ok(());
    }

    let mut media_rels: HashMap<String, String> = HashMap::new();
    if let Ok(rels) = read_relationships(pkg, &slide.part_path) {
        for r in rels {
            if let Some(target) = r.resolve_target(&slide.part_path) {
                media_rels.insert(r.id, target);
            }
        }
    }

    let stream = pkg.open_entry_stream(&slide.part_path)?;
    let mut xml = XmlStreamReader::with_limits(stream, pkg.limits());
    let mut scratch = XmlScratch::new();
    let mut val_buf = String::new();

    let mut shapes = Vec::new();
    let mut cur_shape: Option<SlideShape> = None;
    let mut cur_text: Option<TextBody> = None;
    let mut cur_para: Option<SlideParagraph> = None;
    let mut cur_run: Option<SlideTextRun> = None;
    let mut in_t = false;
    let mut is_pic = false;
    let mut cur_pic_rel: Option<String> = None;
    let mut cur_pic_crop = ImageCrop::default();
    let mut cur_preset_geom: Option<String> = None;

    loop {
        let ev = xml.next_borrowed(&mut scratch)?;
        match ev {
            BorrowedEvent::Eof => break,
            BorrowedEvent::Start { .. } | BorrowedEvent::Empty { .. } => {
                let is_empty = matches!(ev, BorrowedEvent::Empty { .. });
                let loc = scratch.local_name();
                match loc {
                    "sld" => {
                        for i in 0..scratch.attr_count() {
                            if local_name_str(scratch.attr_name(i)) == "show"
                                && scratch.attr_raw_value(i) == "0"
                            {
                                slide.hidden = true;
                            }
                        }
                    }
                    "timing" => {
                        slide.has_animations_timing = true;
                    }
                    "transition" => {
                        slide.transition = Some(SlideTransition {
                            kind: "preserved".to_string(),
                            duration_ms: None,
                            advance_on_click: true,
                            advance_after_ms: None,
                        });
                    }
                    "sp" if !is_empty => {
                        is_pic = false;
                        cur_preset_geom = None;
                        cur_text = Some(TextBody::default());
                        cur_shape = Some(SlideShape {
                            id: StableNodeId::next(),
                            xml_shape_id: 0,
                            name: String::new(),
                            transform: ShapeTransform::default(),
                            kind: SlideShapeKind::TextBox {
                                preset_geometry: None,
                                text: TextBody::default(),
                            },
                            fill: None,
                            line: None,
                            shadow: None,
                        });
                    }
                    "pic" if !is_empty => {
                        is_pic = true;
                        cur_pic_rel = None;
                        cur_pic_crop = ImageCrop::default();
                        cur_shape = Some(SlideShape {
                            id: StableNodeId::next(),
                            xml_shape_id: 0,
                            name: String::new(),
                            transform: ShapeTransform::default(),
                            kind: SlideShapeKind::Picture {
                                rel_id: String::new(),
                                media_part: None,
                                crop: ImageCrop::default(),
                            },
                            fill: None,
                            line: None,
                            shadow: None,
                        });
                    }
                    "cNvPr" if cur_shape.is_some() => {
                        if let Some(ref mut sh) = cur_shape {
                            for i in 0..scratch.attr_count() {
                                match local_name_str(scratch.attr_name(i)) {
                                    "id" => {
                                        sh.xml_shape_id =
                                            scratch.attr_raw_value(i).parse::<u32>().unwrap_or(0);
                                    }
                                    "name" => {
                                        val_buf.clear();
                                        unescape_xml_entities_into(
                                            scratch.attr_raw_value(i),
                                            &mut val_buf,
                                        );
                                        sh.name = val_buf.clone();
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    "xfrm" if cur_shape.is_some() => {
                        if let Some(ref mut sh) = cur_shape {
                            for i in 0..scratch.attr_count() {
                                match local_name_str(scratch.attr_name(i)) {
                                    "rot" => {
                                        sh.transform.rotation_60000ths =
                                            scratch.attr_raw_value(i).parse::<i32>().unwrap_or(0);
                                    }
                                    "flipH" => {
                                        sh.transform.flip_h = scratch.attr_raw_value(i) == "1";
                                    }
                                    "flipV" => {
                                        sh.transform.flip_v = scratch.attr_raw_value(i) == "1";
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    "off" if cur_shape.is_some() => {
                        if let Some(ref mut sh) = cur_shape {
                            for i in 0..scratch.attr_count() {
                                match local_name_str(scratch.attr_name(i)) {
                                    "x" => {
                                        if let Ok(v) = scratch.attr_raw_value(i).parse::<i64>() {
                                            sh.transform.rect_emu.x = Emu(v);
                                        }
                                    }
                                    "y" => {
                                        if let Ok(v) = scratch.attr_raw_value(i).parse::<i64>() {
                                            sh.transform.rect_emu.y = Emu(v);
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    "ext" if cur_shape.is_some() => {
                        if let Some(ref mut sh) = cur_shape {
                            for i in 0..scratch.attr_count() {
                                match local_name_str(scratch.attr_name(i)) {
                                    "cx" => {
                                        if let Ok(v) = scratch.attr_raw_value(i).parse::<i64>() {
                                            sh.transform.rect_emu.width = Emu(v);
                                        }
                                    }
                                    "cy" => {
                                        if let Ok(v) = scratch.attr_raw_value(i).parse::<i64>() {
                                            sh.transform.rect_emu.height = Emu(v);
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    "prstGeom" if cur_shape.is_some() => {
                        for i in 0..scratch.attr_count() {
                            if local_name_str(scratch.attr_name(i)) == "prst" {
                                cur_preset_geom = Some(scratch.attr_raw_value(i).to_string());
                            }
                        }
                    }
                    "blip" if is_pic => {
                        for i in 0..scratch.attr_count() {
                            if local_name_str(scratch.attr_name(i)) == "embed" {
                                cur_pic_rel = Some(scratch.attr_raw_value(i).to_string());
                            }
                        }
                    }
                    "srcRect" if is_pic => {
                        for i in 0..scratch.attr_count() {
                            let v = scratch.attr_raw_value(i).parse::<i32>().unwrap_or(0);
                            match local_name_str(scratch.attr_name(i)) {
                                "l" => cur_pic_crop.left = v,
                                "t" => cur_pic_crop.top = v,
                                "r" => cur_pic_crop.right = v,
                                "b" => cur_pic_crop.bottom = v,
                                _ => {}
                            }
                        }
                    }
                    "bodyPr" if cur_text.is_some() => {
                        if let Some(ref mut tb) = cur_text {
                            for i in 0..scratch.attr_count() {
                                match local_name_str(scratch.attr_name(i)) {
                                    "anchor" => {
                                        tb.anchor = match scratch.attr_raw_value(i) {
                                            "ctr" => TextAnchor::Middle,
                                            "b" => TextAnchor::Bottom,
                                            _ => TextAnchor::Top,
                                        };
                                    }
                                    "vert" => {
                                        tb.vertical = match scratch.attr_raw_value(i) {
                                            "vert" => TextVertical::Vertical,
                                            "vert270" => TextVertical::Vertical270,
                                            "wordArtVert" => TextVertical::WordArtVertical,
                                            _ => TextVertical::Horizontal,
                                        };
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    "normAutofit" if cur_text.is_some() => {
                        if let Some(ref mut tb) = cur_text {
                            tb.autofit = TextAutoFit::Normal;
                        }
                    }
                    "spAutoFit" if cur_text.is_some() => {
                        if let Some(ref mut tb) = cur_text {
                            tb.autofit = TextAutoFit::Shape;
                        }
                    }
                    "p" if cur_text.is_some() && !is_empty => {
                        cur_para = Some(SlideParagraph {
                            id: StableNodeId::next(),
                            align: None,
                            runs: Vec::new(),
                        });
                    }
                    "r" if cur_para.is_some() && !is_empty => {
                        cur_run = Some(SlideTextRun {
                            id: StableNodeId::next(),
                            text: String::new(),
                            font_family: None,
                            font_size: None,
                            bold: None,
                            italic: None,
                            color: None,
                        });
                    }
                    "rPr" if cur_run.is_some() => {
                        if let Some(ref mut r) = cur_run {
                            for i in 0..scratch.attr_count() {
                                match local_name_str(scratch.attr_name(i)) {
                                    "sz" => {
                                        if let Ok(hundredths) =
                                            scratch.attr_raw_value(i).parse::<u32>()
                                        {
                                            // DrawingML `sz` is 1/100pt -> HalfPoint = sz / 50
                                            r.font_size = Some(HalfPoint((hundredths / 50).max(2)));
                                        }
                                    }
                                    "b" => r.bold = Some(scratch.attr_raw_value(i) != "0"),
                                    "i" => r.italic = Some(scratch.attr_raw_value(i) != "0"),
                                    _ => {}
                                }
                            }
                        }
                    }
                    "t" if cur_run.is_some() && !is_empty => in_t = true,
                    _ => {}
                }
            }
            BorrowedEvent::Text => {
                if in_t {
                    if let Some(ref mut r) = cur_run {
                        let _ = unescape_xml_entities_into(scratch.text_raw(), &mut r.text);
                    }
                }
            }
            BorrowedEvent::End { .. } => match scratch.local_name() {
                "t" => in_t = false,
                "r" => {
                    if let (Some(p), Some(r)) = (cur_para.as_mut(), cur_run.take()) {
                        p.runs.push(r);
                    }
                }
                "p" => {
                    if let (Some(tb), Some(p)) = (cur_text.as_mut(), cur_para.take()) {
                        tb.paragraphs.push(p);
                    }
                }
                "sp" => {
                    if let Some(mut sh) = cur_shape.take() {
                        let tb = cur_text.take().unwrap_or_default();
                        sh.kind = SlideShapeKind::TextBox {
                            preset_geometry: cur_preset_geom.take(),
                            text: tb,
                        };
                        shapes.push(sh);
                    }
                }
                "pic" => {
                    if let Some(mut sh) = cur_shape.take() {
                        let rel = cur_pic_rel.take().unwrap_or_default();
                        let media_part = media_rels.get(&rel).cloned();
                        sh.kind = SlideShapeKind::Picture {
                            rel_id: rel,
                            media_part,
                            crop: cur_pic_crop,
                        };
                        shapes.push(sh);
                    }
                    is_pic = false;
                }
                _ => {}
            },
            _ => {}
        }
    }

    slide.shapes = shapes;
    slide.loaded = true;
    Ok(())
}
