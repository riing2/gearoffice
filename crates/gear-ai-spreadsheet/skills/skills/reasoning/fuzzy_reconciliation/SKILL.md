---
name: spreadsheet.fuzzy_reconciliation
description: Đề xuất đối chiếu gần đúng
execution: ai
---
# Đề xuất đối chiếu gần đúng

## Khi kích hoạt
tên gần giống, đối chiếu tên sai chính tả, fuzzy matching. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.fuzzy_reconciliation`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Chỉ gọi provider khi local resolver không đủ và chính sách riêng tư cho phép. Cấp dữ liệu tối thiểu; trả kế hoạch có cấu trúc để dispatcher validate, không trực tiếp ghi workbook.
- Chính sách preview: always; undo: not_applicable.
- Tham chiếu mã nguồn hiện hữu: native matching + approved AI plan adapter.

## Quy trình cụ thể
1. Native blocking theo khóa exact nếu có, chuẩn hóa so sánh có cấu hình và tính similarity local trước; AI chỉ hỗ trợ diễn giải các trường hợp mơ hồ khi được phép.
2. Không suy luận hai người trùng danh tính chỉ vì tên giống; CCCD/mã khác là mâu thuẫn phải nêu rõ.
3. Trả candidate rows và lý do, score là dấu hiệu không phải xác nhận. Chỉ tạo bảng đề xuất, tuyệt đối không tự merge/delete.

## Điều kiện kiểm tra riêng
- không mutation
- candidate phải tồn tại trong snapshot
- số lượng giới hạn
- không gửi thông tin định danh khi chưa được phép

## Mẫu báo cáo
{candidate_groups} nhóm nghi trùng cần xác nhận. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Đối chiếu các tên gần giống nhau ở cột B của hai bảng
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
