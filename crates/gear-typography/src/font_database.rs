// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Lazy Native OS Font Discovery & On-Demand Face Data Loading (§12, §20, §21).
//!
//! Guarantees:
//! - ZERO startup overhead: system fonts are discovered lazily on first typography query via `OnceLock`.
//! - NEVER keeps all OS font files resident in RAM: stores metadata only and loads font bytes
//!   on demand through a bounded face-data cache.
//! - Prioritizes exact requested Word font families (e.g. `Times New Roman`, `Arial`, `Calibri`,
//!   `Cambria`, `Aptos`) installed legally on the host OS without bundling proprietary fonts.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use crate::font::{
    FontDescriptor, FontFaceId, FontFaceInfo, FontResolution, FontStretch, FontStyle, FontWeight,
};

const MAX_CACHED_FACE_BYTES_ENTRIES: usize = 64;

static GLOBAL_FONT_DB: OnceLock<FontDatabase> = OnceLock::new();

/// Native OS font database with lazy initialization and bounded face-bytes cache.
pub struct FontDatabase {
    db: fontdb::Database,
    id_map: HashMap<FontFaceId, fontdb::ID>,
    info_map: HashMap<FontFaceId, FontFaceInfo>,
    /// Bounded cache of `(Arc<Vec<u8>>, face_index)` so we never pin hundreds of MB of OS fonts.
    face_bytes_cache: Mutex<HashMap<FontFaceId, (Arc<Vec<u8>>, u32)>>,
}

impl FontDatabase {
    /// Returns the process-wide lazily initialized system font database.
    /// Does zero work until the first typography/Writer call (§21).
    pub fn global() -> &'static Self {
        GLOBAL_FONT_DB.get_or_init(Self::load_system)
    }

    /// Loads system font metadata (paths + family/weight/style indices, NOT font file payloads).
    pub fn load_system() -> Self {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        Self::from_fontdb(db)
    }

    /// Creates an empty font database (useful for deterministic isolated tests).
    pub fn empty() -> Self {
        Self::from_fontdb(fontdb::Database::new())
    }

    /// Adds a single in-memory font binary (for tests or embedded open-source fonts).
    pub fn load_font_bytes(&mut self, bytes: Vec<u8>) {
        self.db.load_font_data(bytes);
        self.rebuild_indices();
    }

    fn from_fontdb(db: fontdb::Database) -> Self {
        let mut out = Self {
            db,
            id_map: HashMap::new(),
            info_map: HashMap::new(),
            face_bytes_cache: Mutex::new(HashMap::new()),
        };
        out.rebuild_indices();
        out
    }

    fn rebuild_indices(&mut self) {
        self.id_map.clear();
        self.info_map.clear();
        for (idx, face) in self.db.faces().enumerate() {
            let fid = FontFaceId((idx as u64) + 1);
            let family = face
                .families
                .first()
                .map(|(name, _)| name.clone())
                .unwrap_or_default();
            let path = match &face.source {
                fontdb::Source::File(p) => Some(p.clone()),
                fontdb::Source::SharedFile(p, _) => Some(p.clone()),
                fontdb::Source::Binary(_) => None,
            };
            self.id_map.insert(fid, face.id);
            self.info_map.insert(
                fid,
                FontFaceInfo {
                    id: fid,
                    family,
                    postscript_name: face.post_script_name.clone(),
                    weight: FontWeight(face.weight.0),
                    style: map_style_from_db(face.style),
                    stretch: map_stretch_from_db(face.stretch),
                    path,
                    face_index: face.index,
                    is_monospaced: face.monospaced,
                },
            );
        }
    }

    pub fn face_count(&self) -> usize {
        self.info_map.len()
    }

    pub fn face_info(&self, id: FontFaceId) -> Option<&FontFaceInfo> {
        self.info_map.get(&id)
    }

    /// Resolves `desc` prioritizing exact family match first; falls back to generic serif/sans
    /// ONLY when the exact family is not installed on the OS.
    pub fn resolve(&self, desc: &FontDescriptor) -> Option<FontResolution> {
        let exact_query = fontdb::Query {
            families: &[fontdb::Family::Name(&desc.family)],
            weight: fontdb::Weight(desc.weight.0),
            stretch: map_stretch_to_db(desc.stretch),
            style: map_style_to_db(desc.style),
        };
        if let Some(db_id) = self.db.query(&exact_query) {
            if let Some(fid) = self.find_face_id(db_id) {
                let actual_family = self
                    .info_map
                    .get(&fid)
                    .map(|i| i.family.clone())
                    .unwrap_or_else(|| desc.family.clone());
                return Some(FontResolution {
                    requested_family: desc.family.clone(),
                    actual_family,
                    face_id: fid,
                    is_fallback: false,
                });
            }
        }

        // Generic fallback chain (Times/Cambria -> Serif, otherwise SansSerif).
        let is_serif = desc.family.eq_ignore_ascii_case("Times New Roman")
            || desc.family.eq_ignore_ascii_case("Cambria")
            || desc.family.eq_ignore_ascii_case("Georgia")
            || desc.family.to_ascii_lowercase().contains("serif");
        let fallback_families = if is_serif {
            [
                fontdb::Family::Name("Times New Roman"),
                fontdb::Family::Serif,
                fontdb::Family::SansSerif,
            ]
        } else {
            [
                fontdb::Family::Name("Arial"),
                fontdb::Family::SansSerif,
                fontdb::Family::Serif,
            ]
        };
        let fallback_query = fontdb::Query {
            families: &fallback_families,
            weight: fontdb::Weight(desc.weight.0),
            stretch: map_stretch_to_db(desc.stretch),
            style: map_style_to_db(desc.style),
        };
        let db_id = self.db.query(&fallback_query)?;
        let fid = self.find_face_id(db_id)?;
        let actual_family = self
            .info_map
            .get(&fid)
            .map(|i| i.family.clone())
            .unwrap_or_default();
        Some(FontResolution {
            requested_family: desc.family.clone(),
            actual_family,
            face_id: fid,
            is_fallback: true,
        })
    }

    /// Loads font bytes for `id` on demand using a bounded cache (evicts when over limit).
    pub fn load_face_bytes(&self, id: FontFaceId) -> Option<(Arc<Vec<u8>>, u32)> {
        {
            let cache = self.face_bytes_cache.lock().unwrap();
            if let Some(hit) = cache.get(&id) {
                return Some(hit.clone());
            }
        }
        let &db_id = self.id_map.get(&id)?;
        let face = self.db.face(db_id)?;
        let index = face.index;
        let bytes: Vec<u8> = match &face.source {
            fontdb::Source::Binary(b) => b.as_ref().as_ref().to_vec(),
            fontdb::Source::File(p) => std::fs::read(p).ok()?,
            fontdb::Source::SharedFile(p, _) => std::fs::read(p).ok()?,
        };
        let arc = Arc::new(bytes);
        let mut cache = self.face_bytes_cache.lock().unwrap();
        if cache.len() >= MAX_CACHED_FACE_BYTES_ENTRIES {
            // Simple bounded eviction to cap resident font memory.
            if let Some(&evict_key) = cache.keys().next() {
                cache.remove(&evict_key);
            }
        }
        cache.insert(id, (Arc::clone(&arc), index));
        Some((arc, index))
    }

    /// Lists all discovered faces matching `family` (case-insensitive).
    pub fn faces_for_family(&self, family: &str) -> Vec<&FontFaceInfo> {
        self.info_map
            .values()
            .filter(|f| f.family.eq_ignore_ascii_case(family))
            .collect()
    }

    /// Returns candidate fallback face IDs for glyph coverage resolution.
    pub fn fallback_candidate_ids(&self, prefer_serif: bool) -> Vec<FontFaceId> {
        let preferred: &[&str] = if prefer_serif {
            &[
                "Times New Roman",
                "Cambria",
                "Segoe UI",
                "Arial",
                "Tahoma",
                "Segoe UI Symbol",
                "Segoe UI Emoji",
            ]
        } else {
            &[
                "Calibri",
                "Aptos",
                "Arial",
                "Segoe UI",
                "Tahoma",
                "Times New Roman",
                "Segoe UI Symbol",
                "Segoe UI Emoji",
            ]
        };
        let mut out = Vec::new();
        for name in preferred {
            if let Some(res) = self.resolve(&FontDescriptor::new(*name)) {
                if !res.is_fallback && !out.contains(&res.face_id) {
                    out.push(res.face_id);
                }
            }
        }
        out
    }

    pub fn font_path(&self, id: FontFaceId) -> Option<PathBuf> {
        self.info_map.get(&id).and_then(|i| i.path.clone())
    }

    fn find_face_id(&self, db_id: fontdb::ID) -> Option<FontFaceId> {
        self.id_map
            .iter()
            .find_map(|(&fid, &did)| (did == db_id).then_some(fid))
    }
}

fn map_style_from_db(s: fontdb::Style) -> FontStyle {
    match s {
        fontdb::Style::Normal => FontStyle::Normal,
        fontdb::Style::Italic => FontStyle::Italic,
        fontdb::Style::Oblique => FontStyle::Oblique,
    }
}

fn map_style_to_db(s: FontStyle) -> fontdb::Style {
    match s {
        FontStyle::Normal => fontdb::Style::Normal,
        FontStyle::Italic => fontdb::Style::Italic,
        FontStyle::Oblique => fontdb::Style::Oblique,
    }
}

fn map_stretch_from_db(s: fontdb::Stretch) -> FontStretch {
    match s {
        fontdb::Stretch::UltraCondensed => FontStretch::UltraCondensed,
        fontdb::Stretch::ExtraCondensed => FontStretch::ExtraCondensed,
        fontdb::Stretch::Condensed => FontStretch::Condensed,
        fontdb::Stretch::SemiCondensed => FontStretch::SemiCondensed,
        fontdb::Stretch::Normal => FontStretch::Normal,
        fontdb::Stretch::SemiExpanded => FontStretch::SemiExpanded,
        fontdb::Stretch::Expanded => FontStretch::Expanded,
        fontdb::Stretch::ExtraExpanded => FontStretch::ExtraExpanded,
        fontdb::Stretch::UltraExpanded => FontStretch::UltraExpanded,
    }
}

fn map_stretch_to_db(s: FontStretch) -> fontdb::Stretch {
    match s {
        FontStretch::UltraCondensed => fontdb::Stretch::UltraCondensed,
        FontStretch::ExtraCondensed => fontdb::Stretch::ExtraCondensed,
        FontStretch::Condensed => fontdb::Stretch::Condensed,
        FontStretch::SemiCondensed => fontdb::Stretch::SemiCondensed,
        FontStretch::Normal => fontdb::Stretch::Normal,
        FontStretch::SemiExpanded => fontdb::Stretch::SemiExpanded,
        FontStretch::Expanded => fontdb::Stretch::Expanded,
        FontStretch::ExtraExpanded => fontdb::Stretch::ExtraExpanded,
        FontStretch::UltraExpanded => fontdb::Stretch::UltraExpanded,
    }
}
