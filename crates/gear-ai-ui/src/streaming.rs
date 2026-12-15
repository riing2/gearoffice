//! Incremental 3-Stream Provider Delta Filter & Frame Coalescer.
//!
//! Guarantees:
//! - Separates raw provider step output into 3 independent streams:
//!   1. `visible_answer`: clean user-facing prose (append-only across steps — NEVER wiped on step N+1!).
//!   2. `step_tool_payload`: raw text of ONLY the current step (cleared on step boundary so old tool
//!      calls NEVER replay).
//!   3. `activity_timeline`: live progress/status/tool steps.
//! - Incrementally strips `<｜DSML｜...>`, `<think>...</think>`, ```` ```gearoffice-action ... ``` ````,
//!   and ```` ```gearoffice-document ... ``` ```` without re-scanning the entire message every 16ms!
//! - Safe across arbitrary UTF-8 chunk boundaries (Vietnamese diacritics never split or corrupt).

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum FilterState {
    Normal,
    InDsml,
    InThink,
    InFencedProtocol,
}

/// Incremental UTF-8-safe filter that strips internal tool protocols, DSML tags, and private
/// reasoning blocks while emitting clean visible answer clusters immediately.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct StreamDeltaFilter {
    state: FilterState,
    /// Small lookahead tail (at most ~32 bytes) to detect multi-byte/multi-char opening/closing markers
    /// split across network chunks.
    pending: String,
    /// Raw buffer for the CURRENT step ONLY (reset on `begin_next_step()` for tool-call parsing).
    current_step_raw: String,
    /// Whether any visible text was emitted in a previous step (used to insert a clean paragraph break
    /// when a later step adds more visible text).
    had_visible_in_prior_step: bool,
    emitted_visible_in_this_step: bool,
}

impl Default for FilterState {
    fn default() -> Self {
        Self::Normal
    }
}

impl StreamDeltaFilter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a new agent step:
    /// - Clears ONLY `current_step_raw` and `pending` protocol state.
    /// - NEVER clears already-emitted visible answer text!
    pub fn begin_next_step(&mut self) {
        if self.emitted_visible_in_this_step {
            self.had_visible_in_prior_step = true;
        }
        self.emitted_visible_in_this_step = false;
        self.current_step_raw.clear();
        self.pending.clear();
        self.state = FilterState::Normal;
    }

    /// Returns the raw provider output of ONLY the current step (for tool-call parsing).
    pub fn current_step_raw(&self) -> &str {
        &self.current_step_raw
    }

    /// Consumes a raw provider UTF-8 delta and returns ONLY the newly available clean visible text
    /// to append to the assistant bubble.
    pub fn push_raw_delta(&mut self, chunk: &str) -> String {
        if chunk.is_empty() {
            return String::new();
        }
        self.current_step_raw.push_str(chunk);
        self.pending.push_str(chunk);

        let mut out = String::new();
        loop {
            match self.state {
                FilterState::Normal => {
                    // Check earliest internal-protocol opener in `self.pending`
                    let dsml_pos = self
                        .pending
                        .find("<｜DSML｜")
                        .or_else(|| self.pending.find("<|DSML|"));
                    let think_pos = self.pending.find("<think>");
                    let fence_pos = self
                        .pending
                        .find("```gearoffice-action")
                        .or_else(|| self.pending.find("```gearoffice-document"));

                    let earliest = [
                        dsml_pos.map(|p| (p, FilterState::InDsml)),
                        think_pos.map(|p| (p, FilterState::InThink)),
                        fence_pos.map(|p| (p, FilterState::InFencedProtocol)),
                    ]
                    .into_iter()
                    .flatten()
                    .min_by_key(|(p, _)| *p);

                    if let Some((pos, next_state)) = earliest {
                        if pos > 0 {
                            let piece: String = self.pending.drain(..pos).collect();
                            self.emit_visible(&piece, &mut out);
                        }
                        // Skip the opening fence/tag prefix so we don't immediately match ``` as close
                        let skip = match next_state {
                            FilterState::InFencedProtocol => {
                                self.pending.find('\n').map(|n| n + 1).unwrap_or(20.min(self.pending.len()))
                            }
                            FilterState::InThink => "<think>".len().min(self.pending.len()),
                            FilterState::InDsml => 1,
                            FilterState::Normal => 0,
                        };
                        self.pending.drain(..skip);
                        self.state = next_state;
                    } else {
                        // Hold back up to 24 bytes if `pending` ends with a potential partial opener (`<` or `` ` ``)
                        let safe_len = safe_flush_prefix_len(&self.pending);
                        if safe_len > 0 {
                            let piece = self.pending[..safe_len].to_string();
                            self.pending.drain(..safe_len);
                            self.emit_visible(&piece, &mut out);
                        }
                        break;
                    }
                }
                FilterState::InThink => {
                    if let Some(end) = self.pending.find("</think>") {
                        self.pending.drain(..end + "</think>".len());
                        self.state = FilterState::Normal;
                    } else {
                        trim_tail_keep_chars(&mut self.pending, 12);
                        break;
                    }
                }
                FilterState::InFencedProtocol => {
                    if let Some(end) = self.pending.find("```") {
                        self.pending.drain(..end + 3);
                        self.state = FilterState::Normal;
                    } else {
                        trim_tail_keep_chars(&mut self.pending, 6);
                        break;
                    }
                }
                FilterState::InDsml => {
                    if let Some(end) = self
                        .pending
                        .find("</｜DSML｜function_calls>")
                        .or_else(|| self.pending.find("</|DSML|function_calls>"))
                    {
                        let tag_len = if self.pending[end..].starts_with("</｜DSML｜function_calls>") {
                            "</｜DSML｜function_calls>".len()
                        } else {
                            "</|DSML|function_calls>".len()
                        };
                        self.pending.drain(..end + tag_len);
                        self.state = FilterState::Normal;
                    } else {
                        trim_tail_keep_chars(&mut self.pending, 36);
                        break;
                    }
                }
            }
        }
        out
    }

    /// Flushes any remaining safe visible text when a step finishes (never loses trailing words!).
    pub fn finish_step(&mut self) -> String {
        let mut out = String::new();
        if self.state == FilterState::Normal && !self.pending.is_empty() {
            let rem = std::mem::take(&mut self.pending);
            self.emit_visible(&rem, &mut out);
        } else {
            self.pending.clear();
            self.state = FilterState::Normal;
        }
        out
    }

    fn emit_visible(&mut self, text: &str, out: &mut String) {
        if text.is_empty() {
            return;
        }
        if !self.emitted_visible_in_this_step
            && self.had_visible_in_prior_step
            && !text.trim().is_empty()
        {
            out.push_str("\n\n");
        }
        if !text.trim().is_empty() {
            self.emitted_visible_in_this_step = true;
        }
        out.push_str(text);
    }
}

/// Finds the largest UTF-8-aligned prefix length of `s` that cannot be the start of a partial
/// `<｜DSML｜`, `<think>`, or ```` ```gearoffice- ```` marker.
fn safe_flush_prefix_len(s: &str) -> usize {
    let bytes = s.as_bytes();
    let max_lookback = 24usize.min(bytes.len());
    let start = bytes.len() - max_lookback;
    // Walk to a valid UTF-8 char boundary >= start
    let mut boundary = start;
    while boundary < bytes.len() && !s.is_char_boundary(boundary) {
        boundary += 1;
    }
    let tail = &s[boundary..];
    if let Some(rel) = tail.rfind(|c| c == '<' || c == '`') {
        boundary + rel
    } else {
        s.len()
    }
}

fn trim_tail_keep_chars(s: &mut String, keep_chars: usize) {
    let count = s.chars().count();
    if count > keep_chars {
        let drop_n = count - keep_chars;
        if let Some((byte_idx, _)) = s.char_indices().nth(drop_n) {
            s.drain(..byte_idx);
        }
    }
}

/// Coalesces rapid provider deltas into frame-aligned natural text clusters (zero 16ms typewriter lag!).
#[derive(Clone, Debug, Default)]
pub struct FrameDeltaBatcher {
    pending: String,
}

impl FrameDeltaBatcher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, delta: &str) {
        self.pending.push_str(delta);
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    /// Drains all buffered UTF-8 text in one frame flush.
    pub fn drain_all(&mut self) -> String {
        std::mem::take(&mut self.pending)
    }
}
