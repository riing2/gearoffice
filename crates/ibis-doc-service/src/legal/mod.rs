// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! Re-exports independent Vietnam Legal KB, Workspace, and Templates from `gear-ai`,
//! plus the document-model-bound formatting rule checker (`rules`).

pub use gear_ai::legal::{kb, templates, workspace};
pub mod rules;
