# Báo cáo Kiểm thử Tự động GearOffice AI (`AI_TEST_REPORT.md`)

> Kết quả chạy thực tế bằng toolchain `cargo +1.95.0 ... --offline --locked` trên Windows x64 (không sử dụng kết quả giả lập).

---

## 1. Tổng hợp Kết quả Kiểm thử Anti-Regression & AI Runtime (45 / 45 PASS đợt này; 260 / 260 toàn hệ thống)

| Hạng mục / Suite | Lệnh chạy thực tế | Kết quả | Thời gian |
| :--- | :--- | :---: | :---: |
| **AI Anti-Regression & E2E Suite (MỚI)** | `cargo +1.95.0 test --offline --locked -p ibis-doc-service --test ai_regression_suite` | **8 / 8 PASS** | 0.19s |
| **AI Action Agent Suite (`AI.md`)** | `cargo +1.95.0 test --offline --locked -p ibis-doc-service --test ai_agent_suite` | **8 / 8 PASS** | 48.41s |
| **Upgrade Suite (`upgrade.md`)** | `cargo +1.95.0 test --offline --locked -p ibis-doc-service --test upgrade_suite` | **7 / 7 PASS** | 2.97s |
| **Document Service Unit Tests** | `cargo +1.95.0 test --offline --locked -p ibis-doc-service --lib` | **3 / 3 PASS** | 0.00s |
| **Smart Document Zoom Tests** | `cargo +1.95.0 test --offline --locked -p ibis-office-base smart_zoom` | **4 / 4 PASS** | 0.00s |
| **DeepSeek Proxy & Model Tests (Node)** | `node --test server/test/ai.service.test.js server/test/models.test.js` | **15 / 15 PASS** | 0.78s |
| **GearOffice Binary Check** | `cargo +1.95.0 check --offline --locked -p ibis-office-app --bin GearOffice` | **PASS (0 lỗi)** | 44.76s |
| **MCP Server Check** | `cargo +1.95.0 check --offline --locked -p ibis-mcp` | **PASS (0 lỗi)** | — |
| **Excel/OOXML/Compat Suites (đã xác minh trước đó)** | `ibis-calc`, `ibis-ooxml`, `ibis-formats` | **215 / 215 PASS** | — |

### Các ca kiểm thử mới trong `crates/ibis-doc-service/tests/ai_regression_suite.rs` (8/8 PASS)
1. `runtime_clock_handles_normal_month_end_year_end_and_leap_year`: Kiểm chứng đồng hồ OS thật + `FixedClock` cho năm nhuận (`2024-02-29`), năm thường (`2025-02-28`), cuối tháng (`2026-04-30`), cuối năm (`2026-12-31`), định dạng ngày hành chính Nghị định 30 và 4 công cụ `system_get_current_date` / `system_get_current_time` / `system_get_timezone` / `system_get_locale` (kèm alias `system.*`).
2. `writer_partial_edit_preserves_multirun_formatting_catches_wrong_date_and_verifies_real_model`: Sửa ngày trên đoạn Word nhiều run có NBSP (`\u{00a0}`), bắt lỗi `replaced = 0`, bắt lỗi AI ghi sai ngày so với đồng hồ OS, tự sửa lại đúng ngày `30/04/2026`, giữ nguyên in đậm/nghiêng/Times New Roman/bảng biểu, và hoàn tác 1 bước Undo về đúng gốc.
3. `excel_unfenced_inline_json_executes_read_then_batch_gender_classification_and_undo`: Tái hiện đúng lỗi chuỗi JSON trần nhúng trong văn bản `{"tool":"xlsx_get_cells",...}` -> thực thi đọc -> chuyển sang `xlsx_batch_set_cells` phân loại giới tính Nam/Nữ bỏ qua dòng nhóm & dòng Tổng cộng -> xác minh trực tiếp giá trị ô & công thức `=SUM(...)` trong `Workbook` -> Undo 1 bước.
4. `excel_full_pipeline_formulas_clear_format_dedup_normalize_sort_and_large_batch`: Chuỗi đa bước xóa trùng + chuẩn hóa khoảng trắng + điền công thức cột + định dạng + xóa ô (`what: "values" -> "contents"`) + ghi tọa độ dòng `100.000`.
5. `presentation_direct_edit_verifies_live_slides_and_supports_undo`: Thêm slide + ghi chú trực tiếp, kiểm chứng `slides.len()` thực tế và Undo.
6. `completion_guard_blocks_fake_completed_and_handles_stall_unsupported_and_api_rollback`: Chặn `Completed` giả khi AI chỉ hứa suông (`Incomplete`), tự thúc đẩy khi AI dừng sau bước đọc, chặn công cụ không tồn tại (`Failed`), chặn vòng lặp đọc trùng, và rollback nguyên tử khi API lỗi HTTP 502 giữa chừng.
7. `provider_anomaly_sanitizer_and_document_scoped_multiturn_conversation`: Lọc sạch `immersive_entry_chip`, `vertexaisearch.cloud.google.com/grounding-api-redirect`, `<think>...</think>`, giữ nguyên JSON ví dụ thường, ghi nhớ hội thoại đa lượt `to_chat_messages` và cách ly tuyệt đối khi đổi tài liệu.
8. `legal_intelligence_does_not_bloat_ordinary_edits_but_activates_for_real_legal_queries`: Lệnh sửa ngày/chữ thông thường không bị nhồi công cụ `legal_*`; truy vấn pháp lý thật tự định tuyến `LegalResearch` và xác minh `110/2004/NĐ-CP` đã hết hiệu lực, thay thế bởi `30/2020/NĐ-CP`.

---

## 2. Chi tiết Các Ca Kiểm thử Nâng cấp (`upgrade_suite.rs` & `smart_zoom.rs`)

1. **`tool_call_parser_multiformat_registry_verification_and_idempotency` — PASS:**
   - Parse chính xác ` ```json` đã xác thực registry, chuỗi nhiều JSON nối tiếp (`{...}\n{...}`), Gemini `functionCall`, OpenAI `function` với `arguments` dạng chuỗi, và JSON trần; không rò rỉ JSON sau `strip_agent_blocks_for_registry`.
   - Miễn nhiễm với JSON minh họa trong văn bản thường (`{"name": "Nguyễn Văn A", "role": "Kế toán"}` không bị thực thi).
   - Bảo vệ idempotency theo `ActionId`: gọi trùng `dup-edit-001` 2 lần chỉ thực thi đúng 1 lần.
2. **`intelligence_mode_and_document_scoped_conversation_memory` — PASS:**
   - Tự định tuyến `LegalReview`, `LegalResearch`, `AdministrativeAssistant`, `DataAnalysis`.
   - `ConversationMemory` tách biệt tuyệt đối giữa `doc-A` và `doc-B` (không tràn ngữ cảnh).
3. **`privacy_pii_redaction_state_secret_blocking_and_audit_log` — PASS:**
   - Ẩn chính xác CCCD 12 số (`[CCCD_ĐÃ_ẨN]`), SĐT `09x` & `+84` (`[SĐT_ĐÃ_ẨN]`), Email (`[EMAIL_ĐÃ_ẨN]`), STK (`[TK_MST_ĐÃ_ẨN]`).
   - Không báo giả trên cụm từ thường (`"Mật độ dân số"`).
   - Chặn tuyệt đối gửi ra ngoài khi phát hiện `TỐI MẬT` hoặc khi bật `PrivacyMode::LocalOnly`; ghi `AuditLog` không chứa dữ liệu thô.
4. **`vietnam_legal_rag_hybrid_search_effective_status_and_zero_hallucination` — PASS:**
   - Tìm kiếm tiếng Việt không dấu `"the thuc van ban hanh chinh kho giay A4"` trả về đúng `30/2020/NĐ-CP` hạng #1.
   - Phát hiện `110/2004/NĐ-CP` là `HetHieuLuc` và gợi ý thay thế `30/2020/NĐ-CP`.
   - Phát hiện `80/2015/QH13` là `SuaDoiBoSung` bởi `63/2020/QH14`.
   - Mã không tồn tại `888/2099/NĐ-CP` trả về `ChuaXacMinh` kèm đúng thông báo bắt buộc `"Căn cứ pháp lý này chưa được xác minh đầy đủ."`.
   - Nạp động văn bản địa phương `15/2025/QĐ-UBND` qua JSON thành công.
5. **`administrative_formatting_rules_classification_and_safe_autofix_with_undo` — PASS:**
   - Phân loại đơn xin nghỉ phép là `DonTuCaNhan` (không ép luật hành chính nhà nước).
   - Rà soát trực tiếp `FlowDocument` phát hiện đúng: sai khổ giấy Letter != A4, sai lề trái, sai phông Calibri, trích dẫn hết hiệu lực `110/2004/NĐ-CP`, trích dẫn hợp lệ `30/2020/NĐ-CP`, trích dẫn chưa xác minh `777/2099/TT-BTC`, chỗ trống `[Cần bổ sung: ...]`.
   - Chạy `legal_autofix_formatting` chuẩn hóa A4 + lề chuẩn + Times New Roman, **giữ nguyên 100% nội dung câu chữ pháp lý** (`text_before == text_after`), và 1 lệnh `app_undo_document` hoàn tác về đúng trạng thái trước sửa.
6. **`all_24_templates_and_government_workspace_profile` — PASS:**
   - Liệt kê và khởi tạo thành công toàn bộ 24 mẫu văn bản (15 hành chính + 9 đơn từ/dân sự).
   - Cập nhật `GovernmentWorkspaceProfile` (`UBND phường Bến Nghé` / `ubnd_xa_phuong`), tự điền tên cơ quan/địa danh và giữ nguyên `[Cần bổ sung: ...]` cho số hiệu/ngày tháng.
7. **`large_dataset_100000_rows_excel_and_complex_structure_summary` — PASS:**
   - Tạo và xử lý trực tiếp **100.000 dòng** Excel + ô gộp tiêu đề + dòng `"Tổng cộng"`: `summarize_live_document` nhận diện đúng vùng gộp ô và dòng tổng; `xlsx_profile_sheet`, `xlsx_find_duplicates` (phát hiện đúng 50 dòng trùng), `xlsx_summarize_group` (4 nhóm tổng đúng 100.000 dòng) hoàn tất dưới 3 giây.
8. **`smart_zoom` (4 unit tests) — PASS:**
   - Writer mở trong dải dễ đọc `110%–135%` (mặc định `120%`), co thích ứng gọn khi mở AI Sidebar mà không cắt chữ; Spreadsheet nâng mặc định `100% -> 120%` và tôn trọng zoom tùy chỉnh (`140%`); Presentation mở Fit Slide; zoom thủ công của người dùng không bao giờ bị ghi đè.

---

## 3. Phạm vi Chưa Kiểm thử Tự động (Trung thực)

- Kết nối live SSE trực tiếp tới `https://api.2gear.me` với Access Key thực tế (cần kiểm chứng khi chạy bản `GearOffice.exe` trên môi trường có Internet và Access Key hợp lệ).
- Kiểm thử tương tác giao diện GPUI trực quan với màn hình DPI 100%/125%/150%/200% thực tế trên Windows (đã kiểm thử logic toán học DPI/viewport trong `smart_zoom` và biên dịch đầy đủ `GearOffice.exe`).
