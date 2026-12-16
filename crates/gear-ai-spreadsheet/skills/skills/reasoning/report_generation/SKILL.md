---
name: spreadsheet.report_generation
description: Viết nhận xét và báo cáo bảng số liệu
execution: ai
---
# Viết nhận xét và báo cáo bảng số liệu

## Khi kích hoạt
viết nhận xét báo cáo, viết báo cáo từ excel, tổng hợp thành báo cáo. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.report_generation`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Chỉ gọi provider khi local resolver không đủ và chính sách riêng tư cho phép. Cấp dữ liệu tối thiểu; trả kế hoạch có cấu trúc để dispatcher validate, không trực tiếp ghi workbook.
- Chính sách preview: always; undo: not_applicable.
- Tham chiếu mã nguồn hiện hữu: native aggregate/group_summary + Writer bridge.

## Quy trình cụ thể
1. Chuyển requirement thành native aggregation plan; số liệu do Rust tính và gắn evidence IDs tới sheet/range.
2. AI chỉ viết văn bản từ evidence đã xác minh; tách kết quả, tồn tại, kiến nghị và giả định. Không tự tạo số liệu hoặc căn cứ pháp lý.
3. Preview trong chat hoặc draft Writer mới nếu được yêu cầu; không sửa Excel hoặc tự xuất/nộp báo cáo chính thức.

## Điều kiện kiểm tra riêng
- mọi số liệu/đơn vị/kỳ khớp evidence
- tách mục tiêu khỏi thực hiện
- thiếu dữ kiện ghi thiếu chứ không giả lập
- không tự gửi báo cáo

## Mẫu báo cáo
Bản nháp báo cáo kèm nguồn số liệu. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Viết nhận xét báo cáo quý IV về số hồ sơ hoàn thành
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
