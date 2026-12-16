---
name: spreadsheet.delete_blank_rows
description: Loại bỏ hàng hoàn toàn trống
execution: native
---
# Loại bỏ hàng hoàn toàn trống

## Khi kích hoạt
xóa dòng trống, bỏ hàng trống, remove blank rows. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.delete_blank_rows`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Không gửi SKILL.md này hay dữ liệu lên provider. Parse tham số bằng local resolver, thực thi native ngay sau validate/preview.
- Chính sách preview: always; undo: single_transaction.
- Tham chiếu mã nguồn hiện hữu: SheetCommand structural operations; adapter GearSpreadsheet cần kiểm chứng.

## Quy trình cụ thể
1. Chỉ coi hàng trống theo toàn bộ vùng bảng, không dựa vào một cột thiếu dữ liệu.
2. strict_empty không coi công thức trả rỗng, số 0, lỗi hoặc whitespace là trống; include_empty_text chỉ bổ sung chuỗi rỗng.
3. Preview hàng trống và row movement map; bảo toàn dữ liệu ngoài range, table/formula references; commit an toàn.

## Điều kiện kiểm tra riêng
- giữ header
- không xóa công thức rỗng
- không xóa ô trống lẻ tẻ
- không mở rộng phạm vi tự động

## Mẫu báo cáo
Đã loại bỏ {removed_rows} hàng trống. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Xóa dòng hoàn toàn trống trong A1:G300, có tiêu đề
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
