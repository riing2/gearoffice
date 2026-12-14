//! End-to-End XLSX Save Fidelity Acceptance Suite (`gear-spreadsheet` P0).
//!
//! Verifies that formatting, empty-cell styles, number formats (0%, dd/mm/yyyy, leading-zero @),
//! wrap text, row heights, column widths, hidden columns, merges, multi-sheet append-only safety,
//! and Save → Undo → Save all persist cleanly into valid OOXML (`xl/styles.xml` + `sheet*.xml`).

use std::io::Write;
use std::path::PathBuf;

use gear_ooxml::PackageReader;
use gear_spreadsheet::changeset::{CellPatch, CellPatchValue, ColLayoutPatch, RowLayoutPatch};
use gear_spreadsheet::metadata::MergeRange;
use gear_spreadsheet::styles::{
    AlignmentSpec, BorderSideSpec, BorderSpec, CellXf, ColorRef, FillSpec, FontSpec,
};
use gear_spreadsheet::workbook::{GearWorkbook, SaveMode};

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn write_stored_zip(path: &std::path::Path, entries: &[(&str, &str)]) {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, body) in entries {
        let nb = name.as_bytes();
        let db = body.as_bytes();
        let crc = crc32(db);
        let offset = out.len() as u32;
        // Local file header
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // stored
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(db.len() as u32).to_le_bytes());
        out.extend_from_slice(&(db.len() as u32).to_le_bytes());
        out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(nb);
        out.extend_from_slice(db);

        // Central directory header
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(db.len() as u32).to_le_bytes());
        central.extend_from_slice(&(db.len() as u32).to_le_bytes());
        central.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(nb);
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    out.extend_from_slice(&central);
    // End of central directory
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    std::fs::write(path, out).expect("write fixture zip");
}

fn build_synthetic_two_sheet_xlsx() -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join("gear_xlsx_save_fidelity_test");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("fixture_{}_{seq}.xlsx", std::process::id()));

    let mut entries: Vec<(&str, &str)> = Vec::new();
    let mut add = |name: &'static str, body: &'static str| entries.push((name, body));

    add(
        "[Content_Types].xml",
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
  <Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
  <Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>
</Types>"#,
    );
    add(
        "_rels/.rels",
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#,
    );
    add(
        "xl/workbook.xml",
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets>
    <sheet name="Sheet1" sheetId="1" r:id="rId1"/>
    <sheet name="Sheet2_Unopened" sheetId="2" r:id="rId2"/>
  </sheets>
</workbook>"#,
    );
    add(
        "xl/_rels/workbook.xml.rels",
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
</Relationships>"#,
    );
    add(
        "xl/styles.xml",
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts>
  <fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills>
  <borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>
  <cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>
  <cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/></cellXfs>
  <cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles>
</styleSheet>"#,
    );
    add(
        "xl/worksheets/sheet1.xml",
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1"><c r="A1" t="inlineStr"><is><t>Header</t></is></c></row>
  </sheetData>
</worksheet>"#,
    );
    add(
        "xl/worksheets/sheet2.xml",
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1"><c r="A1" s="0"><v>99999</v></c></row>
  </sheetData>
</worksheet>"#,
    );
    write_stored_zip(&path, &entries);
    path
}

#[test]
fn e2e_xlsx_styles_empty_cell_numfmt_layout_merges_and_unopened_sheet_preserved() {
    let src = build_synthetic_two_sheet_xlsx();
    let out_path = src.with_file_name(format!("saved_fidelity_{}.xlsx", std::process::id()));

    let wb = GearWorkbook::open(&src, 64 * 1024 * 1024).expect("open fixture");
    wb.activate_sheet(0).expect("load sheet1 only; sheet2 stays unopened");

    // 1. A1: Bold Italic Times New Roman 14pt, white text on blue fill (#1D4ED8), thin border
    let xf_a1 = wb.with_styles_mut(|reg| {
        let font_id = reg.intern_font(FontSpec {
            name: Some("Times New Roman".into()),
            size_pt: Some(14.0),
            bold: true,
            italic: true,
            underline: true,
            strike: false,
            color: Some(ColorRef::Rgb(0xFFFFFFFF)),
        });
        let fill_id = reg.intern_fill(FillSpec {
            pattern_type: Some("solid".into()),
            fg_color: Some(ColorRef::Rgb(0xFF1D4ED8)),
            bg_color: None,
        });
        let border_id = reg.intern_border(BorderSpec {
            left: Some(BorderSideSpec { style: "thin".into(), color: Some(ColorRef::Rgb(0xFF000000)) }),
            right: Some(BorderSideSpec { style: "thin".into(), color: Some(ColorRef::Rgb(0xFF000000)) }),
            top: Some(BorderSideSpec { style: "thin".into(), color: Some(ColorRef::Rgb(0xFF000000)) }),
            bottom: Some(BorderSideSpec { style: "medium".into(), color: Some(ColorRef::Rgb(0xFF000000)) }),
        });
        reg.intern_cell_xf(CellXf {
            num_fmt_id: 0,
            font_id,
            fill_id,
            border_id,
            xf_id: 0,
            apply_font: true,
            apply_fill: true,
            apply_border: true,
            apply_alignment: true,
            alignment: Some(AlignmentSpec {
                horizontal: Some("center".into()),
                vertical: Some("center".into()),
                wrap_text: true,
                indent: 0,
                text_rotation: 0,
                shrink_to_fit: false,
            }),
            ..CellXf::default()
        })
    });
    wb.apply_cell_patch(
        0,
        CellPatch {
            row: 0,
            col: 0,
            value: CellPatchValue::InlineString("Header Styled".into()),
            style_override: Some(xf_a1),
        },
    )
    .unwrap();

    // 2. B2: EMPTY cell with yellow fill (#FEF08A) — must NOT be dropped!
    let xf_b2 = wb.with_styles_mut(|reg| {
        let fill_id = reg.intern_fill(FillSpec {
            pattern_type: Some("solid".into()),
            fg_color: Some(ColorRef::Rgb(0xFFFEF08A)),
            bg_color: None,
        });
        reg.intern_cell_xf(CellXf {
            fill_id,
            apply_fill: true,
            ..CellXf::default()
        })
    });
    wb.apply_cell_patch(
        0,
        CellPatch {
            row: 1,
            col: 1,
            value: CellPatchValue::Clear,
            style_override: Some(xf_b2),
        },
    )
    .unwrap();

    // 3. C1: 0.15 formatted as 0% (numeric, NEVER string "15%"); D1: date dd/mm/yyyy; E1: leading-zero "001234" (@)
    let (xf_pct, xf_date, xf_text) = wb.with_styles_mut(|reg| {
        let nf_pct = reg.intern_num_fmt("0%");
        let nf_date = reg.intern_num_fmt("dd/mm/yyyy");
        let nf_text = reg.intern_num_fmt("@");
        (
            reg.intern_cell_xf(CellXf { num_fmt_id: nf_pct, apply_number_format: true, ..CellXf::default() }),
            reg.intern_cell_xf(CellXf { num_fmt_id: nf_date, apply_number_format: true, ..CellXf::default() }),
            reg.intern_cell_xf(CellXf { num_fmt_id: nf_text, apply_number_format: true, ..CellXf::default() }),
        )
    });
    wb.apply_cell_patch(0, CellPatch { row: 0, col: 2, value: CellPatchValue::Numeric("0.15".into()), style_override: Some(xf_pct) }).unwrap();
    wb.apply_cell_patch(0, CellPatch { row: 0, col: 3, value: CellPatchValue::Numeric("46095".into()), style_override: Some(xf_date) }).unwrap();
    wb.apply_cell_patch(0, CellPatch { row: 0, col: 4, value: CellPatchValue::InlineString("001234".into()), style_override: Some(xf_text) }).unwrap();

    // 4. Row height (row 0 = 32.5pt), Col width (col 0 = 24.0 chars), Hidden col (col 5), Merge A5:C5
    wb.set_row_layout_patch(0, 0, RowLayoutPatch { height_pt: Some(32.5), hidden: None }).unwrap();
    wb.set_col_layout_patch(0, 0, ColLayoutPatch { width_chars: Some(24.0), hidden: None }).unwrap();
    wb.set_col_layout_patch(0, 5, ColLayoutPatch { width_chars: None, hidden: Some(true) }).unwrap();
    wb.set_merges_override(0, vec![MergeRange { r0: 4, c0: 0, r1: 4, c1: 2 }]).unwrap();

    // Save As!
    let stats = wb.save_lossless_with_mode(&out_path, SaveMode::SaveAsRebind).expect("save lossless xlsx");
    assert!(stats.rewritten_parts >= 2, "Both sheet1.xml AND styles.xml must be rewritten, got {}", stats.rewritten_parts);
    assert!(!wb.styles_dirty(), "styles_dirty must clear after SaveAsRebind");

    // Independent OOXML verification via PackageReader
    let pkg = PackageReader::open(&out_path).expect("reopen saved xlsx package");
    let styles_xml = String::from_utf8(pkg.read_part_bytes("xl/styles.xml").unwrap()).unwrap();
    let sheet1_xml = String::from_utf8(pkg.read_part_bytes("xl/worksheets/sheet1.xml").unwrap()).unwrap();
    let sheet2_xml = String::from_utf8(pkg.read_part_bytes("xl/worksheets/sheet2.xml").unwrap()).unwrap();

    assert!(styles_xml.contains("Times New Roman"));
    assert!(styles_xml.contains("FF1D4ED8"));
    assert!(styles_xml.contains("FFFEF08A"));
    assert!(styles_xml.contains("dd/mm/yyyy"));
    assert!(styles_xml.contains("wrapText=\"1\""));
    assert!(sheet1_xml.contains(&format!("r=\"B2\" s=\"{xf_b2}\"")), "Styled empty cell B2 missing in sheet1.xml: {sheet1_xml}");
    assert!(sheet1_xml.contains("<v>0.15</v>"), "Numeric 0.15 must stay numeric!");
    assert!(sheet1_xml.contains("001234"), "Leading-zero text 001234 must be preserved!");
    assert!(sheet1_xml.contains("ht=\"32.50\" customHeight=\"1\""));
    assert!(sheet1_xml.contains("width=\"24.00\" customWidth=\"1\""));
    assert!(sheet1_xml.contains("hidden=\"1\""));
    assert!(sheet1_xml.contains("<mergeCell ref=\"A5:C5\"/>"));
    // Unopened Sheet2 must be untouched!
    assert!(sheet2_xml.contains("<v>99999</v>"));

    // Reopen through GearWorkbook and verify all semantic styles + values + layout
    let wb2 = GearWorkbook::open(&out_path, 64 * 1024 * 1024).expect("reopen via GearWorkbook");
    wb2.activate_sheet(0).unwrap();
    let styles2 = wb2.styles();
    assert!(styles2.cell_xfs.len() > 1);
    let a1 = wb2.get_cell(0, 0, 0).expect("A1");
    assert_eq!(a1.style_idx, xf_a1);
    assert_eq!(styles2.font_for_xf(a1.style_idx).unwrap().name.as_deref(), Some("Times New Roman"));
    assert!(styles2.font_for_xf(a1.style_idx).unwrap().bold);
    assert_eq!(styles2.fill_for_xf(a1.style_idx).unwrap().fg_color, Some(ColorRef::Rgb(0xFF1D4ED8)));

    let b2 = wb2.get_cell(0, 1, 1).expect("Formatted empty cell B2 must survive reopen!");
    assert_eq!(b2.style_idx, xf_b2);
    assert_eq!(styles2.fill_for_xf(b2.style_idx).unwrap().fg_color, Some(ColorRef::Rgb(0xFFFEF08A)));

    let c1 = wb2.get_cell(0, 0, 2).expect("C1");
    assert_eq!(styles2.num_fmt_code_for_xf(c1.style_idx), Some("0%"));
    let d1 = wb2.get_cell(0, 0, 3).expect("D1");
    assert_eq!(styles2.num_fmt_code_for_xf(d1.style_idx), Some("dd/mm/yyyy"));

    let layout2 = wb2.sheet_layout_meta(0).expect("layout meta");
    assert_eq!(layout2.merges, vec![MergeRange { r0: 4, c0: 0, r1: 4, c1: 2 }]);
    assert_eq!(layout2.rows.get(&0).and_then(|r| r.height_pt), Some(32.5));
    assert_eq!(layout2.cols.get(&0).and_then(|c| c.width_chars), Some(24.0));
    assert_eq!(layout2.cols.get(&5).map(|c| c.hidden), Some(true));

    // Also verify deduplication: interning the exact same style again returns the exact same index!
    let dup_xf = wb2.with_styles_mut(|reg| {
        let fill_id = reg.intern_fill(FillSpec {
            pattern_type: Some("solid".into()),
            fg_color: Some(ColorRef::Rgb(0xFFFEF08A)),
            bg_color: None,
        });
        reg.intern_cell_xf(CellXf { fill_id, apply_fill: true, ..CellXf::default() })
    });
    assert_eq!(dup_xf, xf_b2, "Style deduplication must return identical cellXf index");
    assert!(!wb2.styles_dirty(), "Deduplicated lookup must NOT mark styles dirty");

    // Keep out_path printed for optional Excel COM verification
    eprintln!("[GearSpreadsheet XLSX Fidelity] Saved verified package: {}", out_path.display());
}

#[test]
fn p0_prefixed_and_self_closing_styles_xml_and_invalid_id_rejection() {
    use gear_spreadsheet::styles::{StyleRegistry, patch_styles_xml_streaming};
    use std::io::Cursor;

    // 1. Prefixed namespace `x:` with self-closing `<x:numFmts/>` and missing `<x:borders>`
    let prefixed_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<x:styleSheet xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <x:numFmts/>
  <x:fonts count="1"><x:font><x:sz val="11"/><x:name val="Calibri"/></x:font></x:fonts>
  <x:fills count="2"><x:fill><x:patternFill patternType="none"/></x:fill><x:fill><x:patternFill patternType="gray125"/></x:fill></x:fills>
  <x:cellXfs count="1"><x:xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/></x:cellXfs>
  <x:extLst><x:ext uri="{TEST}"/></x:extLst>
</x:styleSheet>"#;

    let mut reg = StyleRegistry::parse_from_reader(Cursor::new(prefixed_xml.as_bytes())).unwrap();
    let nf = reg.intern_num_fmt("#,##0 \"₫\"");
    let f_id = reg.intern_font(FontSpec {
        name: Some("Arial".into()),
        size_pt: Some(12.0),
        bold: true,
        ..FontSpec::default()
    });
    let b_id = reg.intern_border(BorderSpec {
        bottom: Some(BorderSideSpec {
            style: "double".into(),
            color: Some(ColorRef::Rgb(0xFF000000)),
        }),
        ..BorderSpec::default()
    });
    let xf_id = reg.intern_cell_xf(CellXf {
        num_fmt_id: nf,
        font_id: f_id,
        fill_id: 0,
        border_id: b_id,
        apply_number_format: true,
        apply_font: true,
        apply_border: true,
        ..CellXf::default()
    });

    let mut out = Vec::new();
    patch_styles_xml_streaming(Cursor::new(prefixed_xml.as_bytes()), &mut out, &reg)
        .expect("prefixed styles.xml patch must succeed");
    let patched = String::from_utf8(out).unwrap();
    assert!(patched.contains("<x:numFmts count=\"1\"><x:numFmt"));
    assert!(patched.contains("<x:borders count=\"2\">"));
    assert!(patched.contains("<x:cellXfs count=\"2\">"));
    assert!(patched.contains("<x:extLst><x:ext uri=\"{TEST}\"/></x:extLst>"));
    // Verify schema order: borders inserted BEFORE cellXfs!
    assert!(
        patched.find("<x:borders").unwrap() < patched.find("<x:cellXfs").unwrap(),
        "borders must be inserted before cellXfs per ECMA-376 §18.8.39"
    );

    // Reparse patched prefixed styles.xml and verify full semantic fidelity
    let reparsed = StyleRegistry::parse_from_reader(Cursor::new(patched.as_bytes())).unwrap();
    assert_eq!(reparsed.cell_xfs.len(), 2);
    assert_eq!(reparsed.font_for_xf(xf_id).unwrap().name.as_deref(), Some("Arial"));
    assert_eq!(reparsed.num_fmt_code_for_xf(xf_id), Some("#,##0 \"₫\""));

    // 2. Undefined style ID MUST be rejected explicitly (never silently written!)
    assert!(
        reparsed.validate_all_style_ids([999]).is_err(),
        "Undefined style index 999 must fail validation"
    );
    // 3. Malformed styles.xml without <styleSheet> root MUST return Err!
    let mut bad_out = Vec::new();
    assert!(
        patch_styles_xml_streaming(Cursor::new(b"<notStyleSheet/>"), &mut bad_out, &reg).is_err(),
        "Missing <styleSheet> root must fail explicitly"
    );
}

#[test]
fn p0_non_overlapping_col_range_split_hide_unhide_and_self_closing_row() {
    use gear_spreadsheet::changeset::WorksheetChangeSet;
    use gear_spreadsheet::patch::patch_worksheet_xml_streaming;
    use std::io::Cursor;

    let src_sheet = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <cols>
    <col min="1" max="5" width="14.50" customWidth="1" style="1"/>
  </cols>
  <sheetData>
    <row r="1"><c r="A1"><v>10</v></c></row>
    <row r="7" ht="18.00" customHeight="1"/>
  </sheetData>
</worksheet>"#;

    let mut cs = WorksheetChangeSet::new();
    // Hide col 3 (0-based col 2) WITHOUT specifying width: MUST split 1..5 into 1..2, 3..3(hidden, width=14.50), 4..5!
    cs.set_col_layout_versioned(1, 2, ColLayoutPatch { width_chars: None, hidden: Some(true) });
    // Multiple layout edits on row 7 (0-based row 6) before Save: set height then hide -> BOTH preserved!
    cs.set_row_layout_versioned(2, 6, RowLayoutPatch { height_pt: Some(28.0), hidden: None });
    cs.set_row_layout_versioned(3, 6, RowLayoutPatch { height_pt: None, hidden: Some(true) });
    // Also insert a cell into self-closing `<row r="7"/>`!
    cs.set_cell_versioned(
        4,
        CellPatch {
            row: 6,
            col: 1,
            value: CellPatchValue::InlineString("ExpandedRow7".into()),
            style_override: None,
        },
    );

    let mut out = Vec::new();
    patch_worksheet_xml_streaming(Cursor::new(src_sheet.as_bytes()), &mut out, &cs).unwrap();
    let patched = String::from_utf8(out).unwrap();

    // Verify strictly non-overlapping <col> ranges & preserved width 14.50 on hidden col 3!
    assert!(patched.contains("<col min=\"1\" max=\"2\" width=\"14.50\" customWidth=\"1\" style=\"1\"/>"), "left split missing: {patched}");
    assert!(patched.contains("<col min=\"3\" max=\"3\" width=\"14.50\" customWidth=\"1\" hidden=\"1\" style=\"1\"/>"), "hidden middle col lost width/style: {patched}");
    assert!(patched.contains("<col min=\"4\" max=\"5\" width=\"14.50\" customWidth=\"1\" style=\"1\"/>"), "right split missing: {patched}");

    // Verify self-closing <row r="7"/> was expanded with BOTH ht="28.00", hidden="1", and cell B7!
    assert!(patched.contains("ht=\"28.00\" customHeight=\"1\""), "row 7 height lost: {patched}");
    assert!(patched.contains("hidden=\"1\""), "row 7 hidden lost: {patched}");
    assert!(patched.contains("ExpandedRow7"), "row 7 cell missing: {patched}");
    assert!(patched.contains("</row>"), "row 7 not properly closed: {patched}");

    // Now UNHIDE col 3 and verify width 14.50 is STILL preserved!
    let mut cs2 = WorksheetChangeSet::new();
    cs2.set_col_layout_versioned(1, 2, ColLayoutPatch { width_chars: None, hidden: Some(false) });
    let mut out2 = Vec::new();
    patch_worksheet_xml_streaming(Cursor::new(patched.as_bytes()), &mut out2, &cs2).unwrap();
    let patched2 = String::from_utf8(out2).unwrap();
    assert!(
        patched2.contains("<col min=\"3\" max=\"3\" width=\"14.50\" customWidth=\"1\" style=\"1\"/>"),
        "unhidden col 3 must keep width=14.50 and drop hidden=1: {patched2}"
    );
}

#[test]
fn p0_mid_save_style_snapshot_revision_and_save_edit_save_reopen() {
    let src = build_synthetic_two_sheet_xlsx();
    let out_path = src.with_file_name(format!("saved_mid_rev_{}.xlsx", std::process::id()));
    let wb = GearWorkbook::open(&src, 64 * 1024 * 1024).unwrap();
    wb.activate_sheet(0).unwrap();

    // Edit 1 before Save 1
    let xf1 = wb.with_styles_mut(|reg| {
        let f = reg.intern_font(FontSpec { bold: true, ..FontSpec::default() });
        reg.intern_cell_xf(CellXf { font_id: f, apply_font: true, ..CellXf::default() })
    });
    wb.apply_cell_patch(0, CellPatch { row: 0, col: 0, value: CellPatchValue::InlineString("S1".into()), style_override: Some(xf1) }).unwrap();

    // During Save 1, concurrently intern a SECOND style (xf2) and edit cell A2!
    let mut xf2_holder = 0u32;
    let stats1 = wb
        .save_lossless_with_hook(&out_path, SaveMode::SaveAsRebind, || {
            xf2_holder = wb.with_styles_mut(|reg| {
                let fill = reg.intern_fill(FillSpec {
                    pattern_type: Some("solid".into()),
                    fg_color: Some(ColorRef::Rgb(0xFF00FF00)),
                    bg_color: None,
                });
                reg.intern_cell_xf(CellXf { fill_id: fill, apply_fill: true, ..CellXf::default() })
            });
            wb.apply_cell_patch(
                0,
                CellPatch {
                    row: 1,
                    col: 0,
                    value: CellPatchValue::InlineString("MidSave".into()),
                    style_override: Some(xf2_holder),
                },
            )
            .unwrap();
        })
        .expect("save 1");

    // CRITICAL: style xf2 arrived DURING Save 1 -> styles_dirty MUST STILL BE TRUE!
    assert!(wb.styles_dirty(), "Mid-save style xf2 must NOT be marked saved!");
    assert!(stats1.still_dirty_after_save, "Workbook must stay dirty after mid-save edit!");

    // Save 2 commits xf2 + A2
    let stats2 = wb.save_lossless_with_mode(&out_path, SaveMode::InPlace).expect("save 2");
    assert!(!wb.styles_dirty(), "styles_dirty must clear after Save 2");
    assert!(!stats2.still_dirty_after_save);

    // Reopen and verify BOTH S1 (xf1) and MidSave (xf2) survived!
    let wb2 = GearWorkbook::open(&out_path, 64 * 1024 * 1024).unwrap();
    wb2.activate_sheet(0).unwrap();
    assert_eq!(wb2.get_cell(0, 0, 0).unwrap().style_idx, xf1);
    assert_eq!(wb2.get_cell(0, 1, 0).unwrap().style_idx, xf2_holder);
    assert_eq!(
        wb2.styles().fill_for_xf(xf2_holder).unwrap().fg_color,
        Some(ColorRef::Rgb(0xFF00FF00))
    );
    let _ = std::fs::remove_file(&out_path);
}

#[test]
fn p0_undo_redo_with_styles_save_reopen() {
    let src = build_synthetic_two_sheet_xlsx();
    let out_path = src.with_file_name(format!("saved_undo_redo_{}.xlsx", std::process::id()));
    let wb = GearWorkbook::open(&src, 64 * 1024 * 1024).unwrap();
    wb.activate_sheet(0).unwrap();

    let xf_red = wb.with_styles_mut(|reg| {
        let fill = reg.intern_fill(FillSpec {
            pattern_type: Some("solid".into()),
            fg_color: Some(ColorRef::Rgb(0xFFEF4444)),
            bg_color: None,
        });
        reg.intern_cell_xf(CellXf { fill_id: fill, apply_fill: true, ..CellXf::default() })
    });
    wb.apply_cell_patch(
        0,
        CellPatch {
            row: 0,
            col: 0,
            value: CellPatchValue::InlineString("EditedRed".into()),
            style_override: Some(xf_red),
        },
    )
    .unwrap();
    wb.save_lossless_with_mode(&out_path, SaveMode::SaveAsRebind).unwrap();

    // Undo -> Save -> Reopen must restore original A1 ("Old" with style 0)
    assert!(wb.undo().unwrap());
    wb.save_lossless_with_mode(&out_path, SaveMode::InPlace).unwrap();
    let wb_after_undo = GearWorkbook::open(&out_path, 64 * 1024 * 1024).unwrap();
    wb_after_undo.activate_sheet(0).unwrap();
    assert_eq!(wb_after_undo.get_cell(0, 0, 0).unwrap().typed.display_text(), "Header");
    assert_eq!(wb_after_undo.get_cell(0, 0, 0).unwrap().style_idx, 0);

    // Redo -> Save -> Reopen must restore "EditedRed" with xf_red!
    assert!(wb.redo().unwrap());
    wb.save_lossless_with_mode(&out_path, SaveMode::InPlace).unwrap();
    let wb_after_redo = GearWorkbook::open(&out_path, 64 * 1024 * 1024).unwrap();
    wb_after_redo.activate_sheet(0).unwrap();
    assert_eq!(wb_after_redo.get_cell(0, 0, 0).unwrap().typed.display_text(), "EditedRed");
    assert_eq!(wb_after_redo.get_cell(0, 0, 0).unwrap().style_idx, xf_red);
    let _ = std::fs::remove_file(&out_path);
}
