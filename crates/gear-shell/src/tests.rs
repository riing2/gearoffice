// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Automated verification tests for `gear-shell` 3.1 (Checkpoints 0, 1, 2, 6).

use std::io::Write;
use std::path::Path;

use gear_formats::{DocumentDomain, SourceFormat};
use gear_presentation::PresentationCommand;

use crate::commands::{CommandRouteOutcome, CommandRouter, ShortcutInputContext};
use crate::lifecycle::{DocumentLifecycleManager, SaveDisposition};
use crate::recovery::{GearGuard, GearRecoveryJournal};
use crate::scheduler::ShellTaskCoordinator;
use crate::workspace::{NativeDocumentSession, NativeSpreadsheetBackend, NativeWorkspaceRouter};

fn write_minimal_zip(path: &Path, entries: &[(&str, &[u8])]) {
    // Minimal uncompressed (STORED, method 0) ZIP archive writer for deterministic synthetic fixtures.
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let off = out.len() as u32;
        let nb = name.as_bytes();
        let len = data.len() as u32;
        let crc = crc32_simple(data);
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

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&off.to_le_bytes());
        central.extend_from_slice(nb);
    }
    let cd_off = out.len() as u32;
    let cd_len = central.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_len.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());

    let mut f = std::fs::File::create(path).unwrap();
    f.write_all(&out).unwrap();
}

fn crc32_simple(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn build_synthetic_xlsx(path: &Path) {
    let ct = br#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
</Types>"#;
    let rels = br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#;
    let wb = br#"<?xml version="1.0" encoding="UTF-8"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets><sheet name="Revenue" sheetId="1" r:id="rId1"/></sheets>
</workbook>"#;
    let wb_rels = br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
</Relationships>"#;
    let sheet1 = br#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1"><c r="A1" t="inlineStr"><is><t>GearOffice</t></is></c><c r="B1"><v>2026</v></c></row>
  </sheetData>
</worksheet>"#;
    write_minimal_zip(
        path,
        &[
            ("[Content_Types].xml", ct),
            ("_rels/.rels", rels),
            ("xl/workbook.xml", wb),
            ("xl/_rels/workbook.xml.rels", wb_rels),
            ("xl/worksheets/sheet1.xml", sheet1),
        ],
    );
}

fn build_synthetic_ods(path: &Path) {
    let mimetype = b"application/vnd.oasis.opendocument.spreadsheet";
    let manifest = br#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0">
  <manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.spreadsheet"/>
  <manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>
</manifest:manifest>"#;
    let content = br#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0">
  <office:body><office:spreadsheet>
    <table:table table:name="GiaoThuy">
      <table:table-row>
        <table:table-cell office:value-type="string"><text:p>00123</text:p></table:table-cell>
      </table:table-row>
    </table:table>
  </office:spreadsheet></office:body>
</office:document-content>"#;
    write_minimal_zip(
        path,
        &[
            ("mimetype", mimetype),
            ("META-INF/manifest.xml", manifest),
            ("content.xml", content),
        ],
    );
}

fn build_synthetic_pptx(path: &Path) {
    let ct = br#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
  <Override PartName="/ppt/slides/slide2.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
</Types>"#;
    let rels = br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;
    let pres = br#"<?xml version="1.0" encoding="UTF-8"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <p:sldIdLst>
    <p:sldId id="256" r:id="rId1"/>
    <p:sldId id="257" r:id="rId2"/>
  </p:sldIdLst>
  <p:sldSz cx="9144000" cy="6858000"/>
</p:presentation>"#;
    let pres_rels = br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide2.xml"/>
</Relationships>"#;
    let slide1 = br#"<?xml version="1.0" encoding="UTF-8"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    <p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1000000" cy="500000"/></a:xfrm></p:spPr>
      <p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Slide One</a:t></a:r></a:p></p:txBody>
    </p:sp>
  </p:spTree></p:cSld>
</p:sld>"#;
    let slide2 = br#"<?xml version="1.0" encoding="UTF-8"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld><p:spTree>
    <p:sp><p:nvSpPr><p:cNvPr id="3" name="Title 2"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1000000" cy="500000"/></a:xfrm></p:spPr>
      <p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Slide Two</a:t></a:r></a:p></p:txBody>
    </p:sp>
  </p:spTree></p:cSld>
</p:sld>"#;
    write_minimal_zip(
        path,
        &[
            ("[Content_Types].xml", ct),
            ("_rels/.rels", rels),
            ("ppt/presentation.xml", pres),
            ("ppt/_rels/presentation.xml.rels", pres_rels),
            ("ppt/slides/slide1.xml", slide1),
            ("ppt/slides/slide2.xml", slide2),
        ],
    );
}

#[test]
fn writer_commands_never_route_to_spreadsheet() {
    let router = CommandRouter::with_builtin_commands();
    let res = router.route("writer.toggle-bold", DocumentDomain::Spreadsheet, true);
    assert!(matches!(res, CommandRouteOutcome::Rejected { .. }));

    let ok = router.route("sheet.fill-down", DocumentDomain::Spreadsheet, true);
    assert!(matches!(ok, CommandRouteOutcome::Dispatched { .. }));

    // Verify Ctrl+S and Ctrl+Shift+S resolve to actual registered command IDs!
    let save_as = router.dispatch_keyboard_shortcut(
        "s",
        true,
        true,
        false,
        DocumentDomain::Pdf,
        true,
        ShortcutInputContext::default(),
    );
    assert_eq!(
        save_as,
        Some(CommandRouteOutcome::Dispatched {
            command_id: "file.save-as".to_string(),
            target_domain: DocumentDomain::Pdf,
        })
    );
    // IME composition suppresses shortcuts cleanly
    let ime_blocked = router.dispatch_keyboard_shortcut(
        "s",
        true,
        false,
        false,
        DocumentDomain::Writer,
        true,
        ShortcutInputContext {
            ime_composing: true,
            ..Default::default()
        },
    );
    assert!(ime_blocked.is_none());
}

#[test]
fn lifecycle_and_recovery_preserve_original_documents() {
    let mut mgr = DocumentLifecycleManager::new();
    let id = mgr.open_new(DocumentDomain::Spreadsheet, SourceFormat::Ods);
    assert_eq!(
        mgr.get(id).unwrap().save_disposition(),
        SaveDisposition::RequiresSaveAs
    );
    mgr.mark_edited(id);
    assert!(mgr.get(id).unwrap().requires_unsaved_confirmation());

    let dir = std::env::temp_dir().join("gear_shell_recovery_test");
    let journal = GearRecoveryJournal::new(dir.clone());
    let entry = journal
        .write_local_journal(id, None, 1, b"unsaved state")
        .unwrap();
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

#[test]
fn workspace_opens_real_xlsx_ods_pptx_saves_and_rolls_back_on_error() {
    let dir = std::env::temp_dir().join(format!("gear_shell_3_1_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let xlsx_path = dir.join("book.xlsx");
    let ods_path = dir.join("sheet.ods");
    let pptx_path = dir.join("deck.pptx");
    let corrupt_path = dir.join("corrupt.xlsx");
    build_synthetic_xlsx(&xlsx_path);
    build_synthetic_ods(&ods_path);
    build_synthetic_pptx(&pptx_path);
    std::fs::write(&corrupt_path, b"PK\x03\x04corrupted_not_a_real_zip").unwrap();

    let mut router = NativeWorkspaceRouter::new(dir.join("recovery"), 2);

    // 1. Open real XLSX -> GearWorkbook (NOT empty grid!) + Save As
    let xlsx_tab = router.open_file(&xlsx_path).expect("open xlsx");
    assert_eq!(xlsx_tab.format, SourceFormat::Xlsx);
    match router.session(xlsx_tab.doc_id).unwrap() {
        NativeDocumentSession::Spreadsheet { backend, .. } => {
            assert!(matches!(backend, NativeSpreadsheetBackend::Ooxml(_)));
            assert_eq!(backend.sheet_names(), vec!["Revenue"]);
            let vp = backend.query_viewport(0, 0, 10, 0, 10);
            assert_eq!(vp.cells.len(), 2);
        }
        _ => panic!("expected Spreadsheet session"),
    }
    let xlsx_copy = dir.join("book_copy.xlsx");
    router.save_document_as(xlsx_tab.doc_id, &xlsx_copy).expect("save xlsx copy");
    assert!(xlsx_copy.exists());

    // 2. Open real ODS -> OdfWorkbook preserving SourceFormat::Ods (NEVER XLSX!) + Save As
    let ods_tab = router.open_file(&ods_path).expect("open ods");
    assert_eq!(ods_tab.format, SourceFormat::Ods);
    match router.session(ods_tab.doc_id).unwrap() {
        NativeDocumentSession::Spreadsheet { format, backend, .. } => {
            assert_eq!(*format, SourceFormat::Ods);
            assert!(matches!(backend, NativeSpreadsheetBackend::Odf { .. }));
            assert_eq!(backend.sheet_names(), vec!["GiaoThuy"]);
        }
        _ => panic!("expected ODS Spreadsheet session"),
    }
    let ods_copy = dir.join("sheet_copy.ods");
    router.save_document_as(ods_tab.doc_id, &ods_copy).expect("save ods copy");
    assert!(ods_copy.exists());

    // 3. Open real PPTX -> NativePresentationSession + ReorderSlides + Save + Undo + Save + Reopen
    let pptx_tab = router.open_file(&pptx_path).expect("open pptx");
    {
        let Some(NativeDocumentSession::Presentation(pres)) = router.session_mut(pptx_tab.doc_id) else {
            panic!("expected Presentation session");
        };
        assert_eq!(pres.doc.slides.len(), 2);
        assert_eq!(pres.doc.slides[0].xml_slide_id, 256);
        pres.execute(PresentationCommand::ReorderSlides {
            from_index: 0,
            to_index: 1,
        })
        .expect("reorder slides");
        assert_eq!(pres.doc.slides[0].xml_slide_id, 257);
    }
    router.save_document(pptx_tab.doc_id, None).expect("save reordered pptx");
    // Reopen independently to verify disk slide order changed to [257, 256]
    let reopened = gear_presentation::NativePresentationSession::open(&pptx_path).unwrap();
    assert_eq!(reopened.doc.slides[0].xml_slide_id, 257);
    assert_eq!(reopened.doc.slides[1].xml_slide_id, 256);

    // Undo after Save and re-save -> disk slide order restored to [256, 257]!
    {
        let Some(NativeDocumentSession::Presentation(pres)) = router.session_mut(pptx_tab.doc_id) else {
            panic!("expected Presentation session");
        };
        assert!(pres.undo());
    }
    router.save_document(pptx_tab.doc_id, None).expect("save undone pptx");
    let reopened2 = gear_presentation::NativePresentationSession::open(&pptx_path).unwrap();
    assert_eq!(reopened2.doc.slides[0].xml_slide_id, 256);
    assert_eq!(reopened2.doc.slides[1].xml_slide_id, 257);

    // 4. Failed open_file() rollback: ZERO ghost docs, active doc preserved!
    let prev_active = router.active_doc_id();
    let prev_count = router.lifecycle.session_count();
    let prev_tabs = router.tabs.len();
    assert!(router.open_file(&corrupt_path).is_err());
    assert_eq!(router.active_doc_id(), prev_active);
    assert_eq!(router.lifecycle.session_count(), prev_count);
    assert_eq!(router.tabs.len(), prev_tabs);

    // 5. Tab switching preserves per-tab view state & reordering works
    router.tab_view_state_mut(xlsx_tab.doc_id).unwrap().scroll_y = 420.0;
    assert!(router.activate_tab(ods_tab.doc_id));
    assert_eq!(router.active_doc_id(), Some(ods_tab.doc_id));
    assert_eq!(router.tab_view_state(xlsx_tab.doc_id).unwrap().scroll_y, 420.0);
    assert!(router.reorder_tab(0, 2));
    assert_eq!(router.tabs[2].doc_id, xlsx_tab.doc_id);
    assert!(router.rename_tab(ods_tab.doc_id, "GiaoThuy_Renamed.ods".to_string()));
    assert_eq!(router.lifecycle.get(ods_tab.doc_id).unwrap().display_name, "GiaoThuy_Renamed.ods");

    // Cleanup
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn safe_close_ods_undo_after_save_conflict_and_command_execution() {
    let dir = std::env::temp_dir().join(format!("gear_shell_3_2_integrity_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let ods_path = dir.join("budget.ods");
    build_synthetic_ods(&ods_path);

    let mut router = NativeWorkspaceRouter::new(dir.join("recovery"), 2);
    let tab = router.open_file(&ods_path).expect("open ods");
    assert!(router.total_reserved_memory_bytes() > 0);
    assert_eq!(router.session(tab.doc_id).unwrap().source_format(), SourceFormat::Ods);

    // 1. Edit ODS cell (0,0) from "00123" -> "00999" (leading-zero string preserved!)
    {
        let Some(NativeDocumentSession::Spreadsheet { backend, .. }) =
            router.session_mut(tab.doc_id)
        else {
            panic!("expected ODS spreadsheet");
        };
        backend
            .apply_ods_cell_edit(
                0,
                0,
                0,
                gear_odf::OdfCellValue::Text(std::sync::Arc::from("00999")),
                None,
            )
            .expect("apply ods edit");
    }
    router.sync_dirty_state(tab.doc_id);
    let rec = router
        .write_recovery_checkpoint(tab.doc_id, b"00999")
        .expect("write recovery");
    assert!(rec.journal_path.exists());

    // 2. Safe close on dirty doc MUST NOT close or delete recovery journal!
    let close_req = router.execute_command(tab.doc_id, "file.close");
    assert!(matches!(
        close_req.close_outcome,
        Some(crate::workspace::CloseRequestOutcome::NeedsUnsavedConfirmation { .. })
    ));
    assert!(router.session(tab.doc_id).is_some());
    assert!(rec.journal_path.exists());

    // Cancel keeps session and recovery journal intact
    assert_eq!(
        router.resolve_close_document(tab.doc_id, crate::workspace::CloseDecision::Cancel),
        crate::workspace::CloseRequestOutcome::Cancelled
    );
    assert!(router.session(tab.doc_id).is_some());
    assert!(rec.journal_path.exists());

    // 3. Real command execution: Zoom In + Save -> Undo -> Save -> Reopen verifies original "00123" restored!
    let z = router.execute_command(tab.doc_id, "view.zoom-in");
    assert!(z.succeeded);
    assert_eq!(router.tab_view_state(tab.doc_id).unwrap().zoom_percent, 110);

    let sv1 = router.execute_command(tab.doc_id, "file.save");
    assert!(sv1.succeeded, "save failed: {}", sv1.message);
    assert!(!rec.journal_path.exists(), "journal cleaned after confirmed save");

    let wb_after_edit = gear_odf::OdfWorkbook::open(&ods_path).unwrap();
    let (v1, _, _) = wb_after_edit.sheets[0].store.get_cell(0, 0).unwrap();
    assert_eq!(v1.raw_display_string(), "00999");

    // Undo after Save via unified executor!
    let u = router.execute_command(tab.doc_id, "edit.undo");
    assert!(u.succeeded, "undo failed: {}", u.message);
    assert!(router.session(tab.doc_id).unwrap().is_dirty());

    let sv2 = router.execute_command(tab.doc_id, "file.save");
    assert!(sv2.succeeded, "save after undo failed: {}", sv2.message);
    let wb_after_undo = gear_odf::OdfWorkbook::open(&ods_path).unwrap();
    let (v2, _, _) = wb_after_undo.sheets[0].store.get_cell(0, 0).unwrap();
    assert_eq!(v2.raw_display_string(), "00123");

    // 4. External modification of source ODS MUST block Save As (§3)!
    let copy_path = dir.join("budget_copy.ods");
    // Modify file length externally
    let mut raw = std::fs::read(&ods_path).unwrap();
    raw.extend_from_slice(b"   ");
    std::fs::write(&ods_path, &raw).unwrap();
    let conflict_err = router.save_document_as(tab.doc_id, &copy_path);
    assert!(conflict_err.is_err(), "expected external source conflict error on Save As");

    // 5. Closing releases global reserved memory back to 0!
    assert_eq!(
        router.resolve_close_document(tab.doc_id, crate::workspace::CloseDecision::Discard),
        crate::workspace::CloseRequestOutcome::Closed
    );
    assert_eq!(router.total_reserved_memory_bytes(), 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn synthetic_3_sheet_45917_row_ods_scroll_edit_save_reopen() {
    // Mandatory synthetic large-sheet regression (§11): 3 sheets, Sheet 3 has 45,917 rows x 10 cols
    // (459,170+ populated cells, synthetic data only — ZERO real resident data).
    let dir = std::env::temp_dir().join(format!("gear_shell_large_ods_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let ods_path = dir.join("synthetic_45k.ods");
    let mimetype = b"application/vnd.oasis.opendocument.spreadsheet";
    let manifest = br#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0">
  <manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.spreadsheet"/>
  <manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>
</manifest:manifest>"#;

    let mut content = String::with_capacity(64 * 1024);
    content.push_str(r#"<?xml version="1.0" encoding="UTF-8"?><office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"><office:body><office:spreadsheet>"#);
    // Sheet 1: 59 populated rows
    content.push_str(r#"<table:table table:name="Summary"><table:table-row table:number-rows-repeated="59"><table:table-cell office:value-type="string" table:number-columns-repeated="10"><text:p>S1</text:p></table:table-cell></table:table-row></table:table>"#);
    // Sheet 2: 261 populated rows
    content.push_str(r#"<table:table table:name="Detail"><table:table-row table:number-rows-repeated="261"><table:table-cell office:value-type="string" table:number-columns-repeated="10"><text:p>S2</text:p></table:table-cell></table:table-row></table:table>"#);
    // Sheet 3: 45,917 populated rows x 10 cols + 1,002,659 trailing empty rows
    content.push_str(r#"<table:table table:name="LargeData">"#);
    content.push_str(r#"<table:table-row table:number-rows-repeated="45917"><table:table-cell office:value-type="string" table:number-columns-repeated="10"><text:p>SYN</text:p></table:table-cell></table:table-row>"#);
    content.push_str(r#"<table:table-row table:number-rows-repeated="1002659"><table:table-cell table:number-columns-repeated="10"/></table:table-row>"#);
    content.push_str(r#"</table:table></office:spreadsheet></office:body></office:document-content>"#);

    write_minimal_zip(
        &ods_path,
        &[
            ("mimetype", mimetype),
            ("META-INF/manifest.xml", manifest),
            ("content.xml", content.as_bytes()),
        ],
    );

    let mut router = NativeWorkspaceRouter::new(dir.join("recovery"), 2);
    let tab = router.open_file(&ods_path).expect("open 45k ods");
    assert_eq!(tab.format, SourceFormat::Ods);

    // Scroll to bottom (row 45,916), back to top (row 0), edit start/middle/end
    {
        let Some(NativeDocumentSession::Spreadsheet { backend, .. }) =
            router.session_mut(tab.doc_id)
        else {
            panic!("expected ODS session");
        };
        assert_eq!(backend.sheet_count(), 3);
        let bottom = backend.query_viewport(2, 45_910, 45_916, 0, 9);
        assert!(!bottom.cells.is_empty());
        let top = backend.query_viewport(2, 0, 5, 0, 9);
        assert!(!top.cells.is_empty());

        backend
            .apply_ods_cell_edit(2, 0, 0, gear_odf::OdfCellValue::Text(std::sync::Arc::from("START_EDIT")), None)
            .unwrap();
        backend
            .apply_ods_cell_edit(2, 22_958, 0, gear_odf::OdfCellValue::Text(std::sync::Arc::from("MID_EDIT")), None)
            .unwrap();
        backend
            .apply_ods_cell_edit(2, 45_916, 0, gear_odf::OdfCellValue::Text(std::sync::Arc::from("END_EDIT")), None)
            .unwrap();
    }

    router.save_document(tab.doc_id, None).expect("save 45k ods");

    let reopened = gear_odf::OdfWorkbook::open(&ods_path).expect("reopen 45k ods");
    assert_eq!(reopened.sheets[2].store.get_cell(0, 0).unwrap().0.raw_display_string(), "START_EDIT");
    assert_eq!(reopened.sheets[2].store.get_cell(22_958, 0).unwrap().0.raw_display_string(), "MID_EDIT");
    assert_eq!(reopened.sheets[2].store.get_cell(45_916, 0).unwrap().0.raw_display_string(), "END_EDIT");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn global_memory_budget_rejects_over_allocation_without_evicting_unsaved_docs() {
    let dir = std::env::temp_dir().join(format!("gear_shell_mem_cap_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let xlsx1 = dir.join("wb1.xlsx");
    let xlsx2 = dir.join("wb2.xlsx");
    build_synthetic_xlsx(&xlsx1);
    build_synthetic_xlsx(&xlsx2);

    let mut router = NativeWorkspaceRouter::new(dir.join("recovery"), 2);
    // Tight 40 MiB cap: wb1 fits (takes 40 MiB), wb2 MUST be rejected cleanly instead of over-allocating!
    router.global_memory_cap_bytes = 40 * 1024 * 1024;
    let tab1 = router.open_file(&xlsx1).expect("wb1 fits within 40 MiB cap");
    let err = router.open_file(&xlsx2);
    assert!(err.is_err(), "wb2 must be rejected when global memory budget is exhausted");
    assert_eq!(router.tabs.len(), 1);
    assert!(router.session(tab1.doc_id).is_some());

    // After closing wb1, memory is released and wb2 opens cleanly!
    router.close_document(tab1.doc_id);
    assert_eq!(router.total_reserved_memory_bytes(), 0);
    assert!(router.open_file(&xlsx2).is_ok());

    let _ = std::fs::remove_dir_all(&dir);
}
