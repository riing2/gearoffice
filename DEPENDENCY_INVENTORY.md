# GEAROFFICE – DEPENDENCY INVENTORY (`DEPENDENCY_INVENTORY.md`)

**Generated From:** `cargo +1.95.0 tree -p ibis-office-app --target x86_64-pc-windows-msvc --locked --offline` + `server/package.json`  
**Date:** 2026-12-09  
**Total Components in `SBOM.json`:** **688** (`681` deduplicated Rust crates linked into `GearOffice.exe` Windows x64 + `7` Node.js AI proxy dependencies)

## 1. Summary by Provenance (`GearOffice.exe` Windows x64)

| Provenance | Crate Count | Effective License |
|---|---:|---|
| `INDEPENDENT` (GearOffice clean-room) | **1** (`gear-core`) | `Apache-2.0 OR MIT` |
| `THIRD_PARTY` (`crates.io`) | **649** | Permissive (`MIT`, `Apache-2.0`, `BSD`, `Unicode-3.0`, `Zlib`, `CC0`, `ISC`, `0BSD`, `bzip2-1.0.6`) + 1 file-level `MPL-2.0` (`option-ext`) |
| `THIRD_PARTY_FORK` (`forks/gpui-*` on Windows) | **4** (`gpui-base`, `gpui-component`, `gpui-pre`, `gpui-pre-windows`) | `Apache-2.0` |
| `DERIVATIVE` (`crates/ibis-*` modified for GearOffice) | **15** | `AGPL-3.0-only` + `NOTICE` §7(b) |
| `UPSTREAM` (`crates/ibis-*` + `j2k-rs` unmodified) | **12** | `AGPL-3.0-only` + `NOTICE` §7(b) |

## 2. Unused Direct Dependencies Removed in Phase 1 (`crates/ibis-office-app/Cargo.toml`)

Verified 0 references across `crates/ibis-office-app/{src,tests,windows,build.rs}` and removed cleanly:
- Upstream `ibis-*` direct links removed from app manifest: `ibis-emf`, `ibis-eot`, `ibis-office-updater`
- Unused third-party direct links removed from app manifest: `unicode-vo`, `unicode-width`, `lyon_tessellation`, `harfrust`, `zune-jpeg`, `zune-core`, `usvg`

## 3. Workspace & Local Fork Crates Linked into `GearOffice.exe` (Windows x64)

| Crate | Version | Provenance | License | Local Path |
|---|---|---|---|---|
| `ibis-calc` | 0.8.0 | **DERIVATIVE** | AGPL-3.0-only | crates\ibis-calc |
| `ibis-doc-model` | 0.8.0 | **DERIVATIVE** | AGPL-3.0-only | crates\ibis-doc-model |
| `ibis-doc-service` | 0.8.0 | **DERIVATIVE** | AGPL-3.0-only | crates\ibis-doc-service |
| `ibis-formats` | 0.8.0 | **DERIVATIVE** | AGPL-3.0-only | crates\ibis-formats |
| `ibis-office-app` | 0.8.0 | **DERIVATIVE** | AGPL-3.0-only | crates\ibis-office-app |
| `ibis-office-base` | 0.8.0 | **DERIVATIVE** | AGPL-3.0-only | crates\ibis-office-base |
| `ibis-office-docx` | 0.8.0 | **DERIVATIVE** | AGPL-3.0-only | crates\ibis-office-docx |
| `ibis-office-pdf` | 0.8.0 | **DERIVATIVE** | AGPL-3.0-only | crates\ibis-office-pdf |
| `ibis-office-pptx` | 0.8.0 | **DERIVATIVE** | AGPL-3.0-only | crates\ibis-office-pptx |
| `ibis-office-render` | 0.8.0 | **DERIVATIVE** | AGPL-3.0-only | crates\ibis-office-render |
| `ibis-office-shell` | 0.8.0 | **DERIVATIVE** | AGPL-3.0-only | crates\ibis-office-shell |
| `ibis-office-updater` | 0.8.0 | **DERIVATIVE** | AGPL-3.0-only | crates\ibis-office-updater |
| `ibis-office-xlsx` | 0.8.0 | **DERIVATIVE** | AGPL-3.0-only | crates\ibis-office-xlsx |
| `ibis-ooxml` | 0.8.0 | **DERIVATIVE** | AGPL-3.0-only | crates\ibis-ooxml |
| `ibis-pdf` | 0.8.0 | **DERIVATIVE** | AGPL-3.0-only | crates\ibis-pdf |
| `gear-core` | 0.8.0 | **INDEPENDENT** | Apache-2.0 OR MIT | crates\gear-core |
| `gpui-base` | 0.6.6 | **THIRD_PARTY_FORK** | Apache-2.0 | forks\gpui-base |
| `gpui-component` | 0.6.6 | **THIRD_PARTY_FORK** | Apache-2.0 | forks\gpui-component |
| `gpui-pre` | 0.3.6 | **THIRD_PARTY_FORK** | Apache-2.0 | forks\gpui-pre |
| `gpui-pre-windows` | 0.3.6 | **THIRD_PARTY_FORK** | Apache-2.0 | forks\gpui-pre-windows |
| `ibis-emf` | 0.8.0 | **UPSTREAM** | AGPL-3.0-only | crates\ibis-emf |
| `ibis-eot` | 0.8.0 | **UPSTREAM** | AGPL-3.0-only | crates\ibis-eot |
| `ibis-jtd` | 0.8.0 | **UPSTREAM** | AGPL-3.0-only | crates\ibis-jtd |
| `ibis-mcp` | 0.8.0 | **UPSTREAM** | AGPL-3.0-only | crates\ibis-mcp |
| `ibis-m-lang` | 0.8.0 | **UPSTREAM** | AGPL-3.0-only | crates\ibis-m-lang |
| `ibis-odf` | 0.8.0 | **UPSTREAM** | AGPL-3.0-only | crates\ibis-odf |
| `ibis-ofd` | 0.8.0 | **UPSTREAM** | AGPL-3.0-only | crates\ibis-ofd |
| `ibis-office-macros` | 0.8.0 | **UPSTREAM** | AGPL-3.0-only | crates\ibis-office-macros |
| `ibis-xdw` | 0.8.0 | **UPSTREAM** | AGPL-3.0-only | crates\ibis-xdw |
| `ibis-xdw-read` | 0.8.0 | **UPSTREAM** | AGPL-3.0-only | crates\ibis-xdw-read |
| `ibis-xps` | 0.8.0 | **UPSTREAM** | AGPL-3.0-only | crates\ibis-xps |
| `j2k-rs` | 0.8.0 | **UPSTREAM** | AGPL-3.0-only | crates\j2k-rs |

## 4. Non-Windows / Tool Workspace Crates (Not Linked into `GearOffice.exe` Win x64)

- `crates/gpui-android` (`UPSTREAM`, `AGPL-3.0-only`)
- `crates/gpui-ios` (`UPSTREAM`, `AGPL-3.0-only`)
- `crates/ibis-appimage` (`UPSTREAM`, `AGPL-3.0-only`)
- `crates/ibis-imgdiff` (`UPSTREAM`, `AGPL-3.0-only`, dev/visual diff tool)
- `tools/ibis-bench`, `tools/ibis-font-subsetter` (`UPSTREAM`, dev/build tools)
- `forks/{gpui-pre-apple,gpui-pre-macos,gpui-pre-linux,gpui-pre-web,gpui-pre-wgpu}` (`THIRD_PARTY_FORK`, `Apache-2.0`)

## 5. Standalone Node.js AI Proxy Dependencies (`server/package.json` — Independent Server)

| Package | Version | License |
|---|---|---|
| `@google/genai` | `^1.0.0` | `Apache-2.0` |
| `dotenv` | `^16.4.7` | `BSD-2-Clause` |
| `express` | `^4.21.2` | `MIT` |
| `express-rate-limit` | `^7.5.0` | `MIT` |
| `helmet` | `^8.0.0` | `MIT` |
| `jsonwebtoken` | `^9.0.2` | `MIT` |
| `mysql2` | `^3.11.5` | `MIT` |

## 6. Complete Third-Party Rust Crates Linked into `GearOffice.exe` (`649` crates)

| Crate | Version | License |
|---|---|---|
| `accesskit` | 0.24.1 | MIT OR Apache-2.0 |
| `accesskit_consumer` | 0.38.0 | MIT OR Apache-2.0 |
| `accesskit_windows` | 0.34.0 | MIT OR Apache-2.0 |
| `adler2` | 2.0.1 | 0BSD OR MIT OR Apache-2.0 |
| `aead` | 0.5.2 | MIT OR Apache-2.0 |
| `aegis` | 0.9.22 | MIT |
| `aes` | 0.8.4 | MIT OR Apache-2.0 |
| `aes-gcm` | 0.10.3 | Apache-2.0 OR MIT |
| `ahash` | 0.8.12 | MIT OR Apache-2.0 |
| `aho-corasick` | 1.1.5 | Unlicense OR MIT |
| `aliasable` | 0.1.3 | MIT |
| `allocator-api2` | 0.4.0 | MIT OR Apache-2.0 |
| `alloc-no-stdlib` | 2.0.4 | BSD-3-Clause |
| `alloc-no-stdlib` | 3.0.0 | BSD-3-Clause |
| `alloc-stdlib` | 0.2.4 | BSD-3-Clause |
| `alloc-stdlib` | 0.3.0 | BSD-3-Clause |
| `annotate-snippets` | 0.12.16 | MIT OR Apache-2.0 |
| `anstyle` | 1.0.14 | MIT OR Apache-2.0 |
| `anyhow` | 1.0.104 | MIT OR Apache-2.0 |
| `apache-avro` | 0.22.0 | Apache-2.0 |
| `arc-swap` | 1.9.2 | MIT OR Apache-2.0 |
| `aristo` | 0.4.1 | MIT |
| `aristo-macros` | 0.4.1 | MIT |
| `arraydeque` | 0.5.1 | MIT/Apache-2.0 |
| `arrayref` | 0.3.9 | BSD-2-Clause |
| `arrayvec` | 0.7.8 | MIT OR Apache-2.0 |
| `arrow-array` | 60.2.0 | Apache-2.0 AND MIT |
| `arrow-buffer` | 60.2.0 | Apache-2.0 |
| `arrow-cmp` | 60.2.0 | Apache-2.0 |
| `arrow-data` | 60.2.0 | Apache-2.0 |
| `arrow-ipc` | 60.2.0 | Apache-2.0 |
| `arrow-schema` | 60.2.0 | Apache-2.0 |
| `arrow-select` | 60.2.0 | Apache-2.0 |
| `ascii` | 1.1.0 | Apache-2.0 OR MIT |
| `async-channel` | 2.5.0 | Apache-2.0 OR MIT |
| `async-compression` | 0.4.48 | MIT OR Apache-2.0 |
| `async-executor` | 1.14.0 | Apache-2.0 OR MIT |
| `async-fs` | 2.2.0 | Apache-2.0 OR MIT |
| `async-io` | 2.6.0 | Apache-2.0 OR MIT |
| `async-lock` | 3.4.2 | Apache-2.0 OR MIT |
| `async-net` | 2.0.0 | Apache-2.0 OR MIT |
| `async-process` | 2.5.0 | Apache-2.0 OR MIT |
| `async-task` | 4.7.1 | Apache-2.0 OR MIT |
| `atomic` | 0.5.3 | Apache-2.0/MIT |
| `atomic-waker` | 1.1.2 | Apache-2.0 OR MIT |
| `autocfg` | 1.5.1 | Apache-2.0 OR MIT |
| `backtrace` | 0.3.76 | MIT OR Apache-2.0 |
| `base16ct` | 0.2.0 | Apache-2.0 OR MIT |
| `base62` | 2.2.6 | MIT |
| `base64` | 0.22.1 | MIT OR Apache-2.0 |
| `base64` | 0.23.1 | MIT OR Apache-2.0 |
| `bigdecimal` | 0.4.11 | MIT/Apache-2.0 |
| `bit_field` | 0.10.3 | Apache-2.0/MIT |
| `bitflags` | 1.3.2 | MIT/Apache-2.0 |
| `bitflags` | 2.13.2 | MIT OR Apache-2.0 |
| `bit-set` | 0.8.0 | Apache-2.0 OR MIT |
| `bit-vec` | 0.8.0 | Apache-2.0 OR MIT |
| `block-buffer` | 0.10.4 | MIT OR Apache-2.0 |
| `block-buffer` | 0.12.1 | MIT OR Apache-2.0 |
| `blocking` | 1.7.0 | Apache-2.0 OR MIT |
| `block-padding` | 0.3.3 | MIT OR Apache-2.0 |
| `bon` | 3.10.3 | MIT OR Apache-2.0 |
| `bon-macros` | 3.10.3 | MIT OR Apache-2.0 |
| `branches` | 0.4.6 | MIT |
| `brotli` | 8.0.4 | BSD-3-Clause AND MIT |
| `brotli` | 9.1.3 | BSD-3-Clause AND MIT |
| `brotli-decompressor` | 5.0.3 | BSD-3-Clause/MIT |
| `brotli-decompressor` | 6.3.2 | BSD-3-Clause/MIT |
| `bstr` | 1.13.1 | MIT OR Apache-2.0 |
| `bumpalo` | 3.20.3 | MIT OR Apache-2.0 |
| `bytemuck` | 1.25.2 | Zlib OR Apache-2.0 OR MIT |
| `bytemuck_derive` | 1.12.1 | Zlib OR Apache-2.0 OR MIT |
| `byteorder` | 1.5.0 | Unlicense OR MIT |
| `byteordered` | 0.6.0 | MIT OR Apache-2.0 |
| `byteorder-lite` | 0.1.0 | Unlicense OR MIT |
| `bytes` | 1.12.1 | MIT |
| `bzip2` | 0.6.1 | MIT OR Apache-2.0 |
| `cbc` | 0.1.2 | MIT OR Apache-2.0 |
| `cc` | 1.11.3 | MIT OR Apache-2.0 |
| `cfg_aliases` | 0.2.2 | MIT |
| `cfg_block` | 0.1.1 | Apache-2.0 (verified via LICENSE file) |
| `cfg-if` | 1.0.5 | MIT OR Apache-2.0 |
| `chacha20` | 0.10.2 | MIT OR Apache-2.0 |
| `chrono` | 0.4.45 | MIT OR Apache-2.0 |
| `chunked_transfer` | 1.5.0 | MIT OR Apache-2.0 |
| `cipher` | 0.4.4 | MIT OR Apache-2.0 |
| `color_quant` | 1.1.0 | MIT |
| `compression-codecs` | 0.4.43 | MIT OR Apache-2.0 |
| `compression-core` | 0.4.33 | MIT OR Apache-2.0 |
| `concurrent-queue` | 2.5.0 | Apache-2.0 OR MIT |
| `const-oid` | 0.10.2 | Apache-2.0 OR MIT |
| `const-oid` | 0.9.6 | Apache-2.0 OR MIT |
| `convert_case` | 0.10.0 | MIT |
| `convert_case` | 0.11.0 | MIT |
| `core_detect` | 1.0.0 | MIT/Apache-2.0 |
| `core_maths` | 0.1.1 | MIT |
| `cpufeatures` | 0.2.17 | MIT OR Apache-2.0 |
| `cpufeatures` | 0.3.1 | MIT OR Apache-2.0 |
| `crc32c` | 0.6.9 | MIT OR Apache-2.0 |
| `crc32fast` | 1.5.2 | MIT OR Apache-2.0 |
| `crossbeam-deque` | 0.8.8 | MIT OR Apache-2.0 |
| `crossbeam-epoch` | 0.9.21 | MIT OR Apache-2.0 |
| `crossbeam-queue` | 0.3.14 | MIT OR Apache-2.0 |
| `crossbeam-utils` | 0.8.23 | MIT OR Apache-2.0 |
| `crypto-bigint` | 0.5.5 | Apache-2.0 OR MIT |
| `crypto-common` | 0.1.7 | MIT OR Apache-2.0 |
| `crypto-common` | 0.2.2 | MIT OR Apache-2.0 |
| `ctor` | 1.0.13 | Apache-2.0 OR MIT |
| `ctr` | 0.9.2 | MIT OR Apache-2.0 |
| `darling` | 0.24.1 | MIT |
| `darling_core` | 0.24.1 | MIT |
| `darling_macro` | 0.24.1 | MIT |
| `data-url` | 0.3.2 | MIT OR Apache-2.0 |
| `delharc` | 0.8.0 | MIT OR Apache-2.0 |
| `der` | 0.7.10 | Apache-2.0 OR MIT |
| `derive_more` | 2.1.1 | MIT |
| `derive_more-impl` | 2.1.1 | MIT |
| `dicom-core` | 0.10.1 | MIT OR Apache-2.0 |
| `dicom-dictionary-std` | 0.10.1 | MIT OR Apache-2.0 |
| `dicom-encoding` | 0.10.1 | MIT OR Apache-2.0 |
| `dicom-object` | 0.10.1 | MIT OR Apache-2.0 |
| `dicom-parser` | 0.10.1 | MIT OR Apache-2.0 |
| `dicom-transfer-syntax-registry` | 0.10.1 | MIT OR Apache-2.0 |
| `digest` | 0.10.7 | MIT OR Apache-2.0 |
| `digest` | 0.11.3 | MIT OR Apache-2.0 |
| `dirs` | 6.0.0 | MIT OR Apache-2.0 |
| `dirs-sys` | 0.5.0 | MIT OR Apache-2.0 |
| `displaydoc` | 0.2.7 | MIT OR Apache-2.0 |
| `dunce` | 1.0.5 | CC0-1.0 OR MIT-0 OR Apache-2.0 |
| `dyn-clone` | 1.0.20 | MIT OR Apache-2.0 |
| `either` | 1.18.0 | MIT OR Apache-2.0 |
| `elliptic-curve` | 0.13.8 | Apache-2.0 OR MIT |
| `embed-resource` | 3.0.11 | MIT |
| `encoding` | 0.2.33 | MIT |
| `encoding_index_tests` | 0.1.4 | CC0-1.0 |
| `encoding_rs` | 0.8.41 | (Apache-2.0 OR MIT) AND BSD-3-Clause |
| `encoding_rs_io` | 0.1.8 | MIT OR Apache-2.0 |
| `encoding-index-japanese` | 1.20141219.5 | CC0-1.0 |
| `encoding-index-korean` | 1.20141219.5 | CC0-1.0 |
| `encoding-index-simpchinese` | 1.20141219.5 | CC0-1.0 |
| `encoding-index-singlebyte` | 1.20141219.5 | CC0-1.0 |
| `encoding-index-tradchinese` | 1.20141219.5 | CC0-1.0 |
| `enum-iterator` | 2.3.0 | 0BSD |
| `enum-iterator-derive` | 1.5.0 | 0BSD |
| `enumn` | 0.1.14 | MIT OR Apache-2.0 |
| `equivalent` | 1.0.2 | Apache-2.0 OR MIT |
| `erased-serde` | 0.4.10 | MIT OR Apache-2.0 |
| `errno` | 0.3.14 | MIT OR Apache-2.0 |
| `etagere` | 0.2.15 | MIT/Apache-2.0 |
| `euclid` | 0.22.14 | MIT OR Apache-2.0 |
| `event-listener` | 5.4.2 | Apache-2.0 OR MIT |
| `event-listener-strategy` | 0.5.4 | Apache-2.0 OR MIT |
| `exr` | 1.74.2 | BSD-3-Clause |
| `fallible-iterator` | 0.3.0 | MIT/Apache-2.0 |
| `fancy-regex` | 0.17.0 | MIT |
| `fastbloom` | 0.14.1 | MIT OR Apache-2.0 |
| `fastrand` | 2.5.0 | Apache-2.0 OR MIT |
| `fax` | 0.2.7 | MIT |
| `fdeflate` | 0.3.7 | MIT OR Apache-2.0 |
| `fearless_simd` | 0.4.1 | Apache-2.0 OR MIT |
| `fearless_simd` | 1.2.0 | Apache-2.0 OR MIT |
| `ff` | 0.13.1 | MIT/Apache-2.0 |
| `filetime` | 0.2.29 | MIT/Apache-2.0 |
| `find-msvc-tools` | 0.1.15 | MIT OR Apache-2.0 |
| `fixedbitset` | 0.5.7 | MIT OR Apache-2.0 |
| `flatbuffers` | 25.12.19 | Apache-2.0 |
| `flate2` | 1.1.10 | MIT OR Apache-2.0 |
| `float_next_after` | 1.0.0 | MIT |
| `float-cmp` | 0.9.0 | MIT |
| `fluent-uri` | 0.1.4 | MIT |
| `flume` | 0.12.0 | Apache-2.0/MIT |
| `fnv` | 1.0.7 | Apache-2.0 / MIT |
| `foldhash` | 0.2.0 | Zlib |
| `fontdb` | 0.23.0 | MIT |
| `font-types` | 0.11.3 | MIT OR Apache-2.0 |
| `form_urlencoded` | 1.2.2 | MIT OR Apache-2.0 |
| `futf` | 0.1.5 | MIT / Apache-2.0 |
| `futures` | 0.3.34 | MIT OR Apache-2.0 |
| `futures-channel` | 0.3.34 | MIT OR Apache-2.0 |
| `futures-concurrency` | 7.7.1 | MIT OR Apache-2.0 |
| `futures-core` | 0.3.34 | MIT OR Apache-2.0 |
| `futures-executor` | 0.3.34 | MIT OR Apache-2.0 |
| `futures-io` | 0.3.34 | MIT OR Apache-2.0 |
| `futures-lite` | 2.6.1 | Apache-2.0 OR MIT |
| `futures-macro` | 0.3.34 | MIT OR Apache-2.0 |
| `futures-sink` | 0.3.34 | MIT OR Apache-2.0 |
| `futures-task` | 0.3.34 | MIT OR Apache-2.0 |
| `futures-util` | 0.3.34 | MIT OR Apache-2.0 |
| `generic-array` | 0.14.7 | MIT |
| `getrandom` | 0.2.17 | MIT OR Apache-2.0 |
| `getrandom` | 0.3.4 | MIT OR Apache-2.0 |
| `getrandom` | 0.4.3 | MIT OR Apache-2.0 |
| `ghash` | 0.5.1 | Apache-2.0 OR MIT |
| `gif` | 0.13.3 | MIT OR Apache-2.0 |
| `gif` | 0.14.2 | MIT OR Apache-2.0 |
| `glob` | 0.3.4 | MIT OR Apache-2.0 |
| `globset` | 0.4.20 | Unlicense OR MIT |
| `globwalk` | 0.8.1 | MIT |
| `gpui-component-macros` | 0.6.6 | Apache-2.0 |
| `gpui-kit` | 0.6.6 | Apache-2.0 |
| `gpui-kit-assets` | 0.6.6 | Apache-2.0 |
| `gpui-pre-collections` | 0.3.6 | Apache-2.0 |
| `gpui-pre-derive-refineable` | 0.3.6 | Apache-2.0 |
| `gpui-pre-http-client` | 0.3.6 | Apache-2.0 |
| `gpui-pre-macros` | 0.3.6 | Apache-2.0 |
| `gpui-pre-perf` | 0.3.6 | Apache-2.0 |
| `gpui-pre-platform` | 0.3.6 | Apache-2.0 |
| `gpui-pre-refineable` | 0.3.6 | Apache-2.0 |
| `gpui-pre-scheduler` | 0.3.6 | Apache-2.0 |
| `gpui-pre-shared-string` | 0.3.6 | Apache-2.0 |
| `gpui-pre-sum-tree` | 0.3.6 | Apache-2.0 |
| `gpui-pre-util` | 0.3.6 | Apache-2.0 |
| `gpui-pre-util-macros` | 0.3.6 | Apache-2.0 |
| `gpui-pre-zlog` | 0.3.6 | Apache-2.0 |
| `gpui-pre-ztracing` | 0.3.6 | Apache-2.0 |
| `gpui-pre-ztracing-macro` | 0.3.6 | Apache-2.0 |
| `granit-parser` | 1.3.0 | MIT OR Apache-2.0 |
| `granit-parser` | 2.2.0 | MIT OR Apache-2.0 |
| `group` | 0.13.0 | MIT/Apache-2.0 |
| `half` | 2.7.1 | MIT OR Apache-2.0 |
| `harfrust` | 0.5.2 | MIT |
| `hash32` | 0.3.1 | MIT OR Apache-2.0 |
| `hashbrown` | 0.16.1 | MIT OR Apache-2.0 |
| `hashbrown` | 0.17.1 | MIT OR Apache-2.0 |
| `hayro-ccitt` | 0.3.0 | Apache-2.0 OR MIT |
| `hayro-ccitt` | 0.4.0 | Apache-2.0 OR MIT |
| `hayro-cmap` | 0.1.1 | Apache-2.0 OR MIT |
| `hayro-interpret` | 0.7.0 | Apache-2.0 OR MIT |
| `hayro-jbig2` | 0.3.1 | Apache-2.0 OR MIT |
| `hayro-jpeg2000` | 0.3.5 | Apache-2.0 OR MIT |
| `hayro-postscript` | 0.2.0 | Apache-2.0 OR MIT |
| `hayro-syntax` | 0.7.2 | Apache-2.0 OR MIT |
| `heapless` | 0.9.3 | MIT OR Apache-2.0 |
| `heck` | 0.4.1 | MIT OR Apache-2.0 |
| `heck` | 0.5.0 | MIT OR Apache-2.0 |
| `hex` | 0.4.3 | MIT OR Apache-2.0 |
| `hmac` | 0.12.1 | MIT OR Apache-2.0 |
| `html5ever` | 0.27.0 | MIT OR Apache-2.0 |
| `http` | 1.5.0 | MIT OR Apache-2.0 |
| `http-body` | 1.1.0 | MIT |
| `httpdate` | 1.0.3 | MIT OR Apache-2.0 |
| `hybrid-array` | 0.4.15 | MIT OR Apache-2.0 |
| `icu_collator` | 2.3.1 | Unicode-3.0 |
| `icu_collator_data` | 2.3.0 | Unicode-3.0 |
| `icu_collections` | 2.3.0 | Unicode-3.0 |
| `icu_locale` | 2.3.1 | Unicode-3.0 |
| `icu_locale_core` | 2.3.0 | Unicode-3.0 |
| `icu_locale_data` | 2.3.0 | Unicode-3.0 |
| `icu_locale_fallback` | 2.3.0 | Unicode-3.0 |
| `icu_locale_fallback_data` | 2.3.0 | Unicode-3.0 |
| `icu_normalizer` | 2.3.0 | Unicode-3.0 |
| `icu_normalizer_data` | 2.3.0 | Unicode-3.0 |
| `icu_properties` | 2.3.0 | Unicode-3.0 |
| `icu_properties_data` | 2.3.0 | Unicode-3.0 |
| `icu_provider` | 2.3.1 | Unicode-3.0 |
| `ident_case` | 1.0.1 | MIT/Apache-2.0 |
| `idna` | 1.1.0 | MIT OR Apache-2.0 |
| `idna_adapter` | 1.2.2 | Apache-2.0 OR MIT |
| `ignore` | 0.4.33 | Unlicense OR MIT |
| `image` | 0.25.10 | MIT OR Apache-2.0 |
| `imagesize` | 0.13.0 | MIT |
| `imagesize` | 0.14.0 | MIT |
| `image-webp` | 0.2.4 | MIT OR Apache-2.0 |
| `indexmap` | 2.14.2 | Apache-2.0 OR MIT |
| `inout` | 0.1.4 | MIT OR Apache-2.0 |
| `instant` | 0.1.13 | BSD-3-Clause |
| `intrusive-collections` | 0.9.7 | Apache-2.0/MIT |
| `inventory` | 0.3.24 | MIT OR Apache-2.0 |
| `itertools` | 0.11.0 | MIT OR Apache-2.0 |
| `itertools` | 0.13.0 | MIT OR Apache-2.0 |
| `itertools` | 0.14.0 | MIT OR Apache-2.0 |
| `itertools` | 0.15.0 | MIT OR Apache-2.0 |
| `itoa` | 1.0.18 | MIT OR Apache-2.0 |
| `jobserver` | 0.1.35 | MIT OR Apache-2.0 |
| `jxl-bitstream` | 1.1.0 | MIT OR Apache-2.0 |
| `jxl-coding` | 1.0.1 | MIT OR Apache-2.0 |
| `jxl-color` | 0.11.0 | MIT OR Apache-2.0 |
| `jxl-frame` | 0.13.3 | MIT OR Apache-2.0 |
| `jxl-grid` | 0.6.2 | MIT OR Apache-2.0 |
| `jxl-image` | 0.13.0 | MIT OR Apache-2.0 |
| `jxl-jbr` | 0.2.1 | MIT OR Apache-2.0 |
| `jxl-modular` | 0.11.3 | MIT OR Apache-2.0 |
| `jxl-oxide` | 0.12.6 | MIT OR Apache-2.0 |
| `jxl-oxide-common` | 1.0.0 | MIT OR Apache-2.0 |
| `jxl-render` | 0.12.4 | MIT OR Apache-2.0 |
| `jxl-threadpool` | 1.0.0 | MIT OR Apache-2.0 |
| `jxl-vardct` | 0.11.1 | MIT OR Apache-2.0 |
| `krilla` | 0.8.2 | MIT OR Apache-2.0 |
| `kurbo` | 0.11.3 | Apache-2.0 OR MIT |
| `kurbo` | 0.13.1 | Apache-2.0 OR MIT |
| `lazy_static` | 1.5.0 | MIT OR Apache-2.0 |
| `lebe` | 0.5.3 | BSD-3-Clause |
| `lewton` | 0.10.2 | MIT OR Apache-2.0 |
| `libbz2-rs-sys` | 0.2.5 | bzip2-1.0.6 |
| `libc` | 0.2.189 | MIT OR Apache-2.0 |
| `libloading` | 0.8.9 | ISC |
| `libm` | 0.2.16 | MIT |
| `libzstd-rs-sys` | 0.0.1-prerelease.2 | BSD-3-Clause |
| `link-section` | 0.19.3 | Apache-2.0 OR MIT |
| `linktime-proc-macro` | 0.2.3 | Apache-2.0 OR MIT |
| `litemap` | 0.8.3 | Unicode-3.0 |
| `lock_api` | 0.4.14 | MIT OR Apache-2.0 |
| `log` | 0.4.34 | MIT OR Apache-2.0 |
| `lsp-types` | 0.97.0 | MIT |
| `lyon` | 1.0.19 | MIT OR Apache-2.0 |
| `lyon_algorithms` | 1.0.21 | MIT OR Apache-2.0 |
| `lyon_geom` | 1.0.19 | MIT OR Apache-2.0 |
| `lyon_path` | 1.0.19 | MIT OR Apache-2.0 |
| `lyon_tessellation` | 1.0.22 | MIT OR Apache-2.0 |
| `lz4_flex` | 0.14.2 | MIT |
| `mac` | 0.1.1 | MIT/Apache-2.0 |
| `markdown` | 1.0.0 | MIT |
| `markup5ever` | 0.12.1 | MIT OR Apache-2.0 |
| `markup5ever_rcdom` | 0.3.0 | MIT OR Apache-2.0 |
| `md-5` | 0.10.6 | MIT OR Apache-2.0 |
| `memchr` | 2.8.3 | Unlicense OR MIT |
| `memmap2` | 0.9.11 | MIT OR Apache-2.0 |
| `memoffset` | 0.9.1 | MIT |
| `miette` | 7.6.0 | Apache-2.0 |
| `miette-derive` | 7.6.0 | Apache-2.0 |
| `mime` | 0.3.17 | MIT OR Apache-2.0 |
| `mime_guess` | 2.0.5 | MIT |
| `miniz_oxide` | 0.8.9 | MIT OR Zlib OR Apache-2.0 |
| `miniz_oxide` | 0.9.1 | MIT OR Zlib OR Apache-2.0 |
| `moxcms` | 0.8.1 | BSD-3-Clause OR Apache-2.0 |
| `multiversion` | 0.9.0 | MIT OR Apache-2.0 |
| `multiversion_no_op` | 1.0.0 | Apache-2.0 OR MIT |
| `multiversion-macros` | 0.9.0 | MIT OR Apache-2.0 |
| `new_debug_unreachable` | 1.0.6 | MIT |
| `nohash-hasher` | 0.2.0 | Apache-2.0 OR MIT |
| `normpath` | 1.5.2 | MIT OR Apache-2.0 |
| `notify` | 7.0.0 | CC0-1.0 |
| `notify-types` | 1.0.1 | MIT OR Apache-2.0 |
| `nu-ansi-term` | 0.50.3 | MIT |
| `num_cpus` | 1.17.0 | MIT OR Apache-2.0 |
| `num-bigint` | 0.4.8 | MIT OR Apache-2.0 |
| `num-bigint` | 0.5.1 | MIT OR Apache-2.0 |
| `num-complex` | 0.4.6 | MIT OR Apache-2.0 |
| `num-integer` | 0.1.47 | MIT OR Apache-2.0 |
| `num-traits` | 0.2.19 | MIT OR Apache-2.0 |
| `ogg` | 0.8.0 | BSD-3-Clause |
| `once_cell` | 1.21.4 | MIT OR Apache-2.0 |
| `opaque-debug` | 0.3.1 | MIT OR Apache-2.0 |
| `option-ext` | 0.2.0 | MPL-2.0 |
| `ouroboros` | 0.18.5 | MIT OR Apache-2.0 |
| `ouroboros_macro` | 0.18.5 | MIT OR Apache-2.0 |
| `pack1` | 1.1.0 | Zlib OR Apache-2.0 OR MIT |
| `parking` | 2.2.1 | Apache-2.0 OR MIT |
| `parking_lot` | 0.12.5 | MIT OR Apache-2.0 |
| `parking_lot_core` | 0.9.12 | MIT OR Apache-2.0 |
| `parquet` | 60.2.0 | Apache-2.0 |
| `paste` | 1.0.15 | MIT OR Apache-2.0 |
| `pastey` | 0.2.3 | MIT OR Apache-2.0 |
| `pdf-writer` | 0.15.0 | MIT OR Apache-2.0 |
| `percent-encoding` | 2.3.2 | MIT OR Apache-2.0 |
| `phf` | 0.11.3 | MIT |
| `phf` | 0.13.1 | MIT |
| `phf_codegen` | 0.11.3 | MIT |
| `phf_generator` | 0.11.3 | MIT |
| `phf_generator` | 0.13.1 | MIT |
| `phf_macros` | 0.13.1 | MIT |
| `phf_shared` | 0.11.3 | MIT |
| `phf_shared` | 0.13.1 | MIT |
| `pico-args` | 0.5.0 | MIT |
| `pin-project` | 1.1.13 | Apache-2.0 OR MIT |
| `pin-project-internal` | 1.1.13 | Apache-2.0 OR MIT |
| `pin-project-lite` | 0.2.17 | Apache-2.0 OR MIT |
| `piper` | 0.2.5 | MIT OR Apache-2.0 |
| `pkcs8` | 0.10.2 | Apache-2.0 OR MIT |
| `pkg-config` | 0.3.34 | MIT OR Apache-2.0 |
| `png` | 0.17.16 | MIT OR Apache-2.0 |
| `png` | 0.18.1 | MIT OR Apache-2.0 |
| `polling` | 3.11.0 | Apache-2.0 OR MIT |
| `pollster` | 0.2.5 | Apache-2.0/MIT |
| `pollster` | 0.4.0 | Apache-2.0/MIT |
| `polycool` | 0.4.0 | MIT OR Apache-2.0 |
| `polyval` | 0.6.2 | Apache-2.0 OR MIT |
| `postage` | 0.5.0 | MIT |
| `potential_utf` | 0.1.6 | Unicode-3.0 |
| `ppv-lite86` | 0.2.21 | MIT OR Apache-2.0 |
| `precomputed-hash` | 0.1.1 | MIT |
| `prettyplease` | 0.3.0 | MIT OR Apache-2.0 |
| `primeorder` | 0.13.6 | Apache-2.0 OR MIT |
| `proc-macro2` | 1.0.107 | MIT OR Apache-2.0 |
| `proc-macro2-diagnostics` | 0.10.1 | MIT/Apache-2.0 |
| `proc-macro-crate` | 3.5.0 | MIT OR Apache-2.0 |
| `profiling` | 1.0.18 | MIT OR Apache-2.0 |
| `profiling-procmacros` | 1.0.18 | MIT OR Apache-2.0 |
| `proptest` | 1.11.0 | MIT OR Apache-2.0 |
| `proptest-macro` | 0.5.0 | MIT OR Apache-2.0 |
| `pulp` | 0.22.3 | MIT |
| `pulp-wasm-simd-flag` | 0.1.1 | MIT |
| `pure_jpegls` | 2.1.0 | MIT OR Apache-2.0 |
| `pxfm` | 0.1.30 | BSD-3-Clause OR Apache-2.0 |
| `qoi` | 0.4.1 | MIT/Apache-2.0 |
| `quick-error` | 1.2.3 | MIT/Apache-2.0 |
| `quick-error` | 2.0.1 | MIT/Apache-2.0 |
| `quote` | 1.0.47 | MIT OR Apache-2.0 |
| `rand` | 0.10.3 | MIT OR Apache-2.0 |
| `rand` | 0.8.8 | MIT OR Apache-2.0 |
| `rand` | 0.9.5 | MIT OR Apache-2.0 |
| `rand_chacha` | 0.9.0 | MIT OR Apache-2.0 |
| `rand_core` | 0.10.1 | MIT OR Apache-2.0 |
| `rand_core` | 0.6.4 | MIT OR Apache-2.0 |
| `rand_core` | 0.9.5 | MIT OR Apache-2.0 |
| `rand_xorshift` | 0.4.0 | MIT OR Apache-2.0 |
| `rapidhash` | 4.5.1 | MIT OR Apache-2.0 |
| `raw-cpuid` | 11.6.0 | MIT |
| `raw-window-handle` | 0.6.2 | MIT OR Apache-2.0 OR Zlib |
| `rayon` | 1.12.0 | MIT OR Apache-2.0 |
| `rayon-core` | 1.13.0 | MIT OR Apache-2.0 |
| `read-fonts` | 0.37.0 | MIT OR Apache-2.0 |
| `read-fonts` | 0.39.2 | MIT OR Apache-2.0 |
| `reborrow` | 0.5.5 | MIT |
| `ref-cast` | 1.0.27 | MIT OR Apache-2.0 |
| `ref-cast-impl` | 1.0.27 | MIT OR Apache-2.0 |
| `regex` | 1.13.1 | MIT OR Apache-2.0 |
| `regex-automata` | 0.4.18 | MIT OR Apache-2.0 |
| `regex-lite` | 0.1.9 | MIT OR Apache-2.0 |
| `regex-syntax` | 0.8.11 | MIT OR Apache-2.0 |
| `resvg` | 0.45.1 | Apache-2.0 OR MIT |
| `resvg` | 0.46.0 | Apache-2.0 OR MIT |
| `rfc6979` | 0.4.0 | Apache-2.0 OR MIT |
| `rgb` | 0.8.53 | MIT |
| `roaring` | 0.11.5 | MIT OR Apache-2.0 |
| `ropey` | 2.0.0-beta.1 | MIT OR Apache-2.0 |
| `roxmltree` | 0.20.0 | MIT OR Apache-2.0 |
| `roxmltree` | 0.21.1 | MIT OR Apache-2.0 |
| `rustc_version` | 0.4.1 | MIT OR Apache-2.0 |
| `rustc-demangle` | 0.1.28 | MIT/Apache-2.0 |
| `rustc-hash` | 2.1.3 | Apache-2.0 OR MIT |
| `rust-embed` | 8.12.0 | MIT |
| `rust-embed-impl` | 8.12.0 | MIT |
| `rust-embed-utils` | 8.12.0 | MIT |
| `rust-i18n` | 4.2.2 | MIT |
| `rust-i18n-macro` | 4.2.2 | MIT |
| `rust-i18n-support` | 4.2.2 | MIT |
| `rustix` | 1.1.5 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |
| `rustversion` | 1.0.23 | MIT OR Apache-2.0 |
| `rustybuzz` | 0.20.1 | MIT |
| `rusty-fork` | 0.3.1 | MIT/Apache-2.0 |
| `ryu` | 1.0.23 | Apache-2.0 OR BSL-1.0 |
| `safe-transmute` | 0.11.3 | MIT |
| `same-file` | 1.0.6 | Unlicense/MIT |
| `schemars` | 1.2.2 | MIT |
| `schemars_derive` | 1.2.2 | MIT |
| `scopeguard` | 1.2.0 | MIT OR Apache-2.0 |
| `seahash` | 4.1.0 | MIT |
| `sec1` | 0.7.3 | Apache-2.0 OR MIT |
| `semver` | 1.0.28 | MIT OR Apache-2.0 |
| `seq-macro` | 0.3.6 | MIT OR Apache-2.0 |
| `serde` | 1.0.229 | MIT OR Apache-2.0 |
| `serde_bytes` | 0.11.19 | MIT OR Apache-2.0 |
| `serde_core` | 1.0.229 | MIT OR Apache-2.0 |
| `serde_derive` | 1.0.229 | MIT OR Apache-2.0 |
| `serde_derive_internals` | 0.30.0 | MIT OR Apache-2.0 |
| `serde_fmt` | 1.1.0 | Apache-2.0 OR MIT |
| `serde_json` | 1.0.151 | MIT OR Apache-2.0 |
| `serde_repr` | 0.1.21 | MIT OR Apache-2.0 |
| `serde_spanned` | 0.6.9 | MIT OR Apache-2.0 |
| `serde_spanned` | 1.1.1 | MIT OR Apache-2.0 |
| `serde_urlencoded` | 0.7.1 | MIT/Apache-2.0 |
| `serde-saphyr` | 1.3.0 | MIT OR Apache-2.0 |
| `serde-saphyr` | 2.2.0 | MIT OR Apache-2.0 |
| `sha1` | 0.10.7 | MIT OR Apache-2.0 |
| `sha1_smol` | 1.0.1 | BSD-3-Clause |
| `sha2` | 0.10.9 | MIT OR Apache-2.0 |
| `sha2` | 0.11.0 | MIT OR Apache-2.0 |
| `sharded-slab` | 0.1.7 | MIT |
| `shellexpand` | 3.1.2 | MIT/Apache-2.0 |
| `shlex` | 2.0.1 | MIT OR Apache-2.0 |
| `signature` | 2.2.0 | Apache-2.0 OR MIT |
| `simd-adler32` | 0.3.10 | MIT |
| `simdutf8` | 0.1.5 | MIT OR Apache-2.0 |
| `simplecss` | 0.2.2 | Apache-2.0 OR MIT |
| `siphasher` | 1.0.3 | MIT/Apache-2.0 |
| `skrifa` | 0.42.1 | MIT OR Apache-2.0 |
| `slab` | 0.4.12 | MIT |
| `slotmap` | 1.1.1 | Zlib |
| `sm2` | 0.13.3 | Apache-2.0 OR MIT |
| `sm3` | 0.4.2 | MIT OR Apache-2.0 |
| `smallvec` | 1.16.1 | MIT OR Apache-2.0 |
| `smol` | 2.0.2 | Apache-2.0 OR MIT |
| `smol_str` | 0.3.6 | MIT OR Apache-2.0 |
| `snafu` | 0.9.2 | MIT OR Apache-2.0 |
| `snafu-derive` | 0.9.2 | MIT OR Apache-2.0 |
| `snap` | 1.1.2 | BSD-3-Clause |
| `softaes` | 0.1.8 | MIT |
| `spin` | 0.10.1 | MIT |
| `spin` | 0.9.9 | MIT |
| `spki` | 0.7.3 | Apache-2.0 OR MIT |
| `stable_deref_trait` | 1.2.1 | MIT OR Apache-2.0 |
| `static_assertions` | 1.1.0 | MIT OR Apache-2.0 |
| `str_indices` | 0.4.4 | MIT OR Apache-2.0 |
| `strict-num` | 0.1.1 | MIT |
| `string_cache` | 0.8.9 | MIT OR Apache-2.0 |
| `string_cache_codegen` | 0.5.4 | MIT OR Apache-2.0 |
| `strsim` | 0.11.1 | MIT |
| `strum` | 0.26.3 | MIT |
| `strum` | 0.28.0 | MIT |
| `strum_macros` | 0.26.4 | MIT |
| `strum_macros` | 0.28.0 | MIT |
| `subsetter` | 0.2.6 | MIT OR Apache-2.0 |
| `subtle` | 2.6.1 | BSD-3-Clause |
| `svg_fmt` | 0.4.5 | MIT/Apache-2.0 |
| `svgtypes` | 0.15.3 | Apache-2.0 OR MIT |
| `svgtypes` | 0.16.1 | Apache-2.0 OR MIT |
| `syn` | 2.0.119 | MIT OR Apache-2.0 |
| `syn` | 3.0.6 | MIT OR Apache-2.0 |
| `synstructure` | 0.14.0 | MIT |
| `taffy` | 0.13.0 | MIT |
| `tempfile` | 3.27.0 | MIT OR Apache-2.0 |
| `tendril` | 0.4.3 | MIT/Apache-2.0 |
| `thiserror` | 1.0.69 | MIT OR Apache-2.0 |
| `thiserror` | 2.0.21 | MIT OR Apache-2.0 |
| `thiserror-impl` | 1.0.69 | MIT OR Apache-2.0 |
| `thiserror-impl` | 2.0.21 | MIT OR Apache-2.0 |
| `thread_local` | 1.1.10 | MIT OR Apache-2.0 |
| `tiff` | 0.11.3 | MIT |
| `tiny_http` | 0.12.0 | MIT OR Apache-2.0 |
| `tiny-skia` | 0.11.4 | BSD-3-Clause |
| `tiny-skia-path` | 0.11.4 | BSD-3-Clause |
| `tiny-skia-path` | 0.12.0 | BSD-3-Clause |
| `tinystr` | 0.8.4 | Unicode-3.0 |
| `tinyvec` | 1.13.3 | Zlib OR Apache-2.0 OR MIT |
| `toml` | 0.8.23 | MIT OR Apache-2.0 |
| `toml` | 1.1.6+spec-1.1.0 | MIT OR Apache-2.0 |
| `toml_datetime` | 0.6.11 | MIT OR Apache-2.0 |
| `toml_datetime` | 1.1.1+spec-1.1.0 | MIT OR Apache-2.0 |
| `toml_edit` | 0.22.27 | MIT OR Apache-2.0 |
| `toml_edit` | 0.25.15+spec-1.1.0 | MIT OR Apache-2.0 |
| `toml_parser` | 1.1.3+spec-1.1.0 | MIT OR Apache-2.0 |
| `toml_write` | 0.1.2 | MIT OR Apache-2.0 |
| `toml_writer` | 1.1.2+spec-1.1.0 | MIT OR Apache-2.0 |
| `tracing` | 0.1.44 | MIT |
| `tracing-attributes` | 0.1.31 | MIT |
| `tracing-core` | 0.1.36 | MIT |
| `tracing-log` | 0.2.0 | MIT |
| `tracing-subscriber` | 0.3.23 | MIT |
| `triomphe` | 0.1.16 | MIT OR Apache-2.0 |
| `ttf-parser` | 0.25.1 | MIT OR Apache-2.0 |
| `turso_core` | 0.8.4 | MIT |
| `turso_ext` | 0.8.4 | MIT |
| `turso_macros` | 0.8.4 | MIT |
| `turso_parser` | 0.8.4 | MIT |
| `twox-hash` | 2.1.5 | MIT |
| `typeid` | 1.0.3 | MIT OR Apache-2.0 |
| `typenum` | 1.20.1 | MIT OR Apache-2.0 |
| `unarray` | 0.1.4 | MIT OR Apache-2.0 |
| `uncased` | 0.9.10 | MIT OR Apache-2.0 |
| `unicase` | 2.9.0 | MIT OR Apache-2.0 |
| `unicode-bidi` | 0.3.18 | MIT OR Apache-2.0 |
| `unicode-bidi-mirroring` | 0.4.0 | MIT/Apache-2.0 |
| `unicode-ccc` | 0.4.0 | MIT/Apache-2.0 |
| `unicode-id` | 0.3.7 | MIT OR Apache-2.0 |
| `unicode-ident` | 1.0.26 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| `unicode-properties` | 0.1.4 | MIT/Apache-2.0 |
| `unicode-script` | 0.5.8 | MIT OR Apache-2.0 |
| `unicode-segmentation` | 1.13.3 | MIT OR Apache-2.0 |
| `unicode-vo` | 0.1.0 | MIT/Apache-2.0 |
| `unicode-width` | 0.1.14 | MIT OR Apache-2.0 |
| `unicode-width` | 0.2.2 | MIT OR Apache-2.0 |
| `unicode-xid` | 0.2.6 | MIT OR Apache-2.0 |
| `universal-hash` | 0.5.1 | MIT OR Apache-2.0 |
| `url` | 2.5.8 | MIT OR Apache-2.0 |
| `usvg` | 0.45.1 | Apache-2.0 OR MIT |
| `usvg` | 0.46.0 | Apache-2.0 OR MIT |
| `utf_types` | 1.0.0 | Apache-2.0 OR MIT |
| `utf16_iter` | 1.1.0 | Apache-2.0 OR MIT |
| `utf-8` | 0.7.6 | MIT OR Apache-2.0 |
| `utf8_iter` | 1.0.4 | Apache-2.0 OR MIT |
| `uuid` | 1.26.1 | Apache-2.0 OR MIT |
| `value-bag` | 1.14.1 | Apache-2.0 OR MIT |
| `value-bag-serde1` | 1.14.1 | Apache-2.0 OR MIT |
| `version_check` | 0.9.5 | MIT/Apache-2.0 |
| `vswhom` | 0.1.0 | MIT |
| `vswhom-sys` | 0.1.3 | MIT |
| `wait-timeout` | 0.2.1 | MIT/Apache-2.0 |
| `waker-fn` | 1.2.0 | Apache-2.0 OR MIT |
| `walkdir` | 2.5.0 | Unlicense/MIT |
| `web-time` | 1.1.0 | MIT OR Apache-2.0 |
| `weezl` | 0.1.12 | MIT OR Apache-2.0 |
| `which` | 8.0.6 | MIT |
| `winapi-util` | 0.1.11 | Unlicense OR MIT |
| `windows` | 0.58.0 | MIT OR Apache-2.0 |
| `windows` | 0.61.3 | MIT OR Apache-2.0 |
| `windows` | 0.62.2 | MIT OR Apache-2.0 |
| `windows_x86_64_msvc` | 0.48.5 | MIT OR Apache-2.0 |
| `windows_x86_64_msvc` | 0.52.6 | MIT OR Apache-2.0 |
| `windows-collections` | 0.2.0 | MIT OR Apache-2.0 |
| `windows-collections` | 0.3.2 | MIT OR Apache-2.0 |
| `windows-core` | 0.58.0 | MIT OR Apache-2.0 |
| `windows-core` | 0.61.2 | MIT OR Apache-2.0 |
| `windows-core` | 0.62.2 | MIT OR Apache-2.0 |
| `windows-future` | 0.2.1 | MIT OR Apache-2.0 |
| `windows-future` | 0.3.2 | MIT OR Apache-2.0 |
| `windows-implement` | 0.58.0 | MIT OR Apache-2.0 |
| `windows-implement` | 0.60.2 | MIT OR Apache-2.0 |
| `windows-interface` | 0.58.0 | MIT OR Apache-2.0 |
| `windows-interface` | 0.59.3 | MIT OR Apache-2.0 |
| `windows-link` | 0.1.3 | MIT OR Apache-2.0 |
| `windows-link` | 0.2.1 | MIT OR Apache-2.0 |
| `windows-numerics` | 0.2.0 | MIT OR Apache-2.0 |
| `windows-numerics` | 0.3.1 | MIT OR Apache-2.0 |
| `windows-registry` | 0.6.1 | MIT OR Apache-2.0 |
| `windows-result` | 0.2.0 | MIT OR Apache-2.0 |
| `windows-result` | 0.3.4 | MIT OR Apache-2.0 |
| `windows-result` | 0.4.1 | MIT OR Apache-2.0 |
| `windows-strings` | 0.1.0 | MIT OR Apache-2.0 |
| `windows-strings` | 0.4.2 | MIT OR Apache-2.0 |
| `windows-strings` | 0.5.1 | MIT OR Apache-2.0 |
| `windows-sys` | 0.48.0 | MIT OR Apache-2.0 |
| `windows-sys` | 0.52.0 | MIT OR Apache-2.0 |
| `windows-sys` | 0.59.0 | MIT OR Apache-2.0 |
| `windows-sys` | 0.61.2 | MIT OR Apache-2.0 |
| `windows-targets` | 0.48.5 | MIT OR Apache-2.0 |
| `windows-targets` | 0.52.6 | MIT OR Apache-2.0 |
| `windows-threading` | 0.1.0 | MIT OR Apache-2.0 |
| `windows-threading` | 0.2.1 | MIT OR Apache-2.0 |
| `winnow` | 0.7.15 | MIT |
| `winnow` | 1.0.4 | MIT |
| `winreg` | 0.55.0 | MIT |
| `write16` | 1.0.0 | Apache-2.0 OR MIT |
| `writeable` | 0.6.4 | Unicode-3.0 |
| `write-fonts` | 0.48.1 | MIT OR Apache-2.0 |
| `xml5ever` | 0.18.1 | MIT OR Apache-2.0 |
| `xmlwriter` | 0.1.0 | MIT |
| `xmp-writer` | 0.3.3 | MIT OR Apache-2.0 |
| `yansi` | 1.0.1 | MIT OR Apache-2.0 |
| `yoke` | 0.8.3 | Unicode-3.0 |
| `yoke-derive` | 0.8.3 | Unicode-3.0 |
| `zerocopy` | 0.8.58 | BSD-2-Clause OR Apache-2.0 OR MIT |
| `zerocopy-derive` | 0.8.58 | BSD-2-Clause OR Apache-2.0 OR MIT |
| `zerofrom` | 0.1.8 | Unicode-3.0 |
| `zerofrom-derive` | 0.1.8 | Unicode-3.0 |
| `zeroize` | 1.9.0 | Apache-2.0 OR MIT |
| `zerotrie` | 0.2.5 | Unicode-3.0 |
| `zerovec` | 0.11.8 | Unicode-3.0 |
| `zerovec-derive` | 0.11.6 | Unicode-3.0 |
| `zlib-rs` | 0.6.8 | Zlib |
| `zmij` | 1.0.23 | MIT |
| `zstd` | 0.14.4 | BSD-3-Clause |
| `zstd-safe` | 8.3.0 | BSD-3-Clause |
| `zstd-sys` | 2.1.3+zstd.1.5.7 | BSD-3-Clause AND BSD-2-Clause |
| `zune-core` | 0.4.12 | MIT OR Apache-2.0 OR Zlib |
| `zune-core` | 0.5.3 | MIT OR Apache-2.0 OR Zlib |
| `zune-inflate` | 0.2.54 | MIT OR Apache-2.0 OR Zlib |
| `zune-jpeg` | 0.4.21 | MIT OR Apache-2.0 OR Zlib |
| `zune-jpeg` | 0.5.15 | MIT OR Apache-2.0 OR Zlib |

