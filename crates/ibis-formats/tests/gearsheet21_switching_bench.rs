// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice contributors.
//! GearSheet 2.1 — Instant Worksheet Switching, 100k/500k-Row Streaming,
//! 100 MiB Media-Rich File-Backed Open, Smart Cache Eviction, and Lossless Save
//! with Unloaded Worksheets Benchmark & Regression Suite.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use gear_core::GearScheduler;
use ibis_formats::{
    LazyWorkbookStore, WorksheetLifecycle, audit_package_roundtrip,
};

struct TempFileGuard(PathBuf);
impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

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

fn write_zip(path: &Path, entries: &[(&str, Vec<u8>, bool)]) {
    let file = File::create(path).expect("create zip");
    let mut w = BufWriter::with_capacity(1024 * 1024, file);
    let mut cd: Vec<(String, u16, u32, u32, u32, u32)> = Vec::with_capacity(entries.len());
    let mut offset = 0u32;

    for (name, raw, deflate) in entries {
        let crc = crc32(raw);
        let uncomp_len = raw.len() as u32;
        let compressed;
        let (method, payload): (u16, &[u8]) = if *deflate {
            compressed = miniz_oxide::deflate::compress_to_vec(raw, 4);
            (8, &compressed)
        } else {
            (0, raw.as_slice())
        };
        let comp_len = payload.len() as u32;
        let nb = name.as_bytes();

        w.write_all(&0x0403_4b50u32.to_le_bytes()).unwrap();
        w.write_all(&20u16.to_le_bytes()).unwrap();
        w.write_all(&0u16.to_le_bytes()).unwrap();
        w.write_all(&method.to_le_bytes()).unwrap();
        w.write_all(&0u16.to_le_bytes()).unwrap();
        w.write_all(&0u16.to_le_bytes()).unwrap();
        w.write_all(&crc.to_le_bytes()).unwrap();
        w.write_all(&comp_len.to_le_bytes()).unwrap();
        w.write_all(&uncomp_len.to_le_bytes()).unwrap();
        w.write_all(&(nb.len() as u16).to_le_bytes()).unwrap();
        w.write_all(&0u16.to_le_bytes()).unwrap();
        w.write_all(nb).unwrap();
        w.write_all(payload).unwrap();

        cd.push((name.to_string(), method, crc, comp_len, uncomp_len, offset));
        offset = offset.checked_add(30 + nb.len() as u32 + comp_len).unwrap();
    }

    let cd_start = offset;
    let mut cd_size = 0u32;
    for (name, method, crc, comp_len, uncomp_len, lfh_off) in &cd {
        let nb = name.as_bytes();
        w.write_all(&0x0201_4b50u32.to_le_bytes()).unwrap();
        w.write_all(&20u16.to_le_bytes()).unwrap();
        w.write_all(&20u16.to_le_bytes()).unwrap();
        w.write_all(&0u16.to_le_bytes()).unwrap();
        w.write_all(&method.to_le_bytes()).unwrap();
        w.write_all(&0u16.to_le_bytes()).unwrap();
        w.write_all(&0u16.to_le_bytes()).unwrap();
        w.write_all(&crc.to_le_bytes()).unwrap();
        w.write_all(&comp_len.to_le_bytes()).unwrap();
        w.write_all(&uncomp_len.to_le_bytes()).unwrap();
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

fn build_numeric_sheet_xml(rows: usize, cols: usize) -> Vec<u8> {
    let mut s = String::with_capacity(rows * cols * 28 + 256);
    s.push_str(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#);
    for r in 1..=rows {
        s.push_str(&format!(r#"<row r="{r}">"#));
        for c in 0..cols {
            let col_ch = (b'A' + c as u8) as char;
            let val = r * 10 + c;
            s.push_str(&format!(r#"<c r="{col_ch}{r}"><v>{val}</v></c>"#));
        }
        s.push_str("</row>");
    }
    s.push_str("</sheetData></worksheet>");
    s.into_bytes()
}

fn build_formula_sheet_xml(rows: usize) -> Vec<u8> {
    let mut s = String::with_capacity(rows * 96 + 256);
    s.push_str(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#);
    for r in 1..=rows {
        let cached = (r * 10 + 1) as f64 * 1.1;
        s.push_str(&format!(
            r#"<row r="{r}"><c r="A{r}"><f>Sheet1_Light!B{r}*1.1</f><v>{cached:.1}</v></c></row>"#
        ));
    }
    s.push_str("</sheetData></worksheet>");
    s.into_bytes()
}

#[test]
fn fixture_a_light_to_100k_and_500k_row_switching_and_cached_return() {
    let path = std::env::temp_dir().join(format!(
        "gearsheet21_fixture_a_{}.xlsx",
        std::process::id()
    ));
    let _guard = TempFileGuard(path.clone());

    let content_types = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
</Types>"#
        .to_vec();
    let root_rels = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#
        .to_vec();
    let wb_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <bookViews><workbookView activeTab="0"/></bookViews>
  <sheets>
    <sheet name="Sheet1_Light" sheetId="1" r:id="rId1"/>
    <sheet name="Sheet2_100k" sheetId="2" r:id="rId2"/>
    <sheet name="Sheet3_500k" sheetId="3" r:id="rId3"/>
    <sheet name="Sheet4_Formulas" sheetId="4" r:id="rId4"/>
  </sheets>
</workbook>"#
        .to_vec();
    let wb_rels = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet3.xml"/>
  <Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet4.xml"/>
</Relationships>"#
        .to_vec();

    let s1 = build_numeric_sheet_xml(1_000, 3);
    let s2 = build_numeric_sheet_xml(100_000, 3);
    let s3 = build_numeric_sheet_xml(500_000, 2);
    let s4 = build_formula_sheet_xml(2_000);
    let total_uncomp_mb = (s1.len() + s2.len() + s3.len() + s4.len()) as f64 / (1024.0 * 1024.0);

    write_zip(
        &path,
        &[
            ("[Content_Types].xml", content_types, true),
            ("_rels/.rels", root_rels, true),
            ("xl/workbook.xml", wb_xml, true),
            ("xl/_rels/workbook.xml.rels", wb_rels, true),
            ("xl/worksheets/sheet1.xml", s1, true),
            ("xl/worksheets/sheet2.xml", s2, true),
            ("xl/worksheets/sheet3.xml", s3, true),
            ("xl/worksheets/sheet4.xml", s4, true),
        ],
    );

    let open_t0 = Instant::now();
    let store = Arc::new(LazyWorkbookStore::open(&path, 512 * 1024 * 1024).expect("lazy open"));
    let open_ms = open_t0.elapsed().as_secs_f64() * 1000.0;

    // All 4 sheets must start Unloaded (zero eager parsing of 500k rows!)
    assert_eq!(store.sheet_count(), 4);
    for i in 0..4 {
        assert_eq!(store.sheet_lifecycle(i), Some(WorksheetLifecycle::Unloaded));
    }

    // 1. Activate light sheet (1,000 rows)
    let m1 = store.activate_sheet(0).expect("activate sheet 1");
    assert_eq!(m1.row_count, 1_000);
    assert_eq!(m1.cell_count, 3_000);
    assert_eq!(store.sheet_lifecycle(0), Some(WorksheetLifecycle::Ready));
    assert_eq!(store.sheet_lifecycle(1), Some(WorksheetLifecycle::Unloaded));

    // 2. Switch to 100,000-row sheet (300,000 cells)
    let m2 = store.activate_sheet(1).expect("activate 100k sheet");
    assert_eq!(m2.row_count, 100_000);
    assert_eq!(m2.cell_count, 300_000);
    assert_eq!(store.sheet_lifecycle(1), Some(WorksheetLifecycle::Ready));

    // 3. Switch to 500,000-row sheet (1,000,000 cells)
    let m3 = store.activate_sheet(2).expect("activate 500k sheet");
    assert_eq!(m3.row_count, 500_000);
    assert_eq!(m3.cell_count, 1_000_000);
    assert_eq!(store.sheet_lifecycle(2), Some(WorksheetLifecycle::Ready));

    // 4. Switch back to Sheet 1 (must be cached hit, < 5 ms!)
    let m1_cached = store.activate_sheet(0).expect("cached return sheet 1");
    assert!(m1_cached.cached_hit);
    assert!(
        m1_cached.tab_click_ms < 5.0,
        "Cached sheet switch must be < 5 ms, got {:.3} ms",
        m1_cached.tab_click_ms
    );

    // 5. Async priority-scheduled activation of Formula sheet via GearScheduler
    let scheduler = GearScheduler::new(2);
    let (tx, rx) = mpsc::channel();
    store.activate_sheet_async(3, &scheduler, move |res| {
        let _ = tx.send(res);
    });
    let m4 = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("async sheet4")
        .expect("sheet4 ok");
    assert_eq!(m4.row_count, 2_000);
    let a1 = store.get_cell(3, 0, 0).expect("Sheet4!A1");
    assert_eq!(a1.formula.as_deref(), Some("Sheet1_Light!B1*1.1"));

    let peak_mb = store.memory_peak_bytes() as f64 / (1024.0 * 1024.0);
    let freed = store.close();
    assert!(freed > 0);
    assert_eq!(store.memory_used_bytes(), 0);

    println!(
        "[GearSheet 2.1 Fixture A] zip={:.2} MiB (uncomp={:.1} MiB) | Open={:.2} ms | S1(1k)={:.2} ms | S2(100k): firstVis={:.2} ms full={:.1} ms | S3(500k/1M cells): firstVis={:.2} ms full={:.1} ms | CachedReturn={:.3} ms | PeakTracked={:.1} MiB",
        store.package().file_size() as f64 / (1024.0 * 1024.0),
        total_uncomp_mb,
        open_ms,
        m1.fully_loaded_ms,
        m2.first_visible_cells_ms,
        m2.fully_loaded_ms,
        m3.first_visible_cells_ms,
        m3.fully_loaded_ms,
        m1_cached.tab_click_ms,
        peak_mb,
    );
}

#[test]
fn fixture_b_20_sheet_lazy_edit_and_lossless_save_preserves_18_unloaded_sheets() {
    let src_path = std::env::temp_dir().join(format!(
        "gearsheet21_fixture_b_src_{}.xlsx",
        std::process::id()
    ));
    let out_path = std::env::temp_dir().join(format!(
        "gearsheet21_fixture_b_out_{}.xlsx",
        std::process::id()
    ));
    let _g1 = TempFileGuard(src_path.clone());
    let _g2 = TempFileGuard(out_path.clone());

    let mut entries: Vec<(&str, Vec<u8>, bool)> = Vec::new();
    let content_types = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="bin" ContentType="application/octet-stream"/>
</Types>"#
        .to_vec();
    let root_rels = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#
        .to_vec();

    let mut sheets_xml = String::new();
    let mut rels_xml = String::from(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#);
    let mut sheet_names_owned: Vec<(String, Vec<u8>)> = Vec::new();

    for i in 1..=20 {
        let state = match i {
            19 => r#" state="hidden""#,
            20 => r#" state="veryHidden""#,
            _ => "",
        };
        sheets_xml.push_str(&format!(
            r#"<sheet name="Sheet_{i:02}" sheetId="{i}"{state} r:id="rId{i}"/>"#
        ));
        rels_xml.push_str(&format!(
            r#"<Relationship Id="rId{i}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{i}.xml"/>"#
        ));
        let part = format!("xl/worksheets/sheet{i}.xml");
        let xml = build_numeric_sheet_xml(500, 4);
        sheet_names_owned.push((part, xml));
    }
    rels_xml.push_str("</Relationships>");
    let wb_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><bookViews><workbookView activeTab="0"/></bookViews><sheets>{sheets_xml}</sheets></workbook>"#
    );

    entries.push(("[Content_Types].xml", content_types, true));
    entries.push(("_rels/.rels", root_rels, true));
    entries.push(("xl/workbook.xml", wb_xml.into_bytes(), true));
    entries.push(("xl/_rels/workbook.xml.rels", rels_xml.into_bytes(), true));
    for (p, x) in &sheet_names_owned {
        entries.push((p.as_str(), x.clone(), true));
    }
    entries.push((
        "customXml/item1.xml",
        br#"<gear:meta xmlns:gear="urn:gear:21">KEEP-VERBATIM</gear:meta>"#.to_vec(),
        true,
    ));
    entries.push(("xl/media/logo.bin", vec![0xABu8; 256 * 1024], false));

    write_zip(&src_path, &entries);

    // Open lazily: load ONLY Sheet 0 and Sheet 1, edit Sheet 1, leave 18 sheets UNLOADED!
    let store = LazyWorkbookStore::open(&src_path, 64 * 1024 * 1024).expect("open 20-sheet");
    store.activate_sheet(0).expect("load sheet 0");
    store.activate_sheet(1).expect("load sheet 1");
    store
        .edit_cell(1, 0, 0, "Đã chỉnh sửa — GearSheet 2.1")
        .expect("edit sheet 1 A1");
    assert_eq!(store.sheet_lifecycle(1), Some(WorksheetLifecycle::Dirty));
    for i in 2..20 {
        assert_eq!(store.sheet_lifecycle(i), Some(WorksheetLifecycle::Unloaded));
    }

    // Switch back to Sheet 0 then return to Sheet 1: unsaved edit must stay intact!
    store.activate_sheet(0).expect("switch back to sheet 0");
    store.activate_sheet(1).expect("return to sheet 1");
    assert_eq!(
        store.get_cell(1, 0, 0).map(|c| c.raw_value),
        Some("Đã chỉnh sửa — GearSheet 2.1".to_string())
    );

    // Lossless targeted save: ONLY sheet2.xml rewritten; 18 unloaded sheets + media + customXml raw-copied!
    let stats = store.save_lossless(&out_path).expect("lossless save");
    assert_eq!(stats.rewritten_parts, 1);
    assert_eq!(stats.copied_raw_parts, entries.len() - 1);

    let orig_bytes = std::fs::read(&src_path).unwrap();
    let saved_bytes = std::fs::read(&out_path).unwrap();
    let diff = audit_package_roundtrip(&orig_bytes, &saved_bytes).expect("sha256 audit");
    assert!(diff.removed_parts.is_empty());
    assert_eq!(diff.modified_parts, vec!["xl/worksheets/sheet2.xml"]);
    assert!(diff.custom_xml_hashes_intact);
    assert!(diff.media_hashes_intact);
    assert!(
        diff.preserved_parts
            .iter()
            .any(|p| p == "xl/worksheets/sheet20.xml")
    );

    // Reopen saved file and verify Sheet 1 edit persisted AND Sheet 20 still loads intact!
    let reopened = LazyWorkbookStore::open(&out_path, 64 * 1024 * 1024).expect("reopen saved");
    reopened.activate_sheet(1).expect("load edited sheet 1");
    assert_eq!(
        reopened.get_cell(1, 0, 0).map(|c| c.raw_value),
        Some("Đã chỉnh sửa — GearSheet 2.1".to_string())
    );
    let m20 = reopened.activate_sheet(19).expect("load untouched veryHidden sheet 20");
    assert_eq!(m20.row_count, 500);

    println!(
        "[GearSheet 2.1 Fixture B 20-Sheet Lossless] Rewritten={} | RawCopied={} | Save={:.2} ms | PreservedParts={}/{}",
        stats.rewritten_parts,
        stats.copied_raw_parts,
        stats.elapsed_ms,
        diff.preserved_parts.len(),
        entries.len(),
    );
}

#[test]
fn fixture_d_100mb_media_rich_sheet_switching_and_eviction() {
    let path = std::env::temp_dir().join(format!(
        "gearsheet21_fixture_d_100mb_{}.xlsx",
        std::process::id()
    ));
    let _guard = TempFileGuard(path.clone());

    let content_types = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="bin" ContentType="application/octet-stream"/>
</Types>"#
        .to_vec();
    let root_rels = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#
        .to_vec();
    let wb_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <bookViews><workbookView activeTab="0"/></bookViews>
  <sheets>
    <sheet name="Light_Overview" sheetId="1" r:id="rId1"/>
    <sheet name="Heavy_50k" sheetId="2" r:id="rId2"/>
    <sheet name="Heavy_50k_B" sheetId="3" r:id="rId3"/>
  </sheets>
</workbook>"#
        .to_vec();
    let wb_rels = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet3.xml"/>
</Relationships>"#
        .to_vec();

    let s1 = build_numeric_sheet_xml(500, 3);
    let s2 = build_numeric_sheet_xml(50_000, 3);
    let s3 = build_numeric_sheet_xml(50_000, 3);
    let media_50mb = vec![0x77u8; 50 * 1024 * 1024];

    write_zip(
        &path,
        &[
            ("[Content_Types].xml", content_types, true),
            ("_rels/.rels", root_rels, true),
            ("xl/workbook.xml", wb_xml, true),
            ("xl/_rels/workbook.xml.rels", wb_rels, true),
            ("xl/worksheets/sheet1.xml", s1, true),
            ("xl/worksheets/sheet2.xml", s2, true),
            ("xl/worksheets/sheet3.xml", s3, true),
            ("xl/media/huge_1.bin", media_50mb.clone(), false),
            ("xl/media/huge_2.bin", media_50mb, false),
        ],
    );

    // Tight 20 MiB memory budget so activating Sheet 3 evicts clean Sheet 2 (NOT dirty Sheet 1!).
    let open_t0 = Instant::now();
    let store = LazyWorkbookStore::open(&path, 20 * 1024 * 1024).expect("open 100mb");
    let open_ms = open_t0.elapsed().as_secs_f64() * 1000.0;
    assert!(store.package().file_size() >= 100 * 1024 * 1024);
    assert!(
        store.package().bytes_read_on_open() < 128 * 1024,
        "FileBackedPackage must read < 128 KiB on 100 MiB file"
    );

    let m1 = store.activate_sheet(0).expect("sheet1");
    store.edit_cell(0, 0, 0, "Pinned Dirty Edit").unwrap();
    let m2 = store.activate_sheet(1).expect("sheet2");
    let m3 = store.activate_sheet(2).expect("sheet3");

    // Sheet 1 (Dirty) MUST NOT be evicted; Sheet 2 (Clean, > 10 MiB) should be evicted under 20 MiB budget.
    assert_eq!(store.sheet_lifecycle(0), Some(WorksheetLifecycle::Dirty));
    assert!(
        m3.evicted_sheets.iter().any(|n| n == "Heavy_50k")
            || store.sheet_lifecycle(1) == Some(WorksheetLifecycle::Evicted),
        "Expected clean Heavy_50k to be evicted under tight 20 MiB budget"
    );

    // Re-activating evicted Sheet 2 reloads cleanly!
    let m2_reload = store.activate_sheet(1).expect("reload evicted sheet2");
    assert_eq!(m2_reload.row_count, 50_000);
    assert_eq!(store.sheet_lifecycle(1), Some(WorksheetLifecycle::Ready));

    let freed = store.close();
    assert!(freed > 0);
    assert_eq!(store.memory_used_bytes(), 0);

    println!(
        "[GearSheet 2.1 Fixture D 100MB Media-Rich] file={:.2} MiB | Open={:.2} ms ({} B read) | S1(500)={:.2} ms | S2(50k): firstVis={:.2} ms full={:.1} ms | S3(50k)={:.1} ms | Evicted={:?} | Reclaim=100%",
        store.package().file_size() as f64 / (1024.0 * 1024.0),
        open_ms,
        store.package().bytes_read_on_open(),
        m1.fully_loaded_ms,
        m2.first_visible_cells_ms,
        m2.fully_loaded_ms,
        m3.fully_loaded_ms,
        m3.evicted_sheets,
    );
}
