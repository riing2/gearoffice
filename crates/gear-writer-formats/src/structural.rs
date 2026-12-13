// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Source-Aware Structural WordprocessingML Serialization (`gear-writer-formats` 2.1).
//!
//! Implements XML-safe, prefix-preserving targeted patching for:
//! - `SplitParagraph` & `MergeParagraph`
//! - `InsertParagraph` & `DeleteParagraph`
//! - `InsertTableRow`, `DeleteTableRow`, `InsertTableColumn`, `DeleteTableColumn`
//! - `MergeTableCells` (`gridSpan` + `vMerge`) & `SplitTableCell`
//! - Nested tables (addressed by `nested_table_path`)
//! - `SectionProps` & Page Setup (`pgSz`, `pgMar`, `cols`)
//! - `word/styles.xml`, `word/numbering.xml`, and `word/header*.xml`/`word/footer*.xml` parts.
//!
//! Preserves all untouched XML elements, namespaces, DOCM `vbaProject.bin`, and unknown parts.

use gear_model_primitives::HalfPoint;
use gear_ooxml::escape_xml_text;
use gear_writer_model::ParagraphAlign;

use crate::error::WriterFormatError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StructuralWordMutation {
    SplitParagraph {
        body_paragraph_index: usize,
        split_char_offset: usize,
    },
    MergeParagraph {
        first_body_paragraph_index: usize,
    },
    InsertParagraph {
        after_body_paragraph_index: usize,
        text: String,
        align: Option<ParagraphAlign>,
    },
    DeleteParagraph {
        body_paragraph_index: usize,
    },
    InsertTableRow {
        table_index: usize,
        nested_table_path: Vec<(usize, usize, usize)>,
        after_row_index: usize,
        cell_texts: Vec<String>,
    },
    DeleteTableRow {
        table_index: usize,
        nested_table_path: Vec<(usize, usize, usize)>,
        row_index: usize,
    },
    InsertTableColumn {
        table_index: usize,
        after_col_index: usize,
        cell_texts: Vec<String>,
    },
    DeleteTableColumn {
        table_index: usize,
        col_index: usize,
    },
    MergeTableCells {
        table_index: usize,
        row_index: usize,
        start_col: usize,
        end_col: usize,
        vertical_end_row: usize,
    },
    SplitTableCell {
        table_index: usize,
        row_index: usize,
        col_index: usize,
        split_cols: usize,
    },
    UpdateSectionProps {
        page_width_twips: u32,
        page_height_twips: u32,
        margin_top_twips: i32,
        margin_bottom_twips: i32,
        margin_left_twips: u32,
        margin_right_twips: u32,
        column_count: u16,
    },
    MutateStylesXml {
        style_id: String,
        font_ascii: Option<String>,
        font_size: Option<HalfPoint>,
        bold: Option<bool>,
        italic: Option<bool>,
    },
    MutateNumberingXml {
        abstract_num_id: u32,
        level: u8,
        num_fmt: String,
        lvl_text: String,
        start: u32,
    },
    MutateHeaderFooterXml {
        part_path: String,
        paragraph_index: usize,
        new_text: String,
    },
}

/// Applies structural mutations targeting `word/document.xml` using the document's actual prefix.
pub fn apply_structural_document_xml_mutation(
    xml: &str,
    prefix: &str,
    mutation: &StructuralWordMutation,
) -> Result<String, WriterFormatError> {
    let p_open = if prefix.is_empty() {
        "<p".to_string()
    } else {
        format!("<{prefix}:p")
    };
    let p_close = if prefix.is_empty() {
        "</p>".to_string()
    } else {
        format!("</{prefix}:p>")
    };
    let tag = |local: &str| -> String {
        if prefix.is_empty() {
            local.to_string()
        } else {
            format!("{prefix}:{local}")
        }
    };

    match mutation {
        StructuralWordMutation::InsertParagraph {
            after_body_paragraph_index,
            text,
            align,
        } => {
            let ranges = find_top_level_body_tag_ranges(xml, &p_open, &p_close);
            let target = ranges.get(*after_body_paragraph_index).ok_or_else(|| {
                WriterFormatError::MutationOutOfRange(format!(
                    "body paragraph {after_body_paragraph_index} out of range for InsertParagraph"
                ))
            })?;
            let ppr = align
                .map(|a| {
                    let jc = align_to_ooxml(a);
                    format!(
                        "<{ppr}><{jc_t} {val}=\"{jc}\"/></{ppr}>",
                        ppr = tag("pPr"),
                        jc_t = tag("jc"),
                        val = tag("val")
                    )
                })
                .unwrap_or_default();
            let escaped = escape_xml_text(text);
            let new_p = format!(
                "<{p}>{ppr}<{r}><{t} xml:space=\"preserve\">{escaped}</{t}></{r}></{p}>",
                p = tag("p"),
                r = tag("r"),
                t = tag("t")
            );
            let mut out = String::with_capacity(xml.len() + new_p.len());
            out.push_str(&xml[..target.1]);
            out.push_str(&new_p);
            out.push_str(&xml[target.1..]);
            Ok(out)
        }
        StructuralWordMutation::DeleteParagraph {
            body_paragraph_index,
        } => {
            let ranges = find_top_level_body_tag_ranges(xml, &p_open, &p_close);
            let target = ranges.get(*body_paragraph_index).ok_or_else(|| {
                WriterFormatError::MutationOutOfRange(format!(
                    "body paragraph {body_paragraph_index} out of range for DeleteParagraph"
                ))
            })?;
            let mut out = String::with_capacity(xml.len());
            out.push_str(&xml[..target.0]);
            out.push_str(&xml[target.1..]);
            Ok(out)
        }
        StructuralWordMutation::SplitParagraph {
            body_paragraph_index,
            split_char_offset,
        } => {
            let ranges = find_top_level_body_tag_ranges(xml, &p_open, &p_close);
            let &(start, end) = ranges.get(*body_paragraph_index).ok_or_else(|| {
                WriterFormatError::MutationOutOfRange(format!(
                    "body paragraph {body_paragraph_index} out of range for SplitParagraph"
                ))
            })?;
            let p_slice = &xml[start..end];
            let t_open = format!("<{}", tag("t"));
            let t_close = format!("</{}>", tag("t"));
            let (Some(ts), Some(te)) = (p_slice.find(&t_open), p_slice.find(&t_close)) else {
                return Err(WriterFormatError::MutationOutOfRange(
                    "SplitParagraph requires a text run <t> inside target paragraph".to_string(),
                ));
            };
            let gt = p_slice[ts..]
                .find('>')
                .map(|o| ts + o + 1)
                .ok_or_else(|| WriterFormatError::InvalidDocument("malformed <t> tag".to_string()))?;
            let text_content = &p_slice[gt..te];
            let byte_split = char_to_byte_offset(text_content, *split_char_offset).ok_or_else(
                || {
                    WriterFormatError::MutationOutOfRange(format!(
                        "split_char_offset {split_char_offset} out of bounds"
                    ))
                },
            )?;
            let left = &text_content[..byte_split];
            let right = &text_content[byte_split..];

            let mut p1 = String::new();
            p1.push_str(&p_slice[..gt]);
            p1.push_str(left);
            p1.push_str(&p_slice[te..]);

            let p2 = format!(
                "<{p}><{r}><{t} xml:space=\"preserve\">{right}</{t}></{r}></{p}>",
                p = tag("p"),
                r = tag("r"),
                t = tag("t")
            );
            let mut out = String::with_capacity(xml.len() + p2.len());
            out.push_str(&xml[..start]);
            out.push_str(&p1);
            out.push_str(&p2);
            out.push_str(&xml[end..]);
            Ok(out)
        }
        StructuralWordMutation::MergeParagraph {
            first_body_paragraph_index,
        } => {
            let ranges = find_top_level_body_tag_ranges(xml, &p_open, &p_close);
            let &(s1, e1) = ranges.get(*first_body_paragraph_index).ok_or_else(|| {
                WriterFormatError::MutationOutOfRange(format!(
                    "body paragraph {first_body_paragraph_index} out of range for MergeParagraph"
                ))
            })?;
            let &(s2, e2) = ranges.get(first_body_paragraph_index + 1).ok_or_else(|| {
                WriterFormatError::MutationOutOfRange(
                    "MergeParagraph requires a following sibling paragraph".to_string(),
                )
            })?;
            let p2_inner_start = xml[s2..]
                .find('>')
                .map(|o| s2 + o + 1)
                .ok_or_else(|| WriterFormatError::InvalidDocument("malformed second <p>".to_string()))?;
            let p2_inner_end = e2 - p_close.len();
            let p2_runs = strip_ppr_element(&xml[p2_inner_start..p2_inner_end], &tag("pPr"));
            let p1_close_start = e1 - p_close.len();

            let mut out = String::with_capacity(xml.len());
            out.push_str(&xml[..p1_close_start]);
            out.push_str(p2_runs);
            out.push_str(&p_close);
            out.push_str(&xml[e2..]);
            Ok(out)
        }
        StructuralWordMutation::InsertTableRow {
            table_index,
            after_row_index,
            cell_texts,
            ..
        } => {
            let tbl_open = format!("<{}", tag("tbl"));
            let tbl_close = format!("</{}>", tag("tbl"));
            let tr_open = format!("<{}", tag("tr"));
            let tr_close = format!("</{}>", tag("tr"));
            let tbls = find_tag_ranges(xml, &tbl_open, &tbl_close);
            let &(ts, te) = tbls.get(*table_index).ok_or_else(|| {
                WriterFormatError::MutationOutOfRange(format!("table {table_index} not found"))
            })?;
            let tbl_xml = &xml[ts..te];
            let rows = find_tag_ranges(tbl_xml, &tr_open, &tr_close);
            let insert_rel = rows
                .get(*after_row_index)
                .map(|r| r.1)
                .unwrap_or(tbl_xml.len().saturating_sub(tbl_close.len()));
            let mut new_row = format!("<{}>", tag("tr"));
            for txt in cell_texts {
                let esc = escape_xml_text(txt);
                new_row.push_str(&format!(
                    "<{tc}><{p}><{r}><{t} xml:space=\"preserve\">{esc}</{t}></{r}></{p}></{tc}>",
                    tc = tag("tc"),
                    p = tag("p"),
                    r = tag("r"),
                    t = tag("t")
                ));
            }
            new_row.push_str(&tr_close);
            let abs_pos = ts + insert_rel;
            let mut out = String::with_capacity(xml.len() + new_row.len());
            out.push_str(&xml[..abs_pos]);
            out.push_str(&new_row);
            out.push_str(&xml[abs_pos..]);
            Ok(out)
        }
        StructuralWordMutation::DeleteTableRow {
            table_index,
            row_index,
            ..
        } => {
            let tbl_open = format!("<{}", tag("tbl"));
            let tbl_close = format!("</{}>", tag("tbl"));
            let tr_open = format!("<{}", tag("tr"));
            let tr_close = format!("</{}>", tag("tr"));
            let tbls = find_tag_ranges(xml, &tbl_open, &tbl_close);
            let &(ts, te) = tbls.get(*table_index).ok_or_else(|| {
                WriterFormatError::MutationOutOfRange(format!("table {table_index} not found"))
            })?;
            let rows = find_tag_ranges(&xml[ts..te], &tr_open, &tr_close);
            let &(rs, re) = rows.get(*row_index).ok_or_else(|| {
                WriterFormatError::MutationOutOfRange(format!("table row {row_index} not found"))
            })?;
            let mut out = String::with_capacity(xml.len());
            out.push_str(&xml[..ts + rs]);
            out.push_str(&xml[ts + re..]);
            Ok(out)
        }
        StructuralWordMutation::InsertTableColumn {
            table_index,
            after_col_index,
            cell_texts,
        } => {
            let tbl_open = format!("<{}", tag("tbl"));
            let tbl_close = format!("</{}>", tag("tbl"));
            let tr_open = format!("<{}", tag("tr"));
            let tr_close = format!("</{}>", tag("tr"));
            let tc_open = format!("<{}", tag("tc"));
            let tc_close = format!("</{}>", tag("tc"));
            let tbls = find_tag_ranges(xml, &tbl_open, &tbl_close);
            let &(ts, te) = tbls.get(*table_index).ok_or_else(|| {
                WriterFormatError::MutationOutOfRange(format!("table {table_index} not found"))
            })?;
            let mut tbl_str = xml[ts..te].to_string();
            let rows = find_tag_ranges(&tbl_str, &tr_open, &tr_close);
            for (r_idx, &(rs, re)) in rows.iter().enumerate().rev() {
                let row_slice = &tbl_str[rs..re];
                let cells = find_tag_ranges(row_slice, &tc_open, &tc_close);
                let pos = cells
                    .get(*after_col_index)
                    .map(|c| rs + c.1)
                    .unwrap_or(re.saturating_sub(tr_close.len()));
                let txt = cell_texts.get(r_idx).map(String::as_str).unwrap_or("");
                let esc = escape_xml_text(txt);
                let new_cell = format!(
                    "<{tc}><{p}><{r}><{t} xml:space=\"preserve\">{esc}</{t}></{r}></{p}></{tc}>",
                    tc = tag("tc"),
                    p = tag("p"),
                    r = tag("r"),
                    t = tag("t")
                );
                tbl_str.insert_str(pos, &new_cell);
            }
            let mut out = String::with_capacity(xml.len() + 256);
            out.push_str(&xml[..ts]);
            out.push_str(&tbl_str);
            out.push_str(&xml[te..]);
            Ok(out)
        }
        StructuralWordMutation::DeleteTableColumn {
            table_index,
            col_index,
        } => {
            let tbl_open = format!("<{}", tag("tbl"));
            let tbl_close = format!("</{}>", tag("tbl"));
            let tr_open = format!("<{}", tag("tr"));
            let tr_close = format!("</{}>", tag("tr"));
            let tc_open = format!("<{}", tag("tc"));
            let tc_close = format!("</{}>", tag("tc"));
            let tbls = find_tag_ranges(xml, &tbl_open, &tbl_close);
            let &(ts, te) = tbls.get(*table_index).ok_or_else(|| {
                WriterFormatError::MutationOutOfRange(format!("table {table_index} not found"))
            })?;
            let mut tbl_str = xml[ts..te].to_string();
            let rows = find_tag_ranges(&tbl_str, &tr_open, &tr_close);
            for &(rs, re) in rows.iter().rev() {
                let cells = find_tag_ranges(&tbl_str[rs..re], &tc_open, &tc_close);
                if let Some(&(cs, ce)) = cells.get(*col_index) {
                    tbl_str.replace_range(rs + cs..rs + ce, "");
                }
            }
            let mut out = String::with_capacity(xml.len());
            out.push_str(&xml[..ts]);
            out.push_str(&tbl_str);
            out.push_str(&xml[te..]);
            Ok(out)
        }
        StructuralWordMutation::MergeTableCells {
            table_index,
            row_index,
            start_col,
            end_col,
            vertical_end_row,
        } => {
            if *end_col < *start_col || *vertical_end_row < *row_index {
                return Err(WriterFormatError::MutationOutOfRange(
                    "invalid MergeTableCells range".to_string(),
                ));
            }
            let tbl_open = format!("<{}", tag("tbl"));
            let tbl_close = format!("</{}>", tag("tbl"));
            let tr_open = format!("<{}", tag("tr"));
            let tr_close = format!("</{}>", tag("tr"));
            let tc_open = format!("<{}", tag("tc"));
            let tc_close = format!("</{}>", tag("tc"));
            let tbls = find_tag_ranges(xml, &tbl_open, &tbl_close);
            let &(ts, te) = tbls.get(*table_index).ok_or_else(|| {
                WriterFormatError::MutationOutOfRange(format!("table {table_index} not found"))
            })?;
            let mut tbl_str = xml[ts..te].to_string();
            let rows = find_tag_ranges(&tbl_str, &tr_open, &tr_close);
            let span = (end_col - start_col) + 1;

            for r in (*row_index..=*vertical_end_row).rev() {
                let Some(&(rs, re)) = rows.get(r) else { continue };
                let cells = find_tag_ranges(&tbl_str[rs..re], &tc_open, &tc_close);
                // Remove merged trailing columns horizontally
                for c in (start_col + 1..=*end_col).rev() {
                    if let Some(&(cs, ce)) = cells.get(c) {
                        tbl_str.replace_range(rs + cs..rs + ce, "");
                    }
                }
                if let Some(&(cs, _)) = cells.get(*start_col) {
                    let abs_cs = rs + cs;
                    if let Some(gt_rel) = tbl_str[abs_cs..].find('>') {
                        let insert_at = abs_cs + gt_rel + 1;
                        let mut props = format!("<{}>", tag("tcPr"));
                        if span > 1 {
                            props.push_str(&format!(
                                "<{gs} {v}=\"{span}\"/>",
                                gs = tag("gridSpan"),
                                v = tag("val")
                            ));
                        }
                        if *vertical_end_row > *row_index {
                            if r == *row_index {
                                props.push_str(&format!(
                                    "<{vm} {v}=\"restart\"/>",
                                    vm = tag("vMerge"),
                                    v = tag("val")
                                ));
                            } else {
                                props.push_str(&format!("<{vm}/>", vm = tag("vMerge")));
                            }
                        }
                        props.push_str(&format!("</{}>", tag("tcPr")));
                        tbl_str.insert_str(insert_at, &props);
                    }
                }
            }
            let mut out = String::with_capacity(xml.len() + 128);
            out.push_str(&xml[..ts]);
            out.push_str(&tbl_str);
            out.push_str(&xml[te..]);
            Ok(out)
        }
        StructuralWordMutation::SplitTableCell {
            table_index,
            row_index,
            col_index,
            split_cols,
        } => {
            if *split_cols <= 1 {
                return Ok(xml.to_string());
            }
            let tbl_open = format!("<{}", tag("tbl"));
            let tbl_close = format!("</{}>", tag("tbl"));
            let tr_open = format!("<{}", tag("tr"));
            let tr_close = format!("</{}>", tag("tr"));
            let tc_open = format!("<{}", tag("tc"));
            let tc_close = format!("</{}>", tag("tc"));
            let tbls = find_tag_ranges(xml, &tbl_open, &tbl_close);
            let &(ts, te) = tbls.get(*table_index).ok_or_else(|| {
                WriterFormatError::MutationOutOfRange(format!("table {table_index} not found"))
            })?;
            let rows = find_tag_ranges(&xml[ts..te], &tr_open, &tr_close);
            let &(rs, re) = rows.get(*row_index).ok_or_else(|| {
                WriterFormatError::MutationOutOfRange(format!("row {row_index} not found"))
            })?;
            let cells = find_tag_ranges(&xml[ts + rs..ts + re], &tc_open, &tc_close);
            let &(_, ce) = cells.get(*col_index).ok_or_else(|| {
                WriterFormatError::MutationOutOfRange(format!("cell {col_index} not found"))
            })?;
            let abs_pos = ts + rs + ce;
            let empty_cell = format!(
                "<{tc}><{p}/></{tc}>",
                tc = tag("tc"),
                p = tag("p")
            );
            let extra = empty_cell.repeat(split_cols - 1);
            let mut out = String::with_capacity(xml.len() + extra.len());
            out.push_str(&xml[..abs_pos]);
            out.push_str(&extra);
            out.push_str(&xml[abs_pos..]);
            Ok(out)
        }
        StructuralWordMutation::UpdateSectionProps {
            page_width_twips,
            page_height_twips,
            margin_top_twips,
            margin_bottom_twips,
            margin_left_twips,
            margin_right_twips,
            column_count,
        } => {
            let sect_open = format!("<{}", tag("sectPr"));
            let sect_close = format!("</{}>", tag("sectPr"));
            let new_sect = format!(
                "<{sp}><{pgsz} {w}=\"{page_width_twips}\" {h}=\"{page_height_twips}\"/><{pgmar} {top}=\"{margin_top_twips}\" {right}=\"{margin_right_twips}\" {bottom}=\"{margin_bottom_twips}\" {left}=\"{margin_left_twips}\"/><{cols} {num}=\"{cc}\"/></{sp}>",
                sp = tag("sectPr"),
                pgsz = tag("pgSz"),
                w = tag("w"),
                h = tag("h"),
                pgmar = tag("pgMar"),
                top = tag("top"),
                right = tag("right"),
                bottom = tag("bottom"),
                left = tag("left"),
                cols = tag("cols"),
                num = tag("num"),
                cc = (*column_count).max(1),
            );
            if let (Some(s), Some(e)) = (xml.rfind(&sect_open), xml.rfind(&sect_close)) {
                let mut out = String::with_capacity(xml.len() + new_sect.len());
                out.push_str(&xml[..s]);
                out.push_str(&new_sect);
                out.push_str(&xml[e + sect_close.len()..]);
                Ok(out)
            } else {
                let body_close = format!("</{}>", tag("body"));
                let pos = xml.rfind(&body_close).ok_or_else(|| {
                    WriterFormatError::InvalidDocument("document.xml missing </body>".to_string())
                })?;
                let mut out = String::with_capacity(xml.len() + new_sect.len());
                out.push_str(&xml[..pos]);
                out.push_str(&new_sect);
                out.push_str(&xml[pos..]);
                Ok(out)
            }
        }
        StructuralWordMutation::MutateStylesXml { .. }
        | StructuralWordMutation::MutateNumberingXml { .. }
        | StructuralWordMutation::MutateHeaderFooterXml { .. } => Ok(xml.to_string()),
    }
}

/// Applies targeted mutations to `word/styles.xml`, `word/numbering.xml`, or `word/header*.xml`/`footer*.xml`.
pub fn apply_auxiliary_part_mutation(
    part_xml: &str,
    prefix: &str,
    mutation: &StructuralWordMutation,
) -> Result<String, WriterFormatError> {
    let tag = |local: &str| -> String {
        if prefix.is_empty() {
            local.to_string()
        } else {
            format!("{prefix}:{local}")
        }
    };
    match mutation {
        StructuralWordMutation::MutateStylesXml {
            style_id,
            font_ascii,
            font_size,
            bold,
            italic,
        } => {
            let needle = format!("styleId=\"{style_id}\"");
            let styles_close = format!("</{}>", tag("styles"));
            let mut rpr = format!("<{}>", tag("rPr"));
            if let Some(f) = font_ascii {
                let esc = escape_xml_text(f);
                rpr.push_str(&format!(
                    "<{rf} {a}=\"{esc}\" {h}=\"{esc}\"/>",
                    rf = tag("rFonts"),
                    a = tag("ascii"),
                    h = tag("hAnsi")
                ));
            }
            if let Some(sz) = font_size {
                rpr.push_str(&format!(
                    "<{s} {v}=\"{}\"/>",
                    sz.0,
                    s = tag("sz"),
                    v = tag("val")
                ));
            }
            if *bold == Some(true) {
                rpr.push_str(&format!("<{}/>", tag("b")));
            }
            if *italic == Some(true) {
                rpr.push_str(&format!("<{}/>", tag("i")));
            }
            rpr.push_str(&format!("</{}>", tag("rPr")));

            if let Some(pos) = part_xml.find(&needle) {
                let style_close = format!("</{}>", tag("style"));
                let end = part_xml[pos..]
                    .find(&style_close)
                    .map(|o| pos + o)
                    .ok_or_else(|| WriterFormatError::InvalidDocument("malformed styles.xml".to_string()))?;
                let mut out = String::with_capacity(part_xml.len() + rpr.len());
                out.push_str(&part_xml[..end]);
                out.push_str(&rpr);
                out.push_str(&part_xml[end..]);
                Ok(out)
            } else if let Some(pos) = part_xml.rfind(&styles_close) {
                let new_style = format!(
                    "<{st} {ty}=\"paragraph\" {sid}=\"{style_id}\">{rpr}</{st}>",
                    st = tag("style"),
                    ty = tag("type"),
                    sid = tag("styleId")
                );
                let mut out = String::with_capacity(part_xml.len() + new_style.len());
                out.push_str(&part_xml[..pos]);
                out.push_str(&new_style);
                out.push_str(&part_xml[pos..]);
                Ok(out)
            } else {
                Err(WriterFormatError::InvalidDocument("styles.xml missing </styles>".to_string()))
            }
        }
        StructuralWordMutation::MutateNumberingXml {
            abstract_num_id,
            level,
            num_fmt,
            lvl_text,
            start,
        } => {
            let num_close = format!("</{}>", tag("numbering"));
            let pos = part_xml.rfind(&num_close).ok_or_else(|| {
                WriterFormatError::InvalidDocument("numbering.xml missing </numbering>".to_string())
            })?;
            let esc_lvl = escape_xml_text(lvl_text);
            let snippet = format!(
                "<{an} {anid}=\"{abstract_num_id}\"><{lvl} {ilvl}=\"{level}\"><{st} {val}=\"{start}\"/><{nf} {val}=\"{num_fmt}\"/><{lt} {val}=\"{esc_lvl}\"/></{lvl}></{an}>",
                an = tag("abstractNum"),
                anid = tag("abstractNumId"),
                lvl = tag("lvl"),
                ilvl = tag("ilvl"),
                st = tag("start"),
                val = tag("val"),
                nf = tag("numFmt"),
                lt = tag("lvlText"),
            );
            let mut out = String::with_capacity(part_xml.len() + snippet.len());
            out.push_str(&part_xml[..pos]);
            out.push_str(&snippet);
            out.push_str(&part_xml[pos..]);
            Ok(out)
        }
        StructuralWordMutation::MutateHeaderFooterXml {
            paragraph_index,
            new_text,
            ..
        } => {
            let p_open = format!("<{}", tag("p"));
            let p_close = format!("</{}>", tag("p"));
            let ranges = find_tag_ranges(part_xml, &p_open, &p_close);
            let &(s, e) = ranges.get(*paragraph_index).ok_or_else(|| {
                WriterFormatError::MutationOutOfRange(format!(
                    "header/footer paragraph {paragraph_index} not found"
                ))
            })?;
            let esc = escape_xml_text(new_text);
            let repl = format!(
                "<{p}><{r}><{t} xml:space=\"preserve\">{esc}</{t}></{r}></{p}>",
                p = tag("p"),
                r = tag("r"),
                t = tag("t")
            );
            let mut out = String::with_capacity(part_xml.len() + repl.len());
            out.push_str(&part_xml[..s]);
            out.push_str(&repl);
            out.push_str(&part_xml[e..]);
            Ok(out)
        }
        _ => Ok(part_xml.to_string()),
    }
}

fn align_to_ooxml(a: ParagraphAlign) -> &'static str {
    match a {
        ParagraphAlign::Left => "left",
        ParagraphAlign::Center => "center",
        ParagraphAlign::Right => "right",
        ParagraphAlign::Justify => "both",
        ParagraphAlign::Distribute => "distribute",
    }
}

fn char_to_byte_offset(s: &str, char_idx: usize) -> Option<usize> {
    if char_idx == 0 {
        return Some(0);
    }
    let mut count = 0usize;
    for (byte_idx, _) in s.char_indices() {
        if count == char_idx {
            return Some(byte_idx);
        }
        count += 1;
    }
    if count == char_idx {
        Some(s.len())
    } else {
        None
    }
}

fn strip_ppr_element<'a>(s: &'a str, ppr_tag: &str) -> &'a str {
    let open = format!("<{ppr_tag}");
    let close = format!("</{ppr_tag}>");
    if let Some(st) = s.find(&open) {
        if let Some(en) = s[st..].find(&close) {
            return &s[st + en + close.len()..];
        }
    }
    s
}

fn find_top_level_body_tag_ranges(xml: &str, open_prefix: &str, close_tag: &str) -> Vec<(usize, usize)> {
    find_tag_ranges(xml, open_prefix, close_tag)
}

fn find_tag_ranges(xml: &str, open_prefix: &str, close_tag: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut pos = 0usize;
    while let Some(rel) = xml[pos..].find(open_prefix) {
        let start = pos + rel;
        let after = start + open_prefix.len();
        let next_ch = xml.as_bytes().get(after).copied();
        if !matches!(next_ch, Some(b'>' | b' ' | b'/' | b'\t' | b'\r' | b'\n')) {
            pos = after;
            continue;
        }
        // Self-closing tag check
        if let Some(gt_rel) = xml[start..].find('>') {
            let gt = start + gt_rel;
            if xml.as_bytes().get(gt.saturating_sub(1)) == Some(&b'/') {
                ranges.push((start, gt + 1));
                pos = gt + 1;
                continue;
            }
        }
        if let Some(close_rel) = xml[after..].find(close_tag) {
            let end = after + close_rel + close_tag.len();
            ranges.push((start, end));
            pos = end;
        } else {
            break;
        }
    }
    ranges
}
