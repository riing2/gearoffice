// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice.
//! Native PDF Content Stream Editing Engine:
//! - Parses page content streams and nested Form XObjects with full PDF graphics/text state
//!   tracking (`q`/`Q`, `cm`, `BT`/`ET`, `Tf`, `Tm`, `Td`/`TD`/`T*`, `TL`, `Tc`, `Tw`, `Tz`,
//!   `Tr`, `Ts`, `rg`/`g`/`k`/`sc`/`scn`, `gs` ExtGState opacity, and exact `Tj`/`TJ`/`'`/`"`
//!   horizontal `Tm` advancement).
//! - Handles inherited `/Resources` up the `/Pages` tree and page `/Rotate` (0/90/180/270).
//! - Performs surgical in-place text replacement (character, word, substring, line, multi-op,
//!   table cell, rotated text, Form XObject with copy-on-write isolation) with ZERO white-box
//!   cover-ups and ZERO ghost/duplicate old text.
//! - Supports image move/resize/rotate/delete, new image XObject embedding, and vector shape
//!   insertion while preserving untouched content and respecting digital signatures & permissions.

use std::collections::{HashMap, HashSet};

use ibis_pdf::container::{PdfContainer, SaveMode};
use ibis_pdf::cos::{CosDict, CosObj, CosString, Lexer, ObjectId, StreamData, Token, write_cos};
use ibis_pdf::scene::{PageInfo, PdfRect, collect_pages};
use ibis_pdf::signature::inspect_signatures;
use ibis_pdf::{Error, Result};
use miniz_oxide::deflate::compress_to_vec_zlib;

use crate::engine::{
    AddedImageObject, AddedShapeObject, EditableTextBlock, FloatingStamp, PageEditLayer,
    PageStreamInfo, PdfEditDiagnostics, PdfEditSession, PdfEditWarning, PdfProtectionStatus,
    PdfShapeKind, PdfTextAlign, StreamAnnotationInfo, StreamImageDo, StreamTextSpan,
    rects_overlap_significantly,
};
use crate::font_fidelity::{
    DecodedGlyph, EncodedPdfString, FontEmbedCache, PdfFontInfo, parse_base_font_name,
};

/// Policy governing how digital signatures and document permissions are handled on Save (spec §12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdfSavePolicy {
    /// Default safe save: refuses to overwrite or strip digital signatures or restricted PDFs.
    Strict,
    /// Explicitly requested "Save Unsigned Copy": strips signatures to produce an editable copy
    /// without altering the original signed file bytes.
    SaveUnsignedCopy,
    /// In-memory live preview rendering only (never written to disk without user confirmation).
    LivePreviewOnly,
}

/// Result of applying a [`PdfEditSession`] to PDF bytes.
#[derive(Clone, Debug)]
pub struct PdfApplyResult {
    pub bytes: Vec<u8>,
    pub diagnostics: PdfEditDiagnostics,
}

/// Inspect digital signatures, DocMDP certification, and encryption modification permissions.
pub fn inspect_protection(container: &mut PdfContainer) -> Result<PdfProtectionStatus> {
    let sigs = inspect_signatures(container).unwrap_or_default();
    let doc_mdp_level = container.doc_mdp_permission().unwrap_or(None);
    let sig_flags = container.sig_flags().unwrap_or(0);
    let is_encrypted = container.is_encrypted();
    let allows_modification = container.allows_content_modification();
    let signer_names: Vec<String> = sigs
        .iter()
        .filter_map(|s| s.signer_name.clone())
        .collect();
    let is_signed = !sigs.is_empty() || (sig_flags & 1) != 0;

    Ok(PdfProtectionStatus {
        is_signed,
        signature_count: sigs.len(),
        signer_names,
        doc_mdp_level,
        sig_flags,
        is_encrypted,
        allows_modification,
    })
}

/// Extract exact PDF content-stream metadata (fonts, colors, matrices, spacing, `Tr == 3` OCR
/// flags, image `Do` placements) for `page_index` directly from raw PDF bytes.
pub fn extract_page_stream_info_from_bytes(
    pdf_bytes: &[u8],
    page_index: usize,
) -> Result<PageStreamInfo> {
    let mut container = PdfContainer::from_bytes(pdf_bytes.to_vec())?;
    let pages = collect_pages(&mut container)?;
    let page_info = pages
        .get(page_index)
        .cloned()
        .ok_or_else(|| Error::new(format!("page {page_index} out of range")))?;
    extract_page_stream_info(&mut container, &page_info)
}

/// Extract exact content-stream text spans and image placements for `page_info`.
pub fn extract_page_stream_info(
    container: &mut PdfContainer,
    page_info: &PageInfo,
) -> Result<PageStreamInfo> {
    let page_obj = container.resolve(page_info.object_id)?;
    let Some(page_dict) = page_obj.as_dict().cloned() else {
        return Ok(PageStreamInfo::default());
    };
    let resources = resolve_inherited_resources(container, &page_dict)?;
    let stream_bytes = read_page_content_bytes(container, &page_dict)?;
    let mut info = PageStreamInfo::default();
    let mut visited_xobjs = HashSet::new();
    inspect_stream_recursive(
        container,
        page_info,
        &resources,
        &stream_bytes,
        [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        None,
        &mut visited_xobjs,
        &mut info,
    )?;
    extract_page_annotations(container, page_info, &page_dict, &mut info.annotations);
    Ok(info)
}

/// Extract page `/Annots` entries with exact structural classification (`/Subtype /Stamp`,
/// digital signature widgets `/FT /Sig`, and other annotations) in page render coordinates (§6).
fn extract_page_annotations(
    container: &mut PdfContainer,
    page_info: &PageInfo,
    page_dict: &CosDict,
    out: &mut Vec<StreamAnnotationInfo>,
) {
    let Some(annots_obj) = page_dict.get(b"Annots").cloned() else {
        return;
    };
    let Ok(CosObj::Array(annots)) = container.deref(&annots_obj) else {
        return;
    };
    for (idx, item) in annots.iter().enumerate() {
        let obj_id = item.as_ref();
        let Ok(CosObj::Dict(dict)) = container.deref(item) else {
            continue;
        };
        let subtype = dict
            .get_name(b"Subtype")
            .map(|n| String::from_utf8_lossy(n).into_owned())
            .unwrap_or_default();
        if subtype.is_empty() {
            continue;
        }
        let is_signature_field = dict.get_name(b"FT") == Some(b"Sig")
            || (subtype.eq_ignore_ascii_case("Widget")
                && dict.get(b"V").is_some_and(|v| {
                    container
                        .deref(v)
                        .ok()
                        .and_then(|o| o.as_dict().and_then(|d| d.get_name(b"Type")).map(|t| t == b"Sig"))
                        .unwrap_or(false)
                }));
        let Some(rect_arr) = dict.get_array(b"Rect") else {
            continue;
        };
        if rect_arr.len() < 4 {
            continue;
        }
        let rx0 = rect_arr[0].as_f64().unwrap_or(0.0) as f32;
        let ry0 = rect_arr[1].as_f64().unwrap_or(0.0) as f32;
        let rx1 = rect_arr[2].as_f64().unwrap_or(0.0) as f32;
        let ry1 = rect_arr[3].as_f64().unwrap_or(0.0) as f32;
        let corners = [(rx0, ry0), (rx1, ry0), (rx0, ry1), (rx1, ry1)];
        let mut x0 = f32::INFINITY;
        let mut y0 = f32::INFINITY;
        let mut x1 = f32::NEG_INFINITY;
        let mut y1 = f32::NEG_INFINITY;
        for (ux, uy) in corners {
            let (px, py) = page_info.user_to_page_point(ux, uy);
            x0 = x0.min(px);
            y0 = y0.min(py);
            x1 = x1.max(px);
            y1 = y1.max(py);
        }
        let stamp_name = dict
            .get_name(b"Name")
            .map(|n| String::from_utf8_lossy(n).into_owned());
        let contents = dict.get(b"Contents").and_then(|c| match c {
            CosObj::Str(s) => Some(String::from_utf8_lossy(s.as_bytes()).into_owned()),
            _ => None,
        });
        out.push(StreamAnnotationInfo {
            annot_index: idx,
            object_id: obj_id,
            subtype,
            is_signature_field,
            page_bounds: PdfRect { x0, y0, x1, y1 },
            stamp_name,
            contents,
        });
    }
}

/// Apply all edits in `session` to `original_bytes` using [`PdfSavePolicy::Strict`].
/// Refuses to silently strip digital signatures or bypass document modification locks.
pub fn apply_session_to_pdf_bytes(
    original_bytes: &[u8],
    session: &PdfEditSession,
) -> Result<Vec<u8>> {
    apply_session_to_pdf_bytes_with_policy(original_bytes, session, PdfSavePolicy::Strict)
        .map(|r| r.bytes)
}

/// Apply all edits in `session` to `original_bytes` under `policy`, returning both the
/// validated PDF bytes and structured [`PdfEditDiagnostics`].
pub fn apply_session_to_pdf_bytes_with_policy(
    original_bytes: &[u8],
    session: &PdfEditSession,
    policy: PdfSavePolicy,
) -> Result<PdfApplyResult> {
    let mut diagnostics = PdfEditDiagnostics::default();
    if !session.has_modifications() {
        return Ok(PdfApplyResult {
            bytes: original_bytes.to_vec(),
            diagnostics,
        });
    }

    let mut container = PdfContainer::from_bytes(original_bytes.to_vec())?;
    let protection = inspect_protection(&mut container)?;

    if protection.is_signed || protection.doc_mdp_level.is_some() {
        diagnostics
            .warnings
            .push(PdfEditWarning::SignedDocumentRequiresCopy {
                signature_count: protection.signature_count.max(1),
            });
        if policy == PdfSavePolicy::Strict {
            return Err(Error::new(
                "Tài liệu PDF có chữ ký số hoặc chứng thực bảo vệ. Không thể ghi đè trực tiếp; hãy chọn 'Lưu bản sao không chữ ký' để giữ nguyên tài liệu gốc.",
            ));
        }
    }

    if protection.is_encrypted && !protection.allows_modification && policy == PdfSavePolicy::Strict {
        return Err(Error::new(
            "Tài liệu PDF bị khóa quyền chỉnh sửa (/Encrypt /P). Không được phép vượt qua cơ chế bảo vệ tài liệu.",
        ));
    }

    let pages = collect_pages(&mut container)?;
    let mut font_cache = FontEmbedCache::new();
    let mut extgstate_cache = ExtGStateCache::new();
    let mut page_numbers: Vec<usize> = session.pages.keys().copied().collect();
    page_numbers.sort_unstable();

    let mut any_changed = false;

    for page_idx in page_numbers {
        let Some(layer) = session.pages.get(&page_idx) else {
            continue;
        };
        let Some(page_info) = pages.get(page_idx).cloned() else {
            continue;
        };
        if !layer_has_modifications(layer) {
            continue;
        }
        let changed = apply_page_layer_edits(
            &mut container,
            &page_info,
            &pages,
            layer,
            &mut font_cache,
            &mut extgstate_cache,
            &mut diagnostics,
        )?;
        any_changed |= changed;
    }

    if !any_changed {
        return Ok(PdfApplyResult {
            bytes: original_bytes.to_vec(),
            diagnostics,
        });
    }

    // Materialize all newly embedded Unicode Type0 fonts into the container.
    font_cache.finalize(&mut container)?;

    // Only strip digital signatures when the caller explicitly requested SaveUnsignedCopy
    // or LivePreviewOnly (never in Strict mode!).
    if protection.is_signed && matches!(policy, PdfSavePolicy::SaveUnsignedCopy | PdfSavePolicy::LivePreviewOnly) {
        strip_digital_signatures(&mut container, &pages)?;
    }

    let bytes = container.save(SaveMode::FullRewrite)?;
    // Validate the resulting PDF structure before returning!
    validate_saved_pdf(&bytes)?;

    Ok(PdfApplyResult { bytes, diagnostics })
}

fn validate_saved_pdf(bytes: &[u8]) -> Result<()> {
    let mut check = PdfContainer::from_bytes(bytes.to_vec())?;
    let pages = collect_pages(&mut check)?;
    if pages.is_empty() {
        return Err(Error::new("validation failed: rewritten PDF contains zero pages"));
    }
    Ok(())
}

fn layer_has_modifications(layer: &PageEditLayer) -> bool {
    layer.text_blocks.iter().any(EditableTextBlock::is_modified)
        || layer.stamps.iter().any(FloatingStamp::is_modified)
        || layer.added_images.iter().any(|i| !i.deleted)
        || layer.added_shapes.iter().any(|s| !s.deleted)
}

// ---------------------------------------------------------------------------
// Content Stream Lexer & Serializer (with Inline Image BI..ID..EI support)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum ContentOp {
    /// Standard PDF operator with its preceding operands.
    Op {
        operands: Vec<CosObj>,
        operator: Vec<u8>,
    },
    /// Raw opaque inline image (`BI ... ID <bytes> EI`) preserved verbatim.
    InlineImage(Vec<u8>),
}

fn parse_content_ops(bytes: &[u8]) -> Result<Vec<ContentOp>> {
    let mut ops = Vec::new();
    let mut operands = Vec::new();
    let mut lex = Lexer::new(bytes, 0);

    loop {
        let token = lex.next_token()?;
        match token {
            Token::End => break,
            Token::Obj(obj) => operands.push(obj),
            Token::Keyword(kw) => {
                if kw == b"BI" {
                    // Capture raw inline image through `EI` so binary image payloads stay intact.
                    let raw = capture_inline_image(bytes, lex.position());
                    lex = Lexer::new(bytes, raw.1);
                    operands.clear();
                    ops.push(ContentOp::InlineImage(raw.0));
                } else {
                    ops.push(ContentOp::Op {
                        operands: std::mem::take(&mut operands),
                        operator: kw,
                    });
                }
            }
        }
    }
    Ok(ops)
}

fn capture_inline_image(bytes: &[u8], start_after_bi: usize) -> (Vec<u8>, usize) {
    // Find `ID` followed by single whitespace, then scan for `EI` bounded by whitespace/EOF.
    let mut pos = start_after_bi;
    let n = bytes.len();
    let mut found_id = false;
    while pos + 2 <= n {
        if !found_id && &bytes[pos..pos + 2] == b"ID" {
            let prev_ok = pos == 0 || bytes[pos - 1].is_ascii_whitespace() || bytes[pos - 1] == b'/' || bytes[pos - 1] == b']';
            let next_ok = pos + 2 < n && bytes[pos + 2].is_ascii_whitespace();
            if prev_ok && next_ok {
                found_id = true;
                pos += 3;
                continue;
            }
        } else if found_id && &bytes[pos..pos + 2] == b"EI" {
            let prev_ok = pos > 0 && bytes[pos - 1].is_ascii_whitespace();
            let next_ok = pos + 2 == n || bytes[pos + 2].is_ascii_whitespace();
            if prev_ok && next_ok {
                let end = pos + 2;
                let mut raw = Vec::with_capacity(end.saturating_sub(start_after_bi) + 3);
                raw.extend_from_slice(b"BI");
                raw.extend_from_slice(&bytes[start_after_bi..end]);
                return (raw, end);
            }
        }
        pos += 1;
    }
    let mut raw = Vec::new();
    raw.extend_from_slice(b"BI");
    raw.extend_from_slice(&bytes[start_after_bi..]);
    (raw, n)
}

fn write_content_ops(ops: &[ContentOp]) -> Vec<u8> {
    let mut out = Vec::with_capacity(ops.len() * 24);
    for op in ops {
        match op {
            ContentOp::InlineImage(raw) => {
                out.extend_from_slice(raw);
                out.push(b'\n');
            }
            ContentOp::Op { operands, operator } => {
                for (i, operand) in operands.iter().enumerate() {
                    if i > 0 {
                        out.push(b' ');
                    }
                    write_cos(operand, &[], &mut out);
                }
                if !operands.is_empty() {
                    out.push(b' ');
                }
                out.extend_from_slice(operator);
                out.push(b'\n');
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// 2D Affine Matrix Helpers (PDF Row-Vector Convention: [a, b, c, d, e, f])
// ---------------------------------------------------------------------------

/// Compose `first` followed by `second` in PDF row-vector convention: `p' = second(first(p))`.
fn concat_row(first: [f64; 6], second: [f64; 6]) -> [f64; 6] {
    let [a1, b1, c1, d1, e1, f1] = first;
    let [a2, b2, c2, d2, e2, f2] = second;
    [
        a1 * a2 + b1 * c2,
        a1 * b2 + b1 * d2,
        c1 * a2 + d1 * c2,
        c1 * b2 + d1 * d2,
        e1 * a2 + f1 * c2 + e2,
        e1 * b2 + f1 * d2 + f2,
    ]
}

fn apply_mat(m: [f64; 6], x: f64, y: f64) -> (f64, f64) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

fn invert_mat(m: [f64; 6]) -> Option<[f64; 6]> {
    let [a, b, c, d, e, f] = m;
    let det = a * d - b * c;
    if det.abs() < 1e-12 {
        return None;
    }
    let inv = 1.0 / det;
    let ia = d * inv;
    let ib = -b * inv;
    let ic = -c * inv;
    let id = a * inv;
    let ie = -(e * ia + f * ic);
    let if_ = -(e * ib + f * id);
    Some([ia, ib, ic, id, ie, if_])
}

// ---------------------------------------------------------------------------
// Full Graphics & Text State Tracker
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct GraphicsState {
    ctm: [f64; 6],
    fill_rgba: [u8; 4],
    stroke_rgba: [u8; 4],
    fill_alpha: f32,
    stroke_alpha: f32,
    font_res: Option<Vec<u8>>,
    font_size: f64,
    char_space: f64,
    word_space: f64,
    h_scale: f64, // 1.0 = 100%
    leading: f64,
    render_mode: i64,
    text_rise: f64,
}

impl Default for GraphicsState {
    fn default() -> Self {
        Self {
            ctm: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            fill_rgba: [0, 0, 0, 255],
            stroke_rgba: [0, 0, 0, 255],
            fill_alpha: 1.0,
            stroke_alpha: 1.0,
            font_res: None,
            font_size: 12.0,
            char_space: 0.0,
            word_space: 0.0,
            h_scale: 1.0,
            leading: 0.0,
            render_mode: 0,
            text_rise: 0.0,
        }
    }
}

#[derive(Clone, Debug)]
struct StreamTracker {
    gs: GraphicsState,
    stack: Vec<GraphicsState>,
    in_text: bool,
    tm: [f64; 6],
    tlm: [f64; 6],
}

impl StreamTracker {
    fn new(initial_ctm: [f64; 6]) -> Self {
        let mut gs = GraphicsState::default();
        gs.ctm = initial_ctm;
        Self {
            gs,
            stack: Vec::new(),
            in_text: false,
            tm: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            tlm: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        }
    }

    fn apply_non_text_show_op(
        &mut self,
        operator: &[u8],
        operands: &[CosObj],
        extgstate_alphas: &HashMap<Vec<u8>, (Option<f32>, Option<f32>)>,
    ) {
        match operator {
            b"q" => self.stack.push(self.gs.clone()),
            b"Q" => {
                if let Some(prev) = self.stack.pop() {
                    self.gs = prev;
                }
            }
            b"cm" => {
                if let Some(m) = operands_to_matrix(operands) {
                    self.gs.ctm = concat_row(m, self.gs.ctm);
                }
            }
            b"BT" => {
                self.in_text = true;
                self.tm = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
                self.tlm = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
            }
            b"ET" => {
                self.in_text = false;
            }
            b"Tf" => {
                if operands.len() >= 2 {
                    if let CosObj::Name(name) = &operands[0] {
                        self.gs.font_res = Some(name.clone());
                    }
                    if let Some(sz) = operands[1].as_f64() {
                        self.gs.font_size = sz;
                    }
                }
            }
            b"Tm" => {
                if let Some(m) = operands_to_matrix(operands) {
                    self.tm = m;
                    self.tlm = m;
                }
            }
            b"Td" => {
                if operands.len() >= 2
                    && let (Some(tx), Some(ty)) = (operands[0].as_f64(), operands[1].as_f64())
                {
                    self.tlm = concat_row([1.0, 0.0, 0.0, 1.0, tx, ty], self.tlm);
                    self.tm = self.tlm;
                }
            }
            b"TD" => {
                if operands.len() >= 2
                    && let (Some(tx), Some(ty)) = (operands[0].as_f64(), operands[1].as_f64())
                {
                    self.gs.leading = -ty;
                    self.tlm = concat_row([1.0, 0.0, 0.0, 1.0, tx, ty], self.tlm);
                    self.tm = self.tlm;
                }
            }
            b"T*" => {
                let ty = -self.gs.leading;
                self.tlm = concat_row([1.0, 0.0, 0.0, 1.0, 0.0, ty], self.tlm);
                self.tm = self.tlm;
            }
            b"TL" => {
                if let Some(tl) = operands.first().and_then(CosObj::as_f64) {
                    self.gs.leading = tl;
                }
            }
            b"Tc" => {
                if let Some(tc) = operands.first().and_then(CosObj::as_f64) {
                    self.gs.char_space = tc;
                }
            }
            b"Tw" => {
                if let Some(tw) = operands.first().and_then(CosObj::as_f64) {
                    self.gs.word_space = tw;
                }
            }
            b"Tz" => {
                if let Some(tz) = operands.first().and_then(CosObj::as_f64) {
                    self.gs.h_scale = (tz / 100.0).clamp(0.05, 10.0);
                }
            }
            b"Tr" => {
                if let Some(tr) = operands.first().and_then(CosObj::as_int) {
                    self.gs.render_mode = tr;
                }
            }
            b"Ts" => {
                if let Some(ts) = operands.first().and_then(CosObj::as_f64) {
                    self.gs.text_rise = ts;
                }
            }
            b"g" => {
                if let Some(g) = operands.first().and_then(CosObj::as_f64) {
                    let v = (g.clamp(0.0, 1.0) * 255.0).round() as u8;
                    self.gs.fill_rgba = [v, v, v, (self.gs.fill_alpha * 255.0).round() as u8];
                }
            }
            b"G" => {
                if let Some(g) = operands.first().and_then(CosObj::as_f64) {
                    let v = (g.clamp(0.0, 1.0) * 255.0).round() as u8;
                    self.gs.stroke_rgba = [v, v, v, (self.gs.stroke_alpha * 255.0).round() as u8];
                }
            }
            b"rg" => {
                if let Some([r, g, b]) = operands_to_rgb(operands) {
                    self.gs.fill_rgba = [r, g, b, (self.gs.fill_alpha * 255.0).round() as u8];
                }
            }
            b"RG" => {
                if let Some([r, g, b]) = operands_to_rgb(operands) {
                    self.gs.stroke_rgba = [r, g, b, (self.gs.stroke_alpha * 255.0).round() as u8];
                }
            }
            b"k" => {
                if let Some([r, g, b]) = operands_to_cmyk_rgb(operands) {
                    self.gs.fill_rgba = [r, g, b, (self.gs.fill_alpha * 255.0).round() as u8];
                }
            }
            b"K" => {
                if let Some([r, g, b]) = operands_to_cmyk_rgb(operands) {
                    self.gs.stroke_rgba = [r, g, b, (self.gs.stroke_alpha * 255.0).round() as u8];
                }
            }
            b"sc" | b"scn" => {
                let nums: Vec<f64> = operands.iter().filter_map(CosObj::as_f64).collect();
                let a = (self.gs.fill_alpha * 255.0).round() as u8;
                match nums.len() {
                    1 => {
                        let v = (nums[0].clamp(0.0, 1.0) * 255.0).round() as u8;
                        self.gs.fill_rgba = [v, v, v, a];
                    }
                    3 => {
                        self.gs.fill_rgba = [
                            (nums[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                            (nums[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                            (nums[2].clamp(0.0, 1.0) * 255.0).round() as u8,
                            a,
                        ];
                    }
                    4 => {
                        let (c, m, y, k) = (
                            nums[0].clamp(0.0, 1.0),
                            nums[1].clamp(0.0, 1.0),
                            nums[2].clamp(0.0, 1.0),
                            nums[3].clamp(0.0, 1.0),
                        );
                        self.gs.fill_rgba = [
                            ((1.0 - c) * (1.0 - k) * 255.0).round() as u8,
                            ((1.0 - m) * (1.0 - k) * 255.0).round() as u8,
                            ((1.0 - y) * (1.0 - k) * 255.0).round() as u8,
                            a,
                        ];
                    }
                    _ => {}
                }
            }
            b"gs" => {
                if let Some(CosObj::Name(name)) = operands.first()
                    && let Some(&(ca, ca_stroke)) = extgstate_alphas.get(name)
                {
                    if let Some(a) = ca {
                        self.gs.fill_alpha = a.clamp(0.0, 1.0);
                        self.gs.fill_rgba[3] = (self.gs.fill_alpha * 255.0).round() as u8;
                    }
                    if let Some(a) = ca_stroke {
                        self.gs.stroke_alpha = a.clamp(0.0, 1.0);
                        self.gs.stroke_rgba[3] = (self.gs.stroke_alpha * 255.0).round() as u8;
                    }
                }
            }
            _ => {}
        }
    }

    fn render_matrix(&self) -> [f64; 6] {
        concat_row(self.tm, self.gs.ctm)
    }

    fn advance_text_x(&mut self, dx: f64) {
        self.tm = concat_row([1.0, 0.0, 0.0, 1.0, dx, 0.0], self.tm);
    }
}

fn operands_to_matrix(operands: &[CosObj]) -> Option<[f64; 6]> {
    if operands.len() < 6 {
        return None;
    }
    Some([
        operands[0].as_f64()?,
        operands[1].as_f64()?,
        operands[2].as_f64()?,
        operands[3].as_f64()?,
        operands[4].as_f64()?,
        operands[5].as_f64()?,
    ])
}

fn operands_to_rgb(operands: &[CosObj]) -> Option<[u8; 3]> {
    if operands.len() < 3 {
        return None;
    }
    Some([
        (operands[0].as_f64()?.clamp(0.0, 1.0) * 255.0).round() as u8,
        (operands[1].as_f64()?.clamp(0.0, 1.0) * 255.0).round() as u8,
        (operands[2].as_f64()?.clamp(0.0, 1.0) * 255.0).round() as u8,
    ])
}

fn operands_to_cmyk_rgb(operands: &[CosObj]) -> Option<[u8; 3]> {
    if operands.len() < 4 {
        return None;
    }
    let c = operands[0].as_f64()?.clamp(0.0, 1.0);
    let m = operands[1].as_f64()?.clamp(0.0, 1.0);
    let y = operands[2].as_f64()?.clamp(0.0, 1.0);
    let k = operands[3].as_f64()?.clamp(0.0, 1.0);
    Some([
        ((1.0 - c) * (1.0 - k) * 255.0).round() as u8,
        ((1.0 - m) * (1.0 - k) * 255.0).round() as u8,
        ((1.0 - y) * (1.0 - k) * 255.0).round() as u8,
    ])
}

// ---------------------------------------------------------------------------
// Inherited Resource Resolution (ISO 32000-1 §7.7.3.4)
// ---------------------------------------------------------------------------

fn resolve_inherited_resources(
    container: &mut PdfContainer,
    page_dict: &CosDict,
) -> Result<CosDict> {
    let mut chain: Vec<CosDict> = Vec::new();
    let mut current = Some(page_dict.clone());
    let mut depth = 0;
    while let Some(dict) = current {
        if depth > 32 {
            break;
        }
        depth += 1;
        if let Some(res_obj) = dict.get(b"Resources").cloned() {
            if let Ok(CosObj::Dict(res_dict)) = container.deref(&res_obj) {
                chain.push(res_dict);
            }
        }
        current = dict
            .get_ref(b"Parent")
            .and_then(|pid| container.resolve(pid).ok())
            .and_then(|o| o.as_dict().cloned());
    }

    // Merge parent -> child so child resources override parent resources.
    let mut merged = CosDict::new();
    for res in chain.into_iter().rev() {
        for (key, val) in res.iter() {
            if matches!(key.as_slice(), b"Font" | b"XObject" | b"ExtGState") {
                if let Ok(CosObj::Dict(sub)) = container.deref(val) {
                    let mut existing = merged
                        .get(key)
                        .and_then(|o| o.as_dict().cloned())
                        .unwrap_or_else(CosDict::new);
                    for (sk, sv) in sub.iter() {
                        existing.set(sk.clone(), sv.clone());
                    }
                    merged.set(key.clone(), CosObj::Dict(existing));
                    continue;
                }
            }
            merged.set(key.clone(), val.clone());
        }
    }
    Ok(merged)
}

fn parse_resource_fonts(
    container: &mut PdfContainer,
    resources: &CosDict,
) -> HashMap<Vec<u8>, PdfFontInfo> {
    let mut out = HashMap::new();
    let Some(font_obj) = resources.get(b"Font").cloned() else {
        return out;
    };
    let Ok(CosObj::Dict(font_dict)) = container.deref(&font_obj) else {
        return out;
    };
    for (name, val) in font_dict.iter() {
        if let Ok(CosObj::Dict(fd)) = container.deref(val) {
            let info = PdfFontInfo::parse(container, name.clone(), &fd);
            out.insert(name.clone(), info);
        }
    }
    out
}

fn parse_extgstate_alphas(
    container: &mut PdfContainer,
    resources: &CosDict,
) -> HashMap<Vec<u8>, (Option<f32>, Option<f32>)> {
    let mut out = HashMap::new();
    let Some(gs_obj) = resources.get(b"ExtGState").cloned() else {
        return out;
    };
    let Ok(CosObj::Dict(gs_dict)) = container.deref(&gs_obj) else {
        return out;
    };
    for (name, val) in gs_dict.iter() {
        if let Ok(CosObj::Dict(d)) = container.deref(val) {
            let ca = d.get(b"ca").and_then(CosObj::as_f64).map(|v| v as f32);
            let ca_s = d.get(b"CA").and_then(CosObj::as_f64).map(|v| v as f32);
            out.insert(name.clone(), (ca, ca_s));
        }
    }
    out
}

fn read_page_content_bytes(container: &mut PdfContainer, page_dict: &CosDict) -> Result<Vec<u8>> {
    let Some(contents) = page_dict.get(b"Contents").cloned() else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    match container.deref(&contents)? {
        CosObj::Stream { dict, data } => {
            out.extend_from_slice(&container.decode_stream(&dict, &data)?);
        }
        CosObj::Array(arr) => {
            for item in arr {
                if let CosObj::Stream { dict, data } = container.deref(&item)? {
                    if !out.is_empty() {
                        out.push(b'\n');
                    }
                    out.extend_from_slice(&container.decode_stream(&dict, &data)?);
                }
            }
        }
        _ => {}
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Text-Showing Decoding & Advance Computation
// ---------------------------------------------------------------------------

struct DecodedTextOp {
    text: String,
    glyphs: Vec<DecodedGlyph>,
    /// Per-glyph start X in text space (before scaling by `Tm`/`CTM`).
    glyph_x_starts: Vec<f64>,
    /// Total horizontal advance in text space.
    advance_x: f64,
}

fn decode_raw_bytes_into(
    raw: &[u8],
    font: Option<&PdfFontInfo>,
    gs: &GraphicsState,
    text: &mut String,
    glyphs: &mut Vec<DecodedGlyph>,
    glyph_x_starts: &mut Vec<f64>,
    cursor_x: &mut f64,
) {
    if let Some(f) = font {
        for g in f.decode_bytes(raw) {
            glyph_x_starts.push(*cursor_x);
            text.push_str(&g.text);
            let mut dx = (g.width_1000 / 1000.0) * gs.font_size + gs.char_space;
            if g.is_word_space {
                dx += gs.word_space;
            }
            *cursor_x += dx * gs.h_scale;
            glyphs.push(g);
        }
    } else {
        for &b in raw {
            glyph_x_starts.push(*cursor_x);
            let ch = crate::font_fidelity::winansi_byte_to_char(b);
            text.push(ch);
            let w1000 = if ch == ' ' { 278.0 } else { 520.0 };
            let mut dx = (w1000 / 1000.0) * gs.font_size + gs.char_space;
            if b == 0x20 {
                dx += gs.word_space;
            }
            *cursor_x += dx * gs.h_scale;
            glyphs.push(DecodedGlyph {
                text: ch.to_string(),
                raw_code: u32::from(b),
                code_byte_len: 1,
                width_1000: w1000,
                is_word_space: b == 0x20,
            });
        }
    }
}

fn decode_text_show_op(
    operator: &[u8],
    operands: &[CosObj],
    font: Option<&PdfFontInfo>,
    gs: &GraphicsState,
) -> DecodedTextOp {
    let mut text = String::new();
    let mut glyphs = Vec::new();
    let mut glyph_x_starts = Vec::new();
    let mut cursor_x = 0.0f64;

    match operator {
        b"Tj" | b"'" => {
            if let Some(CosObj::Str(s)) = operands.first() {
                decode_raw_bytes_into(
                    s.as_bytes(),
                    font,
                    gs,
                    &mut text,
                    &mut glyphs,
                    &mut glyph_x_starts,
                    &mut cursor_x,
                );
            }
        }
        b"\"" => {
            if let Some(CosObj::Str(s)) = operands.get(2) {
                decode_raw_bytes_into(
                    s.as_bytes(),
                    font,
                    gs,
                    &mut text,
                    &mut glyphs,
                    &mut glyph_x_starts,
                    &mut cursor_x,
                );
            }
        }
        b"TJ" => {
            if let Some(CosObj::Array(arr)) = operands.first() {
                for item in arr {
                    match item {
                        CosObj::Str(s) => decode_raw_bytes_into(
                            s.as_bytes(),
                            font,
                            gs,
                            &mut text,
                            &mut glyphs,
                            &mut glyph_x_starts,
                            &mut cursor_x,
                        ),
                        other => {
                            if let Some(adj) = other.as_f64() {
                                // Positive TJ adjustment moves LEFT (reduces cursor_x); large negative values are word spaces!
                                let delta = -(adj / 1000.0) * gs.font_size * gs.h_scale;
                                if adj <= -180.0 && !text.ends_with(' ') && !text.is_empty() {
                                    // Synthesize logical space for word-boundary detection without pushing a fake raw glyph.
                                    text.push(' ');
                                    glyph_x_starts.push(cursor_x);
                                    glyphs.push(DecodedGlyph {
                                        text: " ".to_string(),
                                        raw_code: 0x20,
                                        code_byte_len: 0, // synthetic kerning space
                                        width_1000: (-adj).max(0.0),
                                        is_word_space: true,
                                    });
                                }
                                cursor_x += delta;
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }

    DecodedTextOp {
        text,
        glyphs,
        glyph_x_starts,
        advance_x: cursor_x,
    }
}

fn compute_text_op_geometry(
    page_info: &PageInfo,
    render_mat: [f64; 6],
    font_size: f64,
    text_rise: f64,
    advance_x: f64,
) -> (PdfRect, (f32, f32), (f64, f64), f32, f32) {
    let eff_scale_x = render_mat[0].hypot(render_mat[1]).max(1e-4);
    let eff_scale_y = render_mat[2].hypot(render_mat[3]).max(1e-4);
    let eff_font_size = (font_size.abs() * eff_scale_y).clamp(2.0, 240.0) as f32;

    let origin_user = apply_mat(render_mat, 0.0, text_rise);
    let end_user = apply_mat(render_mat, advance_x.max(font_size * 0.25), text_rise);
    let baseline_page = page_info.user_to_page_point(origin_user.0 as f32, origin_user.1 as f32);
    let end_page = page_info.user_to_page_point(end_user.0 as f32, end_user.1 as f32);

    // Visual angle in top-left page viewport space (0° = horizontal left-to-right).
    let visual_dx = (end_page.0 - baseline_page.0) as f64;
    let visual_dy = (end_page.1 - baseline_page.1) as f64;
    let angle_deg = if visual_dx.hypot(visual_dy) > 1e-4 {
        (-visual_dy).atan2(visual_dx).to_degrees() as f32
    } else {
        0.0
    };

    let asc = font_size.abs() * 0.85;
    let desc = -font_size.abs() * 0.22;
    let w_text = advance_x.max((font_size.abs() * 0.35) / eff_scale_x.max(0.01));
    let corners_text = [
        (0.0, text_rise + desc),
        (w_text, text_rise + desc),
        (0.0, text_rise + asc),
        (w_text, text_rise + asc),
    ];

    let mut x0 = f32::INFINITY;
    let mut y0 = f32::INFINITY;
    let mut x1 = f32::NEG_INFINITY;
    let mut y1 = f32::NEG_INFINITY;
    for (tx, ty) in corners_text {
        let (ux, uy) = apply_mat(render_mat, tx, ty);
        let (px, py) = page_info.user_to_page_point(ux as f32, uy as f32);
        x0 = x0.min(px);
        y0 = y0.min(py);
        x1 = x1.max(px);
        y1 = y1.max(py);
    }

    (
        PdfRect { x0, y0, x1, y1 },
        baseline_page,
        origin_user,
        eff_font_size,
        angle_deg,
    )
}

// ---------------------------------------------------------------------------
// Recursive Page & Form XObject Inspection
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn inspect_stream_recursive(
    container: &mut PdfContainer,
    page_info: &PageInfo,
    resources: &CosDict,
    stream_bytes: &[u8],
    initial_ctm: [f64; 6],
    source_xobject_id: Option<ObjectId>,
    visited_xobjs: &mut HashSet<ObjectId>,
    out: &mut PageStreamInfo,
) -> Result<()> {
    let fonts = parse_resource_fonts(container, resources);
    let alphas = parse_extgstate_alphas(container, resources);
    let ops = parse_content_ops(stream_bytes)?;
    let mut tracker = StreamTracker::new(initial_ctm);

    for (op_idx, op) in ops.iter().enumerate() {
        let ContentOp::Op { operands, operator } = op else {
            continue;
        };

        if matches!(operator.as_slice(), b"Tj" | b"TJ" | b"'" | b"\"") {
            if operator.as_slice() == b"'" {
                tracker.apply_non_text_show_op(b"T*", &[], &alphas);
            } else if operator.as_slice() == b"\"" && operands.len() >= 2 {
                if let Some(tw) = operands[0].as_f64() {
                    tracker.gs.word_space = tw;
                }
                if let Some(tc) = operands[1].as_f64() {
                    tracker.gs.char_space = tc;
                }
                tracker.apply_non_text_show_op(b"T*", &[], &alphas);
            }

            let font_info = tracker.gs.font_res.as_ref().and_then(|r| fonts.get(r));
            let decoded = decode_text_show_op(operator, operands, font_info, &tracker.gs);
            let render_mat = tracker.render_matrix();
            let (page_bounds, baseline_page, user_origin, eff_font_size, angle_deg) =
                compute_text_op_geometry(
                    page_info,
                    render_mat,
                    tracker.gs.font_size,
                    tracker.gs.text_rise,
                    decoded.advance_x,
                );

            // Advance `Tm` by exact horizontal displacement!
            tracker.advance_text_x(decoded.advance_x);

            if !decoded.text.trim().is_empty() {
                if tracker.gs.render_mode == 3 {
                    out.has_invisible_ocr_text = true;
                } else {
                    out.visible_text_span_count += 1;
                }
                let (raw_base_font, font_family, font_detected, is_subset, bold, italic) =
                    if let Some(fi) = font_info {
                        (
                            fi.parsed.raw_name.clone(),
                            fi.parsed.family.clone(),
                            fi.parsed.detected,
                            fi.parsed.is_subset,
                            fi.parsed.bold,
                            fi.parsed.italic,
                        )
                    } else {
                        let fallback = parse_base_font_name("");
                        (
                            fallback.raw_name,
                            fallback.family,
                            false,
                            false,
                            false,
                            false,
                        )
                    };

                out.text_spans.push(StreamTextSpan {
                    op_index: op_idx,
                    source_xobject_id,
                    decoded_text: decoded.text,
                    page_bounds,
                    baseline_page,
                    user_origin,
                    text_matrix: render_mat,
                    font_resource_name: tracker.gs.font_res.clone().unwrap_or_default(),
                    raw_base_font,
                    font_family,
                    font_detected,
                    is_subset,
                    bold,
                    italic,
                    font_size_pt: eff_font_size,
                    fill_rgba: tracker.gs.fill_rgba,
                    opacity: tracker.gs.fill_alpha,
                    char_space_pt: tracker.gs.char_space as f32,
                    word_space_pt: tracker.gs.word_space as f32,
                    horizontal_scale_pct: (tracker.gs.h_scale * 100.0) as f32,
                    angle_deg,
                    render_mode: tracker.gs.render_mode,
                });
            }
        } else if operator.as_slice() == b"Do" {
            if let Some(CosObj::Name(xname)) = operands.first()
                && let Some((xobj_id, xobj_dict, xobj_data)) =
                    resolve_xobject(container, resources, xname)?
            {
                match xobj_dict.get_name(b"Subtype") {
                    Some(b"Image") => {
                        let ctm = tracker.gs.ctm;
                        let corners = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)];
                        let mut x0 = f32::INFINITY;
                        let mut y0 = f32::INFINITY;
                        let mut x1 = f32::NEG_INFINITY;
                        let mut y1 = f32::NEG_INFINITY;
                        for (cx, cy) in corners {
                            let (ux, uy) = apply_mat(ctm, cx, cy);
                            let (px, py) = page_info.user_to_page_point(ux as f32, uy as f32);
                            x0 = x0.min(px);
                            y0 = y0.min(py);
                            x1 = x1.max(px);
                            y1 = y1.max(py);
                        }
                        out.image_dos.push(StreamImageDo {
                            op_index: op_idx,
                            source_xobject_id,
                            resource_name: xname.clone(),
                            ctm,
                            page_bounds: PdfRect { x0, y0, x1, y1 },
                        });
                    }
                    Some(b"Form") => {
                        if visited_xobjs.insert(xobj_id) {
                            let form_mat = xobj_dict
                                .get_array(b"Matrix")
                                .and_then(|a| operands_to_matrix(a))
                                .unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
                            let child_ctm = concat_row(form_mat, tracker.gs.ctm);
                            let form_res = xobj_dict
                                .get(b"Resources")
                                .cloned()
                                .and_then(|r| container.deref(&r).ok())
                                .and_then(|o| o.as_dict().cloned())
                                .unwrap_or_else(|| resources.clone());
                            if let Ok(decoded) = container.decode_stream(&xobj_dict, &xobj_data) {
                                let _ = inspect_stream_recursive(
                                    container,
                                    page_info,
                                    &form_res,
                                    &decoded,
                                    child_ctm,
                                    Some(xobj_id),
                                    visited_xobjs,
                                    out,
                                );
                            }
                            visited_xobjs.remove(&xobj_id);
                        }
                    }
                    _ => {}
                }
            }
        } else {
            tracker.apply_non_text_show_op(operator, operands, &alphas);
        }
    }

    Ok(())
}

fn resolve_xobject(
    container: &mut PdfContainer,
    resources: &CosDict,
    name: &[u8],
) -> Result<Option<(ObjectId, CosDict, StreamData)>> {
    let Some(xobj_res) = resources.get(b"XObject").cloned() else {
        return Ok(None);
    };
    let CosObj::Dict(xdict) = container.deref(&xobj_res)? else {
        return Ok(None);
    };
    let Some(CosObj::Ref(xid)) = xdict.get(name).cloned() else {
        return Ok(None);
    };
    let obj = container.resolve(xid)?;
    let CosObj::Stream { dict, data } = obj else {
        return Ok(None);
    };
    Ok(Some((xid, dict, data)))
}

// ---------------------------------------------------------------------------
// ExtGState Opacity Cache
// ---------------------------------------------------------------------------

#[derive(Default)]
struct ExtGStateCache {
    entries: HashMap<u8, (Vec<u8>, ObjectId)>,
}

impl ExtGStateCache {
    fn new() -> Self {
        Self::default()
    }

    fn ensure_opacity(&mut self, container: &mut PdfContainer, opacity: f32) -> (Vec<u8>, ObjectId) {
        let key = (opacity.clamp(0.0, 1.0) * 100.0).round() as u8;
        if let Some(existing) = self.entries.get(&key) {
            return existing.clone();
        }
        let val = f64::from(key) / 100.0;
        let mut dict = CosDict::new();
        dict.set(b"Type".to_vec(), CosObj::Name(b"ExtGState".to_vec()));
        dict.set(b"ca".to_vec(), CosObj::Real(val));
        dict.set(b"CA".to_vec(), CosObj::Real(val));
        let id = container.alloc_object(CosObj::Dict(dict));
        let name = format!("GearGS{key}").into_bytes();
        self.entries.insert(key, (name.clone(), id));
        (name, id)
    }
}

// ---------------------------------------------------------------------------
// Native Page Layer Application (Text, Form XObjects, Images, Shapes)
// ---------------------------------------------------------------------------

struct EditTarget<'a> {
    block: &'a EditableTextBlock,
    op_set: HashSet<usize>,
    emitted: bool,
    matched_any: bool,
}

#[allow(clippy::too_many_arguments)]
fn apply_page_layer_edits(
    container: &mut PdfContainer,
    page_info: &PageInfo,
    all_pages: &[PageInfo],
    layer: &PageEditLayer,
    font_cache: &mut FontEmbedCache,
    extgstate_cache: &mut ExtGStateCache,
    diagnostics: &mut PdfEditDiagnostics,
) -> Result<bool> {
    let page_obj = container.resolve(page_info.object_id)?;
    let Some(mut page_dict) = page_obj.as_dict().cloned() else {
        return Ok(false);
    };

    let inherited_res = resolve_inherited_resources(container, &page_dict)?;
    let page_stream_bytes = read_page_content_bytes(container, &page_dict)?;
    let mut ops = parse_content_ops(&page_stream_bytes)?;

    // Partition modified blocks into existing (in-place surgical edit/delete) vs brand-new (AddText).
    let mut targets: Vec<EditTarget<'_>> = layer
        .text_blocks
        .iter()
        .filter(|b| b.is_modified() && !b.is_new)
        .map(|b| EditTarget {
            block: b,
            op_set: b.stream_op_indices.iter().copied().collect(),
            emitted: false,
            matched_any: false,
        })
        .collect();

    let added_texts: Vec<&EditableTextBlock> = layer
        .text_blocks
        .iter()
        .filter(|b| b.is_new && !b.deleted && !b.edited_text.is_empty())
        .collect();

    let modified_stamps: Vec<&FloatingStamp> = layer
        .stamps
        .iter()
        .filter(|s| {
            s.is_modified()
                && s.annot_index.is_none()
                && s.annot_object_id.is_none()
                && !s.kind.is_signature_field()
                && !s.kind.is_flattened_or_background()
        })
        .collect();

    let deleted_annotations: Vec<&FloatingStamp> = layer
        .stamps
        .iter()
        .filter(|s| {
            s.deleted
                && (s.annot_index.is_some() || s.annot_object_id.is_some())
                && !s.kind.is_signature_field()
        })
        .collect();

    let added_images: Vec<&AddedImageObject> = layer
        .added_images
        .iter()
        .filter(|i| !i.deleted && i.width_px > 0 && i.height_px > 0)
        .collect();

    let added_shapes: Vec<&AddedShapeObject> = layer
        .added_shapes
        .iter()
        .filter(|s| !s.deleted)
        .collect();

    let mut page_new_fonts: Vec<(Vec<u8>, ObjectId)> = Vec::new();
    let mut page_new_extgstates: Vec<(Vec<u8>, ObjectId)> = Vec::new();
    let mut page_new_xobjects: Vec<(Vec<u8>, ObjectId)> = Vec::new();
    let mut page_stream_changed = false;
    let mut xobj_changed = false;

    // 1. Rewrite existing text & stamps inside the main page content stream AND walk Form XObjects
    //    with their live CTM * /Matrix (performing copy-on-write cloning if shared across pages!).
    let fonts = parse_resource_fonts(container, &inherited_res);
    let alphas = parse_extgstate_alphas(container, &inherited_res);

    let (rewritten_ops, stream_modified, form_invocations) = rewrite_stream_ops(
        container,
        page_info,
        &ops,
        [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        None,
        &fonts,
        &alphas,
        &mut targets,
        &modified_stamps,
        font_cache,
        extgstate_cache,
        &mut page_new_fonts,
        &mut page_new_extgstates,
        diagnostics,
    )?;
    if stream_modified {
        ops = rewritten_ops;
        page_stream_changed = true;
    }

    // 2. Recursively rewrite any Form XObjects invoked by the page stream if unemitted targets
    //    (or XObject-sourced targets/stamps) remain.
    let mut cloned_xobj_map: HashMap<Vec<u8>, ObjectId> = HashMap::new();
    let mut visited_xobjs = HashSet::new();
    for (xname, invoke_ctm) in form_invocations {
        let has_remaining = targets.iter().any(|t| !t.emitted)
            || modified_stamps.iter().any(|s| s.source_xobject_id.is_some());
        if !has_remaining {
            break;
        }
        let Some((xid, xdict, xdata)) = resolve_xobject(container, &inherited_res, &xname)? else {
            continue;
        };
        if xdict.get_name(b"Subtype") != Some(b"Form") || !visited_xobjs.insert(xid) {
            continue;
        }
        let modified_xobj_id = rewrite_form_xobject_recursive(
            container,
            page_info,
            all_pages,
            xid,
            xdict,
            xdata,
            &inherited_res,
            invoke_ctm,
            &mut targets,
            &modified_stamps,
            font_cache,
            extgstate_cache,
            diagnostics,
            &mut visited_xobjs,
        )?;
        if let Some(new_id) = modified_xobj_id {
            xobj_changed = true;
            diagnostics.modified_xobjects += 1;
            if new_id != xid {
                cloned_xobj_map.insert(xname, new_id);
            }
        }
    }

    // Update page `/Resources /XObject` pointers for any copy-on-write cloned Form XObjects!
    for (xname, new_id) in cloned_xobj_map {
        page_new_xobjects.push((xname, new_id));
    }

    // 3. Report structured warnings for any existing text blocks that could NOT be matched
    //    (CRITICAL: NEVER append overlapping text on top of unremoved old text!).
    for t in &targets {
        if t.matched_any {
            if t.block.deleted {
                diagnostics.deleted_blocks += 1;
            } else {
                diagnostics.matched_blocks += 1;
            }
            // Check potential overlap with untouched neighboring blocks on the same line.
            if !t.block.deleted {
                check_neighbor_overlap(page_info.index, t.block, &layer.text_blocks, diagnostics);
            }
        } else {
            diagnostics.warnings.push(PdfEditWarning::UnmatchedTextBlock {
                page_index: page_info.index,
                block_id: t.block.id,
                original_text: t.block.original_text.clone(),
            });
        }
    }

    // 4. Append explicit `AddText` blocks (ONLY `block.is_new == true`), honoring `/Rotate`!
    for block in added_texts {
        let new_ops = build_added_text_ops(
            container,
            page_info,
            block,
            font_cache,
            extgstate_cache,
            &mut page_new_fonts,
            &mut page_new_extgstates,
            diagnostics,
        )?;
        ops.extend(new_ops);
        diagnostics.added_blocks += 1;
        page_stream_changed = true;
    }

    // 5. Append newly inserted Image XObjects (`AddedImageObject`).
    for img in added_images {
        let (xname, xid) = embed_rgba_image_xobject(container, img, page_new_xobjects.len())?;
        page_new_xobjects.push((xname.clone(), xid));
        let img_ops = build_draw_image_ops(
            container,
            page_info,
            &xname,
            img.bounds_pt,
            img.rotation_deg,
            img.opacity,
            extgstate_cache,
            &mut page_new_extgstates,
        );
        ops.extend(img_ops);
        page_stream_changed = true;
    }

    // 6. Append newly inserted Vector Shapes (`AddedShapeObject`).
    for shape in added_shapes {
        let shape_ops = build_draw_shape_ops(
            container,
            page_info,
            shape,
            extgstate_cache,
            &mut page_new_extgstates,
        );
        ops.extend(shape_ops);
        page_stream_changed = true;
    }

    // 7. Surgically remove ONLY user-selected editable `/Annots` entries (e.g. Stamp annotations),
    //    preserving all unselected annotations, signature fields, images, text, and other pages (§7–§8).
    let annots_changed = if !deleted_annotations.is_empty() {
        remove_selected_page_annotations(container, &mut page_dict, &deleted_annotations)?
    } else {
        false
    };

    if !page_stream_changed && !xobj_changed && !annots_changed && page_new_xobjects.is_empty() {
        return Ok(false);
    }

    if page_stream_changed {
        let new_raw = write_content_ops(&ops);
        let compressed = compress_to_vec_zlib(&new_raw, 6);
        let mut stm_dict = CosDict::new();
        stm_dict.set(b"Length".to_vec(), CosObj::Int(compressed.len() as i64));
        stm_dict.set(b"Filter".to_vec(), CosObj::Name(b"FlateDecode".to_vec()));
        let new_stm_id = container.alloc_object(CosObj::Stream {
            dict: stm_dict,
            data: StreamData::Owned {
                bytes: compressed,
                encoded: true,
            },
        });
        page_dict.set(b"Contents".to_vec(), CosObj::Ref(new_stm_id));
    }

    if !page_new_fonts.is_empty()
        || !page_new_extgstates.is_empty()
        || !page_new_xobjects.is_empty()
    {
        inject_resources_into_dict(
            container,
            &mut page_dict,
            &inherited_res,
            &page_new_fonts,
            &page_new_extgstates,
            &page_new_xobjects,
        )?;
    }

    container.set_object(page_info.object_id, CosObj::Dict(page_dict));
    Ok(true)
}

#[allow(clippy::too_many_arguments)]
fn rewrite_form_xobject_recursive(
    container: &mut PdfContainer,
    page_info: &PageInfo,
    all_pages: &[PageInfo],
    xid: ObjectId,
    mut xdict: CosDict,
    xdata: StreamData,
    parent_res: &CosDict,
    invoke_ctm: [f64; 6],
    targets: &mut [EditTarget<'_>],
    modified_stamps: &[&FloatingStamp],
    font_cache: &mut FontEmbedCache,
    extgstate_cache: &mut ExtGStateCache,
    diagnostics: &mut PdfEditDiagnostics,
    visited_xobjs: &mut HashSet<ObjectId>,
) -> Result<Option<ObjectId>> {
    let form_mat = xdict
        .get_array(b"Matrix")
        .and_then(|a| operands_to_matrix(a))
        .unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    let child_ctm = concat_row(form_mat, invoke_ctm);
    let form_res = xdict
        .get(b"Resources")
        .cloned()
        .and_then(|r| container.deref(&r).ok())
        .and_then(|o| o.as_dict().cloned())
        .unwrap_or_else(|| parent_res.clone());

    let decoded = container.decode_stream(&xdict, &xdata)?;
    let ops = parse_content_ops(&decoded)?;
    let fonts = parse_resource_fonts(container, &form_res);
    let alphas = parse_extgstate_alphas(container, &form_res);

    let mut local_fonts = Vec::new();
    let mut local_gs = Vec::new();
    let mut local_xobjs = Vec::new();

    let (rewritten, modified, nested_forms) = rewrite_stream_ops(
        container,
        page_info,
        &ops,
        child_ctm,
        Some(xid),
        &fonts,
        &alphas,
        targets,
        modified_stamps,
        font_cache,
        extgstate_cache,
        &mut local_fonts,
        &mut local_gs,
        diagnostics,
    )?;

    let mut nested_changed = false;
    for (nested_name, nested_ctm) in nested_forms {
        let Some((nid, ndict, ndata)) = resolve_xobject(container, &form_res, &nested_name)? else {
            continue;
        };
        if ndict.get_name(b"Subtype") != Some(b"Form") || !visited_xobjs.insert(nid) {
            continue;
        }
        if let Some(new_nid) = rewrite_form_xobject_recursive(
            container,
            page_info,
            all_pages,
            nid,
            ndict,
            ndata,
            &form_res,
            nested_ctm,
            targets,
            modified_stamps,
            font_cache,
            extgstate_cache,
            diagnostics,
            visited_xobjs,
        )? {
            nested_changed = true;
            if new_nid != nid {
                local_xobjs.push((nested_name, new_nid));
            }
        }
    }

    if !modified && !nested_changed {
        return Ok(None);
    }

    // Copy-on-Write check: if this Form XObject is shared across multiple pages,
    // clone it to a brand-new ObjectId so other pages remain 100% untouched!
    let is_shared = count_pages_referencing_xobject(container, all_pages, xid) > 1;
    let target_id = if is_shared {
        container.alloc_object(CosObj::Null)
    } else {
        xid
    };

    if modified {
        let new_raw = write_content_ops(&rewritten);
        let compressed = compress_to_vec_zlib(&new_raw, 6);
        xdict.set(b"Length".to_vec(), CosObj::Int(compressed.len() as i64));
        xdict.set(b"Filter".to_vec(), CosObj::Name(b"FlateDecode".to_vec()));
        xdict.remove(b"DecodeParms");

        if !local_fonts.is_empty() || !local_gs.is_empty() || !local_xobjs.is_empty() {
            inject_resources_into_dict(
                container,
                &mut xdict,
                &form_res,
                &local_fonts,
                &local_gs,
                &local_xobjs,
            )?;
        }
        container.set_object(
            target_id,
            CosObj::Stream {
                dict: xdict,
                data: StreamData::Owned {
                    bytes: compressed,
                    encoded: true,
                },
            },
        );
    } else {
        // Only nested XObject pointer changed in `/Resources`.
        if !local_xobjs.is_empty() {
            inject_resources_into_dict(
                container,
                &mut xdict,
                &form_res,
                &local_fonts,
                &local_gs,
                &local_xobjs,
            )?;
        }
        container.set_object(
            target_id,
            CosObj::Stream {
                dict: xdict,
                data: xdata,
            },
        );
    }

    Ok(Some(target_id))
}

fn count_pages_referencing_xobject(
    container: &mut PdfContainer,
    all_pages: &[PageInfo],
    target_xid: ObjectId,
) -> usize {
    let mut count = 0usize;
    for p in all_pages {
        let Ok(page_obj) = container.resolve(p.object_id) else {
            continue;
        };
        let Some(page_dict) = page_obj.as_dict().cloned() else {
            continue;
        };
        let Ok(res) = resolve_inherited_resources(container, &page_dict) else {
            continue;
        };
        if let Some(xobj_obj) = res.get(b"XObject").cloned()
            && let Ok(CosObj::Dict(xd)) = container.deref(&xobj_obj)
            && xd.iter().any(|(_, v)| v.as_ref() == Some(target_xid))
        {
            count += 1;
        }
    }
    count
}

// ---------------------------------------------------------------------------
// Core Surgical Stream Rewriter
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn rewrite_stream_ops(
    container: &mut PdfContainer,
    page_info: &PageInfo,
    ops: &[ContentOp],
    initial_ctm: [f64; 6],
    source_xobject_id: Option<ObjectId>,
    fonts: &HashMap<Vec<u8>, PdfFontInfo>,
    alphas: &HashMap<Vec<u8>, (Option<f32>, Option<f32>)>,
    targets: &mut [EditTarget<'_>],
    modified_stamps: &[&FloatingStamp],
    font_cache: &mut FontEmbedCache,
    extgstate_cache: &mut ExtGStateCache,
    out_new_fonts: &mut Vec<(Vec<u8>, ObjectId)>,
    out_new_gs: &mut Vec<(Vec<u8>, ObjectId)>,
    diagnostics: &mut PdfEditDiagnostics,
) -> Result<(Vec<ContentOp>, bool, Vec<(Vec<u8>, [f64; 6])>)> {
    let mut out = Vec::with_capacity(ops.len() + 16);
    let mut tracker = StreamTracker::new(initial_ctm);
    let mut modified = false;
    let mut form_invocations: Vec<(Vec<u8>, [f64; 6])> = Vec::new();

    for (op_idx, op) in ops.iter().enumerate() {
        let ContentOp::Op { operands, operator } = op else {
            out.push(op.clone());
            continue;
        };

        // Handle Form XObject invocation & FloatingStamp move/resize/rotate/delete on `Do`.
        if operator.as_slice() == b"Do" {
            if let Some(CosObj::Name(xname)) = operands.first() {
                form_invocations.push((xname.clone(), tracker.gs.ctm));

                // Check if this `Do` matches a modified or deleted stamp/image!
                if let Some(stamp) = match_stamp_do(
                    page_info,
                    op_idx,
                    source_xobject_id,
                    xname,
                    tracker.gs.ctm,
                    modified_stamps,
                ) {
                    modified = true;
                    if stamp.deleted {
                        // Omit the `Do` operator cleanly!
                        continue;
                    }
                    let delta_cm = compute_stamp_delta_cm(page_info, stamp, tracker.gs.ctm);
                    out.push(make_op(b"q", vec![]));
                    out.push(make_op(
                        b"cm",
                        delta_cm.iter().map(|&v| CosObj::Real(v)).collect(),
                    ));
                    out.push(op.clone());
                    out.push(make_op(b"Q", vec![]));
                    continue;
                }
            }
            out.push(op.clone());
            continue;
        }

        // Handle Text-Showing Operators (`Tj`, `TJ`, `'`, `"`).
        if matches!(operator.as_slice(), b"Tj" | b"TJ" | b"'" | b"\"") {
            // Preserve line-advance side effects of `'` and `"` before computing geometry.
            if operator.as_slice() == b"'" {
                tracker.apply_non_text_show_op(b"T*", &[], alphas);
            } else if operator.as_slice() == b"\"" && operands.len() >= 2 {
                if let Some(tw) = operands[0].as_f64() {
                    tracker.gs.word_space = tw;
                }
                if let Some(tc) = operands[1].as_f64() {
                    tracker.gs.char_space = tc;
                }
                tracker.apply_non_text_show_op(b"T*", &[], alphas);
            }

            let font_info = tracker.gs.font_res.as_ref().and_then(|r| fonts.get(r));
            let decoded = decode_text_show_op(operator, operands, font_info, &tracker.gs);
            let pre_tm = tracker.tm;
            let pre_tlm = tracker.tlm;
            let render_mat = tracker.render_matrix();
            let (op_bounds, _, _, _, _) = compute_text_op_geometry(
                page_info,
                render_mat,
                tracker.gs.font_size,
                tracker.gs.text_rise,
                decoded.advance_x,
            );
            // Advance `Tm` accurately for subsequent ops in this stream!
            tracker.advance_text_x(decoded.advance_x);
            let post_tm = tracker.tm;

            // Find matching target(s) for this operator!
            if let Some(t_idx) = find_matching_target(
                targets,
                op_idx,
                source_xobject_id,
                op_bounds,
                &decoded.text,
            ) {
                modified = true;

                // Preserve `'` / `"` leading advance so later lines never shift upward!
                if operator.as_slice() == b"'" {
                    out.push(make_op(b"T*", vec![]));
                } else if operator.as_slice() == b"\"" && operands.len() >= 2 {
                    out.push(make_op(b"Tw", vec![operands[0].clone()]));
                    out.push(make_op(b"Tc", vec![operands[1].clone()]));
                    out.push(make_op(b"T*", vec![]));
                }

                let target = &mut targets[t_idx];
                target.matched_any = true;

                // Check if this is a SURGICAL SUBSTRING edit inside a larger `Tj`/`TJ` operator
                // (e.g., replacing 1 character or 1 word inside `"Date: 2024-01-01 | Ref: A1"`).
                if !target.emitted
                    && target.block.stream_op_indices.len() <= 1
                    && let Some((g_start, g_end)) = find_substring_glyph_range(
                        &decoded,
                        &target.block.original_text,
                        target.block.bounds_pt,
                        page_info,
                        render_mat,
                        tracker.gs.text_rise,
                    )
                    && (g_start > 0 || g_end < decoded.glyphs.len())
                {
                    let split_ops = build_surgical_substring_ops(
                        container,
                        page_info,
                        target.block,
                        &decoded,
                        g_start,
                        g_end,
                        pre_tm,
                        pre_tlm,
                        post_tm,
                        &tracker.gs,
                        font_info,
                        ops.get(op_idx + 1),
                        font_cache,
                        extgstate_cache,
                        out_new_fonts,
                        out_new_gs,
                        diagnostics,
                    )?;
                    out.extend(split_ops);
                    target.emitted = true;
                    continue;
                }

                // Whole-operator / multi-operator replacement or deletion:
                if !target.emitted {
                    target.emitted = true;
                    if !target.block.deleted && !target.block.edited_text.is_empty() {
                        let repl_ops = build_in_place_replacement_ops(
                            container,
                            page_info,
                            target.block,
                            pre_tm,
                            pre_tlm,
                            post_tm,
                            &tracker.gs,
                            font_info,
                            ops.get(op_idx + 1),
                            font_cache,
                            extgstate_cache,
                            out_new_fonts,
                            out_new_gs,
                            diagnostics,
                        )?;
                        out.extend(repl_ops);
                    }
                }
                // Consume (omit) the old text operator so ZERO ghost/old glyphs remain!
                continue;
            }

            out.push(op.clone());
            continue;
        }

        // All other PDF operators (paths, fills, strokes, clipping, images, colors, etc.):
        // preserve 100% verbatim while keeping `StreamTracker` synchronized!
        tracker.apply_non_text_show_op(operator, operands, alphas);
        out.push(op.clone());
    }

    Ok((out, modified, form_invocations))
}

fn find_matching_target(
    targets: &[EditTarget<'_>],
    op_idx: usize,
    source_xobject_id: Option<ObjectId>,
    op_bounds: PdfRect,
    decoded_text: &str,
) -> Option<usize> {
    // Pass 1: Exact operator-index & XObject-source match (100% unambiguous!).
    for (idx, t) in targets.iter().enumerate() {
        if t.block.source_xobject_id == source_xobject_id && t.op_set.contains(&op_idx) {
            return Some(idx);
        }
    }

    // Pass 2: Geometry + text overlap match (handles blocks created from `CharBox` selection
    //         when `stream_op_indices` was empty or multi-op).
    let op_trimmed = decoded_text.trim();
    if op_trimmed.is_empty() {
        return None;
    }
    let mut best: Option<(f32, usize)> = None;
    for (idx, t) in targets.iter().enumerate() {
        if !t.op_set.is_empty() && t.block.source_xobject_id == source_xobject_id {
            // Already has exact op_set for this source, so don't steal unrelated ops.
            continue;
        }
        let b = t.block.bounds_pt;
        let cy_op = (op_bounds.y0 + op_bounds.y1) * 0.5;
        let cy_b = (b.y0 + b.y1) * 0.5;
        let y_tol = b.height().max(op_bounds.height()).max(8.0) * 0.65;
        if (cy_op - cy_b).abs() > y_tol {
            continue;
        }
        let x_overlap = op_bounds.x0 <= b.x1 + 4.0 && op_bounds.x1 >= b.x0 - 4.0;
        if !x_overlap {
            continue;
        }
        let orig = t.block.original_text.trim();
        let text_matches = orig.is_empty()
            || op_trimmed == orig
            || op_trimmed.contains(orig)
            || orig.contains(op_trimmed);
        if !text_matches {
            continue;
        }
        let dist = (cy_op - cy_b).abs() + (op_bounds.x0 - b.x0).abs() * 0.25;
        if best.is_none_or(|(best_d, _)| dist < best_d) {
            best = Some((dist, idx));
        }
    }
    best.map(|(_, i)| i)
}

/// Find the `[glyph_start..glyph_end)` slice inside `decoded` matching `needle` (closest to `target_bounds`).
fn find_substring_glyph_range(
    decoded: &DecodedTextOp,
    needle: &str,
    target_bounds: PdfRect,
    page_info: &PageInfo,
    render_mat: [f64; 6],
    text_rise: f64,
) -> Option<(usize, usize)> {
    let needle_trimmed = needle.trim();
    if needle_trimmed.is_empty() || decoded.glyphs.is_empty() {
        return None;
    }

    // Map each glyph to its byte offset inside `decoded.text`.
    let mut glyph_byte_starts = Vec::with_capacity(decoded.glyphs.len() + 1);
    let mut cur_byte = 0usize;
    for g in &decoded.glyphs {
        glyph_byte_starts.push(cur_byte);
        cur_byte += g.text.len();
    }
    glyph_byte_starts.push(cur_byte);

    let mut best: Option<(f32, usize, usize)> = None;
    let mut search_from = 0usize;
    while let Some(rel) = decoded.text[search_from..].find(needle_trimmed) {
        let byte_start = search_from + rel;
        let byte_end = byte_start + needle_trimmed.len();
        search_from = byte_start + needle_trimmed.chars().next().map_or(1, char::len_utf8);

        let g_start = glyph_byte_starts.iter().position(|&b| b >= byte_start)?;
        let g_end = glyph_byte_starts.iter().position(|&b| b >= byte_end)?;
        if g_start >= g_end {
            continue;
        }
        let gx = decoded.glyph_x_starts[g_start];
        let (ux, uy) = apply_mat(render_mat, gx, text_rise);
        let (px, _) = page_info.user_to_page_point(ux as f32, uy as f32);
        let dist = (px - target_bounds.x0).abs();
        if best.is_none_or(|(bd, _, _)| dist < bd) {
            best = Some((dist, g_start, g_end));
        }
    }
    best.map(|(_, s, e)| (s, e))
}

/// Emit `prefix` (original font/bytes) + `replacement` (exact baseline & style) + `suffix` (original font/bytes)
/// for a mid-operator character/word edit without touching surrounding text!
#[allow(clippy::too_many_arguments)]
fn build_surgical_substring_ops(
    container: &mut PdfContainer,
    page_info: &PageInfo,
    block: &EditableTextBlock,
    decoded: &DecodedTextOp,
    g_start: usize,
    g_end: usize,
    pre_tm: [f64; 6],
    pre_tlm: [f64; 6],
    post_tm: [f64; 6],
    gs: &GraphicsState,
    orig_font: Option<&PdfFontInfo>,
    next_op: Option<&ContentOp>,
    font_cache: &mut FontEmbedCache,
    extgstate_cache: &mut ExtGStateCache,
    out_new_fonts: &mut Vec<(Vec<u8>, ObjectId)>,
    out_new_gs: &mut Vec<(Vec<u8>, ObjectId)>,
    diagnostics: &mut PdfEditDiagnostics,
) -> Result<Vec<ContentOp>> {
    let mut ops = Vec::new();
    let prefix_glyphs = &decoded.glyphs[..g_start];
    let suffix_glyphs = &decoded.glyphs[g_end..];
    let prefix_adv = if g_start < decoded.glyph_x_starts.len() {
        decoded.glyph_x_starts[g_start]
    } else {
        decoded.advance_x
    };
    let mid_end_x = if g_end < decoded.glyph_x_starts.len() {
        decoded.glyph_x_starts[g_end]
    } else {
        decoded.advance_x
    };

    // 1. Emit untouched prefix in the ORIGINAL font & raw bytes.
    if !prefix_glyphs.is_empty() {
        ops.push(make_op(b"Tm", mat_operands(pre_tm)));
        emit_raw_glyph_slice(prefix_glyphs, orig_font, &mut ops);
    }

    // 2. Emit replacement text at `pre_tm` advanced by `prefix_adv`.
    let mid_tm = concat_row([1.0, 0.0, 0.0, 1.0, prefix_adv, 0.0], pre_tm);
    let mut new_mid_adv = 0.0;
    if !block.deleted && !block.edited_text.is_empty() {
        let (encoded, font_res, font_size, width_text_space) = encode_block_line(
            container,
            page_info.index,
            block,
            &block.edited_text,
            pre_tm,
            gs,
            orig_font,
            font_cache,
            out_new_fonts,
            diagnostics,
        )?;
        new_mid_adv = width_text_space;
        ops.push(make_op(b"ET", vec![]));
        ops.push(make_op(b"q", vec![]));
        emit_color_and_opacity(
            container,
            block.text_color,
            block.opacity,
            extgstate_cache,
            out_new_gs,
            &mut ops,
        );
        ops.push(make_op(b"BT", vec![]));
        ops.push(make_op(
            b"Tf",
            vec![CosObj::Name(font_res), CosObj::Real(font_size)],
        ));
        if (block.char_space_pt as f64 - gs.char_space).abs() > 1e-4 {
            ops.push(make_op(b"Tc", vec![CosObj::Real(block.char_space_pt as f64)]));
        }
        if (block.word_space_pt as f64 - gs.word_space).abs() > 1e-4 {
            ops.push(make_op(b"Tw", vec![CosObj::Real(block.word_space_pt as f64)]));
        }
        if ((block.horizontal_scale_pct as f64 / 100.0) - gs.h_scale).abs() > 1e-4 {
            ops.push(make_op(
                b"Tz",
                vec![CosObj::Real(block.horizontal_scale_pct as f64)],
            ));
        }
        ops.push(make_op(b"Tm", mat_operands(mid_tm)));
        ops.push(make_op(b"Tj", vec![encoded.to_cos_obj()]));
        ops.push(make_op(b"ET", vec![]));
        ops.push(make_op(b"Q", vec![]));
        ops.push(make_op(b"BT", vec![]));
        restore_text_state(gs, &mut ops);
    }

    // 3. Emit untouched suffix in the ORIGINAL font & raw bytes shifted seamlessly by `(new_mid_adv - old_mid_adv)`!
    let final_x = if !suffix_glyphs.is_empty() {
        let suffix_x = prefix_adv + new_mid_adv;
        let suffix_tm = concat_row([1.0, 0.0, 0.0, 1.0, suffix_x, 0.0], pre_tm);
        ops.push(make_op(b"Tm", mat_operands(suffix_tm)));
        emit_raw_glyph_slice(suffix_glyphs, orig_font, &mut ops);
        suffix_x + (decoded.advance_x - mid_end_x)
    } else {
        prefix_adv + new_mid_adv
    };

    // 4. Restore `tlm` (or `post_tm` if next op continues directly with `Tj`/`TJ`).
    let restore_mat = if is_continuation_text_op(next_op) {
        concat_row([1.0, 0.0, 0.0, 1.0, final_x, 0.0], pre_tm)
    } else {
        let _ = post_tm;
        pre_tlm
    };
    ops.push(make_op(b"Tm", mat_operands(restore_mat)));
    Ok(ops)
}

fn emit_raw_glyph_slice(
    glyphs: &[DecodedGlyph],
    orig_font: Option<&PdfFontInfo>,
    out: &mut Vec<ContentOp>,
) {
    let is_hex = orig_font.is_some_and(|f| f.is_composite && f.code_byte_len == 2);
    let mut array_items: Vec<CosObj> = Vec::new();
    let mut cur_bytes: Vec<u8> = Vec::new();

    for g in glyphs {
        if g.code_byte_len == 0 {
            // Synthetic TJ kerning gap — flush pending string and emit negative kerning adjustment.
            if !cur_bytes.is_empty() {
                let s = if is_hex {
                    CosObj::Str(CosString::Hex(std::mem::take(&mut cur_bytes)))
                } else {
                    CosObj::Str(CosString::Literal(std::mem::take(&mut cur_bytes)))
                };
                array_items.push(s);
            }
            array_items.push(CosObj::Real(-g.width_1000));
        } else if g.code_byte_len == 2 {
            cur_bytes.extend_from_slice(&(g.raw_code as u16).to_be_bytes());
        } else {
            cur_bytes.push(g.raw_code as u8);
        }
    }

    if !cur_bytes.is_empty() {
        let s = if is_hex {
            CosObj::Str(CosString::Hex(cur_bytes))
        } else {
            CosObj::Str(CosString::Literal(cur_bytes))
        };
        if array_items.is_empty() {
            out.push(make_op(b"Tj", vec![s]));
            return;
        }
        array_items.push(s);
    }

    if !array_items.is_empty() {
        out.push(make_op(b"TJ", vec![CosObj::Array(array_items)]));
    }
}

/// Emit in-place replacement for a whole single-line or multi-line edited text block,
/// preserving exact baseline, alignment (Left/Center/Right), rotation matrix, color,
/// spacing, opacity, and restoring enclosing text/graphics state cleanly!
#[allow(clippy::too_many_arguments)]
fn build_in_place_replacement_ops(
    container: &mut PdfContainer,
    page_info: &PageInfo,
    block: &EditableTextBlock,
    pre_tm: [f64; 6],
    pre_tlm: [f64; 6],
    post_tm: [f64; 6],
    gs: &GraphicsState,
    orig_font: Option<&PdfFontInfo>,
    next_op: Option<&ContentOp>,
    font_cache: &mut FontEmbedCache,
    extgstate_cache: &mut ExtGStateCache,
    out_new_fonts: &mut Vec<(Vec<u8>, ObjectId)>,
    out_new_gs: &mut Vec<(Vec<u8>, ObjectId)>,
    diagnostics: &mut PdfEditDiagnostics,
) -> Result<Vec<ContentOp>> {
    let mut ops = Vec::new();
    let lines: Vec<&str> = block.edited_text.split('\n').collect();
    let box_width_user = block.bounds_pt.width() as f64;
    let eff_scale_x = concat_row(pre_tm, gs.ctm)[0]
        .hypot(concat_row(pre_tm, gs.ctm)[1])
        .max(1e-4);
    let eff_scale_y = concat_row(pre_tm, gs.ctm)[2]
        .hypot(concat_row(pre_tm, gs.ctm)[3])
        .max(1e-4);
    let line_step_text = (block.line_height_pt as f64) / eff_scale_y;
    let box_width_text = box_width_user / eff_scale_x;

    // Close enclosing BT, isolate graphics state with `q ... Q` so color/opacity changes NEVER leak!
    ops.push(make_op(b"ET", vec![]));
    ops.push(make_op(b"q", vec![]));
    emit_color_and_opacity(
        container,
        block.text_color,
        block.opacity,
        extgstate_cache,
        out_new_gs,
        &mut ops,
    );
    ops.push(make_op(b"BT", vec![]));
    ops.push(make_op(b"Tc", vec![CosObj::Real(block.char_space_pt as f64)]));
    ops.push(make_op(b"Tw", vec![CosObj::Real(block.word_space_pt as f64)]));
    ops.push(make_op(
        b"Tz",
        vec![CosObj::Real(block.horizontal_scale_pct as f64)],
    ));
    if gs.text_rise.abs() > 1e-4 {
        ops.push(make_op(b"Ts", vec![CosObj::Real(gs.text_rise)]));
    }

    let mut last_line_end_tm = post_tm;
    for (line_idx, line) in lines.iter().enumerate() {
        if line.is_empty() {
            continue;
        }
        let (encoded, font_res, font_size, line_width_text) = encode_block_line(
            container,
            page_info.index,
            block,
            line,
            pre_tm,
            gs,
            orig_font,
            font_cache,
            out_new_fonts,
            diagnostics,
        )?;
        let dx_align = match block.align {
            PdfTextAlign::Left => 0.0,
            PdfTextAlign::Center => ((box_width_text - line_width_text) * 0.5).max(0.0),
            PdfTextAlign::Right => (box_width_text - line_width_text).max(0.0),
        };
        let dy_line = -(line_idx as f64) * line_step_text;
        let line_tm = concat_row([1.0, 0.0, 0.0, 1.0, dx_align, dy_line], pre_tm);
        last_line_end_tm = concat_row([1.0, 0.0, 0.0, 1.0, line_width_text, 0.0], line_tm);

        ops.push(make_op(
            b"Tf",
            vec![CosObj::Name(font_res), CosObj::Real(font_size)],
        ));
        ops.push(make_op(b"Tm", mat_operands(line_tm)));
        ops.push(make_op(b"Tj", vec![encoded.to_cos_obj()]));
    }

    ops.push(make_op(b"ET", vec![]));
    ops.push(make_op(b"Q", vec![]));
    ops.push(make_op(b"BT", vec![]));
    restore_text_state(gs, &mut ops);
    let restore_mat = if is_continuation_text_op(next_op) {
        last_line_end_tm
    } else {
        pre_tlm
    };
    ops.push(make_op(b"Tm", mat_operands(restore_mat)));
    Ok(ops)
}

/// Encode one line of `block` using the ORIGINAL PDF font whenever possible (same family/style +
/// all glyphs present), otherwise embedding a matching OS TrueType Unicode font!
/// Returns `(encoded_string, font_resource_name, font_size_in_text_space, width_in_text_space)`.
#[allow(clippy::too_many_arguments)]
fn encode_block_line(
    container: &mut PdfContainer,
    page_index: usize,
    block: &EditableTextBlock,
    text: &str,
    pre_tm: [f64; 6],
    gs: &GraphicsState,
    orig_font: Option<&PdfFontInfo>,
    font_cache: &mut FontEmbedCache,
    out_new_fonts: &mut Vec<(Vec<u8>, ObjectId)>,
    diagnostics: &mut PdfEditDiagnostics,
) -> Result<(EncodedPdfString, Vec<u8>, f64, f64)> {
    // Compute font size in local text space so visual rendered size matches `block.font_size_pt`
    // even when `Tm` itself carries a scale factor (e.g. `/F1 1 Tf` with `12 0 0 12 x y Tm`).
    let render_mat = concat_row(pre_tm, gs.ctm);
    let eff_scale_y = render_mat[2].hypot(render_mat[3]).max(1e-4);
    let font_size_text = if (block.font_size_pt - block.original_font_size_pt).abs() <= 0.05
        && gs.font_size.abs() > 0.1
    {
        gs.font_size.abs()
    } else {
        (block.font_size_pt as f64) / eff_scale_y
    };
    let tc = block.char_space_pt as f64;
    let tw = block.word_space_pt as f64;
    let h_scale = (block.horizontal_scale_pct as f64 / 100.0).clamp(0.05, 10.0);

    // Step 1: Prefer reusing the ORIGINAL PDF font when user didn't change font family/bold/italic
    //         AND the original font maps every character of `text`!
    let mut missing_chars: Vec<char> = Vec::new();
    if !block.style_changed()
        && let Some(fi) = orig_font
    {
        match fi.try_encode_text(text) {
            Ok(encoded) => {
                let w = fi.measure_encoded_width(&encoded, font_size_text, tc, tw, h_scale);
                return Ok((encoded, fi.resource_name.clone(), font_size_text, w));
            }
            Err(missing) => {
                missing_chars = missing;
            }
        }
    }

    // Step 2: Original font lacked glyphs or user explicitly changed font style ->
    //         embed matching OS TrueType Unicode `Type0` / `CIDFontType2` font!
    let requested = if block.font_family.is_empty() {
        "Times New Roman"
    } else {
        &block.font_family
    };
    let (idx, notice) = font_cache.ensure_font(
        container,
        page_index,
        requested,
        block.bold,
        block.italic,
        text,
        block.original_font_name.as_deref(),
        &missing_chars,
    )?;
    if let Some(n) = notice {
        if !diagnostics.warnings.iter().any(|w| {
            matches!(w, PdfEditWarning::FontSubstitution(existing)
                if existing.page_index == n.page_index
                && existing.original_font == n.original_font
                && existing.substituted_font == n.substituted_font)
        }) {
            diagnostics.warnings.push(PdfEditWarning::FontSubstitution(n));
        }
    }

    let emb = font_cache.get_mut(idx);
    let res_name = emb.resource_name.clone();
    let obj_id = emb.object_id;
    let (hex_bytes, width) = emb.encode_and_measure(text, font_size_text, tc, tw, h_scale)?;
    if !out_new_fonts.iter().any(|(n, _)| n == &res_name) {
        out_new_fonts.push((res_name.clone(), obj_id));
    }

    Ok((
        EncodedPdfString {
            bytes: hex_bytes,
            is_hex: true,
        },
        res_name,
        font_size_text,
        width,
    ))
}

/// Build content-stream ops for an explicitly added `AddText` block (`block.is_new == true`),
/// respecting page `/Rotate` and `/CropBox` so new text renders upright on any rotated page!
#[allow(clippy::too_many_arguments)]
fn build_added_text_ops(
    container: &mut PdfContainer,
    page_info: &PageInfo,
    block: &EditableTextBlock,
    font_cache: &mut FontEmbedCache,
    extgstate_cache: &mut ExtGStateCache,
    out_new_fonts: &mut Vec<(Vec<u8>, ObjectId)>,
    out_new_gs: &mut Vec<(Vec<u8>, ObjectId)>,
    diagnostics: &mut PdfEditDiagnostics,
) -> Result<Vec<ContentOp>> {
    let mut ops = Vec::new();
    let lines: Vec<&str> = block.edited_text.split('\n').collect();
    let font_size = block.font_size_pt.clamp(4.0, 144.0) as f64;
    let line_h = block.line_height_pt.max(block.font_size_pt * 1.2) as f64;
    let box_w = block.bounds_pt.width() as f64;
    let requested = if block.font_family.is_empty() {
        "Times New Roman"
    } else {
        &block.font_family
    };

    let (idx, notice) = font_cache.ensure_font(
        container,
        page_info.index,
        requested,
        block.bold,
        block.italic,
        &block.edited_text,
        None,
        &[],
    )?;
    if let Some(n) = notice {
        diagnostics.warnings.push(PdfEditWarning::FontSubstitution(n));
    }

    let res_name = font_cache.get(idx).resource_name.clone();
    let obj_id = font_cache.get(idx).object_id;
    if !out_new_fonts.iter().any(|(n, _)| n == &res_name) {
        out_new_fonts.push((res_name.clone(), obj_id));
    }

    let ((rx, ry), (ux, uy)) = page_info.visual_basis_in_user_space();
    let rad = (block.angle_deg as f64).to_radians();
    let (cos_a, sin_a) = (rad.cos(), rad.sin());
    // Rotate visual basis in PDF user space by `block.angle_deg` counter-clockwise.
    let a = rx * cos_a + ux * sin_a;
    let b = ry * cos_a + uy * sin_a;
    let c = -rx * sin_a + ux * cos_a;
    let d = -ry * sin_a + uy * cos_a;

    ops.push(make_op(b"q", vec![]));
    emit_color_and_opacity(
        container,
        block.text_color,
        block.opacity,
        extgstate_cache,
        out_new_gs,
        &mut ops,
    );
    ops.push(make_op(b"BT", vec![]));
    ops.push(make_op(
        b"Tf",
        vec![CosObj::Name(res_name), CosObj::Real(font_size)],
    ));
    if block.char_space_pt.abs() > 1e-4 {
        ops.push(make_op(b"Tc", vec![CosObj::Real(block.char_space_pt as f64)]));
    }
    if block.word_space_pt.abs() > 1e-4 {
        ops.push(make_op(b"Tw", vec![CosObj::Real(block.word_space_pt as f64)]));
    }
    if (block.horizontal_scale_pct - 100.0).abs() > 1e-3 {
        ops.push(make_op(
            b"Tz",
            vec![CosObj::Real(block.horizontal_scale_pct as f64)],
        ));
    }

    let tc = block.char_space_pt as f64;
    let tw = block.word_space_pt as f64;
    let h_scale = (block.horizontal_scale_pct as f64 / 100.0).clamp(0.05, 10.0);

    for (line_idx, line) in lines.iter().enumerate() {
        if line.is_empty() {
            continue;
        }
        let (hex_bytes, line_w) = font_cache
            .get_mut(idx)
            .encode_and_measure(line, font_size, tc, tw, h_scale)?;
        let dx_align = match block.align {
            PdfTextAlign::Left => 0.0,
            PdfTextAlign::Center => ((box_w - line_w) * 0.5).max(0.0),
            PdfTextAlign::Right => (box_w - line_w).max(0.0),
        };
        let px = block.baseline_pt.0 + dx_align as f32;
        let py = block.baseline_pt.1 + (line_idx as f64 * line_h) as f32;
        let (e, f) = page_info.page_to_user_point(px, py);
        ops.push(make_op(
            b"Tm",
            mat_operands([a, b, c, d, e as f64, f as f64]),
        ));
        ops.push(make_op(b"Tj", vec![CosObj::Str(CosString::Hex(hex_bytes))]));
    }

    ops.push(make_op(b"ET", vec![]));
    ops.push(make_op(b"Q", vec![]));
    Ok(ops)
}

// ---------------------------------------------------------------------------
// Image & Vector Shape Editing (spec §9)
// ---------------------------------------------------------------------------

fn match_stamp_do<'a>(
    page_info: &PageInfo,
    op_idx: usize,
    source_xobject_id: Option<ObjectId>,
    xname: &[u8],
    ctm: [f64; 6],
    stamps: &[&'a FloatingStamp],
) -> Option<&'a FloatingStamp> {
    // Exact op_index match first (never match `/Annots` objects against content-stream `Do` ops!).
    for &s in stamps {
        if s.annot_index.is_some() || s.annot_object_id.is_some() {
            continue;
        }
        if s.source_xobject_id == source_xobject_id && s.stream_op_index == Some(op_idx) {
            return Some(s);
        }
    }
    // Fallback by resource name + bounds overlap.
    let corners = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)];
    let mut x0 = f32::INFINITY;
    let mut y0 = f32::INFINITY;
    let mut x1 = f32::NEG_INFINITY;
    let mut y1 = f32::NEG_INFINITY;
    for (cx, cy) in corners {
        let (ux, uy) = apply_mat(ctm, cx, cy);
        let (px, py) = page_info.user_to_page_point(ux as f32, uy as f32);
        x0 = x0.min(px);
        y0 = y0.min(py);
        x1 = x1.max(px);
        y1 = y1.max(py);
    }
    let bounds = PdfRect { x0, y0, x1, y1 };
    stamps.iter().copied().find(|s| {
        s.annot_index.is_none()
            && s.annot_object_id.is_none()
            && s.xobject_name.as_deref().is_none_or(|n| n == xname)
            && rects_overlap_significantly(s.bounds_pt, bounds)
    })
}

/// Surgically removes ONLY the selected non-signature annotations from a page's `/Annots` array (§7–§8).
/// Leaves all unrelated annotations, signature widgets, images, text, and other pages intact.
fn remove_selected_page_annotations(
    container: &mut PdfContainer,
    page_dict: &mut CosDict,
    deleted: &[&FloatingStamp],
) -> Result<bool> {
    let Some(annots_obj) = page_dict.get(b"Annots").cloned() else {
        return Ok(false);
    };
    let annots_ref_id = annots_obj.as_ref();
    let Ok(CosObj::Array(annots)) = container.deref(&annots_obj) else {
        return Ok(false);
    };
    let target_ids: HashSet<ObjectId> = deleted.iter().filter_map(|s| s.annot_object_id).collect();
    let target_indices: HashSet<usize> = deleted.iter().filter_map(|s| s.annot_index).collect();
    let mut kept = Vec::with_capacity(annots.len());
    let mut removed_any = false;
    for (idx, item) in annots.into_iter().enumerate() {
        let is_sig = container
            .deref(&item)
            .ok()
            .and_then(|o| o.as_dict().map(|d| d.get_name(b"FT") == Some(b"Sig")))
            .unwrap_or(false);
        let matched = !is_sig
            && (item.as_ref().is_some_and(|id| target_ids.contains(&id))
                || target_indices.contains(&idx));
        if matched {
            removed_any = true;
        } else {
            kept.push(item);
        }
    }
    if !removed_any {
        return Ok(false);
    }
    if let Some(aid) = annots_ref_id {
        container.set_object(aid, CosObj::Array(kept));
    } else {
        page_dict.set(b"Annots".to_vec(), CosObj::Array(kept));
    }
    Ok(true)
}

/// Compute local `delta_cm` applied right before `Do` so `concat_row(delta_cm, ctm)` moves,
/// scales, and rotates the image accurately in PDF user space (even on rotated pages!).
fn compute_stamp_delta_cm(
    page_info: &PageInfo,
    stamp: &FloatingStamp,
    current_ctm: [f64; 6],
) -> [f64; 6] {
    let old_b = stamp.bounds_pt;
    let new_b = stamp.current_bounds();
    let (old_ux0, old_uy0) = page_info.page_to_user_point(old_b.x0, old_b.y1);
    let (new_ux0, new_uy0) = page_info.page_to_user_point(new_b.x0, new_b.y1);
    let du_x = (new_ux0 - old_ux0) as f64;
    let du_y = (new_uy0 - old_uy0) as f64;

    // Desired new global CTM = translate/scale/rotate applied after `current_ctm`.
    let rad = (stamp.rotation_deg as f64).to_radians();
    let (cos_a, sin_a) = (rad.cos(), rad.sin());
    let sx = stamp.scale_x as f64;
    let sy = stamp.scale_y as f64;
    // Transform around old bottom-left `(old_ux0, old_uy0)` then translate by `(du_x, du_y)`.
    let t_to_origin = [1.0, 0.0, 0.0, 1.0, -(old_ux0 as f64), -(old_uy0 as f64)];
    let sr = [sx * cos_a, sx * sin_a, -sy * sin_a, sy * cos_a, 0.0, 0.0];
    let t_back = [
        1.0,
        0.0,
        0.0,
        1.0,
        old_ux0 as f64 + du_x,
        old_uy0 as f64 + du_y,
    ];
    let world_delta = concat_row(concat_row(t_to_origin, sr), t_back);
    let desired_ctm = concat_row(current_ctm, world_delta);

    if let Some(inv_cur) = invert_mat(current_ctm) {
        concat_row(desired_ctm, inv_cur)
    } else {
        [sx, 0.0, 0.0, sy, 0.0, 0.0]
    }
}

fn embed_rgba_image_xobject(
    container: &mut PdfContainer,
    img: &AddedImageObject,
    seq: usize,
) -> Result<(Vec<u8>, ObjectId)> {
    let pixel_count = (img.width_px as usize) * (img.height_px as usize);
    let mut rgb = Vec::with_capacity(pixel_count * 3);
    let mut alpha = Vec::with_capacity(pixel_count);
    let mut has_alpha = false;
    for i in 0..pixel_count {
        let base = i * 4;
        let r = img.rgba.get(base).copied().unwrap_or(0);
        let g = img.rgba.get(base + 1).copied().unwrap_or(0);
        let b = img.rgba.get(base + 2).copied().unwrap_or(0);
        let a = img.rgba.get(base + 3).copied().unwrap_or(255);
        rgb.push(r);
        rgb.push(g);
        rgb.push(b);
        alpha.push(a);
        if a < 255 {
            has_alpha = true;
        }
    }

    let smask_id = if has_alpha {
        let comp_a = compress_to_vec_zlib(&alpha, 6);
        let mut sm_dict = CosDict::new();
        sm_dict.set(b"Type".to_vec(), CosObj::Name(b"XObject".to_vec()));
        sm_dict.set(b"Subtype".to_vec(), CosObj::Name(b"Image".to_vec()));
        sm_dict.set(b"Width".to_vec(), CosObj::Int(img.width_px as i64));
        sm_dict.set(b"Height".to_vec(), CosObj::Int(img.height_px as i64));
        sm_dict.set(b"ColorSpace".to_vec(), CosObj::Name(b"DeviceGray".to_vec()));
        sm_dict.set(b"BitsPerComponent".to_vec(), CosObj::Int(8));
        sm_dict.set(b"Filter".to_vec(), CosObj::Name(b"FlateDecode".to_vec()));
        sm_dict.set(b"Length".to_vec(), CosObj::Int(comp_a.len() as i64));
        Some(container.alloc_object(CosObj::Stream {
            dict: sm_dict,
            data: StreamData::Owned {
                bytes: comp_a,
                encoded: true,
            },
        }))
    } else {
        None
    };

    let comp_rgb = compress_to_vec_zlib(&rgb, 6);
    let mut dict = CosDict::new();
    dict.set(b"Type".to_vec(), CosObj::Name(b"XObject".to_vec()));
    dict.set(b"Subtype".to_vec(), CosObj::Name(b"Image".to_vec()));
    dict.set(b"Width".to_vec(), CosObj::Int(img.width_px as i64));
    dict.set(b"Height".to_vec(), CosObj::Int(img.height_px as i64));
    dict.set(b"ColorSpace".to_vec(), CosObj::Name(b"DeviceRGB".to_vec()));
    dict.set(b"BitsPerComponent".to_vec(), CosObj::Int(8));
    dict.set(b"Filter".to_vec(), CosObj::Name(b"FlateDecode".to_vec()));
    dict.set(b"Length".to_vec(), CosObj::Int(comp_rgb.len() as i64));
    if let Some(sm) = smask_id {
        dict.set(b"SMask".to_vec(), CosObj::Ref(sm));
    }
    let id = container.alloc_object(CosObj::Stream {
        dict,
        data: StreamData::Owned {
            bytes: comp_rgb,
            encoded: true,
        },
    });
    let name = format!("GearImg{seq}").into_bytes();
    Ok((name, id))
}

#[allow(clippy::too_many_arguments)]
fn build_draw_image_ops(
    container: &mut PdfContainer,
    page_info: &PageInfo,
    xname: &[u8],
    bounds: PdfRect,
    rotation_deg: f32,
    opacity: f32,
    extgstate_cache: &mut ExtGStateCache,
    out_new_gs: &mut Vec<(Vec<u8>, ObjectId)>,
) -> Vec<ContentOp> {
    let mut ops = Vec::new();
    let ((rx, ry), (ux, uy)) = page_info.visual_basis_in_user_space();
    let w = bounds.width() as f64;
    let h = bounds.height() as f64;
    let (e, f) = page_info.page_to_user_point(bounds.x0, bounds.y1);

    let rad = (rotation_deg as f64).to_radians();
    let (cos_a, sin_a) = (rad.cos(), rad.sin());
    let a = (rx * cos_a + ux * sin_a) * w;
    let b = (ry * cos_a + uy * sin_a) * w;
    let c = (-rx * sin_a + ux * cos_a) * h;
    let d = (-ry * sin_a + uy * cos_a) * h;

    ops.push(make_op(b"q", vec![]));
    if opacity < 0.995 {
        let (gs_name, gs_id) = extgstate_cache.ensure_opacity(container, opacity);
        if !out_new_gs.iter().any(|(n, _)| n == &gs_name) {
            out_new_gs.push((gs_name.clone(), gs_id));
        }
        ops.push(make_op(b"gs", vec![CosObj::Name(gs_name)]));
    }
    ops.push(make_op(
        b"cm",
        mat_operands([a, b, c, d, e as f64, f as f64]),
    ));
    ops.push(make_op(b"Do", vec![CosObj::Name(xname.to_vec())]));
    ops.push(make_op(b"Q", vec![]));
    ops
}

fn build_draw_shape_ops(
    container: &mut PdfContainer,
    page_info: &PageInfo,
    shape: &AddedShapeObject,
    extgstate_cache: &mut ExtGStateCache,
    out_new_gs: &mut Vec<(Vec<u8>, ObjectId)>,
) -> Vec<ContentOp> {
    let mut ops = Vec::new();
    ops.push(make_op(b"q", vec![]));

    if shape.opacity < 0.995 {
        let (gs_name, gs_id) = extgstate_cache.ensure_opacity(container, shape.opacity);
        if !out_new_gs.iter().any(|(n, _)| n == &gs_name) {
            out_new_gs.push((gs_name.clone(), gs_id));
        }
        ops.push(make_op(b"gs", vec![CosObj::Name(gs_name)]));
    }

    if let Some([r, g, b, _]) = shape.fill_rgba {
        ops.push(make_op(
            b"rg",
            vec![
                CosObj::Real(f64::from(r) / 255.0),
                CosObj::Real(f64::from(g) / 255.0),
                CosObj::Real(f64::from(b) / 255.0),
            ],
        ));
    }
    if let Some([r, g, b, _]) = shape.stroke_rgba {
        ops.push(make_op(
            b"RG",
            vec![
                CosObj::Real(f64::from(r) / 255.0),
                CosObj::Real(f64::from(g) / 255.0),
                CosObj::Real(f64::from(b) / 255.0),
            ],
        ));
        ops.push(make_op(b"w", vec![CosObj::Real(shape.stroke_width_pt.max(0.5) as f64)]));
    }

    let r = shape.bounds_pt;
    match shape.kind {
        PdfShapeKind::Rectangle => {
            let (p0x, p0y) = page_info.page_to_user_point(r.x0, r.y0);
            let (p1x, p1y) = page_info.page_to_user_point(r.x1, r.y0);
            let (p2x, p2y) = page_info.page_to_user_point(r.x1, r.y1);
            let (p3x, p3y) = page_info.page_to_user_point(r.x0, r.y1);
            ops.push(make_op(b"m", vec![CosObj::Real(p0x as f64), CosObj::Real(p0y as f64)]));
            ops.push(make_op(b"l", vec![CosObj::Real(p1x as f64), CosObj::Real(p1y as f64)]));
            ops.push(make_op(b"l", vec![CosObj::Real(p2x as f64), CosObj::Real(p2y as f64)]));
            ops.push(make_op(b"l", vec![CosObj::Real(p3x as f64), CosObj::Real(p3y as f64)]));
            ops.push(make_op(b"h", vec![]));
        }
        PdfShapeKind::Line => {
            let (p0x, p0y) = page_info.page_to_user_point(r.x0, r.y0);
            let (p1x, p1y) = page_info.page_to_user_point(r.x1, r.y1);
            ops.push(make_op(b"m", vec![CosObj::Real(p0x as f64), CosObj::Real(p0y as f64)]));
            ops.push(make_op(b"l", vec![CosObj::Real(p1x as f64), CosObj::Real(p1y as f64)]));
        }
        PdfShapeKind::Ellipse => {
            // 4-segment cubic Bezier approximation of an ellipse (`kappa = 0.55228475`).
            let cx = (r.x0 + r.x1) * 0.5;
            let cy = (r.y0 + r.y1) * 0.5;
            let rx = r.width() * 0.5;
            let ry = r.height() * 0.5;
            let k = 0.55228475f32;
            let pt = |px: f32, py: f32| {
                let (ux, uy) = page_info.page_to_user_point(px, py);
                (ux as f64, uy as f64)
            };
            let (sx, sy) = pt(cx + rx, cy);
            ops.push(make_op(b"m", vec![CosObj::Real(sx), CosObj::Real(sy)]));
            let segs = [
                (pt(cx + rx, cy + ry * k), pt(cx + rx * k, cy + ry), pt(cx, cy + ry)),
                (pt(cx - rx * k, cy + ry), pt(cx - rx, cy + ry * k), pt(cx - rx, cy)),
                (pt(cx - rx, cy - ry * k), pt(cx - rx * k, cy - ry), pt(cx, cy - ry)),
                (pt(cx + rx * k, cy - ry), pt(cx + rx, cy - ry * k), pt(cx + rx, cy)),
            ];
            for (c1, c2, end) in segs {
                ops.push(make_op(
                    b"c",
                    vec![
                        CosObj::Real(c1.0),
                        CosObj::Real(c1.1),
                        CosObj::Real(c2.0),
                        CosObj::Real(c2.1),
                        CosObj::Real(end.0),
                        CosObj::Real(end.1),
                    ],
                ));
            }
            ops.push(make_op(b"h", vec![]));
        }
    }

    let paint_op: &[u8] = match (shape.fill_rgba.is_some(), shape.stroke_rgba.is_some()) {
        (true, true) => b"B",
        (true, false) => b"f",
        _ => b"S",
    };
    ops.push(make_op(paint_op, vec![]));
    ops.push(make_op(b"Q", vec![]));
    ops
}

// ---------------------------------------------------------------------------
// Helpers: State Restore, Resource Injection, Overlap Check, Signature Copy
// ---------------------------------------------------------------------------

fn emit_color_and_opacity(
    container: &mut PdfContainer,
    rgba: [u8; 4],
    opacity: f32,
    extgstate_cache: &mut ExtGStateCache,
    out_new_gs: &mut Vec<(Vec<u8>, ObjectId)>,
    ops: &mut Vec<ContentOp>,
) {
    let eff_alpha = (opacity * (f32::from(rgba[3]) / 255.0)).clamp(0.0, 1.0);
    if eff_alpha < 0.995 {
        let (gs_name, gs_id) = extgstate_cache.ensure_opacity(container, eff_alpha);
        if !out_new_gs.iter().any(|(n, _)| n == &gs_name) {
            out_new_gs.push((gs_name.clone(), gs_id));
        }
        ops.push(make_op(b"gs", vec![CosObj::Name(gs_name)]));
    }
    ops.push(make_op(
        b"rg",
        vec![
            CosObj::Real(f64::from(rgba[0]) / 255.0),
            CosObj::Real(f64::from(rgba[1]) / 255.0),
            CosObj::Real(f64::from(rgba[2]) / 255.0),
        ],
    ));
}

fn restore_text_state(gs: &GraphicsState, ops: &mut Vec<ContentOp>) {
    if let Some(fres) = &gs.font_res {
        ops.push(make_op(
            b"Tf",
            vec![CosObj::Name(fres.clone()), CosObj::Real(gs.font_size)],
        ));
    }
    if gs.char_space.abs() > 1e-6 {
        ops.push(make_op(b"Tc", vec![CosObj::Real(gs.char_space)]));
    }
    if gs.word_space.abs() > 1e-6 {
        ops.push(make_op(b"Tw", vec![CosObj::Real(gs.word_space)]));
    }
    if (gs.h_scale - 1.0).abs() > 1e-5 {
        ops.push(make_op(b"Tz", vec![CosObj::Real(gs.h_scale * 100.0)]));
    }
    if gs.leading.abs() > 1e-6 {
        ops.push(make_op(b"TL", vec![CosObj::Real(gs.leading)]));
    }
    if gs.render_mode != 0 {
        ops.push(make_op(b"Tr", vec![CosObj::Int(gs.render_mode)]));
    }
    if gs.text_rise.abs() > 1e-6 {
        ops.push(make_op(b"Ts", vec![CosObj::Real(gs.text_rise)]));
    }
}

fn is_continuation_text_op(next_op: Option<&ContentOp>) -> bool {
    matches!(
        next_op,
        Some(ContentOp::Op { operator, .. }) if matches!(operator.as_slice(), b"Tj" | b"TJ")
    )
}

fn inject_resources_into_dict(
    container: &mut PdfContainer,
    owner_dict: &mut CosDict,
    base_res: &CosDict,
    new_fonts: &[(Vec<u8>, ObjectId)],
    new_gs: &[(Vec<u8>, ObjectId)],
    new_xobjs: &[(Vec<u8>, ObjectId)],
) -> Result<()> {
    let mut res = owner_dict
        .get(b"Resources")
        .cloned()
        .and_then(|o| container.deref(&o).ok())
        .and_then(|o| o.as_dict().cloned())
        .unwrap_or_else(|| base_res.clone());

    if !new_fonts.is_empty() {
        let mut fdict = res
            .get(b"Font")
            .cloned()
            .and_then(|o| container.deref(&o).ok())
            .and_then(|o| o.as_dict().cloned())
            .unwrap_or_else(CosDict::new);
        for (name, id) in new_fonts {
            fdict.set(name.clone(), CosObj::Ref(*id));
        }
        res.set(b"Font".to_vec(), CosObj::Dict(fdict));
    }

    if !new_gs.is_empty() {
        let mut gdict = res
            .get(b"ExtGState")
            .cloned()
            .and_then(|o| container.deref(&o).ok())
            .and_then(|o| o.as_dict().cloned())
            .unwrap_or_else(CosDict::new);
        for (name, id) in new_gs {
            gdict.set(name.clone(), CosObj::Ref(*id));
        }
        res.set(b"ExtGState".to_vec(), CosObj::Dict(gdict));
    }

    if !new_xobjs.is_empty() {
        let mut xdict = res
            .get(b"XObject")
            .cloned()
            .and_then(|o| container.deref(&o).ok())
            .and_then(|o| o.as_dict().cloned())
            .unwrap_or_else(CosDict::new);
        for (name, id) in new_xobjs {
            xdict.set(name.clone(), CosObj::Ref(*id));
        }
        res.set(b"XObject".to_vec(), CosObj::Dict(xdict));
    }

    owner_dict.set(b"Resources".to_vec(), CosObj::Dict(res));
    Ok(())
}

fn check_neighbor_overlap(
    page_index: usize,
    edited: &EditableTextBlock,
    all_blocks: &[EditableTextBlock],
    diagnostics: &mut PdfEditDiagnostics,
) {
    let first_line = edited.edited_text.lines().next().unwrap_or("");
    let est_w = crate::font_fidelity::measure_os_font_width_pt(
        &edited.font_family,
        edited.bold,
        edited.italic,
        first_line,
        edited.font_size_pt as f64,
        edited.char_space_pt as f64,
        edited.word_space_pt as f64,
        (edited.horizontal_scale_pct as f64 / 100.0).clamp(0.1, 10.0),
    ) as f32;
    let new_x1 = edited.bounds_pt.x0 + est_w;

    for other in all_blocks {
        if other.id == edited.id || other.deleted || other.is_new {
            continue;
        }
        let same_line = (other.baseline_pt.1 - edited.baseline_pt.1).abs()
            <= edited.font_size_pt.max(other.font_size_pt).max(8.0) * 0.5;
        if same_line
            && other.bounds_pt.x0 >= edited.bounds_pt.x1 - 2.0
            && new_x1 > other.bounds_pt.x0 + 1.5
        {
            diagnostics.warnings.push(PdfEditWarning::PotentialOverlap {
                page_index,
                block_id: edited.id,
                neighbor_block_id: other.id,
                message: format!(
                    "Văn bản dài hơn có thể chạm khối kế bên ('{}')",
                    other.original_text.chars().take(18).collect::<String>()
                ),
            });
            break;
        }
    }
}

/// Remove digital signature fields when saving an explicitly requested unsigned copy.
fn strip_digital_signatures(container: &mut PdfContainer, pages: &[PageInfo]) -> Result<()> {
    let (root_id, mut catalog) = container.catalog()?;
    let mut catalog_changed = false;

    if catalog.get(b"Perms").is_some() {
        catalog.remove(b"Perms");
        catalog_changed = true;
    }

    if let Some(acro_obj) = catalog.get(b"AcroForm").cloned() {
        let acro_ref_id = acro_obj.as_ref();
        if let Ok(CosObj::Dict(mut acro_dict)) = container.deref(&acro_obj) {
            let mut acro_changed = false;
            if acro_dict.get(b"SigFlags").is_some() {
                acro_dict.remove(b"SigFlags");
                acro_changed = true;
            }
            if let Some(fields) = acro_dict.get_array(b"Fields").map(|a| a.to_vec()) {
                let mut kept = Vec::new();
                for f in fields {
                    let is_sig = container
                        .deref(&f)
                        .ok()
                        .and_then(|o| o.as_dict().map(|d| d.get_name(b"FT") == Some(b"Sig")))
                        .unwrap_or(false);
                    if is_sig {
                        acro_changed = true;
                    } else {
                        kept.push(f);
                    }
                }
                acro_dict.set(b"Fields".to_vec(), CosObj::Array(kept));
            }
            if acro_changed {
                if let Some(aid) = acro_ref_id {
                    container.set_object(aid, CosObj::Dict(acro_dict));
                } else {
                    catalog.set(b"AcroForm".to_vec(), CosObj::Dict(acro_dict));
                    catalog_changed = true;
                }
            }
        }
    }

    if catalog_changed {
        container.set_object(root_id, CosObj::Dict(catalog));
    }

    // Remove `/FT /Sig` widget annotations from pages.
    for page in pages {
        if let Ok(CosObj::Dict(mut pdict)) = container.resolve(page.object_id) {
            if let Some(annots_obj) = pdict.get(b"Annots").cloned() {
                if let Ok(CosObj::Array(annots)) = container.deref(&annots_obj) {
                    let mut kept = Vec::new();
                    let mut removed = false;
                    for a in annots {
                        let is_sig_widget = container
                            .deref(&a)
                            .ok()
                            .and_then(|o| o.as_dict().map(|d| d.get_name(b"FT") == Some(b"Sig")))
                            .unwrap_or(false);
                        if is_sig_widget {
                            removed = true;
                        } else {
                            kept.push(a);
                        }
                    }
                    if removed {
                        pdict.set(b"Annots".to_vec(), CosObj::Array(kept));
                        container.set_object(page.object_id, CosObj::Dict(pdict));
                    }
                }
            }
        }
    }
    Ok(())
}

fn make_op(name: &[u8], operands: Vec<CosObj>) -> ContentOp {
    ContentOp::Op {
        operands,
        operator: name.to_vec(),
    }
}

fn mat_operands(m: [f64; 6]) -> Vec<CosObj> {
    m.iter().map(|&v| CosObj::Real(v)).collect()
}
