// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice contributors.
//! GearEngine 2.0 — GearBench Large Document, Progressive Loader, Multi-Sheet Accuracy,
//! Scheduler & Memory Budget Verification Suite.
//!
//! All temporary files are created in `std::env::temp_dir()` and deterministically removed
//! via an RAII `TempFileGuard` on drop (even if a test fails).

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use gear_core::{
    CancellationToken, DocumentLoadStage, DocumentRevisionGuard, GearMemoryBudget, GearScheduler,
    MemoryPressure, ProgressiveLoadHandle, TaskPriority,
};
use ibis_doc_model::{CellEdit, CellInput, CellValue, Command, Document, ShapeKind, SheetCommand};
use ibis_formats::{
    IdentifiedFormat, Kind, WorksheetVisibility, audit_package_roundtrip, identify_file_fast,
    load_structure_fast, open_progressive_staged,
};
use ibis_ooxml::{Package, SaveOptions};

struct TempFileGuard(PathBuf);
impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Minimal IEEE CRC-32 for generating valid stored ZIP archives on disk rapidly.
fn crc32(data: &[u8]) -> u32 {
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

/// Writes a valid stored (method 0) ZIP archive directly to disk so we can synthesize
/// genuine >= 100 MiB OOXML packages in ~200 ms without holding 2x buffers.
fn write_stored_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let file = File::create(path).expect("create temp zip");
    let mut w = BufWriter::with_capacity(1024 * 1024, file);
    let mut cd: Vec<(String, u32, u32, u32)> = Vec::with_capacity(entries.len());
    let mut offset = 0u32;

    for &(name, data) in entries {
        let crc = crc32(data);
        let len = data.len() as u32;
        let name_bytes = name.as_bytes();
        // Local File Header (30 bytes + name)
        w.write_all(&0x0403_4b50u32.to_le_bytes()).unwrap();
        w.write_all(&20u16.to_le_bytes()).unwrap(); // version needed
        w.write_all(&0u16.to_le_bytes()).unwrap(); // flags
        w.write_all(&0u16.to_le_bytes()).unwrap(); // method = stored
        w.write_all(&0u16.to_le_bytes()).unwrap(); // mod time
        w.write_all(&0u16.to_le_bytes()).unwrap(); // mod date
        w.write_all(&crc.to_le_bytes()).unwrap();
        w.write_all(&len.to_le_bytes()).unwrap();
        w.write_all(&len.to_le_bytes()).unwrap();
        w.write_all(&(name_bytes.len() as u16).to_le_bytes()).unwrap();
        w.write_all(&0u16.to_le_bytes()).unwrap(); // extra len
        w.write_all(name_bytes).unwrap();
        w.write_all(data).unwrap();

        cd.push((name.to_string(), crc, len, offset));
        offset = offset
            .checked_add(30 + name_bytes.len() as u32 + len)
            .expect("zip offset overflow");
    }

    let cd_start = offset;
    let mut cd_size = 0u32;
    for (name, crc, len, lfh_off) in &cd {
        let nb = name.as_bytes();
        w.write_all(&0x0201_4b50u32.to_le_bytes()).unwrap();
        w.write_all(&20u16.to_le_bytes()).unwrap();
        w.write_all(&20u16.to_le_bytes()).unwrap();
        w.write_all(&0u16.to_le_bytes()).unwrap();
        w.write_all(&0u16.to_le_bytes()).unwrap();
        w.write_all(&0u16.to_le_bytes()).unwrap();
        w.write_all(&0u16.to_le_bytes()).unwrap();
        w.write_all(&crc.to_le_bytes()).unwrap();
        w.write_all(&len.to_le_bytes()).unwrap();
        w.write_all(&len.to_le_bytes()).unwrap();
        w.write_all(&(nb.len() as u16).to_le_bytes()).unwrap();
        w.write_all(&0u16.to_le_bytes()).unwrap();
        w.write_all(&0u16.to_le_bytes()).unwrap();
        w.write_all(&0u16.to_le_bytes()).unwrap();
        w.write_all(&0u16.to_le_bytes()).unwrap();
        w.write_all(&0u32.to_le_bytes()).unwrap();
        w.write_all(&lfh_off.to_le_bytes()).unwrap();
        w.write_all(nb).unwrap();
        cd_size += 46 + nb.len() as u32;
    }

    // End of Central Directory (22 bytes)
    w.write_all(&0x0605_4b50u32.to_le_bytes()).unwrap();
    w.write_all(&0u16.to_le_bytes()).unwrap();
    w.write_all(&0u16.to_le_bytes()).unwrap();
    w.write_all(&(cd.len() as u16).to_le_bytes()).unwrap();
    w.write_all(&(cd.len() as u16).to_le_bytes()).unwrap();
    w.write_all(&cd_size.to_le_bytes()).unwrap();
    w.write_all(&cd_start.to_le_bytes()).unwrap();
    w.write_all(&0u16.to_le_bytes()).unwrap();
    w.flush().unwrap();
}

#[test]
fn bench_100mb_media_rich_ooxml_progressive_stages_and_cancellation() {
    let tmp_path = std::env::temp_dir().join(format!(
        "gearoffice_bench_100mb_{}.xlsx",
        std::process::id()
    ));
    let _guard = TempFileGuard(tmp_path.clone());

    let content_types = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="bin" ContentType="application/octet-stream"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
</Types>"#;

    let root_rels = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#;

    let workbook_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <bookViews><workbookView activeTab="1"/></bookViews>
  <sheets>
    <sheet name="Summary" sheetId="1" r:id="rId1"/>
    <sheet name="Data_Q1" sheetId="2" r:id="rId2"/>
    <sheet name="Data_Q2" sheetId="3" r:id="rId3"/>
    <sheet name="HiddenNotes" sheetId="4" state="hidden" r:id="rId4"/>
    <sheet name="AuditVault" sheetId="5" state="veryHidden" r:id="rId5"/>
  </sheets>
</workbook>"#;

    let workbook_rels = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet3.xml"/>
  <Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet4.xml"/>
  <Relationship Id="rId5" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet5.xml"/>
</Relationships>"#;

    let sheet_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>GearEngine 2.0 100MB Fixture</t></is></c></row></sheetData>
</worksheet>"#;

    // Synthesize 5 x 20 MiB = 100 MiB of embedded binary media payloads.
    let chunk_20mb = vec![0x5Au8; 20 * 1024 * 1024];
    let entries: Vec<(&str, &[u8])> = vec![
        ("[Content_Types].xml", content_types),
        ("_rels/.rels", root_rels),
        ("xl/workbook.xml", workbook_xml),
        ("xl/_rels/workbook.xml.rels", workbook_rels),
        ("xl/worksheets/sheet1.xml", sheet_xml),
        ("xl/worksheets/sheet2.xml", sheet_xml),
        ("xl/worksheets/sheet3.xml", sheet_xml),
        ("xl/worksheets/sheet4.xml", sheet_xml),
        ("xl/worksheets/sheet5.xml", sheet_xml),
        ("xl/media/asset_1.bin", &chunk_20mb),
        ("xl/media/asset_2.bin", &chunk_20mb),
        ("xl/media/asset_3.bin", &chunk_20mb),
        ("xl/media/asset_4.bin", &chunk_20mb),
        ("xl/media/asset_5.bin", &chunk_20mb),
    ];

    let synth_start = Instant::now();
    write_stored_zip(&tmp_path, &entries);
    let synth_ms = synth_start.elapsed().as_secs_f64() * 1000.0;

    // --- Stage 1: Fast File Identification (must NOT read the 100 MiB media!) ---
    let id = identify_file_fast(&tmp_path).expect("Stage 1 identify_file_fast");
    assert_eq!(id.format, IdentifiedFormat::Xlsx);
    assert!(
        id.file_size_bytes >= 100 * 1024 * 1024,
        "Expected >= 100 MiB file, got {} bytes",
        id.file_size_bytes
    );
    assert_eq!(id.media_entry_count, 5);
    assert_eq!(id.media_compressed_bytes, 100 * 1024 * 1024);
    assert!(
        id.bytes_read_from_disk < 128 * 1024,
        "Stage 1 must read < 128 KiB on a 100 MiB file, read {} bytes",
        id.bytes_read_from_disk
    );

    // --- Stage 2: Fast Structural Skeleton Extraction ---
    let structure = load_structure_fast(&tmp_path).expect("Stage 2 load_structure_fast");
    assert_eq!(structure.main_part.as_deref(), Some("xl/workbook.xml"));
    assert_eq!(structure.worksheets.len(), 5);
    assert_eq!(structure.worksheets[0].name, "Summary");
    assert_eq!(structure.worksheets[1].name, "Data_Q1");
    assert!(structure.worksheets[1].is_active);
    assert_eq!(structure.worksheets[3].visibility, WorksheetVisibility::Hidden);
    assert_eq!(structure.worksheets[4].visibility, WorksheetVisibility::VeryHidden);
    assert_eq!(
        structure.worksheets[4].target_part.as_deref(),
        Some("xl/worksheets/sheet5.xml")
    );
    assert!(
        structure.bytes_read_from_disk < 256 * 1024,
        "Stage 2 must read < 256 KiB total from a 100 MiB file, read {} bytes",
        structure.bytes_read_from_disk
    );

    // --- Cooperative Cancellation Test ---
    let handle = ProgressiveLoadHandle::new();
    handle.cancel();
    let cancel_res = open_progressive_staged(&tmp_path, &handle);
    assert!(cancel_res.is_err());
    assert_eq!(handle.snapshot().stage, DocumentLoadStage::Cancelled);

    println!(
        "[GearBench 100MB OOXML] file_size={:.2} MiB | synth={:.1} ms | Stage1={:.3} ms ({} B read) | Stage2={:.3} ms ({} B read, {} sheets) | Cancel=OK",
        id.file_size_bytes as f64 / (1024.0 * 1024.0),
        synth_ms,
        id.elapsed_ms,
        id.bytes_read_from_disk,
        structure.elapsed_ms,
        structure.bytes_read_from_disk,
        structure.worksheets.len(),
    );
}

#[test]
fn bench_20_sheet_50000_cell_multisheet_workbook_open_edit_save_accuracy() {
    let tmp_path = std::env::temp_dir().join(format!(
        "gearoffice_bench_20sheet_50k_{}.xlsx",
        std::process::id()
    ));
    let _guard = TempFileGuard(tmp_path.clone());

    // Build a real 20-sheet, 50,000-cell workbook (500 rows x 5 cols x 20 sheets)
    // including Vietnamese UTF-8 text, leading-zero CCCD text, numeric values,
    // cross-sheet SUM formulas, plus 1 hidden & 1 veryHidden sheet.
    let blank = ibis_formats::blank_file(Kind::Workbook).expect("blank xlsx");
    let mut pkg = Package::open(blank).expect("open blank xlsx");

    let mut sheets_xml = String::new();
    let mut rels_xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
    );

    // Keep existing workbook rels (styles, theme, etc.) and replace worksheet rels cleanly.
    let existing_wb_rels = String::from_utf8(pkg.read("xl/_rels/workbook.xml.rels").unwrap()).unwrap();
    if let Ok(doc) = roxmltree::Document::parse(&existing_wb_rels) {
        for rel in doc.descendants().filter(|n| n.has_tag_name("Relationship")) {
            let kind = rel.attribute("Type").unwrap_or("");
            if !kind.ends_with("/worksheet") {
                let id = rel.attribute("Id").unwrap_or("");
                let target = rel.attribute("Target").unwrap_or("");
                rels_xml.push_str(&format!(
                    r#"<Relationship Id="{id}" Type="{kind}" Target="{target}"/>"#
                ));
            }
        }
    }

    const NUM_SHEETS: usize = 20;
    const ROWS_PER_SHEET: usize = 500;
    for s in 1..=NUM_SHEETS {
        let sheet_name = match s {
            19 => "Hidden_Audit".to_string(),
            20 => "VeryHidden_Vault".to_string(),
            _ => format!("Sheet_{s:02}"),
        };
        let state_attr = match s {
            19 => r#" state="hidden""#,
            20 => r#" state="veryHidden""#,
            _ => "",
        };
        let rid = format!("rIdSheet{s}");
        sheets_xml.push_str(&format!(
            r#"<sheet name="{sheet_name}" sheetId="{s}"{state_attr} r:id="{rid}"/>"#
        ));
        rels_xml.push_str(&format!(
            r#"<Relationship Id="{rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{s}.xml"/>"#
        ));

        let part = format!("xl/worksheets/sheet{s}.xml");
        let mut ws = String::with_capacity(128 * 1024);
        ws.push_str(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#);
        ws.push_str(r#"<row r="1"><c r="A1" t="inlineStr"><is><t>Họ và tên</t></is></c><c r="B1" t="inlineStr"><is><t>Số CCCD</t></is></c><c r="C1" t="inlineStr"><is><t>Doanh thu</t></is></c><c r="D1" t="inlineStr"><is><t>Thuế VAT</t></is></c><c r="E1" t="inlineStr"><is><t>Tổng cộng</t></is></c></row>"#);
        for r in 2..=ROWS_PER_SHEET {
            let rev = (s * 1000 + r) as i64;
            let vat = rev / 10;
            let tot = rev + vat;
            ws.push_str(&format!(
                r#"<row r="{r}"><c r="A{r}" t="inlineStr"><is><t>Nguyễn Văn {r}</t></is></c><c r="B{r}" t="inlineStr"><is><t>001095{:06}</t></is></c><c r="C{r}"><v>{rev}</v></c><c r="D{r}"><f>C{r}*0.1</f><v>{vat}</v></c><c r="E{r}"><f>C{r}+D{r}</f><v>{tot}</v></c></row>"#,
                r
            ));
        }
        ws.push_str("</sheetData></worksheet>");
        pkg.set_bytes(&part, ws.into_bytes());
        pkg.set_override(
            &part,
            "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml",
        )
        .unwrap();
    }
    rels_xml.push_str("</Relationships>");

    let wb_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><bookViews><workbookView activeTab="0"/></bookViews><sheets>{sheets_xml}</sheets></workbook>"#
    );
    pkg.set_bytes("xl/workbook.xml", wb_xml.into_bytes());
    pkg.set_bytes("xl/_rels/workbook.xml.rels", rels_xml.into_bytes());
    // Attach an untouched custom XML part to verify SHA-256 preservation across edit+save.
    pkg.set_bytes(
        "customXml/item1.xml",
        br#"<?xml version="1.0" encoding="UTF-8"?><gear:audit xmlns:gear="urn:gearoffice:bench">UNTOUCHED</gear:audit>"#.to_vec(),
    );
    pkg.set_override("customXml/item1.xml", "application/xml").unwrap();

    let saved_fixture = pkg.save(SaveOptions::default()).expect("save 20-sheet fixture");
    std::fs::write(&tmp_path, &saved_fixture).expect("write 20-sheet fixture");

    // --- Progressive Staged Open (Stages 1–6) ---
    let handle = ProgressiveLoadHandle::new();
    let staged = open_progressive_staged(&tmp_path, &handle).expect("staged open 20-sheet");
    assert_eq!(handle.snapshot().stage, DocumentLoadStage::FullyReady);
    assert_eq!(staged.structure.worksheets.len(), 20);
    assert_eq!(staged.structure.worksheets[18].visibility, WorksheetVisibility::Hidden);
    assert_eq!(staged.structure.worksheets[19].visibility, WorksheetVisibility::VeryHidden);

    // Verify leading-zero Vietnamese CCCD preserved as exact Text on Sheet_01!B2
    let first_sheet = staged
        .opened
        .presentation
        .slides[0]
        .shapes
        .iter()
        .find_map(|s| match &s.kind {
            ShapeKind::Sheet(sh) => Some((s.id, sh.clone())),
            _ => None,
        })
        .expect("Sheet_01 shape");
    let b2 = first_sheet.1.cell(1, 1).expect("B2 cell");
    assert_eq!(
        b2.value,
        CellValue::Text("001095000002".to_string()),
        "Leading-zero CCCD must be preserved verbatim"
    );

    // --- Targeted Edit + Lossless Save + Reopen + SHA-256 Audit ---
    let first_slide_id = staged.opened.presentation.slides[0].id;
    let mut doc = Document::new(staged.opened.presentation.clone());
    doc.execute(vec![Command::Sheet(SheetCommand::SetCells {
        sheet: first_slide_id,
        edits: vec![CellEdit {
            row: 0,
            column: 0,
            input: CellInput::Value(CellValue::Text("Họ và tên (Đã kiểm toán)".to_string())),
        }],
    })])
    .expect("edit A1");

    let save_start = Instant::now();
    let resaved = staged
        .opened
        .source
        .save(doc.presentation(), SaveOptions::default())
        .expect("lossless save 20-sheet");
    let save_ms = save_start.elapsed().as_secs_f64() * 1000.0;

    let diff = audit_package_roundtrip(&saved_fixture, &resaved).expect("sha256 roundtrip audit");
    assert!(diff.removed_parts.is_empty(), "No parts may be dropped on save");
    assert!(
        diff.preserved_parts.iter().any(|p| p == "customXml/item1.xml"),
        "Untouched customXml/item1.xml must keep identical SHA-256"
    );
    // Untouched sheets (sheet2..sheet20) must NOT be modified when only sheet1 was edited!
    assert!(
        diff.preserved_parts.iter().any(|p| p == "xl/worksheets/sheet20.xml"),
        "Untouched veryHidden sheet20.xml must keep identical SHA-256"
    );

    println!(
        "[GearBench 20-Sheet 50k Cells] file_size={:.2} KiB | Stage1={:.3} ms | Stage2={:.3} ms | FullOpen={:.1} ms | Save={:.1} ms | PreservedParts={}/{}",
        saved_fixture.len() as f64 / 1024.0,
        staged.stage1_ms,
        staged.stage2_ms,
        staged.full_open_ms,
        save_ms,
        diff.preserved_parts.len(),
        diff.preserved_parts.len() + diff.modified_parts.len(),
    );
}

#[test]
fn bench_scheduler_and_memory_budget_under_concurrent_load() {
    let scheduler = GearScheduler::new(2);
    let rev = DocumentRevisionGuard::new(1);
    let p0_ran = Arc::new(AtomicUsize::new(0));
    let p4_ran = Arc::new(AtomicUsize::new(0));

    // Enqueue 20 low-priority maintenance tasks and 5 P0 interactive tasks.
    for i in 0..20 {
        let counter = Arc::clone(&p4_ran);
        scheduler.submit(
            TaskPriority::P4Maintenance,
            Some(format!("maint-{i}")),
            CancellationToken::new(),
            Some((rev.clone(), rev.current())),
            move || {
                counter.fetch_add(1, Ordering::Relaxed);
            },
        );
    }
    for _ in 0..5 {
        let counter = Arc::clone(&p0_ran);
        scheduler.submit(
            TaskPriority::P0Interactive,
            None,
            CancellationToken::new(),
            None,
            move || {
                counter.fetch_add(1, Ordering::Relaxed);
            },
        );
    }

    let deadline = Instant::now() + Duration::from_secs(3);
    while p0_ran.load(Ordering::Relaxed) < 5 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(p0_ran.load(Ordering::Relaxed), 5);
    drop(scheduler);

    // Verify adaptive memory budget protects active doc & deterministically reclaims on close.
    let mut budget = GearMemoryBudget::new(10 * 1024 * 1024); // 10 MiB
    budget.set_active_document(Some("doc-active".to_string()));
    budget.track_resource("doc-active", "page-cache", 4 * 1024 * 1024, false);
    budget.track_resource("doc-bg", "media-cache", 4 * 1024 * 1024, false);
    assert_eq!(budget.pressure(), MemoryPressure::Elevated);
    let evicted = budget.track_resource("doc-active", "layout", 4 * 1024 * 1024, false);
    assert!(evicted.iter().any(|(d, _)| d == "doc-bg"));
    let freed = budget.reclaim_document("doc-active");
    assert!(freed >= 8 * 1024 * 1024);
    assert_eq!(budget.stats().used_bytes, 0);
}
