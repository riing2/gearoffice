// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice contributors.
//! First Safe, On-Demand, Cached Production Consumer for:
//! - `gear-writer-formats` 1.1 (run-aware lossless DOCX/DOCM/DOTX/DOTM)
//! - `gear-typography` 1.1 (lazy OS font resolution, zero silent glyph loss)
//! - `gear-layout` 1.0 (capability-gated read-only page/paragraph/line geometry provider)
//!
//! P1 Performance Guarantee (§29):
//! - NEVER unconditionally double-parses every Word file opened by the legacy Word path!
//! - Runs strictly on demand (for native Word preview, geometry inspection, or targeted save)
//!   and caches `(PathBuf, SourceIdentity)` entries in a bounded 8-document LRU cache.
//! - Requires explicit `SourceIdentity` for production targeted saves (§4 — NEVER passes `None`!).

#[cfg(not(target_family = "wasm"))]
use std::collections::{HashMap, VecDeque};
#[cfg(not(target_family = "wasm"))]
use std::path::{Path, PathBuf};
#[cfg(not(target_family = "wasm"))]
use std::sync::{Arc, Mutex, OnceLock};

#[cfg(not(target_family = "wasm"))]
use gear_layout::{LayoutCapabilityGate, LayoutSnapshot, PaginationOptions};
#[cfg(not(target_family = "wasm"))]
use gear_ooxml::SourceIdentity;
#[cfg(not(target_family = "wasm"))]
use gear_typography::FontDatabase;
#[cfg(not(target_family = "wasm"))]
use gear_writer_formats::{
    WordChangeset, WordInspectionSummary, WordSaveReport, WriterFormatError, read_word_file,
    save_word_changeset_lossless,
};

#[cfg(not(target_family = "wasm"))]
const MAX_CACHED_WORD_PREVIEWS: usize = 8;

/// Cached on-demand native Word inspection & capability-gated `GearLayout` snapshot.
#[cfg(not(target_family = "wasm"))]
#[derive(Clone, Debug)]
pub struct NativeWordPreview {
    pub source_identity: SourceIdentity,
    pub summary: WordInspectionSummary,
    pub capability_gate: LayoutCapabilityGate,
    /// Populated ONLY when `capability_gate.eligible_for_native_preview == true` (§34, §36).
    /// Documents with unsupported features fall back safely to the legacy Word renderer.
    pub layout_snapshot: Option<Arc<LayoutSnapshot>>,
}

#[cfg(not(target_family = "wasm"))]
struct BoundedWordPreviewCache {
    entries: HashMap<(PathBuf, SourceIdentity), Arc<NativeWordPreview>>,
    order: VecDeque<(PathBuf, SourceIdentity)>,
}

#[cfg(not(target_family = "wasm"))]
static WORD_PREVIEW_CACHE: OnceLock<Mutex<BoundedWordPreviewCache>> = OnceLock::new();

#[cfg(not(target_family = "wasm"))]
fn preview_cache() -> &'static Mutex<BoundedWordPreviewCache> {
    WORD_PREVIEW_CACHE.get_or_init(|| {
        Mutex::new(BoundedWordPreviewCache {
            entries: HashMap::new(),
            order: VecDeque::new(),
        })
    })
}

/// On-demand, cached Word inspection + capability-gated `GearLayout` preview provider (§29, §34).
///
/// - When `progressive_first_page == true`, paginates ONLY page 1 immediately (§30).
/// - When the document contains unsupported features (Track Changes, floating DrawingML, unknown
///   body blocks), `layout_snapshot` stays `None` and `capability_gate.unsupported_reasons` explains
///   why the verified legacy Word path must be used (§36).
#[cfg(not(target_family = "wasm"))]
pub fn inspect_or_layout_word_on_demand(
    path: &Path,
    progressive_first_page: bool,
) -> Result<Arc<NativeWordPreview>, WriterFormatError> {
    let cur_id = SourceIdentity::capture(path)?;
    let cache_key = (path.to_path_buf(), cur_id.clone());

    if let Ok(cache) = preview_cache().lock() {
        if let Some(hit) = cache.entries.get(&cache_key) {
            if !progressive_first_page
                || hit
                    .layout_snapshot
                    .as_ref()
                    .is_none_or(|s| s.is_complete || s.page_count() >= 1)
            {
                return Ok(Arc::clone(hit));
            }
        }
    }

    let pkg = read_word_file(path)?;
    let summary = pkg.inspection_summary();
    let gate = LayoutCapabilityGate::evaluate(&pkg.document);

    let layout_snapshot = if gate.eligible_for_native_preview {
        let db = FontDatabase::global();
        let opts = PaginationOptions {
            max_pages: if progressive_first_page { Some(1) } else { None },
            mirror_margins: pkg.settings.mirror_margins,
            default_tab_stop_emu: pkg
                .settings
                .default_tab_stop
                .and_then(|t| t.to_emu())
                .unwrap_or(gear_model_primitives::Emu(457_200)),
        };
        Some(Arc::new(LayoutSnapshot::build(&pkg.document, db, opts)))
    } else {
        None
    };

    let preview = Arc::new(NativeWordPreview {
        source_identity: pkg.index.source_identity,
        summary,
        capability_gate: gate,
        layout_snapshot,
    });

    if let Ok(mut cache) = preview_cache().lock() {
        if !cache.entries.contains_key(&cache_key) {
            while cache.entries.len() >= MAX_CACHED_WORD_PREVIEWS {
                if let Some(old) = cache.order.pop_front() {
                    cache.entries.remove(&old);
                } else {
                    break;
                }
            }
            cache.order.push_back(cache_key.clone());
        }
        cache.entries.insert(cache_key, Arc::clone(&preview));
    }

    Ok(preview)
}

/// Applies a run-aware targeted lossless Word changeset with MANDATORY `SourceIdentity` verification (§4).
#[cfg(not(target_family = "wasm"))]
pub fn apply_targeted_word_changeset(
    src_path: &Path,
    dst_path: &Path,
    changeset: &WordChangeset,
    expected_identity: &SourceIdentity,
) -> Result<WordSaveReport, WriterFormatError> {
    save_word_changeset_lossless(src_path, dst_path, changeset, Some(expected_identity))
}
