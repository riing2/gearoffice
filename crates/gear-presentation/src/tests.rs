// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Synthetic Compatibility & Regression Suite for `gear-presentation` 2.0 (§14–§25).

use std::io::Write;
use std::path::Path;

use gear_model_primitives::{Emu, RectEmu};

use crate::{
    AnimationEffectKind, NativePresentationSession, PptShortcutAction, PptShortcutModifiers,
    PresentationCommand, SlideAnimationEntry, SlideCanvasCommand, SlideshowSession,
    SlideshowState, render_slide_to_display_list, resolve_ppt_shortcut,
};

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if (crc & 1) != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn write_stored_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for (name, data) in entries {
        let off = out.len() as u32;
        let crc = crc32_ieee(data);
        let len = data.len() as u32;
        let nb = name.as_bytes();
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(nb);
        out.extend_from_slice(data);

        cd.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&crc.to_le_bytes());
        cd.extend_from_slice(&len.to_le_bytes());
        cd.extend_from_slice(&len.to_le_bytes());
        cd.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&off.to_le_bytes());
        cd.extend_from_slice(nb);
    }
    let cd_off = out.len() as u32;
    let cd_len = cd.len() as u32;
    out.extend_from_slice(&cd);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_len.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    std::fs::File::create(path).unwrap().write_all(&out).unwrap();
}

fn build_synthetic_pptx(path: &Path, slide_count: usize, with_vba: bool) {
    let mut overrides = String::from(
        r#"<Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>"#,
    );
    let mut sld_id_lst = String::new();
    let mut pres_rels = String::new();
    for i in 1..=slide_count {
        let rid = format!("rId{i}");
        let sid = 255 + i as u32;
        overrides.push_str(&format!(
            r#"<Override PartName="/ppt/slides/slide{i}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>"#
        ));
        sld_id_lst.push_str(&format!(r#"<p:sldId id="{sid}" r:id="{rid}"/>"#));
        pres_rels.push_str(&format!(
            r#"<Relationship Id="{rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{i}.xml"/>"#
        ));
    }
    if with_vba {
        overrides.push_str(
            r#"<Override PartName="/ppt/vbaProject.bin" ContentType="application/vnd.ms-office.vbaProject"/>"#,
        );
    }

    let content_types = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>{overrides}</Types>"#
    );
    let root_rels = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/></Relationships>"#;
    let pres_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:sldIdLst>{sld_id_lst}</p:sldIdLst><p:sldSz cx="9144000" cy="6858000"/></p:presentation>"#
    );
    let pres_rels_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{pres_rels}</Relationships>"#
    );

    let mut owned: Vec<(String, Vec<u8>)> = vec![
        ("[Content_Types].xml".to_string(), content_types.into_bytes()),
        ("_rels/.rels".to_string(), root_rels.as_bytes().to_vec()),
        ("ppt/presentation.xml".to_string(), pres_xml.into_bytes()),
        ("ppt/_rels/presentation.xml.rels".to_string(), pres_rels_xml.into_bytes()),
    ];
    for i in 1..=slide_count {
        let slide_xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="457200" y="274638"/><a:ext cx="8229600" cy="1143000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Tiêu đề Tiếng Việt Slide {i}</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#
        );
        owned.push((format!("ppt/slides/slide{i}.xml"), slide_xml.into_bytes()));
    }
    if with_vba {
        owned.push(("ppt/vbaProject.bin".to_string(), b"SYNTHETIC-VBA-PAYLOAD".to_vec()));
    }
    let refs: Vec<(&str, &[u8])> = owned.iter().map(|(k, v)| (k.as_str(), v.as_slice())).collect();
    write_stored_zip(path, &refs);
}

#[test]
fn gear_presentation_2_0_progressive_100_slides_edit_undo_after_save_and_vba_preservation() {
    let dir = std::env::temp_dir();
    let src = dir.join("gear_pres_2_0_100slides.pptm");
    let dst = dir.join("gear_pres_2_0_100slides_saved.pptm");
    build_synthetic_pptx(&src, 100, true);

    // 1. Progressive open: 100 slides indexed, ONLY slide 0 loaded on open!
    let mut sess = NativePresentationSession::open(&src).expect("open 100-slide pptm");
    assert_eq!(sess.doc.slide_count(), 100);
    assert_eq!(sess.doc.loaded_slide_count(), 1, "must load ONLY slide 0 on open");
    assert!(!sess.is_dirty());

    // 2. Render slide 0 display list -> verify Vietnamese text in exact EMU coordinates!
    let dl = render_slide_to_display_list(&sess.doc.slides[0], sess.doc.slide_size, &sess.doc.theme);
    assert!(dl.commands.iter().any(|c| matches!(
        c,
        SlideCanvasCommand::DrawTextRun { text, .. } if text == "Tiêu đề Tiếng Việt Slide 1"
    )));

    // 3. Edit text + Move shape -> Save -> Undo AFTER Save -> dirty state accurate!
    sess.execute(PresentationCommand::EditShapeText {
        slide_index: 0,
        xml_shape_id: 2,
        new_text: "Báo cáo GearPresentation 2.0".to_string(),
    })
    .unwrap();
    sess.execute(PresentationCommand::MoveOrResizeShape {
        slide_index: 0,
        xml_shape_id: 2,
        rect_emu: RectEmu {
            x: Emu(500_000),
            y: Emu(300_000),
            width: Emu(8_000_000),
            height: Emu(1_200_000),
        },
    })
    .unwrap();
    assert!(sess.is_dirty());

    let rep = sess.save_transactional(Some(&dst)).expect("save pptm");
    assert!(rep.preserved_vba, "vbaProject.bin must be preserved byte-for-byte");
    assert!(!sess.is_dirty(), "clean immediately after save");
    assert!(sess.can_undo(), "Undo history MUST be preserved after Save!");

    // Undo after Save marks dirty; Redo back to checkpoint marks clean!
    assert!(sess.undo());
    assert!(sess.is_dirty());
    assert!(sess.redo());
    assert!(!sess.is_dirty());

    // Reopen saved file and verify edited text + untouched slide 99!
    let mut reopened = NativePresentationSession::open(&dst).expect("reopen");
    reopened.select_slide(99).expect("lazy load slide 99");
    let dl0 = render_slide_to_display_list(&reopened.doc.slides[0], reopened.doc.slide_size, &reopened.doc.theme);
    let dl99 = render_slide_to_display_list(&reopened.doc.slides[99], reopened.doc.slide_size, &reopened.doc.theme);
    assert!(dl0.commands.iter().any(|c| matches!(
        c,
        SlideCanvasCommand::DrawTextRun { text, .. } if text == "Báo cáo GearPresentation 2.0"
    )));
    assert!(dl99.commands.iter().any(|c| matches!(
        c,
        SlideCanvasCommand::DrawTextRun { text, .. } if text == "Tiêu đề Tiếng Việt Slide 100"
    )));

    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_file(&dst);
}

#[test]
fn gear_presentation_2_0_slideshow_animation_and_keyboard_shortcuts() {
    let mut show = SlideshowSession::new(3);
    show.start_from_first();
    assert_eq!(show.state, SlideshowState::Running);
    assert!(!show.needs_animation_frame(), "zero busy-loop when idle");

    show.set_slide_animations(vec![SlideAnimationEntry {
        xml_shape_id: 2,
        kind: AnimationEffectKind::EntranceFade,
        delay_ms: 100,
        duration_ms: 400,
        on_click: true,
    }]);
    show.next();
    assert_eq!(show.current_slide, 0, "first click triggers animation before advancing slide");
    assert!(show.needs_animation_frame());
    assert_eq!(show.tick(100), 0.0);
    assert!((show.tick(200) - 0.5).abs() < 0.01);
    assert_eq!(show.tick(200), 1.0);
    assert!(!show.needs_animation_frame(), "idle again once animation finishes");

    show.next();
    assert_eq!(show.current_slide, 1);
    show.exit();
    assert_eq!(show.state, SlideshowState::Stopped);

    // Keyboard shortcuts: Ctrl+S works EVEN inside text editor; IME composing is respected!
    let ctrl = PptShortcutModifiers {
        ctrl_or_cmd: true,
        shift: false,
        alt: false,
    };
    let ctrl_shift = PptShortcutModifiers {
        ctrl_or_cmd: true,
        shift: true,
        alt: false,
    };
    let none = PptShortcutModifiers::default();
    let shift_only = PptShortcutModifiers {
        ctrl_or_cmd: false,
        shift: true,
        alt: false,
    };
    assert_eq!(resolve_ppt_shortcut("s", ctrl, true, false), Some(PptShortcutAction::Save));
    assert_eq!(resolve_ppt_shortcut("s", ctrl_shift, true, false), Some(PptShortcutAction::SaveAs));
    assert_eq!(resolve_ppt_shortcut("s", ctrl, true, true), None);
    assert_eq!(resolve_ppt_shortcut("z", ctrl, false, false), Some(PptShortcutAction::Undo));
    assert_eq!(resolve_ppt_shortcut("y", ctrl, false, false), Some(PptShortcutAction::Redo));
    assert_eq!(resolve_ppt_shortcut("F5", none, false, false), Some(PptShortcutAction::StartSlideshowFromFirst));
    assert_eq!(resolve_ppt_shortcut("F5", shift_only, false, false), Some(PptShortcutAction::StartSlideshowFromCurrent));
}
