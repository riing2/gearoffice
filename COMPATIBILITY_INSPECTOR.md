# GearOffice Compatibility Inspector & Save Guard

## Architecture
- **Engine**: `crates/ibis-formats/src/compat_inspector.rs` (`CompatibilityInspector`, `SaveGuardEngine`, `audit_package_roundtrip`).
- **Shell UI**: `crates/ibis-office-shell/src/compat_inspector_ui.rs` (`SlideEditor::inspect_document_compatibility`, `assess_current_save_guard`, `compatibility_inspector_panel`).
- **100% Local & Lazy**: Zero DeepSeek API calls, zero network access, zero startup overhead (runs strictly on demand or pre-save).

## Save Guard Verdicts
| Verdict | Behavior |
|---|---|
| `SAFE` | Normal silent save; no dialog interruption |
| `PRESERVATION REQUIRED` | Saves safely while preserving non-editable OPC parts verbatim |
| `WARNING` | Saves with non-intrusive status notice explaining exact risk (macro downgrade, signature invalidation, worksheet delete/rename dependency impact, stale `_xlfn.*` cached values) |
| `CRITICAL` | Blocks overwriting original file; preserves original on disk and surfaces exact OPC validation failure |

## Missing Font Policy
- `CompatibilityInspector::inspect` compares font families referenced in Word runs, text boxes, and Excel styles against OS-installed font families.
- Missing fonts are reported with `SupportLevel::PartiallySupported` and render via fallback only — original font metadata in the document is **never** overwritten.
