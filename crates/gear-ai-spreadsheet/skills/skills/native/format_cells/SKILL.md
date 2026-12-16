---
name: spreadsheet.format_cells
description: Định dạng ô và số
execution: native
---
# Định dạng ô và số

## Khi kích hoạt
định dạng ô, in đậm, căn giữa, định dạng số, wrap text. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.format_cells`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Không gửi SKILL.md này hay dữ liệu lên provider. Parse tham số bằng local resolver, thực thi native ngay sau validate/preview.
- Chính sách preview: if_scope_uncertain; undo: single_transaction.
- Tham chiếu mã nguồn hiện hữu: gear-spreadsheet GearCommand::SetCellStyle; ibis-office-xlsx toolbar.

## Quy trình cụ thể
1. Patch chỉ thuộc tính người dùng yêu cầu, không thay toàn bộ XF/style.
2. Resolve font, theme, border, number format qua style registry; giữ protection, shrink, rotation, theme/tint không liên quan.
3. Không chuyển kiểu dữ liệu khi thay number format; format Text không tự phục hồi số 0 đã mất.
4. Deduplicate style definitions và serialize styles.xml đúng; kiểm tra save hai lần.

## Điều kiện kiểm tra riêng
- không thay formula/value
- hex hợp lệ
- number format hợp lệ và giữ custom formats
- roundtrip Microsoft Excel

## Mẫu báo cáo
Đã áp dụng định dạng cho {modified_cells} ô. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- In đậm và căn giữa A1:F1
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
