---
name: spreadsheet.text_to_columns
description: Tách chuỗi theo dấu phân cách
execution: native
---
# Tách chuỗi theo dấu phân cách

## Khi kích hoạt
tách cột, text to columns, tách theo dấu phẩy. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.text_to_columns`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Không gửi SKILL.md này hay dữ liệu lên provider. Parse tham số bằng local resolver, thực thi native ngay sau validate/preview.
- Chính sách preview: always; undo: single_transaction.
- Tham chiếu mã nguồn hiện hữu: ibis-office-xlsx/src/text_columns.rs.

## Quy trình cụ thể
1. Parse từng ô text bằng parser CSV hoặc literal đúng quote_mode, không split ngây thơ khi có dấu nháy.
2. Tính chiều rộng đầu ra trước, preview phạm vi sẽ bị ghi đè, giữ text mặc định để bảo toàn số 0.
3. Nếu destination chứa dữ liệu thì reject hoặc preview theo overwrite; không xóa source nếu không được yêu cầu.

## Điều kiện kiểm tra riêng
- source_range đúng một cột
- custom cần custom_delimiter
- không tràn grid
- không suy diễn format ngày nếu output=text

## Mẫu báo cáo
Đã tách {rows} dòng thành {columns} cột. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Tách B2:B100 theo dấu phẩy sang D2:F100, giữ text
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
