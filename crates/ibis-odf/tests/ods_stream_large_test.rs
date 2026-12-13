// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice contributors.
//! Verifies streaming zero-DOM ODS -> XLSX conversion and lazy GearWorkbook Sheet 3 loading.

use std::path::Path;
use std::time::Instant;

#[test]
fn verify_streaming_ods_loads_all_sheets_including_large_sheet_3_without_oom() {
    let user_ods = Path::new(
        r"C:\Users\Admin\.gemini\antigravity\brain\509e0595-1118-438c-a2da-e78aa13d3928\.user_uploaded\media_1797137468942_c888c4cb.ods",
    );
    if !user_ods.exists() {
        return;
    }

    assert!(ibis_odf::is_large_ods_file(user_ods, 4 * 1024 * 1024));
    let out_xlsx = std::env::temp_dir().join(format!(
        "gearoffice_verify_ods_{}.xlsx",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&out_xlsx);

    let t0 = Instant::now();
    let sheets = ibis_odf::stream_ods_file_to_xlsx(user_ods, &out_xlsx).expect("stream ods->xlsx");
    let conv_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let out_size = std::fs::metadata(&out_xlsx).unwrap().len();
    assert_eq!(sheets, 3);

    // Open with independent GearWorkbook and activate Sheet 1, Sheet 2, AND Sheet 3!
    let t_open = Instant::now();
    let wb = ibis_formats::LazyWorkbookStore::open(&out_xlsx, 128 * 1024 * 1024)
        .expect("GearWorkbook open");
    let open_ms = t_open.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(wb.sheet_count(), 3);

    let m0 = wb.activate_sheet(0).expect("activate sheet 1");
    let m1 = wb.activate_sheet(1).expect("activate sheet 2");
    let m2 = wb.activate_sheet(2).expect("activate sheet 3");

    println!(
        "ODS_STREAM_VERIFY | conv={conv_ms:.1}ms | out_xlsx={:.2}MiB | open={open_ms:.2}ms | S1={}rows({})={:.1}ms | S2={}rows({})={:.1}ms | S3={}rows({})={:.1}ms (firstVis={:.2}ms) | peakMem={:.1}MiB",
        out_size as f64 / (1024.0 * 1024.0),
        m0.row_count,
        m0.cell_count,
        m0.fully_loaded_ms,
        m1.row_count,
        m1.cell_count,
        m1.fully_loaded_ms,
        m2.row_count,
        m2.cell_count,
        m2.fully_loaded_ms,
        m2.first_visible_cells_ms,
        wb.memory_peak_bytes() as f64 / (1024.0 * 1024.0),
    );

    assert!(m2.row_count > 40_000, "Sheet 3 must load all 45k+ rows!");
    assert!(m2.cell_count > 400_000, "Sheet 3 must load all 460k+ cells!");

    let _ = wb.close();
    let _ = std::fs::remove_file(&out_xlsx);
}
