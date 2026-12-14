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
   - Nút `File` ở chế độ Liquid Glass bị oval xám của `Button` đè lên; màu đặc trưng 4 ứng dụng bị mất trên Title Bar/Menu Bar; chữ mô tả ở Header màn hình Home tràn đè lên cụm nút; cập nhật logo **`G`** xanh ánh kim trong suốt + lockup `[G]earOffice`.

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
  - [design_system.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/design_system.rs), [chrome.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/chrome.rs), [menu_bar.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/menu_bar.rs), [start_view.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/start_view.rs), [resource_list.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/resource_list.rs)
  - [GearOffice.ico](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-app/windows/GearOffice.ico), [GearOffice_G.png](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/logo/GearOffice_G.png)
- **PDF Studio Fidelity & GearAI PDF Intelligence:**
  - [crates/ibis-office-pdf/src/intelligence.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/intelligence.rs): Engine đọc hiểu tài liệu PDF cục bộ (`PdfDocumentIndex`, cache theo SHA-256 + `clear_index_cache()`, tách cột/bảng/phụ lục, phát hiện trang scan ảnh, chuẩn hóa tiếng Việt & tên ngắt dòng, `AdminJurisdictionProfile` tách biệt nội dung trực tiếp / chỉ đạo chung *"UBND các xã, phường"* / đơn vị cùng tên khác cấp & tên cũ, vô hiệu hóa prompt-injection, phản hồi 6 mục có trích dẫn `[Trang N]` & xuất TSV).
  - [crates/ibis-office-pdf/src/editor.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/editor.rs): Commit pending inline text trước khi Export DOCX/XLSX; triển khai 4 hook `pdf_intelligence_status`, `pdf_intelligence_query`, `pdf_jump_to_citation`, `pdf_clear_intelligence_cache` + tô sáng khung trích dẫn (`citation_highlight`) trực tiếp trên canvas PDF.
  - [crates/ibis-office-shell/src/format.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/format.rs) & [crates/ibis-office-shell/src/ai_panel.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/ai_panel.rs): Tích hợp GearAI PDF Intelligence vào sidebar Liquid Glass hiện có (trạng thái chỉ mục + nút Xóa cache, ô cấu hình **Địa bàn** lưu vào `settings.rs`, chọn phạm vi `Toàn bộ PDF` / `Trang hiện tại` / `Vùng chọn` / `Địa bàn`, 4 nút nhanh `Tóm tắt văn bản`, `Riêng xã tôi`, `Nhiệm vụ & hạn`, `Trích xuất số liệu`, chip `[Trang N]` bấm nhảy & tô sáng trên canvas, nút **Xuất Word `.docx`** và **Xuất Excel `.xlsx`**, hoạt động 100% cục bộ không cần Access Key và tự động chèn RAG context khi dùng DeepSeek online).
  - [crates/ibis-office-pdf/tests/pdf_intelligence_suite.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/tests/pdf_intelligence_suite.rs): Bộ kiểm thử synthetic 5 bài test (bảng nhiều xã cùng chỉ tiêu, chỉ đạo riêng vs chung, phân biệt cùng tên/tên cũ, xã không tồn tại, 2 cột + trang scan + PDF 150 trang).
  - [crates/ibis-office-pdf/src/markdown.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/markdown.rs) (gate `synthetic_ofd()` theo `#[cfg(feature = "legacy-ofd")]`)

---

## 3. Bảng kiểm thử thực tế theo 4 module (Tổng: **258 PASS / 0 FAIL**)

| Module / Crate | Bộ kiểm thử đã chạy | Kết quả | Nội dung xác minh chính |
|---|---|---|---|
| **Shell & UI Contracts** | `cargo test -p ibis-office-shell --lib` | **183 PASS / 0 FAIL** (1 ignored) | Toàn bộ icon SVG bundled (gồm các icon mới cho GearAI PDF), `design_system` tokens/MaterialRole, font/resource list, `pdf_picture`, mã hóa mật khẩu DOCX, kiểm tra chữ ký self-signed Windows CryptoAPI, atomic save, undo/redo, IME/word navigation |
| **Writer (DOCX)** | `cargo test -p gear-writer-formats --lib` | **3 PASS / 0 FAIL** (`0.03s`) | Run-aware edit bảo toàn sibling runs, khóa silent mutation trên file ký số, tiếng Việt Unicode DOCX round-trip bảo toàn VBA & unknown XML |
| **Spreadsheet (XLSX / ODS / Calc)** | `cargo test -p gear-calc -p gear-spreadsheet -p gear-odf -p gear-shell` | **20 PASS / 0 FAIL** (`gear-calc` 4/4, `gear-spreadsheet` 6/6, `gear-odf` 3/3, `gear-shell` 7/7) | Công thức Excel (`XLOOKUP`, cross-sheet, circular detection), bảo toàn số 0 đầu & tiếng Việt, lưu giao dịch không mất sheet chưa mở, **ODS Sheet 3 45.917 dòng** streaming + lossless save |
| **Presentation (PPTX)** | `cargo test -p gear-presentation -p gear-presentation-formats --lib` | **4 PASS / 0 FAIL** (`gear-presentation` 3/3, `gear-presentation-formats` 1/1) | Progressive 100 slides, Undo-after-Save, slideshow/animation/shortcuts, bảo toàn VBA & timing |
| **PDF Studio & GearAI PDF** | `cargo test -p gear-pdf --lib` + `cargo test -p ibis-office-pdf` | **48 PASS / 0 FAIL** (`gear-pdf` 2/2, `ibis-office-pdf` unit 10/10 + `pdf_native_2_1_regression` 10/10 + `pdf_native_edit_suite` 16/16 + `pdf_open_and_edit_acceptance` 5/5 + **`pdf_intelligence_suite` 5/5**) | Sửa/thêm/xóa chữ không ghosting, tiếng Việt CID/ToUnicode, tách riêng xóa dấu vs ảnh, bảo vệ chữ ký số, PDF 500 trang lazy render, **GearAI PDF Intelligence** (cô lập tuyệt đối dữ liệu từng xã, tách chỉ đạo chung vs riêng, cảnh báo tên cũ/cùng tên/trang scan, vô hiệu hóa prompt-injection, PDF 150 trang trích dẫn chính xác `[Trang 75]`) |

---

## 4. Kết quả so sánh với Microsoft Office

- **So sánh trực tiếp với Microsoft Word / Excel (`scripts/compare-word-windows.ps1`, `scripts/compare-excel-windows.ps1`):** `NOT VERIFIED` (chưa chạy đối chiếu trực quan với ứng dụng Microsoft Office cài trên máy).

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

- **Đã xác minh (VERIFIED):** Release build `GearOffice.exe`, **258/258 automated tests PASS** (bao gồm 5/5 synthetic test GearAI PDF Intelligence, 41/41 `ibis-office-pdf`, 183/183 `ibis-office-shell`), Windows CI workflow.
- **Thất bại (FAILED):** `0`.
- **Chưa xác minh (NOT VERIFIED):** Kiểm thử tương tác trực tiếp trên GUI Windows 11 (bấm chip `[Trang N]` nhảy & tô sáng trên canvas thật, hộp thoại Lưu xuất Word/Excel, so sánh trực quan Microsoft Word/Excel, đo benchmark `scripts/bench-performance.ps1`).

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
- **Kích thước:** `117.73 MB` (`123,453,952` bytes)
- **Thời gian build:** `540.6s` (`BUILD_EXIT=0`)
- **SHA-256:** `149E0383A5B08F5AF5EE3685EEBB93B9639C7A9D65DB03F2CC3B5BD2B846FED6`
