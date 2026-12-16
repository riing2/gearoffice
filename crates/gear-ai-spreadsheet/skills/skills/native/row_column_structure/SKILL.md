---
name: spreadsheet.row_column_structure
description: Thao tác hàng/cột cấu trúc
execution: native
---
# Thao tác hàng/cột cấu trúc

## Khi kích hoạt
thêm hàng, xóa hàng, chèn cột, xóa cột, ẩn cột, hiện cột. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.row_column_structure`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Không gửi SKILL.md này hay dữ liệu lên provider. Parse tham số bằng local resolver, thực thi native ngay sau validate/preview.
- Chính sách preview: always; undo: single_transaction.
- Tham chiếu mã nguồn hiện hữu: gear-spreadsheet/src/transform.rs; ibis-office-xlsx sheet commands.

## Quy trình cụ thể
1. Chuyển chỉ số 1-based sang engine exact một lần; kiểm tra giới hạn hàng và cột.
2. insert/delete là phép transform cấu trúc toàn sheet; preview nội dung, biểu đồ, định nghĩa tên, data validation, table, filter, formula reference bị ảnh hưởng.
3. hide/unhide chỉ thay visibility metadata và không xóa dữ liệu. Preserve outline/filter state.
4. Nếu transform engine chưa hỗ trợ metadata liên quan, không thực thi một phần.

## Điều kiện kiểm tra riêng
- column max 16384, row max 1048576, start+count-1 không vượt
- không xóa dữ liệu ngoài transform được yêu cầu
- cross-sheet references được cập nhật
- undo phục hồi cấu trúc

## Mẫu báo cáo
Đã {action} {count} {axis}. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Chèn 2 hàng trước hàng 5
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
