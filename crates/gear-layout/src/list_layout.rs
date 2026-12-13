// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Multilevel Numbering, Bullet Labels & List Restart Engine (`gear-layout` 1.2 / GearWriter 2.0, §2).

use std::collections::HashMap;

use gear_model_primitives::Twip;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListLevelFormat {
    pub ilvl: u8,
    pub start: u32,
    pub num_fmt: String,  // "decimal" | "lowerLetter" | "upperLetter" | "lowerRoman" | "upperRoman" | "bullet"
    pub lvl_text: String, // e.g. "%1.%2." or "•"
    pub indent_left: Twip,
    pub hanging: Twip,
}

/// Tracks active multilevel counters per `num_id` with automatic sub-level reset and explicit restart.
#[derive(Clone, Debug, Default)]
pub struct MultilevelListTracker {
    /// `num_id -> [counter; 9]` (OOXML supports levels 0..=8).
    counters: HashMap<u32, [u32; 9]>,
}

impl MultilevelListTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Explicitly restarts `num_id` at `ilvl` (and clears all deeper sub-levels).
    pub fn restart_level(&mut self, num_id: u32, ilvl: u8) {
        let lvl = (ilvl as usize).min(8);
        let arr = self.counters.entry(num_id).or_insert([0; 9]);
        for slot in &mut arr[lvl..] {
            *slot = 0;
        }
    }

    /// Advances `(num_id, ilvl)` and formats the resulting marker string (e.g. `"1.2."`, `"II."`, `"a)"`, `"•"`).
    pub fn next_label(&mut self, num_id: u32, level_formats: &[ListLevelFormat], ilvl: u8) -> String {
        let lvl = (ilvl as usize).min(8);
        let arr = self.counters.entry(num_id).or_insert([0; 9]);
        let start_val = level_formats
            .iter()
            .find(|f| f.ilvl == ilvl)
            .map(|f| f.start)
            .unwrap_or(1);

        if arr[lvl] == 0 {
            arr[lvl] = start_val;
        } else {
            arr[lvl] = arr[lvl].saturating_add(1);
        }
        // Reset all deeper sub-levels when a parent level advances (ECMA-376 §17.9.10).
        for slot in &mut arr[(lvl + 1)..] {
            *slot = 0;
        }

        let Some(fmt) = level_formats.iter().find(|f| f.ilvl == ilvl) else {
            return format!("{}.", arr[lvl]);
        };
        if fmt.num_fmt == "bullet" {
            return if fmt.lvl_text.is_empty() {
                "•".to_string()
            } else {
                fmt.lvl_text.clone()
            };
        }

        let mut out = fmt.lvl_text.clone();
        for k in 0..=lvl {
            let token = format!("%{}", k + 1);
            if out.contains(&token) {
                let k_fmt = level_formats
                    .iter()
                    .find(|f| f.ilvl as usize == k)
                    .map(|f| f.num_fmt.as_str())
                    .unwrap_or("decimal");
                let val = arr[k].max(1);
                let formatted = format_counter(val, k_fmt);
                out = out.replace(&token, &formatted);
            }
        }
        out
    }
}

fn format_counter(n: u32, num_fmt: &str) -> String {
    match num_fmt {
        "lowerLetter" => to_alpha(n, false),
        "upperLetter" => to_alpha(n, true),
        "lowerRoman" => to_roman(n).to_ascii_lowercase(),
        "upperRoman" => to_roman(n),
        _ => n.to_string(),
    }
}

fn to_alpha(mut n: u32, upper: bool) -> String {
    if n == 0 {
        return String::new();
    }
    let mut chars = Vec::new();
    while n > 0 {
        let rem = ((n - 1) % 26) as u8;
        let base = if upper { b'A' } else { b'a' };
        chars.push((base + rem) as char);
        n = (n - 1) / 26;
    }
    chars.into_iter().rev().collect()
}

fn to_roman(mut n: u32) -> String {
    const TABLE: &[(u32, &str)] = &[
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut out = String::new();
    for &(val, sym) in TABLE {
        while n >= val {
            out.push_str(sym);
            n -= val;
        }
    }
    out
}
