---
name: spreadsheet.replace
description: Tìm và thay thế nội dung
execution: native
---
# Tìm và thay thế nội dung

## Khi kích hoạt
thay thế, tìm và thay, replace all, ctrl+h. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.replace`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Không gửi SKILL.md này hay dữ liệu lên provider. Parse tham số bằng local resolver, thực thi native ngay sau validate/preview.
- Chính sách preview: always; undo: single_transaction.
- Tham chiếu mã nguồn hiện hữu: find.rs replacement_in_sheet; tools_xlsx_struct.rs; native GearCommand.

## Quy trình cụ thể
1. Ctrl+H mở đúng tab Replace trong cùng dialog modeless. Find và Replace dùng chung matcher nhưng comments chỉ đọc cho tới khi backend hỗ trợ sửa có chủ đích.
2. Tạo danh sách patch dựa trên revision, cho xem số ô và ví dụ trước/sau.
3. Giữ kiểu cell, style và formula; mặc định không thay công thức khi look_in=values. Không biến ô text thành công thức vì chuỗi mới bắt đầu bằng dấu =.
4. Apply một transaction, chỉ trên kết quả đã preview; nếu thay formula thì parse/validate qua GearCalc.

## Điều kiện kiểm tra riêng
- selection scope cần range
- replace comments unsupported nếu chưa có handler
- match_case và Unicode đúng; không cắt UTF-8 bằng byte offset đã lowercase
- 0 matches là NoChange
- giữ style và bảo vệ

## Mẫu báo cáo
Đã thay {modified_cells} ô trong {scope}. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Thay tất cả Giao Thủy thành Minh An trong sheet hiện tại, chỉ giá trị
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
