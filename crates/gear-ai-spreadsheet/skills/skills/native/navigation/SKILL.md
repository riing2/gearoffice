---
name: spreadsheet.navigation
description: Đi tới ô và cố định khung
execution: native
---
# Đi tới ô và cố định khung

## Khi kích hoạt
đến ô, go to, freeze panes, cố định hàng đầu, cố định cột đầu. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.navigation`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Không gửi SKILL.md này hay dữ liệu lên provider. Parse tham số bằng local resolver, thực thi native ngay sau validate/preview.
- Chính sách preview: none; undo: not_applicable.
- Tham chiếu mã nguồn hiện hữu: gear_shortcuts.rs; sheet_ui.rs; view_state.rs.

## Quy trình cụ thể
1. go_to chỉ điều hướng grid tới cell hoặc range; không đổi dữ liệu.
2. Freeze dùng tọa độ active cell/target explicit, cập nhật viewport metadata workbook nếu backend hỗ trợ.
3. Đối với freeze top row/first col sử dụng command có sẵn. Không tự đóng sidebar/chat.

## Điều kiện kiểm tra riêng
- go_to/freeze cần target_cell
- không đưa hidden/protected target ra ngoài quyền
- go_to không tăng workbook revision; freeze có thể lưu view metadata

## Mẫu báo cáo
Đã {action}; không sửa nội dung ô. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Đi tới ô H20000
- Cố định hàng đầu
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
