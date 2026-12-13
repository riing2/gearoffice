// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Power Query-Compatible Local Data Transformation Foundation (`gear-spreadsheet` 3.0, §6).
//!
//! Executes deterministic, offline, local-only tabular pipelines (CSV import, filter, project,
//! rename, sort, deduplicate, group-by sum/count) — NEVER executes external network queries
//! or untrusted VBA macros!

use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LocalDataTable {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

#[derive(Clone, Debug)]
pub enum TransformStep {
    FilterEquals { column: String, expected: String },
    FilterContains { column: String, needle: String },
    SelectColumns(Vec<String>),
    RenameColumn { from: String, to: String },
    SortByColumn { column: String, ascending: bool },
    DeduplicateByColumn(String),
    GroupBySumAndCount { key_column: String, value_column: String },
}

impl LocalDataTable {
    /// Parses a local UTF-8 CSV table cleanly (header + data rows).
    pub fn from_csv_local(csv: &str) -> Self {
        let mut lines = csv.lines().filter(|l| !l.trim().is_empty());
        let Some(header) = lines.next() else {
            return Self::default();
        };
        let columns: Vec<String> = header
            .split(',')
            .map(|s| s.trim().trim_matches('"').to_string())
            .collect();
        let col_n = columns.len();
        let rows = lines
            .map(|l| {
                let mut r: Vec<String> = l
                    .split(',')
                    .map(|s| s.trim().trim_matches('"').to_string())
                    .collect();
                r.resize(col_n, String::new());
                r
            })
            .collect();
        Self { columns, rows }
    }

    pub fn apply_pipeline(mut self, steps: &[TransformStep]) -> Result<Self, String> {
        for step in steps {
            self = self.apply_step(step)?;
        }
        Ok(self)
    }

    fn col_index(&self, name: &str) -> Result<usize, String> {
        self.columns
            .iter()
            .position(|c| c == name)
            .ok_or_else(|| format!("column '{name}' not found in table"))
    }

    fn apply_step(mut self, step: &TransformStep) -> Result<Self, String> {
        match step {
            TransformStep::FilterEquals { column, expected } => {
                let idx = self.col_index(column)?;
                self.rows
                    .retain(|r| r.get(idx).map(String::as_str) == Some(expected.as_str()));
                Ok(self)
            }
            TransformStep::FilterContains { column, needle } => {
                let idx = self.col_index(column)?;
                let q = needle.to_lowercase();
                self.rows.retain(|r| {
                    r.get(idx)
                        .is_some_and(|v| v.to_lowercase().contains(&q))
                });
                Ok(self)
            }
            TransformStep::SelectColumns(wanted) => {
                let mut indices = Vec::with_capacity(wanted.len());
                for w in wanted {
                    indices.push(self.col_index(w)?);
                }
                let new_rows = self
                    .rows
                    .into_iter()
                    .map(|r| {
                        indices
                            .iter()
                            .map(|&i| r.get(i).cloned().unwrap_or_default())
                            .collect()
                    })
                    .collect();
                Ok(Self {
                    columns: wanted.clone(),
                    rows: new_rows,
                })
            }
            TransformStep::RenameColumn { from, to } => {
                let idx = self.col_index(from)?;
                self.columns[idx] = to.clone();
                Ok(self)
            }
            TransformStep::SortByColumn { column, ascending } => {
                let idx = self.col_index(column)?;
                self.rows.sort_by(|a, b| {
                    let va = a.get(idx).map(String::as_str).unwrap_or("");
                    let vb = b.get(idx).map(String::as_str).unwrap_or("");
                    let ord = match (va.parse::<f64>(), vb.parse::<f64>()) {
                        (Ok(na), Ok(nb)) => na.total_cmp(&nb),
                        _ => va.cmp(vb),
                    };
                    if *ascending { ord } else { ord.reverse() }
                });
                Ok(self)
            }
            TransformStep::DeduplicateByColumn(column) => {
                let idx = self.col_index(column)?;
                let mut seen = HashSet::new();
                self.rows.retain(|r| {
                    let key = r.get(idx).cloned().unwrap_or_default();
                    seen.insert(key)
                });
                Ok(self)
            }
            TransformStep::GroupBySumAndCount {
                key_column,
                value_column,
            } => {
                let k_idx = self.col_index(key_column)?;
                let v_idx = self.col_index(value_column)?;
                let mut order: Vec<String> = Vec::new();
                let mut agg: HashMap<String, (f64, usize)> = HashMap::new();
                for r in &self.rows {
                    let key = r.get(k_idx).cloned().unwrap_or_default();
                    let val = r
                        .get(v_idx)
                        .and_then(|s| s.parse::<f64>().ok())
                        .unwrap_or(0.0);
                    let entry = agg.entry(key.clone()).or_insert_with(|| {
                        order.push(key);
                        (0.0, 0)
                    });
                    entry.0 += val;
                    entry.1 += 1;
                }
                let rows = order
                    .into_iter()
                    .map(|k| {
                        let (sum, cnt) = agg[&k];
                        vec![k, sum.to_string(), cnt.to_string()]
                    })
                    .collect();
                Ok(Self {
                    columns: vec![
                        key_column.clone(),
                        format!("Sum_{value_column}"),
                        "Count".to_string(),
                    ],
                    rows,
                })
            }
        }
    }
}
