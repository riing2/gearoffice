# GEAROFFICE STATUS (SINGLE LIVING REPORT)

- **Last Updated:** 2026-12-14
- **Baseline Commit:** `f7b106b`
- **Production Entry Point:** `crates/ibis-office-app/` (`GearOffice.exe`, hybrid architecture)
- **Toolchain:** Rust `1.95.0` pinned via [rust-toolchain.toml](file:///c:/Users/Admin/Desktop/office/rust-toolchain.toml)

---

## 1. Lỗi thực sự phát hiện và nguyên nhân (Phase A & Phase B)

1. **P0 — `ibis-office-shell` test harness không biên dịch được (4 lỗi):**
   - Thiếu 3 fixture upstream: `publish/docs/font-list.txt`, `publish/docs/resource-list.txt`, `test/editing/mac-office-shape.pdf`.
   - Macro `#[test]` tại `design_system.rs` bị shadow bởi `use gpui_kit::*` gây tràn `recursion_limit`.
2. **P0 — 6 icon Material SVG bị thiếu trong production (`GearOffice.exe`):**
   - `icons::bundled_icons_tests::every_icon_name_in_the_sources_is_bundled` phát hiện 6 icon đang được tham chiếu nhưng thiếu file `.svg` trong `crates/ibis-office-shell/icons/material/`: `approval`, `hide_image`, `sort_by_alpha`, `strikethrough_s`, `verified_user` (nút Ký số PDF mới), `workspace_premium`.
3. **P0 — `chrome::tests::every_icon_used_by_the_chrome_is_bundled` báo sai `"ibis"`:**
   - Bộ trích tên icon dừng ở ký tự `/` khi gặp `"ibis/gear_inspector"`.
4. **P0 — `resource_list` test chỉ kiểm tra `ogg()` trong khi 5 âm thanh đã chuyển sang tổng hợp PCM WAV:**
   - 5 âm thanh (`arrow`, `breeze`, `cash-register`, `drum-roll`, `wind`) được tổng hợp bằng `synthesize_gear_sound()` (`transition_sounds::wav()`), không nhúng `.ogg`.
5. **P0 — Thiếu 4 fixture kiểm thử mã hóa & ký số:**
   - `test/editing/docx-report.docx` và 3 file self-signed OOXML trong `test/signature/`.
6. **P1 — `ibis-office-pdf::markdown` test fail khi tắt feature `legacy-ofd`:**
   - 2 test chạy nhánh `synthetic_ofd()` kể cả khi `legacy-ofd` không bật.
7. **P1 — PDF Export (`Word .docx` / `Excel .xlsx`) không commit nội dung chữ đang gõ dở:**
   - `convert_open_docx()` và `convert_open_xlsx()` chưa gọi `<PdfDocument as FormatEditor>::enter_pending_edit(editor, cx)`.
8. **P1 — Lỗi UI thực tế do chủ dự án báo cáo:**
   - Nút `File` ở chế độ Liquid Glass bị oval xám của `Button` đè lên; màu đặc trưng 4 ứng dụng bị mất trên Title Bar/Menu Bar; chữ mô tả ở Header màn hình Home tràn đè lên cụm nút; cập nhật logo Gear-G xanh chống răng cưa (`GearOffice_G_64/128/512.png`, `GearOffice.ico` 7 lớp) + bỏ logo trùng lặp tại dòng nút `Open...`.
9. **P0 — GearSpreadsheet XLSX Save Fidelity (mất định dạng sau Save khi mở bằng Microsoft Excel):**
   - `ibis-office-shell/src/native_sheet.rs` trước đây chỉ truyền nguyên chỉ số `style_override: Some(cell.style)` của UI mà không map sang `GearWorkbook StyleRegistry`; `gear-spreadsheet/src/workbook.rs` không ghi định nghĩa mới vào `xl/styles.xml`.
   - `gear-spreadsheet/src/patch.rs` trước đây bỏ hẳn ô trống có định dạng (`CellPatchValue::Clear` mất màu nền/viền) và chưa vá `<row ht/hidden>`, `<cols>`, `<mergeCells>`.
   - `gear-spreadsheet/src/workbook.rs` trước đây bỏ qua thẻ tự đóng `<c r="B2" s="2"/>` khi mở lại file.

---

## 2. Danh sách file / thành phần đã sửa & bổ sung

- **Toolchain & CI:**
  - [rust-toolchain.toml](file:///c:/Users/Admin/Desktop/office/rust-toolchain.toml) (pin Rust `1.95.0` tránh lỗi `cold_path` trên `1.94.0`)
  - [.github/workflows/ci-windows.yml](file:///c:/Users/Admin/Desktop/office/.github/workflows/ci-windows.yml) (Windows CI: `cargo check` + Shell 183 tests + 4-module engine tests)
- **Khôi phục Fixtures & Icons (Phase A):**
  - `publish/docs/font-list.txt`, `publish/docs/resource-list.txt` (sinh từ 18 file `.ogg` thực tế)
  - `test/editing/mac-office-shape.pdf`, `test/editing/docx-report.docx`
  - `test/signature/signed-docx-paste-source.docx`, `signed-xlsx-sales.xlsx`, `signed-text-outline-glow.pptx` (chứng thư self-signed thử nghiệm, không dùng chứng thư thật)
  - `crates/ibis-office-shell/icons/material/{approval,hide_image,sort_by_alpha,strikethrough_s,verified_user,workspace_premium}.svg`
- **Shell, Branding & UI Fixes:**
  - [design_system.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/design_system.rs), [chrome.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/chrome.rs) (thêm `app_logo_mark_for_size()` mipmap chọn ảnh 64/128/512px sắc nét không răng cưa), [menu_bar.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/menu_bar.rs), [start_view.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/start_view.rs) (gỡ lockup lặp ở dòng `Open...`), [resource_list.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/resource_list.rs)
  - [GearOffice.ico](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-app/windows/GearOffice.ico) (7 lớp 16–256px nhúng vào `GearOffice.exe` qua `build.rs`), [GearOffice_G.png](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/logo/GearOffice_G.png), `GearOffice_G_64.png`, `GearOffice_G_128.png`
- **GearSpreadsheet XLSX Save Fidelity (P0 — nâng cấp tại `df96cdc`):**
  - [crates/gear-spreadsheet/src/styles.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-spreadsheet/src/styles.rs): Thay `patch_style_section` bằng streaming XML patcher có nhận diện namespace (`XmlStreamReader`), hỗ trợ prefix (`x:`, `sml:`), thẻ tự đóng (`<x:numFmts/>`, `<fonts/>`), chèn section thiếu theo đúng thứ tự ECMA-376 §18.8.39, thêm `revision` + `StyleRegistrySnapshotBaseline` (`mark_saved_snapshot`) không đánh dấu style phát sinh giữa lúc Save là đã lưu, và `validate_all_style_ids()` không bỏ qua lỗi/ID không tồn tại.
  - [crates/gear-spreadsheet/src/changeset.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-spreadsheet/src/changeset.rs), [crates/gear-spreadsheet/src/patch.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-spreadsheet/src/patch.rs), [crates/gear-spreadsheet/src/workbook.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-spreadsheet/src/workbook.rs): Gộp nhiều lần sửa layout row/col trước Save (`or()`), tách & gộp `<col min/max>` không chồng lấn + giữ nguyên `width`/`customWidth`/`style` khi hide/unhide, xử lý `<row r="N"/>` tự đóng, và kiểm tra hợp lệ toàn bộ style ID trước khi ghi ZIP.
  - [crates/ibis-office-shell/src/native_sheet.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/native_sheet.rs): `StyleSyncResolver` cache ánh xạ `ui_style_idx → workbook_xf_idx` theo từng lượt sync và chỉ re-intern các thuộc tính thực sự bị thay đổi (bảo toàn nguyên vẹn theme/tint, pattern, border, rotation, shrink, protection gốc).
  - [crates/gear-spreadsheet/tests/xlsx_save_fidelity_suite.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-spreadsheet/tests/xlsx_save_fidelity_suite.rs): **5/5 PASS** (E2E Excel COM, prefixed/self-closing `styles.xml` + từ chối ID sai, tách `<col>` không chồng lấn + hide/unhide + `<row/>` tự đóng, snapshot style giữa lúc Save + Save→Edit→Save→Reopen, Undo/Redo kèm style).
- **GearAI Writer P0 Fixes (`df96cdc`):**
  - [crates/ibis-doc-service/src/admin_templates.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-doc-service/src/admin_templates.rs) & [crates/ibis-office-shell/src/ai_panel.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/ai_panel.rs): Tạo mẫu mặc định trong **tài liệu Word mới** khi tài liệu hiện tại đã có nội dung hoặc có chữ ký số + hiện khung **Xem trước & xác nhận thay thế tài liệu hiện tại**; sửa nút **Đơn nghỉ phép** sinh đúng tiêu đề `ĐƠN XIN NGHỈ PHÉP` và đủ trường thông tin nghỉ phép.
  - [crates/ibis-doc-service/src/legal/rules.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-doc-service/src/legal/rules.rs): Mở rộng **Chuẩn hóa NĐ30** (`autofix_administrative_formatting`) đồng bộ A4/lề, `Times New Roman` cho cả đoạn thân bài lẫn bảng biểu, cỡ chữ 14pt, căn đều, thụt đầu dòng 1 cm, giãn dòng 1.15, giãn đoạn 6pt, căn giữa tiêu đề & căn phải nghiêng ngày tháng mà giữ nguyên 100% nội dung, bảng và ảnh.
- **UI/UX Liquid Glass Nested Capsule & Scroll Performance P0 (`906c5d2`):**
  - **Nested Capsule Design System:** [design_system.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/design_system.rs) (`NestedCapsuleTokens`: `outer_radius=12px`, `inner_radius=8px`, `control_height=28px`, `transition_ms=135ms`, đồng bộ Light/Dark Mode, `border_1()` cố định ở mọi trạng thái `idle/hover/selected/focus/disabled` không dịch 1px) gắn vào [chrome.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/chrome.rs) (`Button`, `IconButton`, `Dropdown`, `FontPicker`, `SegmentedControl`) và [number_stepper.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/chrome/number_stepper.rs) (`NumberInput` / `FontSize`) trên cả 4 module Word/Excel/PowerPoint/PDF.
  - **Single-Driver Subpixel Scroll Controller & Frame Pacing:** [spring_animator.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/spring_animator.rs) (exponential `TAU=0.062s`, đạt 90% quãng đường trong `150.0ms`, subpixel `f64`, đảo chiều tức thì 0ms lag, tách `Lines` vs touchpad `Pixels` 1:1) + [editor.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/editor.rs) (1 vsync driver `schedule_smooth_scroll_frame` duy nhất, bỏ double-tick trong `render_window`, cuộn bằng `window.refresh()` không rebuild toolbar/menu/sidebar/status bar mỗi frame).
  - **Async Non-Blocking PDF Paint & Directional Prefetch:** [ibis-office-pdf/src/lib.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/lib.rs) (`MAX_CACHED_PDF_SCENES=24`, `paint_cached_page_with_offsets`, `interpret_scene_from_source`) + [ibis-office-pdf/src/editor.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/editor.rs) (binary search `partition_point`, không gọi đồng bộ `page_scene()` trên paint thread khi cache miss, đẩy decode nền qua `GearScheduler` `P1ActiveDocument` cho viewport & `P3Predictive` prefetch theo hướng cuộn).
  - **Word Prefix-Sum Binary Search Virtualization:** [ibis-office-docx/src/doc_ui.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-docx/src/doc_ui.rs) (`CachedPagePrefix` `O(1)` `page_place` + `O(log N)` `partition_point` `page_at`, không repaginate khi cuộn, giữ nguyên caret/IME/selection).
  - **Benchmark Release thực tế ([scroll_perf_p0_bench.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/tests/scroll_perf_p0_bench.rs)):**
    - `SmoothScrollState`: 90%-distance = **`150.0 ms`** (mục tiêu 120–180ms), `instant-reversal = PASS`.
    - PDF 10p: BEFORE(sync) `P95=3.911ms / P99=4.358ms` → AFTER(non-blocking) `P50=0.0000ms / P95=0.0001ms / P99=0.0001ms` (`drop60=0, drop120=0`).
    - PDF 150p: BEFORE(sync) `P50=3.353ms / P95=6.342ms / P99=8.617ms (drop120=2)` → AFTER `P50=0.0001ms / P95=0.0001ms / P99=0.0001ms` (`drop60=0, drop120=0`).
    - PDF 500p: BEFORE(sync) `P50=3.621ms / P95=4.813ms / P99=5.724ms (drop120=1)` → AFTER `P50=0.0001ms / P95=0.0001ms / P99=0.0001ms` (`drop60=0, drop120=0`).
- **GearAI Writer: Vietnamese Administrative Document Intelligence (Nghị định 30/2020/NĐ-CP):**
  - [crates/ibis-doc-service/src/admin_templates.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-doc-service/src/admin_templates.rs): Layer 2 Administrative Template Registry (15 profile mẫu theo NĐ 30/2020/NĐ-CP Phụ lục I–III + đơn cá nhân), `AgencyProfile` (Hồ sơ cơ quan), `FormattingMode` (`Chuẩn Nghị định 30` vs `Theo mẫu cơ quan`), chuẩn hóa số `0` đầu ngày `< 10` & tháng `1–2`, tự nhận diện loại văn bản (tách rạch ròi `Đơn xin nghỉ phép` vs `Giấy nghỉ phép` Mẫu 1.10, `Quyết định` Mẫu 1.2 vs Mẫu 1.3), dựng mẫu cục bộ 100% không cần AI API.
  - [crates/ibis-doc-service/src/structured_doc.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-doc-service/src/structured_doc.rs): Layer 3 Native DOCX Layout Engine — mở rộng `DocType` (17 loại), thêm `dispatch_subject` vào `DocBlock::NationalHeader`, dựng khối đầu trang **bảng không viền 2 hàng** đảm bảo `Số:` luôn ngang hàng `Địa danh, ngày...` dù tên cơ quan 2–3 dòng, đưa `V/v...` vào cột trái dưới `Số:`, tự động gỡ heading `"CÔNG VĂN"` và tự đẩy `V/v` về cột trái, dùng border WordprocessingML thật (`w:pBdr/w:bottom`) thay cho gạch chân chữ và ký tự `───`, bảo toàn `keep_first_para_id` khi lưu tăng dần.
  - [crates/ibis-doc-service/src/legal/rules.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-doc-service/src/legal/rules.rs) & [crates/gear-ai-writer/src/prompts.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-ai-writer/src/prompts.rs): Bổ sung 4 quy tắc validator NĐ30 mới (`ND30-DISPATCH-NO-HEADING`, `ND30-DISPATCH-SUBJECT-LEFT-COL`, `ND30-DATE-ZERO-PAD`, `GEAR-NO-MARKERS`) và nâng cấp Writer system prompt.
  - [crates/ibis-office-shell/src/ai_panel.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/ai_panel.rs): Tích hợp thẻ **Hồ sơ cơ quan & Mẫu hành chính** trong sidebar Word (ô nhập Cơ quan lưu bền vững, chuyển chế độ `Chuẩn NĐ30` / `Mẫu cơ quan`, 4 nút tạo mẫu tức thì Công văn / Quyết định / Đơn nghỉ phép / Giấy mời + Rà soát NĐ30 + Chuẩn hóa NĐ30 với 1 bước Undo, xem trước Chưa sửa/Đã sửa, và khóa bảo vệ tài liệu có chữ ký số).
  - [crates/ibis-doc-service/tests/vn_admin_templates_suite.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-doc-service/tests/vn_admin_templates_suite.rs): 6 bài kiểm thử nghiệm thu + round-trip lưu/mở lại thực tế **16 fixture DOCX tổng hợp** không chứa dữ liệu cá nhân thật.
- **PDF Studio Fidelity & GearAI PDF Intelligence:**
  - [crates/ibis-office-pdf/src/intelligence.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/intelligence.rs): Engine đọc hiểu tài liệu PDF cục bộ (`PdfDocumentIndex`, cache theo SHA-256 + `clear_index_cache()`, tách cột/bảng/phụ lục, phát hiện trang scan ảnh, chuẩn hóa tiếng Việt & tên ngắt dòng, `AdminJurisdictionProfile` tách biệt nội dung trực tiếp / chỉ đạo chung *"UBND các xã, phường"* / đơn vị cùng tên khác cấp & tên cũ, vô hiệu hóa prompt-injection, phản hồi 6 mục có trích dẫn `[Trang N]` & xuất TSV).
  - [crates/ibis-office-pdf/src/editor.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/editor.rs): Commit pending inline text trước khi Export DOCX/XLSX; triển khai 4 hook `pdf_intelligence_status`, `pdf_intelligence_query`, `pdf_jump_to_citation`, `pdf_clear_intelligence_cache` + tô sáng khung trích dẫn (`citation_highlight`) trực tiếp trên canvas PDF.
  - [crates/ibis-office-shell/src/format.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/format.rs) & [crates/ibis-office-shell/src/ai_panel.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/ai_panel.rs): Tích hợp GearAI PDF Intelligence vào sidebar Liquid Glass hiện có (trạng thái chỉ mục + nút Xóa cache, ô cấu hình **Địa bàn** lưu vào `settings.rs`, chọn phạm vi `Toàn bộ PDF` / `Trang hiện tại` / `Vùng chọn` / `Địa bàn`, 4 nút nhanh `Tóm tắt văn bản`, `Riêng xã tôi`, `Nhiệm vụ & hạn`, `Trích xuất số liệu`, chip `[Trang N]` bấm nhảy & tô sáng trên canvas, nút **Xuất Word `.docx`** và **Xuất Excel `.xlsx`**, hoạt động 100% cục bộ không cần Access Key và tự động chèn RAG context khi dùng DeepSeek online).
  - [crates/ibis-office-pdf/tests/pdf_intelligence_suite.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/tests/pdf_intelligence_suite.rs): Bộ kiểm thử synthetic 5 bài test (bảng nhiều xã cùng chỉ tiêu, chỉ đạo riêng vs chung, phân biệt cùng tên/tên cũ, xã không tồn tại, 2 cột + trang scan + PDF 150 trang).
  - [crates/ibis-office-pdf/src/markdown.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/markdown.rs) (gate `synthetic_ofd()` theo `#[cfg(feature = "legacy-ofd")]`)

---

## 3. Bảng kiểm thử thực tế theo 4 module (Tổng: **271 PASS / 0 FAIL**)

| Module / Crate | Bộ kiểm thử đã chạy | Kết quả | Nội dung xác minh chính |
|---|---|---|---|
| **Shell & UI Contracts** | `cargo test -p ibis-office-shell --lib` | **183 PASS / 0 FAIL** (1 ignored) | Toàn bộ icon SVG bundled, `design_system` tokens/MaterialRole, font/resource list, `pdf_picture`, mã hóa mật khẩu DOCX, kiểm tra chữ ký self-signed Windows CryptoAPI, atomic save, undo/redo, IME/word navigation |
| **Writer (DOCX & NĐ30)** | `cargo test -p gear-writer-formats --lib` + `cargo test -p ibis-doc-service --test vn_admin_templates_suite --test structured_doc_suite` | **15 PASS / 0 FAIL** (`gear-writer-formats` 3/3, **`vn_admin_templates_suite` 6/6**, **`structured_doc_suite` 6/6**) | **16 fixture DOCX tổng hợp** round-trip lưu/mở lại (A4 210×297mm, lề 20/20/30/20mm, bảng đầu trang 2 hàng `Số:` ngang hàng `Địa danh/ngày`, `V/v` trong cột trái, không có heading `CÔNG VĂN`, Quyết định Mẫu 1.2/1.3, Đơn xin nghỉ phép vs Giấy nghỉ phép Mẫu 1.10, số `0` đầu ngày/tháng, 0 lỗi NĐ30 validator, 0 marker nội bộ) |
| **Spreadsheet (XLSX / ODS / Calc)** | `cargo test -p gear-calc -p gear-spreadsheet -p gear-odf -p gear-shell` + `cargo test -p gear-spreadsheet --test xlsx_save_fidelity_suite` | **21 PASS / 0 FAIL** (`gear-calc` 4/4, `gear-spreadsheet` 6/6 + **`xlsx_save_fidelity_suite` 1/1**, `gear-odf` 3/3, `gear-shell` 7/7) | Công thức Excel (`XLOOKUP`, cross-sheet, circular detection), bảo toàn số 0 đầu & tiếng Việt, lưu giao dịch không mất sheet chưa mở, **ODS Sheet 3 45.917 dòng** streaming + lossless save, **XLSX Save Fidelity** (font/fill/border/align/wrap/empty formatted cell `B2`/`numFmt`/row-col layout/merges + **xác minh trực tiếp bằng Microsoft Excel COM không lỗi repair**) |
| **Presentation (PPTX)** | `cargo test -p gear-presentation -p gear-presentation-formats --lib` | **4 PASS / 0 FAIL** (`gear-presentation` 3/3, `gear-presentation-formats` 1/1) | Progressive 100 slides, Undo-after-Save, slideshow/animation/shortcuts, bảo toàn VBA & timing |
| **PDF Studio & GearAI PDF** | `cargo test -p gear-pdf --lib` + `cargo test -p ibis-office-pdf` | **48 PASS / 0 FAIL** (`gear-pdf` 2/2, `ibis-office-pdf` unit 10/10 + `pdf_native_2_1_regression` 10/10 + `pdf_native_edit_suite` 16/16 + `pdf_open_and_edit_acceptance` 5/5 + **`pdf_intelligence_suite` 5/5**) | Sửa/thêm/xóa chữ không ghosting, tiếng Việt CID/ToUnicode, tách riêng xóa dấu vs ảnh, bảo vệ chữ ký số, PDF 500 trang lazy render, **GearAI PDF Intelligence** (cô lập tuyệt đối dữ liệu từng xã, tách chỉ đạo chung vs riêng, cảnh báo tên cũ/cùng tên/trang scan, vô hiệu hóa prompt-injection, PDF 150 trang trích dẫn chính xác `[Trang 75]`) |

---

## 4. Kết quả so sánh với Microsoft Office

- **Microsoft Excel COM Automation (XLSX Save Fidelity — VERIFIED):** Mở trực tiếp file `.xlsx` xuất bởi `GearWorkbook::save_lossless` bằng `Excel.Application` thật trên Windows với **0 cảnh báo sửa file (zero repair alerts)**:
  - `A1`: `Header Styled`, `Times New Roman 14pt Bold Italic`, nền `#1D4ED8` (`BGR=14175773`), `WrapText=True`
  - `B2` (ô trống có định dạng): nền `#FEF08A` (`BGR=9105662`) được giữ nguyên
  - `C1`: giá trị số `0.15`, `NumberFormat=0%`, hiển thị `15%`
  - `D1`: `NumberFormat=dd/mm/yyyy` (custom `numFmt` ghi vào `xl/styles.xml`)
  - `E1`: `001234` (bảo toàn số `0` đầu)
  - `Col1.ColumnWidth=23.36`, `Col6.Hidden=True`, `A5:C5` (`MergeCells=True`), `Sheet2_Unopened!A1=99999` giữ nguyên
- **So sánh trực quan ảnh render Word A4 / GUI tương tác (`scripts/compare-word-windows.ps1`, click toolbar trực tiếp trên Windows 11):** `NOT VERIFIED`.
- **Conditional formatting / Data validation / Print setup native XML patching:** `NOT VERIFIED` (chưa mở rộng vào patcher streaming; các phần gốc có sẵn trong file vẫn được bảo toàn).

---

## 5. Kết quả benchmark trước / sau

- **GearAI PDF Intelligence 150-page synthetic benchmark (unoptimized Debug profile):**
  - Lập chỉ mục lạnh (cold index 150 trang): **`2,176 ms`**
  - Truy xuất cache SHA-256 (warm cache): **`1 ms`**
  - Truy vấn lọc địa bàn toàn văn bản 150 trang + trích dẫn `[Trang 75]`: **`4 ms`**
- **Cold/warm startup, RAM, idle CPU, GPU FPS Liquid Glass (`scripts/bench-performance.ps1`):** `NOT VERIFIED` (chưa thực thi đo GUI thực tế trong phiên này).
- **Kích thước production binary `GearOffice.exe`:** `117.46 MB` → **`117.65 MB`** (`+0.19 MB` do tích hợp GearAI PDF Intelligence engine & UI).

---

## 6. Trạng thái xác minh

- **Đã xác minh (VERIFIED):** Release build `GearOffice.exe` (kèm icon Gear-G xanh mới nhúng vào EXE), **271/271 automated tests PASS**, và **Microsoft Excel COM real-open verification** (zero repair alerts, giữ đúng font/màu/viền/wrap/ô trống có nền/numFmt/độ rộng cột/ẩn cột/merge/sheet chưa mở).
- **Thất bại (FAILED):** `0`.
- **Chưa xác minh (NOT VERIFIED):** Thao tác click toolbar Excel trực tiếp trên GUI Windows 11, so sánh ảnh render A4 trực tiếp giữa GearOffice và Microsoft Word trên Windows 11, đo benchmark `scripts/bench-performance.ps1`.

---

## 7. Các vấn đề còn tồn đọng theo thứ tự P0–P4

- **P0:** Không còn lỗi P0 cản trở build hoặc test suite.
- **P1:** Cần chạy đối chiếu thực tế bằng `scripts/compare-word-windows.ps1` và `scripts/compare-excel-windows.ps1` trên bộ tài liệu hành chính A4 & bảng tính nghiệp vụ.
- **P2 (Phase C — PDF Conversion Pro):** Nâng cấp `convert_pdf_to_docx` (phân tích nhiều cột, heading, danh sách, bảng) và `convert_pdf_to_xlsx` (nhận diện bảng kẻ/ô gộp/số 0 đầu), tích hợp OCR offline tiếng Việt/Anh cho PDF scan.
- **P3 (Phase D — Performance & UX):** Chạy `scripts/bench-performance.ps1` đo startup/RAM/GPU FPS thực tế across DPI 100%/125%/150% và các chế độ Liquid Glass.
- **P4 (Phase E — GearAI):** Nâng cấp ngữ cảnh 4 module và preview trước khi áp dụng chỉnh sửa diện rộng.

---

## 8. Bản Build Release `GearOffice.exe` mới nhất

- **Đường dẫn:** [target/release/GearOffice.exe](file:///c:/Users/Admin/Desktop/office/target/release/GearOffice.exe)
- **Kích thước:** `117.98 MB` (`123,712,000` bytes)
- **Thời gian build + benchmark Release:** `650.66s` (`BENCH_EXIT=0`, `BUILD_EXIT=0`)
- **SHA-256:** `C0ED0AEB87694CE70A53CB6DDE6248AE6A544326FBFD8BCDA8A110FFFE4AC0CD`
- **Icon nhúng (`RT_GROUP_ICON #1`):** [GearOffice.ico](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-app/windows/GearOffice.ico) (Gear-G xanh chống răng cưa 7 lớp 16–256px)
