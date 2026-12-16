---
name: spreadsheet.formula_write
description: Tạo công thức đã xác định tham số
execution: native
---
# Tạo công thức đã xác định tham số

## Khi kích hoạt
đặt công thức, tính tổng vào, autosum, điền sumif. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.formula_write`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Không gửi SKILL.md này hay dữ liệu lên provider. Parse tham số bằng local resolver, thực thi native ngay sau validate/preview.
- Chính sách preview: if_scope_uncertain; undo: single_transaction.
- Tham chiếu mã nguồn hiện hữu: GearCalc; tools_xlsx_set.rs; autosum.rs.

## Quy trình cụ thể
1. Với yêu cầu đơn giản như tính tổng A2:A10 vào A11, local resolver tạo =SUM(A2:A10) bằng template đã whitelist, không cần AI.
2. Parse bằng GearCalc; kiểm tra công thức, tham chiếu sheet và locale. Không chạy macro, external links hoặc hàm external dữ liệu bất ngờ.
3. Ghi expression dưới dạng formula thật, recalc/cache, kiểm tra lỗi và báo cụ thể; nếu không thể đánh giá hàm, không bịa cached value.

## Điều kiện kiểm tra riêng
- target_range nhiều ô cần relative_fill
- preview overwrite
- không chuyển text =... nếu lệnh không phải công thức
- không tạo vòng lặp ngoài yêu cầu

## Mẫu báo cáo
Đã tạo {modified_cells} công thức; {formula_errors} lỗi. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Tính tổng B2:B100 vào B101
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
