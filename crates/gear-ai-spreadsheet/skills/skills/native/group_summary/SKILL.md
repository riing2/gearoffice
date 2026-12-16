---
name: spreadsheet.group_summary
description: Tổng hợp theo nhóm
execution: native
---
# Tổng hợp theo nhóm

## Khi kích hoạt
thống kê theo đơn vị, tổng hợp theo nhóm, đếm theo trạng thái, group summary. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.group_summary`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Không gửi SKILL.md này hay dữ liệu lên provider. Parse tham số bằng local resolver, thực thi native ngay sau validate/preview.
- Chính sách preview: none; undo: not_applicable.
- Tham chiếu mã nguồn hiện hữu: tools_xlsx_analytics.rs xlsx_summarize_group.

## Quy trình cụ thể
1. Group-by tuple khóa, tính metric bằng GearCalc/native, blank group ghi rõ.
2. Không lẫn đếm dòng với đếm ô; count_rows không cần column; metric còn lại cần numeric column.
3. Quy tắc lỗi/trống nhất quán; trả bảng kết quả và grand total có thể đối chiếu. Không tự sửa workbook.

## Điều kiện kiểm tra riêng
- group_keys và metrics nằm trong range
- không bịa số liệu thiếu
- grand total count bằng tổng nhóm
- average dùng tổng/count không average các average

## Mẫu báo cáo
{groups} nhóm · {rows} bản ghi · bảng tổng hợp. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Đếm hồ sơ theo đơn vị cột B trong A1:F1000, có tiêu đề
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
