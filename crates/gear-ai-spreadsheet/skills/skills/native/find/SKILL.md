---
name: spreadsheet.find
description: Tìm kiếm trong bảng tính
execution: native
---
# Tìm kiếm trong bảng tính

## Khi kích hoạt
tìm kiếm, tìm ô chứa, find, ctrl+f. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.find`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Không gửi SKILL.md này hay dữ liệu lên provider. Parse tham số bằng local resolver, thực thi native ngay sau validate/preview.
- Chính sách preview: none; undo: not_applicable.
- Tham chiếu mã nguồn hiện hữu: ibis-office-xlsx/src/find.rs; lib.rs; ibis-office-shell/src/chrome.rs; native_sheet.rs.

## Quy trình cụ thể
1. Ctrl+F mở dialog modeless độc lập, lấy focus input, giữ chat; không phụ thuộc sidebar_open. Lệnh chat có query dùng engine tìm kiếm, không bắt buộc mở dialog.
2. Scan snapshot sparse cells từ backend đang sở hữu workbook; xử lý sheet chưa activate, tùy chọn values/formulas/comments.
3. Literal và Excel wildcard là hai mode riêng; match Unicode phải giữ ánh xạ về vị trí gốc.
4. Danh sách kết quả phân trang; Next/Previous và click đưa đúng sheet/cell vào viewport; hủy query cũ khi đổi từ khóa.

## Điều kiện kiểm tra riêng
- selection scope phải có range
- không truy xuất công thức bị bảo vệ/ẩn
- query không rỗng
- result identity gồm sheet_id, row, col, revision
- Ctrl+F gọi OpenFind ngay cả khi chat xuất hiện

## Mẫu báo cáo
Tìm thấy {matches} ô; xem danh sách. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Tìm các ô chứa Giao Thủy trên sheet hiện tại
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
