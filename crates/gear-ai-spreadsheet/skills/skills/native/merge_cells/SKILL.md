---
name: spreadsheet.merge_cells
description: Gộp hoặc tách ô
execution: native
---
# Gộp hoặc tách ô

## Khi kích hoạt
gộp ô, merge cells, merge center, tách ô gộp, unmerge. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.merge_cells`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Không gửi SKILL.md này hay dữ liệu lên provider. Parse tham số bằng local resolver, thực thi native ngay sau validate/preview.
- Chính sách preview: always; undo: single_transaction.
- Tham chiếu mã nguồn hiện hữu: ibis-office-xlsx/src/cells_dialog.rs; SheetCommand merge.

## Quy trình cụ thể
1. Xác định merge topology hiện hữu trong range; không cho merge cắt xuyên vùng merged khác.
2. Phát hiện ô có giá trị hoặc formula ngoài góc trên trái, liệt kê chính xác dữ liệu sẽ bị mất. reject mặc định; discard chỉ sau preview rõ.
3. Unmerge giữ nội dung anchor, không tự nhân bản vào các ô khác; merge center chỉ patch alignment.

## Điều kiện kiểm tra riêng
- không merge vùng table/spill nếu backend không hỗ trợ
- không làm mất dữ liệu không duyệt
- undo khôi phục cả merge topology và ô

## Mẫu báo cáo
Đã cập nhật {merge_regions} vùng gộp. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Gộp và căn giữa A1:D1, không xóa dữ liệu ô khác
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
