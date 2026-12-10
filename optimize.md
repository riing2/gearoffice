# GEAROFFICE – EXTREME NATIVE PERFORMANCE & INSTANT STARTUP

## 1. PERFORMANCE FIRST PHILOSOPHY

GearOffice là một ứng dụng văn phòng All-in-One được phát triển bằng Rust và GPUI, tích hợp Writer, Spreadsheet, Presentation, PDF Editor và GearOffice AI.

Hiệu năng phải được đặt ở mức ưu tiên kiến trúc cao nhất, đồng thời bảo đảm tính chính xác, tính toàn vẹn dữ liệu, khả năng tương thích tài liệu và bảo mật.

GearOffice phải tận dụng tối đa những lợi thế của Rust:

- Native execution.
- Zero-cost abstractions.
- Memory safety.
- Efficient memory management.
- Multithreading.
- Low runtime overhead.
- GPU acceleration.
- Predictable performance.

Không chấp nhận việc ứng dụng sử dụng Rust nhưng có tốc độ khởi động và mức tiêu thụ tài nguyên không tương xứng với một ứng dụng native.

Mục tiêu là tạo ra một trong những bộ phần mềm văn phòng có tốc độ phản hồi và hiệu quả sử dụng tài nguyên tốt nhất trong phạm vi chức năng được hỗ trợ.

Không xây dựng lại toàn bộ dự án.

Không tách GearOffice thành nhiều ứng dụng.

Không làm mất những tính năng đã triển khai.

Không thay đổi hệ thống DeepSeek AI nếu không liên quan đến hiệu năng.

---

## 2. STARTUP PERFORMANCE AUDIT

Hiện tại GearOffice mất vài giây để khởi động.

Hãy xác định chính xác nguyên nhân thông qua profiling thực tế.

Đo thời gian của từng giai đoạn:

- Process initialization.
- Dynamic library loading.
- Rust application initialization.
- GPUI initialization.
- GPU device initialization.
- Window creation.
- First frame rendering.
- Theme initialization.
- Font discovery.
- Font loading.
- Configuration loading.
- Recent document loading.
- Template loading.
- Writer initialization.
- Spreadsheet initialization.
- Presentation initialization.
- PDF Engine initialization.
- AI Provider initialization.
- Legal Knowledge Base initialization.
- Plugin initialization.
- Network requests.
- Update checking.
- Session restoration.

Xây dựng Startup Trace để xác định critical path từ khi khởi động process đến khi cửa sổ đầu tiên xuất hiện và có thể tương tác.

Không tối ưu dựa trên phỏng đoán.

Không chỉ đo thời gian tổng thể mà phải xác định từng thành phần gây chậm.

Sử dụng Windows Performance Recorder, Windows Performance Analyzer, ETW, Rust tracing, flamegraph hoặc công cụ profiling phù hợp với môi trường thực tế.

---

## 3. INSTANT STARTUP ARCHITECTURE

Thay đổi chiến lược khởi động theo nguyên tắc:

Render First. Initialize On Demand.

Khi người dùng mở GearOffice, chỉ khởi tạo những thành phần tối thiểu cần thiết để hiển thị cửa sổ và giao diện có thể tương tác.

Không chờ toàn bộ hệ thống hoàn tất rồi mới hiển thị ứng dụng.

Critical Startup Path chỉ nên bao gồm:

1. Khởi tạo application runtime.
2. Đọc cấu hình tối thiểu.
3. Khởi tạo GPUI và GPU backend cần thiết.
4. Tạo cửa sổ.
5. Hiển thị giao diện đầu tiên.
6. Cho phép người dùng tương tác.

Những thành phần không cần thiết phải được trì hoãn hoặc khởi tạo theo nhu cầu.

Không sử dụng sleep, artificial delay hoặc splash screen kéo dài giả tạo.

Không bắt người dùng chờ quá trình kiểm tra cập nhật, quét font, kết nối AI hoặc tải template.

Không hiển thị một cửa sổ trống chỉ để đạt chỉ số startup thấp.

Giao diện đầu tiên phải thực sự phản hồi được.

---

## 4. LAZY INITIALIZATION

Triển khai Lazy Initialization cho các module.

### Writer

Chỉ khởi tạo Document Layout Engine, document resources và các thành phần chuyên dụng khi người dùng tạo hoặc mở văn bản.

### Spreadsheet

Chỉ khởi tạo Calculation Engine, formula registry cần thiết và workbook resources khi người dùng mở hoặc tạo bảng tính.

### Presentation

Chỉ khởi tạo Slide Engine, animation resources và presentation assets khi người dùng sử dụng Presentation.

### PDF Editor

Chỉ khởi tạo PDF Engine, PDF renderer, OCR engine và các thư viện chuyên dụng khi thực sự cần xử lý PDF.

Không nạp toàn bộ PDF resources ngay khi khởi động GearOffice.

### GearOffice AI

Chỉ khởi tạo những thành phần chuyên dụng khi người dùng mở hoặc sử dụng AI.

Không gọi DeepSeek API khi khởi động ứng dụng.

Không kiểm tra kết nối API theo cách blocking.

Không tải toàn bộ conversation history vào bộ nhớ khi không sử dụng.

### Legal Intelligence

Không tải toàn bộ cơ sở dữ liệu pháp luật vào RAM khi khởi động.

Sử dụng lazy database connection, indexed queries và on-demand retrieval.

Sử dụng OnceLock, LazyLock hoặc các cơ chế phù hợp nếu chúng tương thích với kiến trúc hiện tại.

Không áp dụng lazy initialization máy móc cho các tài nguyên bắt buộc của critical startup path.

---

## 5. ASYNCHRONOUS INITIALIZATION

Các tác vụ không cần thiết cho first frame phải được thực hiện bất đồng bộ hoặc trì hoãn.

Bao gồm:

- Font discovery.
- Template indexing.
- Recent document indexing.
- Thumbnail generation.
- Update checking.
- Legal database indexing.
- AI configuration validation.
- Session restoration.
- Cache cleanup.
- Resource preloading.

Không block GPUI main thread.

Không khởi tạo quá nhiều background task đồng thời gây tranh chấp CPU, RAM hoặc ổ đĩa.

Sử dụng task scheduler có mức ưu tiên.

Ưu tiên:

- Critical UI Tasks.
- User-triggered Tasks.
- Active Document Tasks.
- Background Initialization.
- Low Priority Maintenance.

Tạm dừng hoặc giảm ưu tiên các tác vụ nền khi người dùng đang thao tác.

Không tạo một async runtime riêng cho từng module.

Tận dụng runtime và thread pool dùng chung phù hợp với kiến trúc hiện tại.

---

## 6. DIRECT DOCUMENT STARTUP

Khi người dùng nhấn đúp file từ Windows Explorer:

- Nhận diện loại tài liệu ngay.
- Mở trực tiếp module tương ứng.
- Không bắt buộc hiển thị Home Screen trước.
- Không khởi tạo các module không liên quan.
- Ưu tiên tài nguyên cho tài liệu được yêu cầu.

Nếu mở DOCX, chỉ khởi tạo các thành phần Writer cần thiết.

Nếu mở XLSX, chỉ khởi tạo các thành phần Spreadsheet cần thiết.

Nếu mở PPTX, chỉ khởi tạo các thành phần Presentation cần thiết.

Nếu mở PDF, chỉ khởi tạo các thành phần PDF Editor cần thiết.

Nếu GearOffice đang chạy, ưu tiên chuyển yêu cầu mở tài liệu đến instance hiện tại theo kiến trúc quản lý cửa sổ và phiên làm việc phù hợp.

Không khởi động thêm toàn bộ ứng dụng một cách không cần thiết.

---

## 7. RUST RELEASE BUILD OPTIMIZATION

Kiểm tra Cargo.toml và toàn bộ Cargo Workspace.

Đảm bảo bản phát hành không sử dụng debug build.

Nghiên cứu và benchmark các cấu hình release:

- opt-level = 3.
- Thin LTO.
- Fat LTO.
- codegen-units.
- Symbol stripping.
- Profile Guided Optimization.
- Dependency feature optimization.

Không áp dụng cấu hình một cách máy móc.

So sánh thời gian khởi động, kích thước executable, runtime performance và khả năng xử lý lỗi trước khi lựa chọn.

Không sử dụng panic = abort nếu gây ảnh hưởng đến kiến trúc xử lý lỗi hoặc khả năng phục hồi cần thiết.

Có thể sử dụng cấu hình release tham chiếu ban đầu:

[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 1
strip = "symbols"
debug = false

Đây là cấu hình cần benchmark, không phải cấu hình bắt buộc cho mọi crate.

Không tự ý tắt các cơ chế bảo mật để cải thiện benchmark.

---

## 8. DEPENDENCY OPTIMIZATION

Phân tích toàn bộ dependency graph.

Xác định:

- Dependency không sử dụng.
- Dependency trùng lặp.
- Nhiều phiên bản của cùng một crate.
- Default features không cần thiết.
- Dependency có chi phí khởi tạo lớn.
- Dependency làm tăng kích thước binary.
- Dynamic library loading không cần thiết.

Sử dụng cargo tree, cargo bloat và công cụ phân tích phù hợp.

Loại bỏ dependency thực sự không cần thiết.

Chỉ bật những feature được sử dụng.

Không thay thế thư viện ổn định chỉ vì muốn giảm một lượng nhỏ dung lượng hoặc RAM.

Không đóng gói thêm runtime nặng nếu Rust và GPUI hiện tại có thể đáp ứng.

Không chuyển GearOffice sang Electron hoặc WebView để xử lý giao diện.

---

## 9. ZERO UNNECESSARY ALLOCATION

Rà soát các hot path trong mã nguồn Rust.

Giảm:

- Clone không cần thiết.
- Heap allocation không cần thiết.
- String allocation lặp lại.
- Buffer duplication.
- Serialization trung gian.
- Deserialization lặp lại.
- Document model copying.
- Lock contention.
- Unnecessary reference counting.

Ưu tiên khi phù hợp:

- Borrowing.
- Slices.
- Iterators.
- Cow.
- Buffer reuse.
- Shared immutable resources.
- Arena allocation.
- Efficient data structures.
- Compact data representation.

Không sử dụng unsafe Rust chỉ để tối ưu khi chưa có bằng chứng hiệu năng và kiểm thử an toàn.

Không thay đổi toàn bộ codebase theo một mẫu tối ưu duy nhất.

Chỉ tối ưu các điểm nóng đã được profiling xác định.

---

## 10. SHARED RESOURCE MANAGEMENT

GearOffice là ứng dụng All-in-One.

Các module phải dùng chung tài nguyên khi phù hợp.

Bao gồm:

- GPU Device.
- GPU Context.
- Font Cache.
- Glyph Cache.
- Image Cache.
- Texture Cache.
- Shader Cache.
- Thread Pool.
- Async Runtime.
- Clipboard.
- File Management.
- Theme Resources.
- Localization Resources.

Không tạo GPU device riêng cho từng module nếu không cần thiết.

Không tải cùng một font nhiều lần.

Không lưu nhiều bản sao của cùng một hình ảnh nếu có thể chia sẻ tài nguyên an toàn.

Không giữ tất cả module trong bộ nhớ khi không sử dụng.

Triển khai bounded cache, resource eviction và memory pressure handling.

---

## 11. GPU-FIRST RENDERING

Tận dụng tối đa rendering pipeline của GPUI.

Ưu tiên:

- GPU accelerated composition.
- Batched draw calls.
- Texture atlas.
- Glyph atlas.
- Incremental rendering.
- Dirty region tracking.
- Render caching.
- Viewport culling.
- GPU resource reuse.

Chỉ render những thành phần đang hiển thị hoặc thực sự cần cập nhật.

Không render lại toàn bộ cửa sổ khi chỉ một ô Excel hoặc một đoạn văn thay đổi.

Không duy trì vòng lặp render liên tục khi ứng dụng đang ở trạng thái idle.

Chỉ yêu cầu frame mới khi:

- Có tương tác.
- Có thay đổi tài liệu.
- Có animation.
- Có thay đổi viewport.
- Có thay đổi trạng thái giao diện.

Hỗ trợ refresh rate phù hợp với màn hình.

Ưu tiên frame pacing ổn định và giảm dropped frames.

---

## 12. LIQUID GLASS PERFORMANCE

Giữ nguyên phong cách Liquid Glass hiện tại nhưng phải tối ưu hiệu năng.

Không để hiệu ứng giao diện làm chậm GearOffice.

Tối ưu:

- Background blur.
- Transparency.
- Refraction.
- Shadow.
- Animation.
- Compositing.
- Rounded corners.
- Glass materials.

Không tính toán lại blur trên toàn bộ cửa sổ mỗi frame nếu không cần thiết.

Sử dụng cached surfaces và GPU compositing khi phù hợp.

Chỉ cập nhật glass effect khi vùng nền liên quan thực sự thay đổi.

Cung cấp các chế độ:

- Adaptive Performance.
- Full Visual Quality.
- Reduced Transparency.
- Reduced Motion.
- Maximum Performance.

Mặc định sử dụng Adaptive Performance.

Tự động giảm hiệu ứng đồ họa khi GPU hoặc frame time không đáp ứng.

Không làm giảm độ chính xác khi hiển thị nội dung tài liệu.

---

## 13. WRITER PERFORMANCE

Tối ưu:

- Incremental Document Layout.
- Incremental Pagination.
- Lazy Page Rendering.
- Text Shaping Cache.
- Glyph Cache.
- Paragraph Cache.
- Visible Page Virtualization.
- Efficient Cursor Movement.
- Selection Rendering.
- Undo/Redo Memory Usage.

Khi người dùng sửa một đoạn văn, chỉ tính toán lại những đoạn và trang bị ảnh hưởng khi có thể.

Không phân trang lại toàn bộ tài liệu nếu không cần thiết.

Không render đồng thời hàng trăm trang nằm ngoài viewport.

Kiểm thử văn bản 100, 500 và 1.000 trang.

---

## 14. SPREADSHEET PERFORMANCE

Tối ưu Spreadsheet theo hướng xử lý dữ liệu lớn.

Triển khai hoặc hoàn thiện:

- Virtualized Grid.
- Sparse Cell Storage.
- Efficient Cell Lookup.
- Dependency Graph.
- Incremental Calculation.
- Multithreaded Formula Evaluation.
- Batch Cell Mutation.
- Dirty Cell Tracking.
- Lazy Worksheet Loading.
- Efficient Style Deduplication.
- Visible Range Rendering.

Không cấp phát bộ nhớ cho toàn bộ hàng triệu ô trống.

Không tính toán lại toàn bộ workbook chỉ vì một ô thay đổi nếu dependency graph có thể xác định phạm vi ảnh hưởng.

Các tác vụ lọc trùng, sắp xếp, tìm kiếm và tổng hợp phải sử dụng thuật toán phù hợp.

Kiểm thử workbook có 100.000 và 1.000.000 dòng.

Không đánh đổi tính chính xác của công thức để lấy tốc độ.

---

## 15. PRESENTATION PERFORMANCE

Tối ưu:

- Lazy Slide Loading.
- Slide Thumbnail Cache.
- Visible Slide Rendering.
- Shared Image Resources.
- Media Lazy Loading.
- Animation Scheduling.
- Texture Reuse.

Không render toàn bộ slide cùng lúc.

Không giải mã toàn bộ video và audio ngay khi mở presentation.

Ưu tiên slide hiện tại và các slide gần đó.

---

## 16. PDF EDITOR PERFORMANCE

Tối ưu PDF Engine hiện tại.

Triển khai:

- Lazy Page Loading.
- On-demand Page Parsing.
- Tile-based Rendering.
- Region-based Rendering.
- Progressive Rendering.
- Page Texture Cache.
- Text Extraction Cache.
- Font Resource Cache.
- Image Resource Cache.
- Incremental Object Updates.

Chỉ render những trang hoặc vùng PDF đang xuất hiện trong viewport.

Không tải và render toàn bộ PDF hàng trăm trang vào RAM.

Khi người dùng sửa một text object, chỉ invalidate cache của trang hoặc vùng bị ảnh hưởng.

Không rasterize toàn bộ tài liệu sau mỗi thao tác chỉnh sửa.

Không làm giảm độ chính xác của Native PDF Content Editing.

Không sử dụng overlay để che lỗi chỉnh sửa.

Không tích hợp AI vào PDF Editor trong giai đoạn này.

---

## 17. FILE I/O PERFORMANCE

Tối ưu đọc và ghi tài liệu.

Nghiên cứu:

- Buffered I/O.
- Streaming XML Parsing.
- Streaming ZIP Processing.
- Memory Mapping khi phù hợp.
- Lazy Package Loading.
- Parallel Decompression.
- Incremental Serialization.
- Efficient Binary Parsing.

Không đọc cùng một file nhiều lần nếu có thể sử dụng dữ liệu đã được nạp hợp lệ.

Không giải nén toàn bộ OOXML package vào thư mục tạm một cách không cần thiết.

Không bỏ qua kiểm tra tính hợp lệ của file.

Giữ nguyên Lossless OOXML, Atomic Save và các cơ chế bảo toàn dữ liệu.

---

## 18. MEMORY MANAGEMENT

Xây dựng chiến lược quản lý RAM tập trung.

Mục tiêu:

- RAM thấp khi ở Home Screen.
- Không tăng RAM vô hạn khi mở và đóng tài liệu.
- Giải phóng tài nguyên của tài liệu đã đóng.
- Giải phóng GPU textures không còn sử dụng.
- Giới hạn image cache.
- Giới hạn thumbnail cache.
- Giới hạn Undo/Redo memory theo chính sách an toàn.
- Giải phóng module resources không cần thiết.

Kiểm tra:

- Memory leaks.
- Arc reference cycles.
- Retained application state.
- Event subscription leaks.
- GPU resource leaks.
- Unbounded queues.
- Unbounded caches.

Không dùng cơ chế ép giải phóng working set để tạo benchmark RAM thấp giả tạo.

Đo cả working set, private memory và committed memory khi phù hợp.

---

## 19. ZERO IDLE WASTE

Khi GearOffice không được sử dụng, CPU phải tiến gần trạng thái idle.

Không thực hiện:

- Polling liên tục.
- Unnecessary timers.
- Infinite background loops.
- Continuous GPU redraw.
- Repeated filesystem scanning.
- Repeated API connectivity checking.
- Repeated update checking.

Ưu tiên event-driven architecture.

Khi cửa sổ bị thu nhỏ, giảm hoặc tạm dừng những tác vụ render không cần thiết.

Không dừng các tác vụ lưu tài liệu hoặc phục hồi dữ liệu quan trọng.

---

## 20. PERFORMANCE TARGETS

Đặt các mục tiêu kỹ thuật tham chiếu trên máy Windows phổ thông có SSD.

- First visible frame: mục tiêu 100–300 ms.
- Cold startup usable UI: mục tiêu dưới 800 ms.
- Warm startup usable UI: mục tiêu dưới 300 ms.
- Blank document creation: gần như tức thì.
- Home Screen RAM: mục tiêu dưới 100 MB.
- Idle CPU: gần 0%.
- Stable UI frame rate: tối thiểu hướng tới 60 FPS.
- High refresh rate support: 120–144 Hz khi phần cứng đáp ứng.

Đây là mục tiêu kỹ thuật cần được xác minh, không phải số liệu hiệu năng đã đạt.

Nếu chưa đạt, tiếp tục profiling để tìm bottleneck thực tế.

Không giảm tính năng, tính chính xác hoặc bảo mật chỉ để đạt chỉ số mục tiêu.

---

## 21. PERFORMANCE REGRESSION TESTING

Xây dựng hệ thống benchmark tự động.

Đo:

- Cold Startup Time.
- Warm Startup Time.
- Time To First Frame.
- Time To Interactive.
- Document Open Time.
- Document Save Time.
- RAM Usage.
- CPU Usage.
- GPU Usage.
- Frame Time.
- Input Latency.
- Calculation Time.
- PDF Rendering Time.
- Cache Hit Rate.
- Allocation Count.

Chạy nhiều lần để ghi nhận:

- Median.
- P95.
- Minimum.
- Maximum.
- Variance.

Phân biệt cold startup và warm startup.

Ghi rõ cấu hình phần cứng, hệ điều hành và build configuration.

Không chọn một lần chạy nhanh nhất để công bố.

Thiết lập Performance Regression Budget để phát hiện bản cập nhật làm ứng dụng chậm hơn.

Không cho phép tính năng mới âm thầm làm tăng startup time hoặc idle resource usage đáng kể.

---

## 22. IMPLEMENTATION PRIORITIES

P0 – Startup profiling và xác định critical path.

P1 – Render First, Initialize On Demand.

P2 – Lazy Initialization cho các module.

P3 – Loại bỏ blocking tasks khỏi UI thread.

P4 – Tối ưu GPU và Liquid Glass.

P5 – Tối ưu RAM và shared resources.

P6 – Tối ưu Writer, Spreadsheet, Presentation và PDF Editor.

P7 – Tối ưu file I/O và release build.

P8 – Xây dựng benchmark và regression testing.

P9 – Build release và kiểm thử thực tế.

---

## 23. FINAL ENGINEERING RULES

- Hiệu năng là yêu cầu kiến trúc xuyên suốt.
- Không hi sinh tính toàn vẹn dữ liệu để lấy tốc độ.
- Không hi sinh khả năng tương thích Office.
- Không tạo splash screen để che giấu startup chậm.
- Không preload toàn bộ module khi khởi động.
- Không gọi AI API khi không sử dụng AI.
- Không tải Legal Knowledge Base khi không cần thiết.
- Không render các vùng tài liệu không hiển thị.
- Không sử dụng polling không cần thiết.
- Không tạo cache không giới hạn.
- Không thay đổi kiến trúc All-in-One.
- Không gây regression cho các chức năng hiện có.
- Không công bố benchmark giả.
- Không chỉ thay đổi Cargo.toml rồi tuyên bố đã tối ưu.

Hãy trực tiếp phân tích, profiling và chỉnh sửa mã nguồn GearOffice trong workspace hiện tại bằng Google Antigravity.

Ưu tiên sửa vấn đề khởi động chậm ngay trong phiên triển khai này.

Sau khi thực hiện, build bản release và đo đạc trước/sau trên cùng môi trường.

Tạo và cập nhật:

- PERFORMANCE_ARCHITECTURE.md
- STARTUP_PROFILE.md
- PERFORMANCE_BENCHMARK.md
- PERFORMANCE_REGRESSION.md

Báo cáo chính xác:

- Nguyên nhân ứng dụng khởi động chậm.
- Những thành phần đã chuyển sang lazy initialization.
- Những tác vụ blocking đã được loại bỏ.
- Thời gian khởi động trước và sau.
- RAM trước và sau.
- CPU idle trước và sau.
- Kết quả benchmark.
- Những bottleneck còn tồn tại.

Mục tiêu cuối cùng:

GearOffice – Instant Startup. Native Speed. Zero Unnecessary Overhead.

Một ứng dụng văn phòng native sử dụng Rust và GPUI, phản hồi nhanh, khởi động gần như tức thì và sử dụng tài nguyên hiệu quả trong suốt vòng đời ứng dụng.