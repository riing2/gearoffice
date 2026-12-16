---
name: spreadsheet.cleanup_text
description: Chuẩn hóa văn bản trong ô
execution: native
---
# Chuẩn hóa văn bản trong ô

## Khi kích hoạt
trim, bỏ khoảng trắng thừa, chuẩn hóa văn bản, đổi chữ hoa, đổi chữ thường. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.cleanup_text`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Không gửi SKILL.md này hay dữ liệu lên provider. Parse tham số bằng local resolver, thực thi native ngay sau validate/preview.
- Chính sách preview: if_scope_uncertain; undo: single_transaction.
- Tham chiếu mã nguồn hiện hữu: tools_xlsx analytics/normalize_range; GearCommand BatchSetCells.

## Quy trình cụ thể
1. Chỉ xử lý ô Text trong range; các thao tác chạy theo thứ tự được chọn.
2. Trim/collapse theo thuật toán định nghĩa rõ; NBSP hoặc xuống dòng chỉ đổi nếu được yêu cầu. NFC giữ dấu và không tự chuyển chữ có dấu thành không dấu.
3. Bảo toàn văn bản bắt đầu bằng = là Text, số 0 đầu, định dạng và dữ liệu không được chọn.

## Điều kiện kiểm tra riêng
- skip_formulas=true bắt buộc phiên bản này
- không tự chuẩn hóa ID hoặc họ tên nếu không có yêu cầu
- không ép số

## Mẫu báo cáo
Chuẩn hóa {modified_cells} ô, bỏ qua {skipped_cells}. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Bỏ khoảng trắng đầu cuối trong B2:B200
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
