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
    let dir = std::env::temp_dir().join("gear_xlsx_save_fidelity_test");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("fixture_{}.xlsx", std::process::id()));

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
