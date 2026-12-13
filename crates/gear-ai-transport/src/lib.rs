//! # GearAI Neutral Transport Infrastructure (`gear-ai-transport`)
//!
//! Strictly neutral technical infrastructure shared by isolated AI engines (`gear-ai-writer`,
//! `gear-ai-spreadsheet`, `gear-ai-router`, and `gear-ai-ui`):
//!
//! - [`deepseek_client`]: HTTPS/TLS 1.3 WinHTTP SSE client, Windows Credential Manager vault,
//!   in-memory JWT session state, device token binding, and structured command validation.
//! - [`protocol`]: Neutral wire-protocol DTOs (`TransportToolCall`, `WireMessage`,
//!   `TransportTurnRequest`, `TransportTurnResponse`, `TransportProvider`), cancellation token,
//!   JSON Schema validator, and DSML/JSON wire sanitizer.
//! - [`clock`]: Real OS local clock, timezone, locale, and injectable test clock.
//!
//! **Strict Isolation Guarantee:** This crate contains **ZERO** System Prompts, **ZERO**
//! Conversation Memory, **ZERO** Document Context, **ZERO** Task Planners, **ZERO** Execution
//! Policies, **ZERO** Tool Registries, and **ZERO** Writer or Spreadsheet business logic.

pub mod clock;
pub mod command_contract;
pub mod deepseek_client;
pub mod protocol;
pub mod security;

pub use clock::{
    FixedClock, RuntimeClock, RuntimeClockSnapshot, SystemClock, civil_from_days, days_from_civil,
    days_in_month, fmt_iso, fmt_vi_slash, format_vi_admin_date, is_leap_year, weekday_from_days,
    with_clock_override,
};
pub use command_contract::{
    AiRequestEnvelope, AuthorizationDecision, DocumentTransactionReceipt, ExecutionLocality,
    ParsedToolCall, StreamingToolAccumulator, ValidatedCommand, VerifiedToolResult,
    evaluate_authorization,
};
pub use security::{
    ExternalPayloadPolicy, UntrustedDocumentExcerpt, detect_prompt_injection_patterns,
    redact_secrets_before_external_call,
};
pub use protocol::{
    CancellationToken, ToolAccess, ToolExecutionOutput, ToolSchemaSpec, TransportProvider,
    TransportToolCall, TransportTurnRequest, TransportTurnResponse, WireMessage,
    detect_unexecuted_protocol_json, fold_vietnamese_ascii, parse_protocol_tool_calls,
    sanitize_wire_response, strip_protocol_blocks, validate_json_args_against_schema,
};
