# GearOffice Lossless Document Engine

## Pipeline
```
Original OPC Package (ibis-ooxml::Package)
  -> Lazy Read & Baseline Model + SourceMap (element paths per part)
  -> Undoable Model Edits (ibis-doc-model::Command)
  -> Dependency-aware Compatibility Save Guard (SaveGuardEngine::assess)
  -> Targeted Tree Serialization (unchanged parts copied as raw compressed ZIP bytes)
  -> Pre-save Structural OPC Validation (Package::validate: ZIP, Content_Types, XML well-formedness, .rels targets, macro consistency)
  -> Atomic Crash-Safe Save (sibling temp + sync_all + ReplaceFileW / atomic rename)
```

## Key Data-Integrity Guarantees
1. **Untouched Save**: Opening and saving without edits preserves the original file byte-for-byte.
2. **Macro-Enabled Preservation Fixed**: `.docm`, `.dotm`, `.xlsm`, `.xltm`, `.pptm`, `.potm`, `.ppsm` now preserve `vbaProject.bin`, `vbaProjectSignature.bin`, and relationships verbatim on normal Save (`Ctrl+S`) without auto-converting `.docm` to `.docx`. Macros are only stripped when the user explicitly Saves As a macro-free extension (`.docx`, `.dotx`, `.xlsx`, `.xltx`, `.pptx`, `.potx`, `.ppsx`), accompanied by a `SaveGuardVerdict::Warning` notice.
3. **Unknown & Future Extension Preservation**: `customXml/*`, `*/embeddings/*`, untouched `*/media/*`, `mc:AlternateContent`, `mc:Ignorable`, `extLst`, unknown top-level parts, and unsupported `_xlfn.*` formulas (including their valid cached `<v>` values) survive edits verbatim with SHA-256 verification via `audit_package_roundtrip`.
4. **Never Overwrite on Validation Failure**: If `Package::validate()` or `SaveGuardEngine` reports `Critical`, saving aborts before touching the destination file.
