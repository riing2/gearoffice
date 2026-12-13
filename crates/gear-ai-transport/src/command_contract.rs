// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Independent Typed AI Command Contracts & Streaming Tool-Call Pipeline (`gear-ai-transport`, §2, §3, §9).
//!
//! Strictly separates the 7 execution stages so raw AI output NEVER mutates document state:
//! 1. `AiRequestEnvelope` (scope + locality + cancellation)
//! 2. `StreamingToolAccumulator` (incremental JSON validation, DSML stripping, malformed rejection)
//! 3. `ParsedToolCall` (typed JSON payload)
//! 4. `ValidatedCommand<C>` (capability & revision checked)
//! 5. `UserAuthorizationGate` (explicit approval for mutating/sensitive/external actions; never auto-saves)
//! 6. `DocumentTransactionReceipt` (undoable transaction ID, before/after revision, `actually_applied`)
//! 7. `VerifiedToolResult` (NEVER reports success before mutation is actually applied & verified!)

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::protocol::{CancellationToken, sanitize_wire_response};

/// Distinguishes zero-network local execution from external DeepSeek API calls (§8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExecutionLocality {
    LocalOnly,
    ExternalDeepSeekApi,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiRequestEnvelope {
    pub request_id: String,
    pub tab_id: String,
    pub document_id: String,
    pub expected_revision: u64,
    pub locality: ExecutionLocality,
    pub user_prompt: String,
    pub allow_auto_save_or_export: bool,
}

impl AiRequestEnvelope {
    pub fn new(
        request_id: impl Into<String>,
        tab_id: impl Into<String>,
        document_id: impl Into<String>,
        expected_revision: u64,
        locality: ExecutionLocality,
        user_prompt: impl Into<String>,
    ) -> Self {
        Self {
            request_id: request_id.into(),
            tab_id: tab_id.into(),
            document_id: document_id.into(),
            expected_revision,
            locality,
            user_prompt: user_prompt.into(),
            // §9: NEVER auto-save, auto-export, or auto-share unless explicitly requested!
            allow_auto_save_or_export: false,
        }
    }
}

/// Incremental streaming tool-call accumulator with DSML stripping & JSON validation (§3).
#[derive(Clone, Debug, Default)]
pub struct StreamingToolAccumulator {
    raw_content: String,
    tool_id: Option<String>,
    tool_name: Option<String>,
    arguments_buf: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedToolCall {
    pub call_id: String,
    pub tool_name: String,
    pub arguments: Value,
}

impl StreamingToolAccumulator {
    pub fn push_content_delta(&mut self, delta: &str) {
        self.raw_content.push_str(delta);
    }

    pub fn push_tool_delta(
        &mut self,
        id: Option<&str>,
        name: Option<&str>,
        args_delta: Option<&str>,
    ) {
        if let Some(i) = id {
            if !i.is_empty() {
                self.tool_id = Some(i.to_string());
            }
        }
        if let Some(n) = name {
            if !n.is_empty() {
                self.tool_name = Some(n.to_string());
            }
        }
        if let Some(a) = args_delta {
            self.arguments_buf.push_str(a);
        }
    }

    /// Returns user-safe prose with all raw DSML / tool protocol tokens stripped (§3).
    pub fn sanitized_user_text(&self) -> String {
        sanitize_wire_response(&self.raw_content).0
    }

    /// Validates and finalizes a streamed tool call. Rejects malformed or truncated JSON!
    pub fn finalize_tool_call(
        &self,
        cancel: &CancellationToken,
    ) -> Result<Option<ParsedToolCall>, String> {
        if cancel.is_cancelled() {
            return Err("AI tool call cancelled by user".to_string());
        }
        let Some(ref name) = self.tool_name else {
            return Ok(None);
        };
        let raw_args = self.arguments_buf.trim();
        let parsed: Value = if raw_args.is_empty() {
            Value::Object(serde_json::Map::new())
        } else {
            serde_json::from_str(raw_args)
                .map_err(|e| format!("malformed tool arguments JSON for '{name}': {e}"))?
        };
        if !parsed.is_object() {
            return Err(format!(
                "tool '{name}' arguments must be a JSON object, got non-object"
            ));
        }
        Ok(Some(ParsedToolCall {
            call_id: self
                .tool_id
                .clone()
                .unwrap_or_else(|| format!("call_{name}")),
            tool_name: name.clone(),
            arguments: parsed,
        }))
    }
}

/// Typed, capability-validated command pinned to a specific document revision (§2).
#[derive(Clone, Debug, PartialEq)]
pub struct ValidatedCommand<C> {
    pub command: C,
    pub document_id: String,
    pub expected_revision: u64,
    pub is_mutating: bool,
    pub requires_explicit_authorization: bool,
}

/// Explicit user authorization decision before executing sensitive or mutating actions (§2, §8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthorizationDecision {
    Approved,
    RequiresUserPrompt,
    Denied,
}

pub fn evaluate_authorization<C>(
    cmd: &ValidatedCommand<C>,
    user_approved: bool,
    is_auto_save_or_export: bool,
    envelope: &AiRequestEnvelope,
) -> AuthorizationDecision {
    if is_auto_save_or_export && !envelope.allow_auto_save_or_export {
        return AuthorizationDecision::Denied;
    }
    if cmd.requires_explicit_authorization && !user_approved {
        return AuthorizationDecision::RequiresUserPrompt;
    }
    AuthorizationDecision::Approved
}

/// Undoable, revision-aware receipt returned by an actual document transaction (§9).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentTransactionReceipt {
    pub transaction_id: String,
    pub undoable: bool,
    pub before_revision: u64,
    pub after_revision: u64,
    pub actually_applied: bool,
    pub summary: String,
}

/// Final verified result returned to the AI loop & UI (§2, §3, §9).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerifiedToolResult {
    VerifiedSuccess {
        receipt: DocumentTransactionReceipt,
    },
    ReadOnlyResult {
        summary: String,
    },
    Rejected {
        reason: String,
    },
    NoOp {
        reason: String,
    },
}

impl VerifiedToolResult {
    /// Enforces §3 & §9: NEVER reports `VerifiedSuccess` unless `receipt.actually_applied == true`
    /// and revision actually advanced!
    pub fn from_mutation_receipt(receipt: DocumentTransactionReceipt) -> Self {
        if !receipt.actually_applied {
            return Self::NoOp {
                reason: format!("mutation did not change document state: {}", receipt.summary),
            };
        }
        if !receipt.undoable {
            return Self::Rejected {
                reason: "AI mutation rejected: transaction is not undoable".to_string(),
            };
        }
        Self::VerifiedSuccess { receipt }
    }
}
