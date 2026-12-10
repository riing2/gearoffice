# Bộ Quy tắc Thể thức & Rà soát Pháp lý Phiên bản (`LEGAL_RULES.md`)

Tài liệu mô tả kiến trúc **Administrative Formatting & Legal Review Rule Engine** (`crates/ibis-doc-service/src/legal/rules.rs`) — kiểm tra trực tiếp trên mô hình tài liệu `ibis_doc_model::FlowDocument` thay vì chỉ quét chữ thô.

---

## 1. Thiết kế Phiên bản Hóa & Phân loại Thể loại Văn bản

- **Phiên bản hóa quy tắc (`FormattingRuleSet`):** Hồ sơ mặc định hiện tại là `nd30-2020-pl1` (tham chiếu Phụ lục I Nghị định `30/2020/NĐ-CP`, hiệu lực 05/03/2020). Kiến trúc tách cấu hình thông số khỏi mã kiểm tra để dễ dàng bổ sung hồ sơ quy định mới trong tương lai mà không phải viết lại engine.
- **Phân loại tự động (`classify_document`):** Phân biệt 6 thể loại trước khi áp dụng luật:
  - `van_ban_hanh_chinh` (Văn bản hành chính) & `van_ban_qppl` (VBQPPL): áp dụng đầy đủ quy tắc khổ A4, lề, phông, cỡ chữ và cấu trúc hành chính.
  - `don_tu_ca_nhan` (Đơn từ cá nhân), `hop_dong` (Hợp đồng), `bieu_mau_hanh_chinh` (Biểu mẫu), `van_ban_thong_thuong`: **KHÔNG** áp dụng máy móc quy tắc Quốc hiệu / Số hiệu / Nơi nhận của cơ quan nhà nước.

---

## 2. Danh mục Mã Quy tắc Kiểm tra (`Rule ID`)

| Rule ID | Nhóm | Mức độ | Căn cứ tham chiếu | Tự động sửa an toàn | Mô tả kiểm tra |
| :--- | :--- | :--- | :--- | :---: | :--- |
| `FMT-A4-SIZE` | Khổ giấy | `Error` / `Suggestion` / `Verified` | NĐ `30/2020/NĐ-CP` (Phụ lục I) | **Có** | Kiểm tra kích thước trang thực trên `flow.page.size` đạt A4 (`210×297 mm`, dung sai `±2.5 mm`). |
| `FMT-MARGIN-TOP` | Định lề | `Error` | NĐ `30/2020/NĐ-CP` (Phụ lục I) | **Có** | Lề trên trong khoảng `20–25 mm` (sửa chuẩn về `20 mm`). |
| `FMT-MARGIN-BOTTOM` | Định lề | `Error` | NĐ `30/2020/NĐ-CP` (Phụ lục I) | **Có** | Lề dưới trong khoảng `20–25 mm` (sửa chuẩn về `20 mm`). |
| `FMT-MARGIN-LEFT` | Định lề | `Error` | NĐ `30/2020/NĐ-CP` (Phụ lục I) | **Có** | Lề trái trong khoảng `30–35 mm` (sửa chuẩn về `30 mm`). |
| `FMT-MARGIN-RIGHT` | Định lề | `Error` | NĐ `30/2020/NĐ-CP` (Phụ lục I) | **Có** | Lề phải trong khoảng `15–20 mm` (sửa chuẩn về `20 mm`). |
| `FMT-FONT-FAMILY` | Phông chữ | `Error` / `Verified` | NĐ `30/2020/NĐ-CP` (Phụ lục I) | **Có** | Kiểm tra toàn bộ `FlowRun` dùng `Times New Roman` (Unicode TCVN 6909:2001). |
| `FMT-FONT-SIZE` | Cỡ chữ | `Warning` | NĐ `30/2020/NĐ-CP` (Phụ lục I) | Không | Cảnh báo nếu đoạn nội dung nằm ngoài khoảng phổ biến `13–14 pt`. |
| `ADM-QUOC-HIEU` | Thể thức | `Error` | Điều 8, Phụ lục I NĐ `30/2020/NĐ-CP` | Không | Kiểm tra Quốc hiệu và Tiêu ngữ đầy đủ cho văn bản hành chính nhà nước. |
| `ADM-SO-KY-HIEU` | Thể thức | `Warning` | Điều 8 NĐ `30/2020/NĐ-CP` | Không | Kiểm tra mục `Số:` (số, ký hiệu văn bản). |
| `ADM-DIA-DANH-NGAY` | Thể thức | `Warning` | Điều 8 NĐ `30/2020/NĐ-CP` | Không | Kiểm tra địa danh và ngày, tháng, năm ban hành. |
| `ADM-NOI-NHAN` | Thể thức | `Warning` | Điều 8 NĐ `30/2020/NĐ-CP` | Không | Kiểm tra mục `Nơi nhận:`. |
| `DOC-MISSING-SLOTS` | Nội dung | `Warning` | Kiểm tra đầy đủ | Không | Phát hiện vị trí `[Cần bổ sung...]` hoặc `......` chưa điền trước khi ký. |
| `LEG-CITATION-EXPIRED` | Pháp lý | `Error` | Kho tri thức pháp luật VN | Không | Cảnh báo văn bản hết hiệu lực (vd `110/2004/NĐ-CP`) và nêu rõ văn bản thay thế (`30/2020/NĐ-CP`). |
| `LEG-CITATION-AMENDED` | Pháp lý | `Warning` | Kho tri thức pháp luật VN | Không | Lưu ý văn bản đã được sửa đổi, bổ sung (vd `80/2015/QH13` bởi `63/2020/QH14`). |
| `LEG-CITATION-VERIFIED` | Pháp lý | `Verified` | Kho tri thức pháp luật VN | Không | Xác nhận căn cứ pháp lý còn hiệu lực kèm nguồn chính thống. |
| `LEG-CITATION-UNVERIFIED` | Pháp lý | `Unverified` | Kho tri thức pháp luật VN | Không | Trích dẫn không có trong kho cục bộ — hiển thị *"Căn cứ pháp lý này chưa được xác minh đầy đủ."* |
| `SEC-STATE-SECRET` | An toàn TT | `Warning` | Luật `29/2018/QH14` (Điều 5, Điều 8) | Không | Cảnh báo dấu hiệu độ mật (`MẬT`, `TỐI MẬT`, `TUYỆT MẬT`) và yêu cầu xử lý cục bộ. |

---

## 3. Giới hạn An toàn của Cơ chế Sửa Tự động (`legal_autofix_formatting`)

- **Chỉ sửa tự động 3 nhóm định lượng chắc chắn:** Khổ giấy A4 (`210×297 mm`), Căn lề chuẩn (`Trên 20 mm, Dưới 20 mm, Trái 30 mm, Phải 20 mm`), và Phông chữ `Times New Roman` cho các đoạn nội dung.
- **Tuyệt đối không tự sửa:** Điều khoản pháp lý, số hiệu văn bản, ngày ban hành, tên cơ quan/người ký, mức phạt, hoặc câu chữ nội dung.
- **1 bước Hoàn tác duy nhất:** Toàn bộ thay đổi được gộp vào một lệnh `FlowCommand::Many(...)` nguyên tử, cho phép nhấn **Hoàn tác** hoặc `Ctrl+Z` để khôi phục chính xác trạng thái ban đầu.
