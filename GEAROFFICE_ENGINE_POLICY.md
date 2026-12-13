# GEAROFFICE – PERMANENT ENGINE MIGRATION POLICY

- **Repository:** https://github.com/riing2/gearoffice
- **Status:** Active Permanent Policy (applies to all future milestones)
- **Current Execution Mode:** `SOURCE_ONLY` (until explicitly switched to verification mode by the project owner)

---

## 1. Product Identity

- GearOffice is a unified All-in-One Office Suite integrating **Writer**, **Spreadsheet**, **Presentation**, and **PDF**.
- Maintain **one `GearOffice.exe`**, **one installer**, **Rust + GPUI**, the existing UI / Liquid Glass design system, and **GearAI** powered by DeepSeek.
- NEVER split modules into standalone applications or separate executables.

## 2. Engineering Priorities

Mandatory priority order:

1. **Data integrity.**
2. **Microsoft Office compatibility.**
3. **Functional correctness.**
4. **Visual fidelity.**
5. **Performance.**
6. **Memory efficiency.**
7. **Independent source implementation.**

The long-term target is 100% Microsoft Office compatibility within supported scope, but NEVER claim 100% compatibility without verified test evidence.

## 3. Independent Implementation & License Compliance

- NEVER rename `ibis-*` crates to claim independence.
- NEVER copy or paraphrase legacy source code and label it as an independent implementation.
- Build from public technical specifications (ECMA-376, ISO/IEC 29500, ISO 32000, ODF, Unicode, OpenType), independent architecture, and license-compatible third-party libraries.
- NEVER remove or alter `LICENSE`, `NOTICE`, copyright headers, or required attribution.
- NEVER relicense the project unilaterally.
- Always distinguish clearly between:
  - Dependency independence.
  - Source provenance.
  - Functional migration.
  - Legal obligations.

## 4. Document Integrity

- Every native document MUST have **one authoritative editable model** (single source of truth).
- Every edit MUST go through a **validated command and transaction**.
- Every save MUST follow:
  `source identity -> immutable changeset -> staging package -> validation BEFORE replacement -> atomic replacement -> revision-aware acknowledgement`.
- NEVER overwrite the original file when validation fails.
- NEVER fabricate fake data to replace unsupported content.
- NEVER lose unknown parts, macro payloads (`vbaProject.bin`), or unloaded/unprojected data.

## 5. Performance

- Mandatory architectural principles: lazy initialization, progressive opening, bounded memory, virtualized rendering, incremental computation, and stale-task cancellation.
- NEVER block the GPUI UI thread with package parsing, disk I/O, or full-document computation.
- NEVER run both legacy and native engines unconditionally on the same document open path.
- NEVER substitute headless benchmark numbers for real GUI runtime verification.

## 6. Current Execution Mode (`SOURCE_ONLY`)

- **DO NOT** run `cargo build`, `cargo check`, `cargo test`, benchmarks, compilation, EXE packaging, or installer builds while in `SOURCE_ONLY` mode.
- Test source code and reference harnesses may be authored, but MUST NOT be executed.
- Switch to verification mode ONLY when explicitly authorized by the project owner.
- NEVER enable an unverified native backend by default for production documents.

## 7. Milestone Workflow

### Before Each Milestone
- Inspect `HEAD` and actual workspace source code.
- Read prior migration and audit reports.
- Reuse existing independent implementations.
- Identify actual production consumers and remaining blockers.
- NEVER reset the repository or overwrite uncommitted user changes.

### After Each Milestone
- Update source code cleanly.
- Update:
  - `MIGRATION_PROGRESS.md`
  - `MICROSOFT_OFFICE_COMPATIBILITY_MATRIX.md`
  - `SOURCE_PROVENANCE.md`
  - `KNOWN_ISSUES.md`
- Explicitly classify status as **implemented**, **partial**, **unsupported**, or **not verified**.
- Report exact modified files, functions, and production call paths.
- NEVER create placeholder modules to report a milestone complete.
- NEVER automatically jump to another milestone outside the active request.
- NEVER commit personal user data, agency/government documents, API keys, or credentials.
