// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Vietnam Legal Knowledge Base & Local Hybrid BM25 RAG Engine (`upgrade.md` §12–§15).
//!
//! Design principles:
//! - Structured 19-field legal metadata (`LegalDocument`) + article/clause index (`LegalArticle`).
//! - Effective status tracking: `ConHieuLuc`, `HetHieuLuc`, `HetHieuLucMotPhan`,
//!   `SuaDoiBoSung`, `ChuaCoHieuLuc`, `ChuaXacMinh`.
//! - Zero hallucination / zero fabricated articles: ONLY verified official Vietnamese legal
//!   records are pre-seeded, and organizations can import additional local official JSON datasets.
//! - Unknown citations ALWAYS return `EffectiveStatus::ChuaXacMinh` with the mandatory message:
//!   `"Căn cứ pháp lý này chưa được xác minh đầy đủ."`

use std::collections::{HashMap, HashSet};
use std::sync::{OnceLock, RwLock};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// Mandatory notice whenever a legal citation cannot be verified in the Knowledge Base (`upgrade.md` §15).
pub const UNVERIFIED_CITATION_NOTICE: &str = "Căn cứ pháp lý này chưa được xác minh đầy đủ.";

/// Effective legal status of a Vietnamese legal document (`upgrade.md` §13).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectiveStatus {
    ConHieuLuc,
    HetHieuLuc,
    HetHieuLucMotPhan,
    SuaDoiBoSung,
    ChuaCoHieuLuc,
    ChuaXacMinh,
}

impl EffectiveStatus {
    pub fn as_code(self) -> &'static str {
        match self {
            Self::ConHieuLuc => "con_hieu_luc",
            Self::HetHieuLuc => "het_hieu_luc",
            Self::HetHieuLucMotPhan => "het_hieu_luc_mot_phan",
            Self::SuaDoiBoSung => "sua_doi_bo_sung",
            Self::ChuaCoHieuLuc => "chua_co_hieu_luc",
            Self::ChuaXacMinh => "chua_xac_minh",
        }
    }

    pub fn label_vi(self) -> &'static str {
        match self {
            Self::ConHieuLuc => "Còn hiệu lực",
            Self::HetHieuLuc => "Hết hiệu lực",
            Self::HetHieuLucMotPhan => "Hết hiệu lực một phần",
            Self::SuaDoiBoSung => "Đã được sửa đổi, bổ sung",
            Self::ChuaCoHieuLuc => "Chưa có hiệu lực",
            Self::ChuaXacMinh => "Chưa xác minh",
        }
    }

    pub fn from_code(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "con_hieu_luc" | "còn hiệu lực" | "active" => Self::ConHieuLuc,
            "het_hieu_luc" | "hết hiệu lực" | "expired" | "repealed" => Self::HetHieuLuc,
            "het_hieu_luc_mot_phan" | "hết hiệu lực một phần" => Self::HetHieuLucMotPhan,
            "sua_doi_bo_sung" | "sửa đổi, bổ sung" | "amended" => Self::SuaDoiBoSung,
            "chua_co_hieu_luc" | "chưa có hiệu lực" => Self::ChuaCoHieuLuc,
            _ => Self::ChuaXacMinh,
        }
    }
}

/// Structured article / clause / appendix entry inside a [`LegalDocument`].
#[derive(Clone, Debug)]
pub struct LegalArticle {
    pub dieu: String,
    pub khoan: Option<String>,
    pub diem: Option<String>,
    pub tieu_de: String,
    pub noi_dung: String,
    pub phu_luc: Option<String>,
}

impl LegalArticle {
    pub fn to_json(&self) -> Value {
        json!({
            "dieu": self.dieu,
            "khoan": self.khoan,
            "diem": self.diem,
            "tieu_de": self.tieu_de,
            "noi_dung": self.noi_dung,
            "phu_luc": self.phu_luc,
        })
    }
}

/// Complete 19-field metadata structure for a Vietnamese legal document (`upgrade.md` §13).
#[derive(Clone, Debug)]
pub struct LegalDocument {
    pub so_ky_hieu: String,
    pub loai_van_ban: String,
    pub ten_van_ban: String,
    pub co_quan_ban_hanh: String,
    pub ngay_ban_hanh: String,
    pub ngay_hieu_luc: String,
    pub tinh_trang_hieu_luc: EffectiveStatus,
    pub van_ban_thay_the: Vec<String>,
    pub van_ban_sua_doi_bo_sung: Vec<String>,
    pub van_ban_huong_dan: Vec<String>,
    pub linh_vuc: Vec<String>,
    pub pham_vi_ap_dung: String,
    pub dieu_khoan: Vec<LegalArticle>,
    pub nguon_chinh_thuc: String,
    pub url_chinh_thuc: String,
    pub ngay_cap_nhat: String,
    pub checksum: String,
    pub version_id: String,
    pub trich_yeu: String,
}

impl LegalDocument {
    pub fn compute_checksum(so_ky_hieu: &str, ten_van_ban: &str, version_id: &str) -> String {
        let mut h = Sha256::new();
        h.update(so_ky_hieu.as_bytes());
        h.update(b"|");
        h.update(ten_van_ban.as_bytes());
        h.update(b"|");
        h.update(version_id.as_bytes());
        format!("{:x}", h.finalize())
    }

    /// Returns `true` when this legal document governs administrative clerical/formatting rules only
    /// (e.g. Nghị định 30/2020/NĐ-CP) and must NOT be inserted into substantive `Căn cứ ...`
    /// unless the document itself is about clerical/archival work.
    pub fn is_formatting_only(&self) -> bool {
        normalize_symbol(&self.so_ky_hieu) == "30/2020/ND-CP"
    }

    /// Returns `true` when this legal document applies strictly to national referendums decided by
    /// the National Assembly (Luật Trưng cầu ý dân 96/2015/QH13), NOT grassroots consultation.
    pub fn is_national_referendum_only(&self) -> bool {
        normalize_symbol(&self.so_ky_hieu) == "96/2015/QH13"
    }

    pub fn to_citation_json(&self, matched_article: Option<&LegalArticle>) -> Value {
        json!({
            "so_ky_hieu": self.so_ky_hieu,
            "loai_van_ban": self.loai_van_ban,
            "ten_van_ban": self.ten_van_ban,
            "co_quan_ban_hanh": self.co_quan_ban_hanh,
            "ngay_ban_hanh": self.ngay_ban_hanh,
            "ngay_hieu_luc": self.ngay_hieu_luc,
            "tinh_trang_hieu_luc": self.tinh_trang_hieu_luc.as_code(),
            "tinh_trang_label": self.tinh_trang_hieu_luc.label_vi(),
            "van_ban_thay_the": self.van_ban_thay_the,
            "van_ban_sua_doi_bo_sung": self.van_ban_sua_doi_bo_sung,
            "van_ban_huong_dan": self.van_ban_huong_dan,
            "linh_vuc": self.linh_vuc,
            "pham_vi_ap_dung": self.pham_vi_ap_dung,
            "nguon_chinh_thuc": self.nguon_chinh_thuc,
            "url_chinh_thuc": self.url_chinh_thuc,
            "ngay_cap_nhat": self.ngay_cap_nhat,
            "trich_yeu": self.trich_yeu,
            "dieu_khoan_lien_quan": matched_article.map(LegalArticle::to_json),
        })
    }
}

/// Ranked search hit returned by [`LegalKnowledgeBase::search`].
#[derive(Clone, Debug)]
pub struct LegalSearchHit {
    pub document: LegalDocument,
    pub matched_article: Option<LegalArticle>,
    pub score: f64,
    pub warning: Option<String>,
}

impl LegalSearchHit {
    pub fn to_json(&self) -> Value {
        let mut v = self.document.to_citation_json(self.matched_article.as_ref());
        if let Some(obj) = v.as_object_mut() {
            obj.insert("score".into(), json!((self.score * 100.0).round() / 100.0));
            obj.insert("warning".into(), json!(self.warning));
        }
        v
    }
}

/// Result of verifying a specific Vietnamese legal citation (`upgrade.md` §14 & §15).
#[derive(Clone, Debug)]
pub struct CitationVerification {
    pub query: String,
    pub verified: bool,
    pub status: EffectiveStatus,
    pub status_label: String,
    pub message: String,
    pub document: Option<LegalDocument>,
    pub replacement_notice: Option<String>,
    pub amendment_notice: Option<String>,
}

impl CitationVerification {
    pub fn to_json(&self) -> Value {
        json!({
            "query": self.query,
            "verified": self.verified,
            "status": self.status.as_code(),
            "status_label": self.status_label,
            "message": self.message,
            "replacement_notice": self.replacement_notice,
            "amendment_notice": self.amendment_notice,
            "citation": self.document.as_ref().map(|d| d.to_citation_json(None)),
        })
    }
}

/// Local Vietnam Legal Knowledge Base with Vietnamese diacritic-insensitive hybrid BM25 search
/// and official citation/effective-status resolution.
pub struct LegalKnowledgeBase {
    docs: Vec<LegalDocument>,
}

impl Default for LegalKnowledgeBase {
    fn default() -> Self {
        Self::with_builtin_vietnam_corpus()
    }
}

static GLOBAL_LEGAL_KB: OnceLock<RwLock<LegalKnowledgeBase>> = OnceLock::new();

/// Process-wide shared Vietnam Legal Knowledge Base (pre-seeded + runtime extensible).
pub fn global_legal_kb() -> &'static RwLock<LegalKnowledgeBase> {
    GLOBAL_LEGAL_KB.get_or_init(|| RwLock::new(LegalKnowledgeBase::with_builtin_vietnam_corpus()))
}

impl LegalKnowledgeBase {
    /// Creates an empty knowledge base (useful for unit tests or custom agency-only corpora).
    pub fn empty() -> Self {
        Self { docs: Vec::new() }
    }

    /// Creates the verified baseline Vietnam Legal Knowledge Base.
    pub fn with_builtin_vietnam_corpus() -> Self {
        let mut kb = Self::empty();
        for doc in builtin_vietnam_documents() {
            kb.add_document(doc);
        }
        kb
    }

    pub fn len(&self) -> usize {
        self.docs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.docs.is_empty()
    }

    pub fn documents(&self) -> &[LegalDocument] {
        &self.docs
    }

    /// Latest verification/update date across entries in the local offline KB.
    pub fn last_verified_date(&self) -> &str {
        self.docs
            .iter()
            .map(|d| d.ngay_cap_nhat.as_str())
            .filter(|s| !s.is_empty() && *s != "local")
            .max()
            .unwrap_or("2026-04-01")
    }

    /// Adds or replaces a [`LegalDocument`] by normalized `so_ky_hieu`.
    pub fn add_document(&mut self, doc: LegalDocument) {
        let key = normalize_symbol(&doc.so_ky_hieu);
        if let Some(slot) = self.docs.iter_mut().find(|d| normalize_symbol(&d.so_ky_hieu) == key) {
            *slot = doc;
        } else {
            self.docs.push(doc);
        }
    }

    /// Imports one or more custom local official legal documents from JSON (`upgrade.md` §13).
    pub fn import_from_json(&mut self, val: &Value) -> Result<usize, String> {
        let items: Vec<&Value> = match val {
            Value::Array(arr) => arr.iter().collect(),
            Value::Object(_) => vec![val],
            _ => return Err("Legal KB JSON must be an object or array of legal document objects.".into()),
        };
        let mut imported = 0usize;
        for item in items {
            let so_ky_hieu = item
                .get("so_ky_hieu")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Missing `so_ky_hieu` in legal document.".to_string())?
                .to_string();
            let ten_van_ban = item
                .get("ten_van_ban")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| format!("Missing `ten_van_ban` for {so_ky_hieu}."))?
                .to_string();
            let str_or = |k: &str, def: &str| {
                item.get(k)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(def)
                    .to_string()
            };
            let list_of = |k: &str| -> Vec<String> {
                item.get(k)
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                    .unwrap_or_default()
            };
            let version_id = str_or("version_id", "local-custom-1");
            let mut dieu_khoan = Vec::new();
            if let Some(arr) = item.get("dieu_khoan").and_then(Value::as_array) {
                for a in arr {
                    if let (Some(dieu), Some(noi_dung)) = (
                        a.get("dieu").and_then(Value::as_str),
                        a.get("noi_dung").and_then(Value::as_str),
                    ) {
                        dieu_khoan.push(LegalArticle {
                            dieu: dieu.to_string(),
                            khoan: a.get("khoan").and_then(Value::as_str).map(str::to_string),
                            diem: a.get("diem").and_then(Value::as_str).map(str::to_string),
                            tieu_de: a.get("tieu_de").and_then(Value::as_str).unwrap_or("").to_string(),
                            noi_dung: noi_dung.to_string(),
                            phu_luc: a.get("phu_luc").and_then(Value::as_str).map(str::to_string),
                        });
                    }
                }
            }
            let checksum = LegalDocument::compute_checksum(&so_ky_hieu, &ten_van_ban, &version_id);
            let doc = LegalDocument {
                so_ky_hieu,
                loai_van_ban: str_or("loai_van_ban", "Văn bản pháp luật"),
                ten_van_ban,
                co_quan_ban_hanh: str_or("co_quan_ban_hanh", "Cơ quan có thẩm quyền"),
                ngay_ban_hanh: str_or("ngay_ban_hanh", "Chưa cập nhật"),
                ngay_hieu_luc: str_or("ngay_hieu_luc", "Chưa cập nhật"),
                tinh_trang_hieu_luc: EffectiveStatus::from_code(&str_or("tinh_trang_hieu_luc", "chua_xac_minh")),
                van_ban_thay_the: list_of("van_ban_thay_the"),
                van_ban_sua_doi_bo_sung: list_of("van_ban_sua_doi_bo_sung"),
                van_ban_huong_dan: list_of("van_ban_huong_dan"),
                linh_vuc: list_of("linh_vuc"),
                pham_vi_ap_dung: str_or("pham_vi_ap_dung", "Toàn quốc"),
                dieu_khoan,
                nguon_chinh_thuc: str_or("nguon_chinh_thuc", "Kho văn bản cục bộ của cơ quan"),
                url_chinh_thuc: str_or("url_chinh_thuc", ""),
                ngay_cap_nhat: str_or("ngay_cap_nhat", "local"),
                checksum,
                version_id,
                trich_yeu: str_or("trich_yeu", ""),
            };
            self.add_document(doc);
            imported += 1;
        }
        Ok(imported)
    }

    /// Hybrid BM25 + exact-symbol Vietnamese legal search (diacritic-insensitive).
    pub fn search(
        &self,
        query: &str,
        field_filter: Option<&str>,
        include_expired: bool,
        limit: usize,
    ) -> Vec<LegalSearchHit> {
        let q_fold = fold_vietnamese(query);
        let q_sym = normalize_symbol(query);
        let q_tokens = tokenize_fold(&q_fold);
        if q_tokens.is_empty() && q_sym.is_empty() {
            return Vec::new();
        }
        let field_fold = field_filter.map(fold_vietnamese).filter(|s| !s.is_empty());

        // Precompute document-level folded token bags for BM25 IDF.
        let mut doc_bags: Vec<(usize, Vec<String>, String)> = Vec::new();
        for (idx, doc) in self.docs.iter().enumerate() {
            if !include_expired && doc.tinh_trang_hieu_luc == EffectiveStatus::HetHieuLuc {
                // Still allow direct symbol query even if include_expired == false!
                let sym = normalize_symbol(&doc.so_ky_hieu);
                if q_sym.is_empty() || (!q_sym.contains(&sym) && !sym.contains(&q_sym)) {
                    continue;
                }
            }
            if let Some(ref ff) = field_fold {
                let matches_field = doc
                    .linh_vuc
                    .iter()
                    .any(|f| fold_vietnamese(f).contains(ff.as_str()));
                if !matches_field {
                    continue;
                }
            }
            let mut full = format!(
                "{} {} {} {} {} {}",
                doc.so_ky_hieu,
                doc.loai_van_ban,
                doc.ten_van_ban,
                doc.co_quan_ban_hanh,
                doc.trich_yeu,
                doc.linh_vuc.join(" ")
            );
            for a in &doc.dieu_khoan {
                full.push(' ');
                full.push_str(&a.dieu);
                full.push(' ');
                full.push_str(&a.tieu_de);
                full.push(' ');
                full.push_str(&a.noi_dung);
            }
            let folded = fold_vietnamese(&full);
            let toks = tokenize_fold(&folded);
            doc_bags.push((idx, toks, folded));
        }

        if doc_bags.is_empty() {
            return Vec::new();
        }

        let n_docs = doc_bags.len() as f64;
        let avg_dl = doc_bags.iter().map(|(_, t, _)| t.len() as f64).sum::<f64>() / n_docs.max(1.0);
        let mut df: HashMap<&str, usize> = HashMap::new();
        for (_, toks, _) in &doc_bags {
            let uniq: HashSet<&str> = toks.iter().map(String::as_str).collect();
            for t in uniq {
                *df.entry(t).or_insert(0) += 1;
            }
        }

        let k1 = 1.5_f64;
        let b = 0.75_f64;
        let mut hits = Vec::new();

        for (doc_idx, toks, folded_full) in &doc_bags {
            let doc = &self.docs[*doc_idx];
            let dl = toks.len() as f64;
            let mut tf_map: HashMap<&str, usize> = HashMap::new();
            for t in toks {
                *tf_map.entry(t.as_str()).or_insert(0) += 1;
            }

            let mut score = 0.0_f64;
            for qt in &q_tokens {
                let tf = *tf_map.get(qt.as_str()).unwrap_or(&0) as f64;
                if tf > 0.0 {
                    let df_i = *df.get(qt.as_str()).unwrap_or(&1) as f64;
                    let idf = ((n_docs - df_i + 0.5) / (df_i + 0.5) + 1.0).ln();
                    score += idf * ((tf * (k1 + 1.0)) / (tf + k1 * (1.0 - b + b * (dl / avg_dl.max(1.0)))));
                }
            }

            // Exact document number/symbol boost (highest legal precision).
            let doc_sym = normalize_symbol(&doc.so_ky_hieu);
            if !doc_sym.is_empty() && (q_sym.contains(&doc_sym) || doc_sym == q_sym) {
                score += 18.0;
            }
            // Title/phrase boost.
            if q_fold.len() >= 4 && folded_full.contains(&q_fold) {
                score += 4.5;
            }
            let title_fold = fold_vietnamese(&doc.ten_van_ban);
            for qt in &q_tokens {
                if qt.len() >= 3 && title_fold.contains(qt.as_str()) {
                    score += 0.8;
                }
            }

            if score <= 0.1 {
                continue;
            }

            // Status weighting: active laws rank ahead of repealed laws unless exact symbol matched.
            match doc.tinh_trang_hieu_luc {
                EffectiveStatus::ConHieuLuc => score *= 1.15,
                EffectiveStatus::SuaDoiBoSung => score *= 1.05,
                EffectiveStatus::HetHieuLuc => score *= 0.65,
                _ => {}
            }

            // Pick best matching article inside document.
            let matched_article = doc
                .dieu_khoan
                .iter()
                .map(|a| {
                    let af = fold_vietnamese(&format!("{} {} {}", a.dieu, a.tieu_de, a.noi_dung));
                    let m = q_tokens.iter().filter(|t| af.contains(t.as_str())).count();
                    (m, a)
                })
                .filter(|(m, _)| *m > 0)
                .max_by_key(|(m, _)| *m)
                .map(|(_, a)| a.clone());

            let warning = match doc.tinh_trang_hieu_luc {
                EffectiveStatus::HetHieuLuc => {
                    let repl = if doc.van_ban_thay_the.is_empty() {
                        String::new()
                    } else {
                        format!(" (đã bị thay thế bởi: {})", doc.van_ban_thay_the.join(", "))
                    };
                    Some(format!("Cảnh báo: Văn bản {} đã HẾT HIỆU LỰC{repl}.", doc.so_ky_hieu))
                }
                EffectiveStatus::SuaDoiBoSung => {
                    if doc.van_ban_sua_doi_bo_sung.is_empty() {
                        None
                    } else {
                        Some(format!(
                            "Lưu ý: Văn bản {} đã được sửa đổi, bổ sung bởi: {}.",
                            doc.so_ky_hieu,
                            doc.van_ban_sua_doi_bo_sung.join(", ")
                        ))
                    }
                }
                _ => None,
            };

            hits.push(LegalSearchHit {
                document: doc.clone(),
                matched_article,
                score,
                warning,
            });
        }

        hits.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
        hits.truncate(limit.clamp(1, 20));
        hits
    }

    /// Resolves and verifies a Vietnamese legal citation (`so_ky_hieu` or phrase).
    /// Returns [`UNVERIFIED_CITATION_NOTICE`] whenever the citation cannot be verified (`upgrade.md` §15).
    pub fn verify_citation(&self, raw: &str) -> CitationVerification {
        let norm = normalize_symbol(raw);
        let found = self.docs.iter().find(|d| {
            let sym = normalize_symbol(&d.so_ky_hieu);
            !sym.is_empty() && (sym == norm || norm.contains(&sym))
        });

        let Some(doc) = found else {
            return CitationVerification {
                query: raw.to_string(),
                verified: false,
                status: EffectiveStatus::ChuaXacMinh,
                status_label: EffectiveStatus::ChuaXacMinh.label_vi().to_string(),
                message: format!(
                    "{UNVERIFIED_CITATION_NOTICE} Không tìm thấy \"{raw}\" trong Kho tri thức pháp luật cục bộ; vui lòng đối chiếu Cổng thông tin điện tử Quốc gia (vbpl.vn / vanban.chinhphu.vn)."
                ),
                document: None,
                replacement_notice: None,
                amendment_notice: None,
            };
        };

        let replacement_notice = if doc.tinh_trang_hieu_luc == EffectiveStatus::HetHieuLuc
            && !doc.van_ban_thay_the.is_empty()
        {
            Some(format!(
                "Văn bản {} đã hết hiệu lực và được thay thế bởi: {}.",
                doc.so_ky_hieu,
                doc.van_ban_thay_the.join(", ")
            ))
        } else {
            None
        };

        let amendment_notice = if !doc.van_ban_sua_doi_bo_sung.is_empty() {
            Some(format!(
                "Văn bản {} đã được sửa đổi, bổ sung bởi: {}.",
                doc.so_ky_hieu,
                doc.van_ban_sua_doi_bo_sung.join(", ")
            ))
        } else {
            None
        };

        let message = match doc.tinh_trang_hieu_luc {
            EffectiveStatus::ConHieuLuc => format!(
                "Đã xác minh: {} {} (ban hành ngày {}, hiệu lực từ {}) — Trạng thái: Còn hiệu lực.",
                doc.loai_van_ban, doc.so_ky_hieu, doc.ngay_ban_hanh, doc.ngay_hieu_luc
            ),
            EffectiveStatus::HetHieuLuc => replacement_notice.clone().unwrap_or_else(|| {
                format!("Cảnh báo: {} {} đã HẾT HIỆU LỰC.", doc.loai_van_ban, doc.so_ky_hieu)
            }),
            EffectiveStatus::SuaDoiBoSung => format!(
                "Đã xác minh có lưu ý: {} {} (hiệu lực từ {}) — {}",
                doc.loai_van_ban,
                doc.so_ky_hieu,
                doc.ngay_hieu_luc,
                amendment_notice.as_deref().unwrap_or("Đã được sửa đổi, bổ sung.")
            ),
            other => format!("{} {}: {}.", doc.loai_van_ban, doc.so_ky_hieu, other.label_vi()),
        };

        CitationVerification {
            query: raw.to_string(),
            verified: true,
            status: doc.tinh_trang_hieu_luc,
            status_label: doc.tinh_trang_hieu_luc.label_vi().to_string(),
            message,
            document: Some(doc.clone()),
            replacement_notice,
            amendment_notice,
        }
    }
}

/// Extracts Vietnamese legal document symbols (`NN/YYYY/TYPE`, e.g., `30/2020/NĐ-CP`, `45/2019/QH14`,
/// `110/2004/NĐ-CP`, `01/2021/TT-BNV`) from free Vietnamese text without external regex crates.
pub fn extract_citations_from_text(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    for raw_tok in text.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '[' | ']' | '"' | '\'' | '“' | '”')) {
        let tok = raw_tok.trim_matches(|c: char| matches!(c, '.' | ':' | ';' | ',' | '!' | '?'));
        let parts: Vec<&str> = tok.split('/').collect();
        if parts.len() == 3 {
            let num_ok = !parts[0].is_empty() && parts[0].len() <= 4 && parts[0].chars().all(|c| c.is_ascii_digit());
            let year_ok = parts[1].len() == 4
                && parts[1].chars().all(|c| c.is_ascii_digit())
                && parts[1].parse::<u16>().is_ok_and(|y| (1945..=2100).contains(&y));
            let code_ok = parts[2].len() >= 2
                && parts[2].len() <= 20
                && parts[2].chars().any(char::is_alphabetic)
                && parts[2].chars().all(|c| c.is_alphanumeric() || c == '-');
            if num_ok && year_ok && code_ok {
                let norm = normalize_symbol(tok);
                if seen.insert(norm) {
                    found.push(tok.to_string());
                }
            }
        }
    }
    found
}

/// Normalizes a legal symbol for comparison (`30/2020/NĐ-CP` == `30/2020/ND-CP`).
pub fn normalize_symbol(raw: &str) -> String {
    fold_vietnamese(raw)
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '/' || *c == '-')
        .collect::<String>()
        .to_uppercase()
}

/// Folds Vietnamese Unicode diacritics to lowercase ASCII for diacritic-insensitive search.
pub fn fold_vietnamese(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        let mapped = match ch {
            'á' | 'à' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ắ' | 'ằ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ấ' | 'ầ' | 'ẩ' | 'ẫ' | 'ậ'
            | 'Á' | 'À' | 'Ả' | 'Ã' | 'Ạ' | 'Ă' | 'Ắ' | 'Ằ' | 'Ẳ' | 'Ẵ' | 'Ặ' | 'Â' | 'Ấ' | 'Ầ' | 'Ẩ' | 'Ẫ' | 'Ậ' => 'a',
            'đ' | 'Đ' => 'd',
            'é' | 'è' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ế' | 'ề' | 'ể' | 'ễ' | 'ệ'
            | 'É' | 'È' | 'Ẻ' | 'Ẽ' | 'Ẹ' | 'Ê' | 'Ế' | 'Ề' | 'Ể' | 'Ễ' | 'Ệ' => 'e',
            'í' | 'ì' | 'ỉ' | 'ĩ' | 'ị' | 'Í' | 'Ì' | 'Ỉ' | 'Ĩ' | 'Ị' => 'i',
            'ó' | 'ò' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ố' | 'ồ' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ớ' | 'ờ' | 'ở' | 'ỡ' | 'ợ'
            | 'Ó' | 'Ò' | 'Ỏ' | 'Õ' | 'Ọ' | 'Ô' | 'Ố' | 'Ồ' | 'Ổ' | 'Ỗ' | 'Ộ' | 'Ơ' | 'Ớ' | 'Ờ' | 'Ở' | 'Ỡ' | 'Ợ' => 'o',
            'ú' | 'ù' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ứ' | 'ừ' | 'ử' | 'ữ' | 'ự'
            | 'Ú' | 'Ù' | 'Ủ' | 'Ũ' | 'Ụ' | 'Ư' | 'Ứ' | 'Ừ' | 'Ử' | 'Ữ' | 'Ự' => 'u',
            'ý' | 'ỳ' | 'ỷ' | 'ỹ' | 'ỵ' | 'Ý' | 'Ỳ' | 'Ỷ' | 'Ỹ' | 'Ỵ' => 'y',
            other => other.to_ascii_lowercase(),
        };
        out.push(mapped);
    }
    out
}

fn tokenize_fold(folded: &str) -> Vec<String> {
    folded
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '/' && c != '-')
        .filter(|s| !s.is_empty() && s.len() >= 2)
        .map(str::to_string)
        .collect()
}

// ---------------------------------------------------------------------------
// Verified Baseline Vietnam Legal Corpus (`upgrade.md` §12–§15)
// ---------------------------------------------------------------------------

fn make_doc(
    so_ky_hieu: &str,
    loai_van_ban: &str,
    ten_van_ban: &str,
    co_quan_ban_hanh: &str,
    ngay_ban_hanh: &str,
    ngay_hieu_luc: &str,
    tinh_trang_hieu_luc: EffectiveStatus,
    van_ban_thay_the: &[&str],
    van_ban_sua_doi_bo_sung: &[&str],
    van_ban_huong_dan: &[&str],
    linh_vuc: &[&str],
    pham_vi_ap_dung: &str,
    nguon_chinh_thuc: &str,
    url_chinh_thuc: &str,
    trich_yeu: &str,
    dieu_khoan: Vec<LegalArticle>,
) -> LegalDocument {
    let version_id = "gearoffice-kb-2026.1".to_string();
    let checksum = LegalDocument::compute_checksum(so_ky_hieu, ten_van_ban, &version_id);
    LegalDocument {
        so_ky_hieu: so_ky_hieu.into(),
        loai_van_ban: loai_van_ban.into(),
        ten_van_ban: ten_van_ban.into(),
        co_quan_ban_hanh: co_quan_ban_hanh.into(),
        ngay_ban_hanh: ngay_ban_hanh.into(),
        ngay_hieu_luc: ngay_hieu_luc.into(),
        tinh_trang_hieu_luc,
        van_ban_thay_the: van_ban_thay_the.iter().map(|s| (*s).into()).collect(),
        van_ban_sua_doi_bo_sung: van_ban_sua_doi_bo_sung.iter().map(|s| (*s).into()).collect(),
        van_ban_huong_dan: van_ban_huong_dan.iter().map(|s| (*s).into()).collect(),
        linh_vuc: linh_vuc.iter().map(|s| (*s).into()).collect(),
        pham_vi_ap_dung: pham_vi_ap_dung.into(),
        dieu_khoan,
        nguon_chinh_thuc: nguon_chinh_thuc.into(),
        url_chinh_thuc: url_chinh_thuc.into(),
        ngay_cap_nhat: "2026-04-01".into(),
        checksum,
        version_id,
        trich_yeu: trich_yeu.into(),
    }
}

fn art(dieu: &str, tieu_de: &str, noi_dung: &str, phu_luc: Option<&str>) -> LegalArticle {
    LegalArticle {
        dieu: dieu.into(),
        khoan: None,
        diem: None,
        tieu_de: tieu_de.into(),
        noi_dung: noi_dung.into(),
        phu_luc: phu_luc.map(str::to_string),
    }
}

fn builtin_vietnam_documents() -> Vec<LegalDocument> {
    vec![
        make_doc(
            "30/2020/NĐ-CP",
            "Nghị định",
            "Nghị định số 30/2020/NĐ-CP của Chính phủ về công tác văn thư",
            "Chính phủ",
            "05/03/2020",
            "05/03/2020",
            EffectiveStatus::ConHieuLuc,
            &[],
            &[],
            &[],
            &["Hành chính", "Công tác văn thư", "Thể thức văn bản"],
            "Cơ quan, tổ chức nhà nước và doanh nghiệp nhà nước",
            "Cơ sở dữ liệu quốc gia về văn bản pháp luật (vbpl.vn) / Cổng Thông tin điện tử Chính phủ",
            "https://vanban.chinhphu.vn",
            "Quy định về công tác văn thư, thể thức và kỹ thuật trình bày văn bản hành chính, quản lý văn bản đi/đến, lập hồ sơ và quản lý con dấu.",
            vec![
                art(
                    "Điều 7",
                    "Các loại văn bản hành chính",
                    "Văn bản hành chính gồm các loại văn bản sau: Nghị quyết (cá biệt), quyết định (cá biệt), chỉ thị, quy chế, quy định, thông cáo, thông báo, hướng dẫn, chương trình, kế hoạch, phương án, đề án, dự án, báo cáo, biên bản, tờ trình, hợp đồng, công văn, công điện, bản ghi nhớ, bản thỏa thuận, giấy ủy quyền, giấy mời, giấy giới thiệu, giấy nghỉ phép, phiếu gửi, phiếu chuyển, phiếu báo, thư công.",
                    None,
                ),
                art(
                    "Điều 8",
                    "Thể thức văn bản",
                    "Thể thức văn bản là tập hợp các thành phần cấu thành văn bản, bao gồm những thành phần chính áp dụng đối với tất cả các loại văn bản và các thành phần bổ sung trong những trường hợp cụ thể hoặc đối với một số loại văn bản nhất định (Quốc hiệu và Tiêu ngữ; Tên cơ quan, tổ chức ban hành; Số, ký hiệu; Địa danh và thời gian ban hành; Tên loại và trích yếu nội dung; Nội dung văn bản; Chức vụ, họ tên và chữ ký của người có thẩm quyền; Dấu, chữ ký số; Nơi nhận).",
                    None,
                ),
                art(
                    "Điều 13",
                    "Ký ban hành văn bản",
                    "Quy định thẩm quyền ký thay mặt (TM.), ký thay (KT.), ký thừa lệnh (TL.), ký thừa ủy quyền (TUQ.) của cơ quan, tổ chức làm việc theo chế độ tập thể hoặc chế độ thủ trưởng.",
                    None,
                ),
                art(
                    "Phụ lục I",
                    "Thể thức và kỹ thuật trình bày văn bản hành chính",
                    "Khổ giấy A4 (210 mm x 297 mm). Định lề trang: lề trên 20-25 mm, lề dưới 20-25 mm, lề trái 30-35 mm, lề phải 15-20 mm. Phông chữ tiếng Việt Times New Roman, bộ mã ký tự Unicode theo tiêu chuẩn Việt Nam TCVN 6909:2001, màu đen. Cỡ chữ phần nội dung từ 13 đến 14 pt. Quốc hiệu: chữ in hoa, cỡ 12-13, kiểu đứng, đậm; Tiêu ngữ: chữ in thường, cỡ 13-14, kiểu đứng, đậm, có đường kẻ ngang phía dưới.",
                    Some("Phụ lục I"),
                ),
                art(
                    "Điều 38",
                    "Hiệu lực thi hành",
                    "Nghị định 30/2020/NĐ-CP có hiệu lực thi hành từ ngày 05/03/2020 và thay thế Nghị định số 110/2004/NĐ-CP ngày 08/04/2004 và Nghị định số 09/2010/NĐ-CP ngày 08/02/2010 của Chính phủ.",
                    None,
                ),
            ],
        ),
        make_doc(
            "110/2004/NĐ-CP",
            "Nghị định",
            "Nghị định số 110/2004/NĐ-CP của Chính phủ về công tác văn thư",
            "Chính phủ",
            "08/04/2004",
            "01/05/2004",
            EffectiveStatus::HetHieuLuc,
            &["30/2020/NĐ-CP"],
            &["09/2010/NĐ-CP"],
            &[],
            &["Hành chính", "Công tác văn thư"],
            "Đã hết hiệu lực toàn bộ từ ngày 05/03/2020",
            "Cơ sở dữ liệu quốc gia về văn bản pháp luật (vbpl.vn)",
            "https://vbpl.vn",
            "Nghị định cũ về công tác văn thư — đã HẾT HIỆU LỰC và bị thay thế hoàn toàn bởi Nghị định 30/2020/NĐ-CP.",
            vec![art(
                "Hiệu lực",
                "Tình trạng hết hiệu lực",
                "Nghị định 110/2004/NĐ-CP đã hết hiệu lực toàn bộ kể từ ngày 05/03/2020 theo Điều 38 Nghị định 30/2020/NĐ-CP. Không sử dụng làm căn cứ pháp lý hiện hành cho công tác văn thư.",
                None,
            )],
        ),
        make_doc(
            "09/2010/NĐ-CP",
            "Nghị định",
            "Nghị định số 09/2010/NĐ-CP sửa đổi, bổ sung một số điều của Nghị định 110/2004/NĐ-CP",
            "Chính phủ",
            "08/02/2010",
            "01/04/2010",
            EffectiveStatus::HetHieuLuc,
            &["30/2020/NĐ-CP"],
            &[],
            &[],
            &["Hành chính", "Công tác văn thư"],
            "Đã hết hiệu lực toàn bộ từ ngày 05/03/2020",
            "Cơ sở dữ liệu quốc gia về văn bản pháp luật (vbpl.vn)",
            "https://vbpl.vn",
            "Đã HẾT HIỆU LỰC và bị thay thế hoàn toàn bởi Nghị định 30/2020/NĐ-CP.",
            vec![],
        ),
        make_doc(
            "02/2011/QH13",
            "Luật",
            "Luật Khiếu nại số 02/2011/QH13",
            "Quốc hội",
            "11/11/2011",
            "01/07/2012",
            EffectiveStatus::ConHieuLuc,
            &[],
            &[],
            &["124/2020/NĐ-CP"],
            &["Khiếu nại", "Hành chính", "Quyền công dân"],
            "Toàn quốc",
            "Cơ sở dữ liệu quốc gia về văn bản pháp luật (vbpl.vn)",
            "https://vbpl.vn",
            "Quy định về khiếu nại và giải quyết khiếu nại đối với quyết định hành chính, hành vi hành chính.",
            vec![
                art(
                    "Điều 8",
                    "Hình thức khiếu nại",
                    "Việc khiếu nại được thực hiện bằng đơn khiếu nại hoặc khiếu nại trực tiếp. Đơn khiếu nại phải ghi rõ ngày, tháng, năm khiếu nại; tên, địa chỉ của người khiếu nại; tên, địa chỉ của cơ quan, tổ chức, cá nhân bị khiếu nại; nội dung, lý do khiếu nại, tài liệu liên quan và yêu cầu giải quyết; có chữ ký hoặc điểm chỉ của người khiếu nại.",
                    None,
                ),
                art(
                    "Điều 9",
                    "Thời hiệu khiếu nại",
                    "Thời hiệu khiếu nại là 90 ngày, kể từ ngày nhận được quyết định hành chính hoặc biết được quyết định hành chính, hành vi hành chính (trừ trường hợp trở ngại khách quan hoặc sự kiện bất khả kháng).",
                    None,
                ),
            ],
        ),
        make_doc(
            "25/2018/QH14",
            "Luật",
            "Luật Tố cáo số 25/2018/QH14",
            "Quốc hội",
            "12/06/2018",
            "01/01/2019",
            EffectiveStatus::ConHieuLuc,
            &[],
            &[],
            &["31/2019/NĐ-CP"],
            &["Tố cáo", "Hành chính", "Phòng chống tham nhũng"],
            "Toàn quốc",
            "Cơ sở dữ liệu quốc gia về văn bản pháp luật (vbpl.vn)",
            "https://vbpl.vn",
            "Quy định về tố cáo và giải quyết tố cáo đối với hành vi vi phạm pháp luật trong việc thực hiện nhiệm vụ, công vụ và quản lý nhà nước.",
            vec![
                art(
                    "Điều 22",
                    "Hình thức tố cáo",
                    "Việc tố cáo được thực hiện bằng đơn hoặc được trình bày trực tiếp tại cơ quan, tổ chức có thẩm quyền.",
                    None,
                ),
                art(
                    "Điều 23",
                    "Tiếp nhận, xử lý ban đầu thông tin tố cáo",
                    "Đơn tố cáo cần ghi rõ ngày, tháng, năm tố cáo; họ tên, địa chỉ của người tố cáo, cách thức liên hệ; hành vi vi phạm pháp luật bị tố cáo; người bị tố cáo và các thông tin khác có liên quan; chữ ký hoặc điểm chỉ của người tố cáo.",
                    None,
                ),
            ],
        ),
        make_doc(
            "45/2019/QH14",
            "Bộ luật",
            "Bộ luật Lao động số 45/2019/QH14",
            "Quốc hội",
            "20/11/2019",
            "01/01/2021",
            EffectiveStatus::ConHieuLuc,
            &[],
            &[],
            &["145/2020/NĐ-CP"],
            &["Lao động", "Nhân sự", "Hợp đồng lao động"],
            "Toàn quốc",
            "Cơ sở dữ liệu quốc gia về văn bản pháp luật (vbpl.vn)",
            "https://vbpl.vn",
            "Quy định tiêu chuẩn lao động, quyền, nghĩa vụ, trách nhiệm của người lao động, người sử dụng lao động và quản lý nhà nước về lao động.",
            vec![
                art(
                    "Điều 13",
                    "Hợp đồng lao động",
                    "Hợp đồng lao động là sự thỏa thuận giữa người lao động và người sử dụng lao động về việc làm có trả công, tiền lương, điều kiện lao động, quyền và nghĩa vụ của mỗi bên trong quan hệ lao động.",
                    None,
                ),
                art(
                    "Điều 35",
                    "Quyền đơn phương chấm dứt hợp đồng lao động của người lao động",
                    "Người lao động có quyền đơn phương chấm dứt hợp đồng lao động nhưng phải báo trước: ít nhất 45 ngày đối với hợp đồng không xác định thời hạn; ít nhất 30 ngày đối với hợp đồng xác định thời hạn từ 12 đến 36 tháng; ít nhất 03 ngày làm việc đối với hợp đồng dưới 12 tháng.",
                    None,
                ),
                art(
                    "Điều 113",
                    "Nghỉ hằng năm",
                    "Người lao động làm việc đủ 12 tháng cho một người sử dụng lao động thì được nghỉ hằng năm, hưởng nguyên lương theo hợp đồng lao động (12, 14 hoặc 16 ngày làm việc tùy điều kiện công việc).",
                    None,
                ),
            ],
        ),
        make_doc(
            "91/2015/QH13",
            "Bộ luật",
            "Bộ luật Dân sự số 91/2015/QH13",
            "Quốc hội",
            "24/11/2015",
            "01/01/2017",
            EffectiveStatus::ConHieuLuc,
            &[],
            &[],
            &[],
            &["Dân sự", "Hợp đồng", "Ủy quyền"],
            "Toàn quốc",
            "Cơ sở dữ liệu quốc gia về văn bản pháp luật (vbpl.vn)",
            "https://vbpl.vn",
            "Quy định địa vị pháp lý, chuẩn mực pháp lý về cách ứng xử của cá nhân, pháp nhân; quyền, nghĩa vụ về nhân thân và tài sản trong quan hệ dân sự.",
            vec![
                art(
                    "Điều 117",
                    "Điều kiện có hiệu lực của giao dịch dân sự",
                    "Chủ thể có năng lực pháp luật dân sự, năng lực hành vi dân sự phù hợp; chủ thể tham gia hoàn toàn tự nguyện; mục đích và nội dung không vi phạm điều cấm của luật, không trái đạo đức xã hội.",
                    None,
                ),
                art(
                    "Điều 398",
                    "Nội dung của hợp đồng",
                    "Các bên trong hợp đồng có quyền thỏa thuận về nội dung trong hợp đồng gồm đối tượng, số lượng, chất lượng, giá, phương thức thanh toán, thời hạn, địa điểm, phương thức thực hiện, quyền và nghĩa vụ của các bên, trách nhiệm do vi phạm và phương thức giải quyết tranh chấp.",
                    None,
                ),
                art(
                    "Điều 562",
                    "Hợp đồng ủy quyền",
                    "Hợp đồng ủy quyền là sự thỏa thuận giữa các bên, theo đó bên được ủy quyền có nghĩa vụ thực hiện công việc nhân danh bên ủy quyền.",
                    None,
                ),
            ],
        ),
        make_doc(
            "80/2015/QH13",
            "Luật",
            "Luật Ban hành văn bản quy phạm pháp luật số 80/2015/QH13",
            "Quốc hội",
            "22/06/2015",
            "01/07/2016",
            EffectiveStatus::SuaDoiBoSung,
            &[],
            &["63/2020/QH14"],
            &["34/2016/NĐ-CP", "154/2020/NĐ-CP"],
            &["Ban hành văn bản", "Hành chính", "Pháp chế"],
            "Toàn quốc (lưu ý kiểm tra văn bản hợp nhất và Luật Ban hành VBQPPL mới nhất khi ban hành VBQPPL)",
            "Cơ sở dữ liệu quốc gia về văn bản pháp luật (vbpl.vn)",
            "https://vbpl.vn",
            "Quy định nguyên tắc, thẩm quyền, hình thức, trình tự, thủ tục xây dựng, ban hành văn bản quy phạm pháp luật (đã được sửa đổi, bổ sung bởi Luật 63/2020/QH14).",
            vec![art(
                "Điều 4",
                "Hệ thống văn bản quy phạm pháp luật",
                "Quy định hệ thống các loại văn bản quy phạm pháp luật từ Hiến pháp, Bộ luật, Luật, Nghị quyết của Quốc hội đến Nghị định, Quyết định, Thông tư và Nghị quyết/Quyết định của chính quyền địa phương.",
                None,
            )],
        ),
        make_doc(
            "63/2020/QH14",
            "Luật",
            "Luật sửa đổi, bổ sung một số điều của Luật Ban hành văn bản quy phạm pháp luật số 63/2020/QH14",
            "Quốc hội",
            "18/06/2020",
            "01/01/2021",
            EffectiveStatus::ConHieuLuc,
            &[],
            &[],
            &[],
            &["Ban hành văn bản", "Hành chính", "Pháp chế"],
            "Toàn quốc",
            "Cơ sở dữ liệu quốc gia về văn bản pháp luật (vbpl.vn)",
            "https://vbpl.vn",
            "Sửa đổi, bổ sung một số điều của Luật Ban hành văn bản quy phạm pháp luật năm 2015.",
            vec![],
        ),
        make_doc(
            "29/2018/QH14",
            "Luật",
            "Luật Bảo vệ bí mật nhà nước số 29/2018/QH14",
            "Quốc hội",
            "15/11/2018",
            "01/07/2020",
            EffectiveStatus::ConHieuLuc,
            &[],
            &[],
            &["26/2020/NĐ-CP"],
            &["An toàn thông tin", "Bí mật nhà nước", "Hành chính"],
            "Toàn quốc",
            "Cơ sở dữ liệu quốc gia về văn bản pháp luật (vbpl.vn)",
            "https://vbpl.vn",
            "Quy định về bí mật nhà nước, độ mật (Tuyệt mật, Tối mật, Mật), hoạt động bảo vệ bí mật nhà nước và các hành vi bị nghiêm cấm.",
            vec![
                art(
                    "Điều 8",
                    "Phân loại bí mật nhà nước",
                    "Căn cứ vào tính chất quan trọng của nội dung thông tin và mức độ nguy hại nếu bị lộ, bị mất, bí mật nhà nước được phân loại thành 03 độ mật: Tuyệt mật, Tối mật và Mật.",
                    None,
                ),
                art(
                    "Điều 5",
                    "Các hành vi bị nghiêm cấm trong bảo vệ bí mật nhà nước",
                    "Nghiêm cấm làm lộ, chiếm đoạt, mua bán bí mật nhà nước; soạn thảo, lưu giữ tài liệu có chứa bí mật nhà nước trên máy tính hoặc thiết bị khác đã kết nối hoặc đang kết nối với mạng Internet, mạng máy tính, mạng viễn thông trái quy định.",
                    None,
                ),
            ],
        ),
        make_doc(
            "42/2013/QH13",
            "Luật",
            "Luật Tiếp công dân số 42/2013/QH13",
            "Quốc hội",
            "25/11/2013",
            "01/07/2014",
            EffectiveStatus::ConHieuLuc,
            &[],
            &[],
            &["64/2014/NĐ-CP"],
            &["Tiếp công dân", "Hành chính"],
            "Toàn quốc",
            "Cơ sở dữ liệu quốc gia về văn bản pháp luật (vbpl.vn)",
            "https://vbpl.vn",
            "Quy định trách nhiệm tiếp công dân, quyền và nghĩa vụ của người đến khiếu nại, tố cáo, kiến nghị, phản ánh.",
            vec![],
        ),
        make_doc(
            "61/2018/NĐ-CP",
            "Nghị định",
            "Nghị định số 61/2018/NĐ-CP về thực hiện cơ chế một cửa, một cửa liên thông trong giải quyết thủ tục hành chính",
            "Chính phủ",
            "23/04/2018",
            "21/06/2018",
            EffectiveStatus::SuaDoiBoSung,
            &[],
            &["107/2021/NĐ-CP"],
            &[],
            &["Thủ tục hành chính", "Một cửa", "Hành chính công"],
            "Cơ quan hành chính nhà nước các cấp, Trung tâm Phục vụ hành chính công, Bộ phận Một cửa",
            "Cổng Thông tin điện tử Chính phủ (vanban.chinhphu.vn)",
            "https://vanban.chinhphu.vn",
            "Quy định về tổ chức, hoạt động của Bộ phận Một cửa và quy trình tiếp nhận, giải quyết thủ tục hành chính.",
            vec![],
        ),
        make_doc(
            "72/2025/QH15",
            "Luật",
            "Luật Tổ chức chính quyền địa phương số 72/2025/QH15",
            "Quốc hội",
            "16/06/2025",
            "16/06/2025",
            EffectiveStatus::ConHieuLuc,
            &[],
            &[],
            &[],
            &["Chính quyền địa phương", "Tổ chức bộ máy", "Hành chính", "UBND", "HĐND"],
            "Toàn quốc (chính quyền địa phương các cấp: tỉnh, thành phố trực thuộc trung ương và xã, phường, đặc khu)",
            "Cơ sở dữ liệu quốc gia về văn bản pháp luật (vbpl.vn) / Cổng Thông tin điện tử Quốc hội",
            "https://vbpl.vn",
            "Quy định về đơn vị hành chính và tổ chức, hoạt động của chính quyền địa phương (thay thế Luật Tổ chức chính quyền địa phương số 65/2025/QH15).",
            vec![
                art(
                    "Điều 1",
                    "Đơn vị hành chính",
                    "Quy định tổ chức đơn vị hành chính và chính quyền địa phương hai cấp (cấp tỉnh và cấp xã/phường/đặc khu).",
                    None,
                ),
                art(
                    "Điều 22",
                    "Nhiệm vụ, quyền hạn của Ủy ban nhân dân cấp xã",
                    "Quy định nhiệm vụ, quyền hạn của Ủy ban nhân dân cấp xã trong quản lý hành chính, phát triển kinh tế - xã hội, xây dựng cơ sở hạ tầng và tổ chức lấy ý kiến Nhân dân tại địa phương theo quy định pháp luật.",
                    None,
                ),
                art(
                    "Hiệu lực thi hành",
                    "Thay thế Luật 65/2025/QH15",
                    "Luật Tổ chức chính quyền địa phương số 72/2025/QH15 có hiệu lực thi hành từ ngày 16/06/2025 và thay thế Luật Tổ chức chính quyền địa phương số 65/2025/QH15.",
                    None,
                ),
            ],
        ),
        make_doc(
            "65/2025/QH15",
            "Luật",
            "Luật Tổ chức chính quyền địa phương số 65/2025/QH15",
            "Quốc hội",
            "19/02/2025",
            "01/03/2025",
            EffectiveStatus::HetHieuLuc,
            &["72/2025/QH15"],
            &[],
            &[],
            &["Chính quyền địa phương", "Tổ chức bộ máy", "Hành chính"],
            "Đã hết hiệu lực từ ngày 16/06/2025 — thay thế bởi Luật Tổ chức chính quyền địa phương số 72/2025/QH15",
            "Cơ sở dữ liệu quốc gia về văn bản pháp luật (vbpl.vn)",
            "https://vbpl.vn",
            "Đã HẾT HIỆU LỰC và bị thay thế hoàn toàn bởi Luật Tổ chức chính quyền địa phương số 72/2025/QH15. Không trích dẫn làm căn cứ pháp lý hiện hành.",
            vec![art(
                "Hiệu lực",
                "Tình trạng hết hiệu lực",
                "Luật Tổ chức chính quyền địa phương số 65/2025/QH15 đã hết hiệu lực và được thay thế bởi Luật Tổ chức chính quyền địa phương số 72/2025/QH15.",
                None,
            )],
        ),
        make_doc(
            "77/2015/QH13",
            "Luật",
            "Luật Tổ chức chính quyền địa phương số 77/2015/QH13",
            "Quốc hội",
            "19/06/2015",
            "01/01/2016",
            EffectiveStatus::HetHieuLuc,
            &["72/2025/QH15"],
            &["47/2019/QH14"],
            &[],
            &["Chính quyền địa phương", "Tổ chức bộ máy", "Hành chính"],
            "Đã hết hiệu lực — thay thế bởi Luật Tổ chức chính quyền địa phương số 72/2025/QH15",
            "Cơ sở dữ liệu quốc gia về văn bản pháp luật (vbpl.vn)",
            "https://vbpl.vn",
            "Luật Tổ chức chính quyền địa phương năm 2015 đã HẾT HIỆU LỰC; không dùng làm căn cứ pháp lý hiện hành.",
            vec![],
        ),
        make_doc(
            "10/2022/QH15",
            "Luật",
            "Luật Thực hiện dân chủ ở cơ sở số 10/2022/QH15",
            "Quốc hội",
            "10/11/2022",
            "01/07/2023",
            EffectiveStatus::ConHieuLuc,
            &[],
            &[],
            &["59/2023/NĐ-CP"],
            &["Dân chủ ở cơ sở", "Lấy ý kiến Nhân dân", "Chính quyền địa phương", "Hành chính"],
            "Cơ sở: xã, phường, đặc khu/cộng đồng dân cư, cơ quan, đơn vị, tổ chức có sử dụng lao động",
            "Cơ sở dữ liệu quốc gia về văn bản pháp luật (vbpl.vn)",
            "https://vbpl.vn",
            "Quy định nội dung, cách thức thực hiện dân chủ ở cơ sở, bao gồm công khai thông tin, Nhân dân bàn và quyết định, Nhân dân tham gia ý kiến (lấy ý kiến Nhân dân đối với phương án, kế hoạch, công trình tại địa phương).",
            vec![
                art(
                    "Điều 15",
                    "Những nội dung Nhân dân bàn và quyết định",
                    "Quy định các chủ trương, mức đóng góp xây dựng cơ sở hạ tầng, công trình công cộng trong phạm vi cấp xã, thôn, tổ dân phố do Nhân dân đóng góp toàn bộ hoặc một phần kinh phí, tài sản, công sức.",
                    None,
                ),
                art(
                    "Điều 25",
                    "Những nội dung Nhân dân tham gia ý kiến trước khi cơ quan có thẩm quyền quyết định",
                    "Quy định các dự thảo kế hoạch phát triển kinh tế - xã hội, phương án quy hoạch, kế hoạch sử dụng đất, phương án xây dựng công trình hạ tầng công cộng ảnh hưởng trực tiếp đến đời sống Nhân dân trên địa bàn phải tổ chức lấy ý kiến Nhân dân.",
                    None,
                ),
                art(
                    "Điều 26",
                    "Hình thức Nhân dân tham gia ý kiến",
                    "Tổ chức lấy ý kiến Nhân dân thông qua hội nghị trao đổi, đối thoại, họp thôn/tổ dân phố, phát phiếu lấy ý kiến, hòm thư góp ý hoặc cổng thông tin điện tử theo quy định.",
                    None,
                ),
            ],
        ),
        make_doc(
            "96/2015/QH13",
            "Luật",
            "Luật Trưng cầu ý dân số 96/2015/QH13",
            "Quốc hội",
            "25/11/2015",
            "01/07/2016",
            EffectiveStatus::ConHieuLuc,
            &[],
            &[],
            &[],
            &["Trưng cầu ý dân", "Quốc hội"],
            "Chỉ áp dụng cho trưng cầu ý dân trên phạm vi cả nước do Quốc hội quyết định; KHÔNG áp dụng cho lấy ý kiến Nhân dân ở cấp xã/cơ sở.",
            "Cơ sở dữ liệu quốc gia về văn bản pháp luật (vbpl.vn)",
            "https://vbpl.vn",
            "Quy định về trưng cầu ý dân cấp quốc gia do Quốc hội quyết định — cần phân biệt rạch ròi với 'lấy ý kiến Nhân dân ở cơ sở' theo Luật Thực hiện dân chủ ở cơ sở số 10/2022/QH15.",
            vec![art(
                "Điều 6",
                "Các vấn đề trưng cầu ý dân",
                "Quốc hội xem xét, quyết định trưng cầu ý dân về toàn văn Hiến pháp hoặc một số nội dung quan trọng của Hiến pháp; vấn đề đặc biệt quan trọng về chủ quyền, lãnh thổ quốc gia, quốc phòng, an ninh, đối ngoại.",
                None,
            )],
        ),
    ]
}
