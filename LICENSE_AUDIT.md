# GEAROFFICE – LICENSE AUDIT (`LICENSE_AUDIT.md`)

**Date:** 2026-12-09  
**Audit Scope:** All 681 deduplicated Rust crates linked into `GearOffice.exe` (`x86_64-pc-windows-msvc`), all 9 `forks/` submodules, all 7 Node.js server dependencies (`server/package.json`), and all bundled fonts/icons/audio assets.

> **Disclaimer:** This is a technical engineering and SBOM license audit — **not formal legal advice**. Before changing GearOffice's distribution license to a proprietary or custom license, independent qualified IP counsel must review clean-room provenance evidence and all remaining third-party obligations.

---

## 1. Current Effective License Obligations (Mandatory Today)

Because `GearOffice.exe` still statically links **22 `AGPL-3.0-only` crates** derived from `ibisOffice v0.8.10` *(down from **27** after Phase A removed `ibis-office-updater`, `ibis-jtd`, `ibis-xdw`, `ibis-xdw-read`, and `ibis-ofd` from the default Windows Release build)*:

1. **Copyleft Obligation (`AGPL-3.0-only`):** Distributing `GearOffice.exe` (or providing modified `ibisOffice` functionality over a network) requires providing complete corresponding source code under `AGPL-3.0-only`, **unless** either:
   - (a) A paid **Commercial License** is obtained from **ibis inc.** (`COMMERCIAL-LICENSE.md`), **OR**
   - (b) All remaining 22 `AGPL-3.0-only` crates are completely replaced with clean-room independent implementations (see `MIGRATION_DEPENDENCY_GRAPH.md` & `MIGRATION_PROGRESS.md`).
2. **Additional Attribution Term (`NOTICE` — AGPL-3.0 §7(b)):**
   - Must display `"Powered by ibisOffice"` with a clickable link to `https://github.com/ibisjp/ibis-office` in the About dialog (`crates/ibis-office-shell/src/about.rs` — **VERIFIED COMPLIANT** today!).
   - Must preserve `LICENSE`, `NOTICE`, and upstream `Copyright (c) ibis inc.` headers on all upstream and derivative files (**VERIFIED COMPLIANT** — none deleted!).
3. **Trademark Compliance (`docs/TRADEMARK.md`):**
   - GearOffice uses its own trademark, brand identity, and logo (`GearOffice`), NOT the `ibisOffice` name/logo as its primary product identity.

---

## 2. License Distribution Across All 681 Linked Rust Crates (`GearOffice.exe` Win x64)

| License Family | Crate Count | Commercial/Proprietary Compatible? | Notes |
|---|---:|:---:|---|
| **MIT / Apache-2.0 Dual** (`MIT OR Apache-2.0`, `Apache-2.0 OR MIT`, `MIT/Apache-2.0`, etc.) | **439** | Yes | Permissive |
| **MIT** | **99** | Yes | Permissive (retain copyright notice) |
| **Apache-2.0** (incl. 4 `forks/gpui-*` + `cfg_block v0.1.1` verified via `LICENSE` file) | **34** | Yes | Permissive (retain NOTICE/license) |
| **AGPL-3.0-only** (`27` workspace `ibis-*` + `j2k-rs` crates) | **27** | **NO (Strong Copyleft)** | **Primary blocker to proprietary licensing** |
| **Unicode-3.0** (incl. `(MIT OR Apache-2.0) AND Unicode-3.0`) | **25** | Yes | Permissive Unicode data license |
| **BSD-2-Clause / BSD-3-Clause / 0BSD / ISC** (incl. dual-licensed) | **30** | Yes | Permissive |
| **Zlib / MIT / Apache-2.0** | **13** | Yes | Permissive |
| **CC0-1.0 / Unlicense** (incl. dual-licensed) | **17** | Yes | Public domain / permissive |
| **Apache-2.0 OR BSL-1.0 / LLVM-exception / bzip2-1.0.6** | **3** | Yes | Permissive |
| **MPL-2.0** (`option-ext v0.2.0`) | **1** | Yes (File-level copyleft) | Weak file-level copyleft via `dirs-sys`/`directories`; compatible with proprietary apps if `option-ext` itself is unmodified (or changes to it are shared) |
| **GPL / LGPL (Third-Party)** | **0** | — | **ZERO third-party GPL/LGPL crates** |
| **UNKNOWN** | **0** | — | `cfg_block v0.1.1` manually verified as `Apache-2.0` from its `LICENSE` file |

*(Note: Individual dual-license strings like `MIT OR Apache-2.0 OR Zlib` appear in the exact granular counts inside `SBOM.json` and `DEPENDENCY_INVENTORY.md`; total unique linked Cargo crates = **681**.)*

---

## 3. Standalone AI Proxy Server (`server/`) License Status

- **Server code (`server/src/*`):** **100% `INDEPENDENT`** (zero `ibisOffice` code, zero AGPL dependency).
- **7 npm dependencies (`server/package.json`):** `MIT` (5), `Apache-2.0` (1: `@google/genai`), `BSD-2-Clause` (1: `dotenv`) — **100% permissively licensed**.

---

## 4. Bundled Asset & Font License Status

- **Fonts:** `Carlito` (`OFL-1.1`) and `IBM Plex Sans` (`OFL-1.1`) — commercially redistributable under SIL Open Font License 1.1 (retain `OFL.txt` notice; cannot sell fonts standalone).
- **Icons:** Material icons (`Apache-2.0`), GearOffice custom SVGs/PNGs (`GearOffice.svg`, `GearOffice.png`, `GearOffice_48.png`), Windows app icon (`GearOffice.ico`), and 3 independent file-association icons (`gear_document.ico`, `gear_spreadsheet.ico`, `gear_presentation.ico`) are active in `GearOffice.exe` (**ZERO upstream icons embedded in Release**).
- **Audio:** `sounds/kenney/*.ogg` (`CC0-1.0`), `sounds/opengameart/*.ogg` (`CC0-1.0` / `THIRD_PARTY`), and 5 independently synthesized procedural DSP sounds (`arrow`, `breeze`, `cash-register`, `drum-roll`, `wind`) in `transition_sounds.rs` (**ZERO upstream `sounds/ibis/*.ogg` bytes embedded in Release**).

---

## 5. Conditions Still Required to Adopt an Independent / Proprietary License

To distribute `GearOffice.exe` under GearOffice's own license (without AGPL-3.0 obligations):
1. **Replace or commercially license all 27 `AGPL-3.0-only` workspace crates** (listed in `SOURCE_PROVENANCE.md` & `INDEPENDENCE_ROADMAP.md`) using documented clean-room specifications based on public standards (ECMA-376, ISO/IEC 29500, ISO 32000, OpenType, Unicode).
2. **Replace all 5 `crates/ibis-formats/sounds/ibis/*.ogg` files** and remaining upstream icon assets (`icons/doc/*`, `ibisOffice*.ico`, `logo/png/*`).
3. **Decouple `forks/gpui-*` from `github.com/ibisjp/*`:** Keep the permissive `Apache-2.0` Zed GPUI / `gpui-component` upstream bases, retain `Apache-2.0` attribution notices (`NOTICE` / `LICENSE-APACHE`), and maintain GearOffice's own Apache-2.0 fork repository.
4. **Ship `THIRD_PARTY_NOTICES.md`** (covering MIT, Apache-2.0, BSD, Unicode-3.0, OFL-1.1, and MPL-2.0 `option-ext`) alongside the Windows installer / ZIP distribution.
5. **Obtain formal IP legal sign-off** verifying clean-room documentation before removing `AGPL-3.0-only` or `NOTICE` §7(b).
