---
name: spreadsheet.formula_audit
description: Rà soát công thức và lỗi tính toán
execution: native
---
# Rà soát công thức và lỗi tính toán

## Khi kích hoạt
kiểm tra công thức lỗi, rà soát công thức, tìm lỗi ref, audit formulas. Chỉ chọn khi ý định và thao tác đích rõ ràng; câu hỏi hướng dẫn, phủ định, hoặc yêu cầu chỉ đọc không được chuyển thành lệnh ghi. Không suy đoán cột khóa hay vùng dữ liệu khi chưa xác định.

## Hợp đồng thực thi
- Mã handler đề xuất: `spreadsheet.formula_audit`. Trạng thái: cần nối vào runtime Rust; manifest không phải chứng nhận đã có handler.
- Dùng schema.json; workbook/sheet/revision do ứng dụng gắn, không do LLM bịa.
- Không gửi SKILL.md này hay dữ liệu lên provider. Parse tham số bằng local resolver, thực thi native ngay sau validate/preview.
- Chính sách preview: none; undo: not_applicable.
- Tham chiếu mã nguồn hiện hữu: tools_xlsx_analytics.rs xlsx_audit_formulas; formula_audit.rs.

## Quy trình cụ thể
1. Quét công thức và kết quả GearCalc hiện hữu, không render toàn workbook.
2. Phân biệt lỗi tính thực #REF!, #DIV/0!, #VALUE! với unsupported/not calculated; không tự gán lỗi công thức khi cache stale.
3. Inconsistent pattern chỉ là cảnh báo, không tự sửa relative references khác biệt.
4. Trả formula location, loại lỗi, dependency/cause đã biết và gợi ý kiểm tra.

## Điều kiện kiểm tra riêng
- không chỉnh formula
- không lộ hidden formula
- phân biệt stale cache
- số liệu lỗi trích trực tiếp

## Mẫu báo cáo
{error_count} lỗi; {warning_count} cảnh báo. Chỉ điền số liệu đã đo; nếu thiếu dữ kiện, hỏi đúng trường cần bổ sung. Lỗi native không được chuyển thành lần sửa mới qua AI.

## Ví dụ
- Tìm lỗi #REF và #DIV/0 trong A1:Z1000
Xem examples.json và fixture.json (nếu có) để kiểm thử. Các ví dụ là dữ liệu giả lập, không phải dữ liệu công vụ.
