---
name: spreadsheet.sheet_management
description: Quản lý sheet
execution: native
---
# Quản lý sheet

## Khi kích hoạt
thêm sheet, đổi tên sheet, xóa sheet, ẩn sheet, hiện sheet. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.sheet_management`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Không gửi SKILL.md này hay dữ liệu lên provider. Parse tham số bằng local resolver, thực thi native ngay sau validate/preview.
- Chính sách preview: always; undo: single_transaction.
- Tham chiếu mã nguồn hiện hữu: ibis-office-xlsx/src/sheet_transfer.rs; sheet_ui.rs.

## Quy trình cụ thể
1. Resolve target sheet theo stable ID không theo tên mơ hồ; create dùng tên explicit hoặc hệ thống sinh tên duy nhất.
2. Validate tên Excel, case-insensitive uniqueness; rename cập nhật tham chiếu và names.
3. Delete preview sheet, dữ liệu, công thức phụ thuộc, không xóa sheet cuối; hide không ẩn sheet visible cuối.
4. Move giữ sheet ID; unhide không tự reveal veryHidden sheet được bảo vệ.

## Điều kiện kiểm tra riêng
- create/rename cần name nếu không dùng UI sinh tên
- rename/delete/hide/unhide/move cần target_sheet_id
- move cần position
- không delete khi chỉ yêu cầu chuyển sheet

## Mẫu báo cáo
Đã {action} sheet {sheet_name}. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Đổi tên sheet hiện tại thành Báo cáo
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
