// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! Thin shell facade re-exporting GearOffice's neutral AI transport layer (`gear-ai-transport`).
//!
//! All HTTP/WinHTTP TLS 1.3 SSE streaming, Windows Credential Manager vault storage,
//! device token binding, JWT RAM sessions, and structured command validation live in the
//! strictly neutral `gear-ai-transport` crate (zero Writer or Spreadsheet business logic).

pub use gear_ai_transport::deepseek_client::{
    AuthState, CREDENTIAL_SERVICE_NAME, ChatHistoryMessage, DEFAULT_PROXY_BASE_URL,
    GeminiChatPayload, MAX_COMMAND_TEXT_CHARS, MAX_PAYLOAD_BYTES, PROXY_URL_SETTING_KEY,
    ProxyError, StreamEvent, ValidatedAiCommand, VerifyKeyResponse, delete_access_key,
    global_auth, has_stored_access_key, load_access_key, prewarm_session_in_background,
    revoke_session, save_access_key, stream_gemini_chat, stream_gemini_chat_cancellable,
    validate_ai_command, verify_access_key,
};
