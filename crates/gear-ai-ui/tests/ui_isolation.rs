//! UI Isolation Tests for `gear-ai-ui`.

use gear_ai_router::{EngineKind, RouterDocumentKind};
use gear_ai_ui::{AiUiMessage, AiUiSessionStore, AiUiThemeSpec, quick_actions_for_engine};

#[test]
fn ui_themes_and_quick_actions_are_strictly_segregated_per_engine() {
    let w_theme = AiUiThemeSpec::for_engine(EngineKind::Writer);
    let s_theme = AiUiThemeSpec::for_engine(EngineKind::Spreadsheet);
    assert_eq!(w_theme.primary_hex, 0x2563EB);
    assert_eq!(s_theme.primary_hex, 0x16834A);

    let w_chips = quick_actions_for_engine(EngineKind::Writer);
    let s_chips = quick_actions_for_engine(EngineKind::Spreadsheet);
    let p_chips = quick_actions_for_engine(EngineKind::DisabledPdf);

    assert!(!w_chips.is_empty());
    assert!(!s_chips.is_empty());
    assert!(p_chips.is_empty());
    assert!(w_chips.iter().all(|c| c.engine == EngineKind::Writer && c.id.starts_with("writer_")));
    assert!(s_chips.iter().all(|c| c.engine == EngineKind::Spreadsheet && c.id.starts_with("sheet_")));
}

#[test]
fn ui_session_store_prevents_cross_tab_and_cross_engine_message_bleed() {
    let mut store = AiUiSessionStore::new();
    store.activate_tab("tab-w", "doc-1", "r1", RouterDocumentKind::Writer);
    store
        .push_message_verified(
            "tab-w",
            "doc-1",
            EngineKind::Writer,
            AiUiMessage {
                is_user: true,
                text: "Soạn tờ trình".into(),
                steps_count: 1,
                elapsed_ms: 120,
                failed: false,
            },
        )
        .unwrap();

    // Switch to Spreadsheet tab
    let active = store.activate_tab("tab-x", "wb-9", "r9", RouterDocumentKind::Spreadsheet);
    assert_eq!(active.binding.engine_kind, EngineKind::Spreadsheet);
    assert!(active.messages.is_empty(), "Spreadsheet tab MUST start with zero Writer messages!");

    // Cross-engine push to tab-x pretending to be Writer MUST be rejected!
    assert!(
        store
            .push_message_verified(
                "tab-x",
                "doc-1",
                EngineKind::Writer,
                AiUiMessage {
                    is_user: false,
                    text: "Leaked writer response".into(),
                    steps_count: 1,
                    elapsed_ms: 10,
                    failed: false,
                },
            )
            .is_err()
    );

    // Switching back to tab-w preserves Writer's own feed untouched.
    let restored = store.activate_tab("tab-w", "doc-1", "r1", RouterDocumentKind::Writer);
    assert_eq!(restored.messages.len(), 1);
    assert_eq!(restored.messages[0].text, "Soạn tờ trình");
}
