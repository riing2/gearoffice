// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Configurable Government & Agency Workspace Profile (`upgrade.md` §17).
//!
//! Avoids hardcoding any rigid administrative tier hierarchy so every Vietnamese
//! public agency, public service unit, school, medical center, or organization can
//! configure its exact parent agency, issuing name, locality, signers, and local legal KB.

use std::sync::{OnceLock, RwLock};

use serde_json::{Value, json};

/// Flexible organizational classification (`upgrade.md` §17 — no rigid tier lock-in).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum AgencyType {
    UbndTinhThanhPho,
    UbndXaPhuongDacKhu,
    CoQuanChuyenMon,
    TrungTamPvhcc,
    DonViSuNghiep,
    TruongHoc,
    TramYTe,
    DoanhNghiepToChuc,
    #[default]
    ChuaCauHinh,
    Khac(String),
}

impl AgencyType {
    pub fn as_code(&self) -> String {
        match self {
            Self::UbndTinhThanhPho => "ubnd_tinh_tp".into(),
            Self::UbndXaPhuongDacKhu => "ubnd_xa_phuong".into(),
            Self::CoQuanChuyenMon => "co_quan_chuyen_mon".into(),
            Self::TrungTamPvhcc => "trung_tam_pvhcc".into(),
            Self::DonViSuNghiep => "don_vi_su_nghiep".into(),
            Self::TruongHoc => "truong_hoc".into(),
            Self::TramYTe => "tram_y_te".into(),
            Self::DoanhNghiepToChuc => "doanh_nghiep_to_chuc".into(),
            Self::ChuaCauHinh => "chua_cau_hinh".into(),
            Self::Khac(s) => format!("khac:{s}"),
        }
    }

    pub fn label_vi(&self) -> String {
        match self {
            Self::UbndTinhThanhPho => "UBND cấp tỉnh / thành phố".into(),
            Self::UbndXaPhuongDacKhu => "UBND cấp xã / phường / đặc khu".into(),
            Self::CoQuanChuyenMon => "Cơ quan chuyên môn / Sở / Phòng".into(),
            Self::TrungTamPvhcc => "Trung tâm Phục vụ hành chính công / Một cửa".into(),
            Self::DonViSuNghiep => "Đơn vị sự nghiệp công lập".into(),
            Self::TruongHoc => "Trường học / Cơ sở giáo dục".into(),
            Self::TramYTe => "Trạm y tế / Cơ sở y tế".into(),
            Self::DoanhNghiepToChuc => "Doanh nghiệp / Tổ chức".into(),
            Self::ChuaCauHinh => "Chưa cấu hình (tự do)".into(),
            Self::Khac(s) => s.clone(),
        }
    }

    pub fn from_code(raw: &str) -> Self {
        let lower = raw.trim().to_lowercase();
        match lower.as_str() {
            "ubnd_tinh_tp" | "ubnd_tinh" => Self::UbndTinhThanhPho,
            "ubnd_xa_phuong" | "ubnd_xa" | "ubnd_phuong" => Self::UbndXaPhuongDacKhu,
            "co_quan_chuyen_mon" | "so" | "phong" => Self::CoQuanChuyenMon,
            "trung_tam_pvhcc" | "mot_cua" => Self::TrungTamPvhcc,
            "don_vi_su_nghiep" => Self::DonViSuNghiep,
            "truong_hoc" => Self::TruongHoc,
            "tram_y_te" => Self::TramYTe,
            "doanh_nghiep_to_chuc" | "doanh_nghiep" => Self::DoanhNghiepToChuc,
            "" | "chua_cau_hinh" => Self::ChuaCauHinh,
            _ => Self::Khac(raw.trim().strip_prefix("khac:").unwrap_or(raw.trim()).to_string()),
        }
    }
}

/// Configurable agency / government workspace profile (`upgrade.md` §17).
#[derive(Clone, Debug)]
pub struct GovernmentWorkspaceProfile {
    pub agency_name: String,
    pub parent_agency: String,
    pub department: String,
    pub locality: String,
    pub agency_type: AgencyType,
    pub default_signer_title: String,
    pub business_domains: Vec<String>,
    pub local_kb_folder: Option<String>,
    pub formatting_rule_set: String,
}

impl Default for GovernmentWorkspaceProfile {
    fn default() -> Self {
        Self {
            agency_name: String::new(),
            parent_agency: String::new(),
            department: String::new(),
            locality: String::new(),
            agency_type: AgencyType::ChuaCauHinh,
            default_signer_title: String::new(),
            business_domains: Vec::new(),
            local_kb_folder: None,
            formatting_rule_set: "nd30-2020-pl1".into(),
        }
    }
}

impl GovernmentWorkspaceProfile {
    pub fn to_json(&self) -> Value {
        json!({
            "agency_name": self.agency_name,
            "parent_agency": self.parent_agency,
            "department": self.department,
            "locality": self.locality,
            "agency_type": self.agency_type.as_code(),
            "agency_type_label": self.agency_type.label_vi(),
            "default_signer_title": self.default_signer_title,
            "business_domains": self.business_domains,
            "local_kb_folder": self.local_kb_folder,
            "formatting_rule_set": self.formatting_rule_set,
        })
    }

    pub fn apply_update(&mut self, args: &Value) {
        if let Some(s) = args.get("agency_name").and_then(Value::as_str) {
            self.agency_name = s.trim().to_string();
        }
        if let Some(s) = args.get("parent_agency").and_then(Value::as_str) {
            self.parent_agency = s.trim().to_string();
        }
        if let Some(s) = args.get("department").and_then(Value::as_str) {
            self.department = s.trim().to_string();
        }
        if let Some(s) = args.get("locality").and_then(Value::as_str) {
            self.locality = s.trim().to_string();
        }
        if let Some(s) = args.get("agency_type").and_then(Value::as_str) {
            self.agency_type = AgencyType::from_code(s);
        }
        if let Some(s) = args.get("default_signer_title").and_then(Value::as_str) {
            self.default_signer_title = s.trim().to_string();
        }
        if let Some(arr) = args.get("business_domains").and_then(Value::as_array) {
            self.business_domains = arr
                .iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
        if let Some(v) = args.get("local_kb_folder") {
            self.local_kb_folder = v
                .as_str()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
        }
        if let Some(s) = args.get("formatting_rule_set").and_then(Value::as_str)
            && !s.trim().is_empty()
        {
            self.formatting_rule_set = s.trim().to_string();
        }
    }
}

static GLOBAL_WORKSPACE_PROFILE: OnceLock<RwLock<GovernmentWorkspaceProfile>> = OnceLock::new();

pub fn global_workspace_profile() -> &'static RwLock<GovernmentWorkspaceProfile> {
    GLOBAL_WORKSPACE_PROFILE.get_or_init(|| RwLock::new(GovernmentWorkspaceProfile::default()))
}
