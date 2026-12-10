//! Secure GearOffice AI Proxy Transport Client, Windows Credential Manager Vault (`GearOffice-AI`),
//! Native WinHTTP TLS 1.3 SSE Streaming Client, and Strict Command Validator.
//!
//! Neutral infrastructure shared by all isolated AI engines without any domain/business logic.

use std::sync::{Arc, OnceLock, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Windows Credential Manager target service name.
pub const CREDENTIAL_SERVICE_NAME: &str = "GearOffice-AI";
/// Private installation credential, retained when signing out of an Access Key.
#[cfg(windows)]
const DEVICE_CREDENTIAL_SERVICE_NAME: &str = "GearOffice-AI-Device";
/// Default GearOffice AI Proxy base URL.
pub const DEFAULT_PROXY_BASE_URL: &str = "https://api.2gear.me";
/// Non-sensitive settings key storing only the Proxy Server base URL (never keys or tokens).
pub const PROXY_URL_SETTING_KEY: &str = "ai.proxy_url";
/// Hard cap on outbound JSON payload size (128 KB).
pub const MAX_PAYLOAD_BYTES: usize = 128 * 1024;
/// Hard cap on validated AI command text length.
pub const MAX_COMMAND_TEXT_CHARS: usize = 32_000;

/// Global in-memory authentication state (short-lived JWT lives in RAM only).
#[derive(Clone, Debug, Default)]
pub struct AuthState {
    pub jwt_token: Option<String>,
    pub expires_at_epoch_secs: u64,
    pub server_url: String,
    pub tier: String,
    pub plan_label: Option<String>,
}

impl AuthState {
    pub fn is_authenticated(&self) -> bool {
        let Some(token) = self.jwt_token.as_deref() else { return false };
        if token.is_empty() {
            return false;
        }
        if self.expires_at_epoch_secs == 0 {
            return true;
        }
        now_epoch_secs() + 15 < self.expires_at_epoch_secs
    }

    pub fn bearer_token(&self) -> Option<String> {
        if self.is_authenticated() {
            self.jwt_token.clone()
        } else {
            None
        }
    }

    pub fn set_session(
        &mut self,
        jwt_token: String,
        expires_at_epoch_secs: u64,
        server_url: String,
        tier: String,
        plan_label: Option<String>,
    ) {
        self.jwt_token = Some(jwt_token);
        self.expires_at_epoch_secs = expires_at_epoch_secs;
        self.server_url = server_url;
        self.tier = tier;
        self.plan_label = plan_label;
    }

    pub fn clear_session(&mut self) {
        self.jwt_token = None;
        self.expires_at_epoch_secs = 0;
        self.tier.clear();
        self.plan_label = None;
    }
}

/// Process-wide `Arc<RwLock<AuthState>>` shared across all GearOffice editor windows.
pub fn global_auth() -> Arc<RwLock<AuthState>> {
    static AUTH: OnceLock<Arc<RwLock<AuthState>>> = OnceLock::new();
    AUTH.get_or_init(|| {
        Arc::new(RwLock::new(AuthState {
            jwt_token: None,
            expires_at_epoch_secs: 0,
            server_url: DEFAULT_PROXY_BASE_URL.to_string(),
            tier: "basic".to_string(),
            plan_label: None,
        }))
    })
    .clone()
}

/// Clears the RAM JWT session and removes the stored Access Key from Windows Credential Manager.
pub fn revoke_session() {
    if let Ok(mut guard) = global_auth().write() {
        guard.clear_session();
    }
    delete_access_key();
}

/// Returns `true` if a saved Access Key is present in Windows Credential Manager.
pub fn has_stored_access_key() -> bool {
    load_access_key().is_some()
}

/// Silently exchanges any stored Access Key for a RAM JWT on a background thread on demand.
pub fn prewarm_session_in_background() {
    static PREWARMED: OnceLock<()> = OnceLock::new();
    PREWARMED.get_or_init(|| {
        let Some(stored_key) = load_access_key() else {
            return;
        };
        let already_authed = global_auth().read().is_ok_and(|g| g.is_authenticated());
        if already_authed {
            return;
        }
        std::thread::spawn(move || {
            let proxy_url = DEFAULT_PROXY_BASE_URL.to_string();
            match verify_access_key(&proxy_url, &stored_key) {
                Ok(resp) => {
                    let tier = resp.tier.unwrap_or_else(|| "basic".to_string());
                    if let Ok(mut guard) = global_auth().write() {
                        guard.set_session(resp.jwt_token, resp.expires_at, proxy_url, tier, resp.plan);
                    }
                }
                Err(ProxyError::Unauthorized(_)) => {
                    revoke_session();
                }
                Err(_) => {}
            }
        });
    });
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(windows)]
pub fn save_access_key(access_key: &str) -> Result<(), String> {
    save_vault_credential(CREDENTIAL_SERVICE_NAME, access_key)
}

#[cfg(windows)]
fn save_vault_credential(service: &str, value: &str) -> Result<(), String> {
    use windows::Win32::Security::Credentials::{
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredWriteW,
    };
    use windows::core::PWSTR;

    let key = value.trim();
    if key.is_empty() {
        return Err("Access Key cannot be empty.".into());
    }
    let mut target: Vec<u16> = service.encode_utf16().chain(std::iter::once(0)).collect();
    let mut user: Vec<u16> = "GearOfficeUser".encode_utf16().chain(std::iter::once(0)).collect();
    let mut blob = key.as_bytes().to_vec();

    let cred = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(target.as_mut_ptr()),
        UserName: PWSTR(user.as_mut_ptr()),
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };

    unsafe { CredWriteW(&cred, 0) }
        .map_err(|e| format!("Windows Credential Manager write failed: {e}"))
}

#[cfg(windows)]
pub fn load_access_key() -> Option<String> {
    load_vault_credential(CREDENTIAL_SERVICE_NAME).ok().flatten()
}

#[cfg(windows)]
fn load_vault_credential(service: &str) -> Result<Option<String>, String> {
    use windows::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CREDENTIALW, CredFree, CredReadW};
    use windows::core::PCWSTR;

    let target: Vec<u16> = service.encode_utf16().chain(std::iter::once(0)).collect();
    let mut ptr: *mut CREDENTIALW = std::ptr::null_mut();
    unsafe {
        if let Err(err) = CredReadW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, Some(0), &mut ptr) {
            if err.code() == windows::core::HRESULT::from_win32(1168) {
                return Ok(None);
            }
            return Err(format!("Windows Credential Manager read failed: {err}"));
        }
        if ptr.is_null() {
            return Err("Windows Credential Manager returned no credential.".into());
        }
        let cred = &*ptr;
        let result = if !cred.CredentialBlob.is_null() && cred.CredentialBlobSize > 0 {
            let slice = std::slice::from_raw_parts(cred.CredentialBlob, cred.CredentialBlobSize as usize);
            String::from_utf8(slice.to_vec())
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        } else {
            None
        };
        CredFree(ptr as *const _);
        Ok(result)
    }
}

#[cfg(windows)]
fn device_token() -> Result<&'static str, ProxyError> {
    static DEVICE_TOKEN: OnceLock<Result<String, String>> = OnceLock::new();
    match DEVICE_TOKEN.get_or_init(load_or_create_device_token) {
        Ok(token) => Ok(token.as_str()),
        Err(message) => Err(ProxyError::Other(message.clone())),
    }
}

#[cfg(windows)]
fn load_or_create_device_token() -> Result<String, String> {
    let local_data = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| "Windows local application data is unavailable.".to_string())?;
    let directory = std::path::PathBuf::from(local_data).join("GearOffice");
    std::fs::create_dir_all(&directory)
        .map_err(|_| "Unable to prepare device credential storage.".to_string())?;
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join("ai-device.lock"))
        .map_err(|_| "Unable to open the device credential lock.".to_string())?;
    lock.lock()
        .map_err(|_| "Unable to lock device credential registration.".to_string())?;

    if let Some(token) = load_vault_credential(DEVICE_CREDENTIAL_SERVICE_NAME)? {
        if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
            return Err("Stored device credential is invalid. Contact your administrator.".into());
        }
        return Ok(token);
    }
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| "Unable to generate a secure device credential.".to_string())?;
    let token: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    save_vault_credential(DEVICE_CREDENTIAL_SERVICE_NAME, &token)?;
    Ok(token)
}

#[cfg(windows)]
pub fn delete_access_key() {
    use windows::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CredDeleteW};
    use windows::core::PCWSTR;

    let target: Vec<u16> = CREDENTIAL_SERVICE_NAME.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = CredDeleteW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, Some(0));
    }
}

#[cfg(not(windows))]
pub fn save_access_key(_access_key: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(not(windows))]
pub fn load_access_key() -> Option<String> {
    None
}

#[cfg(not(windows))]
pub fn delete_access_key() {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProxyError {
    Unauthorized(String),
    RateLimited(String),
    Other(String),
}

impl std::fmt::Display for ProxyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProxyError::Unauthorized(m) | ProxyError::RateLimited(m) | ProxyError::Other(m) => f.write_str(m),
        }
    }
}

#[derive(Serialize)]
struct VerifyKeyPayload<'a> {
    access_key: &'a str,
}

#[derive(Deserialize, Debug, Clone)]
pub struct VerifyKeyResponse {
    pub jwt_token: String,
    #[serde(default)]
    pub expires_at: u64,
    #[serde(default)]
    pub tier: Option<String>,
    #[serde(default)]
    pub plan: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct ChatHistoryMessage {
    pub role: String,
    pub content: String,
}

#[derive(Serialize)]
pub struct GeminiChatPayload<'a> {
    pub action: &'a str,
    pub document_kind: &'a str,
    pub prompt: &'a str,
    pub context: &'a str,
    pub grounding: bool,
    #[serde(rename = "preferredMode", skip_serializing_if = "Option::is_none")]
    pub preferred_mode: Option<&'a str>,
    #[serde(rename = "runtimeContext", skip_serializing_if = "Option::is_none")]
    pub runtime_context: Option<&'a str>,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub messages: &'a [ChatHistoryMessage],
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub tools: &'a [serde_json::Value],
    #[serde(rename = "agentStep", skip_serializing_if = "Option::is_none")]
    pub agent_step: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValidatedAiCommand {
    InsertText { text: String },
}

#[derive(Deserialize)]
struct RawAiCommand {
    command: String,
    #[serde(default)]
    text: String,
}

pub fn validate_ai_command(raw_json: &str) -> Result<ValidatedAiCommand, String> {
    let parsed: RawAiCommand = serde_json::from_str(raw_json)
        .map_err(|_| "Rejected malformed AI command payload.".to_string())?;
    match parsed.command.as_str() {
        "insert_text" => {
            let sanitized: String = parsed
                .text
                .chars()
                .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
                .take(MAX_COMMAND_TEXT_CHARS)
                .collect();
            if sanitized.trim().is_empty() {
                return Err("Rejected empty insert_text command.".into());
            }
            Ok(ValidatedAiCommand::InsertText { text: sanitized })
        }
        other => Err(format!("Blocked disallowed AI command: {other}")),
    }
}

#[derive(Clone, Debug)]
pub enum StreamEvent {
    Delta(String),
    Command(ValidatedAiCommand),
    ToolCalls(Vec<serde_json::Value>),
    ReasoningSummary(String),
    Done,
}

#[derive(Deserialize)]
struct SseFrame {
    #[serde(default)]
    delta: Option<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    command: Option<serde_json::Value>,
    #[serde(default)]
    tool_calls: Option<Vec<serde_json::Value>>,
    #[serde(default)]
    tool_call: Option<serde_json::Value>,
    #[serde(default, alias = "functionCall")]
    function_call: Option<serde_json::Value>,
    #[serde(default, alias = "status")]
    reasoning_summary: Option<String>,
    #[serde(default)]
    done: bool,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Debug, Clone)]
struct ParsedEndpoint {
    https: bool,
    host: String,
    port: u16,
    base_path: String,
}

fn parse_proxy_url(raw: &str) -> Result<ParsedEndpoint, ProxyError> {
    let trimmed = raw.trim().trim_end_matches('/');
    let (https, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(ProxyError::Other("Proxy URL must start with https://".into()));
    };

    let (authority, base_path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], rest[idx..].to_string()),
        None => (rest, String::new()),
    };
    if authority.is_empty() || authority.contains(['@', ' ', '\r', '\n']) {
        return Err(ProxyError::Other("Invalid Proxy Server host.".into()));
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => {
            let port = p.parse::<u16>().map_err(|_| ProxyError::Other("Invalid Proxy Server port.".into()))?;
            (h.to_string(), port)
        }
        None => (authority.to_string(), if https { 443 } else { 80 }),
    };

    let is_loopback = host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1";
    if !https && !is_loopback {
        return Err(ProxyError::Other("HTTPS (TLS 1.3) is required for remote Proxy Servers.".into()));
    }

    Ok(ParsedEndpoint { https, host, port, base_path })
}

#[cfg(windows)]
struct WinHttpGuard(*mut std::ffi::c_void);

#[cfg(windows)]
impl Drop for WinHttpGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = windows::Win32::Networking::WinHttp::WinHttpCloseHandle(self.0);
            }
        }
    }
}

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
pub fn verify_access_key(base_url: &str, access_key: &str) -> Result<VerifyKeyResponse, ProxyError> {
    let endpoint = parse_proxy_url(base_url)?;
    let body = serde_json::to_vec(&VerifyKeyPayload { access_key: access_key.trim() })
        .map_err(|e| ProxyError::Other(format!("Failed to encode auth request: {e}")))?;
    let path = format!("{}/api/auth/verify-key", endpoint.base_path);
    let mut raw_response = Vec::new();
    let status = winhttp_post_stream(&endpoint, &path, None, &body, "application/json", |chunk| {
        if raw_response.len() + chunk.len() <= 64 * 1024 {
            raw_response.extend_from_slice(chunk);
        }
        Ok(())
    })?;

    match status {
        200..=299 => serde_json::from_slice::<VerifyKeyResponse>(&raw_response)
            .map_err(|e| ProxyError::Other(format!("Invalid authentication response from server: {e}"))),
        401 | 403 => Err(ProxyError::Unauthorized(
            "Invalid, expired, or revoked Access Key (401 Unauthorized).".into(),
        )),
        429 => Err(ProxyError::RateLimited("Too many verification attempts. Please wait a minute.".into())),
        code => Err(ProxyError::Other(format!("Authentication server returned HTTP {code}."))),
    }
}

#[cfg(windows)]
pub fn stream_gemini_chat(
    base_url: &str,
    jwt_token: &str,
    payload: &GeminiChatPayload<'_>,
    on_event: impl FnMut(StreamEvent),
) -> Result<(), ProxyError> {
    stream_gemini_chat_cancellable(base_url, jwt_token, payload, None, on_event)
}

#[cfg(windows)]
pub fn stream_gemini_chat_cancellable(
    base_url: &str,
    jwt_token: &str,
    payload: &GeminiChatPayload<'_>,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    mut on_event: impl FnMut(StreamEvent),
) -> Result<(), ProxyError> {
    let endpoint = parse_proxy_url(base_url)?;
    let body = serde_json::to_vec(payload)
        .map_err(|e| ProxyError::Other(format!("Failed to encode chat payload: {e}")))?;
    if body.len() > MAX_PAYLOAD_BYTES {
        return Err(ProxyError::Other(format!(
            "Selected document context exceeds the {} KB security limit. Please select a smaller excerpt.",
            MAX_PAYLOAD_BYTES / 1024
        )));
    }
    let path = format!("{}/api/v1/gemini/chat", endpoint.base_path);
    const MAX_RETRIES: usize = 2;

    for attempt in 0..=MAX_RETRIES {
        if cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed)) {
            return Ok(());
        }
        let mut sse_bytes: Vec<u8> = Vec::new();
        let mut stream_err: Option<ProxyError> = None;
        let mut emitted_any = false;

        let res = winhttp_post_stream_cancellable(
            &endpoint,
            &path,
            Some(jwt_token),
            &body,
            "text/event-stream",
            cancel,
            |chunk| {
                sse_bytes.extend_from_slice(chunk);
                while let Some(pos) = sse_bytes.iter().position(|&b| b == b'\n') {
                    let line_bytes: Vec<u8> = sse_bytes.drain(..=pos).collect();
                    let line = String::from_utf8_lossy(&line_bytes[..line_bytes.len().saturating_sub(1)])
                        .trim_end_matches('\r')
                        .to_string();
                    if let Some(data) = line.strip_prefix("data:") {
                        let data = data.trim();
                        if data.is_empty() {
                            continue;
                        }
                        if data == "[DONE]" {
                            on_event(StreamEvent::Done);
                            continue;
                        }
                        if let Ok(frame) = serde_json::from_str::<SseFrame>(data) {
                            if let Some(err) = frame.error {
                                let msg = if err.trim().is_empty() {
                                    "Stream aborted by server.".to_string()
                                } else {
                                    err
                                };
                                stream_err = Some(ProxyError::Other(msg.clone()));
                                return Err(ProxyError::Other(msg));
                            }
                            if let Some(summary) = frame.reasoning_summary {
                                let s = summary.trim();
                                if !s.is_empty() {
                                    on_event(StreamEvent::ReasoningSummary(s.to_string()));
                                }
                            }
                            if let Some(delta) = frame.delta.or(frame.text) {
                                if !delta.is_empty() {
                                    emitted_any = true;
                                    on_event(StreamEvent::Delta(delta));
                                }
                            }
                            let mut collected_calls = frame.tool_calls.unwrap_or_default();
                            if let Some(single) = frame.tool_call {
                                collected_calls.push(single);
                            }
                            if let Some(fc) = frame.function_call {
                                collected_calls.push(fc);
                            }
                            if !collected_calls.is_empty() {
                                emitted_any = true;
                                on_event(StreamEvent::ToolCalls(collected_calls));
                            }
                            if let Some(cmd_val) = frame.command {
                                if let Ok(cmd_str) = serde_json::to_string(&cmd_val) {
                                    if let Ok(validated) = validate_ai_command(&cmd_str) {
                                        emitted_any = true;
                                        on_event(StreamEvent::Command(validated));
                                    }
                                }
                            }
                            if frame.done {
                                on_event(StreamEvent::Done);
                            }
                        }
                    }
                }
                Ok(())
            },
        );

        if let Some(err) = stream_err {
            return Err(err);
        }

        let transient_retry = match &res {
            Ok(502 | 503 | 504) if !emitted_any && attempt < MAX_RETRIES => true,
            Err(ProxyError::Other(_)) if !emitted_any && attempt < MAX_RETRIES => true,
            _ => false,
        };
        if transient_retry {
            let wait_ms = if attempt == 0 { 600u64 } else { 1400u64 };
            let mut slept = 0u64;
            while slept < wait_ms {
                if cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed)) {
                    return Ok(());
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
                slept += 100;
            }
            continue;
        }

        let status = res?;
        return match status {
            200..=299 => {
                on_event(StreamEvent::Done);
                Ok(())
            }
            401 | 403 => Err(ProxyError::Unauthorized(
                "Session expired or Access Key revoked (401 Unauthorized). Please re-enter your Access Key.".into(),
            )),
            413 => Err(ProxyError::Other("Request payload too large for server limit (HTTP 413).".into())),
            429 => Err(ProxyError::RateLimited(
                "Access Key tạm chạm giới hạn lượt gọi hoặc đã hết hạn mức. Vui lòng thử lại sau ít phút.".into(),
            )),
            code => Err(ProxyError::Other(format!("AI Server returned HTTP {code}."))),
        };
    }

    Err(ProxyError::Other("AI request failed after retries.".into()))
}

#[cfg(windows)]
fn winhttp_post_stream(
    endpoint: &ParsedEndpoint,
    path: &str,
    bearer_jwt: Option<&str>,
    body: &[u8],
    accept: &str,
    on_chunk: impl FnMut(&[u8]) -> Result<(), ProxyError>,
) -> Result<u32, ProxyError> {
    winhttp_post_stream_cancellable(endpoint, path, bearer_jwt, body, accept, None, on_chunk)
}

#[cfg(windows)]
fn winhttp_post_stream_cancellable(
    endpoint: &ParsedEndpoint,
    path: &str,
    bearer_jwt: Option<&str>,
    body: &[u8],
    accept: &str,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    mut on_chunk: impl FnMut(&[u8]) -> Result<(), ProxyError>,
) -> Result<u32, ProxyError> {
    use windows::Win32::Networking::WinHttp::{
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE,
        WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS, WINHTTP_QUERY_FLAG_NUMBER,
        WINHTTP_QUERY_STATUS_CODE, WinHttpAddRequestHeaders, WinHttpConnect, WinHttpOpen,
        WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
        WinHttpSendRequest, WinHttpSetTimeouts,
    };
    use windows::core::PCWSTR;

    unsafe {
        let ua = wide("GearOffice-Windows/1.0");
        let session = WinHttpGuard(WinHttpOpen(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ));
        if session.0.is_null() {
            return Err(ProxyError::Other("Failed to initialize Windows WinHTTP session.".into()));
        }
        let _ = WinHttpSetTimeouts(session.0, 15_000, 15_000, 30_000, 90_000);

        let host_w = wide(&endpoint.host);
        let connect = WinHttpGuard(WinHttpConnect(session.0, PCWSTR(host_w.as_ptr()), endpoint.port, 0));
        if connect.0.is_null() {
            return Err(ProxyError::Other("Failed to connect to GearOffice AI Proxy Server.".into()));
        }

        let verb_w = wide("POST");
        let path_w = wide(path);
        let flags = if endpoint.https { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        let request = WinHttpGuard(WinHttpOpenRequest(
            connect.0,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        ));
        if request.0.is_null() {
            return Err(ProxyError::Other("Failed to open HTTPS request.".into()));
        }

        let device = device_token()?;
        let mut headers = format!("Content-Type: application/json\r\nAccept: {accept}\r\nX-Device-Token: {device}\r\n");
        if let Some(jwt) = bearer_jwt {
            headers.push_str(&format!("Authorization: Bearer {jwt}\r\n"));
        }
        let headers_w = wide(&headers);
        let hdr_slice = &headers_w[..headers_w.len().saturating_sub(1)];
        WinHttpAddRequestHeaders(request.0, hdr_slice, WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE)
            .map_err(|e| ProxyError::Other(format!("Failed to attach HTTP headers: {e}")))?;

        WinHttpSendRequest(
            request.0,
            None,
            Some(body.as_ptr() as *const _),
            body.len() as u32,
            body.len() as u32,
            0,
        )
        .map_err(|e| ProxyError::Other(format!("Unable to reach AI Proxy Server: {e}")))?;

        WinHttpReceiveResponse(request.0, std::ptr::null_mut())
            .map_err(|e| ProxyError::Other(format!("No response from AI Proxy Server: {e}")))?;

        let mut status_code: u32 = 0;
        let mut status_len: u32 = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status_code as *mut u32 as *mut _),
            &mut status_len,
            std::ptr::null_mut(),
        )
        .map_err(|e| ProxyError::Other(format!("Failed to read HTTP status: {e}")))?;

        if status_code == 401 || status_code == 403 || status_code == 429 {
            return Ok(status_code);
        }

        let mut buf = [0u8; 4096];
        loop {
            if cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed)) {
                break;
            }
            let mut bytes_read: u32 = 0;
            WinHttpReadData(
                request.0,
                buf.as_mut_ptr() as *mut _,
                buf.len() as u32,
                &mut bytes_read,
            )
            .map_err(|e| ProxyError::Other(format!("Stream read error: {e}")))?;
            if bytes_read == 0 {
                break;
            }
            if cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed)) {
                break;
            }
            on_chunk(&buf[..bytes_read as usize])?;
        }

        Ok(status_code)
    }
}

#[cfg(not(windows))]
pub fn verify_access_key(_base_url: &str, _access_key: &str) -> Result<VerifyKeyResponse, ProxyError> {
    Err(ProxyError::Other("Windows native WinHTTP client is required on this build.".into()))
}

#[cfg(not(windows))]
pub fn stream_gemini_chat(
    _base_url: &str,
    _jwt_token: &str,
    _payload: &GeminiChatPayload<'_>,
    _on_event: impl FnMut(StreamEvent),
) -> Result<(), ProxyError> {
    Err(ProxyError::Other("Windows native WinHTTP client is required on this build.".into()))
}

#[cfg(not(windows))]
pub fn stream_gemini_chat_cancellable(
    _base_url: &str,
    _jwt_token: &str,
    _payload: &GeminiChatPayload<'_>,
    _cancel: Option<&std::sync::atomic::AtomicBool>,
    _on_event: impl FnMut(StreamEvent),
) -> Result<(), ProxyError> {
    Err(ProxyError::Other("Windows native WinHTTP client is required on this build.".into()))
}
