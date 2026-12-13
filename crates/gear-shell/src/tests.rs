// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Synthetic tests for `gear-shell` 1.0 (NOT VERIFIED in SOURCE_ONLY mode).

use crate::commands::{CommandRouteOutcome, CommandRouter};
use crate::lifecycle::{DocumentLifecycleManager, SaveDisposition};
use crate::recovery::{GearGuard, GearRecoveryJournal};
use crate::scheduler::ShellTaskCoordinator;
use gear_formats::{DocumentDomain, SourceFormat};

#[test]
fn writer_commands_never_route_to_spreadsheet() {
    let router = CommandRouter::with_builtin_commands();
    let res = router.route("writer.toggle-bold", DocumentDomain::Spreadsheet, true);
    assert!(matches!(res, CommandRouteOutcome::Rejected { .. }));

    let ok = router.route("sheet.fill-down", DocumentDomain::Spreadsheet, true);
    assert!(matches!(ok, CommandRouteOutcome::Dispatched { .. }));
}

#[test]
fn lifecycle_and_recovery_preserve_original_documents() {
    let mut mgr = DocumentLifecycleManager::new();
    let id = mgr.open_new(DocumentDomain::Spreadsheet, SourceFormat::Ods);
    assert_eq!(mgr.get(id).unwrap().save_disposition(), SaveDisposition::RequiresSaveAs);
    mgr.mark_edited(id);
    assert!(mgr.get(id).unwrap().requires_unsaved_confirmation());

    let dir = std::env::temp_dir().join("gear_shell_recovery_test");
    let journal = GearRecoveryJournal::new(dir.clone());
    let entry = journal.write_local_journal(id, None, 1, b"unsaved state").unwrap();
    assert!(entry.local_only);
    assert!(entry.journal_path.exists());
    journal.cleanup_journal(&entry);
    let _ = std::fs::remove_dir_all(&dir);

    let guard = GearGuard::default();
    assert!(!guard.allow_macro_auto_exec);
    assert!(!guard.allow_recovery_cloud_upload);
    assert_eq!(guard.inspect_document_risks(true, true, true).len(), 3);
}

#[test]
fn closing_document_cancels_associated_workers() {
    let coord = ShellTaskCoordinator::new(2);
    let id = crate::lifecycle::DocumentId(42);
    let grp = coord.register_document(id);
    assert!(!grp.cancel_token.is_cancelled());
    coord.cancel_and_unregister_document(id);
    assert!(grp.cancel_token.is_cancelled());
}
