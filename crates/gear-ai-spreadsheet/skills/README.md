# GearSheet Skills 1.0 — Native First
Bộ đặc tả skill dành riêng cho chế độ Spreadsheet trong GearOffice, dựa trên lần rà soát mã nguồn commit 368914d27cffc00346349ce18b605add6ea5f3fd.
Không phải plugin ChatGPT, không phải mã Rust đã tích hợp. Mỗi skill có mô tả nghiệp vụ, manifest, JSON Schema, ví dụ định tuyến và checklist kiểm chứng.
Chỉ công khai command đã có binding và qua test. Không dùng prompt để thay cho thuật toán.

## Cấu trúc
- registry.json: danh mục ID, execution, access, priority, đường dẫn.
- skills/native: lệnh có thể chạy bằng thuật toán, không provider.
- skills/reasoning: khi cần suy luận; AI chỉ lập plan hoặc tạo bản nháp.
- ROUTER.md: hợp đồng định tuyến, xác nhận, privacy và lifecycle.
- INTEGRATION.md: hướng dẫn tích hợp production theo code hiện tại.
- plan.schema.json: kết quả lập kế hoạch AI, không tự tạo quyền ghi.
- result.schema.json: kết quả native thật dùng cho chat/UI.
- routing_cases.json: bộ test độc lập cho resolver.
- verify_pack.py: kiểm tra integrity manifest, JSON Schema và examples; không kiểm thử engine Rust.
- SKILLS_INDEX.md: danh sách skill theo nhóm.

## Thứ tự tích hợp
P0: router + dispatcher + Find/Replace + Remove/Find Duplicates (cùng matcher) + transaction/Undo + format persistence.
Sau đó enable từng native skill khi handler production đã qua round-trip; P1 nghiệp vụ UB và AI reasoning.
Chỉ copy thư mục này vào nhánh phát triển, ví dụ crates/gear-ai-spreadsheet/skill_pack/; sửa loader để đọc registry và compile schema. Không ghi đè pack Writer. Không đổi license.
