---
name: spreadsheet.sort
description: Sắp xếp bản ghi
execution: native
---
# Sắp xếp bản ghi

## Khi kích hoạt
sắp xếp, sort, tăng dần, giảm dần. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.sort`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Không gửi SKILL.md này hay dữ liệu lên provider. Parse tham số bằng local resolver, thực thi native ngay sau validate/preview.
- Chính sách preview: if_scope_uncertain; undo: single_transaction.
- Tham chiếu mã nguồn hiện hữu: ibis-office-xlsx/src/sort_edit.rs; tools_xlsx.rs sort_range.

## Quy trình cụ thể
1. Xác định bảng đầy đủ, khóa nhiều cột theo thứ tự ưu tiên.
2. Stable sort với kiểu số/ngày/text đúng engine; giữ nguyên header, thứ tự khi bằng khóa.
3. Tạo permutation hàng trong vùng, di chuyển cả bản ghi và nội dung liên quan, không chỉ giá trị cột khóa.
4. Cập nhật formula references, bảng/filter và render từ backend authoritative; preview nếu scope chưa chắc.

## Điều kiện kiểm tra riêng
- khóa trong vùng và không trùng
- kiểm tra merged/protected/spill
- không trộn text ID với number bằng ép kiểu im lặng
- không xóa mất bản ghi

## Mẫu báo cáo
Đã sắp xếp {rows} bản ghi theo {keys}. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Sắp xếp A1:D50 theo cột C giảm dần, có tiêu đề
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
