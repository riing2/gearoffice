//! Strict Runtime Isolation & Lazy Initialization Verification Suite for `gear-ai-router`.

use gear_ai_router::{EngineKind, GearAiRouter, RouterDocumentKind};
use gear_ai_spreadsheet::SpreadsheetAdaptiveTier;
use gear_ai_writer::WriterAdaptiveTier;

#[test]
fn router_strict_lazy_initialization_writer_only_does_not_init_spreadsheet() {
    let router = GearAiRouter::new();
    assert!(!router.is_writer_initialized());
    assert!(!router.is_spreadsheet_initialized());

    let _w = router.writer();
    assert!(router.is_writer_initialized());
    assert!(
        !router.is_spreadsheet_initialized(),
        "Using Writer AI MUST NOT initialize Spreadsheet AI!"
    );
}

#[test]
fn router_strict_lazy_initialization_spreadsheet_only_does_not_init_writer() {
    let router = GearAiRouter::new();
    assert!(!router.is_writer_initialized());
    assert!(!router.is_spreadsheet_initialized());

    let _s = router.spreadsheet();
    assert!(router.is_spreadsheet_initialized());
    assert!(
        !router.is_writer_initialized(),
        "Using Spreadsheet AI MUST NOT initialize Writer AI!"
    );
}

#[test]
fn router_runtime_state_and_tab_binding_isolation() {
    let router = GearAiRouter::new();
    assert_eq!(router.route(RouterDocumentKind::Writer), EngineKind::Writer);
    assert_eq!(router.route(RouterDocumentKind::Spreadsheet), EngineKind::Spreadsheet);
    assert_eq!(router.route(RouterDocumentKind::Presentation), EngineKind::PresentationLegacy);
    assert_eq!(router.route(RouterDocumentKind::Pdf), EngineKind::DisabledPdf);
    assert!(!EngineKind::DisabledPdf.is_ai_enabled());

    // Bind Tab 1 (Writer) and Tab 2 (Spreadsheet)
    let b_writer = router.bind_and_focus_tab("tab-1", "doc-word-1", "rev-w1", RouterDocumentKind::Writer);
    assert_eq!(b_writer.engine_kind, EngineKind::Writer);

    let b_sheet = router.bind_and_focus_tab("tab-2", "wb-excel-1", "rev-x1", RouterDocumentKind::Spreadsheet);
    assert_eq!(b_sheet.engine_kind, EngineKind::Spreadsheet);
    assert_eq!(router.active_binding().unwrap().tab_id, "tab-2");

    // Writer task pinned to tab-1 MUST pass for tab-1/doc-word-1/Writer, and FAIL against tab-2!
    assert!(router.verify_task_binding("tab-1", "doc-word-1", EngineKind::Writer).is_ok());
    assert!(router.verify_task_binding("tab-2", "doc-word-1", EngineKind::Writer).is_err());
    assert!(router.verify_task_binding("tab-1", "wb-excel-1", EngineKind::Spreadsheet).is_err());

    // Runtime configuration & memory changes on Writer NEVER mutate Spreadsheet and vice versa!
    router.writer().set_adaptive_tier(WriterAdaptiveTier::DeepAnalysis);
    router.spreadsheet().set_adaptive_tier(SpreadsheetAdaptiveTier::Fast);
    assert_eq!(router.writer().config().adaptive_tier, WriterAdaptiveTier::DeepAnalysis);
    assert_eq!(router.spreadsheet().config().adaptive_tier, SpreadsheetAdaptiveTier::Fast);

    router
        .writer()
        .memory()
        .write()
        .unwrap()
        .set_writing_preferences("doc-word-1", Some("Hành chính NĐ 30".into()), None);
    router
        .spreadsheet()
        .memory()
        .write()
        .unwrap()
        .record_matching_rule("wb-excel-1", "Khớp theo CCCD 12 số");

    assert!(router.writer().memory().read().unwrap().session("wb-excel-1").is_none());
    assert!(router.spreadsheet().memory().read().unwrap().session("doc-word-1").is_none());
}
