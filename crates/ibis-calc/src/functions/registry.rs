// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! Extensible Formula Registry (`AGENTS.md` §10 / P4 Future-Proof Compatibility).
//!
//! Allows future Office functions, domain add-ins, or custom UDFs to register
//! dynamically at runtime without modifying or recompiling the core evaluator.
//! Built-in Excel functions always take precedence; when no extension functions
//! are registered, lookup incurs a single relaxed atomic load.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{OnceLock, RwLock};

use super::Func;

/// Metadata for a dynamically registered extension formula function.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionFunctionInfo {
    /// Canonical uppercase function name (without `_xlfn.` prefix).
    pub name: String,
    /// OOXML prefix written when serializing to `.xlsx` (e.g. `"_xlfn."` or `""`).
    pub prefix: String,
    pub min_args: u8,
    pub max_args: u8,
    pub volatile: bool,
}

struct RegisteredFunction {
    info: ExtensionFunctionInfo,
    func: Func,
}

static HAS_EXTENSIONS: AtomicBool = AtomicBool::new(false);
static REGISTRY: OnceLock<RwLock<HashMap<String, RegisteredFunction>>> = OnceLock::new();

fn store() -> &'static RwLock<HashMap<String, RegisteredFunction>> {
    REGISTRY.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Register a custom or future Excel extension function by uppercase name.
pub fn register(info: ExtensionFunctionInfo, func: Func) {
    let key = info.name.to_ascii_uppercase();
    let mut normalized = info;
    normalized.name = key.clone();
    let mut map = store().write().unwrap_or_else(|e| e.into_inner());
    map.insert(key, RegisteredFunction { info: normalized, func });
    HAS_EXTENSIONS.store(true, Ordering::Release);
}

/// Unregister an extension function by name (returns `true` if it was present).
pub fn unregister(name: &str) -> bool {
    if !HAS_EXTENSIONS.load(Ordering::Acquire) {
        return false;
    }
    let key = name.to_ascii_uppercase();
    let mut map = store().write().unwrap_or_else(|e| e.into_inner());
    let removed = map.remove(&key).is_some();
    if map.is_empty() {
        HAS_EXTENSIONS.store(false, Ordering::Release);
    }
    removed
}

/// Fast-path lookup for a registered extension function (uppercase `name`, no prefix).
#[inline]
pub fn lookup(name: &str) -> Option<Func> {
    if !HAS_EXTENSIONS.load(Ordering::Acquire) {
        return None;
    }
    let map = store().read().unwrap_or_else(|e| e.into_inner());
    map.get(name).map(|entry| entry.func)
}

/// Returns the OOXML serialization prefix (e.g. `"_xlfn."`) for a registered extension function.
#[inline]
pub fn extension_prefix(name: &str) -> Option<String> {
    if !HAS_EXTENSIONS.load(Ordering::Acquire) {
        return None;
    }
    let map = store().read().unwrap_or_else(|e| e.into_inner());
    map.get(name).map(|entry| entry.info.prefix.clone())
}

/// Returns `true` if `name` is a registered extension function marked volatile.
#[inline]
pub fn is_volatile(name: &str) -> bool {
    if !HAS_EXTENSIONS.load(Ordering::Acquire) {
        return false;
    }
    let map = store().read().unwrap_or_else(|e| e.into_inner());
    map.get(name).is_some_and(|entry| entry.info.volatile)
}

/// Lists all currently registered extension functions sorted by name.
pub fn list() -> Vec<ExtensionFunctionInfo> {
    if !HAS_EXTENSIONS.load(Ordering::Acquire) {
        return Vec::new();
    }
    let map = store().read().unwrap_or_else(|e| e.into_inner());
    let mut out: Vec<ExtensionFunctionInfo> = map.values().map(|e| e.info.clone()).collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}
