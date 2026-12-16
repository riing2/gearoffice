---
name: spreadsheet.clear_cells
description: Xóa nội dung hoặc định dạng
execution: native
---
# Xóa nội dung hoặc định dạng

## Khi kích hoạt
xóa nội dung, clear contents, xóa định dạng, clear all. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.clear_cells`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Không gửi SKILL.md này hay dữ liệu lên provider. Parse tham số bằng local resolver, thực thi native ngay sau validate/preview.
- Chính sách preview: always; undo: single_transaction.
- Tham chiếu mã nguồn hiện hữu: GearCommand::ClearRange; cell_edit.rs.

## Quy trình cụ thể
1. Phân biệt Delete/clear contents với xóa hàng cấu trúc. Clear formats giữ values/formulas. Clear contents giữ style. Clear all phải định nghĩa rõ metadata nào bị xóa và preview.
2. Snapshot populated cells, tránh enumerate vùng trống full-column; cảnh báo ô công thức và vùng protected/spill.
3. Commit một lần, giữ dữ liệu ngoài phạm vi, cập nhật calculation dependencies.

## Điều kiện kiểm tra riêng
- không delete rows bằng clear
- xóa cả sheet cần explicit range/preview
- no-op không undo

## Mẫu báo cáo
Đã xóa {modified_cells} ô theo mode {mode}. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Xóa nội dung trong B2:B50, giữ định dạng
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
