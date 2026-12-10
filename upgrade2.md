# GEAROFFICE AI – CRITICAL TOOL EXECUTION FIX & AUTONOMOUS AGENT UPGRADE

## 1. Vấn đề nghiêm trọng hiện tại

Hệ thống GearOffice AI đã được nâng cấp giao diện Processing Panel nhưng vẫn chưa thực hiện được các thao tác thực tế trên Spreadsheet.

AI có thể tạo ra structured action như:

{"tool":"xlsx_get_cells","args":{"sheet":"Danh sách tài khoản","range":"A1:H6","kind":"text"}}

Hoặc các lệnh xlsx_set_cells và những công cụ tương tự.

Tuy nhiên, các lệnh này đang được hiển thị dưới dạng văn bản trong khung chat thay vì được chuyển đến hệ thống thực thi.

AI báo trạng thái Hoàn thành mặc dù tài liệu chưa được chỉnh sửa.

Người dùng phải nhắc lại yêu cầu nhiều lần nhưng AI vẫn tiếp tục sinh lệnh đọc dữ liệu mà không thực hiện công việc.

Đây là lỗi nghiêm trọng trong hệ thống AI Agent.

Không được coi việc nâng cấp giao diện, thêm Processing Panel hoặc sửa System Prompt là đã giải quyết vấn đề.

Hãy trực tiếp tìm nguyên nhân gốc trong mã nguồn và sửa triệt để.

## 2. Trace toàn bộ AI Execution Pipeline

Kiểm tra đường đi thực tế của một yêu cầu từ khi người dùng gửi tin nhắn đến khi tài liệu được chỉnh sửa.

Kiểm tra:

- AI API Request Builder.
- Provider Adapter.
- Streaming Response Handler.
- Message Parser.
- Native Tool Call Parser.
- JSON Action Parser.
- Tool Registry.
- Tool Dispatcher.
- Tool Executor.
- Spreadsheet Command Handler.
- Document Model.
- Application State.
- GPUI Render Pipeline.
- Agent Execution Loop.
- Completion State.

Xác định chính xác tại bước nào tool call bị chuyển thành assistant text thay vì được thực thi.

Kiểm tra cấu trúc JSON thực tế mà API hiện tại trả về.

Không giả định rằng mọi API đều trả về native tool_calls.

Đặc biệt kiểm tra sự tương thích giữa các trường tool, name, args, arguments, function và tool_calls.

Nếu schema giữa AI Provider và GearOffice không đồng nhất, xây dựng adapter chuẩn hóa chúng về cấu trúc action nội bộ.

Không chỉ dựa vào những tên hàm hoặc schema được mô tả trong prompt. Phải đối chiếu với implementation thực tế.

## 3. Native Tool Calling và JSON Action Fallback

Hỗ trợ đầy đủ các trường hợp:

- Native tool_calls.
- Function calling.
- Structured JSON response.
- JSON trong assistant message.
- JSON trong Markdown code block.
- Nhiều tool call trong cùng một response.
- Streaming tool call bị chia thành nhiều chunk.
- Nhiều structured action liên tiếp.
- Tool arguments được trả về dưới dạng object hoặc JSON string.

Đối với provider không hỗ trợ Native Tool Calling, xây dựng Structured Action Protocol đáng tin cậy.

Chỉ phân tích action trong phản hồi của lượt Agent được phép thực thi công cụ.

Không thực thi JSON ngẫu nhiên nằm trong tài liệu hoặc nội dung hội thoại thông thường.

Sau khi nhận được action hợp lệ:

1. Chuẩn hóa schema.
2. Xác định công cụ tương ứng.
3. Validate tham số.
4. Xác định tài liệu đích.
5. Dispatch action.
6. Thực thi handler.
7. Nhận kết quả thật.
8. Chuyển kết quả trở lại Agent.

Không đưa structured action vào assistant message thay cho việc thực thi.

Không chỉ ẩn JSON khỏi giao diện mà bỏ qua thực thi công cụ.

## 4. Xây dựng Agent Execution Loop thực sự

Đây là yêu cầu bắt buộc.

Hiện tại hệ thống có dấu hiệu chỉ gọi AI API một lần cho mỗi tin nhắn người dùng.

Hãy kiểm tra và triển khai Agent Loop có khả năng thực hiện nhiều lượt gọi API và nhiều tool call trong cùng một yêu cầu.

Luồng thực thi:

User Request
→ LLM Request
→ Tool Call Detection
→ Tool Validation
→ Local Tool Execution
→ Tool Result
→ LLM Continuation
→ Next Tool Call
→ Local Tool Execution
→ Result Verification
→ Final Response.

Ví dụ, khi AI cần đọc bảng tính trước khi chỉnh sửa:

- AI gọi công cụ đọc.
- GearOffice thực sự đọc dữ liệu.
- Kết quả đọc được gửi trở lại API.
- AI phân tích kết quả.
- AI gọi công cụ chỉnh sửa.
- GearOffice thực sự chỉnh sửa.
- AI kiểm tra lại kết quả.
- AI báo cáo hoàn thành.

Toàn bộ quá trình phải diễn ra trong một yêu cầu duy nhất của người dùng.

Không yêu cầu người dùng gửi thêm tin nhắn để kích hoạt bước tiếp theo.

Không kết thúc Agent Loop ngay sau khi nhận được tool call đầu tiên.

Không kết thúc tác vụ nếu mới thực hiện thao tác đọc nhưng chưa thực hiện yêu cầu chỉnh sửa.

Hỗ trợ giới hạn số vòng lặp, timeout, cancellation, retry và phát hiện vòng lặp không có tiến triển.

## 5. Completion State Management

Loại bỏ cơ chế đánh dấu Hoàn thành chỉ vì API đã trả về hết nội dung.

Phân biệt:

- Model Response Completed.
- Tool Call Received.
- Tool Execution Started.
- Tool Execution Completed.
- Document Mutation Completed.
- Verification Completed.
- Agent Task Completed.

Chỉ đánh dấu Agent Task Completed khi yêu cầu của người dùng đã được thực hiện và xác minh.

Nếu AI chỉ sinh ra JSON mà không thực thi, trạng thái phải là Failed hoặc Incomplete.

Nếu công cụ không tồn tại, thông báo công cụ chưa được hỗ trợ.

Nếu công cụ thực thi thất bại, hiển thị lỗi thực tế.

Nếu người dùng yêu cầu chỉnh sửa nhưng không có thay đổi nào xảy ra, không được báo thành công trừ trường hợp đã xác minh dữ liệu hiện tại vốn đáp ứng yêu cầu.

Không tạo trạng thái hoàn thành giả.

## 6. Direct Spreadsheet Mutation Engine

AI phải có khả năng chỉnh sửa trực tiếp bảng tính đang mở trong GearOffice, tương đương khả năng chỉnh sửa Writer hiện tại.

Rà soát toàn bộ Spreadsheet Command System.

Kết nối các AI Tool với chính những command mà giao diện Spreadsheet đang sử dụng.

Không xây dựng một workbook model riêng dành cho AI.

Không chỉnh sửa một bản sao dữ liệu rồi bỏ qua workbook thực tế đang hiển thị.

Các action phải tác động trực tiếp lên active workbook hoặc tài liệu đích đã được xác định.

Hỗ trợ toàn bộ nhóm chức năng hiện có:

- Đọc dữ liệu.
- Chỉnh sửa ô.
- Chỉnh sửa vùng dữ liệu.
- Xóa nội dung ô.
- Xóa hàng và cột.
- Chèn hàng và cột.
- Di chuyển dữ liệu.
- Tìm kiếm và thay thế.
- Sắp xếp.
- Lọc.
- Loại bỏ dữ liệu trùng.
- Chuẩn hóa dữ liệu.
- Phân loại dữ liệu.
- Định dạng.
- Chỉnh sửa công thức.
- Tính toán.
- Tạo biểu đồ.
- Quản lý worksheet.
- Tổng hợp và phân tích dữ liệu.

Danh sách trên không phải giới hạn capability.

AI phải có thể sử dụng tất cả các chức năng phù hợp được đăng ký trong GearOffice.

Không hardcode theo ví dụ hoặc nội dung cụ thể của người dùng.

## 7. Spreadsheet State Synchronization

Sau mỗi thao tác chỉnh sửa thành công:

- Cập nhật Workbook Model.
- Cập nhật Worksheet Model.
- Cập nhật Cell Store.
- Cập nhật Document Revision.
- Đánh dấu tài liệu Modified.
- Invalidate các cache liên quan.
- Tính toán lại các công thức phụ thuộc.
- Cập nhật viewport.
- Thông báo thay đổi đến GPUI.
- Render lại vùng dữ liệu.
- Ghi nhận Undo/Redo.

Sử dụng cơ chế cập nhật state và notification phù hợp với kiến trúc GPUI hiện tại.

Không chỉ cập nhật biến nội bộ của AI.

Người dùng phải nhìn thấy kết quả ngay lập tức trên bảng tính.

Không yêu cầu đóng và mở lại file.

Không thay đổi định dạng, công thức, hình ảnh hoặc dữ liệu ngoài phạm vi người dùng yêu cầu.

Tôn trọng cơ chế Save và AutoSave hiện tại.

## 8. Unified Command Bridge

Xây dựng lớp kết nối thống nhất giữa AI và các chức năng của GearOffice.

Kiến trúc:

GearOffice AI
→ Dynamic Tool Registry
→ Command Bridge
→ Existing Application Commands
→ GearEngine
→ Document State
→ GPUI.

Mỗi công cụ phải có:

- Tool ID.
- Description.
- Input Schema.
- Output Schema.
- Target Document Type.
- Required Context.
- Permission.
- Actual Handler.
- Execution Result.
- Undo Capability.

Không đăng ký công cụ chưa có handler thực tế.

Không tạo handler chỉ trả về success mà không chỉnh sửa dữ liệu.

Khi GearOffice được bổ sung chức năng mới, có thể đăng ký thêm capability cho AI mà không cần viết lại Agent Controller.

## 9. Action-First Behavior

AI phải ưu tiên thực hiện yêu cầu của người dùng.

Nếu yêu cầu rõ ràng:

- Không hỏi lại.
- Không yêu cầu xác nhận không cần thiết.
- Không hướng dẫn thao tác thủ công.
- Không chỉ mô tả kế hoạch.
- Không yêu cầu người dùng nhắc lại.
- Không yêu cầu tải lại tài liệu đang mở.
- Không nói sẽ thực hiện rồi kết thúc tác vụ.

AI phải chủ động sử dụng công cụ để bổ sung thông tin còn thiếu từ tài liệu.

Nếu có thể đọc tài liệu để xác định phạm vi cần xử lý, trực tiếp đọc.

Nếu có thể chỉnh sửa bằng công cụ, trực tiếp chỉnh sửa.

Nếu có thể kiểm tra kết quả, trực tiếp kiểm tra.

Chỉ yêu cầu xác nhận khi phạm vi thực sự mơ hồ, thao tác không thể hoàn tác, có nguy cơ vượt quyền hoặc ảnh hưởng nghiêm trọng ngoài yêu cầu.

## 10. Loại bỏ giới hạn nghiệp vụ không cần thiết

Rà soát System Prompt và Permission Policy hiện tại.

Loại bỏ các yêu cầu xác nhận cứng nhắc gây cản trở những thao tác xử lý dữ liệu thông thường.

Cho phép AI thực hiện theo yêu cầu của người dùng:

- Phân loại dữ liệu.
- Chuẩn hóa dữ liệu.
- Nhận diện đặc điểm của dữ liệu.
- Điền thông tin theo quy tắc được cung cấp.
- Suy luận thông tin từ dữ liệu hiện có.
- Phân loại giới tính theo họ tên khi người dùng yêu cầu.
- Tự động xử lý hàng loạt.
- Áp dụng các điều kiện nghiệp vụ.
- Sửa dữ liệu theo tiêu chí được chỉ định.

Không chặn toàn bộ tác vụ chỉ vì dữ liệu chứa họ tên, giới tính hoặc thông tin cá nhân.

Cho phép thực hiện các thao tác hợp lệ trên dữ liệu mà người dùng có quyền xử lý.

Đối với phân loại giới tính theo họ tên, cho phép AI thực hiện trực tiếp khi được yêu cầu mà không bắt buộc xác nhận từng dòng.

Phân biệt dữ liệu do người dùng cung cấp, dữ liệu đã xác minh và dữ liệu được AI suy luận.

Những trường hợp không chắc chắn có thể được đánh dấu hoặc báo cáo riêng.

Không tự coi kết quả suy luận là thông tin nhân thân đã được xác minh.

Không áp dụng giới hạn không cần thiết cho các tác vụ thông thường, nhưng vẫn bảo vệ dữ liệu nhạy cảm khỏi việc gửi ra API bên ngoài trái phép.

## 11. Intelligent Document Context

AI phải nhận biết:

- Active Document ID.
- Active Document Type.
- Active Worksheet.
- Current Selection.
- Active Cell.
- Used Range.
- Table Structure.
- Column Headers.
- Merged Cells.
- Group Header Rows.
- Data Rows.
- Summary Rows.
- Current Document Revision.
- Previous User Request.
- Previous Tool Results.
- Previous Action History.

Đối với Spreadsheet, không sử dụng số lượng từ của Writer làm context chính.

Không hiển thị Document: 452 words cho bảng tính như thể đó là văn bản Word.

Thay vào đó, hiển thị thông tin phù hợp:

- Tên workbook.
- Tên worksheet.
- Vùng đang chọn.
- Số hàng dữ liệu.
- Số cột dữ liệu.

Thông tin phải được lấy từ document model thật.

AI phải tự hiểu các yêu cầu nối tiếp dựa trên hội thoại và action history.

Không lặp lại việc đọc cùng một vùng dữ liệu nếu đã có kết quả hợp lệ và document revision chưa thay đổi.

## 12. Autonomous Multi-Step Processing

AI phải có khả năng tự hoàn thành các công việc gồm nhiều bước.

Không giới hạn mỗi tin nhắn chỉ được thực hiện một action.

Nếu yêu cầu cần đọc, phân tích, chỉnh sửa và kiểm tra, AI phải hoàn thành tất cả các bước.

Đối với những tác vụ xác định như lọc, sắp xếp, tìm kiếm, thay thế, xóa dữ liệu trùng và tổng hợp số liệu, sử dụng thuật toán Rust cục bộ.

Không gửi hàng trăm nghìn dòng dữ liệu lên LLM để xử lý thủ công.

Hỗ trợ batch mutation và xử lý toàn bộ vùng dữ liệu.

Không bỏ sót dữ liệu do giới hạn context window.

Không lặp vô hạn những tool call đọc dữ liệu giống nhau.

## 13. AI Processing Panel Fix

Giữ nguyên giao diện thu gọn bằng Chevron đã được triển khai.

Tuy nhiên, cần kết nối Processing Panel với các event thực thi thật.

Các trạng thái phải lấy từ Agent Runtime:

- Understanding Request.
- Reading Document.
- Planning Actions.
- Executing Tools.
- Updating Document.
- Verifying Result.
- Completed.
- Failed.
- Cancelled.

Không dùng thời gian phản hồi API để giả lập thời gian hoàn thành toàn bộ tác vụ.

Không hiển thị raw JSON trong assistant message.

Tool Call và Tool Result phải được quản lý như event riêng biệt.

Processing Panel mặc định thu gọn.

Khi người dùng mở rộng, hiển thị nhật ký thực hiện công việc dễ hiểu, không hiển thị suy luận nội bộ riêng tư của mô hình.

Chỉ hiển thị reasoning summary nếu provider cung cấp loại tóm tắt được phép hiển thị.

Nhật ký phải phản ánh chính xác các thao tác đã thực hiện.

Không tạo nhật ký giả.

## 14. Tool Result Protocol

Mỗi công cụ phải trả về kết quả có cấu trúc phù hợp, bao gồm:

- Execution ID.
- Tool ID.
- Success.
- Status.
- Target Document.
- Target Worksheet.
- Affected Range.
- Affected Cells.
- Affected Rows.
- Modified Objects.
- Document Revision.
- Warnings.
- Errors.
- Undo Available.

Kết quả phải được tạo từ quá trình thực thi thực tế.

Không cho phép LLM tự tạo Execution Result để xác nhận thành công.

Sau khi thực hiện thao tác, sử dụng công cụ đọc hoặc kiểm tra thích hợp để xác minh document model đã thay đổi đúng yêu cầu.

## 15. Transaction, Undo và Retry Safety

Mọi thay đổi của AI phải được tích hợp với Undo/Redo.

Hỗ trợ:

- Transaction Group.
- Before State.
- After State.
- Rollback.
- Action History.
- Idempotency Key.
- Revision Validation.

Nếu API timeout sau khi công cụ đã thực thi thành công, không được thực thi lại cùng thao tác một cách mù quáng.

Nếu người dùng chuyển tab trong quá trình AI xử lý, không được chỉnh sửa nhầm tài liệu.

Nếu một tác vụ nhiều bước thất bại, rollback những thay đổi phụ thuộc khi cần thiết hoặc báo rõ phần đã hoàn thành.

## 16. Bắt buộc thực hiện End-to-End Testing

Không chỉ kiểm thử parser hoặc unit test riêng lẻ.

Phải kiểm thử toàn bộ luồng:

User Message
→ External AI API
→ Tool Call
→ Dispatcher
→ GearEngine
→ Document Mutation
→ GPUI Refresh
→ Verification
→ Final Response.

Tạo test cho các nhóm yêu cầu:

- Chỉnh sửa dữ liệu.
- Xóa dữ liệu.
- Thay thế nội dung.
- Phân loại dữ liệu.
- Loại bỏ dữ liệu trùng.
- Chỉnh sửa định dạng.
- Chỉnh sửa công thức.
- Tác vụ nhiều bước.
- Yêu cầu nối tiếp.
- Xử lý workbook lớn.

Sử dụng nhiều nội dung, tên sheet, phạm vi và tham số khác nhau.

Không hardcode câu lệnh trong ảnh hoặc những ví dụ người dùng đã đưa ra.

Kiểm thử cả trường hợp API trả về JSON dưới dạng văn bản thay vì native tool_calls.

Kiểm thử nhiều tool call trong một response.

Kiểm thử công cụ đọc được gọi trước công cụ chỉnh sửa.

Phải kiểm tra giá trị thật trong workbook sau khi Agent hoàn thành.

Không đánh dấu PASS chỉ vì AI trả về câu trả lời đúng hoặc sinh đúng JSON.

## 17. Acceptance Criteria

Chỉ coi lỗi được giải quyết khi:

- AI Tool Call được thực thi thật.
- AI có thể đọc dữ liệu và tiếp tục chỉnh sửa trong cùng một yêu cầu.
- Spreadsheet thay đổi ngay trên giao diện.
- Không cần người dùng nhắc lại để tiếp tục thực thi.
- Không xuất hiện raw JSON trong chat thông thường.
- Trạng thái Hoàn thành phản ánh đúng kết quả.
- Undo/Redo hoạt động.
- Dữ liệu ngoài phạm vi chỉnh sửa được bảo toàn.
- Các tác vụ đa dạng được xử lý mà không hardcode.
- Writer, Spreadsheet và Presentation sử dụng chung Agent Architecture.
- Giữ nguyên API Provider đang sử dụng.
- Giữ nguyên kiến trúc GearOffice All-in-One.
- Không làm mất các chức năng AI đã hoạt động.
- Không làm mất Legal Intelligence và các chức năng đã triển khai trước đó.

## 18. Yêu cầu triển khai ngay

Dừng việc bổ sung tính năng giao diện mới cho AI cho đến khi sửa xong lỗi thực thi.

Ưu tiên tuyệt đối:

P0: Tool Call Parser và Provider Adapter.

P1: Agent Execution Loop.

P2: Tool Dispatcher và Actual Handler.

P3: Spreadsheet Mutation và GPUI State Synchronization.

P4: Result Verification và Completion State.

P5: End-to-End Testing.

P6: Mở rộng capability và tối ưu Agent.

Hãy trực tiếp sửa mã nguồn trong workspace GearOffice hiện tại.

Không chỉ giải thích vấn đề.

Không chỉ thay đổi System Prompt.

Không chỉ ẩn JSON.

Không chỉ tạo thêm Processing Panel.

Không tạo tool giả.

Không báo hoàn thành nếu chưa chứng minh được tài liệu đã thực sự thay đổi.

Sau khi sửa, build ứng dụng, chạy kiểm thử và báo cáo chính xác:

- Nguyên nhân gốc của lỗi.
- Các file mã nguồn đã sửa.
- Luồng thực thi trước và sau khi sửa.
- Các công cụ đã được kết nối.
- Kết quả kiểm thử thực tế.
- Những chức năng còn thiếu hoặc chưa xác minh.

Mục tiêu cuối cùng: GearOffice AI phải thực sự làm việc thay người dùng, không phải chỉ mô tả công việc mà nó định làm.