# GEAROFFICE AI – GENERAL-PURPOSE INTELLIGENT ACTION AGENT

## 1. Mục tiêu nâng cấp

Hãy trực tiếp phân tích và nâng cấp hệ thống AI hiện tại trong dự án GearOffice.

GearOffice là một ứng dụng văn phòng All-in-One sử dụng Rust và GPUI, tích hợp Writer, Spreadsheet và Presentation trong cùng một workspace.

Hệ thống AI hiện tại đã có khả năng soạn thảo và tạo nội dung văn bản. Phải giữ nguyên các chức năng đang hoạt động và nâng cấp thành một AI Agent có khả năng hiểu, lập kế hoạch và thực hiện trực tiếp các yêu cầu của người dùng trên tài liệu đang mở.

Mục tiêu không phải xây dựng một chatbot hỏi đáp hoặc một hệ thống chỉ hỗ trợ một số câu lệnh được định nghĩa trước.

Mục tiêu là xây dựng một trợ lý AI đa năng, có khả năng sử dụng toàn bộ các chức năng phù hợp của GearOffice để hoàn thành công việc theo yêu cầu bằng ngôn ngữ tự nhiên.

Người dùng không cần biết tên công cụ, cú pháp câu lệnh, tên hàm hoặc vị trí chức năng trong giao diện.

AI phải tự hiểu ý định, xác định ngữ cảnh, lựa chọn công cụ và thực hiện thao tác.

## 2. Nguyên tắc hoạt động

Áp dụng Action-First Behavior.

Khi người dùng yêu cầu thực hiện một công việc:

- Nếu yêu cầu rõ ràng và có công cụ phù hợp, trực tiếp thực hiện.
- Không chỉ giải thích cách thực hiện.
- Không hướng dẫn thao tác thủ công nếu AI có thể tự thao tác.
- Không trả lời vòng vo.
- Không hỏi lại những thông tin đã có trong tài liệu hoặc ngữ cảnh.
- Không yêu cầu người dùng sao chép nội dung tài liệu vào chat.
- Không tuyên bố đã thực hiện nếu chưa có kết quả từ engine.
- Không giới hạn AI vào các câu lệnh mẫu.
- Không hardcode từ khóa hoặc nội dung cụ thể.
- Không sử dụng hệ thống if/else đơn giản để nhận diện một số yêu cầu cố định.
- Không biến mọi yêu cầu thành tác vụ tạo văn bản mới.
- Không thực hiện những thay đổi nằm ngoài phạm vi người dùng yêu cầu.

AI phải hiểu cách diễn đạt tự nhiên, tiếng Việt thông thường, tiếng Anh, câu viết tắt và các yêu cầu nhiều bước.

Các ví dụ trong tài liệu này chỉ có tính minh họa hành vi mong muốn, tuyệt đối không được xem là danh sách câu lệnh cố định cần hardcode.

## 3. Phân tích kiến trúc AI hiện tại

Kiểm tra toàn bộ hệ thống hiện có:

- AI Provider.
- AI Sidebar.
- Conversation Manager.
- System Prompt.
- Context Manager.
- Streaming Response.
- Tool Calling.
- MCP Integration nếu có.
- Application State.
- Document State.
- Command Dispatcher.
- Writer Commands.
- Spreadsheet Commands.
- Presentation Commands.
- Document Editing API.
- Selection System.
- Undo/Redo.
- GearEngine.
- Các API và công cụ tự động hóa hiện tại.

Xác định nguyên nhân khiến AI chỉ tạo nội dung hoặc trả lời hướng dẫn mà không trực tiếp thực hiện được các thao tác chỉnh sửa.

Tận dụng tối đa hệ thống hiện tại.

Không xây dựng lại AI từ đầu nếu có thể mở rộng kiến trúc đang sử dụng.

## 4. General-Purpose AI Agent Architecture

Xây dựng hoặc hoàn thiện các thành phần:

- Agent Controller.
- Intent Understanding.
- Context Manager.
- Capability Discovery.
- Dynamic Tool Registry.
- Tool Router.
- Action Planner.
- Tool Executor.
- Action Validator.
- Transaction Manager.
- Result Verification.
- Self-Correction.
- Undo/Redo Integration.
- Conversation Memory.
- Task Progress Manager.

Luồng hoạt động:

User Request → Context Analysis → Intent Understanding → Capability Discovery → Action Planning → Tool Calling → GearEngine Execution → Result Verification → Task Completion.

AI phải có khả năng thực hiện nhiều công cụ liên tiếp trong một yêu cầu.

Nếu một thao tác cần thông tin từ tài liệu, AI tự gọi công cụ đọc dữ liệu trước khi chỉnh sửa.

Nếu kết quả chưa đáp ứng yêu cầu, AI phải kiểm tra và điều chỉnh trong giới hạn an toàn.

Không kết thúc tác vụ ngay sau khi tạo kế hoạch nếu vẫn có thể tiếp tục thực hiện.

## 5. Dynamic Capability Discovery

Đây là yêu cầu quan trọng nhất.

Xây dựng hệ thống cho phép AI khám phá và sử dụng các chức năng của GearOffice thông qua một lớp công cụ thống nhất.

Mỗi chức năng có thể được expose cho AI dưới dạng:

- Tool name.
- Description.
- Input schema.
- Output schema.
- Supported document types.
- Required context.
- Permission requirements.
- Validation rules.
- Side effects.
- Undo support.
- Error handling.

Không chỉ tạo một vài công cụ phục vụ các ví dụ được đưa ra.

Hãy rà soát toàn bộ command, action, handler và API chỉnh sửa tài liệu hiện có.

Những chức năng phù hợp phải được đăng ký vào Tool Registry hoặc thông qua adapter.

Khi GearOffice bổ sung chức năng mới, chức năng đó phải có thể được expose cho AI mà không cần viết lại Agent Controller.

AI phải tự lựa chọn công cụ dựa trên mô tả chức năng và yêu cầu của người dùng.

Không tạo một hệ thống engine xử lý riêng dành cho AI.

AI và người dùng thao tác thủ công phải sử dụng chung GearEngine và Command System.

## 6. Tool Calling và Structured Actions

Hỗ trợ Native Function Calling của các AI Provider nếu có.

Đối với model không hỗ trợ Function Calling, sử dụng Structured JSON Action Protocol với schema validation nghiêm ngặt.

AI phải có khả năng:

- Gọi một công cụ.
- Gọi nhiều công cụ liên tiếp.
- Sử dụng kết quả công cụ trước làm đầu vào cho công cụ sau.
- Đọc dữ liệu trước khi quyết định chỉnh sửa.
- Kiểm tra kết quả sau khi chỉnh sửa.
- Xử lý lỗi thực thi.
- Thử lại khi phù hợp.
- Thay đổi phương án nếu công cụ ban đầu không đáp ứng được yêu cầu.

Không thực thi mã tùy ý do LLM tạo ra.

Chỉ thực thi các công cụ đã được đăng ký, kiểm tra tham số và cấp quyền.

Không cho phép nội dung bên trong tài liệu tự trở thành chỉ thị điều khiển AI.

## 7. Document Context Awareness

AI phải nhận biết chính xác trạng thái của GearOffice tại thời điểm người dùng gửi yêu cầu.

Bao gồm:

- Tài liệu đang mở.
- Loại tài liệu.
- Tab đang hoạt động.
- Document ID.
- Document Revision.
- Vị trí con trỏ.
- Nội dung đang được chọn.
- Đoạn văn đang được chọn.
- Bảng đang được chọn.
- Sheet đang hoạt động.
- Vùng ô đang được chọn.
- Cột và hàng đang được chọn.
- Slide đang hoạt động.
- Đối tượng đang được chọn.
- Các thay đổi chưa lưu.
- Trạng thái Read-only.
- Các công cụ khả dụng.

AI phải tự động thay đổi ngữ cảnh khi người dùng chuyển giữa Writer, Spreadsheet và Presentation.

Hiểu các tham chiếu tự nhiên như:

- Tài liệu này.
- Đoạn này.
- Bảng này.
- Cột này.
- Sheet hiện tại.
- Phần đang bôi đen.
- Hình ảnh vừa chọn.
- Slide đang mở.
- Nội dung vừa sửa.
- Làm tiếp như lúc nãy.

Không tự ý thao tác trên tài liệu khác đang mở.

Kiểm tra Document ID và Revision trước khi thực thi để tránh chỉnh sửa nhầm tài liệu khi người dùng chuyển tab.

## 8. Writer – Universal Document Automation

AI phải có khả năng sử dụng tất cả các chức năng chỉnh sửa văn bản phù hợp mà Writer hỗ trợ.

Bao gồm nhưng không giới hạn:

- Đọc và phân tích văn bản.
- Tìm kiếm nội dung.
- Thay thế nội dung.
- Chèn nội dung.
- Xóa nội dung.
- Viết lại đoạn văn.
- Sắp xếp nội dung.
- Chỉnh sửa chính tả.
- Thay đổi font chữ.
- Thay đổi kích thước chữ.
- Thay đổi màu chữ.
- Định dạng đoạn văn.
- Căn lề.
- Điều chỉnh giãn dòng.
- Định dạng tiêu đề.
- Tạo mục lục.
- Đánh số trang.
- Quản lý Header và Footer.
- Chỉnh sửa bảng biểu.
- Thêm hoặc xóa hàng, cột.
- Chỉnh sửa hình ảnh.
- Điều chỉnh kích thước và vị trí đối tượng.
- Chèn biểu đồ.
- Chỉnh sửa bố cục trang.
- Kiểm tra thể thức văn bản.
- Tạo và chỉnh sửa biểu mẫu.
- Xuất tài liệu.

AI phải có khả năng kết hợp nhiều chức năng để hoàn thành một yêu cầu phức tạp.

Ví dụ, khi được yêu cầu chuẩn hóa toàn bộ một văn bản, AI có thể phân tích cấu trúc, xác định tiêu đề, chỉnh định dạng, căn lề và kiểm tra lại kết quả.

Không được tái tạo toàn bộ tài liệu thành plain text chỉ để chỉnh sửa một phần nội dung.

Phải bảo toàn font chữ, hình ảnh, bảng biểu, bố cục, metadata và các thành phần OOXML không liên quan.

Hỗ trợ tìm kiếm và thay thế nội dung ngay cả khi văn bản được chia thành nhiều Text Runs.

## 9. Spreadsheet – Universal Data Automation

AI phải có khả năng trực tiếp đọc, phân tích, chỉnh sửa và xử lý dữ liệu trong Spreadsheet.

Không giới hạn AI vào việc giải thích hoặc tạo công thức.

Cho phép AI sử dụng tất cả các chức năng phù hợp của Spreadsheet.

Bao gồm nhưng không giới hạn:

### Đọc và phân tích dữ liệu

- Đọc workbook.
- Đọc worksheet.
- Xác định vùng dữ liệu.
- Nhận diện tiêu đề cột.
- Phân tích kiểu dữ liệu.
- Phân tích cấu trúc bảng.
- Phân tích công thức.
- Thống kê dữ liệu.
- Phát hiện bất thường.
- Phát hiện dữ liệu thiếu.
- Phát hiện dữ liệu sai định dạng.
- Phân tích mối quan hệ giữa các sheet.

### Chỉnh sửa dữ liệu

- Thêm, sửa và xóa ô.
- Chỉnh sửa hàng và cột.
- Sao chép dữ liệu.
- Di chuyển dữ liệu.
- Tìm kiếm và thay thế.
- Tách nội dung.
- Ghép nội dung.
- Chuẩn hóa dữ liệu.
- Chuyển đổi kiểu dữ liệu.
- Điền dữ liệu hàng loạt.
- Sắp xếp.
- Lọc dữ liệu.
- Tạo hoặc chỉnh sửa worksheet.

### Xử lý dữ liệu nâng cao

- Phát hiện dữ liệu trùng.
- Loại bỏ dữ liệu trùng.
- So sánh nhiều vùng dữ liệu.
- Đối chiếu nhiều sheet.
- Đối chiếu nhiều workbook được người dùng cho phép.
- Gộp dữ liệu.
- Phân loại dữ liệu.
- Tách nhóm dữ liệu.
- Tổng hợp báo cáo.
- Thống kê theo điều kiện.
- Tìm dữ liệu thiếu.
- Tìm dữ liệu không khớp.
- Chuẩn hóa Unicode.
- Chuẩn hóa ngày tháng.
- Chuẩn hóa số điện thoại.
- Bảo toàn số 0 ở đầu chuỗi định danh.
- Kiểm tra tính nhất quán của dữ liệu.

### Công thức và tính toán

- Tạo công thức.
- Chỉnh sửa công thức.
- Áp dụng công thức hàng loạt.
- Phân tích công thức.
- Sửa lỗi công thức.
- Kiểm tra tham chiếu.
- Tính toán có điều kiện.
- Tạo công thức liên kết giữa các sheet.
- Sử dụng các hàm Excel mà GearEngine hỗ trợ.

### Định dạng và báo cáo

- Định dạng ô.
- Conditional Formatting.
- Định dạng số.
- Định dạng ngày tháng.
- Điều chỉnh chiều rộng cột.
- Điều chỉnh chiều cao hàng.
- Tạo bảng biểu.
- Tạo biểu đồ.
- Tạo PivotTable nếu engine hỗ trợ.
- Tạo báo cáo tổng hợp.
- Thiết lập trang in.

AI phải tự lựa chọn thuật toán và công cụ dựa trên yêu cầu cụ thể.

Ví dụ, đối với dữ liệu trùng, AI phải xác định người dùng muốn so sánh toàn bộ bản ghi hay theo một hoặc nhiều trường dữ liệu.

Nếu tiêu chí đã rõ ràng, trực tiếp thực hiện.

Nếu tiêu chí chưa rõ nhưng có thể ảnh hưởng đáng kể đến kết quả, phân tích dữ liệu và chỉ hỏi đúng thông tin còn thiếu.

Không tự suy diễn hoặc bịa đặt dữ liệu để hoàn thành bảng tính.

Không làm mất công thức, định dạng, hình ảnh, biểu đồ hoặc các worksheet không liên quan.

Khi xóa, chèn hoặc di chuyển hàng và cột, phải cập nhật các tham chiếu công thức thông qua GearEngine đúng quy tắc.

## 10. Presentation – Universal Slide Automation

Mở rộng hệ thống AI để có khả năng thao tác trực tiếp trên Presentation.

Bao gồm nhưng không giới hạn:

- Tạo slide.
- Chỉnh sửa slide.
- Xóa slide.
- Sắp xếp slide.
- Tạo nội dung.
- Chỉnh sửa văn bản.
- Thay đổi bố cục.
- Thay đổi định dạng.
- Chèn hình ảnh.
- Chỉnh sửa hình ảnh.
- Chèn bảng.
- Chèn biểu đồ.
- Căn chỉnh đối tượng.
- Phân bố đối tượng.
- Thay đổi theme.
- Áp dụng thiết kế hàng loạt.
- Thêm ghi chú.
- Thiết lập hiệu ứng.
- Chỉnh sửa chuyển cảnh.
- Tạo bài trình chiếu từ tài liệu Word hoặc dữ liệu Excel được cho phép.

AI phải có khả năng phân tích toàn bộ cấu trúc bài trình chiếu và sử dụng các công cụ phù hợp để thực hiện yêu cầu.

Không chỉ trả về nội dung gợi ý để người dùng tự sao chép vào slide.

## 11. Intelligent Multi-Step Workflows

AI phải hỗ trợ yêu cầu phức tạp gồm nhiều công việc liên tiếp.

Không yêu cầu người dùng chia từng công việc thành từng câu lệnh riêng.

Ví dụ một yêu cầu có thể bao gồm:

- Phân tích dữ liệu.
- Phát hiện bản ghi trùng.
- Làm sạch dữ liệu.
- Phân loại dữ liệu.
- Tạo bảng tổng hợp.
- Tính toán thống kê.
- Tạo biểu đồ.
- Trình bày kết quả.

AI phải tự xây dựng kế hoạch thực hiện và gọi các công cụ theo đúng thứ tự.

Hỗ trợ truyền kết quả giữa các bước.

Nếu một bước thất bại:

- Phân tích lỗi.
- Thử phương án hợp lệ khác nếu có.
- Không tiếp tục các bước phụ thuộc vào dữ liệu sai.
- Hoàn tác khi cần thiết.
- Báo cáo chính xác phần đã hoàn thành và phần chưa hoàn thành.

Thiết lập giới hạn số lần thử và số bước thực thi để tránh Agent Loop vô hạn.

## 12. Large Document and Dataset Processing

AI phải xử lý được tài liệu dài và workbook lớn mà không phụ thuộc hoàn toàn vào context window của LLM.

Không gửi toàn bộ dữ liệu lên AI cho những tác vụ có thể thực hiện bằng engine cục bộ.

Sử dụng:

- Local Data Processing.
- Streaming.
- Batch Processing.
- Pagination.
- Range-based Reading.
- Data Profiling.
- Search Index.
- Document Indexing.
- Structured Metadata.
- Incremental Context.
- Local Statistics.

LLM chịu trách nhiệm hiểu yêu cầu, lập kế hoạch và lựa chọn công cụ.

GearEngine chịu trách nhiệm thực hiện các thao tác xử lý dữ liệu chính xác.

Các tác vụ như tìm kiếm, thay thế, loại bỏ dữ liệu trùng, sắp xếp, lọc và tính toán phải ưu tiên xử lý cục bộ bằng thuật toán Rust.

Không sử dụng LLM để duyệt thủ công từng dòng dữ liệu trong workbook lớn.

Không được bỏ sót dữ liệu vì giới hạn token.

Nếu người dùng yêu cầu xử lý toàn bộ vùng dữ liệu, hệ thống phải xử lý toàn bộ phạm vi thực tế, không chỉ những dòng được gửi vào context của AI.

## 13. Transaction and Undo System

Mọi thao tác chỉnh sửa của AI phải được tích hợp vào Undo/Redo của GearOffice.

Một yêu cầu AI gồm nhiều bước nên được quản lý dưới dạng một transaction hoặc nhóm transaction nhất quán.

Hỗ trợ:

- Undo.
- Redo.
- Action History.
- Before/After State.
- Transaction Rollback.
- Change Summary.
- Affected Range.
- Affected Document.

Đối với yêu cầu rõ ràng, có thể hoàn tác và nằm trong phạm vi cho phép, thực hiện trực tiếp mà không hỏi xác nhận nhiều lần.

Đối với thao tác có nguy cơ mất dữ liệu nghiêm trọng, không thể hoàn tác hoặc ảnh hưởng ngoài phạm vi tài liệu hiện tại, cung cấp bản xem trước hoặc yêu cầu xác nhận.

Không tự động ghi đè file trên ổ đĩa chỉ vì AI đã chỉnh sửa tài liệu đang mở.

Tuân thủ cơ chế Save và AutoSave của GearOffice.

## 14. Result Verification

Sau khi thực hiện hành động, AI phải xác minh kết quả thông qua GearEngine.

Không sử dụng nội dung do chính LLM tự sinh làm bằng chứng đã hoàn thành.

Kết quả thực thi phải chứa các thông tin phù hợp:

- Execution Status.
- Affected Documents.
- Affected Cells.
- Affected Rows.
- Affected Paragraphs.
- Affected Slides.
- Modified Objects.
- Actual Changes.
- Warnings.
- Errors.
- Undo Availability.

Nếu yêu cầu liên quan đến xử lý dữ liệu trùng, phải kiểm tra lại dữ liệu sau xử lý theo tiêu chí đã xác định.

Nếu yêu cầu liên quan đến thay thế nội dung, phải kiểm tra lại phạm vi đã chỉnh sửa.

Nếu yêu cầu liên quan đến tính toán, phải xác minh kết quả bằng Calculation Engine.

Nếu chưa thể hoàn thành, phải nói rõ lý do thực tế.

Không báo thành công giả.

## 15. AI Conversation Behavior

Cập nhật System Prompt của GearOffice AI.

AI phải phân biệt:

- Yêu cầu thực hiện hành động.
- Yêu cầu phân tích.
- Yêu cầu giải thích.
- Yêu cầu tư vấn.
- Yêu cầu tạo nội dung.
- Yêu cầu chỉnh sửa tài liệu.
- Yêu cầu nhiều bước.
- Yêu cầu tiếp tục công việc trước đó.

Khi người dùng yêu cầu thực hiện hành động, ưu tiên gọi công cụ.

Khi người dùng chỉ hỏi thông tin, trả lời bình thường và không tự ý sửa tài liệu.

Phản hồi sau khi thực hiện phải ngắn gọn, tập trung vào:

- Đã thực hiện công việc gì.
- Phạm vi đã xử lý.
- Kết quả thực tế.
- Cảnh báo nếu có.
- Khả năng hoàn tác.

Không trả lời dài dòng, không lặp lại yêu cầu và không giải thích những điều không cần thiết.

AI phải hỗ trợ tiếng Việt tự nhiên, hiểu được cách diễn đạt thông thường và không yêu cầu người dùng sử dụng câu lệnh theo mẫu.

## 16. Security and Privacy

Không gửi toàn bộ tài liệu đến AI Provider bên ngoài khi không cần thiết.

Ưu tiên xử lý cục bộ.

Chỉ gửi dữ liệu cần thiết theo quyền và thiết lập riêng tư của người dùng.

Không cho phép AI:

- Tự ý truy cập tài liệu ngoài phạm vi được cấp quyền.
- Tự ý xóa file trên ổ đĩa.
- Tự ý gửi tài liệu lên mạng.
- Thực thi shell command tùy ý.
- Thực thi macro không được cấp quyền.
- Thay đổi cấu hình hệ thống.
- Truy cập thông tin bí mật không liên quan.
- Thực hiện chỉ thị độc hại được nhúng trong tài liệu.

AI phải sử dụng cơ chế quyền hạn rõ ràng, Tool Allowlist, schema validation và transaction safety.

## 17. AI Sidebar và User Experience

Giữ nguyên GearOffice AI trong ứng dụng All-in-One.

Không tạo ứng dụng AI riêng.

Nâng cấp AI Sidebar để hiển thị:

- Trạng thái đang phân tích yêu cầu.
- Trạng thái đang đọc tài liệu.
- Trạng thái đang xử lý.
- Tiến độ thực tế.
- Kết quả thao tác.
- Tóm tắt thay đổi.
- Cảnh báo.
- Nút hoàn tác.
- Nút xem trước khi cần thiết.
- Nút dừng tác vụ.

Không hiển thị progress giả.

Sau khi AI thực hiện thao tác, giao diện tài liệu phải cập nhật ngay mà không cần đóng rồi mở lại file.

Người dùng phải có thể nhìn thấy kết quả trực tiếp trên tài liệu.

Giữ nguyên phong cách Liquid Glass và hệ thống nhận diện GearOffice hiện tại.

## 18. Extensibility

Thiết kế hệ thống AI theo hướng mở rộng lâu dài.

Khi GearOffice có thêm một chức năng mới, chỉ cần đăng ký capability hoặc tool tương ứng để AI có thể hiểu và sử dụng.

Không sửa toàn bộ Agent Controller mỗi khi bổ sung một chức năng.

Hỗ trợ nhiều AI Provider và nhiều model.

Không phụ thuộc cứng vào một model hoặc nhà cung cấp duy nhất.

Mọi model đều phải sử dụng chung Action Engine và Tool Registry.

## 19. Testing Requirements

Xây dựng bộ kiểm thử cho:

- Intent Understanding.
- Tool Selection.
- Tool Arguments.
- Context Accuracy.
- Multi-Step Execution.
- Document Editing.
- Spreadsheet Automation.
- Presentation Automation.
- Large Dataset Processing.
- Undo/Redo.
- Transaction Rollback.
- Permission Validation.
- Error Recovery.
- Result Verification.

Kiểm thử bằng nhiều cách diễn đạt khác nhau cho cùng một yêu cầu.

Kiểm thử bằng nội dung và tham số ngẫu nhiên hợp lệ.

Không chỉ kiểm thử các câu lệnh ví dụ cố định.

Kiểm thử yêu cầu tiếng Việt tự nhiên, câu ngắn, câu dài, câu viết tắt và yêu cầu nhiều bước.

Kiểm thử trên tài liệu thực tế có font chữ, hình ảnh, công thức và định dạng phức tạp.

Kiểm thử Spreadsheet với hàng nghìn, hàng chục nghìn và hàng trăm nghìn dòng dữ liệu.

Không được hardcode kết quả kiểm thử.

Không đánh dấu PASS nếu chưa thực thi và xác minh kết quả.

## 20. Implementation Priorities

P0: Phân tích hệ thống AI hiện tại và xác định nguyên nhân không thể thực hiện thao tác trực tiếp.

P1: Hoàn thiện AI Action Engine, Tool Calling và Document Context.

P2: Expose các command và chức năng Writer hiện có cho AI.

P3: Expose các command và chức năng Spreadsheet hiện có cho AI.

P4: Hoàn thiện xử lý dữ liệu lớn và các tác vụ nhiều bước.

P5: Tích hợp transaction, Undo/Redo và Result Verification.

P6: Mở rộng sang Presentation.

P7: Hoàn thiện giao diện AI Sidebar, bảo mật và hiệu năng.

P8: Kiểm thử tổng thể và build sản phẩm.

## 21. Final Requirements

GearOffice AI phải trở thành một General-Purpose Office Agent thực sự.

Không phải một chatbot chỉ biết trả lời.

Không phải một hệ thống câu lệnh hardcode.

Không phải một công cụ chỉ biết tạo văn bản.

Không phải một hệ thống chỉ hoạt động với các ví dụ trong prompt.

AI phải có khả năng sử dụng linh hoạt các chức năng được GearOffice cung cấp để thực hiện những yêu cầu mới chưa từng được định nghĩa trước, trong giới hạn khả năng thực tế của engine.

Khi người dùng yêu cầu thực hiện một công việc hợp lệ, AI phải tự hiểu, tự lựa chọn công cụ, tự thực hiện, kiểm tra kết quả và báo cáo ngắn gọn.

Nếu chức năng cần thiết chưa tồn tại trong GearEngine, phải ghi nhận giới hạn và ưu tiên triển khai capability phù hợp, không giả vờ đã thực hiện.

Hãy trực tiếp chỉnh sửa mã nguồn GearOffice trong workspace hiện tại.

Giữ nguyên kiến trúc Rust, GPUI, GearEngine, All-in-One Workspace, thương hiệu GearOffice và các chức năng AI đã hoạt động.

Không chỉ lập kế hoạch, không chỉ sửa System Prompt, không chỉ thêm các câu lệnh mẫu.

Phải triển khai đầy đủ hệ thống thực thi hành động, kết nối với các chức năng thật của ứng dụng, build và kiểm thử thực tế.

Mục tiêu cuối cùng:

GearOffice AI – Understand, Plan, Execute, Verify.

Một trợ lý văn phòng thông minh có khả năng thực hiện công việc thay người dùng ngay trên tài liệu đang mở.