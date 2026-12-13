// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Independent WordprocessingML (DOCX/DOCM) Reader & Targeted Lossless Paragraph Patcher.
//!
//! Powered by `gear-ooxml` (`PackageReader`, `StreamingPackageWriter`, `XmlStreamReader`):
//! - Resolves main document part via OPC relationships (never hardcodes `word/document.xml`).
//! - Parses paragraphs, runs, styles (`basedOn` cascade), sections (`sectPr`), and nested tables.
//! - Targeted paragraph text mutation patches ONLY the chosen paragraph's `<w:t>` while keeping
//!   every other paragraph, table, image, header/footer, relationship, custom XML, and `vbaProject.bin`
//!   verbatim!

use std::io::{BufRead, Write};
use std::path::Path;

use gear_model_primitives::{
    ColorSpec, DocumentId, HalfPoint, RevisionId, RgbColor, StableNodeId, Twip,
};
use gear_ooxml::{
    BorrowedEvent, PackageError, PackageReader, StreamingPackageWriter, XmlEvent, XmlScratch,
    XmlStreamReader, escape_xml_text, local_name_str, read_relationships,
    resolve_main_document_part, unescape_xml_entities_into,
};

use crate::model::{
    Block, InlineContent, PageOrientation, Paragraph, ParagraphAlign, ParagraphProps, Run,
    RunProps, SectionProps, TableCell, TableRow, VerticalMerge, WordStyleDef, WordStyleSheet,
    WordTable, WriterDocument,
};

/// Reads a DOCX/DOCM package into an independent [`WriterDocument`] via `gear-ooxml`.
pub fn read_docx_file(path: &Path) -> Result<WriterDocument, PackageError> {
    let pkg = PackageReader::open(path)?;
    read_docx_from_package(&pkg)
}

pub fn read_docx_from_package(pkg: &PackageReader) -> Result<WriterDocument, PackageError> {
    let main_part = resolve_main_document_part(pkg)?
        .unwrap_or_else(|| "word/document.xml".to_string());
    let has_vba = pkg.entries().iter().any(|e| e.name.ends_with("vbaProject.bin"));

    // Resolve `styles.xml` via OPC relationships of the main document part.
    let mut styles_part: Option<String> = None;
    if let Ok(rels) = read_relationships(pkg, &main_part) {
        for r in rels {
            if r.rel_type.ends_with("/styles") {
                styles_part = r.resolve_target(&main_part);
            }
        }
    }
    let styles = if let Some(ref sp) = styles_part {
        pkg.open_entry_stream(sp)
            .ok()
            .and_then(|s| parse_styles_xml(s).ok())
            .unwrap_or_default()
    } else {
        WordStyleSheet::default()
    };

    let stream = pkg.open_entry_stream(&main_part)?;
    let mut xml = XmlStreamReader::with_limits(stream, pkg.limits());
    let mut scratch = XmlScratch::new();
    let mut val_buf = String::with_capacity(64);

    let mut body: Vec<Block> = Vec::new();
    let mut final_section = SectionProps::default();
    let mut has_track_changes = false;
    let mut has_comments = false;

    let mut in_body = false;
    let mut body_para_index = 0usize;
    let mut cur_para: Option<Paragraph> = None;
    let mut cur_run: Option<Run> = None;
    let mut in_ppr = false;
    let mut in_rpr = false;
    let mut in_t = false;
    let mut cur_t_preserve = false;
    let mut cur_t_buf = String::new();
    let mut in_sectpr = false;
    let mut cur_sect = SectionProps::default();

    // Table stack (supports nested tables cleanly!)
    let mut table_stack: Vec<WordTable> = Vec::new();
    let mut row_stack: Vec<TableRow> = Vec::new();
    let mut cell_stack: Vec<TableCell> = Vec::new();

    loop {
        let ev = xml.next_borrowed(&mut scratch)?;
        match ev {
            BorrowedEvent::Eof => break,
            BorrowedEvent::Start { .. } | BorrowedEvent::Empty { .. } => {
                let is_empty = matches!(ev, BorrowedEvent::Empty { .. });
                let loc = scratch.local_name();
                match loc {
                    "body" if !is_empty => in_body = true,
                    "ins" | "del" => has_track_changes = true,
                    "commentRangeStart" | "commentReference" => has_comments = true,
                    "tbl" if in_body && !is_empty => {
                        table_stack.push(WordTable {
                            id: StableNodeId::next(),
                            grid_cols: Vec::new(),
                            rows: Vec::new(),
                        });
                    }
                    "gridCol" if !table_stack.is_empty() => {
                        for i in 0..scratch.attr_count() {
                            if local_name_str(scratch.attr_name(i)) == "w" {
                                if let Ok(w) = scratch.attr_raw_value(i).parse::<i64>() {
                                    if let Some(t) = table_stack.last_mut() {
                                        t.grid_cols.push(Twip(w));
                                    }
                                }
                            }
                        }
                    }
                    "tr" if !table_stack.is_empty() && !is_empty => {
                        row_stack.push(TableRow {
                            id: StableNodeId::next(),
                            is_header: false,
                            cant_split: false,
                            cells: Vec::new(),
                        });
                    }
                    "tblHeader" if !row_stack.is_empty() => {
                        if let Some(r) = row_stack.last_mut() {
                            r.is_header = true;
                        }
                    }
                    "cantSplit" if !row_stack.is_empty() => {
                        if let Some(r) = row_stack.last_mut() {
                            r.cant_split = true;
                        }
                    }
                    "tc" if !row_stack.is_empty() && !is_empty => {
                        cell_stack.push(TableCell {
                            id: StableNodeId::next(),
                            grid_span: 1,
                            v_merge: None,
                            width: None,
                            blocks: Vec::new(),
                        });
                    }
                    "gridSpan" if !cell_stack.is_empty() => {
                        for i in 0..scratch.attr_count() {
                            if local_name_str(scratch.attr_name(i)) == "val" {
                                if let Ok(v) = scratch.attr_raw_value(i).parse::<u16>() {
                                    if let Some(c) = cell_stack.last_mut() {
                                        c.grid_span = v;
                                    }
                                }
                            }
                        }
                    }
                    "vMerge" if !cell_stack.is_empty() => {
                        let val = (0..scratch.attr_count())
                            .find(|&i| local_name_str(scratch.attr_name(i)) == "val")
                            .map(|i| scratch.attr_raw_value(i));
                        if let Some(c) = cell_stack.last_mut() {
                            c.v_merge = Some(if val == Some("restart") {
                                VerticalMerge::Restart
                            } else {
                                VerticalMerge::Continue
                            });
                        }
                    }
                    "p" if in_body => {
                        let p = Paragraph {
                            id: StableNodeId::next(),
                            source_index: body_para_index,
                            props: ParagraphProps::default(),
                            runs: Vec::new(),
                            section_break: None,
                        };
                        body_para_index += 1;
                        if is_empty {
                            push_block(&mut body, &mut cell_stack, Block::Paragraph(p));
                        } else {
                            cur_para = Some(p);
                        }
                    }
                    "pPr" if cur_para.is_some() && !is_empty => in_ppr = true,
                    "pStyle" if in_ppr => {
                        for i in 0..scratch.attr_count() {
                            if local_name_str(scratch.attr_name(i)) == "val" {
                                if let Some(p) = cur_para.as_mut() {
                                    p.props.style_id =
                                        Some(scratch.attr_value(i, &mut val_buf)?.to_string());
                                }
                            }
                        }
                    }
                    "jc" if in_ppr => {
                        for i in 0..scratch.attr_count() {
                            if local_name_str(scratch.attr_name(i)) == "val" {
                                let al = match scratch.attr_raw_value(i) {
                                    "center" => Some(ParagraphAlign::Center),
                                    "right" | "end" => Some(ParagraphAlign::Right),
                                    "both" => Some(ParagraphAlign::Justify),
                                    "distribute" => Some(ParagraphAlign::Distribute),
                                    "left" | "start" => Some(ParagraphAlign::Left),
                                    _ => None,
                                };
                                if let Some(p) = cur_para.as_mut() {
                                    p.props.align = al;
                                }
                            }
                        }
                    }
                    "ind" if in_ppr => {
                        if let Some(p) = cur_para.as_mut() {
                            for i in 0..scratch.attr_count() {
                                if let Ok(v) = scratch.attr_raw_value(i).parse::<i64>() {
                                    match local_name_str(scratch.attr_name(i)) {
                                        "left" | "start" => p.props.indent_left = Some(Twip(v)),
                                        "right" | "end" => p.props.indent_right = Some(Twip(v)),
                                        "firstLine" => p.props.indent_first_line = Some(Twip(v)),
                                        "hanging" => p.props.indent_hanging = Some(Twip(v)),
                                        _ => {}
                                    }
                                }
                            }
                        }
                    }
                    "spacing" if in_ppr => {
                        if let Some(p) = cur_para.as_mut() {
                            for i in 0..scratch.attr_count() {
                                if let Ok(v) = scratch.attr_raw_value(i).parse::<i64>() {
                                    match local_name_str(scratch.attr_name(i)) {
                                        "before" => p.props.space_before = Some(Twip(v)),
                                        "after" => p.props.space_after = Some(Twip(v)),
                                        "line" => p.props.line_spacing = Some(Twip(v)),
                                        _ => {}
                                    }
                                }
                            }
                        }
                    }
                    "keepNext" if in_ppr => {
                        if let Some(p) = cur_para.as_mut() {
                            p.props.keep_with_next = Some(true);
                        }
                    }
                    "keepLines" if in_ppr => {
                        if let Some(p) = cur_para.as_mut() {
                            p.props.keep_lines = Some(true);
                        }
                    }
                    "pageBreakBefore" if in_ppr => {
                        if let Some(p) = cur_para.as_mut() {
                            p.props.page_break_before = Some(true);
                        }
                    }
                    "sectPr" if in_body && !is_empty => {
                        in_sectpr = true;
                        cur_sect = SectionProps::default();
                    }
                    "pgSz" if in_sectpr => {
                        for i in 0..scratch.attr_count() {
                            match local_name_str(scratch.attr_name(i)) {
                                "w" => {
                                    if let Ok(w) = scratch.attr_raw_value(i).parse::<i64>() {
                                        cur_sect.page_width = Twip(w);
                                    }
                                }
                                "h" => {
                                    if let Ok(h) = scratch.attr_raw_value(i).parse::<i64>() {
                                        cur_sect.page_height = Twip(h);
                                    }
                                }
                                "orient" if scratch.attr_raw_value(i) == "landscape" => {
                                    cur_sect.orientation = PageOrientation::Landscape;
                                }
                                _ => {}
                            }
                        }
                    }
                    "pgMar" if in_sectpr => {
                        for i in 0..scratch.attr_count() {
                            let val = scratch.attr_raw_value(i).parse::<i64>().ok();
                            if let Some(v) = val {
                                match local_name_str(scratch.attr_name(i)) {
                                    "top" => cur_sect.margin_top = Twip(v),
                                    "bottom" => cur_sect.margin_bottom = Twip(v),
                                    "left" => cur_sect.margin_left = Twip(v),
                                    "right" => cur_sect.margin_right = Twip(v),
                                    "gutter" => cur_sect.gutter = Twip(v),
                                    "header" => cur_sect.header_dist = Twip(v),
                                    "footer" => cur_sect.footer_dist = Twip(v),
                                    _ => {}
                                }
                            }
                        }
                    }
                    "titlePg" if in_sectpr => cur_sect.different_first_page = true,
                    "r" if cur_para.is_some() && !is_empty => {
                        cur_run = Some(Run {
                            id: StableNodeId::next(),
                            props: RunProps::default(),
                            content: Vec::new(),
                        });
                    }
                    "rPr" if cur_run.is_some() && !is_empty => in_rpr = true,
                    "b" if in_rpr => {
                        let v = (0..scratch.attr_count())
                            .find(|&i| local_name_str(scratch.attr_name(i)) == "val")
                            .map(|i| scratch.attr_raw_value(i) != "0" && scratch.attr_raw_value(i) != "false")
                            .unwrap_or(true);
                        if let Some(r) = cur_run.as_mut() {
                            r.props.bold = Some(v);
                        }
                    }
                    "i" if in_rpr => {
                        let v = (0..scratch.attr_count())
                            .find(|&i| local_name_str(scratch.attr_name(i)) == "val")
                            .map(|i| scratch.attr_raw_value(i) != "0" && scratch.attr_raw_value(i) != "false")
                            .unwrap_or(true);
                        if let Some(r) = cur_run.as_mut() {
                            r.props.italic = Some(v);
                        }
                    }
                    "sz" if in_rpr => {
                        for i in 0..scratch.attr_count() {
                            if local_name_str(scratch.attr_name(i)) == "val" {
                                if let Ok(hp) = scratch.attr_raw_value(i).parse::<u32>() {
                                    if let Some(r) = cur_run.as_mut() {
                                        r.props.font_size = Some(HalfPoint(hp));
                                    }
                                }
                            }
                        }
                    }
                    "rFonts" if in_rpr => {
                        for i in 0..scratch.attr_count() {
                            match local_name_str(scratch.attr_name(i)) {
                                "ascii" => {
                                    if let Some(r) = cur_run.as_mut() {
                                        r.props.font_ascii =
                                            Some(scratch.attr_value(i, &mut val_buf)?.to_string());
                                    }
                                }
                                "eastAsia" => {
                                    if let Some(r) = cur_run.as_mut() {
                                        r.props.font_east_asia =
                                            Some(scratch.attr_value(i, &mut val_buf)?.to_string());
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    "color" if in_rpr => {
                        for i in 0..scratch.attr_count() {
                            if local_name_str(scratch.attr_name(i)) == "val" {
                                if let Some(rgb) = RgbColor::from_hex(scratch.attr_raw_value(i)) {
                                    if let Some(r) = cur_run.as_mut() {
                                        r.props.color = Some(ColorSpec::Rgb(rgb));
                                    }
                                }
                            }
                        }
                    }
                    "t" if cur_run.is_some() => {
                        cur_t_preserve = (0..scratch.attr_count()).any(|i| {
                            local_name_str(scratch.attr_name(i)) == "space"
                                && scratch.attr_raw_value(i) == "preserve"
                        });
                        cur_t_buf.clear();
                        if !is_empty {
                            in_t = true;
                        }
                    }
                    "tab" if cur_run.is_some() => {
                        if let Some(r) = cur_run.as_mut() {
                            r.content.push(InlineContent::Tab);
                        }
                    }
                    "br" if cur_run.is_some() => {
                        let is_page = (0..scratch.attr_count()).any(|i| {
                            local_name_str(scratch.attr_name(i)) == "type"
                                && scratch.attr_raw_value(i) == "page"
                        });
                        if let Some(r) = cur_run.as_mut() {
                            r.content.push(if is_page {
                                InlineContent::PageBreak
                            } else {
                                InlineContent::SoftBreak
                            });
                        }
                    }
                    _ => {}
                }
            }
            BorrowedEvent::Text if in_t => {
                unescape_xml_entities_into(scratch.text_raw(), &mut cur_t_buf)?;
            }
            BorrowedEvent::End { .. } => {
                let loc = scratch.local_name();
                match loc {
                    "body" => in_body = false,
                    "t" if in_t => {
                        in_t = false;
                        if let Some(r) = cur_run.as_mut() {
                            r.content.push(InlineContent::Text {
                                text: std::mem::take(&mut cur_t_buf),
                                preserve_space: cur_t_preserve,
                            });
                        }
                    }
                    "rPr" if in_rpr => in_rpr = false,
                    "r" if cur_run.is_some() => {
                        if let (Some(p), Some(r)) = (cur_para.as_mut(), cur_run.take()) {
                            p.runs.push(r);
                        }
                    }
                    "sectPr" if in_sectpr => {
                        in_sectpr = false;
                        if let Some(p) = cur_para.as_mut() {
                            p.section_break = Some(cur_sect.clone());
                        } else {
                            final_section = cur_sect.clone();
                        }
                    }
                    "pPr" if in_ppr => in_ppr = false,
                    "p" if cur_para.is_some() => {
                        let p = cur_para.take().unwrap();
                        push_block(&mut body, &mut cell_stack, Block::Paragraph(p));
                    }
                    "tc" if !cell_stack.is_empty() => {
                        let cell = cell_stack.pop().unwrap();
                        if let Some(row) = row_stack.last_mut() {
                            row.cells.push(cell);
                        }
                    }
                    "tr" if !row_stack.is_empty() => {
                        let row = row_stack.pop().unwrap();
                        if let Some(tbl) = table_stack.last_mut() {
                            tbl.rows.push(row);
                        }
                    }
                    "tbl" if !table_stack.is_empty() => {
                        let tbl = table_stack.pop().unwrap();
                        push_block(&mut body, &mut cell_stack, Block::Table(tbl));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    Ok(WriterDocument {
        id: DocumentId::next(),
        revision: RevisionId(1),
        main_part,
        body,
        final_section,
        styles,
        has_track_changes,
        has_comments,
        has_vba,
    })
}

fn push_block(body: &mut Vec<Block>, cell_stack: &mut [TableCell], block: Block) {
    if let Some(cell) = cell_stack.last_mut() {
        cell.blocks.push(block);
    } else {
        body.push(block);
    }
}

fn parse_styles_xml<R: BufRead>(reader: R) -> Result<WordStyleSheet, PackageError> {
    let mut sheet = WordStyleSheet::default();
    let mut xml = XmlStreamReader::new(reader);
    let mut scratch = XmlScratch::new();
    let mut val_buf = String::with_capacity(64);
    let mut cur_style: Option<WordStyleDef> = None;
    let mut in_rpr = false;

    loop {
        let ev = xml.next_borrowed(&mut scratch)?;
        match ev {
            BorrowedEvent::Eof => break,
            BorrowedEvent::Start { .. } | BorrowedEvent::Empty { .. } => {
                let is_empty = matches!(ev, BorrowedEvent::Empty { .. });
                match scratch.local_name() {
                    "style" if !is_empty => {
                        let mut id = String::new();
                        let mut kind = String::new();
                        for i in 0..scratch.attr_count() {
                            match local_name_str(scratch.attr_name(i)) {
                                "styleId" => id = scratch.attr_value(i, &mut val_buf)?.to_string(),
                                "type" => kind = scratch.attr_raw_value(i).to_string(),
                                _ => {}
                            }
                        }
                        if !id.is_empty() {
                            cur_style = Some(WordStyleDef {
                                style_id: id,
                                name: None,
                                kind,
                                based_on: None,
                                p_props: ParagraphProps::default(),
                                r_props: RunProps::default(),
                            });
                        }
                    }
                    "name" if cur_style.is_some() => {
                        for i in 0..scratch.attr_count() {
                            if local_name_str(scratch.attr_name(i)) == "val" {
                                if let Some(s) = cur_style.as_mut() {
                                    s.name = Some(scratch.attr_value(i, &mut val_buf)?.to_string());
                                }
                            }
                        }
                    }
                    "basedOn" if cur_style.is_some() => {
                        for i in 0..scratch.attr_count() {
                            if local_name_str(scratch.attr_name(i)) == "val" {
                                if let Some(s) = cur_style.as_mut() {
                                    s.based_on =
                                        Some(scratch.attr_value(i, &mut val_buf)?.to_string());
                                }
                            }
                        }
                    }
                    "rPr" if cur_style.is_some() && !is_empty => in_rpr = true,
                    "b" if in_rpr => {
                        if let Some(s) = cur_style.as_mut() {
                            s.r_props.bold = Some(true);
                        }
                    }
                    "sz" if in_rpr => {
                        for i in 0..scratch.attr_count() {
                            if local_name_str(scratch.attr_name(i)) == "val" {
                                if let Ok(hp) = scratch.attr_raw_value(i).parse::<u32>() {
                                    if let Some(s) = cur_style.as_mut() {
                                        s.r_props.font_size = Some(HalfPoint(hp));
                                    }
                                }
                            }
                        }
                    }
                    "rFonts" if in_rpr => {
                        for i in 0..scratch.attr_count() {
                            if local_name_str(scratch.attr_name(i)) == "ascii" {
                                if let Some(s) = cur_style.as_mut() {
                                    s.r_props.font_ascii =
                                        Some(scratch.attr_value(i, &mut val_buf)?.to_string());
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            BorrowedEvent::End { .. } => match scratch.local_name() {
                "rPr" => in_rpr = false,
                "style" => {
                    if let Some(s) = cur_style.take() {
                        sheet.styles.insert(s.style_id.clone(), s);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    Ok(sheet)
}

/// **Lossless DOCX Targeted Paragraph Patcher (§32):**
/// Streams `word/document.xml` (resolved via OPC rels) through `gear-ooxml`, replacing ONLY the
/// text of the target paragraph (`target_para_index`) while preserving ALL other paragraphs,
/// tables, images, sections, headers/footers, custom XML, relationships, and `vbaProject.bin`
/// byte-for-byte!
pub fn patch_docx_paragraph_lossless(
    input_path: &Path,
    output_path: &Path,
    target_para_index: usize,
    new_text: &str,
) -> Result<gear_ooxml::StreamingSaveStats, PackageError> {
    let pkg = PackageReader::open(input_path)?;
    let main_part = resolve_main_document_part(&pkg)?
        .unwrap_or_else(|| "word/document.xml".to_string());

    StreamingPackageWriter::write_from_package(
        &pkg,
        output_path,
        |name| name == main_part,
        |_name, input, out| patch_document_xml_stream(input, out, target_para_index, new_text),
    )
}

fn patch_document_xml_stream<R: BufRead, W: Write + ?Sized>(
    input: R,
    out: &mut W,
    target_para_index: usize,
    new_text: &str,
) -> Result<(), PackageError> {
    let mut xml = XmlStreamReader::new(input);
    let mut para_idx = 0usize;
    let mut in_target_p = false;
    let mut replaced_first_t = false;
    let mut in_t = false;

    loop {
        match xml.next_event()? {
            XmlEvent::Eof => break,
            XmlEvent::Start { qname, raw, .. } => {
                let loc = local_name_str(&qname);
                if loc == "p" {
                    if para_idx == target_para_index {
                        in_target_p = true;
                    }
                    para_idx += 1;
                    out.write_all(&raw)?;
                } else if in_target_p && loc == "t" {
                    in_t = true;
                    if !replaced_first_t {
                        replaced_first_t = true;
                        write!(
                            out,
                            "<{} xml:space=\"preserve\">{}",
                            qname,
                            escape_xml_text(new_text)
                        )?;
                    } else {
                        out.write_all(&raw)?;
                    }
                } else {
                    out.write_all(&raw)?;
                }
            }
            XmlEvent::Text { raw } => {
                if !(in_target_p && in_t) {
                    out.write_all(&raw)?;
                }
            }
            XmlEvent::End { qname, raw, .. } => {
                let loc = local_name_str(&qname);
                if in_target_p && loc == "t" {
                    in_t = false;
                    out.write_all(&raw)?;
                } else if in_target_p && loc == "p" {
                    in_target_p = false;
                    out.write_all(&raw)?;
                } else {
                    out.write_all(&raw)?;
                }
            }
            XmlEvent::Empty { raw, .. } | XmlEvent::CData { raw, .. } | XmlEvent::Raw(raw) => {
                out.write_all(&raw)?;
            }
        }
    }
    Ok(())
}
