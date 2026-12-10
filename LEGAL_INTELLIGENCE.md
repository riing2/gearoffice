# Hệ thống Trí tuệ Pháp luật Việt Nam & Hành chính Công vụ (`LEGAL_INTELLIGENCE.md`)

Tài liệu mô tả kiến trúc, nguyên tắc chống bịa đặt căn cứ pháp lý và quy trình tra cứu/rà soát pháp lý cục bộ trong GearOffice AI (`crates/ibis-doc-service/src/legal/`).

---

## 1. Nguyên tắc Cốt lõi (Zero Legal Hallucination)

1. **Không bịa điều luật hay hiệu lực:** Hệ thống chỉ khẳng định tình trạng hiệu lực cho văn bản đã có bản ghi xác minh trong `LegalKnowledgeBase`.
2. **Thông báo bắt buộc khi chưa xác minh:** Khi gặp số hiệu văn bản chưa có trong kho cục bộ, `LegalKnowledgeBase::verify_citation` luôn trả về `EffectiveStatus::ChuaXacMinh` kèm thông báo bắt buộc:
   > *"Căn cứ pháp lý này chưa được xác minh đầy đủ."*
3. **Cảnh báo văn bản hết hiệu lực & sửa đổi:** Các văn bản đã bị bãi bỏ/thay thế (ví dụ Nghị định `110/2004/NĐ-CP`, `09/2010/NĐ-CP` đã bị thay thế bởi `30/2020/NĐ-CP`) được đánh dấu `HetHieuLuc` và tự động gợi ý văn bản thay thế. Văn bản đã sửa đổi (ví dụ Luật `80/2015/QH13` sửa đổi bởi `63/2020/QH14`, Nghị định `61/2018/NĐ-CP` sửa đổi bởi `107/2021/NĐ-CP`) hiển thị cảnh báo `SuaDoiBoSung`.
4. **Tách biệt nguồn tham chiếu khỏi thân văn bản chính thức:** Thẻ nguồn pháp lý (`AiCitationCard`) hiển thị riêng trong khối mở rộng của AI Sidebar; nút *"Sao chép căn cứ"* chỉ sao chép văn bản trích dẫn trang trọng và tuyệt đối không chèn URL web hay ghi chú AI vào tài liệu Word chính thức.

---

## 2. Cấu trúc Dữ liệu 19 Trường & Tìm kiếm Hybrid BM25 (`legal/kb.rs`)

Mỗi `LegalDocument` lưu trữ đủ 19 trường siêu dữ liệu:
`so_ky_hieu`, `loai_van_ban`, `ten_van_ban`, `co_quan_ban_hanh`, `ngay_ban_hanh`, `ngay_hieu_luc`, `tinh_trang_hieu_luc`, `van_ban_thay_the`, `van_ban_sua_doi_bo_sung`, `van_ban_huong_dan`, `linh_vuc`, `pham_vi_ap_dung`, `dieu_khoan`, `nguon_chinh_thuc`, `url_chinh_thuc`, `ngay_cap_nhat`, `checksum` (SHA-256), `version_id`, `trich_yeu`.

Thuật toán tìm kiếm cục bộ (`LegalKnowledgeBase::search`):
- Chuẩn hóa gấp dấu tiếng Việt (`fold_vietnamese`) để truy vấn có dấu hoặc không dấu đều cho kết quả chính xác.
- Kết hợp điểm **BM25 (IDF + TF chuẩn hóa độ dài)** + tăng trọng số khớp chính xác số ký hiệu (`+18.0`) + khớp cụm từ tiêu đề (`+4.5`).
- Ưu tiên văn bản `ConHieuLuc` (`×1.15`) và `SuaDoiBoSung` (`×1.05`) cao hơn văn bản `HetHieuLuc` (`×0.65`) trừ khi người dùng truy vấn đích danh số hiệu văn bản hết hiệu lực.
- Hỗ trợ nạp bổ sung kho văn bản cục bộ của cơ quan qua `LegalKnowledgeBase::import_from_json`.

---

## 3. Hồ sơ Cơ quan Làm việc Linh hoạt (`legal/workspace.rs`)

Không cố định cứng mô hình tổ chức hành chính: `GovernmentWorkspaceProfile` cho phép khai báo linh hoạt:
- `agency_type`: UBND tỉnh/thành phố (`ubnd_tinh_tp`), UBND xã/phường/đặc khu (`ubnd_xa_phuong`), Cơ quan chuyên môn/Sở/Phòng (`co_quan_chuyen_mon`), Trung tâm PVHCC/Một cửa (`trung_tam_pvhcc`), Đơn vị sự nghiệp (`don_vi_su_nghiep`), Trường học (`truong_hoc`), Trạm y tế (`tram_y_te`), Doanh nghiệp/Tổ chức (`doanh_nghiep_to_chuc`), hoặc tùy chỉnh tự do (`Khac(String)`).
- Tên cơ quan, cơ quan chủ quản, phòng ban, địa danh, chức danh người ký mặc định, lĩnh vực công tác, thư mục kho văn bản nội bộ và bộ quy tắc thể thức áp dụng.

---

## 4. Thư viện 24 Mẫu Văn bản (`legal/templates.rs`)

- **15 mẫu Hành chính – Công vụ:** Công văn, Quyết định, Báo cáo, Kế hoạch, Thông báo, Tờ trình, Giấy mời, Giấy giới thiệu, Biên bản, Chương trình, Phương án, Hướng dẫn, Công điện, Phiếu chuyển, Giấy ủy quyền.
- **9 mẫu Đơn từ & Dân sự:** Đơn đề nghị, Đơn xin xác nhận, Đơn xin nghỉ phép, Đơn xin việc, Đơn kiến nghị/phản ánh, Đơn khiếu nại, Đơn tố cáo, Biểu mẫu hành chính, Hợp đồng dân sự/dịch vụ.
- Mọi trường thông tin chưa cung cấp đều được điền nhãn `[Cần bổ sung: ...]`, tuyệt đối không bịa số hiệu văn bản, ngày ban hành, số CCCD hay tên người ký.
