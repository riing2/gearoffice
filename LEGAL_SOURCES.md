# Nguồn Dữ liệu Pháp lý Chính thống & Danh mục Kho Cơ sở (`LEGAL_SOURCES.md`)

GearOffice chỉ sử dụng và khuyến nghị đối chiếu các nguồn văn bản pháp luật Việt Nam chính thống; tuyệt đối không tự bịa số hiệu, ngày hiệu lực hay nội dung điều khoản.

---

## 1. Nguồn Tham chiếu Chính thống

1. **Cơ sở dữ liệu quốc gia về văn bản pháp luật (Bộ Tư pháp):** `https://vbpl.vn`
2. **Hệ thống văn bản quy phạm pháp luật — Cổng Thông tin điện tử Chính phủ:** `https://vanban.chinhphu.vn`
3. **Công báo Nước Cộng hòa Xã hội Chủ nghĩa Việt Nam:** `https://congbao.chinhphu.vn`
4. **Cổng Thông tin điện tử Quốc hội:** `https://quochoi.vn`

---

## 2. Danh mục Văn bản Đã Xác minh trong Kho Cục bộ Mặc định (`gearoffice-kb-2026.1`)

| Số, ký hiệu | Loại văn bản | Cơ quan ban hành | Hiệu lực từ | Trạng thái trong kho | Ghi chú quan hệ văn bản |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `30/2020/NĐ-CP` | Nghị định | Chính phủ | 05/03/2020 | **Còn hiệu lực** | Về công tác văn thư; thay thế `110/2004/NĐ-CP` & `09/2010/NĐ-CP`. |
| `110/2004/NĐ-CP` | Nghị định | Chính phủ | 01/05/2004 | **Hết hiệu lực** | Đã bị thay thế toàn bộ bởi `30/2020/NĐ-CP` từ 05/03/2020. |
| `09/2010/NĐ-CP` | Nghị định | Chính phủ | 01/04/2010 | **Hết hiệu lực** | Đã bị thay thế toàn bộ bởi `30/2020/NĐ-CP` từ 05/03/2020. |
| `02/2011/QH13` | Luật | Quốc hội | 01/07/2012 | **Còn hiệu lực** | Luật Khiếu nại (hướng dẫn: `124/2020/NĐ-CP`). |
| `25/2018/QH14` | Luật | Quốc hội | 01/01/2019 | **Còn hiệu lực** | Luật Tố cáo (hướng dẫn: `31/2019/NĐ-CP`). |
| `45/2019/QH14` | Bộ luật | Quốc hội | 01/01/2021 | **Còn hiệu lực** | Bộ luật Lao động (hướng dẫn: `145/2020/NĐ-CP`). |
| `91/2015/QH13` | Bộ luật | Quốc hội | 01/01/2017 | **Còn hiệu lực** | Bộ luật Dân sự. |
| `80/2015/QH13` | Luật | Quốc hội | 01/07/2016 | **Đã sửa đổi, bổ sung** | Sửa đổi, bổ sung bởi `63/2020/QH14` (lưu ý kiểm tra văn bản hợp nhất / Luật mới nhất khi ban hành VBQPPL). |
| `63/2020/QH14` | Luật | Quốc hội | 01/01/2021 | **Còn hiệu lực** | Sửa đổi, bổ sung một số điều Luật Ban hành VBQPPL 2015. |
| `29/2018/QH14` | Luật | Quốc hội | 01/07/2020 | **Còn hiệu lực** | Luật Bảo vệ bí mật nhà nước (hướng dẫn: `26/2020/NĐ-CP`). |
| `42/2013/QH13` | Luật | Quốc hội | 01/07/2014 | **Còn hiệu lực** | Luật Tiếp công dân (hướng dẫn: `64/2014/NĐ-CP`). |
| `61/2018/NĐ-CP` | Nghị định | Chính phủ | 21/06/2018 | **Đã sửa đổi, bổ sung** | Cơ chế một cửa, một cửa liên thông (sửa đổi bởi `107/2021/NĐ-CP`). |

---

## 3. Mở rộng Kho Cục bộ cho Cơ quan / Địa phương

Cơ quan có thể nạp thêm văn bản quy phạm của địa phương, thông tư chuyên ngành hoặc quy chế nội bộ qua hàm `LegalKnowledgeBase::import_from_json` (JSON chuẩn 19 trường) mà không cần biên dịch lại phần mềm. Mọi trích dẫn nằm ngoài kho cục bộ sẽ luôn được gắn nhãn **Chưa xác minh** thay vì phỏng đoán.
