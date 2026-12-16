---
name: spreadsheet.data_analysis
description: Phân tích và giải thích số liệu
execution: ai
---
# Phân tích và giải thích số liệu

## Khi kích hoạt
phân tích nguyên nhân, nhận xét xu hướng, vì sao tăng giảm. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.data_analysis`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Chỉ gọi provider khi local resolver không đủ và chính sách riêng tư cho phép. Cấp dữ liệu tối thiểu; trả kế hoạch có cấu trúc để dispatcher validate, không trực tiếp ghi workbook.
- Chính sách preview: always; undo: not_applicable.
- Tham chiếu mã nguồn hiện hữu: gear-ai-spreadsheet/src/planner.rs; native group_summary/aggregate.

## Quy trình cụ thể
1. Xác định metric, đơn vị, kỳ, mẫu và phạm vi. Local group_summary/aggregate tạo evidence IDs và số liệu trước.
2. LLM nhận aggregate tối thiểu đã kiểm tra riêng tư, không nhận toàn bảng.
3. Phân biệt quan sát tăng/giảm với nguyên nhân chưa được chứng minh; nếu thiếu kỳ hoặc mẫu số, hỏi hoặc báo thiếu.
4. Trả nhận xét kèm evidence IDs, đơn vị, kỳ và giới hạn.

## Điều kiện kiểm tra riêng
- mọi con số phải khớp evidence native
- không bịa nguyên nhân
- không đổi workbook
- không giải thích correlation như causation

## Mẫu báo cáo
Nhận xét có dẫn phạm vi và số liệu xác thực. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Phân tích vì sao số hồ sơ tồn đọng tăng theo tháng
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
