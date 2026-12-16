---
name: spreadsheet.find_duplicates
description: Tìm và thống kê trùng
execution: native
---
# Tìm và thống kê trùng

## Khi kích hoạt
tìm trùng, kiểm tra trùng, đếm trùng, find duplicates. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.find_duplicates`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Không gửi SKILL.md này hay dữ liệu lên provider. Parse tham số bằng local resolver, thực thi native ngay sau validate/preview.
- Chính sách preview: none; undo: not_applicable.
- Tham chiếu mã nguồn hiện hữu: tools_xlsx_analytics.rs xlsx_find_duplicates.

## Quy trình cụ thể
1. Dùng cùng scanner với remove_duplicates, không commit dữ liệu.
2. Tách số nhóm trùng, tổng bản ghi thuộc nhóm trùng, số bản ghi dư nếu giữ một.
3. Trả danh sách địa chỉ ô, row IDs và mẫu giới hạn; highlight tạm trên UI, không đổi style.

## Điều kiện kiểm tra riêng
- không đổi revision workbook
- đếm groups và excess_rows riêng
- kết quả phân trang, chỉ chứa các cột cần xem

## Mẫu báo cáo
{duplicate_groups} nhóm; {excess_rows} bản ghi dư; chưa xóa dữ liệu. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Đếm dòng trùng theo cột B trong A1:F100 có tiêu đề
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
