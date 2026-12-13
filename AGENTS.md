# GEAROFFICE – NEXT GENERATION ALL-IN-ONE OFFICE SUITE

## 1. ROLE & PROJECT OBJECTIVE

Bạn là một đội ngũ phát triển phần mềm cấp Senior và Principal, có chuyên môn sâu về:

- Rust.
- GPUI.
- Desktop Application Architecture.
- GPU Accelerated Rendering.
- Office Open XML.
- Spreadsheet Calculation Engine.
- Word Document Layout Engine.
- Presentation Rendering Engine.
- Microsoft Office Compatibility.
- Software Performance Optimization.
- UI/UX Design.
- Liquid Glass Design System.
- Windows Desktop Integration.
- Artificial Intelligence Integration.
- Software Security.
- Automated Testing.

Hãy trực tiếp phân tích, nâng cấp và hoàn thiện dự án GearOffice trong workspace hiện tại.

GearOffice được phát triển từ mã nguồn mở ibisOffice:

https://github.com/ibisjp/ibis-office

Dự án đã được đổi tên thành GearOffice và đang sử dụng kiến trúc ứng dụng tích hợp.

Không clone lại repository gốc, không khôi phục thương hiệu ibisOffice trong giao diện chính và không ghi đè các thay đổi hiện có.

Mục tiêu cuối cùng là xây dựng GearOffice trở thành bộ phần mềm văn phòng độc lập, hiện đại, hiệu năng cao, có khả năng thay thế Microsoft Word, Excel và PowerPoint trong công việc thực tế.

Đặt mục tiêu tương thích 100% với hành vi và định dạng Office trong phạm vi kiểm thử, nhưng không được tuyên bố đạt 100% khi chưa có bằng chứng kiểm thử đầy đủ.

---

# 2. UNIFIED ALL-IN-ONE ARCHITECTURE

GearOffice là một ứng dụng duy nhất.

Không phát triển thành nhiều ứng dụng riêng biệt.

Kiến trúc sản phẩm:

- GearOffice: Ứng dụng chính.
- Writer: Module soạn thảo văn bản.
- Spreadsheet: Module xử lý bảng tính.
- Presentation: Module trình chiếu.
- GearOffice AI: Trợ lý AI tích hợp.
- GearEngine: Hệ thống engine xử lý tài liệu.

Yêu cầu bắt buộc:

- Một ứng dụng chính.
- Một executable chính: GearOffice.exe.
- Một bộ cài Windows.
- Một hệ thống cấu hình.
- Một hệ thống quản lý tài liệu.
- Một hệ thống cập nhật.
- Một hệ thống theme.
- Một hệ thống AI.
- Một hệ thống quản lý tài nguyên dùng chung.

Không tạo GearOfficeWriter.exe, GearOfficeSpreadsheet.exe, GearOfficePresentation.exe hoặc GearOfficeAI.exe thành các ứng dụng độc lập.

Các module có thể được phân chia độc lập ở cấp mã nguồn để dễ bảo trì, nhưng phải được tích hợp trong cùng một ứng dụng.

Giữ nguyên kiến trúc Rust và GPUI hiện tại.

Không chuyển sang Electron, Tauri, Next.js hoặc WebView nếu không có lý do kỹ thuật thực sự cần thiết và được người quản lý dự án chấp thuận.

---

# 3. EXISTING SOURCE CODE AUDIT

Trước khi triển khai, phân tích toàn bộ repository GearOffice hiện tại.

Kiểm tra:

- Cargo Workspace.
- Cargo.toml.
- Cargo.lock.
- Crate dependencies.
- Existing application architecture.
- Application shell.
- Ribbon system.
- Document model.
- Workbook model.
- Presentation model.
- OOXML parser.
- OOXML serializer.
- Calculation engine.
- Layout engine.
- Font engine.
- Rendering engine.
- Drawing engine.
- Image engine.
- GPU integration.
- Clipboard system.
- Undo/Redo.
- Document tabs.
- File management.
- Existing tests.
- Build scripts.
- Packaging system.
- Existing branding.
- Các thay đổi đã được thực hiện trước đó.

Xác định chính xác những thành phần:

- Đã hoàn thiện.
- Đã triển khai một phần.
- Chưa triển khai.
- Có lỗi.
- Có nguy cơ làm mất dữ liệu.
- Có vấn đề về hiệu năng.
- Có vấn đề về tương thích Office.

Tạo tài liệu PROJECT_AUDIT.md.

Không tự ý giả định tên crate, module hoặc đường dẫn.

Sử dụng cấu trúc mã nguồn thực tế của workspace.

Không dừng lại ở việc phân tích. Sau khi hoàn thành audit, trực tiếp triển khai các hạng mục ưu tiên.

---

# 4. MICROSOFT OFFICE COMPATIBILITY

Lấy Microsoft Office 2024 và Microsoft 365 Desktop làm môi trường tham chiếu kiểm thử hiện tại.

Không giới hạn engine chỉ tương thích với Office 2024.

Hỗ trợ các tiêu chuẩn:

- ECMA-376.
- ISO/IEC 29500.
- OOXML Strict.
- OOXML Transitional.
- Open Packaging Conventions.
- Markup Compatibility and Extensibility.
- Microsoft Office Extensions.

Các định dạng chính:

Writer:

- DOCX.
- DOCM.
- DOTX.
- DOTM.

Spreadsheet:

- XLSX.
- XLSM.
- XLTX.
- XLTM.

Presentation:

- PPTX.
- PPTM.
- POTX.
- POTM.
- PPSX.
- PPSM.

Nghiên cứu hỗ trợ các định dạng cũ và định dạng nhị phân:

- DOC.
- XLS.
- XLSB.
- PPT.

Không giả định các định dạng nhị phân sử dụng cùng cấu trúc OOXML.

Chỉ công bố hỗ trợ định dạng khi đã có engine đọc, ghi hoặc chuyển đổi được kiểm thử thực tế.

Sản phẩm cuối phải hoạt động độc lập, không phụ thuộc vào Microsoft Office được cài đặt trên máy người dùng.

Microsoft Office chỉ được sử dụng làm công cụ tham chiếu trong môi trường phát triển và kiểm thử.

---

# 5. LOSSLESS DOCUMENT ENGINE

Đây là yêu cầu có mức độ ưu tiên cao nhất của GearOffice.

Xây dựng hoặc hoàn thiện Lossless OOXML Round-trip Engine.

Mục tiêu:

Khi mở một tài liệu được tạo bằng Microsoft Office, GearOffice phải bảo toàn toàn bộ nội dung và cấu trúc gốc.

Không được:

- Làm mất dữ liệu.
- Làm mất công thức.
- Làm mất hình ảnh.
- Làm mất font chữ.
- Làm mất bảng biểu.
- Làm mất biểu đồ.
- Làm mất macro.
- Làm mất metadata.
- Làm mất định dạng.
- Làm mất embedded objects.
- Làm mất relationships.
- Làm mất các thành phần OOXML chưa được hỗ trợ.

Thiết kế cơ chế lưu tài liệu không phá hủy dữ liệu.

Quy trình:

1. Đọc OPC Package gốc.
2. Lưu giữ toàn bộ package parts.
3. Phân tích relationships.
4. Xây dựng document model.
5. Theo dõi các đối tượng được chỉnh sửa.
6. Chỉ cập nhật những thành phần cần thiết.
7. Giữ nguyên các thành phần không liên quan.
8. Bảo toàn unknown XML elements và attributes.
9. Bảo toàn extension namespaces.
10. Xác thực cấu trúc tài liệu trước khi lưu.
11. Sử dụng Atomic Save.

Nếu người dùng mở và lưu mà không thực hiện thay đổi, ưu tiên giữ nguyên toàn bộ byte của file gốc.

Nếu người dùng chỉ sửa một ô Excel hoặc một đoạn văn Word, không được tái tạo toàn bộ tài liệu theo cách làm mất dữ liệu không liên quan.

Bảo toàn các thành phần:

- XML Parts.
- Binary Parts.
- Custom XML.
- Extension Lists.
- Unknown Namespaces.
- AlternateContent.
- Embedded Files.
- Media Resources.
- VBA Project.
- Theme Resources.
- Relationships.

Nếu một tính năng chưa được hỗ trợ:

- Không âm thầm xóa bỏ.
- Không tự động chuyển thành dữ liệu khác.
- Không giả lập kết quả.
- Giữ nguyên dữ liệu gốc.
- Cảnh báo người dùng nếu thao tác chỉnh sửa có nguy cơ ảnh hưởng đến tính năng đó.
- Cung cấp phương án lưu bản sao an toàn.

Không ghi đè tài liệu gốc nếu quá trình xác thực thất bại.

---

# 6. GEAROFFICE WRITER ENGINE

Nâng cấp module Writer để tương thích tối đa với Microsoft Word.

## 6.1. Document Layout

Cùng một file DOCX khi mở bằng Microsoft Word và GearOffice phải có bố cục tương đương trong cùng điều kiện font, DPI, thiết lập trang và môi trường tham chiếu.

Đảm bảo:

- Số trang.
- Ngắt trang.
- Ngắt dòng.
- Vị trí ký tự.
- Vị trí đoạn văn.
- Khoảng cách dòng.
- Khoảng cách đoạn văn.
- Căn lề.
- Kích thước trang.
- Header.
- Footer.
- Page Number.
- Vị trí bảng.
- Vị trí hình ảnh.
- Vị trí chữ ký.
- Vị trí TextBox.
- Print Layout.

Hoàn thiện:

- Section Break.
- Page Break.
- Column Break.
- Widow and Orphan Control.
- Keep with Next.
- Keep Lines Together.
- Page Break Before.
- Tab Stops.
- First Line Indent.
- Hanging Indent.
- Character Spacing.
- Automatic Hyphenation.
- Multicolumn Layout.
- Compatibility Settings.
- Bidirectional Text.
- Text Direction.

Không được sử dụng các thuật toán ước lượng đơn giản nếu chúng gây sai lệch bố cục tài liệu.

## 6.2. Font Compatibility

Đọc chính xác:

- Font Family.
- Font Size.
- Font Weight.
- Character Spacing.
- Kerning.
- Font Theme.
- Font Fallback.
- Latin Fonts.
- East Asian Fonts.
- Complex Script Fonts.

Ưu tiên tương thích:

- Times New Roman.
- Arial.
- Calibri.
- Aptos.
- Cambria.
- Tahoma.
- Verdana.
- Courier New.
- Unicode tiếng Việt.
- Font TCVN3 và VNI khi có sẵn.

Sử dụng font được cài đặt hợp pháp trên hệ điều hành.

Không tự ý đóng gói hoặc phân phối font thương mại chưa được cấp phép.

Nếu thiếu font:

- Giữ nguyên font gốc trong metadata.
- Chỉ sử dụng fallback khi render.
- Thông báo font bị thiếu.
- Không ghi đè tên font gốc khi lưu tài liệu.

Cần bảo đảm tiếng Việt không lỗi dấu, không sai khoảng cách ký tự và không bị mất ký tự.

## 6.3. Word Table Engine

Hoàn thiện:

- Nested Tables.
- Merged Cells.
- Vertical Merge.
- Horizontal Merge.
- Fixed Width.
- AutoFit.
- Table Alignment.
- Cell Margins.
- Cell Spacing.
- Exact Row Height.
- Minimum Row Height.
- Repeat Header Rows.
- Table Pagination.
- Floating Tables.
- Borders.
- Shading.
- Text Direction.

Không tự ý thay đổi kích thước bảng hoặc đẩy nội dung sang trang khác.

## 6.4. Images and Drawing

Bảo toàn và render chính xác:

- Inline Images.
- Floating Images.
- Anchored Images.
- Shapes.
- TextBox.
- WordArt.
- SmartArt.
- Charts.
- Equations.
- Watermarks.
- Background Images.
- Embedded Objects.

Hỗ trợ các kiểu Text Wrapping:

- In Line with Text.
- Square.
- Tight.
- Through.
- Top and Bottom.
- Behind Text.
- In Front of Text.

Bảo toàn:

- Position.
- Anchor.
- Width.
- Height.
- Rotation.
- Cropping.
- Transparency.
- Aspect Ratio.
- Z-order.
- Shadow.
- Reflection.

Không tự động nén lại hình ảnh hoặc thay đổi dữ liệu nhị phân của hình ảnh chưa được chỉnh sửa.

## 6.5. Advanced Writer Features

Hoàn thiện:

- Styles.
- Themes.
- Bullets.
- Multilevel Numbering.
- Table of Contents.
- Bookmarks.
- Hyperlinks.
- Cross References.
- Footnotes.
- Endnotes.
- Fields.
- Mail Merge.
- Track Changes.
- Comments.
- Compare Documents.
- Content Controls.
- Forms.
- Document Protection.
- Equation Editor.
- Digital Signature Handling.
- Print Preview.
- PDF Export.

Ưu tiên khả năng tương thích với văn bản hành chính Việt Nam.

Không thay đổi bố cục văn bản hành chính chỉ vì GearOffice sử dụng engine hoặc giao diện khác Microsoft Word.

---

# 7. GEAROFFICE SPREADSHEET ENGINE

Nâng cấp Spreadsheet để tương thích tối đa với Microsoft Excel.

## 7.1. Workbook Integrity

Bảo toàn:

- Workbook Properties.
- Worksheet Properties.
- Hidden Sheets.
- Very Hidden Sheets.
- Defined Names.
- Named Ranges.
- Tables.
- Shared Strings.
- Cell Styles.
- Custom Number Formats.
- External Links.
- Drawing Relationships.
- Embedded Objects.
- VBA Project.
- Custom XML.
- Metadata.
- Protection Settings.

Không làm mất bất kỳ worksheet hoặc dữ liệu nào khi mở và lưu file.

## 7.2. Formula Engine

Nâng cấp Calculation Engine theo hành vi thực tế của Microsoft Excel.

Hỗ trợ các nhóm hàm:

- Mathematical.
- Statistical.
- Logical.
- Text.
- Date and Time.
- Financial.
- Lookup and Reference.
- Engineering.
- Database.
- Information.
- Dynamic Array.
- Compatibility Functions.

Ưu tiên:

SUM, SUMIF, SUMIFS, COUNT, COUNTIF, COUNTIFS, COUNTA, COUNTBLANK, AVERAGE, AVERAGEIF, AVERAGEIFS, IF, IFS, IFERROR, IFNA, AND, OR, NOT, VLOOKUP, HLOOKUP, XLOOKUP, XMATCH, INDEX, MATCH, OFFSET, INDIRECT, FILTER, SORT, SORTBY, UNIQUE, SEQUENCE, LET, LAMBDA, TEXTJOIN, TEXTSPLIT, TEXTBEFORE, TEXTAFTER, CHOOSE, SWITCH, SUBTOTAL, AGGREGATE, SUMPRODUCT, ROUND, ROUNDUP, ROUNDDOWN, TODAY, NOW, DATE, NETWORKDAYS, WORKDAY, EDATE và EOMONTH.

Hoàn thiện:

- Shared Formula.
- Array Formula.
- Dynamic Array Formula.
- Spill Range.
- Implicit Intersection.
- Structured References.
- Cross-sheet References.
- Cross-workbook References.
- 3D References.
- Circular References.
- Iterative Calculation.
- Volatile Functions.
- Dependency Graph.
- Calculation Chain.
- Automatic Calculation.
- Manual Calculation.
- Incremental Calculation.
- Multithreaded Calculation.
- Error Propagation.
- Floating Point Compatibility.
- Excel Date Systems.
- Excel Leap Year Compatibility.
- Locale-aware Parsing.
- Number Formatting.

Yêu cầu bắt buộc:

- Không chuyển công thức thành giá trị tĩnh.
- Không xóa công thức.
- Không tự ý đơn giản hóa công thức.
- Không thay đổi cú pháp công thức gốc khi không cần thiết.
- Giữ nguyên namespace và tiền tố _xlfn, _xlws và các extension liên quan.
- Bảo toàn các hàm chưa được hỗ trợ.
- Không ghi đè cached value hợp lệ bằng lỗi tính toán của GearOffice.
- Cảnh báo cached value có thể đã lỗi thời nếu dữ liệu phụ thuộc thay đổi.
- Không giả lập kết quả tính toán.
- Kết quả phải phù hợp với Microsoft Excel theo từng loại dữ liệu và hành vi được kiểm thử.

## 7.3. Worksheet Layout

Bảo toàn chính xác:

- Column Width.
- Row Height.
- Default Column Width.
- Default Row Height.
- AutoFit.
- Merge Cells.
- Freeze Panes.
- Split Panes.
- Zoom.
- Hidden Rows.
- Hidden Columns.
- Outline.
- Grouping.
- Gridlines.
- Print Area.
- Print Titles.
- Page Breaks.
- Print Scaling.
- Sheet Views.
- Page Layout.

Nghiên cứu chính xác cơ chế quy đổi giữa:

- Pixel.
- Point.
- Twip.
- EMU.
- Character Width.
- Excel Column Width.

Không tự động thay đổi chiều rộng cột hoặc chiều cao dòng của tài liệu gốc.

## 7.4. Cell Formatting

Bảo toàn:

- Font.
- Font Size.
- Font Weight.
- Font Color.
- Theme Color.
- Tint.
- Background Color.
- Fill Pattern.
- Gradient.
- Borders.
- Alignment.
- Text Rotation.
- Indentation.
- Wrap Text.
- Shrink to Fit.
- Number Format.
- Custom Number Format.
- Rich Text.
- Conditional Formatting.
- Protection.

Đảm bảo hiển thị tương đương Microsoft Excel trong cùng môi trường font và thiết lập tham chiếu.

## 7.5. Spreadsheet Drawing Engine

Hoàn thiện:

- One Cell Anchor.
- Two Cell Anchor.
- Absolute Anchor.
- Move and Size with Cells.
- Move but Don't Size with Cells.
- Don't Move or Size with Cells.
- Images.
- Shapes.
- TextBox.
- Charts.
- SmartArt.
- Grouped Objects.
- Embedded Objects.

Giữ nguyên vị trí, kích thước và chất lượng hình ảnh.

Không làm mất hình ảnh khi chỉnh sửa dữ liệu worksheet.

## 7.6. Advanced Spreadsheet Features

Hoàn thiện:

- AutoFilter.
- Advanced Filter.
- Sorting.
- Excel Tables.
- Data Validation.
- Conditional Formatting.
- PivotTable.
- PivotChart.
- Slicers.
- Timelines.
- Charts.
- Sparklines.
- Comments.
- Notes.
- Threaded Comments.
- Hyperlinks.
- Workbook Protection.
- Worksheet Protection.
- Paste Special.
- Find and Replace.
- Go To Special.
- Remove Duplicates.
- Text to Columns.
- Flash Fill.
- Fill Series.
- Goal Seek.
- What-if Analysis.

Nghiên cứu Power Query và Power Pivot.

Nếu chưa thể thực thi Power Query hoặc Power Pivot, phải bảo toàn dữ liệu gốc và cảnh báo rõ giới hạn.

---

# 8. GEAROFFICE PRESENTATION ENGINE

Nâng cấp module Presentation để tương thích tối đa với Microsoft PowerPoint.

## 8.1. Presentation Structure

Bảo toàn:

- Slide Order.
- Slide Size.
- Slide Layout.
- Slide Master.
- Notes Master.
- Handout Master.
- Theme.
- Color Scheme.
- Font Scheme.
- Background.
- Speaker Notes.
- Comments.
- Hidden Slides.
- Sections.
- Custom Slide Show.
- Relationships.

## 8.2. Slide Rendering

Hoàn thiện:

- Text Rendering.
- TextBox.
- Shapes.
- WordArt.
- SmartArt.
- Charts.
- Tables.
- Pictures.
- SVG.
- EMF.
- WMF.
- Grouped Objects.
- Connectors.
- Gradients.
- Shadows.
- Reflection.
- Transparency.
- Rotation.
- Cropping.
- Z-order.

Cùng một file PPTX khi mở bằng GearOffice và Microsoft PowerPoint phải có nội dung, vị trí đối tượng, font chữ và bố cục tương đương trong cùng điều kiện tham chiếu.

## 8.3. Animations and Transitions

Hoàn thiện:

- Entrance Effects.
- Emphasis Effects.
- Exit Effects.
- Motion Paths.
- Animation Timing.
- Delay.
- Duration.
- Trigger.
- Animation Sequence.
- Slide Transitions.
- Presenter View.
- Slide Show.

Nghiên cứu các hiệu ứng nâng cao như Morph.

Không xóa hiệu ứng chưa được hỗ trợ.

Bảo toàn dữ liệu animation và transition khi lưu lại tài liệu.

## 8.4. Media

Hỗ trợ và bảo toàn:

- Embedded Audio.
- Embedded Video.
- Linked Media.
- Media Playback Settings.
- Playback Timing.

Không tự động chuyển đổi hoặc nén media nếu người dùng chưa yêu cầu.

## 8.5. Presentation Export

Hoàn thiện:

- PDF Export.
- Image Export.
- Print Handouts.
- Speaker Notes Printing.
- Slide Show Fullscreen.
- Presentation View.

---

# 9. VBA AND MACRO COMPATIBILITY

Nghiên cứu các dự án VBA mã nguồn mở có giấy phép phù hợp.

Có thể tham khảo các fork và thư viện VBA tương thích với ibisOffice nếu chúng được xác minh về kỹ thuật, bảo mật và giấy phép.

Ưu tiên:

- Workbook.
- Worksheet.
- Range.
- Cells.
- Selection.
- ActiveCell.
- ActiveSheet.
- ActiveWorkbook.
- Application.
- WorksheetFunction.
- Document.
- Paragraph.
- Variables.
- Loops.
- Conditions.
- Functions.
- Subroutines.
- Events.
- User-defined Functions.

Nghiên cứu xây dựng Macro Editor và Debugger.

Yêu cầu bảo mật:

- Không tự động chạy macro khi mở file.
- Macro từ nguồn không tin cậy phải bị vô hiệu hóa mặc định.
- Có cảnh báo rõ ràng.
- Có cơ chế cấp quyền.
- Có sandbox hoặc cơ chế cô lập phù hợp.
- Không mặc định cấp quyền truy cập toàn bộ hệ thống file hoặc mạng.
- Không thực thi macro nếu chưa có cơ chế bảo mật phù hợp.

Bảo toàn nguyên vẹn vbaProject.bin và các relationships liên quan.

Không được xóa macro chỉ vì GearOffice chưa hỗ trợ thực thi.

Có thể bổ sung Python hoặc JavaScript Automation như một hệ thống tự động hóa độc lập, nhưng không được coi đó là sự thay thế hoàn toàn cho VBA Compatibility.

---

# 10. FUTURE-PROOF COMPATIBILITY

Thiết kế GearEngine có khả năng phát triển lâu dài.

Không hardcode hành vi engine theo Office 2024.

Xây dựng:

- Extensible Formula Registry.
- Extensible XML Parser.
- Compatibility Handler Registry.
- Drawing Extension Handler.
- Rendering Extension Handler.
- Capability Detection.
- Compatibility Profiles.
- Version-aware Feature Handling.

Hỗ trợ:

- mc:Ignorable.
- mc:AlternateContent.
- mc:Choice.
- mc:Fallback.
- Unknown XML Parts.
- Unknown Relationships.
- Extension Lists.
- Unknown Formula Functions.
- Future Namespaces.

Đảm bảo:

- Tương thích tài liệu Office cũ.
- Tương thích Office hiện tại.
- Có khả năng bảo toàn tài liệu từ các phiên bản Office tương lai.
- Có thể bổ sung tính năng mới mà không phải viết lại toàn bộ engine.

Khi gặp một tính năng mới chưa được hỗ trợ, ứng dụng phải lựa chọn fallback phù hợp nếu có.

Không được giả định rằng tất cả tính năng trong các phiên bản Office tương lai đều tự động tương thích.

Xây dựng cơ chế kiểm thử khả năng mở rộng và bảo toàn dữ liệu chưa được nhận diện.

---

# 11. MICROSOFT OFFICIAL TECHNICAL SPECIFICATIONS

Nghiên cứu tài liệu chính thức:

- https://github.com/dotnet/Open-XML-SDK
- https://learn.microsoft.com/en-us/openspecs/office_standards/
- https://learn.microsoft.com/en-us/openspecs/office_file_formats/
- https://learn.microsoft.com/en-us/openspecs/office_standards/ms-oi29500/
- https://learn.microsoft.com/en-us/openspecs/office_standards/ms-docx/
- https://learn.microsoft.com/en-us/openspecs/office_standards/ms-xlsx/
- https://learn.microsoft.com/en-us/openspecs/office_standards/ms-pptx/

Nghiên cứu ECMA-376 và ISO/IEC 29500.

Tham khảo mã nguồn Open XML SDK và các dự án mã nguồn mở có giấy phép phù hợp.

Có thể sử dụng Open XML SDK làm công cụ validation trong môi trường kiểm thử.

Không sử dụng mã nguồn độc quyền bị rò rỉ.

Không sử dụng tài sản thương hiệu Microsoft trái phép.

Không phụ thuộc Microsoft Office trong sản phẩm cuối.

Ghi rõ tài liệu tham chiếu đối với những hành vi kỹ thuật quan trọng.

---

# 12. GEAROFFICE BRAND IDENTITY

Xây dựng nhận diện thương hiệu thống nhất.

Thương hiệu duy nhất: GearOffice.

Tên các module:

- Writer.
- Spreadsheet.
- Presentation.
- GearOffice AI.

Tên engine nội bộ: GearEngine.

Không biến các module thành thương hiệu ứng dụng độc lập.

## Color System

GearOffice:

- Primary: #14243D
- Secondary: #243B55
- Accent: #3B82F6

Writer:

- Primary: #2563EB
- Accent: #60A5FA

Spreadsheet:

- Primary: #16834A
- Accent: #4ADE80

Presentation:

- Primary: #EA580C
- Accent: #FB923C

GearOffice AI:

- Primary: #7C3AED
- Accent: #A78BFA

Màu sắc thay đổi linh hoạt theo module đang hoạt động.

Thiết kế logo GearOffice riêng, lấy cảm hứng từ chữ G, bánh răng công nghệ và khả năng xử lý tài liệu.

Logo phải:

- Hiện đại.
- Tối giản.
- Chuyên nghiệp.
- Dễ nhận diện.
- Hiển thị tốt ở kích thước nhỏ.
- Hỗ trợ nền sáng và nền tối.
- Có định dạng SVG, PNG và ICO phù hợp.

Sử dụng một icon ứng dụng chính.

Có thể tạo icon tài liệu riêng theo định dạng DOCX, XLSX và PPTX, nhưng không tạo thêm ứng dụng độc lập.

---

# 13. LIQUID GLASS DESIGN SYSTEM

Nâng cấp giao diện GearOffice theo phong cách Liquid Glass cao cấp.

Tham khảo nguyên tắc thiết kế:

- Apple Liquid Glass.
- Windows 11.
- Microsoft Fluent Design.
- Modern Native Desktop Applications.

Không sao chép nguyên trạng giao diện hoặc tài sản thương hiệu của các sản phẩm khác.

## Visual Requirements

- Translucent Surface.
- Frosted Glass.
- Background Blur.
- Subtle Refraction.
- Soft Highlights.
- Layered Transparency.
- Rounded Corners.
- Ambient Shadow.
- Adaptive Tint.
- Smooth Transitions.
- Native Desktop Appearance.

Hiệu ứng Liquid Glass phải tinh tế, không quá lòe loẹt.

Không lạm dụng gradient, glow hoặc blur.

Ưu tiên khả năng đọc nội dung và thao tác thực tế.

Áp dụng Liquid Glass cho:

- Title Bar.
- Navigation Bar.
- Document Tabs.
- Ribbon.
- Sidebar.
- Context Menu.
- Dropdown.
- Dialog.
- Floating Toolbar.
- AI Panel.
- Settings.
- Notification.
- Home Screen.
- Status Bar.

Không áp dụng hiệu ứng glass làm thay đổi nền, màu sắc hoặc nội dung thực tế của tài liệu.

Document Canvas phải hiển thị đúng định dạng gốc.

## Native GPUI Implementation

Triển khai trực tiếp bằng Rust và GPUI.

Kiểm tra khả năng blur, compositing, transparency và GPU rendering mà framework hiện tại hỗ trợ.

Nếu một hiệu ứng chưa được GPUI hỗ trợ trực tiếp, nghiên cứu phương án triển khai phù hợp với rendering pipeline hiện tại.

Không giả định tất cả hiệu ứng Liquid Glass đều có sẵn.

Không chuyển toàn bộ giao diện sang WebView để giả lập Liquid Glass.

Ưu tiên native rendering và GPU acceleration.

Cung cấp fallback:

- Reduced Transparency.
- Reduced Motion.
- High Contrast.
- Low Performance Mode.
- Solid Background Mode.

Tự động giảm các hiệu ứng đồ họa nặng khi thiết bị không đáp ứng tốt.

## Design Tokens

Tập trung quản lý:

- Colors.
- Typography.
- Spacing.
- Radius.
- Border.
- Shadow.
- Blur.
- Opacity.
- Animation Duration.
- Motion Curve.
- Focus State.
- Hover State.
- Pressed State.
- Selected State.
- Disabled State.

Không hardcode thông số giao diện rải rác trong component.

---

# 14. UNIFIED DOCUMENT WORKSPACE

Xây dựng hoặc hoàn thiện workspace tích hợp hiện tại.

Cho phép mở đồng thời:

- Nhiều file Word.
- Nhiều file Excel.
- Nhiều file PowerPoint.

Trong cùng một ứng dụng GearOffice.

Hệ thống Document Tabs phải hỗ trợ:

- New Tab.
- Close Tab.
- Reorder Tabs.
- Pin Tab.
- Duplicate Tab nếu phù hợp.
- Switch Tab.
- Unsaved Changes Indicator.
- Tab Context Menu.
- Reopen Recently Closed Documents.
- Session Restore.

Khi chuyển tab:

- Tự động nhận diện loại tài liệu.
- Chuyển đổi Ribbon.
- Chuyển đổi Toolbar.
- Chuyển đổi Context Menu.
- Chuyển đổi màu nhận diện module.
- Giữ nguyên trạng thái chỉnh sửa.
- Giữ nguyên vị trí cuộn.
- Giữ nguyên zoom.
- Giữ nguyên selection.
- Giữ nguyên Undo/Redo của từng tài liệu.

Không khởi động ứng dụng khác khi chuyển loại tài liệu.

Các tài nguyên có thể dùng chung:

- Font Cache.
- Image Cache.
- GPU Resources.
- Clipboard.
- Theme System.
- File Management.
- Localization.
- AI Provider.

Bảo đảm clipboard hoạt động chính xác giữa các module.

---

# 15. DYNAMIC RIBBON SYSTEM

Thiết kế Ribbon hiện đại theo module đang hoạt động.

Writer:

File, Home, Insert, Design, Layout, References, Mailings, Review, View, Help, AI.

Spreadsheet:

File, Home, Insert, Page Layout, Formulas, Data, Review, View, Developer, Help, AI.

Presentation:

File, Home, Insert, Design, Transitions, Animations, Slide Show, Review, View, Help, AI.

Hoàn thiện:

- Quick Access Toolbar.
- Classic Ribbon.
- Simplified Ribbon.
- Collapsible Ribbon.
- Contextual Tabs.
- Contextual Toolbar.
- Keyboard Shortcuts.
- Rich Tooltips.
- Command Search.
- Ribbon Customization.
- Status Bar.
- Zoom Controls.

Sử dụng icon tự thiết kế hoặc thư viện icon có giấy phép hợp lệ.

Chỉ hiển thị chức năng có triển khai thực tế hoặc thể hiện rõ trạng thái chưa hỗ trợ.

Không tạo nút bấm giả, placeholder hoặc chức năng không hoạt động để làm giao diện trông hoàn chỉnh.

---

# 16. GEAROFFICE HOME SCREEN

Thiết kế trang chủ chung của GearOffice.

Phong cách Liquid Glass, hiện đại và thống nhất.

Bao gồm:

- GearOffice Logo.
- Welcome Screen.
- Recent Documents.
- Pinned Documents.
- Search Documents.
- Open File.
- Create New.
- Template Library.
- Settings.
- Updates.
- Help.
- About GearOffice.

Tạo nhanh:

- Blank Document.
- Blank Workbook.
- Blank Presentation.

Template Library:

- Business.
- Government.
- Education.
- Finance.
- Reports.
- Planning.
- Personal.
- Presentations.

Ưu tiên mẫu:

- Công văn.
- Quyết định.
- Báo cáo.
- Kế hoạch.
- Giấy mời.
- Tờ trình.
- Biểu mẫu thống kê.
- Bảng tổng hợp dữ liệu.
- Báo cáo trình chiếu.

Không tự động tải tài liệu hoặc dữ liệu cá nhân lên mạng.

---

# 17. THEME AND LOCALIZATION

Hỗ trợ:

- Light Mode.
- Dark Mode.
- System Theme.
- High Contrast Mode.
- Custom Accent Color.

Tách riêng Application Theme và Document Canvas.

Dark Mode không được làm thay đổi màu sắc tài liệu gốc.

Ngôn ngữ:

- Tiếng Việt: vi-VN.
- Tiếng Anh: en-US.

Ưu tiên trải nghiệm tiếng Việt đầy đủ.

Không hardcode chuỗi giao diện.

Không dịch sai thuật ngữ chuyên ngành.

Không đổi tên thương hiệu GearOffice và GearEngine.

Không tự ý thay đổi biểu thức công thức hoặc định dạng tài liệu chỉ vì chuyển ngôn ngữ giao diện.

Typography giao diện sử dụng font hệ thống hoặc font có giấy phép phù hợp.

Tách biệt Application Fonts và Document Fonts.

---

# 18. GEAROFFICE AI

GearOffice AI là một tính năng tích hợp trong ứng dụng chính.

Không tạo ứng dụng AI riêng.

Xây dựng một AI Sidebar dùng chung và thích ứng với loại tài liệu đang mở.

Writer:

- Soạn thảo văn bản.
- Viết lại.
- Kiểm tra chính tả.
- Tóm tắt.
- Dịch thuật.
- Kiểm tra thể thức văn bản.
- Gợi ý nội dung.

Spreadsheet:

- Tạo công thức.
- Giải thích công thức.
- Phân tích dữ liệu.
- Phát hiện lỗi.
- Phát hiện bất thường.
- Làm sạch dữ liệu.
- Tổng hợp báo cáo.
- Gợi ý biểu đồ.

Presentation:

- Tạo dàn ý.
- Gợi ý bố cục.
- Tóm tắt nội dung.
- Gợi ý thiết kế.
- Tạo slide từ tài liệu khi có engine hỗ trợ.

Hỗ trợ kiến trúc AI Provider:

- Local Model.
- Ollama.
- llama.cpp khi phù hợp.
- OpenAI-compatible API.
- Custom Endpoint.

AI là tính năng tùy chọn.

Các chức năng văn phòng phải hoạt động hoàn toàn offline mà không cần AI.

Không gửi dữ liệu tài liệu ra bên ngoài khi chưa có sự đồng ý của người dùng.

Mọi thay đổi do AI đề xuất phải có khả năng xem trước, chấp nhận, từ chối và Undo.

Không tự động sửa tài liệu gốc khi chưa được phép.

---

# 19. PERFORMANCE OPTIMIZATION

GearOffice phải hướng đến hiệu năng cao, đặc biệt trên máy tính văn phòng có cấu hình phổ thông.

Tận dụng Rust, GPUI và GPU Rendering.

Triển khai hoặc hoàn thiện:

- GPU Accelerated Rendering.
- Virtualized Spreadsheet.
- Lazy Loading.
- Incremental Layout.
- Incremental Calculation.
- Multithreaded Processing.
- Background Parsing.
- Asynchronous File Loading.
- Font Cache.
- Glyph Cache.
- Image Cache.
- Resource Deduplication.
- Memory-efficient XML Parsing.
- Incremental Serialization.
- Efficient GPU Resource Management.

Không block UI Thread trong các tác vụ nặng.

Có Progress Indicator thực tế khi mở hoặc lưu tài liệu lớn.

Cho phép hủy các thao tác có thể hủy an toàn.

Kiểm thử:

- Workbook 100.000 dòng.
- Workbook 1.000.000 dòng.
- Workbook có nhiều sheet.
- Workbook có hàng trăm nghìn công thức.
- Tài liệu Word 100 trang.
- Tài liệu Word 1.000 trang.
- Tài liệu chứa nhiều hình ảnh.
- Presentation chứa nhiều slide và media.
- Nhiều tài liệu mở đồng thời.

Đo lường:

- Startup Time.
- Document Open Time.
- Save Time.
- Calculation Time.
- Layout Time.
- RAM Usage.
- CPU Usage.
- GPU Usage.
- Frame Time.
- UI Responsiveness.

Không hy sinh tính chính xác hoặc tính toàn vẹn dữ liệu để đạt hiệu năng cao.

Không đặt ra hoặc công bố số liệu benchmark chưa được đo thực tế.

---

# 20. DOCUMENT RECOVERY AND SECURITY

Hoàn thiện:

- AutoSave.
- AutoRecovery.
- Crash Recovery.
- Temporary Files.
- Session Restore.
- Atomic Save.
- File Lock Detection.
- Read-only Mode.
- Backup Version.
- Safe Save As.

Không ghi đè tài liệu gốc khi phát hiện lỗi nghiêm trọng.

Bảo vệ ứng dụng khỏi:

- Malformed XML.
- ZIP Bombs.
- Path Traversal.
- Unsafe External Relationships.
- Malicious Embedded Objects.
- Untrusted Macros.
- Resource Exhaustion.

Không tự động tải external resources khi mở tài liệu không tin cậy.

Có cơ chế cảnh báo khi tài liệu chứa external links hoặc active content.

Không làm mất chữ ký số khi chỉ mở và xem tài liệu.

Nếu người dùng chỉnh sửa khiến chữ ký số không còn hợp lệ, phải thông báo rõ ràng.

Không giả lập trạng thái chữ ký hợp lệ.

---

# 21. MICROSOFT OFFICE DIFFERENTIAL TESTING

Xây dựng hệ thống kiểm thử đối chiếu giữa GearOffice và Microsoft Office.

Microsoft Office chỉ được dùng trong môi trường phát triển và kiểm thử tham chiếu.

## Writer Testing

So sánh:

- Nội dung văn bản.
- Font.
- Font Size.
- Số trang.
- Vị trí ngắt trang.
- Vị trí ngắt dòng.
- Vị trí ký tự.
- Vị trí đoạn văn.
- Bảng.
- Hình ảnh.
- Header.
- Footer.
- Numbering.
- Print Layout.

## Spreadsheet Testing

So sánh:

- Công thức.
- Giá trị ô.
- Data Types.
- Cached Values.
- Cell Styles.
- Number Formats.
- Row Heights.
- Column Widths.
- Merge Cells.
- Image Positions.
- Chart Data.
- Defined Names.
- Conditional Formatting.
- Sheet Views.
- Print Layout.

## Presentation Testing

So sánh:

- Slide Count.
- Slide Size.
- Slide Layout.
- Text.
- Font.
- Shape Position.
- Image Position.
- Object Size.
- Rotation.
- Cropping.
- Charts.
- Tables.
- Slide Master.
- Animations.
- Transitions.

## Visual Regression Testing

Thực hiện:

1. Render tài liệu bằng Microsoft Office.
2. Render cùng tài liệu bằng GearOffice.
3. Chuẩn hóa font, DPI, zoom và môi trường.
4. So sánh hình ảnh.
5. Phát hiện sai lệch bố cục.
6. Tạo Difference Map.
7. Xác định module gây lỗi.
8. Viết regression test.
9. Sửa lỗi.
10. Kiểm thử lại.

Sử dụng Pixel Diff và Structural Similarity Index khi phù hợp.

Không dùng riêng tỷ lệ pixel giống nhau để kết luận tương thích hoàn toàn.

Phải kiểm tra đồng thời cấu trúc, nội dung, công thức, hình ảnh và bố cục.

## Round-trip Testing

Kiểm thử:

Microsoft Office → GearOffice → Microsoft Office.

Microsoft Office → GearOffice → Edit → Save → Microsoft Office.

Microsoft Office → GearOffice → Save As → Microsoft Office.

GearOffice → Microsoft Office → GearOffice.

Yêu cầu:

- Không mất dữ liệu.
- Không mất công thức.
- Không mất hình ảnh.
- Không mất font.
- Không mất định dạng.
- Không làm hỏng tài liệu.
- Không xuất hiện yêu cầu Repair File.
- Không phá hủy các thành phần chưa được hỗ trợ.

Nếu môi trường không có Microsoft Office, sử dụng reference fixtures hợp lệ và đánh dấu các bài kiểm thử cần Office là NOT VERIFIED.

Không tạo kết quả PASS giả.

---

# 22. WINDOWS INTEGRATION

GearOffice phải tích hợp như một ứng dụng desktop hoàn chỉnh.

Đồng bộ:

- Application Title.
- Application Icon.
- Executable Metadata.
- Product Name.
- File Description.
- Taskbar.
- Start Menu.
- Desktop Shortcut.
- File Properties.
- Installed Apps.
- Open With.
- File Associations.
- Uninstall Information.

Executable chính:

GearOffice.exe

Installer:

GearOffice-Setup-x64.exe

Không tạo nhiều executable ứng dụng riêng cho Writer, Spreadsheet hoặc Presentation.

File Association phải tự động mở module tương ứng trong GearOffice.

Không tự ý thay đổi ứng dụng mở file mặc định của Windows khi chưa được người dùng đồng ý.

---

# 23. INSTALLER AND AUTO UPDATE

Hoàn thiện bộ cài:

- Install.
- Upgrade.
- Repair.
- Uninstall.
- Installation Directory.
- Desktop Shortcut.
- Start Menu Shortcut.
- File Association Options.
- Language Selection.

Tận dụng packaging system hiện tại nếu phù hợp.

Có thể nghiên cứu Inno Setup, NSIS hoặc WiX.

Xây dựng cơ chế Auto Update an toàn:

- HTTPS.
- Version Manifest.
- Package Integrity Verification.
- Digital Signature Verification khi có hạ tầng ký số.
- Update Rollback.
- Stable Channel.
- Beta Channel.

Không giả lập chứng nhận nhà phát hành hoặc chữ ký số.

Không làm mất dữ liệu hoặc cấu hình người dùng khi cập nhật.

---

# 24. LICENSE AND OPEN SOURCE COMPLIANCE

Tuân thủ giấy phép của ibisOffice và toàn bộ dependency.

Giữ đầy đủ:

- Copyright Notices.
- License Files.
- Required Attribution.
- Third-party Notices.

Không xóa thông tin ghi nhận bắt buộc của dự án gốc trong quá trình đổi thương hiệu.

Kiểm tra chính xác các điều khoản AGPL và nghĩa vụ cung cấp mã nguồn tương ứng khi phân phối hoặc cung cấp phiên bản sửa đổi qua mạng.

Nếu sử dụng giấy phép thương mại, phải có giấy phép hợp lệ.

Không sử dụng:

- Mã nguồn độc quyền bị rò rỉ.
- Logo Microsoft trái phép.
- Icon Microsoft trích xuất từ phần mềm.
- Font thương mại không được phép phân phối.
- Dependency có giấy phép không tương thích.

Không tự tạo tên pháp nhân, chứng nhận hoặc thông tin bản quyền chưa được cung cấp.

---

# 25. ENGINEERING RULES

Các nguyên tắc bắt buộc:

- Không viết lại toàn bộ dự án nếu không cần thiết.
- Không phá vỡ kiến trúc All-in-One.
- Không ghi đè các thay đổi hiện tại.
- Không loại bỏ chức năng cũ.
- Không tạo chức năng giả.
- Không hardcode kết quả kiểm thử.
- Không làm mất dữ liệu để sửa lỗi tương thích.
- Không bỏ qua lỗi compilation.
- Không bỏ qua regression test.
- Không phụ thuộc Microsoft Office trong runtime.
- Không sử dụng dịch vụ online bắt buộc.
- Không đánh đổi tính chính xác để lấy tốc độ.
- Không tách GearOffice thành nhiều ứng dụng.
- Không thay đổi nội dung tài liệu để phù hợp với giao diện.
- Không tuyên bố đã hoàn thành nếu chưa được xác minh.

Mỗi thay đổi phải:

1. Có mục tiêu rõ ràng.
2. Có phạm vi hợp lý.
3. Có test phù hợp.
4. Có khả năng rollback.
5. Không gây regression.
6. Có tài liệu kỹ thuật khi cần thiết.

Không thực hiện thay đổi lớn thiếu kiểm soát trên toàn bộ repository.

---

# 26. IMPLEMENTATION PRIORITIES

Triển khai theo thứ tự:

## P0 – Data Integrity

- Lossless OOXML.
- Formula Preservation.
- Image Preservation.
- Font Preservation.
- Unknown Parts Preservation.
- Atomic Save.
- Document Validation.

## P1 – Spreadsheet Compatibility

- Formula Engine.
- Calculation Engine.
- Worksheet Layout.
- Cell Formatting.
- Image Positioning.

## P2 – Writer Compatibility

- Font Engine.
- Text Layout.
- Pagination.
- Tables.
- Headers and Footers.
- Images.
- Print Layout.

## P3 – Presentation Compatibility

- Slide Rendering.
- Slide Master.
- Drawing.
- Images.
- Charts.
- Animations.
- Transitions.

## P4 – Future Compatibility

- Extensible Handlers.
- Formula Registry.
- OOXML Extensions.
- Compatibility Profiles.
- Unknown Feature Preservation.

## P5 – Performance and Stability

- Memory Optimization.
- GPU Optimization.
- Incremental Processing.
- Crash Recovery.
- Large Document Handling.

## P6 – Unified Workspace

- Document Tabs.
- Dynamic Ribbon.
- Shared Resources.
- Session Restore.
- Unified File Management.

## P7 – Liquid Glass UI

- Design Tokens.
- Brand Identity.
- Home Screen.
- Ribbon.
- Sidebar.
- Themes.
- Localization.

## P8 – Advanced Features

- VBA Compatibility.
- Automation.
- Advanced Office Features.
- GearOffice AI.

## P9 – Production Release

- Windows Integration.
- Installer.
- Auto Update.
- Security Testing.
- Release Validation.

Không ưu tiên làm đẹp giao diện trước khi xác định được các nguy cơ mất dữ liệu và lỗi engine nghiêm trọng.

---

# 27. DOCUMENTATION AND TRACKING

Tạo và duy trì:

- PROJECT_AUDIT.md
- ARCHITECTURE.md
- IMPLEMENTATION_PLAN.md
- IMPLEMENTATION_PROGRESS.md
- COMPATIBILITY_AUDIT.md
- COMPATIBILITY_MATRIX.md
- KNOWN_ISSUES.md
- TEST_REPORT.md
- PERFORMANCE_REPORT.md
- SECURITY_REPORT.md
- DESIGN_SYSTEM.md
- BRAND_GUIDELINES.md
- LICENSE_COMPLIANCE.md
- CHANGELOG.md
- RELEASE_CHECKLIST.md

Compatibility Matrix phải phân loại:

- PASS.
- PARTIAL.
- FAIL.
- NOT IMPLEMENTED.
- NOT VERIFIED.

Mỗi trạng thái PASS phải có bằng chứng kiểm thử.

Ghi rõ:

- Expected Behavior.
- Actual Behavior.
- Reference Office Version.
- Test Fixture.
- Implementation Status.
- Related Source Files.
- Known Limitations.
- Regression Test.

Không tạo tài liệu chỉ để báo cáo rằng công việc đã hoàn thành khi mã nguồn chưa được triển khai.

---

# 28. BUILD AND VALIDATION

Sau mỗi nhóm thay đổi:

- Kiểm tra git status.
- Kiểm tra diff.
- Chạy formatter.
- Chạy compiler checks.
- Chạy unit tests.
- Chạy integration tests.
- Chạy regression tests.
- Chạy static analysis phù hợp.
- Kiểm tra performance regression.
- Build phiên bản ứng dụng.

Sử dụng các lệnh Cargo phù hợp với workspace thực tế.

Không tự ý bỏ qua các test đang thất bại.

Phân biệt lỗi đã tồn tại trước khi chỉnh sửa và lỗi phát sinh từ thay đổi mới.

Nếu thiếu dependency, công cụ build hoặc môi trường Microsoft Office, ghi rõ giới hạn.

Không báo cáo rằng đã build hoặc kiểm thử thành công khi chưa thực hiện được.

---

# 29. FINAL ACCEPTANCE CRITERIA

GearOffice phải là một ứng dụng duy nhất có khả năng:

- Mở Word, Excel và PowerPoint trong cùng một workspace.
- Chỉnh sửa tài liệu Office độc lập.
- Bảo toàn công thức Excel.
- Bảo toàn font chữ Word.
- Bảo toàn hình ảnh.
- Bảo toàn biểu đồ.
- Bảo toàn bảng biểu.
- Bảo toàn cấu trúc tài liệu.
- Bảo toàn bố cục.
- Bảo toàn macro.
- Bảo toàn dữ liệu mở rộng chưa hỗ trợ.
- Mở và lưu tài liệu an toàn.
- Có giao diện Liquid Glass thống nhất.
- Có thương hiệu GearOffice riêng.
- Có GearEngine độc lập.
- Có GearOffice AI tùy chọn.
- Hoạt động offline.
- Có khả năng mở rộng lâu dài.
- Có hiệu năng phù hợp với máy tính văn phòng.
- Có bộ cài Windows chuyên nghiệp.

Một tài liệu mở bằng Microsoft Office và GearOffice phải đạt mức tương đương về nội dung, tính toán, bố cục và hiển thị trong phạm vi đã được kiểm thử.

Không đánh đồng việc bảo toàn dữ liệu với khả năng thực thi hoặc hiển thị đầy đủ tính năng.

Không tuyên bố tương thích 100% toàn bộ Microsoft Office nếu vẫn còn chức năng chưa được hỗ trợ hoặc chưa được xác minh.

---

# 30. START IMPLEMENTATION

Hãy bắt đầu ngay trên workspace GearOffice hiện tại.

Thực hiện:

1. Kiểm tra repository và những thay đổi hiện có.
2. Xác định kiến trúc thực tế.
3. Build và kiểm thử baseline.
4. Tạo PROJECT_AUDIT.md.
5. Tạo COMPATIBILITY_MATRIX.md.
6. Xác định nguy cơ mất dữ liệu nghiêm trọng nhất.
7. Viết test tái hiện vấn đề.
8. Triển khai hạng mục P0.
9. Build và kiểm thử lại.
10. Cập nhật tiến độ.
11. Tiếp tục hạng mục ưu tiên tiếp theo trong phạm vi môi trường và phiên làm việc cho phép.

Không chỉ trả về kế hoạch, giải thích, mockup hoặc đoạn code minh họa.

Hãy trực tiếp chỉnh sửa mã nguồn, triển khai chức năng thực tế và tạo ra kết quả có thể build, chạy và kiểm thử.

Nếu không thể hoàn thành toàn bộ dự án trong một phiên làm việc, lưu lại trạng thái triển khai, các thay đổi đã thực hiện, kết quả kiểm thử và công việc tiếp theo để phiên phát triển sau có thể tiếp tục chính xác.

Mục tiêu cuối cùng:

GearOffice – One Application. All Documents. Independent Engine.

Một bộ phần mềm văn phòng All-in-One hiện đại, có bản sắc riêng, hiệu năng cao, khả năng tương thích Microsoft Office tối đa và kiến trúc đủ linh hoạt để phát triển trong nhiều năm.

---

# 31. PERSISTENT COMPATIBILITY, LOSSLESS & STRICT AI ISOLATION RULES

Các quy tắc bắt buộc duy trì xuyên suốt mọi phiên phát triển về sau:

- **Compatibility First & Lossless Document Processing**: Mọi thao tác lưu OOXML (`DOCX/DOCM/DOTX/DOTM`, `XLSX/XLSM/XLTX/XLTM`, `PPTX/PPTM/POTX/POTM/PPSX/PPSM`) phải bảo toàn nguyên vẹn mọi thành phần chưa hỗ trợ (`customXml`, `embeddings`, `media`, `vbaProject.bin`, `mc:AlternateContent`, `extLst`, unknown parts) và đi qua `Package::validate()` + `SaveGuardEngine` + Atomic Save (`write_replacing` / `gear_core::atomic_write`).
- **No Silent Macro Stripping or Format Conversion**: Không tự động xóa macro (`vbaProject.bin`) hay ép đổi phần mở rộng `.docm`/`.xlsm`/`.pptm` sang định dạng không macro khi người dùng chỉ nhấn Save (`Ctrl+S`); chỉ gỡ bỏ macro khi người dùng chủ động Save As sang định dạng không macro và có cảnh báo rõ ràng.
- **No Fake Formulas or Fake Capabilities**: Không ghi đè công thức chưa hỗ trợ bằng số 0, chuỗi trống hay kết quả giả; không đăng ký hàm giả; không tuyên bố tương thích 100% khi chưa có bằng chứng kiểm thử.
- **Strict AI Engine Isolation**: Giữ nguyên ranh giới cách ly cấp crate giữa `gear-ai-writer`, `gear-ai-spreadsheet`, `gear-ai-transport`, `gear-ai-router`, và `gear-ai-ui`. Không hợp nhất Writer AI và Spreadsheet AI trở lại; không phụ thuộc Microsoft Office runtime; không gây regression cho PDF Editor thủ công; không tích hợp AI vào Presentation hoặc PDF khi chưa có chỉ đạo mới.
- **Performance & Data Integrity First**: Lazy initialization cho Compatibility Inspector và mọi AI engine; không tự ý thay đổi giấy phép hoặc xóa `LICENSE`/`NOTICE`/copyright headers bắt buộc.

---

# 32. PERSISTENT GEARENGINE 2.0 PERFORMANCE & ACCURACY RULES

Các quy tắc nền tảng bắt buộc duy trì xuyên suốt mọi phiên phát triển GearEngine 2.0:

- **Performance First & Accuracy First**: Không đánh đổi độ chính xác dữ liệu, công thức, layout hay bảo toàn OOXML để lấy tốc độ. Không bỏ qua worksheet, trang, slide, hình ảnh, hay thành phần chưa hỗ trợ khi mở hoặc lưu tài liệu.
- **No Blocking UI & Progressive Document Loading**: Không đọc toàn bộ file lớn (100 MB–1 GB+) trên UI thread chỉ để nhận diện định dạng hoặc trích xuất cấu trúc. Luôn ưu tiên pipeline đa giai đoạn (`Opening -> StructureReady -> FirstContentReady -> InteractiveReady -> PartiallyLoaded / Calculating -> FullyReady | Cancelled | Failed`) thông qua `gear_core::loader::ProgressiveLoadHandle` và `ibis_formats::progressive_loader` với khả năng hủy tác vụ hợp tác (`CancellationToken`) và đơn vị tiến độ thật (không giả lập phần trăm).
- **Bounded Resources & Active-Document Protection**: Sử dụng `gear_core::scheduler::GearScheduler` (pool giới hạn, 5 mức ưu tiên `P0..P4`, `DocumentRevisionGuard`, dedup, không busy-wait) và `gear_core::memory::GearMemoryBudget` (ưu tiên giữ cache của tài liệu đang mở, tự động giải phóng tài liệu nền khi áp lực bộ nhớ tăng, thu hồi 100% khi đóng tài liệu).
- **Zero Redundant Parsing**: Không parse lại ZIP Central Directory hoặc `_rels/.rels` nhiều lần trong cùng một luồng mở tài liệu (`ibis_formats::save::open_progressive_with` phân loại `Kind` trực tiếp từ `ibis_ooxml::Package` đã mở).
- **Grounded Benchmarks Only**: Mọi báo cáo hiệu năng phải dựa trên số đo thực tế từ bản biên dịch `--release` (`gearengine2_large_doc_bench`), ghi rõ kích thước file, số byte đọc từ đĩa, thời gian từng giai đoạn và trạng thái xác minh thực tế.


---

# PERMANENT ENGINE MIGRATION POLICY (ACTIVE FOR ALL MILESTONES)

> Full policy document: [GEAROFFICE_ENGINE_POLICY.md](./GEAROFFICE_ENGINE_POLICY.md)

1. **Product Identity:** Unified All-in-One GearOffice (Writer, Spreadsheet, Presentation, PDF), one `GearOffice.exe`, one installer, Rust + GPUI, existing UI, GearAI (DeepSeek). Never split into separate apps.
2. **Engineering Priorities (strict order):** (1) Data integrity → (2) Microsoft Office compatibility → (3) Functional correctness → (4) Visual fidelity → (5) Performance → (6) Memory efficiency → (7) Independent source implementation. Never claim 100% compatibility without verified evidence.
3. **Independent Implementation & Licensing:** Never rename, copy, or paraphrase `ibis-*` source to claim independence. Use public specifications, independent architecture, and license-compatible third-party crates. Never delete or alter `LICENSE`, `NOTICE`, copyright headers, or required attribution; never relicense unilaterally. Distinguish dependency independence, source provenance, functional migration, and legal obligations.
4. **Document Integrity:** One authoritative editable model per native document; validated commands & transactions; save pipeline requires source identity, immutable changeset, staging package, full validation before atomic replacement, and revision-aware acknowledgement. Never overwrite on failed validation; never fabricate fake data; never lose unknown parts, macro payloads, or unloaded data.
5. **Performance:** Lazy initialization, progressive opening, bounded memory, virtualized rendering, incremental computation, cancellation. Never block UI thread; never run legacy + native parsing unconditionally; never substitute headless benchmarks for real GUI behavior.
6. **Current Execution Mode (`SOURCE_ONLY`):** Do NOT run `cargo build`, `cargo check`, `cargo test`, benchmarks, compilation, EXE packaging, or installers until the project owner explicitly authorizes verification mode. Test source may be added but not executed. Never enable unverified native backends by default.
7. **Milestone Workflow:** Before each milestone, read `HEAD`, actual source, and prior reports; reuse existing engines; identify real consumers & blockers; never reset repo or overwrite user changes. After each milestone, update `MIGRATION_PROGRESS.md`, `MICROSOFT_OFFICE_COMPATIBILITY_MATRIX.md`, `SOURCE_PROVENANCE.md`, and `KNOWN_ISSUES.md`; label implemented / partial / unsupported / not verified; report exact changed files, functions, and production call paths. No placeholders; no unrequested milestone jumps; never commit personal data, government/agency documents, API keys, or credentials.
