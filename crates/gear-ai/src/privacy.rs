// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! GearOffice AI Privacy, Government Data Security, Vietnamese PII Redaction,
//! Local-Only Enforcement, and Audit Logging (`upgrade.md` §24).
//!
//! Guarantees:
//! - Detects & optionally redacts Vietnamese CCCD/CMND, phone numbers, email addresses,
//!   tax/bank account numbers, and state-secret classification markings (`MẬT`, `TỐI MẬT`, `TUYỆT MẬT`).
//! - Enforces `PrivacyMode::LocalOnly` and `allow_external_api == false` strictly: NEVER silently
//!   falls back to an external LLM API when local-only protection is active.
//! - Honest advisory disclaimer: automated PII detection is heuristic assistance and does not
//!   replace human review for classified or sensitive government documents.
//! - Audit log records ONLY safe operational metadata — never raw document text or secrets.

use std::sync::{OnceLock, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

/// Operating privacy mode selectable by the user or enforced by organization policy (`upgrade.md` §24).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PrivacyMode {
    /// Standard mode with secure proxy + automatic state-secret safeguard.
    #[default]
    Standard,
    /// Automatically detects and redacts PII (CCCD, phone, email, bank/tax IDs) before outbound requests.
    RedactSensitiveData,
    /// Strictly local-only mode: zero outbound network calls; only local Rust engines execute.
    LocalOnly,
}

impl PrivacyMode {
    pub fn as_key(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::RedactSensitiveData => "redact",
            Self::LocalOnly => "local_only",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key.trim().to_lowercase().as_str() {
            "redact" | "redact_sensitive" | "redact_sensitive_data" => Self::RedactSensitiveData,
            "local" | "local_only" | "offline" => Self::LocalOnly,
            _ => Self::Standard,
        }
    }

    pub fn label_vi(self) -> &'static str {
        match self {
            Self::Standard => "Chuẩn",
            Self::RedactSensitiveData => "Ẩn dữ liệu nhạy cảm",
            Self::LocalOnly => "Chỉ cục bộ",
        }
    }

    pub fn short_badge_vi(self) -> &'static str {
        match self {
            Self::Standard => "Chuẩn",
            Self::RedactSensitiveData => "Ẩn PII",
            Self::LocalOnly => "Cục bộ",
        }
    }
}

/// Document confidentiality classification (`upgrade.md` §24).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum DocumentClassification {
    #[default]
    Public,
    Internal,
    Confidential,
    Restricted,
}

impl DocumentClassification {
    pub fn label_vi(self) -> &'static str {
        match self {
            Self::Public => "Công khai",
            Self::Internal => "Nội bộ",
            Self::Confidential => "Mật / Hạn chế",
            Self::Restricted => "Tối mật / Tuyệt mật",
        }
    }
}

/// Category of sensitive information detected in Vietnamese office documents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SensitiveCategory {
    NationalIdCccd,
    PhoneNumber,
    EmailAddress,
    TaxOrBankNumber,
    StateSecretMarking,
}

impl SensitiveCategory {
    pub fn label_vi(self) -> &'static str {
        match self {
            Self::NationalIdCccd => "Số CCCD/CMND/Định danh cá nhân",
            Self::PhoneNumber => "Số điện thoại",
            Self::EmailAddress => "Địa chỉ email",
            Self::TaxOrBankNumber => "Mã số thuế / Số tài khoản ngân hàng",
            Self::StateSecretMarking => "Dấu độ mật / Lưu hành nội bộ",
        }
    }
}

/// Aggregated finding for one sensitive category (stores counts only, never raw PII).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SensitiveFinding {
    pub category: SensitiveCategory,
    pub count: usize,
}

/// Result of scanning and optionally redacting sensitive data from text.
#[derive(Clone, Debug)]
pub struct RedactionReport {
    pub total_redacted: usize,
    pub findings: Vec<SensitiveFinding>,
    pub has_secret_marking: bool,
    pub detected_secret_markers: Vec<String>,
    pub classification_hint: DocumentClassification,
    pub disclaimer: &'static str,
}

impl RedactionReport {
    pub fn has_sensitive_data(&self) -> bool {
        !self.findings.is_empty() || self.has_secret_marking
    }

    pub fn to_json(&self) -> Value {
        json!({
            "total_redacted": self.total_redacted,
            "has_secret_marking": self.has_secret_marking,
            "detected_secret_markers": self.detected_secret_markers,
            "classification_hint": self.classification_hint.label_vi(),
            "findings": self.findings.iter().map(|f| json!({
                "category": f.category.label_vi(),
                "count": f.count,
            })).collect::<Vec<_>>(),
            "disclaimer": self.disclaimer,
        })
    }
}

pub const PII_ADVISORY_DISCLAIMER: &str =
    "Lưu ý: Cơ chế phát hiện và ẩn dữ liệu nhạy cảm tự động mang tính hỗ trợ kỹ thuật, không đảm bảo phát hiện 100% mọi thông tin mật; người dùng cần tự kiểm tra trước khi gửi tài liệu nhạy cảm ra ngoài.";

/// Administrative & user privacy policy governing external AI calls (`upgrade.md` §24).
#[derive(Clone, Debug)]
pub struct PrivacyPolicy {
    pub mode: PrivacyMode,
    /// Admin switch: when `false`, NO external AI API call is ever permitted.
    pub allow_external_api: bool,
    /// When `true` (default), documents containing `MẬT` / `TỐI MẬT` / `TUYỆT MẬT` markings
    /// are blocked from being transmitted to external APIs.
    pub block_secret_marked_docs_external: bool,
}

impl Default for PrivacyPolicy {
    fn default() -> Self {
        Self {
            mode: PrivacyMode::Standard,
            allow_external_api: true,
            block_secret_marked_docs_external: true,
        }
    }
}

/// Decision produced before any outbound AI request is attempted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutboundDecision {
    Allowed,
    AllowedWithRedaction,
    BlockedLocalOnly(String),
}

impl PrivacyPolicy {
    /// Evaluates whether text from a document may be sent to an external AI model API.
    /// NEVER silently downgrades `LocalOnly` or admin block into an outbound call.
    pub fn evaluate_outbound(
        &self,
        classification: DocumentClassification,
        scan: &RedactionReport,
    ) -> OutboundDecision {
        if !self.allow_external_api {
            return OutboundDecision::BlockedLocalOnly(
                "Quản trị hệ thống đã tắt kết nối AI bên ngoài. GearOffice chỉ cho phép các thao tác xử lý cục bộ trên máy.".to_string(),
            );
        }
        if self.mode == PrivacyMode::LocalOnly {
            return OutboundDecision::BlockedLocalOnly(
                "Chế độ Chỉ cục bộ (Local-Only) đang bật: dữ liệu tài liệu không được gửi ra ngoài. Bạn vẫn có thể chạy rà soát thể thức, tra cứu kho pháp luật cục bộ và phân tích bảng tính Rust cục bộ.".to_string(),
            );
        }
        if classification >= DocumentClassification::Confidential
            || (self.block_secret_marked_docs_external && scan.has_secret_marking)
        {
            let markers = if scan.detected_secret_markers.is_empty() {
                classification.label_vi().to_string()
            } else {
                scan.detected_secret_markers.join(", ")
            };
            return OutboundDecision::BlockedLocalOnly(format!(
                "Phát hiện dấu hiệu tài liệu mật/hạn chế ({markers}). GearOffice đã tự động chặn gửi nội dung này ra API bên ngoài để bảo vệ an toàn thông tin."
            ));
        }
        match self.mode {
            PrivacyMode::RedactSensitiveData => OutboundDecision::AllowedWithRedaction,
            PrivacyMode::Standard => OutboundDecision::Allowed,
            PrivacyMode::LocalOnly => unreachable!(),
        }
    }
}

/// Scans Vietnamese text for PII and state-secret classification markings, and when `redact == true`
/// replaces detected sensitive identifiers with safe neutral placeholders.
pub fn scan_and_redact(text: &str, redact: bool) -> (String, RedactionReport) {
    let mut cccd_count = 0usize;
    let mut phone_count = 0usize;
    let mut email_count = 0usize;
    let mut tax_bank_count = 0usize;

    // 1. State-secret classification markings (check whole-word/line markers so normal words like "mật khẩu" or "mật độ" do NOT false-positive!).
    let mut detected_secret_markers = Vec::new();
    let mut classification_hint = DocumentClassification::Public;
    let upper = text.to_uppercase();
    for (marker, level) in [
        ("TUYỆT MẬT", DocumentClassification::Restricted),
        ("TỐI MẬT", DocumentClassification::Restricted),
        ("TÀI LIỆU MẬT", DocumentClassification::Confidential),
        ("ĐỘ MẬT:", DocumentClassification::Confidential),
        ("ĐỘ MẬT :", DocumentClassification::Confidential),
        ("LƯU HÀNH NỘI BỘ", DocumentClassification::Internal),
    ] {
        if upper.contains(marker) {
            if !detected_secret_markers.iter().any(|m| m == marker) {
                detected_secret_markers.push(marker.to_string());
            }
            if level > classification_hint {
                classification_hint = level;
            }
        }
    }
    // Check standalone line "MẬT" (typical top-right classification stamp on Vietnamese official documents).
    for line in text.lines() {
        let t = line.trim();
        if t == "MẬT" || t == "[MẬT]" || t == "(MẬT)" || t == "MẬT." {
            if !detected_secret_markers.iter().any(|m| m == "MẬT") {
                detected_secret_markers.push("MẬT".to_string());
            }
            if DocumentClassification::Confidential > classification_hint {
                classification_hint = DocumentClassification::Confidential;
            }
        }
    }
    let has_secret_marking = classification_hint >= DocumentClassification::Confidential;

    // 2. Token-aware redaction pass preserving line breaks and punctuation.
    let mut output = String::with_capacity(text.len());
    for (line_idx, line) in text.split('\n').enumerate() {
        if line_idx > 0 {
            output.push('\n');
        }
        let lower_line = line.to_lowercase();
        let line_has_cccd_cue = lower_line.contains("cccd")
            || lower_line.contains("cmnd")
            || lower_line.contains("căn cước")
            || lower_line.contains("chứng minh")
            || lower_line.contains("định danh");
        let line_has_bank_tax_cue = lower_line.contains("stk")
            || lower_line.contains("số tài khoản")
            || lower_line.contains("tài khoản:")
            || lower_line.contains("mã số thuế")
            || lower_line.contains("mst");

        let mut i = 0usize;
        let bytes = line.as_bytes();
        while i < bytes.len() {
            // Skip non-token whitespace verbatim
            if bytes[i].is_ascii_whitespace() {
                output.push(bytes[i] as char);
                i += 1;
                continue;
            }
            // Extract whitespace-delimited token
            let start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let raw_tok = &line[start..i];
            let (lead, core, trail) = split_edge_punct(raw_tok);

            if is_email_token(core) {
                email_count += 1;
                if redact {
                    output.push_str(lead);
                    output.push_str("[EMAIL_ĐÃ_ẨN]");
                    output.push_str(trail);
                } else {
                    output.push_str(raw_tok);
                }
                continue;
            }

            let digits: String = core.chars().filter(char::is_ascii_digit).collect();
            let digit_ratio_high = !core.is_empty()
                && core.chars().all(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | '(' | ')'));

            if digit_ratio_high && is_vietnam_phone(core, &digits) {
                phone_count += 1;
                if redact {
                    output.push_str(lead);
                    output.push_str("[SĐT_ĐÃ_ẨN]");
                    output.push_str(trail);
                } else {
                    output.push_str(raw_tok);
                }
                continue;
            }

            if digit_ratio_high && is_vietnam_cccd(&digits, line_has_cccd_cue) {
                cccd_count += 1;
                if redact {
                    output.push_str(lead);
                    output.push_str("[CCCD_ĐÃ_ẨN]");
                    output.push_str(trail);
                } else {
                    output.push_str(raw_tok);
                }
                continue;
            }

            if digit_ratio_high && line_has_bank_tax_cue && (digits.len() >= 9 && digits.len() <= 16) {
                tax_bank_count += 1;
                if redact {
                    output.push_str(lead);
                    output.push_str("[TK_MST_ĐÃ_ẨN]");
                    output.push_str(trail);
                } else {
                    output.push_str(raw_tok);
                }
                continue;
            }

            output.push_str(raw_tok);
        }
    }

    let mut findings = Vec::new();
    if has_secret_marking {
        findings.push(SensitiveFinding {
            category: SensitiveCategory::StateSecretMarking,
            count: detected_secret_markers.len(),
        });
    }
    if cccd_count > 0 {
        findings.push(SensitiveFinding {
            category: SensitiveCategory::NationalIdCccd,
            count: cccd_count,
        });
    }
    if phone_count > 0 {
        findings.push(SensitiveFinding {
            category: SensitiveCategory::PhoneNumber,
            count: phone_count,
        });
    }
    if email_count > 0 {
        findings.push(SensitiveFinding {
            category: SensitiveCategory::EmailAddress,
            count: email_count,
        });
    }
    if tax_bank_count > 0 {
        findings.push(SensitiveFinding {
            category: SensitiveCategory::TaxOrBankNumber,
            count: tax_bank_count,
        });
    }

    let total_redacted = if redact {
        cccd_count + phone_count + email_count + tax_bank_count
    } else {
        0
    };

    let report = RedactionReport {
        total_redacted,
        findings,
        has_secret_marking,
        detected_secret_markers,
        classification_hint,
        disclaimer: PII_ADVISORY_DISCLAIMER,
    };

    (if redact { output } else { text.to_string() }, report)
}

fn split_edge_punct(tok: &str) -> (&str, &str, &str) {
    let is_trim = |c: char| matches!(c, ',' | ';' | ':' | '"' | '\'' | '(' | ')' | '[' | ']' | '<' | '>' | '.');
    let start = tok.find(|c: char| !is_trim(c)).unwrap_or(tok.len());
    let rest = &tok[start..];
    let end = rest
        .rfind(|c: char| !is_trim(c))
        .map_or(0, |idx| idx + rest[idx..].chars().next().map_or(0, char::len_utf8));
    (&tok[..start], &rest[..end], &rest[end..])
}

fn is_email_token(s: &str) -> bool {
    let Some((local, domain)) = s.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && local.bytes().all(|b| b.is_ascii_alphanumeric() || b"._%+-".contains(&b))
        && domain.bytes().all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
}

fn is_vietnam_phone(core: &str, digits: &str) -> bool {
    if core.starts_with("+84") && (digits.len() == 11 || digits.len() == 12) {
        return true;
    }
    if digits.len() == 10 && digits.starts_with('0') {
        let second = digits.as_bytes()[1];
        return matches!(second, b'3' | b'5' | b'7' | b'8' | b'9');
    }
    if digits.len() == 11 && digits.starts_with("02") {
        return true;
    }
    false
}

fn is_vietnam_cccd(digits: &str, has_cue: bool) -> bool {
    // 12-digit Vietnamese citizen ID starts with province code 001..096 (always starts with '0').
    if digits.len() == 12 && digits.starts_with('0') {
        return true;
    }
    if has_cue && (digits.len() == 9 || digits.len() == 12) {
        return true;
    }
    false
}

// ---------------------------------------------------------------------------
// Safe Operational Audit Log (`upgrade.md` §24 — metadata only, zero raw PII)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct AuditEvent {
    pub timestamp_epoch_secs: u64,
    pub document_id: String,
    pub action: String,
    pub privacy_mode: PrivacyMode,
    pub outbound_allowed: bool,
    pub redacted_count: usize,
    pub outcome: String,
}

static GLOBAL_AUDIT_LOG: OnceLock<RwLock<Vec<AuditEvent>>> = OnceLock::new();
const MAX_AUDIT_ENTRIES: usize = 500;

fn audit_store() -> &'static RwLock<Vec<AuditEvent>> {
    GLOBAL_AUDIT_LOG.get_or_init(|| RwLock::new(Vec::new()))
}

/// Records a sanitized operational event to the in-memory security audit log.
pub fn record_audit_event(
    document_id: impl Into<String>,
    action: impl Into<String>,
    privacy_mode: PrivacyMode,
    outbound_allowed: bool,
    redacted_count: usize,
    outcome: impl Into<String>,
) {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let ev = AuditEvent {
        timestamp_epoch_secs: ts,
        document_id: document_id.into(),
        action: action.into(),
        privacy_mode,
        outbound_allowed,
        redacted_count,
        outcome: outcome.into(),
    };
    let mut guard = audit_store().write().unwrap_or_else(|e| e.into_inner());
    guard.push(ev);
    if guard.len() > MAX_AUDIT_ENTRIES {
        let excess = guard.len() - MAX_AUDIT_ENTRIES;
        guard.drain(..excess);
    }
}

/// Returns the most recent `limit` audit events (newest first).
pub fn recent_audit_events(limit: usize) -> Vec<AuditEvent> {
    let guard = audit_store().read().unwrap_or_else(|e| e.into_inner());
    guard.iter().rev().take(limit).cloned().collect()
}
