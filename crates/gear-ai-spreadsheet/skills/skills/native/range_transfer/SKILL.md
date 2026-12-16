---
name: spreadsheet.range_transfer
description: Sao chép, di chuyển, hoán đổi vùng
execution: native
---
# Sao chép, di chuyển, hoán đổi vùng

## Khi kích hoạt
copy, sao chép, di chuyển, cắt dán, hoán đổi cột. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.range_transfer`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Không gửi SKILL.md này hay dữ liệu lên provider. Parse tham số bằng local resolver, thực thi native ngay sau validate/preview.
- Chính sách preview: if_scope_uncertain; undo: single_transaction.
- Tham chiếu mã nguồn hiện hữu: planner.rs xlsx_copy_range/xlsx_move_range; native bridge.

## Quy trình cụ thể
1. Bind hai sheet IDs từ workbook, kiểm tra kích thước và overlap; không suy đoán thứ tự nguồn/đích.
2. Snapshot source trước khi ghi; copy formula dùng relative-reference translation, move/swap phải remap tham chiếu đúng.
3. Preserve full style khi content=all; values only lấy giá trị tính đã xác minh, không stringify số; formats only không đụng giá trị.
4. Preview khi overwrite hoặc mất dữ liệu; atomic across sheets, rollback nếu bất kỳ bước lỗi.

## Điều kiện kiểm tra riêng
- swap cần vùng bằng nhau và không giao nhau
- move/swap content=all
- không overwrite nếu reject_non_empty
- kiểm tra destination protection

## Mẫu báo cáo
Đã {mode} {modified_cells} ô. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Sao chép A2:C20 sang E2:G20, chỉ giá trị, không ghi đè
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
