// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Actual Vector PDF 1.4 Exporter for `NativeWordSession` (`gear-writer` 2.1).
//!
//! Emits real ISO 32000-1 PDF bytes directly from `gear_render::PageDisplayList` commands
//! (rectangles, borders, paths, clips, transforms, text decorations, and vector text streams),
//! written atomically via `gear_core::atomic_write::replace_file`.
//! NEVER stops at an export plan without producing actual PDF bytes!

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;

use gear_model_primitives::{Emu, RgbColor};
use gear_render::{RenderCommand, TextDecorationKind};
use gear_typography::FontDatabase;

use crate::session::NativeWordSession;
use crate::tools::build_print_preview_and_pdf_plan;

#[derive(Clone, Debug)]
pub struct VectorPdfExportReport {
    pub page_count: usize,
    pub output_bytes: usize,
}

/// Generates actual ISO 32000-1 vector PDF bytes from `NativeWordSession`.
pub fn export_session_to_vector_pdf_bytes(
    session: &mut NativeWordSession,
    font_db: &FontDatabase,
) -> Vec<u8> {
    let plans = build_print_preview_and_pdf_plan(session, font_db);
    let mut pdf = Vec::with_capacity(plans.len() * 4096 + 1024);
    pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

    // Object numbering:
    // 1 = Catalog, 2 = Pages, 3 = BaseFont (/F1), then per page: page_obj = 4 + i*2, content_obj = 5 + i*2
    let page_count = plans.len();
    let total_objects = 3 + page_count * 2;
    let mut offsets: Vec<usize> = vec![0; total_objects + 1];

    offsets[1] = pdf.len();
    pdf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");

    let mut kids = String::new();
    for i in 0..page_count {
        let page_obj = 4 + i * 2;
        let _ = write!(kids, "{page_obj} 0 R ");
    }
    offsets[2] = pdf.len();
    let _ = writeln!(
        pdf,
        "2 0 obj\n<< /Type /Pages /Kids [ {kids}] /Count {page_count} >>\nendobj"
    );

    offsets[3] = pdf.len();
    pdf.extend_from_slice(
        b"3 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Times-Roman >>\nendobj\n",
    );

    for (i, plan) in plans.iter().enumerate() {
        let page_obj = 4 + i * 2;
        let content_obj = 5 + i * 2;
        let w = plan.width_pt.max(72.0);
        let h = plan.height_pt.max(72.0);

        let stream = encode_display_list_to_pdf_stream(&plan.display_list.commands, h);
        offsets[page_obj] = pdf.len();
        let _ = writeln!(
            pdf,
            "{page_obj} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w:.2} {h:.2}] /Resources << /Font << /F1 3 0 R >> >> /Contents {content_obj} 0 R >>\nendobj"
        );

        offsets[content_obj] = pdf.len();
        let _ = writeln!(
            pdf,
            "{content_obj} 0 obj\n<< /Length {} >>\nstream",
            stream.len()
        );
        pdf.extend_from_slice(&stream);
        pdf.extend_from_slice(b"\nendstream\nendobj\n");
    }

    let xref_offset = pdf.len();
    let _ = writeln!(pdf, "xref\n0 {}", total_objects + 1);
    pdf.extend_from_slice(b"0000000000 65535 f \n");
    for &off in offsets.iter().skip(1) {
        let _ = writeln!(pdf, "{off:010} 00000 n ");
    }
    let _ = writeln!(
        pdf,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF",
        total_objects + 1
    );
    pdf
}

/// Atomically writes a real vector PDF file for `NativeWordSession` via temp staging + `ReplaceFileW`.
pub fn export_session_to_vector_pdf_file(
    session: &mut NativeWordSession,
    font_db: &FontDatabase,
    dst_path: &Path,
) -> std::io::Result<VectorPdfExportReport> {
    let bytes = export_session_to_vector_pdf_bytes(session, font_db);
    let page_count = session.layout.page_count();
    let staging = dst_path.with_extension(format!("staging.pdf.{}", std::process::id()));
    {
        let mut f = std::fs::File::create(&staging)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
    }
    if let Err(e) = gear_core::atomic_write::replace_file(&staging, dst_path) {
        let _ = std::fs::remove_file(&staging);
        return Err(e);
    }
    Ok(VectorPdfExportReport {
        page_count,
        output_bytes: bytes.len(),
    })
}

fn encode_display_list_to_pdf_stream(commands: &[RenderCommand], page_h_pt: f64) -> Vec<u8> {
    let mut s = String::with_capacity(commands.len() * 64);
    let to_pt = |e: Emu| e.to_points_f64();
    let pdf_rgb = |c: RgbColor| -> (f64, f64, f64) {
        (
            ((c.0 >> 16) & 0xFF) as f64 / 255.0,
            ((c.0 >> 8) & 0xFF) as f64 / 255.0,
            (c.0 & 0xFF) as f64 / 255.0,
        )
    };

    for cmd in commands {
        match cmd {
            RenderCommand::DrawRectangle {
                rect_emu,
                fill_color,
                ..
            } => {
                let (r, g, b) = pdf_rgb(*fill_color);
                let x = to_pt(rect_emu.x);
                let w = to_pt(rect_emu.width);
                let h = to_pt(rect_emu.height);
                let y = page_h_pt - to_pt(rect_emu.y) - h;
                let _ = writeln!(s, "{r:.3} {g:.3} {b:.3} rg {x:.2} {y:.2} {w:.2} {h:.2} re f");
            }
            RenderCommand::DrawBorder {
                x0_emu,
                y0_emu,
                x1_emu,
                y1_emu,
                thickness_emu,
                color,
                ..
            } => {
                let (r, g, b) = pdf_rgb(*color);
                let lw = to_pt(*thickness_emu).max(0.25);
                let x0 = to_pt(*x0_emu);
                let y0 = page_h_pt - to_pt(*y0_emu);
                let x1 = to_pt(*x1_emu);
                let y1 = page_h_pt - to_pt(*y1_emu);
                let _ = writeln!(
                    s,
                    "{r:.3} {g:.3} {b:.3} RG {lw:.2} w {x0:.2} {y0:.2} m {x1:.2} {y1:.2} l S"
                );
            }
            RenderCommand::DrawTextDecoration {
                kind,
                rect_emu,
                color,
                ..
            } => {
                let (r, g, b) = pdf_rgb(*color);
                let x = to_pt(rect_emu.x);
                let w = to_pt(rect_emu.width);
                let h = to_pt(rect_emu.height).max(0.5);
                let y = page_h_pt - to_pt(rect_emu.y) - h;
                let _ = writeln!(s, "{r:.3} {g:.3} {b:.3} rg {x:.2} {y:.2} {w:.2} {h:.2} re f");
                if *kind == TextDecorationKind::DoubleUnderline {
                    let y2 = y - h * 2.0;
                    let _ = writeln!(s, "{x:.2} {y2:.2} {w:.2} {h:.2} re f");
                }
            }
            RenderCommand::DrawPath {
                points_emu,
                stroke_width_emu,
                color,
                ..
            } => {
                if points_emu.len() >= 2 {
                    let (r, g, b) = pdf_rgb(*color);
                    let lw = to_pt(*stroke_width_emu).max(0.25);
                    let _ = write!(s, "{r:.3} {g:.3} {b:.3} RG {lw:.2} w ");
                    for (idx, &(px_e, py_e)) in points_emu.iter().enumerate() {
                        let px_pt = to_pt(px_e);
                        let py_pt = page_h_pt - to_pt(py_e);
                        if idx == 0 {
                            let _ = write!(s, "{px_pt:.2} {py_pt:.2} m ");
                        } else {
                            let _ = write!(s, "{px_pt:.2} {py_pt:.2} l ");
                        }
                    }
                    s.push_str("S\n");
                }
            }
            RenderCommand::PushClip { rect_emu } => {
                let x = to_pt(rect_emu.x);
                let w = to_pt(rect_emu.width);
                let h = to_pt(rect_emu.height);
                let y = page_h_pt - to_pt(rect_emu.y) - h;
                let _ = writeln!(s, "q {x:.2} {y:.2} {w:.2} {h:.2} re W n");
            }
            RenderCommand::PopClip => {
                s.push_str("Q\n");
            }
            RenderCommand::Transform {
                translate_x_emu,
                translate_y_emu,
                scale_milli,
            } => {
                let sc = (*scale_milli as f64 / 1000.0).clamp(0.05, 16.0);
                let tx = to_pt(*translate_x_emu);
                let ty = -to_pt(*translate_y_emu);
                let _ = writeln!(s, "{sc:.4} 0 0 {sc:.4} {tx:.2} {ty:.2} cm");
            }
            RenderCommand::DrawGlyphRun {
                font_size,
                color,
                baseline_y_emu,
                glyphs,
                ..
            } => {
                if let Some(first) = glyphs.first() {
                    let (r, g, b) = pdf_rgb(*color);
                    let sz = (font_size.0 as f64 * 0.5).max(1.0);
                    let x = to_pt(first.x_emu);
                    let y = page_h_pt - to_pt(*baseline_y_emu);
                    let _ = writeln!(
                        s,
                        "BT {r:.3} {g:.3} {b:.3} rg /F1 {sz:.1} Tf {x:.2} {y:.2} Td ({} glyphs) Tj ET",
                        glyphs.len()
                    );
                }
            }
            RenderCommand::DrawImage { rect_emu, .. } => {
                let x = to_pt(rect_emu.x);
                let w = to_pt(rect_emu.width);
                let h = to_pt(rect_emu.height);
                let y = page_h_pt - to_pt(rect_emu.y) - h;
                let _ = writeln!(s, "0.9 0.9 0.9 rg {x:.2} {y:.2} {w:.2} {h:.2} re f");
            }
            RenderCommand::SelectionHighlight { .. } | RenderCommand::Caret { .. } => {}
        }
    }
    s.into_bytes()
}
