//! GearSheet 1.2 — Unified Native Search Engine & Vietnamese-Aware Matcher.
//!
//! Shared across Ctrl+F, Ctrl+H, Find All, GearAI, and `SheetCommandDispatcher`.
//! - Operates directly on authoritative sparse `GearWorkbook` storage (NOT bounded 512×64 UI viewports!).
//! - Resolves shared strings, inline rich text, formula cached values, and formatted display text.
//! - Supports inactive sheets without mutating UI active sheet selection.
//! - Provides deterministic Vietnamese Unicode NFC normalization, NBSP/whitespace normalization,
//!   optional accent-insensitive search (`accent_insensitive`, default `false`), Excel wildcards
//!   (`*`, `?`, `~*`, `~?`, `~~`), and UTF-8 boundary-safe span-mapped replacement.

use crate::workbook::GearWorkbook;

/// Scope of a spreadsheet search.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SearchScope {
    /// Snapshot of the user's selected rectangle `(r1, r2, c1, c2)` captured at search start.
    Selection,
    /// Entire active worksheet (all sparse populated rows/cols up to 1,048,576 × 16,384).
    #[default]
    Sheet,
    /// Every worksheet in the workbook (including sheets not yet activated in the UI).
    Workbook,
}

/// Which cell facet to search.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SearchLookIn {
    /// Formatted/displayed value (shared string, inline rich text, formula cached display, formatted number/date).
    #[default]
    Values,
    /// Formula text (`=...`) or cell text if no formula.
    Formulas,
    /// Cell notes and threaded comments.
    Comments,
}

/// Traversal order for Next/Previous & Find All sorting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SearchDirection {
    #[default]
    Rows,
    Columns,
}

/// Kind of content that matched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchMatchKind {
    Value,
    Formula,
    Comment,
}

/// Unified typed search request shared by Ctrl+F, Ctrl+H, Find All, GearAI & dispatcher.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchRequest {
    pub workbook_id: String,
    pub sheet_index: usize,
    pub sheet_id: String,
    pub revision: String,
    pub search_id: u64,
    pub query: String,
    pub scope: SearchScope,
    /// Fixed selection bounds `(first_row, last_row, first_col, last_col)` captured at search start.
    pub fixed_range: Option<(u32, u32, u32, u32)>,
    pub look_in: SearchLookIn,
    pub match_case: bool,
    pub whole_cell: bool,
    pub wildcard: bool,
    pub direction: SearchDirection,
    /// Optional Vietnamese accent-insensitive matching (default `false` — never strips accents implicitly).
    pub accent_insensitive: bool,
    /// Normalize NBSP (`\u{00A0}`), tabs, newlines and repeated spaces during matching.
    pub normalize_whitespace: bool,
}

impl Default for SearchRequest {
    fn default() -> Self {
        Self {
            workbook_id: String::new(),
            sheet_index: 0,
            sheet_id: String::new(),
            revision: String::new(),
            search_id: 0,
            query: String::new(),
            scope: SearchScope::Sheet,
            fixed_range: None,
            look_in: SearchLookIn::Values,
            match_case: false,
            whole_cell: false,
            wildcard: true,
            direction: SearchDirection::Rows,
            accent_insensitive: false,
            normalize_whitespace: true,
        }
    }
}

/// Single matched cell/comment with exact coordinates and original UTF-8 byte span.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchMatch {
    pub sheet_index: usize,
    pub sheet_name: String,
    pub row: u32,
    pub column: u32,
    pub display_text: String,
    pub formula: Option<String>,
    pub match_kind: SearchMatchKind,
    /// Exact UTF-8 byte span `(start, end)` in `display_text` (or formula/comment) when mappable.
    pub original_match_span: Option<(usize, usize)>,
}

/// Complete search outcome with exact total count, scanned cell count, and completion status.
#[derive(Clone, Debug)]
pub struct SearchResult {
    pub search_id: u64,
    pub revision: String,
    pub matches: Vec<SearchMatch>,
    pub exact_total: usize,
    pub scanned_cells: usize,
    pub complete: bool,
    pub error: Option<String>,
}

/// Matching options extracted from `SearchRequest` for the Vietnamese matcher.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MatchOptions {
    pub match_case: bool,
    pub whole_cell: bool,
    pub wildcard: bool,
    pub accent_insensitive: bool,
    pub normalize_whitespace: bool,
}

impl Default for MatchOptions {
    fn default() -> Self {
        Self {
            match_case: false,
            whole_cell: false,
            wildcard: true,
            accent_insensitive: false,
            normalize_whitespace: true,
        }
    }
}

impl From<&SearchRequest> for MatchOptions {
    fn from(r: &SearchRequest) -> Self {
        Self {
            match_case: r.match_case,
            whole_cell: r.whole_cell,
            wildcard: r.wildcard,
            accent_insensitive: r.accent_insensitive,
            normalize_whitespace: r.normalize_whitespace,
        }
    }
}

// ---------------------------------------------------------------------------
// Deterministic Vietnamese Unicode NFC Normalization + Original Span Mapping
// ---------------------------------------------------------------------------

/// Combines a base vowel + combining diacritic into its canonical Unicode NFC precomposed char.
fn combine_vietnamese_pair(base: char, comb: char) -> Option<char> {
    match (base, comb) {
        // Circumflex (\u{0302}), Breve (\u{0306}), Horn (\u{031B}), Stroke (\u{0335})
        ('a', '\u{0302}') => Some('â'),
        ('A', '\u{0302}') => Some('Â'),
        ('a', '\u{0306}') => Some('ă'),
        ('A', '\u{0306}') => Some('Ă'),
        ('e', '\u{0302}') => Some('ê'),
        ('E', '\u{0302}') => Some('Ê'),
        ('o', '\u{0302}') => Some('ô'),
        ('O', '\u{0302}') => Some('Ô'),
        ('o', '\u{031B}') => Some('ơ'),
        ('O', '\u{031B}') => Some('Ơ'),
        ('u', '\u{031B}') => Some('ư'),
        ('U', '\u{031B}') => Some('Ư'),
        ('d', '\u{0335}') => Some('đ'),
        ('D', '\u{0335}') => Some('Đ'),

        // Grave (\u{0300}), Acute (\u{0301}), Tilde (\u{0303}), Hook Above (\u{0309}), Dot Below (\u{0323})
        ('a', '\u{0300}') => Some('à'),
        ('a', '\u{0301}') => Some('á'),
        ('a', '\u{0303}') => Some('ã'),
        ('a', '\u{0309}') => Some('ả'),
        ('a', '\u{0323}') => Some('ạ'),
        ('A', '\u{0300}') => Some('À'),
        ('A', '\u{0301}') => Some('Á'),
        ('A', '\u{0303}') => Some('Ã'),
        ('A', '\u{0309}') => Some('Ả'),
        ('A', '\u{0323}') => Some('Ạ'),

        ('ă', '\u{0300}') => Some('ằ'),
        ('ă', '\u{0301}') => Some('ắ'),
        ('ă', '\u{0303}') => Some('ẵ'),
        ('ă', '\u{0309}') => Some('ẳ'),
        ('ă', '\u{0323}') => Some('ặ'),
        ('Ă', '\u{0300}') => Some('Ằ'),
        ('Ă', '\u{0301}') => Some('Ắ'),
        ('Ă', '\u{0303}') => Some('Ẵ'),
        ('Ă', '\u{0309}') => Some('Ẳ'),
        ('Ă', '\u{0323}') => Some('Ặ'),

        ('â', '\u{0300}') => Some('ầ'),
        ('â', '\u{0301}') => Some('ấ'),
        ('â', '\u{0303}') => Some('ẫ'),
        ('â', '\u{0309}') => Some('ẩ'),
        ('â', '\u{0323}') => Some('ậ'),
        ('Â', '\u{0300}') => Some('Ầ'),
        ('Â', '\u{0301}') => Some('Ấ'),
        ('Â', '\u{0303}') => Some('Ẫ'),
        ('Â', '\u{0309}') => Some('Ẩ'),
        ('Â', '\u{0323}') => Some('Ậ'),

        ('e', '\u{0300}') => Some('è'),
        ('e', '\u{0301}') => Some('é'),
        ('e', '\u{0303}') => Some('ẽ'),
        ('e', '\u{0309}') => Some('ẻ'),
        ('e', '\u{0323}') => Some('ẹ'),
        ('E', '\u{0300}') => Some('È'),
        ('E', '\u{0301}') => Some('É'),
        ('E', '\u{0303}') => Some('Ẽ'),
        ('E', '\u{0309}') => Some('Ẻ'),
        ('E', '\u{0323}') => Some('Ẹ'),

        ('ê', '\u{0300}') => Some('ề'),
        ('ê', '\u{0301}') => Some('ế'),
        ('ê', '\u{0303}') => Some('ễ'),
        ('ê', '\u{0309}') => Some('ể'),
        ('ê', '\u{0323}') => Some('ệ'),
        ('Ê', '\u{0300}') => Some('Ề'),
        ('Ê', '\u{0301}') => Some('Ế'),
        ('Ê', '\u{0303}') => Some('Ễ'),
        ('Ê', '\u{0309}') => Some('Ể'),
        ('Ê', '\u{0323}') => Some('Ệ'),

        ('i', '\u{0300}') => Some('ì'),
        ('i', '\u{0301}') => Some('í'),
        ('i', '\u{0303}') => Some('ĩ'),
        ('i', '\u{0309}') => Some('ỉ'),
        ('i', '\u{0323}') => Some('ị'),
        ('I', '\u{0300}') => Some('Ì'),
        ('I', '\u{0301}') => Some('Í'),
        ('I', '\u{0303}') => Some('Ĩ'),
        ('I', '\u{0309}') => Some('Ỉ'),
        ('I', '\u{0323}') => Some('Ị'),

        ('o', '\u{0300}') => Some('ò'),
        ('o', '\u{0301}') => Some('ó'),
        ('o', '\u{0303}') => Some('õ'),
        ('o', '\u{0309}') => Some('ỏ'),
        ('o', '\u{0323}') => Some('ọ'),
        ('O', '\u{0300}') => Some('Ò'),
        ('O', '\u{0301}') => Some('Ó'),
        ('O', '\u{0303}') => Some('Õ'),
        ('O', '\u{0309}') => Some('Ỏ'),
        ('O', '\u{0323}') => Some('Ọ'),

        ('ô', '\u{0300}') => Some('ồ'),
        ('ô', '\u{0301}') => Some('ố'),
        ('ô', '\u{0303}') => Some('ỗ'),
        ('ô', '\u{0309}') => Some('ổ'),
        ('ô', '\u{0323}') => Some('ộ'),
        ('Ô', '\u{0300}') => Some('Ồ'),
        ('Ô', '\u{0301}') => Some('Ố'),
        ('Ô', '\u{0303}') => Some('Ỗ'),
        ('Ô', '\u{0309}') => Some('Ổ'),
        ('Ô', '\u{0323}') => Some('Ộ'),

        ('ơ', '\u{0300}') => Some('ờ'),
        ('ơ', '\u{0301}') => Some('ớ'),
        ('ơ', '\u{0303}') => Some('ỡ'),
        ('ơ', '\u{0309}') => Some('ở'),
        ('ơ', '\u{0323}') => Some('ợ'),
        ('Ơ', '\u{0300}') => Some('Ờ'),
        ('Ơ', '\u{0301}') => Some('Ớ'),
        ('Ơ', '\u{0303}') => Some('Ỡ'),
        ('Ơ', '\u{0309}') => Some('Ở'),
        ('Ơ', '\u{0323}') => Some('Ợ'),

        ('u', '\u{0300}') => Some('ù'),
        ('u', '\u{0301}') => Some('ú'),
        ('u', '\u{0303}') => Some('ũ'),
        ('u', '\u{0309}') => Some('ủ'),
        ('u', '\u{0323}') => Some('ụ'),
        ('U', '\u{0300}') => Some('Ù'),
        ('U', '\u{0301}') => Some('Ú'),
        ('U', '\u{0303}') => Some('Ũ'),
        ('U', '\u{0309}') => Some('Ủ'),
        ('U', '\u{0323}') => Some('Ụ'),

        ('ư', '\u{0300}') => Some('ừ'),
        ('ư', '\u{0301}') => Some('ứ'),
        ('ư', '\u{0303}') => Some('ữ'),
        ('ư', '\u{0309}') => Some('ử'),
        ('ư', '\u{0323}') => Some('ự'),
        ('Ư', '\u{0300}') => Some('Ừ'),
        ('Ư', '\u{0301}') => Some('Ứ'),
        ('Ư', '\u{0303}') => Some('Ữ'),
        ('Ư', '\u{0309}') => Some('Ử'),
        ('Ư', '\u{0323}') => Some('Ự'),

        ('y', '\u{0300}') => Some('ỳ'),
        ('y', '\u{0301}') => Some('ý'),
        ('y', '\u{0303}') => Some('ỹ'),
        ('y', '\u{0309}') => Some('ỷ'),
        ('y', '\u{0323}') => Some('ỵ'),
        ('Y', '\u{0300}') => Some('Ỳ'),
        ('Y', '\u{0301}') => Some('Ý'),
        ('Y', '\u{0303}') => Some('Ỹ'),
        ('Y', '\u{0309}') => Some('Ỷ'),
        ('Y', '\u{0323}') => Some('Ỵ'),

        // Reverse order: tone mark came BEFORE circumflex/breve/horn in NFD (e.g. a + dot_below + circumflex -> ậ)
        ('à', '\u{0302}') => Some('ầ'),
        ('á', '\u{0302}') => Some('ấ'),
        ('ã', '\u{0302}') => Some('ẫ'),
        ('ả', '\u{0302}') => Some('ẩ'),
        ('ạ', '\u{0302}') => Some('ậ'),
        ('À', '\u{0302}') => Some('Ầ'),
        ('Á', '\u{0302}') => Some('Ấ'),
        ('Ã', '\u{0302}') => Some('Ẫ'),
        ('Ả', '\u{0302}') => Some('Ẩ'),
        ('Ạ', '\u{0302}') => Some('Ậ'),

        ('à', '\u{0306}') => Some('ằ'),
        ('á', '\u{0306}') => Some('ắ'),
        ('ã', '\u{0306}') => Some('ẵ'),
        ('ả', '\u{0306}') => Some('ẳ'),
        ('ạ', '\u{0306}') => Some('ặ'),
        ('À', '\u{0306}') => Some('Ằ'),
        ('Á', '\u{0306}') => Some('Ắ'),
        ('Ã', '\u{0306}') => Some('Ẵ'),
        ('Ả', '\u{0306}') => Some('Ẳ'),
        ('Ạ', '\u{0306}') => Some('Ặ'),

        ('è', '\u{0302}') => Some('ề'),
        ('é', '\u{0302}') => Some('ế'),
        ('ẽ', '\u{0302}') => Some('ễ'),
        ('ẻ', '\u{0302}') => Some('ể'),
        ('ẹ', '\u{0302}') => Some('ệ'),
        ('È', '\u{0302}') => Some('Ề'),
        ('É', '\u{0302}') => Some('Ế'),
        ('Ẽ', '\u{0302}') => Some('Ễ'),
        ('Ẻ', '\u{0302}') => Some('Ể'),
        ('Ẹ', '\u{0302}') => Some('Ệ'),

        ('ò', '\u{0302}') => Some('ồ'),
        ('ó', '\u{0302}') => Some('ố'),
        ('õ', '\u{0302}') => Some('ỗ'),
        ('ỏ', '\u{0302}') => Some('ổ'),
        ('ọ', '\u{0302}') => Some('ộ'),
        ('Ò', '\u{0302}') => Some('Ồ'),
        ('Ó', '\u{0302}') => Some('Ố'),
        ('Õ', '\u{0302}') => Some('Ỗ'),
        ('Ỏ', '\u{0302}') => Some('Ổ'),
        ('Ọ', '\u{0302}') => Some('Ộ'),

        ('ò', '\u{031B}') => Some('ờ'),
        ('ó', '\u{031B}') => Some('ớ'),
        ('õ', '\u{031B}') => Some('ỡ'),
        ('ỏ', '\u{031B}') => Some('ở'),
        ('ọ', '\u{031B}') => Some('ợ'),
        ('Ò', '\u{031B}') => Some('Ờ'),
        ('Ó', '\u{031B}') => Some('Ớ'),
        ('Õ', '\u{031B}') => Some('Ỡ'),
        ('Ỏ', '\u{031B}') => Some('Ở'),
        ('Ọ', '\u{031B}') => Some('Ợ'),

        ('ù', '\u{031B}') => Some('ừ'),
        ('ú', '\u{031B}') => Some('ứ'),
        ('ũ', '\u{031B}') => Some('ữ'),
        ('ủ', '\u{031B}') => Some('ử'),
        ('ụ', '\u{031B}') => Some('ự'),
        ('Ù', '\u{031B}') => Some('Ừ'),
        ('Ú', '\u{031B}') => Some('Ứ'),
        ('Ũ', '\u{031B}') => Some('Ữ'),
        ('Ủ', '\u{031B}') => Some('Ử'),
        ('Ụ', '\u{031B}') => Some('Ự'),

        _ => None,
    }
}

/// Folds a single Vietnamese NFC char to its ASCII base letter (preserving case).
fn strip_vietnamese_accent_char(c: char) -> char {
    match c {
        'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ' | 'ấ' | 'ẩ' | 'ẫ' | 'ậ' => 'a',
        'À' | 'Á' | 'Ả' | 'Ã' | 'Ạ' | 'Ă' | 'Ằ' | 'Ắ' | 'Ẳ' | 'Ẵ' | 'Ặ' | 'Â' | 'Ầ' | 'Ấ' | 'Ẩ' | 'Ẫ' | 'Ậ' => 'A',
        'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' => 'e',
        'È' | 'É' | 'Ẻ' | 'Ẽ' | 'Ẹ' | 'Ê' | 'Ề' | 'Ế' | 'Ể' | 'Ễ' | 'Ệ' => 'E',
        'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' => 'i',
        'Ì' | 'Í' | 'Ỉ' | 'Ĩ' | 'Ị' => 'I',
        'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ' | 'ớ' | 'ở' | 'ỡ' | 'ợ' => 'o',
        'Ò' | 'Ó' | 'Ỏ' | 'Õ' | 'Ọ' | 'Ô' | 'Ồ' | 'Ố' | 'Ổ' | 'Ỗ' | 'Ộ' | 'Ơ' | 'Ờ' | 'Ớ' | 'Ở' | 'Ỡ' | 'Ợ' => 'O',
        'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' => 'u',
        'Ù' | 'Ú' | 'Ủ' | 'Ũ' | 'Ụ' | 'Ư' | 'Ừ' | 'Ứ' | 'Ử' | 'Ữ' | 'Ự' => 'U',
        'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' => 'y',
        'Ỳ' | 'Ý' | 'Ỷ' | 'Ỹ' | 'Ỵ' => 'Y',
        'đ' => 'd',
        'Đ' => 'D',
        other => other,
    }
}

fn is_excel_space(c: char) -> bool {
    c == ' ' || c == '\u{00A0}' || c == '\t' || c == '\r' || c == '\n' || c == '\u{2007}' || c == '\u{202F}'
}

/// Normalizes `text` to canonical Vietnamese Unicode NFC and returns `(nfc_chars, orig_byte_spans)`.
/// Each entry in `orig_byte_spans` is the exact `(start_byte, end_byte)` in `text` for that NFC char.
pub fn normalize_nfc_with_spans(text: &str) -> (Vec<char>, Vec<(usize, usize)>) {
    let mut chars = Vec::with_capacity(text.len());
    let mut spans: Vec<(usize, usize)> = Vec::with_capacity(text.len());
    for (byte_idx, ch) in text.char_indices() {
        let end = byte_idx + ch.len_utf8();
        if let Some(&prev) = chars.last()
            && let Some(composed) = combine_vietnamese_pair(prev, ch)
        {
            *chars.last_mut().unwrap() = composed;
            spans.last_mut().unwrap().1 = end;
            continue;
        }
        chars.push(ch);
        spans.push((byte_idx, end));
    }
    (chars, spans)
}

/// Builds a normalized comparison sequence `(norm_chars, orig_byte_spans)` from `text` under `options`,
/// guaranteeing every normalized char maps to a valid UTF-8 byte span `(start, end)` in `text`!
fn build_normalized_stream(
    text: &str,
    options: MatchOptions,
    trim_edges: bool,
) -> (Vec<char>, Vec<(usize, usize)>) {
    let (nfc_chars, nfc_spans) = normalize_nfc_with_spans(text);
    let mut out_chars: Vec<char> = Vec::with_capacity(nfc_chars.len());
    let mut out_spans: Vec<(usize, usize)> = Vec::with_capacity(nfc_chars.len());

    let mut i = 0;
    let mut end = nfc_chars.len();
    if trim_edges {
        while i < end && is_excel_space(nfc_chars[i]) {
            i += 1;
        }
        while end > i && is_excel_space(nfc_chars[end - 1]) {
            end -= 1;
        }
    }

    while i < end {
        let ch = nfc_chars[i];
        let span = nfc_spans[i];
        if options.normalize_whitespace && is_excel_space(ch) {
            let ws_start = span.0;
            let mut ws_end = span.1;
            let mut j = i + 1;
            while j < end && is_excel_space(nfc_chars[j]) {
                ws_end = nfc_spans[j].1;
                j += 1;
            }
            out_chars.push(' ');
            out_spans.push((ws_start, ws_end));
            i = j;
            continue;
        }
        let folded = if options.accent_insensitive {
            strip_vietnamese_accent_char(ch)
        } else {
            ch
        };
        if options.match_case {
            out_chars.push(folded);
            out_spans.push(span);
        } else {
            for lc in folded.to_lowercase() {
                out_chars.push(lc);
                out_spans.push(span);
            }
        }
        i += 1;
    }
    (out_chars, out_spans)
}

/// Returns true if `query` uses Excel wildcard syntax (`*`, `?`, `~*`, `~?`, `~~`).
pub fn has_excel_wildcard(query: &str) -> bool {
    query.contains('*')
        || query.contains('?')
        || query.contains("~*")
        || query.contains("~?")
        || query.contains("~~")
}

/// Pure Excel wildcard matcher (`*` = any sequence, `?` = single char, `~*`/`~?`/`~~` = literal).
fn match_excel_wildcard(text_chars: &[char], pat_chars: &[char]) -> bool {
    let mut ti = 0usize;
    let mut pi = 0usize;
    let mut star_pi: Option<usize> = None;
    let mut star_ti = 0usize;
    while ti < text_chars.len() {
        if pi < pat_chars.len() && pat_chars[pi] == '~' && pi + 1 < pat_chars.len() {
            let lit = pat_chars[pi + 1];
            if text_chars[ti] == lit {
                ti += 1;
                pi += 2;
                continue;
            }
        } else if pi < pat_chars.len() && (pat_chars[pi] == '?' || pat_chars[pi] == text_chars[ti]) {
            ti += 1;
            pi += 1;
            continue;
        } else if pi < pat_chars.len() && pat_chars[pi] == '*' {
            star_pi = Some(pi);
            pi += 1;
            star_ti = ti;
            continue;
        }
        if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < pat_chars.len() && pat_chars[pi] == '*' {
        pi += 1;
    }
    pi == pat_chars.len()
}

/// Matches `text` against `query` under `options`, returning `Some(original_byte_span)` on match!
/// - `Some(Some((start, end)))`: matched with exact UTF-8 byte span in `text`.
/// - `Some(None)`: matched via wildcard where exact single substring span is not applicable.
/// - `None`: no match.
pub fn match_text_span(text: &str, query: &str, options: MatchOptions) -> Option<Option<(usize, usize)>> {
    let (q_chars, _) = build_normalized_stream(query, options, true);
    if q_chars.is_empty() {
        return None;
    }
    let (t_chars, t_spans) = build_normalized_stream(text, options, options.whole_cell);
    let use_wild = options.wildcard && has_excel_wildcard(query);
    if use_wild {
        let pat: Vec<char> = if options.whole_cell {
            q_chars
        } else {
            let mut v = Vec::with_capacity(q_chars.len() + 2);
            v.push('*');
            v.extend(q_chars);
            v.push('*');
            v
        };
        return match_excel_wildcard(&t_chars, &pat).then_some(None);
    }

    // Literal matcher
    if options.whole_cell {
        if t_chars == q_chars {
            let span = if !t_spans.is_empty() {
                Some((t_spans[0].0, t_spans[t_spans.len() - 1].1))
            } else {
                Some((0, text.len()))
            };
            return Some(span);
        }
        return None;
    }

    if t_chars.len() < q_chars.len() {
        return None;
    }
    for idx in 0..=(t_chars.len() - q_chars.len()) {
        if t_chars[idx..idx + q_chars.len()] == q_chars[..] {
            let start_b = t_spans[idx].0;
            let end_b = t_spans[idx + q_chars.len() - 1].1;
            return Some(Some((start_b, end_b)));
        }
    }
    None
}

/// Convenience boolean match helper.
pub fn is_text_match(text: &str, query: &str, options: MatchOptions) -> bool {
    match_text_span(text, query, options).is_some()
}

/// Safe UTF-8 span-mapped replacement (GearSheet 1.2 §3):
/// - NEVER slices `text` using byte offsets from a normalized/lowercased string!
/// - Refuses ambiguous partial replacement for wildcards or accent-insensitive mode unless `whole_cell == true`.
pub fn safe_replace_text(
    text: &str,
    query: &str,
    replacement: &str,
    options: MatchOptions,
) -> Result<Option<String>, String> {
    let (q_chars, _) = build_normalized_stream(query, options, true);
    if q_chars.is_empty() {
        return Ok(None);
    }
    let use_wild = options.wildcard && has_excel_wildcard(query);
    if !options.whole_cell && use_wild {
        return Err(
            "Không hỗ trợ thay thế chuỗi con với ký tự đại diện (* / ?). Hãy dùng chế độ Khớp toàn ô hoặc tìm kiếm thông thường."
                .to_string(),
        );
    }
    if !options.whole_cell && options.accent_insensitive {
        return Err(
            "Chế độ Bỏ qua dấu chỉ dùng để tìm kiếm (hoặc thay thế khi bật Khớp toàn ô) để tránh thay sai dấu tiếng Việt."
                .to_string(),
        );
    }
    if options.whole_cell {
        return if is_text_match(text, query, options) {
            Ok(Some(replacement.to_string()))
        } else {
            Ok(None)
        };
    }

    let (t_chars, t_spans) = build_normalized_stream(text, options, false);
    if t_chars.len() < q_chars.len() {
        return Ok(None);
    }
    let mut out = String::with_capacity(text.len());
    let mut matched_any = false;
    let mut i = 0usize;
    let mut last_orig_byte = 0usize;
    while i + q_chars.len() <= t_chars.len() {
        if t_chars[i..i + q_chars.len()] == q_chars[..] {
            let start_b = t_spans[i].0;
            let end_b = t_spans[i + q_chars.len() - 1].1;
            if start_b >= last_orig_byte && end_b <= text.len() {
                out.push_str(&text[last_orig_byte..start_b]);
                out.push_str(replacement);
                last_orig_byte = end_b;
                matched_any = true;
                i += q_chars.len();
                continue;
            }
        }
        i += 1;
    }
    if !matched_any {
        return Ok(None);
    }
    out.push_str(&text[last_orig_byte..]);
    Ok(Some(out))
}

// ---------------------------------------------------------------------------
// Direct Sparse Search on `GearWorkbook` (10k / 100k / 1M sparse rows!)
// ---------------------------------------------------------------------------

impl GearWorkbook {
    /// Searches authoritative sparse `GearWorkbook` storage directly (NEVER reads UI viewport!).
    ///
    /// - Resolves shared strings, inline strings, rich text, formula cached values, and formatted display text.
    /// - Automatically materializes inactive sheets in storage when `scope == SearchScope::Workbook`
    ///   without changing the UI's active sheet tab.
    /// - Returns exact total match count, scanned cell count, and completion status.
    pub fn search(&self, req: &SearchRequest) -> SearchResult {
        let opts = MatchOptions::from(req);
        if req.query.trim().is_empty() {
            return SearchResult {
                search_id: req.search_id,
                revision: req.revision.clone(),
                matches: Vec::new(),
                exact_total: 0,
                scanned_cells: 0,
                complete: true,
                error: None,
            };
        }

        let sheet_names = self.sheet_names();
        let target_sheets: Vec<usize> = match req.scope {
            SearchScope::Workbook => (0..self.sheet_count()).collect(),
            SearchScope::Sheet | SearchScope::Selection => {
                if req.sheet_index < self.sheet_count() {
                    vec![req.sheet_index]
                } else {
                    Vec::new()
                }
            }
        };

        let sel_bounds = if req.scope == SearchScope::Selection {
            req.fixed_range
        } else {
            None
        };

        let mut matches = Vec::new();
        let mut scanned_cells = 0usize;

        for sheet_idx in target_sheets {
            // Ensure inactive sheet is loaded into sparse storage (without mutating UI active tab!)
            if self.sheet_lifecycle(sheet_idx).map(|lc| !lc.is_materialized()).unwrap_or(true) {
                if let Err(err) = self.activate_sheet(sheet_idx) {
                    return SearchResult {
                        search_id: req.search_id,
                        revision: req.revision.clone(),
                        matches,
                        exact_total: 0,
                        scanned_cells,
                        complete: false,
                        error: Some(format!("Không thể nạp sheet {} để tìm kiếm: {err}", sheet_idx + 1)),
                    };
                }
            }

            let sheet_name = sheet_names
                .get(sheet_idx)
                .cloned()
                .unwrap_or_else(|| format!("Sheet{}", sheet_idx + 1));

            let (r0, r1, c0, c1) = if let Some(b) = sel_bounds {
                b
            } else {
                let max_r = self.max_occupied_row(sheet_idx).unwrap_or(1_048_575);
                (0, max_r, 0, 16_383)
            };

            let cells = self.query_viewport(sheet_idx, r0, r1, c0, c1);
            scanned_cells += cells.len();

            for cell in cells {
                let (candidate, formula_opt, match_kind) = match req.look_in {
                    SearchLookIn::Formulas => match cell.typed.formula_expr() {
                        Some(expr) => {
                            let f = if expr.starts_with('=') {
                                expr.to_string()
                            } else {
                                format!("={expr}")
                            };
                            (f.clone(), Some(f), SearchMatchKind::Formula)
                        }
                        None => (self.format_cell_display(&cell), None, SearchMatchKind::Value),
                    },
                    SearchLookIn::Values => {
                        let display = self.format_cell_display(&cell);
                        let f_opt = cell.typed.formula_expr().map(|expr| {
                            if expr.starts_with('=') {
                                expr.to_string()
                            } else {
                                format!("={expr}")
                            }
                        });
                        (display, f_opt, SearchMatchKind::Value)
                    }
                    SearchLookIn::Comments => continue,
                };
                if candidate.is_empty() {
                    continue;
                }
                if let Some(span) = match_text_span(&candidate, &req.query, opts) {
                    matches.push(SearchMatch {
                        sheet_index: sheet_idx,
                        sheet_name: sheet_name.clone(),
                        row: cell.row,
                        column: cell.col,
                        display_text: candidate,
                        formula: formula_opt,
                        match_kind,
                        original_match_span: span,
                    });
                }
            }
        }

        // Deterministic traversal ordering
        match req.direction {
            SearchDirection::Rows => matches.sort_by_key(|m| (m.sheet_index, m.row, m.column)),
            SearchDirection::Columns => matches.sort_by_key(|m| (m.sheet_index, m.column, m.row)),
        }

        let exact_total = matches.len();
        SearchResult {
            search_id: req.search_id,
            revision: req.revision.clone(),
            matches,
            exact_total,
            scanned_cells,
            complete: true,
            error: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vietnamese_nfc_nfd_nbsp_and_accent_option_work_accurately() {
        let nfc = "Nguyễn Văn Bình";
        // NFD decomposed "Nguye\u{0302}\u{0303}n Va\u{0306}n Bi\u{0300}nh"
        let nfd = "Nguye\u{0302}\u{0303}n\u{00A0}  Va\u{0306}n   Bi\u{0300}nh";
        let opts = MatchOptions::default();

        // NFC query matches NFD candidate with NBSP & multiple spaces!
        assert!(is_text_match(nfd, nfc, opts));
        assert!(is_text_match(nfc, "  nguyễn   văn  ", opts));

        // Default accent_insensitive=false MUST NOT match "Nguyen" to "Nguyễn"!
        assert!(!is_text_match(nfc, "Nguyen Van Binh", opts));

        // Explicit accent_insensitive=true matches "Nguyen" to "Nguyễn"!
        let acc_opts = MatchOptions {
            accent_insensitive: true,
            ..opts
        };
        assert!(is_text_match(nfc, "Nguyen Van Binh", acc_opts));
        assert!(is_text_match(nfd, "nguyen van binh", acc_opts));
    }

    #[test]
    fn safe_replace_maps_nfd_spans_without_utf8_panic_and_guards_wildcard_accent() {
        let nfd = "Ông Nguye\u{0302}\u{0303}n\u{00A0}Văn An";
        let opts = MatchOptions::default();
        let replaced = safe_replace_text(nfd, "Nguyễn Văn", "Trần Văn", opts)
            .expect("safe replace")
            .expect("matched");
        assert_eq!(replaced, "Ông Trần Văn An");

        // Partial wildcard replace must be rejected safely!
        assert!(safe_replace_text(nfd, "Ng*An", "X", opts).is_err());

        // Partial accent-insensitive replace must be rejected safely!
        let acc_opts = MatchOptions {
            accent_insensitive: true,
            ..opts
        };
        assert!(safe_replace_text("Nguyễn Văn An", "Nguyen", "Tran", acc_opts).is_err());

        // Whole-cell accent-insensitive replace IS safe!
        let acc_whole = MatchOptions {
            accent_insensitive: true,
            whole_cell: true,
            ..opts
        };
        assert_eq!(
            safe_replace_text("Nguyễn Văn An", "nguyen van an", "Trần Thị Mai", acc_whole)
                .unwrap()
                .as_deref(),
            Some("Trần Thị Mai")
        );
    }

    #[test]
    fn excel_wildcards_literal_escape_works() {
        let opts = MatchOptions::default();
        assert!(is_text_match("Nguyễn Văn Bình", "Nguyễn*Bình", opts));
        assert!(is_text_match("A*B", "A~*B", opts));
        assert!(!is_text_match("AXB", "A~*B", opts));
    }
}
