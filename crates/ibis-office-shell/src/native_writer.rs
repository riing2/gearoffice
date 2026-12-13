// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice contributors.
//! Opt-In Production Integration for `gear-writer` 1.0 + `gear-render` 1.0 + `gear-layout` 1.1
//! + `gear-writer-formats` 1.1 + `gear-typography` 1.1 (§2, §25, §26).
//!
//! Key P0 Guarantees:
//! - **Completeness-Aware, Byte-Budgeted Cache (§2):** Cache keys explicitly separate
//!   `LayoutCompleteness::{FirstPagePreview, PartialPages(n), Complete}` + `font_env_version`
//!   and enforce a `16 MiB` memory ceiling — NEVER returning a 1-page preview when a caller
//!   requests `Complete` layout!
//! - **Safe Opt-In Feature Gate (§26):** Defaults to `NativeWordMode::Legacy` so unverified
//!   builds NEVER disrupt legacy DOCX editing. Opt-in via `GEAROFFICE_NATIVE_WORD=preview|edit`
//!   and strictly gated by `LayoutCapabilityGate`.
//! - **Mandatory `SourceIdentity` (§4, §23):** Production targeted saves NEVER pass `None`.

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
use gear_writer::{NativeWordSession, WriterError};
#[cfg(not(target_family = "wasm"))]
use gear_writer_formats::{
    WordChangeset, WordInspectionSummary, WordSaveReport, WriterFormatError, read_word_file,
    save_word_changeset_lossless,
};

#[cfg(not(target_family = "wasm"))]
const MAX_CACHED_WORD_PREVIEWS: usize = 8;
#[cfg(not(target_family = "wasm"))]
const MAX_WORD_PREVIEW_CACHE_BYTES: usize = 16 * 1024 * 1024; // 16 MiB ceiling

/// Safe runtime feature gate (§26): defaults to `Legacy` until verified.
#[cfg(not(target_family = "wasm"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeWordMode {
    Legacy,
    NativeReadOnlyPreview,
    NativeEditableOptIn,
}

#[cfg(not(target_family = "wasm"))]
pub fn configured_native_word_mode() -> NativeWordMode {
    match std::env::var("GEAROFFICE_NATIVE_WORD")
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "preview" | "readonly" => NativeWordMode::NativeReadOnlyPreview,
        "edit" | "editable" => NativeWordMode::NativeEditableOptIn,
        _ => NativeWordMode::Legacy,
    }
}

/// Explicit pagination completeness level so partial previews NEVER satisfy full-layout requests (§2)!
#[cfg(not(target_family = "wasm"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LayoutCompleteness {
    FirstPagePreview,
    PartialPages(u32),
    Complete,
}

#[cfg(not(target_family = "wasm"))]
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct WordPreviewCacheKey {
    path: PathBuf,
    source_identity: SourceIdentity,
    completeness: LayoutCompleteness,
    font_env_version: u64,
}

/// Cached on-demand native Word inspection & capability-gated `GearLayout` snapshot.
#[cfg(not(target_family = "wasm"))]
#[derive(Clone, Debug)]
pub struct NativeWordPreview {
    pub source_identity: SourceIdentity,
    pub summary: WordInspectionSummary,
    pub capability_gate: LayoutCapabilityGate,
    pub completeness: LayoutCompleteness,
    pub layout_snapshot: Option<Arc<LayoutSnapshot>>,
    pub estimated_bytes: usize,
}

#[cfg(not(target_family = "wasm"))]
struct BoundedWordPreviewCache {
    entries: HashMap<WordPreviewCacheKey, Arc<NativeWordPreview>>,
    order: VecDeque<WordPreviewCacheKey>,
    current_bytes: usize,
}

#[cfg(not(target_family = "wasm"))]
static WORD_PREVIEW_CACHE: OnceLock<Mutex<BoundedWordPreviewCache>> = OnceLock::new();

#[cfg(not(target_family = "wasm"))]
fn preview_cache() -> &'static Mutex<BoundedWordPreviewCache> {
    WORD_PREVIEW_CACHE.get_or_init(|| {
        Mutex::new(BoundedWordPreviewCache {
            entries: HashMap::new(),
            order: VecDeque::new(),
            current_bytes: 0,
        })
    })
}

/// On-demand, completeness-aware, byte-budgeted Word inspection + `GearLayout` preview (§2, §25).
#[cfg(not(target_family = "wasm"))]
pub fn inspect_or_layout_word_on_demand(
    path: &Path,
    requested: LayoutCompleteness,
) -> Result<Arc<NativeWordPreview>, WriterFormatError> {
    let cur_id = SourceIdentity::capture(path)?;
    let font_env_version = 1u64;
    let exact_key = WordPreviewCacheKey {
        path: path.to_path_buf(),
        source_identity: cur_id.clone(),
        completeness: requested,
        font_env_version,
    };
    let complete_key = WordPreviewCacheKey {
        path: path.to_path_buf(),
        source_identity: cur_id,
        completeness: LayoutCompleteness::Complete,
        font_env_version,
    };

    if let Ok(cache) = preview_cache().lock() {
        // A Complete snapshot satisfies any request, but a FirstPagePreview NEVER satisfies Complete!
        if let Some(hit) = cache.entries.get(&complete_key) {
            return Ok(Arc::clone(hit));
        }
        if requested != LayoutCompleteness::Complete {
            if let Some(hit) = cache.entries.get(&exact_key) {
                return Ok(Arc::clone(hit));
            }
        }
    }

    let pkg = read_word_file(path)?;
    let summary = pkg.inspection_summary();
    let gate = LayoutCapabilityGate::evaluate(&pkg.document);

    let max_pages = match requested {
        LayoutCompleteness::FirstPagePreview => Some(1),
        LayoutCompleteness::PartialPages(n) => Some(n.max(1)),
        LayoutCompleteness::Complete => None,
    };

    let layout_snapshot = if gate.native_render_supported {
        let db = FontDatabase::global();
        let opts = PaginationOptions {
            max_pages,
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

    let actual_completeness = match &layout_snapshot {
        Some(s) if s.is_complete => LayoutCompleteness::Complete,
        _ => requested,
    };
    let estimated_bytes = layout_snapshot
        .as_ref()
        .map(|s| s.diagnostics.estimated_memory_bytes)
        .unwrap_or(1024);

    let preview = Arc::new(NativeWordPreview {
        source_identity: pkg.index.source_identity,
        summary,
        capability_gate: gate,
        completeness: actual_completeness,
        layout_snapshot,
        estimated_bytes,
    });

    let store_key = WordPreviewCacheKey {
        completeness: actual_completeness,
        ..exact_key
    };
    if let Ok(mut cache) = preview_cache().lock() {
        if let Some(prev) = cache.entries.remove(&store_key) {
            cache.current_bytes = cache.current_bytes.saturating_sub(prev.estimated_bytes);
            cache.order.retain(|k| k != &store_key);
        }
        while !cache.entries.is_empty()
            && (cache.entries.len() >= MAX_CACHED_WORD_PREVIEWS
                || cache.current_bytes.saturating_add(estimated_bytes)
                    > MAX_WORD_PREVIEW_CACHE_BYTES)
        {
            if let Some(old_key) = cache.order.pop_front() {
                if let Some(old) = cache.entries.remove(&old_key) {
                    cache.current_bytes = cache.current_bytes.saturating_sub(old.estimated_bytes);
                }
            } else {
                break;
            }
        }
        cache.current_bytes = cache.current_bytes.saturating_add(estimated_bytes);
        cache.entries.insert(store_key.clone(), Arc::clone(&preview));
        cache.order.push_back(store_key);
    }

    Ok(preview)
}

/// Opens a full opt-in `NativeWordSession` ONLY when `configured_native_word_mode()` is enabled
/// and the document satisfies `LayoutCapabilityGate` (§25, §26).
#[cfg(not(target_family = "wasm"))]
pub fn open_native_word_session_opt_in(
    path: &Path,
    progressive_first_page: bool,
) -> Result<Option<NativeWordSession>, WriterError> {
    let mode = configured_native_word_mode();
    if mode == NativeWordMode::Legacy {
        return Ok(None);
    }
    let db = FontDatabase::global();
    let session = NativeWordSession::open(path, db, progressive_first_page)?;
    match mode {
        NativeWordMode::NativeReadOnlyPreview if !session.capability_gate.native_render_supported => {
            Ok(None)
        }
        NativeWordMode::NativeEditableOptIn if !session.can_edit_natively() => Ok(None),
        _ => Ok(Some(session)),
    }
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

/// Dispatches keyboard navigation, grapheme-safe Backspace/Delete, Undo/Redo, and character
/// input directly to `NativeWordSession::execute()` when opt-in editable mode is active (§3, §5).
#[cfg(not(target_family = "wasm"))]
pub fn dispatch_native_word_keydown(
    session: &Arc<Mutex<NativeWordSession>>,
    key: &str,
    key_char: Option<&str>,
    ctrl: bool,
    shift: bool,
) -> Result<bool, WriterError> {
    if configured_native_word_mode() != NativeWordMode::NativeEditableOptIn {
        return Ok(false);
    }
    let cmd = if ctrl && key.eq_ignore_ascii_case("z") {
        Some(gear_writer::WriterCommand::Undo)
    } else if ctrl && key.eq_ignore_ascii_case("y") {
        Some(gear_writer::WriterCommand::Redo)
    } else if ctrl && key == "home" {
        Some(gear_writer::WriterCommand::Navigate {
            kind: gear_writer::NavigationKind::DocumentStart,
            extend_selection: shift,
        })
    } else if ctrl && key == "end" {
        Some(gear_writer::WriterCommand::Navigate {
            kind: gear_writer::NavigationKind::DocumentEnd,
            extend_selection: shift,
        })
    } else {
        match key {
            "left" => Some(gear_writer::WriterCommand::Navigate {
                kind: gear_writer::NavigationKind::Left,
                extend_selection: shift,
            }),
            "right" => Some(gear_writer::WriterCommand::Navigate {
                kind: gear_writer::NavigationKind::Right,
                extend_selection: shift,
            }),
            "home" => Some(gear_writer::WriterCommand::Navigate {
                kind: gear_writer::NavigationKind::Home,
                extend_selection: shift,
            }),
            "end" => Some(gear_writer::WriterCommand::Navigate {
                kind: gear_writer::NavigationKind::End,
                extend_selection: shift,
            }),
            "backspace" => Some(gear_writer::WriterCommand::Backspace),
            "delete" => Some(gear_writer::WriterCommand::DeleteForward),
            _ if !ctrl => key_char
                .filter(|s| !s.is_empty() && !s.chars().all(char::is_control))
                .map(|s| gear_writer::WriterCommand::InsertText {
                    text: s.to_string(),
                    coalesce: true,
                }),
            _ => None,
        }
    };

    let Some(cmd) = cmd else {
        return Ok(false);
    };
    let mut guard = session
        .lock()
        .map_err(|_| WriterError::InvalidTarget("NativeWordSession lock poisoned".to_string()))?;
    let db = FontDatabase::global();
    guard.execute(cmd, db)?;
    Ok(true)
}

/// Connects Ribbon formatting controls directly to `NativeWordSession::execute()` (§4).
#[cfg(not(target_family = "wasm"))]
#[allow(clippy::too_many_arguments)]
pub fn dispatch_native_word_ribbon_format(
    session: &Arc<Mutex<NativeWordSession>>,
    bold: Option<bool>,
    italic: Option<bool>,
    font_size: Option<gear_model_primitives::HalfPoint>,
    font_ascii: Option<String>,
    color: Option<gear_model_primitives::ColorSpec>,
    align: Option<gear_writer_model::ParagraphAlign>,
) -> Result<(), WriterError> {
    let mut guard = session
        .lock()
        .map_err(|_| WriterError::InvalidTarget("NativeWordSession lock poisoned".to_string()))?;
    let db = FontDatabase::global();
    let pos = guard.selection.focus;
    if bold.is_some()
        || italic.is_some()
        || font_size.is_some()
        || font_ascii.is_some()
        || color.is_some()
    {
        guard.execute(
            gear_writer::WriterCommand::SetRunFormatting {
                body_paragraph_index: pos.body_paragraph_index,
                run_index: pos.run_index,
                bold,
                italic,
                font_size,
                font_ascii,
                color,
            },
            db,
        )?;
    }
    if let Some(a) = align {
        guard.execute(
            gear_writer::WriterCommand::SetParagraphAlignment {
                body_paragraph_index: pos.body_paragraph_index,
                align: a,
            },
            db,
        )?;
    }
    Ok(())
}


/// Returns live Word Count & Document Statistics from an active `NativeWordSession` (GearWriter 2.0).
#[cfg(not(target_family = "wasm"))]
pub fn native_word_statistics(
    session: &Arc<Mutex<NativeWordSession>>,
) -> Option<gear_writer::DocumentStatistics> {
    let guard = session.lock().ok()?;
    Some(gear_writer::compute_word_statistics(&guard))
}

/// Returns Navigation Pane headings mapped to exact layout page numbers (GearWriter 2.0).
#[cfg(not(target_family = "wasm"))]
pub fn native_word_navigation_outline(
    session: &Arc<Mutex<NativeWordSession>>,
) -> Vec<gear_writer::NavigationHeading> {
    session
        .lock()
        .ok()
        .map(|g| gear_writer::extract_navigation_outline(&g))
        .unwrap_or_default()
}

/// Runs transactional Find & Replace through validated `NativeWordSession` commands (GearWriter 2.0).
#[cfg(not(target_family = "wasm"))]
pub fn dispatch_native_word_find_replace(
    session: &Arc<Mutex<NativeWordSession>>,
    needle: &str,
    replacement: &str,
    case_sensitive: bool,
) -> Result<usize, WriterError> {
    let mut guard = session
        .lock()
        .map_err(|_| WriterError::InvalidTarget("NativeWordSession lock poisoned".to_string()))?;
    let db = FontDatabase::global();
    gear_writer::replace_all_via_commands(&mut guard, needle, replacement, case_sensitive, db)
}
