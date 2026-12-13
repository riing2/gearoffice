# GEAROFFICE – THIRD-PARTY NOTICES (`THIRD_PARTY_NOTICES.md`)

GearOffice incorporates open-source software, fonts, icons, audio assets, and public specification data from third-party contributors. All copyrights remain with their respective owners and each component is governed by its own license.

---

## 1. Upstream Derivative Attribution (Active While `ibis-*` Crates Are Linked)

- **ibisOffice** (`https://github.com/ibisjp/ibis-office`)
  - Copyright (c) ibis inc.
  - License: `AGPL-3.0-only` (`LICENSE`) with Additional Terms under AGPL-3.0 section 7(b) (`NOTICE`): *"Powered by ibisOffice"*.
  - Full license text: see [`LICENSE`](LICENSE) and [`NOTICE`](NOTICE).

---

## 2. GPUI UI & Rendering Framework (`forks/`, `Apache-2.0`)

- **GPUI (`gpui-pre`, `gpui-pre-windows`, `gpui-pre-macos`, `gpui-pre-apple`, `gpui-pre-linux`, `gpui-pre-web`, `gpui-pre-wgpu`, `gpui-base`)**
  - Originally developed by Zed Industries, Inc., with modifications by ibis inc. and GearOffice Contributors.
  - License: `Apache-2.0` (`forks/*/LICENSE-APACHE`).
- **gpui-component (`forks/gpui-component`)**
  - Originally developed by Longbridge, with modifications by ibis inc. and GearOffice Contributors.
  - License: `Apache-2.0` (`forks/gpui-component/LICENSE-APACHE`).

---

## 3. Notable Third-Party Rust Crates (`649` crates — full list in `SBOM.json` & `DEPENDENCY_INVENTORY.md`)

- **Weak Copyleft (File-Level `MPL-2.0`):**
  - `option-ext v0.2.0` — Mozilla Public License 2.0 (`https://github.com/soc/option-ext`). Included unmodified.
- **Manually Verified `LICENSE` File:**
  - `cfg_block v0.1.1` — Copyright 2022 Trevor Gross, `Apache-2.0`.
- **Core Rendering, Font, Compression, XML, PDF & Image Crates (Permissive: MIT / Apache-2.0 / BSD / Zlib / Unicode-3.0 / CC0-1.0):**
  - `harfrust`, `rustybuzz`, `skrifa`, `ttf-parser`, `subsetter`, `swash` (Font shaping, OpenType parsing & subsetting)
  - `hayro-interpret`, `hayro-syntax`, `krilla` (PDF interpretation & vector PDF export)
  - `kurbo`, `lyon_tessellation`, `tiny-skia`, `resvg`, `usvg` (2D vector geometry & SVG rendering)
  - `flate2`, `miniz_oxide`, `zlib-rs`, `image`, `zune-jpeg`, `jxl-oxide` (Compression & image decoding)
  - `windows`, `windows-core`, `windows-sys` (Microsoft Windows Win32 / DirectX / DirectWrite / WinHTTP bindings)
  - `serde`, `serde_json`, `roxmltree`, `regex`, `rayon`, `parking_lot`, `notify`, `icu_*`, `unicode-*`, `chrono`

---

## 4. Bundled Fonts, Icons, Audio & Standard Data

- **Carlito Fonts** (`crates/ibis-office-render/fonts/carlito/Carlito-*.ttf`) — SIL Open Font License 1.1 (`OFL-1.1`), Google Crosextra.
- **IBM Plex Sans** (`crates/ibis-office-app/fonts/IBMPlexSans-Regular.ttf`) — SIL Open Font License 1.1 (`OFL-1.1`), IBM Corp.
- **Material Symbols / Icons** (`crates/ibis-office-shell/icons/material/`) — `Apache-2.0`, Google.
- **Kenney Sound Effects** (`crates/ibis-formats/sounds/kenney/*.ogg`) — `CC0-1.0`, Kenney.nl.
- **OpenGameArt Sound Effects** (`crates/ibis-formats/sounds/opengameart/*.ogg`) — OpenGameArt contributors (see upstream `docs/THIRD-PARTY-NOTICES.md`).
- **ECMA-376 Preset Definitions** (`crates/ibis-formats/data/preset*.xml`) — Ecma International ECMA-376 / ISO/IEC 29500 standard data.
- **Adobe Symbol / Glyph Mapping** (`crates/ibis-formats/data/adobe-symbol.txt`) — Adobe Systems Inc.

---

## 5. Standalone AI Proxy Server Dependencies (`server/package.json`)

- `@google/genai` (`Apache-2.0`), `dotenv` (`BSD-2-Clause`), `express` (`MIT`), `express-rate-limit` (`MIT`), `helmet` (`MIT`), `jsonwebtoken` (`MIT`), `mysql2` (`MIT`).


---

## 6. Independent GearOffice Internal Crates & Audit Status (2026-12-13)

- **25 Independent `crates/gear-*` crates** (`gear-core`, `gear-model-primitives`, `gear-ooxml`, `gear-odf`, `gear-spreadsheet`, `gear-calc`, `gear-writer-model`, `gear-writer-formats`, `gear-typography`, `gear-layout`, `gear-render`, `gear-writer`, `gear-presentation-model`, `gear-presentation-formats`, `gear-pdf`, `gear-pdf-ui`, `gear-formats`, `gear-shell`, `gear-boost`, `gear-ai`, `gear-ai-transport`, `gear-ai-writer`, `gear-ai-spreadsheet`, `gear-ai-router`, `gear-ai-ui`): zero `ibis-*` dependencies (`SOURCE_ONLY`, `NOT VERIFIED`).
- **Active Legal Notice:** Because `GearOffice.exe` (`crates/ibis-office-app`) still links upstream/derivative `ibis-*` crates, Section 1 (`AGPL-3.0-only` + `NOTICE` *"Powered by ibisOffice"*) remains in full force. See `GEAROFFICE_FINAL_INDEPENDENCE_AUDIT.md`.
