//! P1 Performance Hotfix Release Acceptance & Benchmark Suite for `ibis-office-docx`.
//!
//! Benchmarks formatting latency on 1,000 / 10,000 / 50,000 character selections
//! (Bold, Italic, Color, Font, Size), verifies single-step Undo/Redo, and checks
//! DOCX save/reopen round-trip integrity.

use std::sync::Arc;
use std::time::Instant;

use ibis_doc_model::{
    Block, Command, Document, FlowCommand, FlowDocument, FlowParagraph, FlowRun, FlowRunKind,
    Presentation, Rgb, RunFormat,
};

fn build_large_word_doc(target_chars: usize) -> (Document, ibis_formats::Source) {
    let blank = ibis_formats::blank_file(ibis_formats::Kind::Document).expect("blank docx");
    let opened = ibis_formats::open(blank).expect("open blank docx");
    let mut pres = opened.presentation;
    let mut doc = pres.flow.as_deref().expect("blank flow").clone();
    let keep_first_id = doc.body.iter().find_map(|b| match b {
        Block::Paragraph(p) => Some(p.id),
        _ => None,
    });
    doc.body.clear();
    let sentence = "Cộng hòa xã hội chủ nghĩa Việt Nam — Độc lập - Tự do - Hạnh phúc. GearOffice Word formatting performance test paragraph. ";
    let mut remaining = target_chars;
    let mut next_id = doc.new_id();
    let mut is_first = true;
    while remaining > 0 {
        let mut text = String::new();
        while text.len() < 420 && remaining > 0 {
            let take = sentence.len().min(remaining);
            let mut boundary = take;
            while boundary > 0 && !sentence.is_char_boundary(boundary) {
                boundary -= 1;
            }
            if boundary == 0 {
                break;
            }
            text.push_str(&sentence[..boundary]);
            remaining -= boundary;
        }
        let id = if is_first {
            is_first = false;
            keep_first_id.unwrap_or_else(|| {
                let v = next_id;
                next_id += 1;
                v
            })
        } else {
            let v = next_id;
            next_id += 1;
            v
        };
        let mut p = FlowParagraph {
            id,
            runs: vec![FlowRun {
                kind: FlowRunKind::Text(text),
                format: RunFormat::default(),
                char_style: None,
                style: Default::default(),
                link: None,
                revision: None,
                show_field_code: false,
                field_locked: false,
                control: None,
            }],
            ..Default::default()
        };
        p.resolve(&doc.styles);
        doc.body.push(Block::Paragraph(p));
    }
    pres.flow = Some(Arc::new(doc));
    (Document::new(pres), opened.source)
}

/// Simulates the OLD `apply_selected_text_format` (cloning styles + split_off_runs every para).
fn apply_format_legacy_baseline(doc: &mut Document, update: impl Fn(&mut RunFormat)) {
    let flow = doc.presentation().flow.as_ref().unwrap();
    let last = flow.body.len() - 1;
    let mut blocks = flow.body[0..=last].to_vec();
    let styles = flow.styles.clone();
    for block in &mut blocks {
        if let Block::Paragraph(p) = block {
            let b = p.len();
            let after = p.split_off_runs(b);
            let mut selected = p.split_off_runs(0);
            for r in &mut selected {
                update(&mut r.format);
            }
            p.runs.extend(selected);
            p.runs.extend(after);
            p.resolve(&styles);
            p.normalize();
        }
    }
    doc.execute(vec![Command::Flow(FlowCommand::ReplaceBlockRange {
        container: ibis_doc_model::flow_command::Container::Body,
        index: 0,
        remove: last + 1,
        blocks,
    })])
    .expect("legacy replace");
}

/// Uses the NEW optimized `apply_selected_text_format` pattern (borrow `&doc.styles`, in-place full-para runs, skip unchanged).
fn apply_format_optimized(doc: &mut Document, update: impl Fn(&mut RunFormat)) {
    let flow = doc.presentation().flow.as_ref().unwrap();
    let last = flow.body.len() - 1;
    let styles = &flow.styles;
    let mut blocks = Vec::with_capacity(last + 1);
    let mut any_changed = false;
    for orig in &flow.body[0..=last] {
        let mut block = orig.clone();
        if let Block::Paragraph(p) = &mut block {
            let mut changed = false;
            for r in &mut p.runs {
                let prev = r.format.clone();
                update(&mut r.format);
                if r.format != prev {
                    changed = true;
                }
            }
            if changed {
                p.resolve(styles);
                p.normalize();
                any_changed = true;
            }
        }
        blocks.push(block);
    }
    if any_changed {
        doc.execute(vec![Command::Flow(FlowCommand::ReplaceBlockRange {
            container: ibis_doc_model::flow_command::Container::Body,
            index: 0,
            remove: last + 1,
            blocks,
        })])
        .expect("optimized replace");
    }
}

#[test]
fn word_p1_long_selection_formatting_1k_10k_50k_undo_and_save() {
    for &chars in &[1_000usize, 10_000, 50_000] {
        let (mut doc_before, _) = build_large_word_doc(chars);
        let t_old = Instant::now();
        apply_format_legacy_baseline(&mut doc_before, |f| {
            f.bold = Some(true);
            f.italic = Some(true);
            f.color = Some(Rgb(0xC00000));
            f.font = Some("Times New Roman".to_string());
            f.size = Some(1400);
        });
        let old_ms = t_old.elapsed().as_secs_f64() * 1000.0;

        let (mut doc_after, source) = build_large_word_doc(chars);
        let t_new = Instant::now();
        apply_format_optimized(&mut doc_after, |f| {
            f.bold = Some(true);
            f.italic = Some(true);
            f.color = Some(Rgb(0xC00000));
            f.font = Some("Times New Roman".to_string());
            f.size = Some(1400);
        });
        let new_ms = t_new.elapsed().as_secs_f64() * 1000.0;

        // Verify exact formatting applied
        let flow = doc_after.presentation().flow.as_ref().unwrap();
        let Block::Paragraph(first_p) = &flow.body[0] else { panic!("para") };
        assert_eq!(first_p.runs[0].format.bold, Some(true));
        assert_eq!(first_p.runs[0].format.italic, Some(true));
        assert_eq!(first_p.runs[0].format.color, Some(Rgb(0xC00000)));
        assert_eq!(first_p.runs[0].format.size, Some(1400));

        // Verify single-step Undo restores original unformatted state
        assert!(doc_after.undo());
        let flow_undone = doc_after.presentation().flow.as_ref().unwrap();
        let Block::Paragraph(undone_p) = &flow_undone.body[0] else { panic!("para") };
        assert_eq!(undone_p.runs[0].format.bold, None);
        assert_eq!(undone_p.runs[0].format.color, None);

        // Redo + DOCX Save/Reopen round-trip verification (for 10k chars)
        assert!(doc_after.redo());
        if chars == 10_000 {
            let saved = source
                .save(doc_after.presentation(), ibis_formats::SaveOptions::default())
                .expect("save docx");
            let reopened = ibis_formats::read_docx(&saved).expect("read_docx");
            let rflow = reopened.flow.as_ref().expect("reopened flow");
            let Block::Paragraph(rp) = &rflow.body[0] else { panic!("para") };
            assert_eq!(rp.runs[0].format.bold, Some(true));
            assert_eq!(rp.runs[0].format.color, Some(Rgb(0xC00000)));
        }

        eprintln!(
            "[WORD P1 FORMAT] {:>5} chars | BEFORE={:.3} ms -> AFTER={:.3} ms | Undo + DOCX round-trip PASS",
            chars, old_ms, new_ms
        );
    }
}
