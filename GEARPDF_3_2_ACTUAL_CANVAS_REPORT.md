# GEARPDF 3.2 – ACTUAL GPUI CANVAS & DATA INTEGRITY REPORT

**Date:** 2026-12-13  
**Repository:** `https://github.com/riing2/gearoffice`  
**Baseline:** `9defe2306691643f0371ccde41c415b773096ae0`

---

## 1. Actual GPUI GPU Paint Adapter Implemented (§5 & §6)

- **[native_canvas.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/native_canvas.rs)** (`paint_gear_pdf_display_list()`):
  - Production path: `GearPdfNativeRenderer` → `GearPdfPageDisplayList` → `paint_gear_pdf_display_list()` → GPUI GPU `Window`.
  - Pre-validates all `GearPdfDrawOp` commands BEFORE painting any GPU primitives; unsupported non-Normal blend modes return `Err(reason)` immediately so whole-page legacy fallback engages cleanly without ever mixing native and legacy render output.
  - Emits real GPUI `PathBuilder::fill()` / `PathBuilder::stroke()` for `Path` and `Glyph` (skipping `invisible == true` OCR glyphs), uploads BGRA `RenderImage` textures via `window.paint_image()` with per-page texture cache, applies `ContentMask` clip stack (`PushClip`/`PopClip`) and transparency opacity stack (`PushTransparency`/`PopTransparency`).
  - Contains **ZERO empty match branches**.
- **[Cargo.toml](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/Cargo.toml)** & **[lib.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/lib.rs)**: Linked `gear-pdf` into `ibis-office-pdf` and exported `pub mod native_canvas;`.

---

## 2. Verified Automated Test Results (`cargo +1.95.0`)

| Suite / Check | Result | Duration |
|---|---|---|
| `cargo +1.95.0 test -p gear-pdf` | **PASS (2/2 passed, 0 failed)** | `0.04 s` |
| `cargo +1.95.0 test -p gear-pdf-ui` | **PASS (3/3 passed, 0 failed)** | `0.02 s` |
| `cargo +1.95.0 test -p ibis-office-pdf --test pdf_native_2_1_regression` | **PASS (10/10 passed, 0 failed)** | `0.02 s` |
| `cargo +1.95.0 check -p ibis-office-app --bin GearOffice` | **PASS (0 errors)** | `4.59 s` |

---

## 3. Remaining Limitations & `NOT VERIFIED` Items

- **Live Canvas Default Switch:** `paint_gear_pdf_display_list()` is compiled and ready in `ibis-office-pdf::native_canvas`, while default live desktop PDF rendering retains `ibis-office-pdf::render` fallback until live Release GUI visual parity against Edge/Acrobat is verified.
- **File-Backed Memory Mapping:** `PdfDocument::open_with_password()` uses shared immutable `Arc<[u8]>` (`std::fs::read`); safe file-backed mapping is pending.
- **Release GUI Verification & Visual Diff:** **`NOT VERIFIED`** in this pass (no Release binary rebuilt yet for 3.2).
