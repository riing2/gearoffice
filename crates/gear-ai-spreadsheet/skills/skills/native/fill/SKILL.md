---
name: spreadsheet.fill
description: Điền xuống/phải và công thức cột
execution: native
---
# Điền xuống/phải và công thức cột

## Khi kích hoạt
fill down, fill right, điền xuống, điền công thức. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.fill`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Không gửi SKILL.md này hay dữ liệu lên provider. Parse tham số bằng local resolver, thực thi native ngay sau validate/preview.
- Chính sách preview: if_scope_uncertain; undo: single_transaction.
- Tham chiếu mã nguồn hiện hữu: gear-spreadsheet/src/advanced_ops.rs compute_fill_handle_patches; fill.rs.

## Quy trình cụ thể
1. Lấy hàng/cột đầu làm seed; không suy đoán pattern phức tạp.
2. Formula relative dịch tham chiếu tương đối, tuyệt đối/mixed giữ đúng; series numeric sử dụng step rõ ràng.
3. Preview khi đè ô có dữ liệu, batch patch một lần, recalc dependency graph.

## Điều kiện kiểm tra riêng
- numeric_series cần step và seed number
- formula_relative cần formula seed
- không fill ra ngoài range
- không vượt protected/spill area

## Mẫu báo cáo
Đã điền {modified_cells} ô. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Điền công thức từ D2 xuống D2:D100
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
