---
name: spreadsheet.autofit
description: AutoFit chiều rộng/cao
execution: native
---
# AutoFit chiều rộng/cao

## Khi kích hoạt
autofit, vừa độ rộng cột, tự căn cột, alt h o i. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.autofit`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Không gửi SKILL.md này hay dữ liệu lên provider. Parse tham số bằng local resolver, thực thi native ngay sau validate/preview.
- Chính sách preview: if_scope_uncertain; undo: single_transaction.
- Tham chiếu mã nguồn hiện hữu: gear_shortcuts.rs fit_selected; row_col_size.rs; GearCommand::SetColumnWidth.

## Quy trình cụ thể
1. Đo giá trị hiển thị theo font/size, wrap, DPI qua layout engine; không dùng chiều dài chuỗi đơn thuần.
2. Đo vùng thực có dữ liệu, tránh materialize cột triệu dòng; xử lý merged cells theo compatibility policy.
3. Batch kích thước, giữ hidden nếu include_hidden=false, lưu col/row widths đúng.

## Điều kiện kiểm tra riêng
- width/height trong giới hạn Excel
- không thay giá trị/style
- không unhide ngoài ý muốn

## Mẫu báo cáo
Đã AutoFit {affected_axes} hàng/cột. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- AutoFit cột A đến D trong A1:D500
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
