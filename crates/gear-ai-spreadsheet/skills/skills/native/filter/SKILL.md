---
name: spreadsheet.filter
description: Lọc dữ liệu chính xác
execution: native
---
# Lọc dữ liệu chính xác

## Khi kích hoạt
lọc dữ liệu, lọc theo, bật lọc, xóa bộ lọc, filter. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.filter`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Không gửi SKILL.md này hay dữ liệu lên provider. Parse tham số bằng local resolver, thực thi native ngay sau validate/preview.
- Chính sách preview: if_scope_uncertain; undo: single_transaction.
- Tham chiếu mã nguồn hiện hữu: ibis-office-xlsx/src/filter.rs; advanced_ops.rs evaluate_autofilter_hidden_rows.

## Quy trình cụ thể
1. Resolve range có header; filter không xóa row.
2. So sánh typed theo cột, kiểm tra operator/value tương thích; AND/OR chỉ khi backend biểu diễn đúng.
3. Áp dụng trạng thái lọc, phân biệt rows ẩn thủ công với rows ẩn do filter; clear không tự unhide row thủ công.

## Điều kiện kiểm tra riêng
- apply có ít nhất một predicate
- cột thuộc range
- không thay nội dung hoặc style
- persist filter metadata

## Mẫu báo cáo
Hiển thị {visible_rows}/{rows} bản ghi. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Lọc A1:F100 chỉ trạng thái Hoàn thành ở cột E
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
