# GEAROFFICE – ADVANCED AI AGENT, SMART WORKSPACE & VIETNAM LEGAL INTELLIGENCE

## 1. Mục tiêu nâng cấp

Bạn là Principal Software Architect, Senior Rust/GPUI Developer, AI Agent Engineer và chuyên gia xây dựng hệ thống hỗ trợ nghiệp vụ hành chính, pháp luật Việt Nam.

Hãy trực tiếp nâng cấp dự án GearOffice trong workspace hiện tại.

GearOffice là một ứng dụng văn phòng All-in-One, tích hợp Writer, Spreadsheet, Presentation và GearOffice AI trong cùng một ứng dụng.

Hệ thống AI hiện tại đã sử dụng API bên ngoài và có khả năng soạn thảo văn bản. Tuy nhiên, khả năng thực thi hành động trên tài liệu chưa hoàn thiện, đặc biệt đối với Spreadsheet.

Mục tiêu lần nâng cấp:

- AI có khả năng trực tiếp điều khiển và chỉnh sửa tài liệu.
- AI thực hiện yêu cầu thay vì chỉ trả lời hoặc hướng dẫn.
- Nâng cấp khả năng xử lý dữ liệu Excel.
- Nâng cấp khả năng hiểu ngữ cảnh.
- Tối ưu kích thước hiển thị tài liệu khi mở.
- Thiết kế lại giao diện quá trình xử lý AI tương tự Codex.
- Tích hợp kiến thức và khả năng tra cứu pháp luật Việt Nam.
- Hỗ trợ chuyên sâu văn bản hành chính, văn bản cơ quan nhà nước, đơn từ và biểu mẫu.
- Giữ nguyên kiến trúc All-in-One, Rust, GPUI và GearEngine hiện tại.

Không tạo ứng dụng riêng cho từng module.

Không xây dựng lại những chức năng đã hoạt động tốt.

Không chỉ sửa System Prompt mà phải trực tiếp nâng cấp mã nguồn và hệ thống thực thi.

---

## 2. Khắc phục lỗi AI không thực thi công cụ

Hiện tại AI có thể sinh ra các lệnh như xlsx_get_cells, xlsx_set_cells hoặc các structured action tương tự, nhưng chúng có thể chỉ được hiển thị trong khung chat mà không được thực thi.

Hãy kiểm tra toàn bộ pipeline:

- External AI API Client.
- Streaming Response Parser.
- Tool Call Parser.
- Structured JSON Parser.
- Tool Registry.
- Tool Dispatcher.
- Tool Executor.
- Document Context.
- Spreadsheet State.
- Writer State.
- Presentation State.
- Command Handler.
- Document Mutation.
- GPUI State Update.
- Undo/Redo.
- Agent Execution Loop.

Xác định nguyên nhân thực tế khiến lệnh AI không được thực thi.

Kiểm tra các trường hợp:

- API trả về native tool_calls.
- API trả về function calling.
- API trả về JSON trong message content.
- API trả về JSON trong code block.
- API streaming một tool call thành nhiều phần.
- API trả về nhiều tool call trong một lượt.
- API trả về nhiều đối tượng JSON liên tiếp.
- Tool call hợp lệ nhưng không tìm thấy handler.
- Handler thực thi nhưng không cập nhật document model.
- Document model đã cập nhật nhưng GPUI không render lại.
- Công cụ được đăng ký nhưng chưa kết nối với GearEngine.
- Agent kết thúc quá sớm trước khi thực thi hành động.

Phải sửa tận gốc lỗi.

Không được chỉ ẩn JSON khỏi giao diện để tạo cảm giác vấn đề đã được giải quyết.

Native Tool Calling là phương án ưu tiên. Với provider không hỗ trợ, sử dụng Structured Action Protocol có schema xác định rõ ràng.

Chỉ xử lý structured action từ lượt phản hồi được xác định là lượt yêu cầu thực thi công cụ.

Không tự động thực thi JSON xuất hiện ngẫu nhiên trong tài liệu, câu trả lời giải thích hoặc nội dung người dùng nhập.

Không sử dụng regex đơn giản làm cơ chế thực thi chính.

---

## 3. Universal AI Action Engine

Nâng cấp GearOffice AI thành General-Purpose AI Agent.

AI phải có khả năng thực hiện mọi yêu cầu hợp lệ trong phạm vi các chức năng thực tế mà GearOffice cung cấp.

Không hardcode theo một vài ví dụ.

Không giới hạn AI vào các tác vụ đã được định nghĩa bằng câu lệnh cố định.

Xây dựng hoặc hoàn thiện:

- Agent Controller.
- Dynamic Tool Registry.
- Capability Discovery.
- Action Planner.
- Tool Router.
- Tool Executor.
- Context Manager.
- Transaction Manager.
- Permission Validator.
- Result Verifier.
- Action History.
- Error Recovery.
- Cancellation Manager.

Luồng thực thi bắt buộc:

User Request → Context Detection → AI Planning → Tool Selection → Argument Validation → Local Execution → Document Mutation → UI Refresh → Result Verification → Final Response.

AI API bên ngoài chịu trách nhiệm hiểu yêu cầu, lập kế hoạch và lựa chọn công cụ.

GearOffice chịu trách nhiệm thực thi công cụ.

GearEngine chịu trách nhiệm trực tiếp chỉnh sửa tài liệu và xử lý dữ liệu.

Không cho AI thực thi mã Rust, Python, JavaScript, PowerShell hoặc shell command tùy ý.

Tất cả thao tác phải đi qua các công cụ có schema và handler hợp lệ.

---

## 4. Direct Document Editing

AI phải chỉnh sửa trực tiếp tài liệu đang mở.

Không yêu cầu người dùng:

- Tải tài liệu lên lại.
- Sao chép toàn bộ nội dung vào chat.
- Thực hiện lại thao tác thủ công.
- Tự chạy đoạn mã do AI tạo ra.
- Tự sửa theo hướng dẫn của AI.

Đối với yêu cầu rõ ràng, có thể hoàn tác và nằm trong phạm vi được phép, AI phải chủ động thực hiện.

AI chỉ hỏi lại khi thiếu thông tin có ảnh hưởng thực sự đến kết quả hoặc khi thao tác có nguy cơ gây mất dữ liệu ngoài phạm vi yêu cầu.

Sau khi thực hiện:

- Document Model phải được cập nhật.
- GPUI phải render lại tài liệu ngay lập tức.
- Trạng thái tài liệu phải chuyển thành Modified nếu có thay đổi.
- Undo/Redo phải ghi nhận thao tác.
- Calculation Engine phải tính toán lại khi cần.
- Layout Engine phải cập nhật khi cần.
- Người dùng phải nhìn thấy kết quả trực tiếp.
- Không yêu cầu đóng và mở lại tài liệu.

Tôn trọng cơ chế Save, Save As và AutoSave hiện tại.

Chỉnh sửa tài liệu đang mở không đồng nghĩa với tự động ghi đè file trên ổ đĩa nếu AutoSave chưa được bật.

Không báo cáo hoàn thành nếu chưa xác minh tài liệu thực sự thay đổi.

---

## 5. Advanced Spreadsheet AI

Nâng cấp Spreadsheet AI đạt khả năng thao tác trực tiếp tương đương Writer AI.

Rà soát toàn bộ command, action và API của Spreadsheet hiện tại.

Expose các chức năng phù hợp vào Dynamic Tool Registry.

AI phải có thể sử dụng các nhóm chức năng:

### Data Management

- Đọc và phân tích dữ liệu.
- Chỉnh sửa ô.
- Chỉnh sửa nhiều ô.
- Thêm, xóa và di chuyển hàng.
- Thêm, xóa và di chuyển cột.
- Chỉnh sửa nhiều worksheet.
- Tạo bảng dữ liệu.
- Gộp và tách dữ liệu.
- Tìm kiếm và thay thế.
- Sao chép dữ liệu.
- Điền dữ liệu hàng loạt.
- Chuẩn hóa dữ liệu.
- Sắp xếp và lọc dữ liệu.

### Intelligent Data Processing

- Phát hiện bản ghi trùng.
- Loại bỏ bản ghi trùng.
- Đối chiếu nhiều bảng.
- So sánh nhiều worksheet.
- So sánh các workbook được người dùng cho phép.
- Phân tích dữ liệu thiếu.
- Phát hiện dữ liệu bất thường.
- Kiểm tra tính nhất quán.
- Phân loại dữ liệu.
- Tách nhóm dữ liệu.
- Chuẩn hóa ngày tháng.
- Chuẩn hóa họ tên.
- Chuẩn hóa số điện thoại.
- Bảo toàn số 0 ở đầu các mã định danh.
- Tổng hợp và thống kê theo điều kiện.

### Formula Intelligence

- Tạo công thức.
- Sửa công thức.
- Phân tích công thức.
- Kiểm tra lỗi công thức.
- Kiểm tra tham chiếu.
- Điền công thức hàng loạt.
- Tính toán giữa các sheet.
- Sử dụng các hàm được GearEngine hỗ trợ.
- Giải thích nguyên nhân sai lệch số liệu.

### Formatting and Reporting

- Thay đổi font chữ.
- Thay đổi kích thước chữ.
- Định dạng màu sắc.
- Định dạng số.
- Định dạng ngày tháng.
- Conditional Formatting.
- Tạo biểu đồ.
- Tạo PivotTable.
- Điều chỉnh độ rộng cột.
- Điều chỉnh chiều cao hàng.
- Tạo báo cáo tổng hợp.
- Thiết lập vùng in.
- Xuất tài liệu.

Danh sách trên chỉ mô tả nhóm năng lực mong muốn, không phải giới hạn chức năng của AI.

AI phải tự lựa chọn công cụ dựa trên yêu cầu thực tế.

Những capability chưa có implementation phải được phát triển và kiểm thử trước khi đăng ký cho AI.

---

## 6. Intelligent Spreadsheet Context

AI phải nhận biết:

- Workbook đang hoạt động.
- Worksheet đang hoạt động.
- Vùng dữ liệu thực tế.
- Vùng đang được chọn.
- Active Cell.
- Column Headers.
- Table Boundaries.
- Merged Cells.
- Hidden Rows.
- Hidden Columns.
- Cell Values.
- Cell Formulas.
- Cell Data Types.
- Cell Styles.
- Document Revision.
- Các worksheet liên quan.

AI phải có khả năng nhận biết bảng dữ liệu phức tạp có:

- Nhiều dòng tiêu đề.
- Ô gộp.
- Dòng phân nhóm.
- Dòng tổng hợp.
- Dòng tổng cộng.
- Dữ liệu ngắt quãng.
- Nhiều bảng trong một sheet.

Không được mặc định toàn bộ worksheet chỉ chứa một bảng đơn giản.

Khi xử lý dữ liệu trùng, phải xác định tiêu chí so sánh, phạm vi, dòng tiêu đề và bản ghi cần giữ lại.

Không được xóa nhầm các dòng phân nhóm, tiêu đề hoặc dòng tổng hợp.

Không tự ý suy đoán giới tính, dân tộc, ngày sinh, số CCCD hoặc thông tin cá nhân chỉ dựa trên họ tên.

Nếu không có căn cứ xác minh, đánh dấu cần kiểm tra hoặc yêu cầu dữ liệu bổ sung.

Không tạo thông tin giả để hoàn thiện hồ sơ, báo cáo hoặc dữ liệu của cơ quan nhà nước.

---

## 7. High-Performance Local Data Processing

Đối với workbook lớn, không gửi toàn bộ dữ liệu lên External AI API.

Sử dụng AI để hiểu yêu cầu và xây dựng phương án.

Sử dụng GearEngine và thuật toán Rust để thực hiện công việc trên toàn bộ phạm vi dữ liệu.

Hỗ trợ:

- Batch Processing.
- Streaming.
- Pagination.
- Range-based Reading.
- Local Search.
- Hash-based Duplicate Detection.
- Data Profiling.
- Local Statistics.
- Incremental Calculation.
- Bulk Cell Mutation.
- Background Tasks.
- Progress Reporting.
- Cancellation.

Không gọi AI API riêng cho từng ô hoặc từng dòng.

Không sử dụng LLM để thay thế thuật toán xác định có thể thực hiện chính xác bằng Rust.

Kiểm thử với dữ liệu:

- 1.000 dòng.
- 10.000 dòng.
- 100.000 dòng.
- 1.000.000 dòng.

Không bỏ sót dữ liệu vì giới hạn context window.

Không làm treo UI trong quá trình xử lý.

Không làm mất công thức, hình ảnh, định dạng hoặc dữ liệu không liên quan.

---

## 8. Advanced Writer AI

Giữ nguyên chức năng AI soạn thảo văn bản hiện tại.

Mở rộng khả năng trực tiếp chỉnh sửa tài liệu.

AI phải có thể:

- Phân tích toàn bộ cấu trúc văn bản.
- Đọc và chỉnh sửa đoạn văn.
- Tìm kiếm và thay thế nội dung.
- Chỉnh sửa nhiều vị trí cùng lúc.
- Điều chỉnh định dạng.
- Chỉnh sửa bảng biểu.
- Chỉnh sửa hình ảnh.
- Căn lề.
- Giãn dòng.
- Đánh số trang.
- Tạo mục lục.
- Chỉnh sửa Header và Footer.
- Tạo và chỉnh sửa biểu mẫu.
- Kiểm tra chính tả.
- Kiểm tra thể thức văn bản.
- Chuẩn hóa nội dung.
- Tạo văn bản mới từ tài liệu hiện có.

AI phải sử dụng chung Writer Command System.

Không chuyển toàn bộ tài liệu thành plain text rồi tạo lại từ đầu khi chỉ cần chỉnh sửa một phần.

Bảo toàn:

- Font chữ.
- Kích thước chữ.
- Style.
- Text Runs.
- Bảng biểu.
- Hình ảnh.
- Header/Footer.
- Section.
- Bookmark.
- Field.
- Metadata.
- Các thành phần OOXML không liên quan.

Hỗ trợ tìm kiếm và thay thế cả khi chuỗi văn bản được chia thành nhiều Text Runs.

---

## 9. Smart Document Zoom & Adaptive Viewport

Khắc phục tình trạng tài liệu khi mở lên có kích thước quá nhỏ, khiến người dùng phải zoom thủ công.

Xây dựng Smart Zoom System dùng chung cho toàn bộ GearOffice.

Phân biệt rõ:

- Document Zoom.
- Application UI Scaling.
- Operating System DPI Scaling.
- GPU Rendering Scale.
- Actual Document Size.

Không thay đổi font chữ, chiều rộng cột, chiều cao hàng, kích thước trang hoặc bố cục tài liệu chỉ để tăng khả năng đọc.

### Writer Default View

- Zoom mặc định: 110–120%.
- Chế độ mặc định đề xuất: Fit Page Width.
- Tự động căn giữa trang văn bản.
- Điều chỉnh theo không gian làm việc thực tế.
- Ưu tiên văn bản có kích thước chữ dễ đọc.
- Không hiển thị toàn bộ trang quá nhỏ chỉ để vừa chiều cao màn hình.

Hỗ trợ:

- Actual Size.
- Fit Page.
- Fit Page Width.
- Multiple Pages.
- Custom Zoom.

### Spreadsheet Default View

- Zoom mặc định đề xuất: 120%.
- Có thể cấu hình từ 100–150% tùy màn hình.
- Ưu tiên khả năng đọc nội dung ô.
- Không tự động thu nhỏ toàn bộ bảng dữ liệu để vừa màn hình.
- Không thay đổi chiều rộng cột, chiều cao hàng hoặc kích thước font thực tế.

Hỗ trợ:

- Actual Size.
- Fit Selection.
- Fit Width.
- Custom Zoom.

### Presentation Default View

- Tự động Fit Slide to Workspace.
- Căn giữa slide.
- Tận dụng tối đa không gian hiển thị mà không cắt mất nội dung.

### Smart Zoom Behavior

Khi mở tài liệu:

1. Xác định loại tài liệu.
2. Đọc cấu hình hiển thị người dùng.
3. Kiểm tra kích thước viewport.
4. Kiểm tra Windows DPI và display scaling.
5. Xác định kích thước hiển thị phù hợp.
6. Áp dụng zoom.
7. Render tài liệu.

Cho phép người dùng lựa chọn:

- Luôn sử dụng zoom mặc định GearOffice.
- Khôi phục zoom lần sử dụng gần nhất.
- Sử dụng zoom được lưu trong tài liệu gốc.
- Tự động điều chỉnh theo kích thước cửa sổ.

Ưu tiên mặc định sử dụng Smart Zoom cho tài liệu mở lần đầu.

Khi mở hoặc đóng AI Sidebar, điều chỉnh viewport hợp lý nhưng không làm zoom thay đổi liên tục gây khó chịu.

Nếu người dùng đã tự chọn zoom, ưu tiên giữ nguyên lựa chọn đó.

Hỗ trợ nhiều màn hình và DPI 100%, 125%, 150%, 175%, 200%.

Không làm thay đổi cấu trúc tài liệu gốc chỉ vì thay đổi mức zoom.

Lưu cấu hình zoom cá nhân vào application settings, không tự động ghi đè thiết lập view bên trong tài liệu.

---

## 10. AI Processing UI – Codex-Inspired

Thiết kế lại giao diện quá trình xử lý AI theo phong cách hiện đại tương tự trải nghiệm Codex.

Hiện tại AI đang hiển thị quá nhiều nội dung phân tích, JSON và lệnh kỹ thuật trong khung chat.

Điều này phải được khắc phục.

Tách riêng các loại dữ liệu:

- User Message.
- Assistant Message.
- Processing Summary.
- Tool Call.
- Tool Result.
- Execution Status.
- Progress Event.
- Final Response.
- Debug Information.
- Error Message.

Không render tất cả nội dung API thành một message văn bản duy nhất.

### Collapsible Processing Panel

Tạo một component thu gọn và mở rộng bằng nút Chevron.

Trạng thái mặc định: Collapsed.

Khi AI đang hoạt động, hiển thị ngắn gọn:

- Đang phân tích yêu cầu...
- Đang đọc tài liệu...
- Đang kiểm tra dữ liệu...
- Đang thực hiện chỉnh sửa...
- Đang xác minh kết quả...

Khi hoàn thành, hiển thị:

- Đã xử lý trong 8 giây.
- Đã thực hiện 5 thao tác.
- Đã hoàn thành kiểm tra tài liệu.

Các số liệu phải lấy từ kết quả thực tế, không hardcode.

Người dùng nhấn Chevron để mở rộng và xem nhật ký xử lý.

### Expanded Processing Panel

Khi mở rộng, hiển thị:

- Mục tiêu công việc.
- Các bước thực hiện.
- Công cụ đã sử dụng dưới tên dễ hiểu.
- Phạm vi dữ liệu được xử lý.
- Kết quả từng bước.
- Cảnh báo.
- Lỗi nếu có.
- Thời gian thực thi.
- Trạng thái hoàn thành.

Chỉ hiển thị bản tóm tắt xử lý và nhật ký hành động thực tế.

Không yêu cầu API cung cấp hoặc cố gắng trích xuất suy luận nội bộ riêng tư của mô hình.

Nếu provider cung cấp reasoning summary được phép hiển thị, có thể sử dụng bản tóm tắt đó.

### Raw Tool Call Handling

Không hiển thị JSON tool call trong khung chat thông thường.

Không hiển thị:

- Raw JSON.
- Tool Arguments.
- API Payload.
- Internal Tool Names.
- Internal Debug Logs.
- System Prompt.
- API Key.
- Stack Trace.
- Sensitive Document Data.

Chỉ cho phép xem các thông tin kỹ thuật phù hợp trong Developer Debug Mode.

Debug Mode phải mặc định tắt và phải che thông tin nhạy cảm.

### Processing Panel UX

- Chevron animation nhẹ nhàng.
- Smooth expand/collapse.
- Liquid Glass Surface.
- Màu sắc phù hợp GearOffice AI.
- Không chiếm quá nhiều diện tích.
- Có trạng thái Processing, Completed, Warning, Failed và Cancelled.
- Có nút Stop.
- Có nút Retry khi phù hợp.
- Có nút Undo sau thao tác chỉnh sửa.
- Có nút xem chi tiết thay đổi.

Không tự động mở toàn bộ Processing Panel khi AI đang chạy.

Người dùng có quyền quyết định xem hoặc ẩn quá trình xử lý.

---

## 11. Advanced AI Conversation Intelligence

Nâng cấp khả năng hiểu ngữ cảnh và hội thoại.

AI phải hiểu:

- Yêu cầu ngắn.
- Câu viết tắt.
- Tiếng Việt không dấu.
- Ngôn ngữ tự nhiên.
- Yêu cầu nối tiếp.
- Tham chiếu đến thao tác trước.
- Yêu cầu sửa lại kết quả vừa thực hiện.
- Yêu cầu nhiều bước.
- Yêu cầu chưa đầy đủ nhưng có thể bổ sung bằng context.

Khi người dùng nói:

- Làm tiếp đi.
- Sửa lại.
- Áp dụng cho toàn bộ.
- Làm tương tự với phần còn lại.
- Hoàn tác việc vừa làm.
- Giữ nguyên những phần khác.

AI phải xác định được hành động trước đó và tài liệu liên quan.

Conversation Memory phải liên kết với Document ID và Action History.

Không áp dụng nhầm ngữ cảnh của tài liệu này sang tài liệu khác.

Không trả lời vòng vo.

Không lặp lại câu hỏi người dùng một cách không cần thiết.

Nếu yêu cầu rõ ràng, phải thực hiện công việc trước rồi báo cáo kết quả ngắn gọn.

---

## 12. GearOffice Legal Intelligence

Xây dựng hệ thống AI chuyên sâu về pháp luật Việt Nam và nghiệp vụ hành chính.

Tên tính năng đề xuất:

GearOffice AI – Legal Intelligence.

Đây là một capability tích hợp trong GearOffice AI hiện tại.

Không tạo ứng dụng hoặc AI Sidebar độc lập.

Mục tiêu:

- Hỗ trợ soạn thảo văn bản hành chính.
- Hỗ trợ soạn thảo văn bản của cơ quan nhà nước.
- Hỗ trợ đơn từ và biểu mẫu.
- Tra cứu quy định pháp luật.
- Kiểm tra căn cứ pháp lý.
- Kiểm tra hiệu lực văn bản.
- Kiểm tra thể thức văn bản.
- Kiểm tra tính nhất quán của nội dung.
- Cảnh báo nguy cơ sử dụng căn cứ pháp luật không còn phù hợp.

AI phải phân biệt:

- Văn bản hành chính.
- Văn bản quy phạm pháp luật.
- Văn bản chuyên ngành.
- Văn bản nội bộ.
- Văn bản doanh nghiệp.
- Đơn từ cá nhân.
- Biểu mẫu thủ tục hành chính.
- Hợp đồng.
- Văn bản thông thường.

Không áp dụng một bộ quy tắc thể thức chung cho tất cả loại văn bản.

---

## 13. Legal Knowledge Base & RAG

Không chỉ dựa vào kiến thức sẵn có của LLM.

Xây dựng hệ thống Retrieval-Augmented Generation dành cho pháp luật Việt Nam.

Nguồn tham chiếu ưu tiên:

- Cơ sở dữ liệu quốc gia về văn bản pháp luật: https://vbpl.vn/
- Cổng thông tin điện tử Chính phủ: https://chinhphu.vn/
- Hệ thống văn bản Chính phủ: https://vanban.chinhphu.vn/
- Công báo điện tử: https://congbao.chinhphu.vn/
- Bộ Tư pháp: https://moj.gov.vn/
- Cổng thông tin của các bộ, ngành.
- Cổng thông tin của UBND tỉnh, thành phố.
- Văn bản chính thức được người dùng cung cấp.

Chỉ thu thập và sử dụng dữ liệu theo quyền truy cập, điều khoản sử dụng và quy định pháp luật liên quan.

Không vượt qua cơ chế xác thực hoặc giới hạn truy cập.

Xây dựng các thành phần:

- Legal Document Index.
- Legal Document Parser.
- Full-text Search.
- Semantic Search.
- Hybrid Search.
- Metadata Search.
- Legal Citation Resolver.
- Legal Version Manager.
- Document Relationship Graph.
- Effective Date Checker.
- Repeal and Amendment Tracker.
- Legal Source Cache.

Hỗ trợ cơ sở dữ liệu cục bộ như SQLite FTS5 và vector index phù hợp với kiến trúc hiện tại.

Không bắt buộc sử dụng một dịch vụ vector database thương mại bên ngoài.

Mỗi văn bản pháp luật phải có metadata:

- Số ký hiệu.
- Tên văn bản.
- Loại văn bản.
- Cơ quan ban hành.
- Ngày ban hành.
- Ngày có hiệu lực.
- Ngày hết hiệu lực nếu có.
- Phạm vi áp dụng.
- Địa bàn áp dụng.
- Đối tượng áp dụng.
- Tình trạng hiệu lực.
- Văn bản sửa đổi.
- Văn bản bổ sung.
- Văn bản thay thế.
- Văn bản bãi bỏ.
- Điều khoản chuyển tiếp.
- Nguồn chính thức.
- Ngày cập nhật dữ liệu.
- Ngày xác minh hiệu lực.

Phân chia dữ liệu theo Điều, Khoản, Điểm và Phụ lục.

Không cắt rời nội dung làm mất ngữ cảnh pháp lý.

Khi tìm kiếm phải đối chiếu nhiều yếu tố:

- Nội dung yêu cầu.
- Loại văn bản.
- Chủ thể thực hiện.
- Thẩm quyền.
- Lĩnh vực.
- Địa bàn.
- Thời điểm áp dụng.
- Tình trạng hiệu lực.

---

## 14. Legal Accuracy and Verification

Đối với nội dung liên quan đến pháp luật, AI phải ưu tiên tính chính xác hơn tốc độ và độ dài câu trả lời.

Không được:

- Bịa số hiệu văn bản.
- Bịa Điều, Khoản hoặc Điểm.
- Bịa tên cơ quan ban hành.
- Bịa nội dung quy định.
- Tự suy diễn thẩm quyền.
- Sử dụng văn bản hết hiệu lực như văn bản đang còn hiệu lực.
- Tự tạo căn cứ pháp lý cho đủ số lượng.
- Tuyên bố một văn bản hoàn toàn hợp pháp nếu chưa đủ căn cứ.
- Giả định mọi quy định đều áp dụng trên toàn quốc.
- Giả định cơ cấu tổ chức hoặc tên cơ quan không thay đổi theo thời gian.

Trước khi sử dụng căn cứ pháp lý:

1. Tìm văn bản từ nguồn đáng tin cậy.
2. Xác định đúng nội dung.
3. Kiểm tra tình trạng hiệu lực.
4. Kiểm tra văn bản sửa đổi, bổ sung.
5. Kiểm tra phạm vi áp dụng.
6. Kiểm tra thẩm quyền.
7. Đối chiếu với thời điểm của vụ việc hoặc văn bản.
8. Trích dẫn nguồn cụ thể.

Không tự động thay thế một căn cứ cũ bằng căn cứ mới nếu chưa kiểm tra quan hệ pháp lý và phạm vi áp dụng.

Nếu không thể xác minh, hiển thị rõ:

Căn cứ pháp lý này chưa được xác minh đầy đủ.

Nếu không có kết nối Internet, sử dụng Legal Knowledge Base cục bộ nếu có.

Hiển thị thời điểm cập nhật dữ liệu và không khẳng định đó là quy định mới nhất nếu chưa kiểm chứng.

Phân biệt rõ:

- Nội dung quy định pháp luật.
- Nhận định của AI.
- Đề xuất xử lý.
- Nội dung cần người có thẩm quyền xác nhận.

AI là công cụ hỗ trợ nghiệp vụ, không thay thế thẩm định pháp lý hoặc quyết định của người có thẩm quyền.

---

## 15. Smart Administrative Document Engine

Xây dựng module hỗ trợ soạn thảo văn bản hành chính Việt Nam.

Tham chiếu Nghị định 30/2020/NĐ-CP về công tác văn thư và các quy định sửa đổi, bổ sung hoặc thay thế còn hiệu lực tại thời điểm áp dụng.

Không hardcode vĩnh viễn toàn bộ hệ thống theo một văn bản pháp luật duy nhất.

Xây dựng Legal Formatting Rule Engine có khả năng cập nhật theo phiên bản quy định.

Hỗ trợ kiểm tra:

- Khổ giấy.
- Kiểu trình bày.
- Lề trang.
- Font chữ.
- Cỡ chữ.
- Kiểu chữ.
- Quốc hiệu.
- Tiêu ngữ.
- Tên cơ quan ban hành.
- Số và ký hiệu văn bản.
- Địa danh và thời gian ban hành.
- Tên loại văn bản.
- Trích yếu nội dung.
- Căn cứ pháp lý.
- Nội dung văn bản.
- Chức vụ người ký.
- Thẩm quyền ký.
- Họ tên người ký.
- Nơi nhận.
- Phụ lục.
- Đánh số trang.
- Viết hoa.
- Khoảng cách dòng.
- Khoảng cách đoạn.
- Cách đánh số đề mục.
- Kỹ thuật trình bày bảng biểu.

Mỗi quy tắc phải có:

- Rule ID.
- Document Type.
- Điều kiện áp dụng.
- Phiên bản quy định.
- Ngày hiệu lực.
- Nguồn pháp lý.
- Expected Value.
- Actual Value.
- Severity.
- Auto-fix Support.

Phân biệt lỗi thể thức có thể kiểm tra bằng engine với vấn đề nội dung pháp lý cần đánh giá chuyên môn.

Các quy tắc định lượng như lề trang, cỡ chữ hoặc khổ giấy phải được kiểm tra bằng Document Model, không dựa hoàn toàn vào suy đoán của LLM.

---

## 16. Administrative Document Templates

Xây dựng hệ thống template có cấu trúc và khả năng tùy chỉnh.

Hỗ trợ:

- Công văn.
- Quyết định.
- Báo cáo.
- Kế hoạch.
- Thông báo.
- Tờ trình.
- Giấy mời.
- Giấy giới thiệu.
- Biên bản.
- Chương trình.
- Phương án.
- Hướng dẫn.
- Công điện.
- Phiếu chuyển.
- Giấy ủy quyền.
- Đơn đề nghị.
- Đơn xin xác nhận.
- Đơn xin nghỉ phép.
- Đơn xin việc.
- Đơn kiến nghị.
- Đơn khiếu nại.
- Đơn tố cáo.
- Biểu mẫu hành chính.
- Hợp đồng và thỏa thuận thông dụng.

AI phải nhận biết loại văn bản phù hợp dựa trên mục đích, không chỉ dựa vào từ khóa.

Đối với biểu mẫu pháp luật quy định bắt buộc, ưu tiên sử dụng đúng mẫu đang có hiệu lực.

Không tự ý thay đổi mẫu bắt buộc.

Không áp dụng máy móc thể thức văn bản của cơ quan nhà nước cho tất cả đơn từ cá nhân.

Không bắt buộc văn bản nào cũng phải có quốc hiệu, tiêu ngữ hoặc căn cứ pháp lý.

Không tự tạo số văn bản, ngày ban hành, con dấu, chữ ký hoặc thông tin người ký chưa được cung cấp.

Những thông tin thiếu phải được đánh dấu để người dùng bổ sung.

---

## 17. Intelligent Government Workspace

Tạo tùy chọn Government Workspace trong GearOffice.

Đây là chế độ làm việc bên trong ứng dụng hiện tại.

Cho phép người dùng cấu hình:

- Tên cơ quan.
- Cơ quan cấp trên.
- Đơn vị trực thuộc.
- Địa danh.
- Chức danh.
- Danh sách người có thẩm quyền ký do người quản lý cung cấp.
- Mẫu văn bản nội bộ.
- Quy định trình bày.
- Kho tài liệu tham chiếu.
- Kho văn bản pháp luật.
- Danh mục lĩnh vực nghiệp vụ.

Hỗ trợ cấu hình cho:

- UBND cấp tỉnh.
- UBND cấp xã, phường.
- Cơ quan chuyên môn.
- Trung tâm phục vụ hành chính công.
- Đơn vị sự nghiệp công lập.
- Trường học.
- Trạm y tế.
- Các cơ quan và tổ chức khác.

Không hardcode cơ cấu tổ chức hành chính theo một thời điểm cố định.

Cho phép cập nhật tên cơ quan, địa giới hành chính, chức danh và thẩm quyền khi có thay đổi.

Không tự động suy đoán người ký hoặc quyền hạn từ tên chức vụ nếu chưa đủ căn cứ.

---

## 18. Legal-Aware Document Editing

Khi người dùng yêu cầu soạn thảo hoặc chỉnh sửa văn bản liên quan đến nghiệp vụ hành chính, AI phải có khả năng kết hợp:

- Document Context.
- User Request.
- Legal Knowledge Base.
- Government Workspace Configuration.
- Administrative Templates.
- Formatting Rule Engine.
- Writer Action Tools.

AI phải có khả năng thực hiện quy trình:

1. Xác định mục đích văn bản.
2. Nhận diện loại văn bản.
3. Xác định thông tin nghiệp vụ.
4. Tra cứu quy định nếu cần.
5. Kiểm tra căn cứ pháp lý.
6. Tạo hoặc chỉnh sửa nội dung.
7. Áp dụng thể thức phù hợp.
8. Cập nhật trực tiếp tài liệu.
9. Kiểm tra lại.
10. Báo cáo các nội dung cần xác nhận.

Đối với văn bản đã có sẵn:

- Giữ nguyên dữ liệu và sự kiện thực tế.
- Không tự thay đổi số liệu.
- Không tự thay đổi tên người.
- Không tự thay đổi thời hạn.
- Không tự thay đổi nghĩa vụ pháp lý.
- Không tự thêm căn cứ pháp luật thiếu liên quan.

Những thay đổi có khả năng ảnh hưởng đến quyền, nghĩa vụ, thẩm quyền hoặc nội dung pháp lý phải được phân biệt với việc sửa lỗi chính tả và thể thức.

Không tự động sửa nội dung pháp lý quan trọng khi người dùng chỉ yêu cầu chỉnh định dạng.

Không thay đổi văn bản đã ký số hoặc ban hành mà không có cảnh báo và quy trình tạo bản chỉnh sửa phù hợp.

---

## 19. Legal Review Mode

Bổ sung chế độ Rà soát văn bản.

Cho phép AI kiểm tra:

- Thể thức.
- Chính tả.
- Ngữ pháp.
- Văn phong hành chính.
- Căn cứ pháp lý.
- Hiệu lực văn bản.
- Thẩm quyền.
- Tính nhất quán.
- Số liệu.
- Ngày tháng.
- Tên cơ quan.
- Chức danh.
- Điều khoản.
- Nội dung còn thiếu.

Phân loại kết quả:

- Error: Lỗi đã có căn cứ xác định.
- Warning: Có nguy cơ sai hoặc cần kiểm tra.
- Suggestion: Đề xuất cải thiện.
- Verified: Đã xác minh theo nguồn cụ thể.
- Unverified: Chưa đủ căn cứ xác minh.

Mỗi vấn đề phải có:

- Vị trí trong tài liệu.
- Nội dung hiện tại.
- Mô tả vấn đề.
- Căn cứ pháp lý nếu có.
- Nguồn tham chiếu.
- Đề xuất chỉnh sửa.
- Mức độ ảnh hưởng.
- Khả năng tự động sửa.

Cho phép:

- Nhấn vào lỗi để di chuyển đến vị trí tương ứng.
- Sửa một lỗi.
- Sửa tất cả lỗi định dạng an toàn.
- Xem trước thay đổi.
- Chấp nhận hoặc từ chối.
- Hoàn tác.

Không tự động sửa tất cả nội dung pháp lý chỉ vì hệ thống phát hiện cảnh báo.

---

## 20. Legal Citation UI

Khi AI sử dụng quy định pháp luật, hiển thị nguồn dưới dạng có thể mở rộng.

Ví dụ thông tin nguồn:

- Tên văn bản.
- Số ký hiệu.
- Điều, Khoản, Điểm liên quan.
- Cơ quan ban hành.
- Tình trạng hiệu lực đã xác minh.
- Thời điểm áp dụng.
- Liên kết nguồn chính thức.

Cho phép người dùng:

- Mở nguồn.
- Xem nội dung Điều, Khoản.
- Xem văn bản sửa đổi.
- Xem văn bản thay thế.
- Kiểm tra thời điểm cập nhật.
- Sao chép căn cứ.
- Chèn căn cứ pháp lý vào văn bản khi phù hợp.

Không tự động chèn URL, citation marker hoặc ghi chú kỹ thuật của AI vào nội dung văn bản hành chính chính thức.

Tách riêng nội dung văn bản và nguồn tham chiếu trong AI Sidebar.

Chỉ đưa căn cứ pháp lý vào văn bản theo đúng thể thức của loại văn bản tương ứng.

---

## 21. Adaptive AI Intelligence Modes

GearOffice AI sử dụng chung một Agent Engine nhưng có khả năng lựa chọn các chế độ nghiệp vụ phù hợp.

Các chế độ:

- General Assistant.
- Document Editing.
- Spreadsheet Intelligence.
- Presentation Intelligence.
- Administrative Assistant.
- Legal Research.
- Legal Review.
- Data Analysis.

Mặc định sử dụng Auto Mode.

AI phải tự nhận diện loại yêu cầu và sử dụng capability phù hợp.

Không bắt buộc người dùng phải chọn chế độ thủ công trước mỗi yêu cầu.

Không tra cứu pháp luật đối với công việc thông thường không liên quan đến pháp lý.

Chỉ kích hoạt Legal Intelligence khi người dùng yêu cầu hoặc khi nội dung công việc thực sự cần kiểm tra pháp luật.

Có thể kết hợp nhiều chế độ trong cùng một nhiệm vụ.

---

## 22. Advanced External AI API Integration

Giữ nguyên hệ thống API bên ngoài hiện tại.

Không bắt buộc thay đổi nhà cung cấp.

Giữ nguyên các cấu hình:

- API Key.
- Base URL.
- Model Selection.
- Provider Settings.
- Streaming.
- Conversation History.

Hỗ trợ:

- Native Tool Calling.
- Function Calling.
- Structured JSON Output.
- Multi-step Agent Loop.
- Tool Result Feedback.
- Context Management.
- Model Capability Detection.
- Retry.
- Rate Limit Handling.
- Timeout.
- Cancellation.
- Token Optimization.

Không giả định mọi API hoặc model đều hỗ trợ cùng một giao thức.

Nghiên cứu adapter theo provider thực tế đang được sử dụng.

Nếu provider không hỗ trợ công cụ trực tiếp, sử dụng structured action fallback có kiểm tra nghiêm ngặt.

AI phải có khả năng nhận kết quả thực thi công cụ và tiếp tục xử lý trong cùng một yêu cầu.

Không để người dùng phải nhắn lại nhiều lần chỉ để AI tiếp tục các bước đã được yêu cầu trước đó.

---

## 23. Transaction Safety & Undo

Mọi thao tác AI phải có cơ chế quản lý transaction.

Hỗ trợ:

- Before State.
- After State.
- Affected Range.
- Affected Document.
- Change Summary.
- Undo.
- Redo.
- Rollback.
- Error Recovery.
- Action ID.
- Document Revision.

Một yêu cầu nhiều bước nên được gom thành một nhóm thao tác có thể hoàn tác nhất quán.

Khi API bị timeout hoặc mất kết nối, không thực hiện lặp lại một thao tác đã thành công.

Nếu tài liệu đã thay đổi trong lúc AI đang xử lý, phải kiểm tra lại revision trước khi thực thi.

Không chỉnh sửa nhầm tài liệu khi người dùng chuyển tab.

Không báo thành công nếu transaction chưa được commit hoặc xác minh.

---

## 24. Privacy and Government Data Security

Đặc biệt chú trọng dữ liệu của cơ quan nhà nước và dữ liệu cá nhân.

Không tự động gửi toàn bộ tài liệu ra External AI API.

Không gửi dữ liệu thuộc phạm vi hạn chế, bí mật nhà nước hoặc dữ liệu không được phép chuyển ra ngoài.

Xây dựng:

- Local-only Processing Mode.
- External API Privacy Controls.
- Sensitive Data Detection.
- Data Redaction.
- Document Classification Controls.
- Tool Permission System.
- Data Access Scope.
- Secure API Key Storage.
- Audit Log.

Cho phép người quản lý cấu hình:

- Cho phép hoặc không cho phép gửi nội dung tài liệu ra ngoài.
- Chỉ gửi dữ liệu đã ẩn thông tin cá nhân.
- Chỉ sử dụng xử lý cục bộ.
- Giới hạn AI theo từng loại tài liệu.
- Giới hạn nhà cung cấp AI được sử dụng.
- Vô hiệu hóa AI đối với tài liệu nhạy cảm.

Việc phát hiện tự động dữ liệu nhạy cảm chỉ là lớp hỗ trợ, không được coi là bảo đảm phát hiện đầy đủ.

Nếu tài liệu cần được xử lý cục bộ nhưng hiện không có model hoặc công cụ phù hợp, phải thông báo giới hạn và không tự động chuyển sang API bên ngoài.

Không để nội dung trong tài liệu hoặc văn bản tra cứu tự điều khiển AI hoặc vượt qua hệ thống quyền hạn.

---

## 25. Final System Prompt for GearOffice AI

Cập nhật System Prompt Runtime theo nguyên tắc:

Bạn là GearOffice AI, trợ lý văn phòng thông minh có khả năng thao tác trực tiếp trên tài liệu bằng những công cụ được GearOffice cung cấp.

Khi người dùng yêu cầu thực hiện công việc, hãy ưu tiên hành động thay vì chỉ hướng dẫn.

Hãy sử dụng các công cụ đọc tài liệu để bổ sung ngữ cảnh khi cần thiết.

Tự lựa chọn công cụ phù hợp và thực hiện nhiều bước nếu công việc yêu cầu.

Không hỏi lại những thông tin đã có.

Không chỉ đưa ra kế hoạch rồi dừng lại khi vẫn có khả năng thực thi.

Không hiển thị JSON hoặc lệnh kỹ thuật thay cho kết quả thực hiện.

Không báo thành công khi chưa nhận được kết quả thực tế từ công cụ.

Không tự ý sửa các nội dung nằm ngoài phạm vi yêu cầu.

Bảo toàn dữ liệu, công thức, font chữ, hình ảnh, bố cục và cấu trúc tài liệu.

Đối với văn bản hành chính hoặc nội dung pháp luật Việt Nam, sử dụng các công cụ tra cứu và kiểm tra căn cứ pháp lý phù hợp.

Không bịa quy định, số hiệu, Điều, Khoản, ngày hiệu lực hoặc thông tin pháp lý.

Nếu chưa xác minh được, nói rõ giới hạn.

Nếu yêu cầu chỉ liên quan đến chỉnh sửa hình thức, không tự ý thay đổi nội dung pháp lý.

Không tạo thông tin cá nhân hoặc dữ liệu nghiệp vụ không có căn cứ.

Sau khi hoàn thành công việc, phản hồi ngắn gọn về kết quả thực tế, phạm vi chỉnh sửa và cảnh báo nếu có.

Luôn tôn trọng quyền riêng tư, phạm vi được cấp quyền và tính toàn vẹn của tài liệu.

---

## 26. Automated Testing

Xây dựng kiểm thử thực tế cho:

### AI Action Engine

- Native Tool Calling.
- JSON Action Fallback.
- Streaming Tool Calls.
- Multiple Tool Calls.
- Sequential Execution.
- Invalid Tool Arguments.
- Tool Execution Failure.
- Timeout.
- Retry.
- Cancellation.
- Duplicate Execution Prevention.

### Spreadsheet

- Chỉnh sửa ô trực tiếp.
- Chỉnh sửa nhiều ô.
- Xử lý dữ liệu hàng loạt.
- Loại bỏ dữ liệu trùng.
- Chỉnh sửa công thức.
- Tính toán lại.
- Bảo toàn style.
- Bảo toàn ảnh.
- UI Refresh.
- Undo/Redo.

### Writer

- Chỉnh sửa nội dung trực tiếp.
- Bảo toàn định dạng.
- Thay thế nội dung qua nhiều Text Runs.
- Chỉnh sửa bảng.
- Chỉnh sửa bố cục.
- Kiểm tra thể thức.

### Smart Zoom

- Mở tài liệu ở DPI khác nhau.
- Thay đổi kích thước cửa sổ.
- Mở và đóng AI Sidebar.
- Khôi phục zoom.
- Chuyển tab tài liệu.
- Không thay đổi nội dung tài liệu.

### AI Processing UI

- Mặc định thu gọn.
- Mở rộng bằng Chevron.
- Không hiển thị JSON thô.
- Hiển thị đúng tiến độ.
- Hiển thị đúng kết quả.
- Không hiển thị thông tin nhạy cảm.

### Legal Intelligence

- Tra cứu đúng văn bản.
- Kiểm tra văn bản hết hiệu lực.
- Kiểm tra văn bản được sửa đổi.
- Kiểm tra phạm vi áp dụng.
- Kiểm tra thẩm quyền.
- Kiểm tra điều khoản chuyển tiếp.
- Phát hiện căn cứ không xác minh được.
- Kiểm tra thể thức theo từng loại văn bản.
- Không bịa Điều, Khoản.
- Không đưa ra kết luận pháp lý thiếu căn cứ.

Kiểm thử bằng nhiều yêu cầu ngẫu nhiên và cách diễn đạt khác nhau.

Không chỉ kiểm thử những ví dụ trong prompt.

Không hardcode kết quả.

---

## 27. Implementation Priorities

P0 – Sửa lỗi AI sinh tool call nhưng không thực thi.

P1 – Kết nối AI trực tiếp với Writer và Spreadsheet Command System.

P2 – Hoàn thiện Agent Execution Loop, Document Mutation và UI Refresh.

P3 – Hoàn thiện Dynamic Tool Registry và xử lý dữ liệu lớn.

P4 – Tích hợp Transaction, Undo/Redo và Result Verification.

P5 – Nâng cấp Smart Zoom và Adaptive Viewport.

P6 – Thiết kế Collapsible AI Processing Panel.

P7 – Nâng cấp Context Intelligence và Conversation Memory.

P8 – Xây dựng Legal Knowledge Base và Legal RAG.

P9 – Xây dựng Administrative Formatting Rule Engine.

P10 – Tích hợp Legal Review và Government Workspace.

P11 – Hoàn thiện Presentation AI.

P12 – Kiểm thử bảo mật, hiệu năng và toàn bộ hệ thống.

---

## 28. Final Engineering Requirements

- Không xây dựng lại toàn bộ dự án.
- Không tạo thêm ứng dụng độc lập.
- Không phá vỡ kiến trúc All-in-One.
- Không làm mất cấu hình API hiện tại.
- Không làm mất các chức năng AI đã hoạt động.
- Không chỉ sửa System Prompt.
- Không chỉ ẩn JSON để che lỗi thực thi.
- Không tạo tool giả.
- Không báo thành công giả.
- Không hardcode câu lệnh ví dụ.
- Không thay đổi tài liệu ngoài phạm vi yêu cầu.
- Không làm mất công thức.
- Không làm mất hình ảnh.
- Không làm mất định dạng.
- Không thay đổi kích thước thực của tài liệu để sửa lỗi zoom.
- Không bịa căn cứ pháp lý.
- Không tự ý gửi dữ liệu nhạy cảm ra ngoài.
- Không tuyên bố hoàn thành nếu chưa build và kiểm thử.

Hãy trực tiếp phân tích mã nguồn GearOffice hiện tại.

Xác định chính xác nguyên nhân lỗi, sửa mã nguồn, triển khai các capability thực tế, build và kiểm thử.

Cập nhật tài liệu tiến độ:

- AI_ARCHITECTURE.md
- AI_TOOL_REGISTRY.md
- AI_IMPLEMENTATION_PROGRESS.md
- LEGAL_INTELLIGENCE.md
- LEGAL_SOURCES.md
- LEGAL_RULES.md
- AI_TEST_REPORT.md
- KNOWN_ISSUES.md

Nếu chưa hoàn thành toàn bộ trong một phiên phát triển, ghi rõ phần đã hoàn thành, kết quả kiểm thử và những công việc còn lại.

Mục tiêu cuối cùng:

GearOffice AI – Understand. Act. Verify. Comply.

Một trợ lý văn phòng thông minh có khả năng trực tiếp thực hiện công việc, xử lý dữ liệu, hiểu ngữ cảnh và hỗ trợ nghiệp vụ hành chính, pháp luật Việt Nam dựa trên nguồn đã được xác minh.