//! Incremental Block-Cached Markdown Parser for GearAI Chat.
//!
//! Performance guarantee:
//! - Completed blocks (paragraphs, headings, lists, tables, fenced code blocks, quotes, rules)
//!   are committed ONCE into `committed_blocks` and NEVER re-parsed on subsequent streaming tokens!
//! - Only the active trailing block after `committed_byte_offset` is re-parsed on each delta,
//!   keeping streaming cost `O(1)` even on 50,000-character Vietnamese responses.

use serde::{Deserialize, Serialize};

/// Inline formatted span inside a paragraph, heading, list item, quote, or table cell.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MdInline {
    Text(String),
    Bold(String),
    Italic(String),
    Code(String),
    Link { label: String, url: String },
    /// Clickable page citation (`[Trang 12]` → page 12).
    PageCitation { label: String, page_1based: usize },
}

/// Top-level Markdown block rendered inside an AI response bubble.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MdBlock {
    Heading { level: u8, text: String },
    Paragraph(String),
    BulletList(Vec<String>),
    NumberedList(Vec<(usize, String)>),
    Table { headers: Vec<String>, rows: Vec<Vec<String>> },
    CodeBlock { lang: String, code: String },
    Blockquote(String),
    HorizontalRule,
}

/// Incremental Markdown cache: commits completed blocks at `\n\n` boundaries (outside open code
/// fences and active tables/lists) and only parses the live trailing suffix on each delta.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct IncrementalMarkdownCache {
    committed_blocks: Vec<MdBlock>,
    committed_byte_offset: usize,
    tail_blocks: Vec<MdBlock>,
    last_source_len: usize,
}

impl IncrementalMarkdownCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.committed_blocks.clear();
        self.committed_byte_offset = 0;
        self.tail_blocks.clear();
        self.last_source_len = 0;
    }

    /// Incrementally updates the cached blocks for `full_text` (append-only fast path!).
    /// If `full_text` shrank (e.g. explicit reset), rebuilds cleanly from 0.
    pub fn update(&mut self, full_text: &str) {
        if full_text.len() < self.last_source_len || full_text.len() < self.committed_byte_offset {
            self.clear();
        }
        if full_text.len() == self.last_source_len {
            return;
        }
        self.last_source_len = full_text.len();

        // Advance `committed_byte_offset` across complete top-level blocks separated by `\n\n`
        // outside fenced code blocks.
        let unparsed = &full_text[self.committed_byte_offset..];
        if let Some(split_rel) = find_safe_commit_boundary(unparsed) {
            let commit_slice = &unparsed[..split_rel];
            self.committed_blocks.extend(parse_markdown_blocks(commit_slice));
            self.committed_byte_offset += split_rel;
        }

        let tail = &full_text[self.committed_byte_offset..];
        self.tail_blocks = parse_markdown_blocks(tail);
    }

    /// Returns all committed + active streaming blocks without cloning committed history.
    pub fn iter_blocks(&self) -> impl Iterator<Item = &MdBlock> {
        self.committed_blocks.iter().chain(self.tail_blocks.iter())
    }

    pub fn committed_count(&self) -> usize {
        self.committed_blocks.len()
    }

    pub fn total_block_count(&self) -> usize {
        self.committed_blocks.len() + self.tail_blocks.len()
    }
}

/// Finds the last `\n\n` boundary in `s` that is NOT inside an unclosed ``` code fence.
/// Keeps the trailing block un-committed so streaming appends only re-parse that last block.
fn find_safe_commit_boundary(s: &str) -> Option<usize> {
    let mut in_fence = false;
    let mut last_safe: Option<usize> = None;
    let mut offset = 0usize;
    let bytes = s.as_bytes();
    let mut prev_blank = false;

    for line in s.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            prev_blank = false;
        } else if !in_fence && trimmed.is_empty() {
            if !prev_blank && offset > 0 {
                let end = offset + line.len();
                if end < bytes.len() {
                    last_safe = Some(end);
                }
            }
            prev_blank = true;
        } else {
            prev_blank = false;
        }
        offset += line.len();
    }
    last_safe
}

/// Parses a Markdown slice into structured `MdBlock`s (headings, lists, tables, code, quotes, HR, paragraphs).
pub fn parse_markdown_blocks(input: &str) -> Vec<MdBlock> {
    let mut blocks = Vec::new();
    let lines: Vec<&str> = input.lines().collect();
    let mut i = 0usize;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();

        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        // 1. Fenced code block (```lang ... ```)
        if let Some(rest) = trimmed.strip_prefix("```") {
            let lang = rest.trim().to_string();
            i += 1;
            let mut code_lines = Vec::new();
            while i < lines.len() {
                if lines[i].trim().starts_with("```") {
                    i += 1;
                    break;
                }
                code_lines.push(lines[i]);
                i += 1;
            }
            blocks.push(MdBlock::CodeBlock {
                lang,
                code: code_lines.join("\n"),
            });
            continue;
        }

        // 2. Horizontal rule (---, ***, ___)
        if (trimmed.len() >= 3)
            && (trimmed.chars().all(|c| c == '-' || c == ' ')
                && trimmed.chars().filter(|&c| c == '-').count() >= 3
                || trimmed.chars().all(|c| c == '*' || c == ' ')
                    && trimmed.chars().filter(|&c| c == '*').count() >= 3)
        {
            blocks.push(MdBlock::HorizontalRule);
            i += 1;
            continue;
        }

        // 3. ATX Heading (# .. ######)
        let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes) && trimmed.as_bytes().get(hashes) == Some(&b' ') {
            let text = trimmed[hashes + 1..].trim().to_string();
            blocks.push(MdBlock::Heading {
                level: hashes as u8,
                text,
            });
            i += 1;
            continue;
        }

        // 4. Pipe Table (header row + separator row `|---|---|`)
        if trimmed.contains('|')
            && i + 1 < lines.len()
            && is_table_separator(lines[i + 1].trim())
        {
            let headers = split_table_row(trimmed);
            i += 2;
            let mut rows = Vec::new();
            while i < lines.len() {
                let rtrim = lines[i].trim();
                if rtrim.is_empty() || !rtrim.contains('|') {
                    break;
                }
                rows.push(split_table_row(rtrim));
                i += 1;
            }
            blocks.push(MdBlock::Table { headers, rows });
            continue;
        }

        // 5. Blockquote (`> ...`)
        if trimmed.starts_with('>') {
            let mut quote_lines = Vec::new();
            while i < lines.len() {
                let t = lines[i].trim();
                if let Some(q) = t.strip_prefix('>') {
                    quote_lines.push(q.trim_start());
                    i += 1;
                } else {
                    break;
                }
            }
            blocks.push(MdBlock::Blockquote(quote_lines.join("\n")));
            continue;
        }

        // 6. Bullet list (`- `, `* `, `• `)
        if is_bullet_line(trimmed) {
            let mut items = Vec::new();
            while i < lines.len() {
                let t = lines[i].trim();
                if let Some(item) = strip_bullet(t) {
                    items.push(item.to_string());
                    i += 1;
                } else {
                    break;
                }
            }
            blocks.push(MdBlock::BulletList(items));
            continue;
        }

        // 7. Numbered list (`1. `, `2) `)
        if parse_numbered_line(trimmed).is_some() {
            let mut items = Vec::new();
            while i < lines.len() {
                let t = lines[i].trim();
                if let Some((num, text)) = parse_numbered_line(t) {
                    items.push((num, text.to_string()));
                    i += 1;
                } else {
                    break;
                }
            }
            blocks.push(MdBlock::NumberedList(items));
            continue;
        }

        // 8. Paragraph (coalesce contiguous plain lines)
        let mut para_lines = Vec::new();
        while i < lines.len() {
            let t = lines[i].trim();
            if t.is_empty()
                || t.starts_with("```")
                || t.starts_with('>')
                || is_bullet_line(t)
                || parse_numbered_line(t).is_some()
                || (t.starts_with('#') && t.bytes().take_while(|&b| b == b'#').count() <= 6 && t.contains(' '))
                || (t.contains('|') && i + 1 < lines.len() && is_table_separator(lines[i + 1].trim()))
            {
                break;
            }
            para_lines.push(t);
            i += 1;
        }
        if !para_lines.is_empty() {
            blocks.push(MdBlock::Paragraph(para_lines.join("\n")));
        }
    }

    blocks
}

fn is_table_separator(line: &str) -> bool {
    if !line.contains('-') || !line.contains('|') {
        return false;
    }
    line.chars()
        .all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'))
}

fn split_table_row(line: &str) -> Vec<String> {
    let trimmed = line.trim().trim_start_matches('|').trim_end_matches('|');
    trimmed
        .split('|')
        .map(|cell| cell.trim().to_string())
        .collect()
}

fn is_bullet_line(t: &str) -> bool {
    t.starts_with("- ") || t.starts_with("* ") || t.starts_with("• ")
}

fn strip_bullet(t: &str) -> Option<&str> {
    t.strip_prefix("- ")
        .or_else(|| t.strip_prefix("* "))
        .or_else(|| t.strip_prefix("• "))
}

fn parse_numbered_line(t: &str) -> Option<(usize, &str)> {
    let digits_len = t.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits_len == 0 || digits_len > 4 {
        return None;
    }
    let rest = &t[digits_len..];
    let body = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") "))?;
    let num = t[..digits_len].parse::<usize>().ok()?;
    Some((num, body))
}

/// Parses inline Markdown spans (`**bold**`, `*italic*`, `` `code` ``, `[label](url)`, `[Trang N]`).
pub fn parse_inline_spans(text: &str) -> Vec<MdInline> {
    let mut out = Vec::new();
    let mut buf = String::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;

    let flush_buf = |buf: &mut String, out: &mut Vec<MdInline>| {
        if !buf.is_empty() {
            out.push(MdInline::Text(std::mem::take(buf)));
        }
    };

    while i < bytes.len() {
        let rest = &text[i..];

        // Bold `**...**`
        if let Some(after) = rest.strip_prefix("**")
            && let Some(end) = after.find("**")
            && end > 0
        {
            flush_buf(&mut buf, &mut out);
            out.push(MdInline::Bold(after[..end].to_string()));
            i += 2 + end + 2;
            continue;
        }

        // Inline code `` `...` ``
        if let Some(after) = rest.strip_prefix('`')
            && let Some(end) = after.find('`')
            && end > 0
        {
            flush_buf(&mut buf, &mut out);
            out.push(MdInline::Code(after[..end].to_string()));
            i += 1 + end + 1;
            continue;
        }

        // Citation `[Trang N]` or Markdown Link `[label](url)`
        if let Some(after_open) = rest.strip_prefix('[')
            && let Some(close_br) = after_open.find(']')
        {
            let inside = &after_open[..close_br];
            // Check `[Trang 12]`
            if let Some(num_str) = inside
                .strip_prefix("Trang ")
                .or_else(|| inside.strip_prefix("trang "))
                && let Ok(pg) = num_str.trim().parse::<usize>()
                && pg > 0
            {
                flush_buf(&mut buf, &mut out);
                out.push(MdInline::PageCitation {
                    label: inside.to_string(),
                    page_1based: pg,
                });
                i += 1 + close_br + 1;
                continue;
            }
            // Check `[label](url)`
            let after_br = &after_open[close_br + 1..];
            if let Some(after_lp) = after_br.strip_prefix('(')
                && let Some(close_rp) = after_lp.find(')')
            {
                let url = &after_lp[..close_rp];
                if !url.is_empty() {
                    flush_buf(&mut buf, &mut out);
                    out.push(MdInline::Link {
                        label: inside.to_string(),
                        url: url.to_string(),
                    });
                    i += 1 + close_br + 2 + close_rp + 1;
                    continue;
                }
            }
        }

        // Italic `*...*` (single asterisk not followed by space)
        if let Some(after) = rest.strip_prefix('*')
            && !after.starts_with('*')
            && !after.starts_with(' ')
            && let Some(end) = after.find('*')
            && end > 0
        {
            flush_buf(&mut buf, &mut out);
            out.push(MdInline::Italic(after[..end].to_string()));
            i += 1 + end + 1;
            continue;
        }

        let ch = rest.chars().next().unwrap();
        buf.push(ch);
        i += ch.len_utf8();
    }

    flush_buf(&mut buf, &mut out);
    out
}
