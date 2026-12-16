---
name: spreadsheet.formula_design
description: Thiết kế công thức từ yêu cầu nghiệp vụ
execution: ai
---
# Thiết kế công thức từ yêu cầu nghiệp vụ

## Khi kích hoạt
viết công thức phức tạp, đề xuất công thức, tính theo nhiều điều kiện. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.formula_design`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Chỉ gọi provider khi local resolver không đủ và chính sách riêng tư cho phép. Cấp dữ liệu tối thiểu; trả kế hoạch có cấu trúc để dispatcher validate, không trực tiếp ghi workbook.
- Chính sách preview: always; undo: not_applicable.
- Tham chiếu mã nguồn hiện hữu: GearCalc + formula_write native.

## Quy trình cụ thể
1. Lấy schema cột tối thiểu, xác định điều kiện nghiệp vụ còn thiếu.
2. AI đề xuất expression hoặc nhiều bước, không thực thi. Parse formula qua GearCalc, kiểm tra tham chiếu, compatibility, vòng lặp, external links.
3. Chạy thử trên vài dữ liệu giả lập hoặc snapshot cục bộ, so sánh expected; hiển thị công thức, giải thích và preview.
4. Chỉ khi được duyệt thì native formula_write thực thi với revision mới.

## Điều kiện kiểm tra riêng
- output không chứa lệnh ngoài whitelist
- không bịa tên cột
- không ghi tự động
- formula test không suy diễn kết quả khi engine unsupported

## Mẫu báo cáo
Công thức đề xuất, giả định, kết quả kiểm thử và preview. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Thiết kế công thức phân loại quá hạn theo ngày và trạng thái
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
