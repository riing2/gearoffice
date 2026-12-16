---
name: spreadsheet.validate_data
description: Kiểm tra dữ liệu thiếu hoặc sai kiểu
execution: native
---
# Kiểm tra dữ liệu thiếu hoặc sai kiểu

## Khi kích hoạt
kiểm tra cột, kiểm tra CCCD, kiểm tra mã hồ sơ, kiểm tra ngày, tìm dữ liệu thiếu. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.validate_data`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Không gửi SKILL.md này hay dữ liệu lên provider. Parse tham số bằng local resolver, thực thi native ngay sau validate/preview.
- Chính sách preview: none; undo: not_applicable.
- Tham chiếu mã nguồn hiện hữu: tools_xlsx_analytics.rs profile/audit; validation.rs.

## Quy trình cụ thể
1. Kiểm tra theo rule được chọn, trả các cell lỗi và lý do; không tự sửa.
2. CCCD/mã hồ sơ chỉ kiểm tra cú pháp/số chữ số hoặc trùng theo thông tin người dùng chọn, không xác minh danh tính hay kết luận vô hiệu giấy tờ.
3. strict_date dùng parsing rõ format; không coi 01/02 và 02/01 thay thế nhau.
4. Kết quả có địa chỉ và count; hiển thị tối thiểu giá trị nhạy cảm.

## Điều kiện kiểm tra riêng
- text_digits cần digit_count
- strict_date cần date_format
- number_range cần minimum/max hợp lệ
- allowed_values cần danh sách
- không gửi dữ liệu ra ngoài

## Mẫu báo cáo
{invalid_count} ô không đạt quy tắc cú pháp; không thay dữ liệu. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Kiểm tra cột B trong B2:B200 có đúng 12 chữ số không
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
