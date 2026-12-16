---
name: spreadsheet.convert_type
description: Chuyển kiểu dữ liệu thật
execution: native
---
# Chuyển kiểu dữ liệu thật

## Khi kích hoạt
chuyển dạng text, chuyển kiểu số, chuyển ngày, convert type. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.convert_type`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Không gửi SKILL.md này hay dữ liệu lên provider. Parse tham số bằng local resolver, thực thi native ngay sau validate/preview.
- Chính sách preview: if_scope_uncertain; undo: single_transaction.
- Tham chiếu mã nguồn hiện hữu: gear-ai-spreadsheet/src/planner.rs xlsx_convert_range_type; tools_xlsx.

## Quy trình cụ thể
1. Phân loại text/number/date/formula; đổi kiểu thật và định dạng tương ứng, không chỉ đổi number format.
2. Đổi text: giữ chuỗi hiển thị nếu mode yêu cầu; không phục hồi số 0 đã mất nếu không có dữ liệu nguồn.
3. Đổi number/date dùng locale và format rõ ràng, không đoán ngày mơ hồ, không đổi mã định danh nếu mất số 0; ngày lưu serial theo date system của workbook.
4. Báo ô không hợp lệ; skip_report chỉ áp dụng ô hợp lệ khi người dùng chọn, abort không commit.

## Điều kiện kiểm tra riêng
- date bắt buộc date_input_format
- không đổi formula nếu chưa có lệnh riêng
- không overflow/NaN
- kiểm tra kiểu dữ liệu sau save/reopen

## Mẫu báo cáo
Chuyển kiểu {modified_cells} ô; {invalid_cells} ô cần kiểm tra. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Chuyển B2:B200 sang Text, giữ số 0 ở đầu
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
