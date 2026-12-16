# Tích hợp vào GearOffice (baseline 368914d)

## P0 — unified native dispatch
- `crates/gear-ai-spreadsheet/src/planner.rs`: SpreadsheetFastPathResolver đang chặn duplicate/sort/filter và chỉ xử lý nhóm copy/move/convert. Thay gate tổng quát bằng resolver intent+schema; bỏ resolver song song chỉ sau test equivalence.
- `crates/ibis-doc-service/src/gear_ai/spreadsheet/mod.rs` và `crates/ibis-office-shell/src/ai_panel.rs:1407+`: hợp nhất entry. Fast path hiện có có thể rơi sang provider khi thất bại; sửa thành terminal failure/nochange/needs_input. Local commands phải chạy trước provider prompt composition/auth checks, UI composer có thể nhận lệnh local chưa có API key.
- `crates/gear-ai-spreadsheet/src/engine.rs:195+`: không fallback AI sau mutation/validation failure. Tách provider transport và native dispatch.
- `crates/gear-spreadsheet/src/commands.rs`, workbook.rs: GearCommand hiện chỉ có nhóm cell/style/size/hide. Thêm native structural operations khi tests fidelity đạt. Adapter tới SheetCommand legacy nếu cần để giữ tính năng, nhưng duy nhất authoritative state; không mirror đồng thời hai nơi.
- `crates/ibis-office-xlsx/src/dedupe_edit.rs` và `crates/ibis-doc-service/src/tools_xlsx_struct.rs`: hai đường đếm/xóa hiện có. Dùng scanner/planner chung, typed comparison, 0 duplicate là thành công. Không nối skill vào API giả chỉ vì tên tool tồn tại.
- `crates/ibis-office-shell/src/native_sheet.rs`: kiểm tra command chạy trên native cache, patch engine và save thật. Route menu/right-click/KeyTips/chat đến dispatcher dùng cùng workbook revision.

## P0 — Ctrl+F/Ctrl+H
- `ibis-office-xlsx/src/find.rs:215–255` open_sheet_find đang set sidebar_open; `ibis-office-xlsx/src/lib.rs:1317` find panel trong chain sidebar; `ibis-office-shell/src/chrome.rs:2855` AI panel được ưu tiên trước format sidebar.
- Tách FindReplaceDialog (modeless overlay, một instance mỗi workbook, không lệ thuộc sidebar_open hoặc AI render chain). Ctrl+F = OpenFind, Ctrl+H = OpenReplace; gọi select query, Escape restore grid focus; không đóng chat.
- Thiết kế Liquid Glass 460–540 px, drag, tab Tìm/Thay thế, input, options thu gọn, Previous/Next, Find All, list paginated, Replace/Replace All. Không làm hẹp grid.
- Reuse native match engine nhưng mở rộng options từ legacy nếu đã được kiểm chứng. Native backend hiện find_matching_cells so raw_value; cần kiểm tra displayed values, shared strings/formula results, wildcard, Unicode, scope. 
- Search async snapshot, cancel, revision check. Click result activate đúng sheet và scroll đến cell kể cả sheet lớn.
- GUI scenarios: AI mở, AI đóng, AI stream, focus grid/composer/dialog, switch sheet/workbook, repeat Ctrl+F, Ctrl+H, Enter, Shift+Enter, Escape, query empty, replace all preview, no results.

## Binding map
Manifest handler_id là ID canonical đề xuất, không phải tên tool hiện hành. Tạo mapping typed operator→existing handler hoặc new GearCommand.
- find/find_duplicates → native read engine / analytics; remove_duplicates → shared dedupe scan + plan + atomic commit; replace → unified matcher + batch write.
- sort/filter → sort_edit/filter + gear-spreadsheet; range_transfer/convert_type → existing fast path operators; fill/format/autofit → existing toolbar implementations through dispatcher.
- row/column, sheet, merge, validation, grouping, reconciliation và audit → existing Rust handlers nếu thực sự hỗ trợ; các phần còn thiếu giữ disabled, không expose lỗi.
- native no-provider phải dùng cùng dispatcher cả khi AI chưa khởi tạo. Reasoning skill chỉ được load khi có NeedsAI; chỉ inject skill liên quan và schema operator subset.
- Đăng ký enabled flag khi test contract pass; bản pack này đặt tất cả binding_status=requires_runtime_binding.

## Tests production phải chạy
1. Mỗi positive case + negative case trong examples và routing_cases; fixture.json là dữ liệu nhỏ synthetic. Kiểm tra nonmutation, missing field, zero provider calls, no stale retries.
2. Test schema invalid, A1 out-of-bounds, protected, hidden sheet/cells, formulas, merge/spill, sparse, leading zeros, Unicode, date/locale.
3. So sánh toolbar/KeyTips/chat: identical changeset và final workbook. Ctrl+Z/Redo và Save/Reopen GearOffice/Microsoft Excel (Windows COM hoặc GUI). Undo phải một transaction.
4. Mock provider: native operations trong no-network/no-key/quota exhausted đều 0 provider calls. Resolver ambiguous hỏi đúng fields.
5. Mock stale jobs, cancellation, switch tab, concurrent user edit, New Chat, duplicate submit; không ảnh hưởng sai workbook.
6. Benchmark Release actual end-to-end 10k, 100k và file lớn; p50/p95 scan/commit, peak RAM, input latency/frame-time, popup opening. Không suy diễn engine microbench thành GUI FPS. 
7. Báo PASS/FAIL/NOT VERIFIED riêng schema, unit, GUI, Excel roundtrip, AI provider. Không đánh dấu built từ việc copy file.

## Prompt ngắn cho Antigravity
Tích hợp GearSheet_Skills_1.0 vào crates/gear-ai-spreadsheet/skill_pack mà không đổi pack Writer. Đọc README.md, ROUTER.md, INTEGRATION.md và registry. Thực hiện P0 theo code path, dùng schema/validation/examples để sinh test; ưu tiên Remove Duplicates/Find/Replace và dispatcher. Giữ single authoritative workbook, atomic transaction và fidelity Excel, không gọi API cho native. Chỉ enable handler đã test; báo các bước thực hiện, file diff và kết quả thực tế, không tự xóa legacy hoặc đổi license.
