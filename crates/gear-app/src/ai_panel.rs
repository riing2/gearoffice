// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Real GearAI DeepSeek Integration (`crates/gear-app/src/ai_panel.rs`).
//!
//! Connects directly to `gear_ai_transport::deepseek_client` (WinHTTP TLS 1.3 SSE, Windows
//! Credential Vault, DSML wire sanitization, and cooperative cancellation).
//!
//! NON-NEGOTIABLE GUARANTEES (§24):
//! - NEVER fabricates canned "Analyzed document" responses!
//! - If API credentials / proxy session are not configured, reports exact configuration status.
//! - NEVER sends PDF or sensitive document contents automatically to cloud AI.
//! - Strips raw DSML / tool protocol tokens before displaying assistant output.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gear_ai_transport::deepseek_client::{
    ChatHistoryMessage, GeminiChatPayload, StreamEvent, global_auth, has_stored_access_key,
    load_access_key, stream_gemini_chat_cancellable, verify_access_key,
};
use gear_ai_transport::sanitize_wire_response;
use gear_formats::DocumentDomain;

pub struct GearAiPanelState {
    pub model: &'static str,
    pub messages: Arc<Mutex<Vec<(String, String)>>>,
    pub in_flight: Arc<AtomicBool>,
    pub cancel_flag: Arc<AtomicBool>,
}

impl Default for GearAiPanelState {
    fn default() -> Self {
        Self {
            model: "deepseek-chat",
            messages: Arc::new(Mutex::new(Vec::new())),
            in_flight: Arc::new(AtomicBool::new(false)),
            cancel_flag: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl GearAiPanelState {
    pub fn toggle_model(&mut self) {
        self.model = if self.model == "deepseek-chat" {
            "deepseek-reasoner"
        } else {
            "deepseek-chat"
        };
    }

    pub fn cancel_active(&self) {
        self.cancel_flag.store(true, Ordering::Relaxed);
    }

    pub fn is_busy(&self) -> bool {
        self.in_flight.load(Ordering::Relaxed)
    }

    pub fn snapshot_messages(&self) -> Vec<(String, String)> {
        self.messages
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn clear(&self) {
        self.cancel_active();
        if let Ok(mut g) = self.messages.lock() {
            g.clear();
        }
    }

    /// Submits a real user prompt to `gear_ai_transport::deepseek_client` on a background thread.
    /// Returns immediately without blocking GPUI; NEVER fabricates fake local analysis!
    pub fn submit_prompt(
        &self,
        prompt: String,
        active_domain: Option<DocumentDomain>,
        selected_excerpt: Option<String>,
    ) {
        let trimmed = prompt.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        if let Ok(mut g) = self.messages.lock() {
            g.push(("You".to_string(), trimmed.clone()));
        }

        // PDF Privacy Guard (§24): NEVER send PDF content automatically to cloud AI!
        if active_domain == Some(DocumentDomain::Pdf) {
            if let Ok(mut g) = self.messages.lock() {
                g.push((
                    "GearAI".to_string(),
                    "Chính sách bảo mật PDF: GearAI không tự động gửi nội dung PDF lên đám mây."
                        .to_string(),
                ));
            }
            return;
        }

        // Check actual configured credentials (Windows Credential Vault or env var)
        let access_key = std::env::var("GEAR_AI_ACCESS_KEY")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(load_access_key);
        let auth_snapshot = global_auth()
            .read()
            .ok()
            .map(|a| (a.server_url.clone(), a.jwt_token.clone()));

        let has_jwt = auth_snapshot
            .as_ref()
            .and_then(|(_, jwt)| jwt.as_ref())
            .is_some();

        if !has_jwt && access_key.is_none() && !has_stored_access_key() {
            if let Ok(mut g) = self.messages.lock() {
                g.push((
                    "GearAI".to_string(),
                    "Chưa cấu hình GearAI / DeepSeek API: vui lòng thiết lập biến môi trường GEAR_AI_ACCESS_KEY hoặc lưu Access Key trong Windows Credential Vault."
                        .to_string(),
                ));
            }
            return;
        }

        // Dispatch real DeepSeek streaming request on background worker
        self.cancel_flag.store(false, Ordering::Relaxed);
        self.in_flight.store(true, Ordering::Relaxed);
        let msgs = Arc::clone(&self.messages);
        let in_flight = Arc::clone(&self.in_flight);
        let cancel = Arc::clone(&self.cancel_flag);
        let base_url = auth_snapshot
            .as_ref()
            .map(|(u, _)| u.clone())
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| {
                std::env::var("GEAR_AI_PROXY_URL")
                    .unwrap_or_else(|_| "https://api.deepseek.com".to_string())
            });
        let existing_jwt = auth_snapshot.and_then(|(_, j)| j);
        let model_name = self.model.to_string();
        let doc_kind_str = match active_domain {
            Some(DocumentDomain::Writer) => "writer",
            Some(DocumentDomain::Spreadsheet) => "spreadsheet",
            Some(DocumentDomain::Presentation) => "presentation",
            _ => "general",
        };

        std::thread::spawn(move || {
            let jwt_res: Result<String, String> = if let Some(tok) = existing_jwt {
                Ok(tok)
            } else if let Some(key) = access_key {
                verify_access_key(&base_url, &key)
                    .map(|resp| resp.jwt_token)
                    .map_err(|e| format!("Xác thực GearAI thất bại: {e:?}"))
            } else {
                Err("Không tìm thấy Access Key hợp lệ.".to_string())
            };

            match jwt_res {
                Err(err_msg) => {
                    if let Ok(mut g) = msgs.lock() {
                        g.push(("GearAI".to_string(), err_msg));
                    }
                }
                Ok(jwt) => {
                    let history: Vec<ChatHistoryMessage> = Vec::new();
                    let doc_ctx = selected_excerpt.as_deref().unwrap_or("");
                    let payload = GeminiChatPayload {
                        action: "chat",
                        document_kind: doc_kind_str,
                        prompt: &trimmed,
                        context: doc_ctx,
                        grounding: false,
                        preferred_mode: Some(&model_name),
                        runtime_context: None,
                        messages: &history,
                        tools: &[],
                        agent_step: None,
                    };
                    let mut acc = String::new();
                    let res = stream_gemini_chat_cancellable(
                        &base_url,
                        &jwt,
                        &payload,
                        Some(&cancel),
                        |ev| match ev {
                            StreamEvent::Delta(chunk) => acc.push_str(&chunk),
                            StreamEvent::Command(_)
                            | StreamEvent::ToolCalls(_)
                            | StreamEvent::ReasoningSummary(_)
                            | StreamEvent::Done => {}
                        },
                    );
                    let final_text = match res {
                        Ok(()) if cancel.load(Ordering::Relaxed) => {
                            "Yêu cầu GearAI đã được hủy.".to_string()
                        }
                        Ok(()) => {
                            let (clean, _stripped) = sanitize_wire_response(&acc);
                            if clean.trim().is_empty() {
                                "GearAI không trả về nội dung.".to_string()
                            } else {
                                clean
                            }
                        }
                        Err(e) => format!("Lỗi kết nối DeepSeek/GearAI: {e:?}"),
                    };
                    if let Ok(mut g) = msgs.lock() {
                        g.push(("GearAI".to_string(), final_text));
                    }
                }
            }
            in_flight.store(false, Ordering::Relaxed);
        });
    }
}
