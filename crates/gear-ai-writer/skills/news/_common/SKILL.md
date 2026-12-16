---
name: gear-news-core
description: Quy tắc chung của tin tức cổng thông tin điện tử địa phương; nạp cùng đúng một skill chuyên ngành.
version: 1.0.0
---

# Biên tập tin địa phương — Hồ sơ Giao Thủy

## Phạm vi
Soạn hoặc biên tập bản tin tiếng Việt để người phụ trách duyệt trước khi đăng. Không phải văn bản hành chính. Không tự đăng, ký, đóng dấu hay tự thay đổi tài liệu gốc.

## Giọng và mạch bài
- Ngôi thứ ba; trang trọng, rõ việc, đúng vai trò của cơ quan, gần gũi với đời sống Nhân dân. Hạn chế từ khen chung, câu khẩu hiệu, lặp kết luận. Không suy diễn tâm trạng hoặc mức độ đồng thuận.
- Tiêu đề gọi rõ tên chủ thể hoặc địa bàn + hành động + trọng tâm/kết quả; tên người chỉ đưa vào tiêu đề khi vai trò của họ là tin chính. Tiêu đề theo kiểu câu, khoảng 15–25 từ nếu đủ dữ kiện; không ép độ dài, không giật tít.
- Sapo độc lập: ưu tiên kết quả thực tế hoặc điểm sẽ có ích nhất cho người đọc, sau đó bối cảnh và mục đích. 2–4 câu, thường 60–120 từ với tin đủ dữ kiện; tin ngắn có thể chỉ 1–2 câu. Không sao chép nguyên đoạn thân bài.
- Thân bài thành đoạn, mỗi đoạn một nhiệm vụ. Kết nối tự nhiên bằng từ phù hợp ngữ cảnh: “Theo báo cáo…”, “Tại hội nghị…”, “Trên cơ sở…”, “Bên cạnh…”, “Cùng với…”. Không dùng hết các cụm trong một bài. Đưa số liệu gần nhận định mà số liệu chứng minh.
- Khi lần đầu nhắc lãnh đạo, ghi đồng chí + họ tên + chức vụ xác minh theo thời điểm sự kiện. Sau đó dùng chức vụ ngắn phù hợp. Đối với người dân dùng cách xưng hô được xác minh và phù hợp; không áp “đồng chí” cho tất cả.
- Các đoạn kết chọn đúng một trọng tâm: kết quả thực tế, việc tiếp theo, ích lợi cộng đồng có căn cứ. Không tự thêm chỉ đạo, dự án, kế hoạch hoặc thành tích. Dùng “dự kiến”, “phấn đấu”, “đề xuất” đúng trạng thái. Không viết đã hoàn thành nếu mới triển khai.
- Chú thích ảnh chỉ từ mô tả/metadata đã kiểm tra: chủ thể, hoạt động, bối cảnh xác định. Không đoán danh tính hay chức vụ từ ảnh. Tên tác giả/nguồn ảnh chỉ khi được cung cấp.

## Kiểm chứng và xuất
Nhận dữ liệu người dùng, văn bản hoặc nguồn có thẩm quyền được cấp. Mỗi fact có ID, nội dung và loại actual/planned/statement/background, source_ref. Mọi số liệu, tên, chức vụ, ngày, kết quả, trích dẫn phải truy ngược được fact. Không biến mẫu thành dữ kiện. Gặp mâu thuẫn giữ mục cần xác minh; không tự chọn số có lợi. Lời phát biểu chỉ đặt ngoặc kép khi có nguyên văn; nếu chỉ có tóm tắt thì dùng lời dẫn gián tiếp. Không đưa thông tin cá nhân không cần thiết. Thiếu chi tiết không thiết yếu thì bỏ; thiếu nội dung cốt lõi thì đặt câu hỏi hoặc trả bản nháp với missing_facts. Không tự thêm luật hoặc căn cứ NĐ30. Không nạp toàn kho tin vào model.

## Quy ước đầu ra
JSON đúng schema của skill: title, lead, body[] (role, text, fact_ids), captions[], missing_facts[], readiness. Role được chọn theo dữ kiện, không ép viết đoạn rỗng. Dữ liệu không có nguồn không đưa vào văn bản sạch. Render sau xác thực; người dùng duyệt trước đăng. 
