// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) GearOffice.
//! Digital Signature integration for Vietnamese CA local signing services:
//! - **VGCA (Ban Cơ yếu Chính phủ):** Local WebSocket `wss://127.0.0.1:8987`
//!   (`/SignApproved` & `/SignIssued`) paired with an ephemeral localhost HTTP bridge
//!   for `FileName` download and `FileUploadHandler` multipart/raw upload.
//! - **VNPT-CA Plugin:** Local WebSocket on ports `[4433, 4434, 4435, 9201, 9202]`
//!   sending `{"functionID": 2, "args": ["<base64_pdf>"], "funcCallback": "gearOfficeSign"}`.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignProvider {
    /// VGCA Ban Cơ yếu Chính phủ — Ký phê duyệt (`/SignApproved`).
    VgcaApproved,
    /// VGCA Ban Cơ yếu Chính phủ — Ký ban hành (`/SignIssued`).
    VgcaIssued,
    /// VNPT-CA Plugin — `functionID: 2` (`SignPDF`).
    VnptCa,
}

impl SignProvider {
    pub fn label(self) -> &'static str {
        match self {
            Self::VgcaApproved => "VGCA (Ký phê duyệt)",
            Self::VgcaIssued => "VGCA (Ký ban hành)",
            Self::VnptCa => "VNPT-CA",
        }
    }
}

/// Signs `pdf_bytes` using the selected local Windows signing service and returns the signed PDF bytes.
#[cfg(target_os = "windows")]
pub fn sign_pdf_bytes(provider: SignProvider, pdf_bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    match provider {
        SignProvider::VgcaApproved => sign_vgca("/SignApproved", pdf_bytes),
        SignProvider::VgcaIssued => sign_vgca("/SignIssued", pdf_bytes),
        SignProvider::VnptCa => sign_vnpt_ca(pdf_bytes),
    }
}

#[cfg(not(target_os = "windows"))]
pub fn sign_pdf_bytes(_provider: SignProvider, _pdf_bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    Err("Digital signing (VGCA / VNPT-CA) is only supported on Windows.".to_string())
}

#[cfg(target_os = "windows")]
fn run_ws_client(url: &str, payload_file: &std::path::Path, response_file: &std::path::Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    // Uses built-in Windows .NET ClientWebSocket (handles TLS 1.2 + self-signed localhost CA certs + large frames).
    let ps = r#"
param([string]$Url, [string]$InFile, [string]$OutFile)
$ErrorActionPreference = 'Stop'
[System.Net.ServicePointManager]::SecurityProtocol = [System.Net.SecurityProtocolType]::Tls12 -bor [System.Net.SecurityProtocolType]::Tls11 -bor [System.Net.SecurityProtocolType]::Tls
[System.Net.ServicePointManager]::ServerCertificateValidationCallback = { $true }
$ws = New-Object System.Net.WebSockets.ClientWebSocket
$cts = New-Object System.Threading.CancellationTokenSource(180000)
try {
    $ws.ConnectAsync([Uri]$Url, $cts.Token).GetAwaiter().GetResult()
    $payload = [System.IO.File]::ReadAllBytes($InFile)
    $seg = New-Object System.ArraySegment[byte](,$payload)
    $ws.SendAsync($seg, [System.Net.WebSockets.WebSocketMessageType]::Text, $true, $cts.Token).GetAwaiter().GetResult()

    $ms = New-Object System.IO.MemoryStream
    $buf = New-Object byte[] 65536
    do {
        $rseg = New-Object System.ArraySegment[byte](,$buf)
        $res = $ws.ReceiveAsync($rseg, $cts.Token).GetAwaiter().GetResult()
        if ($res.MessageType -eq [System.Net.WebSockets.WebSocketMessageType]::Close) { break }
        if ($res.Count -gt 0) { $ms.Write($buf, 0, $res.Count) }
    } while (-not $res.EndOfMessage)
    [System.IO.File]::WriteAllBytes($OutFile, $ms.ToArray())
} finally {
    try { $ws.Dispose() } catch {}
    try { $cts.Dispose() } catch {}
}
"#;

    let script_path = std::env::temp_dir().join(format!("gearoffice-ws-{}.ps1", std::process::id()));
    std::fs::write(&script_path, ps).map_err(|e| format!("Failed to write WebSocket helper: {e}"))?;

    let output = std::process::Command::new("powershell.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            &script_path.to_string_lossy(),
            "-Url",
            url,
            "-InFile",
            &payload_file.to_string_lossy(),
            "-OutFile",
            &response_file.to_string_lossy(),
        ])
        .output()
        .map_err(|e| format!("Failed to invoke PowerShell WebSocket client: {e}"))?;

    let _ = std::fs::remove_file(&script_path);
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("Could not connect to signing service at {url}")
        } else {
            stderr
        });
    }
    Ok(())
}

/// Connects to VGCA Sign Service (`wss://127.0.0.1:8987/SignApproved` or `/SignIssued`),
/// serving the active PDF over a temporary local HTTP bridge and capturing the signed PDF upload.
#[cfg(target_os = "windows")]
fn sign_vgca(endpoint: &str, pdf_bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Failed to start local VGCA HTTP bridge: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Failed to read bridge port: {e}"))?
        .port();
    let _ = listener.set_nonblocking(false);

    let pdf_arc = Arc::new(pdf_bytes);
    let uploaded: Arc<Mutex<Option<Vec<u8>>>> = Arc::new(Mutex::new(None));
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));

    let pdf_srv = pdf_arc.clone();
    let uploaded_srv = uploaded.clone();
    let done_srv = done.clone();

    let server_thread = std::thread::spawn(move || {
        // Serve up to 6 requests (GET /document.pdf + POST /upload + optional preflight).
        for _ in 0..8 {
            if done_srv.load(std::sync::atomic::Ordering::Relaxed) {
                break;
            }
            let Ok((mut stream, _)) = listener.accept() else { break };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));

            let mut buf = Vec::new();
            let mut chunk = [0u8; 8192];
            let mut header_end = None;
            let mut content_len = 0usize;

            while let Ok(n) = stream.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                if header_end.is_none() {
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let end = pos + 4;
                        header_end = Some(end);
                        let hdr = String::from_utf8_lossy(&buf[..pos]);
                        for line in hdr.lines() {
                            if let Some((k, v)) = line.split_once(':') {
                                if k.trim().eq_ignore_ascii_case("content-length") {
                                    content_len = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                        if content_len == 0 || buf.len() >= end + content_len {
                            break;
                        }
                    }
                } else if let Some(end) = header_end {
                    if buf.len() >= end + content_len {
                        break;
                    }
                }
            }

            let Some(end) = header_end else { continue };
            let req_head = String::from_utf8_lossy(&buf[..end]).to_string();
            let first_line = req_head.lines().next().unwrap_or("");

            if first_line.starts_with("GET ") {
                let resp_hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/pdf\r\nContent-Disposition: inline; filename=\"document.pdf\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    pdf_srv.len()
                );
                let _ = stream.write_all(resp_hdr.as_bytes());
                let _ = stream.write_all(&pdf_srv);
                let _ = stream.flush();
            } else if first_line.starts_with("POST ") {
                let body = &buf[end..];
                if let Some(extracted) = extract_pdf_from_upload(body) {
                    *uploaded_srv.lock().expect("vgca upload lock") = Some(extracted);
                    done_srv.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                let ok_json = r#"{"Status":true,"Message":"OK","FileName":"signed.pdf","FileServer":"http://127.0.0.1/signed.pdf"}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    ok_json.len(),
                    ok_json
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
                break;
            }
        }
    });

    let payload = format!(
        r#"{{"FileUploadHandler":"http://127.0.0.1:{port}/upload","FileName":"http://127.0.0.1:{port}/document.pdf","SessionId":"","JWTToken":"","DocNumber":"","IssuedDate":""}}"#
    );
    let in_file = std::env::temp_dir().join(format!("gearoffice-vgca-in-{}.json", std::process::id()));
    let out_file = std::env::temp_dir().join(format!("gearoffice-vgca-out-{}.json", std::process::id()));
    std::fs::write(&in_file, payload.as_bytes()).map_err(|e| format!("Failed to write VGCA payload: {e}"))?;

    let ws_url = format!("wss://127.0.0.1:8987{endpoint}");
    let ws_res = run_ws_client(&ws_url, &in_file, &out_file);

    done.store(true, std::sync::atomic::Ordering::Relaxed);
    // Wake the listener thread cleanly if it is still waiting on accept().
    let _ = std::net::TcpStream::connect(("127.0.0.1", port));
    let _ = server_thread.join();

    let resp_text = std::fs::read_to_string(&out_file).unwrap_or_default();
    let _ = std::fs::remove_file(&in_file);
    let _ = std::fs::remove_file(&out_file);

    if let Err(err) = ws_res {
        return Err(format!("Không thể kết nối VGCA Sign Service (wss://127.0.0.1:8987). Hãy chắc chắn VGCA đang chạy. Chi tiết: {err}"));
    }

    if let Some(signed) = uploaded.lock().expect("vgca upload lock").take() {
        return Ok(signed);
    }

    // Check if VGCA returned a message (e.g. user cancelled).
    if let Some(msg) = extract_json_str(&resp_text, "Message") {
        return Err(format!("VGCA: {msg}"));
    }
    Err("VGCA không trả về tệp PDF đã ký (có thể người dùng đã hủy ký).".to_string())
}

/// Extracts raw `%PDF- ... %%EOF` bytes from either a raw PDF POST body or a `multipart/form-data` upload.
fn extract_pdf_from_upload(body: &[u8]) -> Option<Vec<u8>> {
    let start = body.windows(5).position(|w| w == b"%PDF-")?;
    let tail = &body[start..];
    if let Some(eof_pos) = tail.windows(5).rposition(|w| w == b"%%EOF") {
        let mut end = eof_pos + 5;
        while end < tail.len() && matches!(tail[end], b'\r' | b'\n') {
            end += 1;
        }
        Some(tail[..end].to_vec())
    } else {
        Some(tail.to_vec())
    }
}

/// Connects to VNPT-CA Plugin (`wss://127.0.0.1:{4433,4434,4435,9201,9202}`) and invokes `functionID: 2` (`SignPDF`).
#[cfg(target_os = "windows")]
fn sign_vnpt_ca(pdf_bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    let b64 = encode_base64(&pdf_bytes);
    let payload = format!(r#"{{"functionID":2,"args":["{b64}"],"funcCallback":"gearOfficeSign"}}"#);
    let in_file = std::env::temp_dir().join(format!("gearoffice-vnpt-in-{}.json", std::process::id()));
    let out_file = std::env::temp_dir().join(format!("gearoffice-vnpt-out-{}.txt", std::process::id()));
    std::fs::write(&in_file, payload.as_bytes()).map_err(|e| format!("Failed to write VNPT-CA payload: {e}"))?;

    let ports = [4433u16, 4434, 4435, 9201, 9202];
    let mut last_err = String::new();
    let mut connected = false;
    for port in ports {
        let url = format!("wss://127.0.0.1:{port}");
        match run_ws_client(&url, &in_file, &out_file) {
            Ok(()) => {
                connected = true;
                break;
            }
            Err(e) => last_err = e,
        }
    }

    let resp_raw = std::fs::read_to_string(&out_file).unwrap_or_default();
    let _ = std::fs::remove_file(&in_file);
    let _ = std::fs::remove_file(&out_file);

    if !connected {
        return Err(format!("Không thể kết nối VNPT-CA Plugin (cổng 4433/4434/4435/9201/9202). Hãy chắc chắn VNPT-CA Plugin đang chạy. Chi tiết: {last_err}"));
    }

    // VNPT-CA replies with `<json>*<funcCallback>`.
    let json_part = resp_raw.split('*').next().unwrap_or(&resp_raw).trim();
    let code = extract_json_i64(json_part, "code").unwrap_or(-1);
    if code != 0 {
        let msg = extract_json_str(json_part, "error")
            .or_else(|| extract_json_str(json_part, "message"))
            .unwrap_or_else(|| "Ký số bị hủy hoặc lỗi chứng thư".to_string());
        return Err(format!("VNPT-CA (mã {code}): {msg}"));
    }
    let signed_b64 = extract_json_str(json_part, "data")
        .ok_or_else(|| "VNPT-CA không trả về dữ liệu PDF đã ký.".to_string())?;
    decode_base64(&signed_b64).ok_or_else(|| "Không thể giải mã Base64 PDF từ VNPT-CA.".to_string())
}

fn extract_json_str(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let pos = json.find(&needle)? + needle.len();
    let rest = json[pos..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(next) = chars.next() {
                match next {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    other => out.push(other),
                }
            }
        } else if c == '"' {
            return Some(out);
        } else {
            out.push(c);
        }
    }
    None
}

fn extract_json_i64(json: &str, key: &str) -> Option<i64> {
    let needle = format!("\"{key}\"");
    let pos = json.find(&needle)? + needle.len();
    let rest = json[pos..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let num: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    num.parse().ok()
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 63) as usize] as char } else { '=' });
    }
    out
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for b in input.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => return None,
        };
        buf = (buf << 6) | (v as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}
