---
name: spreadsheet.aggregate
description: Tính toán và thống kê trực tiếp
execution: native
---
# Tính toán và thống kê trực tiếp

## Khi kích hoạt
tính tổng, đếm, trung bình, nhỏ nhất, lớn nhất, thống kê. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.aggregate`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Không gửi SKILL.md này hay dữ liệu lên provider. Parse tham số bằng local resolver, thực thi native ngay sau validate/preview.
- Chính sách preview: none; undo: not_applicable.
- Tham chiếu mã nguồn hiện hữu: GearCalc; tools_xlsx_analytics.rs.

## Quy trình cụ thể
1. Dùng GearCalc hoặc bộ aggregate native với quy tắc Excel, phân biệt COUNT và COUNTA, blank, lỗi, text và số.
2. COUNTIF/SUMIF chỉ dùng điều kiện explicit; kiểm tra sum_range tương ứng dimensions, không tự đoán cột.
3. Trả số liệu và phạm vi đã đọc, không ghi vào bảng nếu không có lệnh formula_write.

## Điều kiện kiểm tra riêng
- countif/sumif cần criterion; sumif cần sum_range
- lỗi phải báo thay vì coi =0
- visible_only ghi rõ không phải mặc định SUM Excel
- không tính bằng LLM

## Mẫu báo cáo
{function}({range}) = {result}; {excluded_rows} hàng không tính. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Tổng cột B2:B99 là bao nhiêu?
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
