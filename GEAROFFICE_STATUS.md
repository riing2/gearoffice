# GEAROFFICE STATUS (SINGLE LIVING REPORT)

- **Last Updated:** 2026-12-15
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
- **GearAI Chat v2 Architecture & Non-Destructive Streaming (`5/5 PASS`):**
  - **Modular `gear-ai-ui`:** [ids.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-ai-ui/src/ids.rs) (`DocumentId`, `TurnId`, `MessageId`, `StepId`), [timeline.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-ai-ui/src/timeline.rs) (`AgentTimeline` + dedup `executed_action_ids`), [streaming.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-ai-ui/src/streaming.rs) (`StreamDeltaFilter` 3 luồng độc lập + `FrameDeltaBatcher`), [markdown.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-ai-ui/src/markdown.rs) (`IncrementalMarkdownCache`), [store.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-ai-ui/src/store.rs) (`ChatStore` event reducer cô lập theo `DocumentId`), [chat_v2_acceptance.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-ai-ui/tests/chat_v2_acceptance.rs) (**3/3 PASS**: 12-step mock provider giữ nguyên text từ step 3→12 & không replay tool, 50k chars incremental markdown + scroll-up lock, chuyển tab giữa stream 0 rò rỉ + giữ text khi cancel/error) + `ui_isolation` (**2/2 PASS**).
  - **Shell integration ([ai_panel.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/ai_panel.rs), [ibis-office-shell/Cargo.toml](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/Cargo.toml)):** Gỡ bỏ hoàn toàn timer gõ chữ `16ms` và đoạn `msg.text.clear(); msg.revealed_chars = 0;` ở bước mới; không ghi đè `msg.text = clean_copy`; ánh xạ đích theo `message_for_doc_mut(&doc_id, ...)` chống rò rỉ chéo tab; bubble Liquid Glass 1 lớp hai chiều kèm animation vào 150ms (`translateY 10px → 0 + opacity 0 → 1`, tôn trọng Reduce Motion, không animate lại tin cũ) và nút `↓ Về tin nhắn mới` khi user cuộn lên đọc. Đã biên dịch sạch (`cargo check -p ibis-office-app --bin GearOffice` exit 0); tương tác GUI thực tế trên Windows: `NOT VERIFIED`.
- **GearShortcuts 1.0 — Excel KeyTips Engine & Windows Direct Shortcuts (`3/3 PASS` unit + `cargo check` PASS):**
  - **KeyTips Engine & Catalog ([shortcuts.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/shortcuts.rs)):** State machine `KeyTipState` (bấm `Alt` hoặc `Alt+H`/`Alt+A`/`Alt+W` trong Bảng tính → nhập tuần tự không cần giữ `Alt`, `Esc` lùi từng bước / thoát, phím sai tự reset, bỏ qua ngoài Workbook), danh mục 37 chuỗi KeyTips P0/P1 & 30+ phím tắt trực tiếp Excel Windows (`search_shortcuts()`).
  - **Context-Safe Routing & Liquid Glass KeyTips Overlay ([bar_keys.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/bar_keys.rs), [editor.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/editor.rs), [format.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/format.rs)):** `Alt+H` trong Bảng tính mở Home KeyTips (không mở Help); tự động chặn phím tắt Excel khi đang gõ trong GearAI, hộp thoại, tìm kiếm hoặc ô đang sửa (`shortcuts_suppressed_by_input`); tự reset KeyTips khi đổi sheet (`select_slide`), tải tài liệu mới (`load`) hoặc mất focus cửa sổ; thanh overlay Liquid Glass hiển thị breadcrumb + chip phím bấm trực tiếp + `Esc Quay lại`; `F12` → `Save As`.
  - **Real Engine Command Dispatcher ([gear_shortcuts.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-xlsx/src/gear_shortcuts.rs), [ibis-office-xlsx/src/lib.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-xlsx/src/lib.rs)):** Nối toàn bộ 37 lệnh KeyTips P0/P1 + các phím tắt trực tiếp (`Ctrl+1`, `Ctrl+5`, `Ctrl+Shift+1..7`, `Ctrl+H`, `Ctrl+E`, `Ctrl+T`, `Ctrl+Shift+L`, `Ctrl+Space`, `Shift+Space`, `Ctrl+9/0`, `Ctrl+Shift+9/0`, `Alt+=` → `auto_function("SUM")`, `Shift+F11`, `F9`) trực tiếp vào lệnh engine thật của `ibis-office-xlsx` có Undo/Redo & lưu XLSX.
  - **Settings > Phím tắt ([settings_dialog.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/settings_dialog.rs)):** Bổ sung mục **Phím tắt** trong Cài đặt có ô tìm kiếm và lọc theo nhóm chức năng.
- **Performance Hotfix P0/P1 (`ded0c84` — PDF Tool-Switch Crash, PDF Bitmap Scroll Pipeline & Word Long-Selection Formatting):**
  - **P0 — Fix PDF crash khi chuyển công cụ ([ibis-office-pdf/src/editor.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/editor.rs), [engine.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/engine.rs), [lib.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/lib.rs)):**
    - Hợp nhất 5 công cụ (`Select` / `EditText` / `AddText` / `EraseText` / `MoveImage`) vào lệnh duy nhất `set_active_pdf_tool()` — chỉ đổi trạng thái công cụ & focus, tuyệt đối không parse PDF hay phân tích trang trong click/paint; gỡ bỏ hoàn toàn nhánh phân tích đồng bộ `extract_page_stream_info_from_bytes` khỏi vòng lặp paint (`editor.rs:1450–1466`) và khỏi 3 điểm click.
    - Tách phân tích trang sang worker `GearScheduler` `P1ActiveDocument` bọc `catch_unwind` + `lock_recover` (thứ tự khóa nhất quán `viewer → session → ui`), tái sử dụng `ViewerSource::Pdf(container)` + `PageInfo` (không copy toàn bộ bytes PDF mỗi trang), dùng `PageAnalysisState` (`Idle / Loading / Ready / Error`) và cache theo `(document_id, page_index, revision)` (tự hủy kết quả cũ khi đổi tab/đóng file/sửa). Phản hồi nhẹ `"Đang chuẩn bị trang N…"` khi chưa sẵn sàng, không khóa UI.
  - **P0 — Fix PDF Scroll Render Pipeline ([ibis-office-pdf/src/render.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/render.rs), [lib.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/lib.rs), [editor.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/editor.rs)):**
    - Tách **Viewer Render Layer** (`rasterize_page_scene_to_image` chạy ngoài UI thread qua `tiny-skia` → `Arc<RenderImage>`, vẽ 1 GPU textured quad/trang khi cuộn, giữ ảnh scale cũ khi zoom để không nhấp nháy trắng) và **Editor Interaction Layer** (selection/handles/citation vẽ riêng phía trên, chỉ invalidate trang thật sự bị sửa).
    - Giới hạn RAM/VRAM theo byte (`MAX_SCENE_CACHE_BYTES = 64 MB`, `MAX_BITMAP_CACHE_BYTES = 96 MB`) thay vì chỉ LRU 24 trang; cache prefix heights `ensure_page_tops()` (`O(1)` mỗi frame); thay one-shot `on_next_frame` bằng kênh thông báo event-driven `futures::channel::mpsc` (`PdfWorkerEvent`).
  - **P1 — Word độ trễ định dạng đoạn dài ([ibis-office-docx/src/text_format.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-docx/src/text_format.rs), [editing.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-docx/src/editing.rs)):**
    - Bỏ clone `doc.styles` trên mỗi click, xử lý in-place không gọi `split_off_runs` cho các đoạn chọn trọn (99% đoạn trong vùng chọn 1k–50k ký tự), bỏ `resolve`/`normalize` trên đoạn không đổi, và thêm `run_flow_format_only()` bỏ qua quét `marked()/remove_orphans()` toàn tài liệu cho transaction định dạng thuần (giữ 1 bước Undo, Track Changes, bảng, ảnh, selection & scroll).
  - **Kết quả kiểm thử Release (`--release`):**
    - [perf_hotfix_p0_suite.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/tests/perf_hotfix_p0_suite.rs) (**2/2 PASS**, `0.34s`): 150p PDF — **100× đổi công cụ = `0 µs`** (`< 0.001 ms/click`, mục tiêu `< 50 ms`), `10,000× ensure_page_tops = 0.026 ms`, off-thread `tiny-skia` raster `P50 = 5.91 ms / P95 = 7.02 ms`, RAM `scenes = 7.85 MB (≤ 64 MB)`, `bitmaps = 76.45 MB (≤ 96 MB)`.
    - [word_format_perf_p1_suite.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-docx/tests/word_format_perf_p1_suite.rs) (**1/1 PASS**, `0.02s`): Bold+Italic+Color+Font+Size trên **1k / 10k / 50k ký tự**: `0.123 → 0.034 ms` (3.6×), `0.128 → 0.098 ms`, `0.539 → 0.481 ms`, kèm Undo 1 bước + lưu/mở lại DOCX thành công.
    - **Kiểm thử GUI 60 FPS trực tiếp trên cửa sổ Windows Release (`GearOffice.exe` thực tế, PDF scan/bảng/ảnh 100–300 trang, mở lại trên Microsoft Word desktop):** `NOT VERIFIED` (chỉ mới xác minh bằng Release test suites headless + `cargo check`).
- **Stability & Fidelity Hardening (`d9d42a0` — PDF Render Fidelity, GearAI Document Isolation & Excel Toolbar Polish):**
  - **P0 — PDF Render Fidelity ([ibis-office-pdf/src/render.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/render.rs#L94-L420), [lib.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/lib.rs#L110-L855), [editor.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/editor.rs#L1720-L1855)):**
    - `RasterizedPageBitmap` nay lưu trực tiếp `fallback_text_runs: Arc<Vec<(Option<PdfRect>, DisplayCmd)>>` gắn liền vòng đời bitmap (kể cả khi `scene_cache` evict trang cũ sau 30–300 trang, không bao giờ mất chữ).
    - Xử lý đầy đủ clipping stack (`PushClip` / `PopClip` + giao `SetClipRect`), transparency group (`PushTransparencyGroup` / `PopTransparencyGroup` qua offscreen `tiny_skia::Pixmap` stack + alpha blending), và tự động trả `None` (fallback chính xác sang vector renderer) nếu có lớp vector/ảnh vẽ đè sau fallback text run hoặc text nằm trong transparency group.
    - Bổ sung `document_id` trên `PdfViewerState` và `insert_cached_scene_checked` / `insert_cached_bitmap_checked`: mọi worker đều xác thực `(document_id, page_index, revision, zoom, dpi)` trước khi ghi, không để worker cũ/chậm ghi đè trang vừa sửa hoặc texture độ phân giải mới.
  - **P0 — GearAI Document Isolation ([ibis-office-shell/src/ai_panel.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/ai_panel.rs#L2031-L3150)):**
    - Xóa sạch 100% lệnh truy cập chỉ số `ai.messages.get_mut(reply_index)` (chuyển toàn bộ `StreamEvent::Command`, `Unauthorized`, lỗi mạng/quota, unsupported tool, duplicate-read stop, consecutive errors, guard error, completion, `ai_apply_response_actions`, `ai_animate_word_edits` sang `ai.message_for_doc_mut(&turn_doc_id, reply_index)` + `ai.chat_store.reduce(...)` theo `DocumentId + TurnId`).
    - Khóa mọi thao tác chỉnh sửa tài liệu (`ai_execute_tool_batch`, `commit_gesture`/`rollback_gesture`, `ai_apply_response_actions`, `ai_animate_word_edits`) bằng `active_document_id == turn_doc_id` — tuyệt đối không ghi lệnh vào tài liệu B khi người dùng chuyển tab từ A sang B.
    - Bỏ `ai.messages.truncate(reply_index)` và không ghi đè `msg.text` trên lỗi/hủy/hết phiên để không làm mất nội dung đã hiển thị.
  - **P1 — Excel Toolbar Polish ([ibis-office-shell/src/chrome.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/chrome.rs#L3955-L4100), [format_color_fill_nobar.svg](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/icons/material/format_color_fill_nobar.svg), [border_color_nobar.svg](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/icons/material/border_color_nobar.svg)):**
    - Loại bỏ vạch tĩnh thừa trong icon `format_color_fill` và `border_color` khi đã có color bar động — cả 3 nút Màu nền / Màu chữ / Màu đường viền chỉ hiển thị đúng **1 vạch màu hiện hành**.
    - Đồng bộ nút split-button (`Underline` và các nút màu) sang dùng chung `NestedCapsuleTokens` (`inner_radius`, `control_height`, `selected_bg`, `selected_border`, `fg_selected`) như `Bold` và `Italic` (bỏ nền vuông xám ở `Underline`, hover không ghi đè selected state, đồng bộ Light/Dark).
  - **Kết quả kiểm thử nghiệm thu:**
    - `perf_hotfix_p0_suite` (Release): **3/3 PASS** (`0.33s`) — 300p PDF eviction giữ chữ, clipping + transparency + z-order fallback, `(doc_id, rev, zoom, dpi)` staleness guard, RAM `scenes=7.85 MB / bitmaps=76.45 MB`.
    - `gear-ai-ui`: **5/5 PASS** (`0.00s`) — A/B tab switch 0 rò rỉ, 12-step, cancel/error giữ text, dedup tool.
    - `ibis-office-shell::icons::bundled_icons_tests`: **1/1 PASS** (`format_color_fill_nobar` & `border_color_nobar` hợp lệ).
    - `cargo check -p ibis-office-app --bin GearOffice`: **PASS (0 errors)**.
    - **Kiểm thử GUI tương tác trực tiếp trên cửa sổ Windows Release `GearOffice.exe`** (so sánh ảnh render PDF, click 5 công cụ 100 lần trên GUI, FPS/VRAM thực tế, bật/tắt B/I/U Light/Dark trực quan): **`NOT VERIFIED`**.
- **GearPDF Cache Hotfix 1.2 (`d8cc8c3` — Live Viewport Generation & Non-Looping Fallback Status):**
  - **Fix Stale Zoom Worker ([ibis-office-pdf/src/lib.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/lib.rs#L755-L935), [render.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/render.rs#L94-L120), [editor.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/editor.rs#L1640-L1855)):** Lưu `active_scale_pct`, `active_dpi_pct` và `viewport_generation` trực tiếp trên `PdfViewerState` qua `sync_viewport_target()`. `insert_cached_bitmap_checked()` so sánh với trạng thái viewport hiện hành (không dùng scale/DPI cũ worker capture), từ chối ghi đè texture đúng zoom hoặc generation mới hơn; worker cũng thoát sớm trước khi raster nếu viewport đã đổi.
  - **Fix Fallback Render Loop ([ibis-office-pdf/src/lib.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/lib.rs#L80-L100), [editor.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/editor.rs#L1690-L1855)):** Bổ sung `PageRenderStatus` (`Pending { generation }`, `Ready`, `Unsupported { revision }`, `Failed { revision, attempts, next_retry_at }`). Trang `Unsupported` chuyển sang vector renderer chính xác và không bao giờ enqueue raster lặp lại cho tới khi `revision` đổi; lỗi tạm thời retry tối đa 3 lần theo backoff `250ms → 500ms → 1000ms`; chỉ phát `PdfWorkerEvent::PageBitmapReady` khi trạng thái thật sự đổi.
  - **Kết quả kiểm thử Release ([perf_hotfix_p0_suite.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/tests/perf_hotfix_p0_suite.rs)):** **4/4 PASS** (`0.33s`) — `pdf_cache_hotfix_1_2_zoom_race_and_unsupported_1000x_no_loop` xác nhận zoom race `100% → 150% → 200% → 100%` (worker 100%/150% hoàn thành sau 200% bị loại bỏ), trang `Unsupported` paint 1.000 lần chỉ tạo đúng **1 task**, backoff + giới hạn 3 lần thử lại, và reset sạch khi `revision` tăng. Kiểm thử FPS/CPU/RAM trực tiếp trên GUI Windows Release: **`NOT VERIFIED`**.
- **GearPDF Editor Regression Hotfix (`3dad9b3` — Khôi phục chỉnh sửa 1-click & Merge Edit Layer):**
  - **`engine.rs` ([crates/ibis-office-pdf/src/engine.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/engine.rs#L503-L990)):** Thêm `PageEditLayer::analyzed: bool` (không coi layer tạm từ `AddText` là `Ready`), nâng cấp `PageAnalysisState::Loading { revision, request_id }` (tự phục hồi về `Idle` nếu `revision` đổi khi sửa trang khác, không bao giờ kẹt `Loading`), bổ sung `merge_analyzed_layer()` gộp kết quả phân tích với text/ảnh/hình đã thêm mới mà không ghi đè hay mất Undo, và `clear_loading_if_matching()` dọn sạch khi hủy/panic.
  - **`editor.rs` ([crates/ibis-office-pdf/src/editor.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-pdf/src/editor.rs#L74-L450)):** Khi chọn `EditText`/`EraseText`/`MoveImage`, tự động pre-warm trang đang hiển thị bằng worker `P1ActiveDocument` (0 parse trên UI thread); thêm `PendingEditIntent` lưu `(interaction_id, doc_id, rev, page, tool, x, y, mouse_still_down)` nếu người dùng click khi trang đang `Loading`, và tự mở editor ngay khi worker báo `EditLayerReady` (không cần click lần 2); hủy intent xóa/drag ngay khi nhả chuột, bấm `Esc`, đổi tool hoặc đổi tab.
  - **Kết quả kiểm thử:** `perf_hotfix_p0_suite` (Release) **4/4 PASS** (gồm AddText trước phân tích + merge + sửa trang A khi trang B đang Loading + cancel cleanup). Build `target\release\GearOffice.exe` bị khóa file (`os error 5`) do `GearOffice.exe` đang mở; kiểm thử GUI thật trên `GearOffice.exe`: **`NOT VERIFIED`**.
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
| **GearAI Chat v2** | `cargo test -p gear-ai-ui` | **5 PASS / 0 FAIL** (`chat_v2_acceptance` 3/3 + `ui_isolation` 2/2) | Mock provider 12 bước không mất chữ bước 3→12 & không replay tool, 50k ký tự incremental markdown + khóa cuộn ngược, đổi tab giữa stream 0 rò rỉ + giữ text khi cancel/error |
| **GearShortcuts 1.0** | `cargo test -p ibis-office-shell --lib shortcuts` + `cargo check -p ibis-office-app --bin GearOffice` | **3 PASS / 0 FAIL** + compile **0 errors** | State machine `KeyTipState` cho 37 chuỗi Excel P0/P1 (`Alt H O I` … `Alt W F C`), `Esc` lùi/thoát, phím sai tự reset, cô lập ngoài Workbook, nối lệnh engine thật trong `ibis-office-xlsx` |

### 3.1. Ma trận kiểm chứng GearShortcuts 1.0 (Spreadsheet — Microsoft Excel Windows)

> **Quy ước trạng thái:** `PASS (Unit + Wired)` = đã qua unit test state machine & biên dịch nối lệnh engine thật; `NOT VERIFIED (GUI)` = chưa bấm phím trực tiếp trên cửa sổ Windows `GearOffice.exe` trong phiên này.

| Nhóm | Phím tắt / Chuỗi KeyTips | Lệnh Engine thật (`ibis-office-xlsx` / `shell`) | Trạng thái |
|---|---|---|---|
| **P0 Định dạng & Bố cục** | `Alt H O I`, `Alt H O A`, `Alt H O W`, `Alt H O H`, `Alt H O R` | `fit_selected(Columns/Rows)`, `open_column_width_panel`, `open_row_height_panel`, `begin_sheet_rename` | **PASS (Unit + Wired)** / GUI `NOT VERIFIED` |
| **P0 Định dạng & Bố cục** | `Alt H W`, `Alt H M C`, `Alt H M U` | `format_cells(Wrap)`, `merge_cells`, `unmerge_cells` | **PASS (Unit + Wired)** / GUI `NOT VERIFIED` |
| **P0 Định dạng & Bố cục** | `Alt H A L/C/R/T/M/B` | `format_cells(Align / VerticalAlign)` | **PASS (Unit + Wired)** / GUI `NOT VERIFIED` |
| **P0 Định dạng & Bố cục** | `Alt H H`, `Alt H F C`, `Alt H B A/N/O` | `open_cell_format(Fill/Font)`, `set_borders(All/None/Outer)` | **PASS (Unit + Wired)** / GUI `NOT VERIFIED` |
| **P0 Chỉnh sửa dữ liệu** | `Alt H I R/C`, `Alt H D R/C` | `insert_lines(Rows/Columns)`, `delete_lines(Rows/Columns)` | **PASS (Unit + Wired)** / GUI `NOT VERIFIED` |
| **P0 Chỉnh sửa dữ liệu** | `Alt H E A/F/C`, `Alt H V V/T/F` | `clear_all_cells`, `clear_cell_formats`, `clear_selected_cells`, `paste_special(Values/Formats/Formulas)` | **PASS (Unit + Wired)** / GUI `NOT VERIFIED` |
| **P1 Dữ liệu & Hiển thị** | `Alt A S A/D`, `Alt A T`, `Alt A M`, `Alt A E` | `sort_by_selected_column`, `toggle_auto_filter`, `open_dedupe_panel`, `open_text_columns_panel` | **PASS (Unit + Wired)** / GUI `NOT VERIFIED` |
| **P1 Dữ liệu & Hiển thị** | `Alt W F F/R/C` | `toggle_freeze`, `freeze_top_row`, `freeze_first_column` | **PASS (Unit + Wired)** / GUI `NOT VERIFIED` |
| **Trực tiếp — Tệp & Sửa** | `Ctrl+S`, `Ctrl+Shift+S`, `F12`, `Ctrl+Z`, `Ctrl+Y`, `Ctrl+F`, `Ctrl+H`, `F2`, `F4`, `Alt+Enter`, `Ctrl+D`, `Ctrl+R`, `Ctrl+E`, `Ctrl+T`, `Ctrl+Shift+L` | `Save`, `SaveAs`, `Undo/Redo`, `OpenSheetFind`, `EditCell`, `CycleReference`, `CellLineBreak`, `FillDown/Right`, `FlashFill`, `InsertTable`, `ToggleFilter` | **PASS (Wired + Compile)** / GUI `NOT VERIFIED` |
| **Trực tiếp — Định dạng** | `Ctrl+1`, `Ctrl+B/I/U`, `Ctrl+5`, `Ctrl+Shift+1..7` | `open_cell_format`, `CellBold/Italic/Underline`, `format_cells(Strikethrough / NumberFormat)` | **PASS (Wired + Compile)** / GUI `NOT VERIFIED` |
| **Trực tiếp — Điều hướng & Công thức** | `Ctrl+Space`, `Shift+Space`, `Ctrl+Home/End`, `Ctrl+Arrow`, `Ctrl+PageUp/Down`, `Ctrl+9/0`, `Ctrl+Shift+9/0`, `Alt+=`, `F9`, `Shift+F11` | `select_selection_lines`, `SelectFirst/LastCell`, `Jump`, `Next/PreviousSheet`, `hide_lines`, `auto_function("SUM")`, `sync_and_recalc_native_session`, `insert_sheet` | **PASS (Wired + Compile)** / GUI `NOT VERIFIED` |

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

---

## 9. GearAI Writer — Trợ lý Văn bản Hành chính Việt Nam (2026-12-15)

- **Phạm vi:** Chỉ nâng cấp GearAI Writer (`gear-ai`, `gear-ai-writer`, `ibis-doc-service`, luồng Word trong `ibis-office-shell/src/ai_panel.rs`). Không thay đổi AI Excel hoặc AI PDF.
- **Thay đổi chính:**
  1. **Final Draft → Atomic Render** ([ai_panel.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/ai_panel.rs)): Loại bỏ hoàn toàn vòng lặp ghi từng đoạn/gõ chữ trực tiếp vào `FlowDocument` đang mở (`ai_animate_word_edits`), thay bằng `ai_commit_word_draft_atomic()` — dựng bố cục + chạy Quality Gate trong bộ nhớ nháp, kiểm tra `(active_document_id, undo_len)` trước khi ghi một lần duy nhất (1 bước `Ctrl+Z` Undo + xem trước `Chưa sửa` ⇄ `Đã sửa`). Khi còn placeholder/thông tin thiếu (`missing_items`), gắn nhãn `"Cần bổ sung"` kèm checklist thay vì báo `"Hoàn thành"`.
  2. **Legal Intelligence Engine** ([kb.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-ai/src/legal/kb.rs), [rules.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-doc-service/src/legal/rules.rs)): Bổ sung metadata đầy đủ cho **Luật Tổ chức chính quyền địa phương số 72/2025/QH15** (còn hiệu lực, thay thế `65/2025/QH15` và `77/2015/QH13`), **Luật Thực hiện dân chủ ở cơ sở số 10/2022/QH15**, **Luật Trưng cầu ý dân số 96/2015/QH13** (cảnh báo phạm vi cấp quốc gia), và quy tắc kiểm chứng dùng chung `inspect_legal_basis_compliance()` phát hiện luật hết hiệu lực (`LEG-CITATION-EXPIRED`), chèn nhầm `30/2020/NĐ-CP` vào `Căn cứ` nội dung (`LEG-ND30-SUBSTANTIVE-MISUSE`), và nhầm `"trưng cầu ý dân"` ở cấp xã (`LEG-REFERENDUM-SCOPE-MISMATCH`).
  3. **Administrative Template Engine & Quality Gate** ([admin_templates.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-doc-service/src/admin_templates.rs), [structured_doc.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-doc-service/src/structured_doc.rs), [prompts.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-ai-writer/src/prompts.rs)): Nâng cấp mẫu **Tờ trình** (Mẫu 1.4 Phụ lục III NĐ 30/2020/NĐ-CP) với đầu trang 2 cột, `TỜ TRÌNH` in hoa đậm căn giữa + trích yếu riêng, `Kính gửi:`, từng dòng `Căn cứ ...;` nghiêng riêng (chỉ dẫn `72/2025/QH15`, `10/2022/QH15`, không chèn `65/2025/QH15` hay `30/2020/NĐ-CP`), mục `I, II, III` đậm phân cấp rõ ràng; tích hợp Quality Gate kiểm tra pháp lý, placeholder (`missing_items`) và bảo toàn số liệu gốc.
- **Kết quả kiểm thử:**
  - `cargo test -p ibis-doc-service --test vn_admin_templates_suite`: **8/8 PASS** (gồm `giao_thuy_proposal_acceptance_test` lưu/mở lại DOCX thực tế và `legal_quality_gate_blocks_repealed_nd30_and_referendum_misuse`).
  - `cargo test -p gear-ai-writer`: **3/3 PASS**.
  - `cargo test -p gear-ai-ui`: **9/9 PASS** (gồm `writer_chat_ui_suite` 4/4: stream 12 bước không mất chữ, 50.000 ký tự Markdown cache, cách ly tab/hủy/lỗi mạng-token, tiến độ 5 bước không giả lập).
  - `cargo test -p ibis-office-shell --lib bundled_icons_tests`: **PASS**.
  - `cargo check -p ibis-office-app --bin GearOffice`: **PASS**.
  - Thiết kế lại Sidebar GearAI Writer ([ai_panel.rs](file:///c:/Users/Admin/Desktop/office/crates/ibis-office-shell/src/ai_panel.rs), [timeline.rs](file:///c:/Users/Admin/Desktop/office/crates/gear-ai-ui/src/timeline.rs)): Header gọn 48–52 dp (`✦ GearAI Writer` + chip cơ quan & `NĐ30` + menu `⋯` chứa Basic/VIP/ProMax, Cơ quan, mẫu hành chính, API), Empty state gọn 4 gợi ý (ẩn ngay khi có tin nhắn), bubble kiểu iMessage/ChatGPT (user kính xanh cyan bên phải ≤85%, AI kính trắng/xám bên trái ≤92%, animation 160ms fade-in + translateY 8px tôn trọng Reduce Motion), ba chấm chờ `•••`, thẻ tiến độ 5 bước thật có thanh tiến độ & thu gọn/mở rộng, nút `Tiếp tục` khi hủy/lỗi mạng/hết token, và composer cố định đáy (`[📎] [Văn bản đang mở] Hỏi GearAI… [↑]`).
  - Kiểm thử GUI Windows Release thực tế (đo 60 FPS, đối chiếu trực quan ảnh concept, resize/DPI 100-150%, Light/Dark live): **NOT VERIFIED**.
