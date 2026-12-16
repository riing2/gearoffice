---
name: spreadsheet.remove_duplicates
description: Loại bỏ bản ghi trùng chính xác
execution: native
---
# Loại bỏ bản ghi trùng chính xác

## Khi kích hoạt
xóa trùng, loại bỏ trùng, bỏ trùng lặp, remove duplicates. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.remove_duplicates`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Không gửi SKILL.md này hay dữ liệu lên provider. Parse tham số bằng local resolver, thực thi native ngay sau validate/preview.
- Chính sách preview: always; undo: single_transaction.
- Tham chiếu mã nguồn hiện hữu: ibis-office-xlsx/src/dedupe_edit.rs; ibis-doc-service/src/tools_xlsx_struct.rs remove_duplicates; GearCommand adapter.

## Quy trình cụ thể
1. Xác định bảng đầy đủ và cột khóa thuộc bảng; nếu chỉ chọn cột B cạnh dữ liệu liên quan, mở chọn vùng bảng thay vì xóa riêng cột B.
2. Scan trên snapshot bằng hash key tuple, cùng hàm so sánh cho đếm và apply; Excel-compatible phải được đối chiếu với Excel thật; exact_typed giữ phân biệt kiểu số/text, không tự trim hoặc bỏ dấu.
3. Giữ first/last theo thứ tự hàng gốc, bảo vệ tiêu đề. Ô trống là giá trị riêng theo mode, không mặc định bỏ tất cả dòng có khóa trống. Với hàng lọc/ẩn phải tôn trọng row_scope đã chọn.
4. Lập kế hoạch row movement cho toàn hàng trong vùng bảng; không xóa hàng ngoài vùng. Xem trước số trùng, bản ghi đi/ở, cảnh báo liên quan.
5. Commit một transaction sau xác nhận và revision check; remap tham chiếu, table metadata, công thức và style; nếu backend chưa hỗ trợ an toàn thì từ chối không sửa.

## Điều kiện kiểm tra riêng
- key_columns không rỗng và nằm trong range
- header không bị xóa; protected/merged/spill/table đặc biệt cần support rõ ràng
- 0 trùng trả NoChange
- không tự gộp CCCD/ID khác kiểu hoặc gần giống
- giữ nguyên cột ngoài bảng theo phép biến đổi đã duyệt

## Mẫu báo cáo
Đã loại bỏ {removed_rows} bản ghi trùng; còn {remaining_rows}; hoàn tác được. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Xóa trùng theo cột B trong A2:H500, không có tiêu đề, giữ dòng đầu
- Loại bỏ bản ghi trùng cả cột A và C trong A1:D20, có tiêu đề, giữ dòng cuối
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
