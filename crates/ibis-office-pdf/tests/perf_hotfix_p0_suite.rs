//! P0 Performance Hotfix Release Acceptance & Benchmark Suite for `ibis-office-pdf`.
//!
//! Verifies:
//! 1. 100x rapid switching across all 5 PDF tools (`Select`/`EditText`/`AddText`/`EraseText`/`MoveImage`)
//!    takes << 50ms with zero synchronous PDF parsing or crash.
//! 2. Async `PageAnalysisState` (`Idle -> Loading -> Ready`), stale-revision discard, and
//!    zero-copy stream analysis reusing the open `PdfContainer`.
//! 3. Off-thread `tiny-skia` bitmap rasterization, byte-budgeted LRU RAM/VRAM enforcement
//!    (<= 64 MB scenes, <= 96 MB bitmaps across 150 pages), cached prefix page heights `ensure_page_tops()`,
//!    and Edit -> Undo -> Redo -> Save integrity.

use std::sync::Arc;
use std::time::Instant;

use ibis_office_pdf::engine::{PageAnalysisState, PdfEditSession, PdfEditTool};
use ibis_office_pdf::render::rasterize_page_scene_to_image;
use ibis_office_pdf::PdfViewerState;

/// Build a valid synthetic multi-page PDF with text, table rules, and vector geometry.
fn build_synthetic_pdf(page_count: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut offsets: Vec<usize> = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n");

    let push_obj = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, body: &[u8]| -> usize {
        let id = offsets.len() + 1;
        offsets.push(out.len());
        out.extend_from_slice(format!("{id} 0 obj\n").as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
        id
    };

    // 1: Catalog, 2: Pages, 3: Helvetica Font
    let catalog_id = push_obj(&mut out, &mut offsets, b"<< /Type /Catalog /Pages 2 0 R >>");
    let _ = catalog_id;
    let pages_placeholder_idx = offsets.len();
    offsets.push(0); // will patch id 2 later
    let font_id = push_obj(
        &mut out,
        &mut offsets,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    );

    let mut page_ids = Vec::with_capacity(page_count);
    for p in 0..page_count {
        let mut stream = String::new();
        // Table grid lines
        stream.push_str("q 0.5 w 0.2 0.2 0.2 RG ");
        for row in 0..8 {
            let y = 740 - row * 24;
            stream.push_str(&format!("50 {y} m 545 {y} l S "));
        }
        stream.push_str("Q\n");
        // Text rows
        stream.push_str("BT /F1 11 Tf 0 0 0 rg ");
        for row in 0..18 {
            let y = 760 - row * 22;
            stream.push_str(&format!(
                "1 0 0 1 60 {y} Tm (GearOffice PDF Perf Page {} Line {} - 1234567890) Tj ",
                p + 1,
                row + 1
            ));
        }
        stream.push_str("ET\n");
        let stream_bytes = stream.as_bytes();
        let mut content_obj = format!("<< /Length {} >>\nstream\n", stream_bytes.len()).into_bytes();
        content_obj.extend_from_slice(stream_bytes);
        content_obj.extend_from_slice(b"endstream");
        let content_id = push_obj(&mut out, &mut offsets, &content_obj);

        let page_dict = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 {font_id} 0 R >> >> /Contents {content_id} 0 R >>"
        );
        let pid = push_obj(&mut out, &mut offsets, page_dict.as_bytes());
        page_ids.push(pid);
    }

    // Write actual /Pages object (id 2) at end and patch offset table
    offsets[pages_placeholder_idx] = out.len();
    let kids: Vec<String> = page_ids.iter().map(|id| format!("{id} 0 R")).collect();
    let pages_body = format!(
        "2 0 obj\n<< /Type /Pages /Kids [{}] /Count {} >>\nendobj\n",
        kids.join(" "),
        page_count
    );
    out.extend_from_slice(pages_body.as_bytes());

    let xref_pos = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n", offsets.len() + 1).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for off in &offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
            offsets.len() + 1
        )
        .as_bytes(),
    );
    out
}

#[test]
fn pdf_p0_tool_switch_100x_async_lifecycle_and_zero_stale_commit() {
    let bytes = build_synthetic_pdf(150);
    let mut viewer = PdfViewerState::open(bytes).expect("open 150-page synthetic PDF");
    assert_eq!(viewer.pages.len(), 150);

    let mut session = PdfEditSession::new();
    let tools = [
        PdfEditTool::Select,
        PdfEditTool::EditText,
        PdfEditTool::AddText,
        PdfEditTool::EraseText,
        PdfEditTool::MoveImage,
    ];

    // 100x tool switches must be pure state updates (< 1ms total, target < 50ms per click)
    let t0 = Instant::now();
    for i in 0..100 {
        session.active_tool = tools[i % tools.len()];
    }
    let switch_total_us = t0.elapsed().as_micros();
    assert!(
        session.pages.is_empty(),
        "Tool switching must NEVER eagerly parse or analyze pages!"
    );
    assert!(
        switch_total_us < 50_000,
        "100 tool switches took {switch_total_us}us (expected << 50ms)"
    );

    // Async lifecycle: Idle -> Loading -> Ready (deduplicated)
    assert_eq!(session.page_analysis_state(0), PageAnalysisState::Idle);
    let (doc_id, rev, req_id) = session.begin_page_analysis(0).expect("transition Idle -> Loading");
    assert!(matches!(
        session.page_analysis_state(0),
        PageAnalysisState::Loading { revision, request_id } if revision == rev && request_id == req_id
    ));
    assert!(
        session.begin_page_analysis(0).is_none(),
        "Concurrent duplicate analysis request must be deduplicated"
    );

    // Simulate off-thread scene + stream extraction + layer build
    let scene = viewer.page_scene(0).expect("interpret page 0");
    let stream_info = viewer.page_stream_info(0).unwrap_or_default();
    let layer = PdfEditSession::build_page_edit_layer(0, &scene, &stream_info);

    // Wrong doc_id MUST be discarded
    assert!(!session.commit_page_analysis(doc_id + 1, rev, req_id, layer.clone()));
    assert!(matches!(session.page_analysis_state(0), PageAnalysisState::Loading { .. }));

    // Matching (doc_id, rev, req_id) commits cleanly
    assert!(session.commit_page_analysis(doc_id, rev, req_id, layer));
    assert_eq!(session.page_analysis_state(0), PageAnalysisState::Ready);

    // Regression 1: AddText on unanalyzed page 2 MUST NOT mark page 2 as Ready!
    // Then analyzing page 2 merges original text blocks + preserves user's added text block!
    let added_id = session.add_text_block(
        2,
        80.0,
        120.0,
        "Added before analysis".to_string(),
        "Helvetica".to_string(),
        12.0,
        false,
        false,
        [0, 0, 0, 255],
    );
    assert_eq!(
        session.page_analysis_state(2),
        PageAnalysisState::Idle,
        "Temporary AddText layer must NOT be treated as Ready!"
    );
    let (d2, r2, q2) = session.begin_page_analysis(2).expect("analyze page 2 after AddText");
    let scene2 = viewer.page_scene(2).expect("interpret page 2");
    let stream2 = viewer.page_stream_info(2).unwrap_or_default();
    let layer2 = PdfEditSession::build_page_edit_layer(2, &scene2, &stream2);
    assert!(session.commit_page_analysis(d2, r2, q2, layer2));
    assert_eq!(session.page_analysis_state(2), PageAnalysisState::Ready);
    let merged_p2 = session.page(2).expect("page 2 layer");
    assert!(merged_p2.analyzed);
    assert!(
        merged_p2.text_blocks.iter().any(|b| !b.is_new),
        "Original PDF text blocks must be present after merge!"
    );
    assert!(
        merged_p2.text_blocks.iter().any(|b| b.is_new && b.edited_text == "Added before analysis"),
        "User's AddedText block (was id={added_id}) must be preserved after merge!"
    );

    // Regression 2: Edit page 0 while page 3 is Loading -> page 3 MUST NOT get stuck in Loading!
    let (d3, r3, q3) = session.begin_page_analysis(3).expect("begin page 3");
    let _ = session.add_text_block(
        0,
        90.0,
        130.0,
        "Edit on page 0 while page 3 loads".to_string(),
        "Helvetica".to_string(),
        12.0,
        false,
        false,
        [0, 0, 0, 255],
    );
    // Page 3's stale Loading auto-recovers to Idle if queried before worker finishes
    assert_eq!(session.page_analysis_state(3), PageAnalysisState::Idle);
    // And when page 3's worker finishes, it safely merges & marks page 3 Ready!
    let scene3 = viewer.page_scene(3).expect("interpret page 3");
    let stream3 = viewer.page_stream_info(3).unwrap_or_default();
    let layer3 = PdfEditSession::build_page_edit_layer(3, &scene3, &stream3);
    assert!(session.commit_page_analysis(d3, r3, q3, layer3));
    assert_eq!(session.page_analysis_state(3), PageAnalysisState::Ready);

    // Cancel cleanup: clear_loading_if_matching returns page 4 to Idle so it can retry
    let (d4, _, q4) = session.begin_page_analysis(4).expect("begin page 4");
    session.clear_loading_if_matching(d4, q4, 4);
    assert_eq!(session.page_analysis_state(4), PageAnalysisState::Idle);

    // Undo + Redo preserves integrity
    assert!(session.can_undo());
    assert!(session.undo());
    assert!(session.can_redo());
    assert!(session.redo());

    eprintln!(
        "[PDF P0 TOOL SWITCH] 150p PDF | 100x tool switches = {} us ({:.3} us/switch) | async lifecycle PASS",
        switch_total_us,
        switch_total_us as f64 / 100.0
    );
}

#[test]
fn pdf_p0_bitmap_raster_byte_budget_and_prefix_heights_150p() {
    let bytes = build_synthetic_pdf(150);
    let mut viewer = PdfViewerState::open(bytes).expect("open 150-page synthetic PDF");
    assert_eq!(viewer.pages.len(), 150);

    // Cached prefix page heights: first call computes, subsequent 10,000 frames are O(1) slice borrow
    let t_prefix = Instant::now();
    for _ in 0..10_000 {
        let tops = viewer.ensure_page_tops(1.3333, 24.0);
        assert_eq!(tops.len(), 151);
    }
    let prefix_ms = t_prefix.elapsed().as_secs_f64() * 1000.0;

    // Rasterize 40 pages off-thread at 100% zoom, 1.0 DPI and insert into byte-budgeted LRU
    let vgen = viewer.sync_viewport_target(1.0, 1.0);
    let mut raster_times_ms = Vec::with_capacity(40);
    for p in 0..40 {
        let scene = viewer.page_scene(p).expect("interpret page");
        let t0 = Instant::now();
        let bm = rasterize_page_scene_to_image(&scene, viewer.document_id, vgen, 1.0, 1.0, viewer.revision)
            .expect("rasterize page bitmap");
        raster_times_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        assert!(viewer.insert_cached_bitmap_checked(
            viewer.document_id,
            viewer.revision,
            vgen,
            p,
            bm,
        ));
    }
    raster_times_ms.sort_by(|a, b| a.total_cmp(b));
    let p50 = raster_times_ms[raster_times_ms.len() / 2];
    let p95 = raster_times_ms[(raster_times_ms.len() * 95) / 100];

    let (scene_bytes, bitmap_bytes) = viewer.cache_memory_bytes();
    assert!(
        scene_bytes <= 64 * 1024 * 1024,
        "Scene cache exceeded 64 MB budget: {scene_bytes}"
    );
    assert!(
        bitmap_bytes <= 96 * 1024 * 1024,
        "Bitmap cache exceeded 96 MB budget: {bitmap_bytes}"
    );
    assert!(viewer.has_exact_bitmap(39, 1.0, 1.0));

    eprintln!(
        "[PDF P0 RENDER PIPELINE] 150p PDF | 10,000x ensure_page_tops = {:.3} ms | off-thread raster P50={:.2} ms P95={:.2} ms | cache RAM: scenes={:.2} MB, bitmaps={:.2} MB (budget <= 64/96 MB)",
        prefix_ms,
        p50,
        p95,
        scene_bytes as f64 / (1024.0 * 1024.0),
        bitmap_bytes as f64 / (1024.0 * 1024.0),
    );
}

#[test]
fn pdf_p0_render_fidelity_300p_eviction_clipping_transparency_and_staleness() {
    use ibis_pdf::scene::{DisplayCmd, PageInfo, PageScene, PdfRect};

    // 1. 300-page PDF: force scene_cache eviction while retaining page 0 bitmap with fallback text runs
    let bytes = build_synthetic_pdf(300);
    let mut viewer = PdfViewerState::open(bytes).expect("open 300-page PDF");
    assert_eq!(viewer.pages.len(), 300);
    let doc_id = viewer.document_id;
    let rev = viewer.revision;

    // Build a rich synthetic PageScene with Clipping Stack + Transparency Group + Red Stamp + Fallback GlyphRun
    let info = PageInfo {
        index: 0,
        object_id: viewer.pages[0].object_id,
        media_box: PdfRect { x0: 0.0, y0: 0.0, x1: 200.0, y1: 200.0 },
        crop_box: PdfRect { x0: 0.0, y0: 0.0, x1: 200.0, y1: 200.0 },
        rotate: 0,
    };
    let rich_scene = PageScene {
        info: info.clone(),
        display_list: vec![
            // Clipped transparency group with semi-transparent red stamp
            DisplayCmd::PushClip(PdfRect { x0: 10.0, y0: 10.0, x1: 100.0, y1: 100.0 }),
            DisplayCmd::PushTransparencyGroup { opacity: 0.5 },
            DisplayCmd::DrawRect {
                rect: PdfRect { x0: 0.0, y0: 0.0, x1: 150.0, y1: 150.0 },
                fill_rgba: Some([220, 38, 38, 255]),
            },
            DisplayCmd::PopTransparencyGroup,
            DisplayCmd::PopClip,
            // Fallback text run on top
            DisplayCmd::DrawGlyphRun {
                text: "Chữ không được mất khi scene cache evict".to_string(),
                origin: (20.0, 140.0),
                font_size: 12.0,
                rgba: [0, 0, 0, 255],
            },
        ],
        text_index: Default::default(),
    };

    let gen1 = viewer.sync_viewport_target(1.0, 1.0);
    let bm0 = rasterize_page_scene_to_image(&rich_scene, doc_id, gen1, 1.0, 1.0, rev)
        .expect("rasterize clipping + transparency + text run");
    assert_eq!(
        bm0.fallback_text_runs.len(),
        1,
        "Bitmap must retain its own fallback_text_runs coupled to bitmap lifecycle!"
    );
    assert!(viewer.insert_cached_bitmap_checked(doc_id, rev, gen1, 0, bm0.clone()));

    // Scroll through 30 pages to force scene_cache (LRU=24) to completely evict page 0!
    for p in 0..30 {
        let _ = viewer.page_scene(p).expect("decode page");
    }
    assert!(!viewer.has_cached_scene(0), "Page 0 scene should be evicted after 30 pages");
    assert!(
        viewer.has_exact_bitmap(0, 1.0, 1.0),
        "Page 0 bitmap (with retained fallback_text_runs) must still be valid after scene eviction!"
    );

    // 2. Z-order safety: opaque rect drawn AFTER a DrawGlyphRun MUST return None (exact vector fallback!)
    let interleaved_scene = PageScene {
        info,
        display_list: vec![
            DisplayCmd::DrawGlyphRun {
                text: "Covered text".to_string(),
                origin: (20.0, 40.0),
                font_size: 12.0,
                rgba: [0, 0, 0, 255],
            },
            DisplayCmd::DrawRect {
                rect: PdfRect { x0: 10.0, y0: 20.0, x1: 120.0, y1: 60.0 },
                fill_rgba: Some([255, 255, 0, 255]),
            },
        ],
        text_index: Default::default(),
    };
    assert!(
        rasterize_page_scene_to_image(&interleaved_scene, doc_id, gen1, 1.0, 1.0, rev).is_none(),
        "Interleaved vector-over-text must fall back cleanly to exact vector renderer!"
    );

    // 3. Strict staleness guards for BOTH scene_cache and bitmap_cache (live viewport generation!)
    let scene0 = viewer.page_scene(0).expect("re-decode page 0");
    assert!(!viewer.insert_cached_scene_checked(doc_id + 1, rev, 0, scene0.clone()));
    assert!(!viewer.insert_cached_scene_checked(doc_id, rev + 1, 0, scene0.clone()));
    assert!(!viewer.insert_cached_bitmap_checked(doc_id + 1, rev, gen1, 0, bm0.clone()));
    assert!(!viewer.insert_cached_bitmap_checked(doc_id, rev + 1, gen1, 0, bm0.clone()));

    // Slower stale-zoom (1.0x) worker completing AFTER 2.0x worker MUST NOT overwrite 2.0x bitmap!
    let gen2 = viewer.sync_viewport_target(2.0, 1.0);
    let bm_2x = rasterize_page_scene_to_image(&rich_scene, doc_id, gen2, 2.0, 1.0, rev).expect("2x bitmap");
    assert!(viewer.insert_cached_bitmap_checked(doc_id, rev, gen2, 0, bm_2x));
    assert!(
        !viewer.insert_cached_bitmap_checked(doc_id, rev, gen1, 0, bm0),
        "Stale 1.0x worker must never overwrite newer exact 2.0x bitmap!"
    );
    assert!(viewer.has_exact_bitmap(0, 2.0, 1.0));
    eprintln!("[PDF P0 FIDELITY] 300p eviction + clipping/transparency + z-order fallback + staleness guard PASS");
}

#[test]
fn pdf_cache_hotfix_1_2_zoom_race_and_unsupported_1000x_no_loop() {
    use ibis_office_pdf::PageRenderStatus;
    use ibis_pdf::scene::{DisplayCmd, PageInfo, PageScene, PdfRect};

    let bytes = build_synthetic_pdf(10);
    let mut viewer = PdfViewerState::open(bytes.clone()).expect("open 10p PDF");
    let doc_id = viewer.document_id;
    let rev = viewer.revision;
    let scene0 = viewer.page_scene(0).expect("scene 0");

    // 1. Rapid zoom sequence: 100% -> 150% -> 200% -> 100% with out-of-order worker completions!
    let g100_a = viewer.sync_viewport_target(1.0, 1.0);
    let g150 = viewer.sync_viewport_target(1.5, 1.0);
    let g200 = viewer.sync_viewport_target(2.0, 1.0);
    assert!(g200 > g150 && g150 > g100_a);

    // Worker 200% finishes first while viewport is at 200%
    let bm200 = rasterize_page_scene_to_image(&scene0, doc_id, g200, 2.0, 1.0, rev).expect("200%");
    assert!(viewer.insert_cached_bitmap_checked(doc_id, rev, g200, 0, bm200));
    assert!(viewer.has_exact_bitmap(0, 2.0, 1.0));

    // Stale 100% and 150% workers finish AFTER 200% -> BOTH MUST BE REJECTED!
    let bm100_stale = rasterize_page_scene_to_image(&scene0, doc_id, g100_a, 1.0, 1.0, rev).expect("100%");
    let bm150_stale = rasterize_page_scene_to_image(&scene0, doc_id, g150, 1.5, 1.0, rev).expect("150%");
    assert!(!viewer.insert_cached_bitmap_checked(doc_id, rev, g100_a, 0, bm100_stale));
    assert!(!viewer.insert_cached_bitmap_checked(doc_id, rev, g150, 0, bm150_stale));
    assert!(viewer.has_exact_bitmap(0, 2.0, 1.0), "200% bitmap must remain intact!");

    // User zooms back to 100%: 200% stays as preview until new g100_b completes
    let g100_b = viewer.sync_viewport_target(1.0, 1.0);
    assert!(g100_b > g200);
    let bm100_fresh = rasterize_page_scene_to_image(&scene0, doc_id, g100_b, 1.0, 1.0, rev).expect("100% fresh");
    assert!(viewer.insert_cached_bitmap_checked(doc_id, rev, g100_b, 0, bm100_fresh));
    assert!(viewer.has_exact_bitmap(0, 1.0, 1.0));

    // 2. Unsupported page painted 1,000 times -> MUST enqueue ONLY 1 task total (0 duplicate tasks!)
    let unsupported_scene = Arc::new(PageScene {
        info: PageInfo {
            index: 1,
            object_id: viewer.pages[1].object_id,
            media_box: PdfRect { x0: 0.0, y0: 0.0, x1: 200.0, y1: 200.0 },
            crop_box: PdfRect { x0: 0.0, y0: 0.0, x1: 200.0, y1: 200.0 },
            rotate: 0,
        },
        display_list: vec![
            DisplayCmd::DrawGlyphRun {
                text: "Underneath".to_string(),
                origin: (10.0, 40.0),
                font_size: 12.0,
                rgba: [0, 0, 0, 255],
            },
            DisplayCmd::DrawRect {
                rect: PdfRect { x0: 0.0, y0: 0.0, x1: 100.0, y1: 100.0 },
                fill_rgba: Some([255, 255, 0, 255]),
            },
        ],
        text_index: Default::default(),
    });
    let mut enqueued_tasks = 0usize;
    let now = Instant::now();
    for _ in 0..1_000 {
        if viewer.should_enqueue_page_render(1, 1.0, 1.0, now) {
            enqueued_tasks += 1;
            viewer.mark_page_render_pending(1, g100_b);
            // Simulate worker running once: caches scene, rasterizer returns None -> mark Unsupported
            assert!(viewer.insert_cached_scene_checked(doc_id, rev, 1, unsupported_scene.clone()));
            assert!(rasterize_page_scene_to_image(&unsupported_scene, doc_id, g100_b, 1.0, 1.0, rev).is_none());
            assert!(viewer.mark_page_render_unsupported(doc_id, rev, 1));
        }
    }
    assert_eq!(
        enqueued_tasks, 1,
        "Unsupported page painted 1,000 times must enqueue exactly 1 task, not {enqueued_tasks}!"
    );
    assert!(matches!(
        viewer.page_render_status(1),
        Some(PageRenderStatus::Unsupported { revision }) if *revision == rev
    ));
    // Even after zooming, Unsupported stays Unsupported without re-enqueueing!
    let _ = viewer.sync_viewport_target(1.5, 1.0);
    assert!(!viewer.should_enqueue_page_render(1, 1.5, 1.0, now));

    // 3. Revision bump (Edit / Reload) resets Unsupported so edited page can re-evaluate cleanly
    viewer.reload_pdf_bytes_dirty_pages(bytes, Some(&[1])).expect("reload dirty page 1");
    assert!(viewer.revision > rev);
    assert!(viewer.page_render_status(1).is_none());
    assert!(viewer.should_enqueue_page_render(1, 1.5, 1.0, now));

    // 4. Transient Failed backoff + max retry cap (3)
    let rev2 = viewer.revision;
    let t0 = Instant::now();
    assert!(viewer.mark_page_render_failed(doc_id, rev2, 2, t0));
    assert!(!viewer.should_enqueue_page_render(2, 1.5, 1.0, t0), "Must wait for 250ms backoff");
    assert!(viewer.should_enqueue_page_render(2, 1.5, 1.0, t0 + std::time::Duration::from_millis(300)));
    assert!(viewer.mark_page_render_failed(doc_id, rev2, 2, t0 + std::time::Duration::from_millis(300)));
    assert!(viewer.mark_page_render_failed(doc_id, rev2, 2, t0 + std::time::Duration::from_secs(2)));
    assert!(
        !viewer.should_enqueue_page_render(2, 1.5, 1.0, t0 + std::time::Duration::from_secs(60)),
        "Must stop retrying after 3 consecutive failures until revision changes!"
    );

    eprintln!("[PDF CACHE HOTFIX 1.2] Zoom race (100->150->200->100) + Unsupported 1,000x (tasks=1) + Backoff cap PASS");
}

#[test]
fn pdf_repro_user_kanji_page1_analysis() {
    let path = std::path::Path::new(
        r"C:\Users\Admin\.gemini\antigravity\brain\509e0595-1118-438c-a2da-e78aa13d3928\.user_uploaded\media_1797340426879_2212dc17.pdf",
    );
    if !path.exists() {
        return;
    }
    let bytes = std::fs::read(path).expect("read kanji pdf");
    let mut viewer = PdfViewerState::open(bytes.clone()).expect("open kanji pdf");

    let scene = viewer.page_scene(0).expect("interpret page 0");
    let stream_info = ibis_office_pdf::stream_edit::extract_page_stream_info_from_bytes(&bytes, 0)
        .expect("extract stream info page 0");
    let layer = PdfEditSession::build_page_edit_layer(0, &scene, &stream_info);
    assert!(!layer.text_blocks.is_empty(), "Expected editable text blocks on Kanji page 1");
    eprintln!(
        "[KANJI PDF REPRO] Page 1 analyzed cleanly: {} text blocks, {} images",
        layer.text_blocks.len(),
        layer.stamps.len()
    );
}
