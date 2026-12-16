---
name: spreadsheet.reconcile_exact
description: Đối chiếu chính xác giữa hai bảng
execution: native
---
# Đối chiếu chính xác giữa hai bảng

## Khi kích hoạt
đối chiếu theo mã, so khớp chính xác, so sánh hai danh sách. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.reconcile_exact`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Không gửi SKILL.md này hay dữ liệu lên provider. Parse tham số bằng local resolver, thực thi native ngay sau validate/preview.
- Chính sách preview: none; undo: not_applicable.
- Tham chiếu mã nguồn hiện hữu: tools_xlsx_analytics.rs xlsx_reconcile_records.

## Quy trình cụ thể
1. Lập hash index theo tuple khóa, tách matched one-to-one, missing left/right, duplicate/ambiguous keys.
2. Không ghép bản ghi many-to-many thành kết quả tưởng như chính xác; trả nhóm cần xử lý riêng.
3. So sánh các cặp cột explicit, không tự ép mã sang số hoặc loại bỏ dấu.
4. Báo chênh lệch địa chỉ, giá trị và counts; không ghi hoặc hợp nhất dữ liệu.

## Điều kiện kiểm tra riêng
- key arrays cùng độ dài
- cột trong mỗi phạm vi
- sheet_id resolve đúng
- mã nhạy cảm chỉ hiển thị tối thiểu

## Mẫu báo cáo
{matched} khớp, {left_only} thiếu bên phải, {right_only} thiếu bên trái, {ambiguous} cần kiểm tra. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Đối chiếu A1:D100 với A1:D120 ở sheet đối chiếu theo mã A, so sánh cột D
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
