# Các Giới hạn & Hạng mục Đã biết (`KNOWN_ISSUES.md`)

Tài liệu liệt kê trung thực các giới hạn kỹ thuật hiện tại và những mục chưa triển khai đầy đủ để người dùng và nhóm phát triển nắm rõ (không tuyên bố quá phạm vi thực tế).

---

## 1. Giới hạn của Kho Tri thức Pháp luật Cục bộ (`LegalKnowledgeBase`)

- Kho mặc định tích hợp sẵn 12 văn bản nền tảng cốt lõi đã được xác minh (`30/2020/NĐ-CP`, `110/2004/NĐ-CP`, `09/2010/NĐ-CP`, `02/2011/QH13`, `25/2018/QH14`, `45/2019/QH14`, `91/2015/QH13`, `80/2015/QH13`, `63/2020/QH14`, `29/2018/QH14`, `42/2013/QH13`, `61/2018/NĐ-CP`).
- Các thông tư chuyên ngành, nghị định mới hơn hoặc văn bản của từng địa phương chưa có sẵn trong kho mặc định sẽ được gắn nhãn **Chưa xác minh** kèm thông báo *"Căn cứ pháp lý này chưa được xác minh đầy đủ."* Cơ quan có thể nạp thêm qua định dạng JSON cục bộ (`LegalKnowledgeBase::import_from_json`), hoặc tích hợp đồng bộ tự động từ nguồn chính thống (`vbpl.vn` / `vanban.chinhphu.vn`) ở giai đoạn tiếp theo.
- GearOffice AI không thay thế ý kiến pháp lý chuyên môn hoặc trách nhiệm thẩm định của cán bộ pháp chế / người ký ban hành.

---

## 2. Giới hạn Tự động Phát hiện & Ẩn Dữ liệu Nhạy cảm (`privacy.rs`)

- Bộ quét PII tự động (CCCD 12 số/9 số có ngữ cảnh, SĐT Việt Nam, Email, STK/MST có ngữ cảnh, dấu `MẬT`/`TỐI MẬT`/`TUYỆT MẬT`) là lớp bảo vệ kỹ thuật mang tính hỗ trợ, **không đảm bảo phát hiện 100%** mọi trường hợp dữ liệu mật diễn đạt tự do hoặc nằm trong hình ảnh scan.
- Đối với tài liệu mật nhà nước, người dùng cần bật chế độ **Chỉ cục bộ (`LocalOnly`)** ngay từ đầu.

---

## 3. Chế độ `LocalOnly` (Không gửi dữ liệu ra API ngoài)

- Trong chế độ `LocalOnly`, các thao tác xử lý cục bộ bằng Rust (rà soát pháp lý/thể thức Word, sửa thể thức an toàn, tra cứu kho pháp luật cục bộ, phân tích bảng tính 100.000 dòng) hoạt động tức thì mà không gửi dữ liệu ra mạng.
- Chưa tích hợp mô hình ngôn ngữ cục bộ (Local LLM GGUF/ONNX) trong binary `GearOffice.exe` (để giữ dung lượng cài đặt gọn nhẹ); do đó yêu cầu soạn thảo sáng tạo tự do trong chế độ `LocalOnly` sẽ hiển thị thông báo rõ ràng thay vì tự ý gửi ra API bên ngoài.

---

## 4. Hạn chế Kiểm thử Tích hợp GPUI Headless / Upstream Fixtures

- Một số test nội bộ cũ của upstream `ibis-office-shell` tham chiếu tài nguyên nội bộ không có trong workspace này (`publish/docs/resource-list.txt`, `test/editing/*`); vì vậy việc kiểm thử tự động các module mới được thực hiện trực tiếp trong `ibis-doc-service`, `ibis-office-base`, `ibis-calc`, `ibis-ooxml`, `ibis-formats` và kiểm tra biên dịch đầy đủ trên `ibis-office-app --bin GearOffice` cùng `ibis-mcp`.
- Live streaming với máy chủ thật `api.2gear.me` phụ thuộc kết nối mạng và Access Key người dùng khi chạy ứng dụng thực tế; trong bộ test tự động ngoại tuyến, luồng multi-step Agent và parser đa định dạng được kiểm thử bằng provider mô phỏng xác định (deterministic scripted provider).

---

## 5. Giới hạn Hiệu năng & Triển khai Proxy

- Trên Windows, stack mặc định của thread test Rust debug là 1 MB; các thao tác `FlowCommand` phức tạp trên Word cần thread stack 8 MB (khớp cấu hình `/STACK:8388608` của `crates/ibis-office-app/build.rs` cho `GearOffice.exe`). Các bài test Word trong `ai_agent_suite.rs`, `upgrade_suite.rs` và `ai_regression_suite.rs` đã cấu hình tường minh thread stack 8 MB để chạy ổn định.
- Thay đổi phía proxy (`server/src/services/ai.service.js`, `server/src/routes/chat.routes.js`) đã được nâng cấp và kiểm thử 15/15 PASS cục bộ, hỗ trợ truyền mảng `messages` đa lượt và `runtimeContext` thẳng vào `systemInstruction` của DeepSeek; cần triển khai bản `server/` mới lên máy chủ `https://api.2gear.me` để tận dụng trọn vẹn `messages` đa lượt phía server (trong lúc chưa deploy lại server, client `GearOffice.exe` vẫn tương thích ngược đầy đủ vì đã nhúng đồng bộ `action_protocol` + OS clock + lịch sử rút gọn vào `prompt` và tự động lọc/chặn bất thường ở phía client).
- Nếu máy chủ `api.2gear.me` phía production vẫn còn tier nào trỏ sang nhà cung cấp Google/Gemini có bật grounding, client đã đặt mặc định `grounding: false` và chặn lọc URL nội bộ `immersive_entry_chip` / `grounding-api-redirect` nhưng quản trị viên vẫn nên xác minh file `.env` trên máy chủ production đang cấu hình đúng `MODEL_*=deepseek:...`.


---

## Known Issues Update (2026-12-13 — GearLayout 1.0 / GearTypography 1.1 / GearWriter Formats 1.1)

- **Build & Test Pending (`NOT VERIFIED`):** All changes in `gear-writer-formats` 1.1, `gear-typography` 1.1, `gear-layout` 1.0, and `ibis-office-shell/src/native_writer.rs` were authored under source-only restrictions and have not yet been compiled or tested.
- **Word Layout Scope Limitations:** Floating DrawingML wrap integration into flow pagination, Track Changes visual rendering, and complex table structural mutations (cell split/merge write-back) are guarded by `LayoutCapabilityGate` and route to the verified legacy Word path until implemented.
- **Microsoft Word Reference Harness:** Optional comparison types (`WordReferenceComparison`) are defined in `gear-layout::diagnostics`, pending execution on a Windows host with Microsoft Word installed.


---

## Known Issues Update (2026-12-13 — GearRender 1.0 / GearWriter Native 1.0 / GearLayout 1.1)

- **Build & Test Pending (`NOT VERIFIED`):** All changes in `gear-layout` 1.1, `gear-render` 1.0, `gear-writer` 1.0, `native_writer.rs`, and `native_writer_render.rs` are source-only and have not yet been compiled or tested.
- **GPUI Glyph Atlas Binding:** `native_writer_render.rs` paints backgrounds, borders, selections, carets, decorations, and explicit `.notdef` boxes; binding `PositionedGlyph::glyph_id` + `FontFaceId` directly into GPUI's native glyph atlas paint call is the next compile-verified step.
- **Structural Word Edits:** `WriterCommand::SplitParagraph` and `MergeParagraph` intentionally return `WriterError::UnsupportedStructuralEdit` until structural DOCX serialization is implemented and verified.
- **Opt-In Default:** `NativeWordMode` defaults to `Legacy` (`GEAROFFICE_NATIVE_WORD=preview|edit` required to opt in) to guarantee zero regression to production DOCX editing.


---

## Known Issues Update (2026-12-13 — GearRender 1.0 GPUI Adapter)

- **`DrawImage` in `native_writer_render.rs`:** Neutral `RenderCommand::DrawImage` is defined, but GPUI GPU texture decode/upload for Word media parts is not yet wired (documents with DrawingML/images are gated out by `LayoutCapabilityGate` and safely use legacy Word).
- **Runtime / Compile Verification (`NOT VERIFIED`):** Under `GEAROFFICE_ENGINE_POLICY.md` (`SOURCE_ONLY`), `paint_glyph` / `resolve_font` / `PathBuilder` adapter calls and `workspace.rs` integration have not yet been compiled or tested.


---

## Known Issues Update (2026-12-13 — GearWriter Native 1.0)

- **Multi-Paragraph Selection & Structural Edits:** `copy_selected_text()`, `interaction_overlay()` selection highlights, and `AiWordAction::ReplaceSelectionText` currently enforce single-paragraph / single-run safety; `SplitParagraph` / `MergeParagraph` return `UnsupportedStructuralEdit` until structural DOCX serialization is implemented.
- **Underline & Paragraph Indentation/Spacing Write-Back:** `dispatch_native_word_ribbon_format()` wires bold, italic, font size, font family, color, and paragraph alignment; underline and paragraph spacing/indent XML write-back are next in `gear-writer-formats` 1.2.
- **Verification Pending (`NOT VERIFIED`):** Under `SOURCE_ONLY` policy, no build, check, or test has been executed.


---

## Known Issues Update (2026-12-13 — GearWriter 2.0)

- **Structural Table & Section Save:** `table_ops.rs` mutates `WriterDocument` cleanly in memory, while structural `<w:tbl>` / `<w:sectPr>` DOCX XML patch serialization is pending before enabling structural table edits in production save.
- **PDF Byte Writer Binding:** `build_print_preview_and_pdf_plan()` produces exact `PageDisplayList` page plans; connecting a vector PDF byte emitter (`krilla`) to `PageDisplayList` is pending.
- **Verification Pending (`NOT VERIFIED`):** All GearWriter 2.0 additions remain uncompiled and untested under `SOURCE_ONLY` policy.


---

## Known Issues Update (2026-12-13 — GearSpreadsheet 3.0 / GearCalc 2.0)

- **`GearCalcEngine` Evaluator Dispatch:** New `functions_2_0.rs` implementations are exposed as public APIs; wiring every new function name into `evaluator.rs::eval_function` + Excel reference test suite is pending verification mode.
- **Verification Pending (`NOT VERIFIED`):** Under `SOURCE_ONLY` policy, no build, check, or test has been executed.


---

## Known Issues Update (2026-12-13 — GearPresentation 1.0)

- **Slide Rendering & Editing:** `gear-presentation-formats` provides progressive metadata/slide loading and targeted shape text/transform save; GPU slide rendering, animations playback, and slide reordering/insertion remain on `ibis-office-pptx` until the next Presentation milestone.
- **Verification Pending (`NOT VERIFIED`):** Under `SOURCE_ONLY` policy, no build, check, or test has been executed.


### GearPDF Core 1.0 (`SOURCE_ONLY` — 2026-12-13)
- **[UNVERIFIED]** `crates/gear-pdf` and `crates/ibis-office-shell/src/native_pdf.rs` were authored in `SOURCE_ONLY` mode and have not yet been compiled or tested (`cargo check` / `cargo test` pending).
- **[LIMITATION]** `gear-pdf` 1.0 supports classic xref tables and `/Prev` incremental revisions; PDF 1.5+ cross-reference streams (`/Type /XRef`) and compressed object streams (`/ObjStm`) currently return `PdfError::UnsupportedFeature` and fall back safely to the legacy PDF path.
- **[LIMITATION]** `gear-pdf` 1.0 reports `can_native_render = false`; visual page rendering remains on `ibis-pdf`/`ibis-office-pdf` until the `hayro-interpret` → `gear-render` adapter is completed.


### GearPDF Native 1.0 (`SOURCE_ONLY` — 2026-12-13)
- **[UNVERIFIED]** `crates/gear-pdf-ui`, `crates/gear-pdf/src/redaction.rs`, and shell wiring in `editor.rs` / `save.rs` / `native_pdf.rs` were authored in `SOURCE_ONLY` mode and have not been compiled or tested yet.
- **[REDACTION LIMITATION]** `apply_redaction_and_rewrite_transactional()` purges prior `/Prev` revisions and scrubs matched literal `Tj` text objects + `/Info` metadata, but does NOT yet pixel-scrub rasterized/scanned images or nested Form XObjects. Do not claim certified secure redaction without full audit.


### GearFormats 1.0 + GearODF 2.0 (`SOURCE_ONLY` — 2026-12-13)
- **[UNVERIFIED]** `crates/gear-formats`, `crates/gear-odf/src/{odt.rs, odp.rs}`, and `crates/ibis-office-shell/src/native_formats.rs` were authored in `SOURCE_ONLY` mode and have not yet been compiled or tested.
- **[LIMITATION]** Legacy binary Office formats (`DOC`, `XLS`, `PPT`) are import-only; no legacy binary writer is implemented (saving requires explicit Save As to a modern format).
- **[LIMITATION]** `EMF`/`WMF` and `EOT` remain on `ibis-emf`/`ibis-eot` fallbacks to avoid degrading drawing or embedded-font fidelity.


### GearShell 1.0 + GearApp 1.0 + GearBoost 3.0 (`SOURCE_ONLY` — 2026-12-13)
- **[UNVERIFIED]** `crates/gear-shell` and `crates/gear-boost` were authored in `SOURCE_ONLY` mode and have not yet been compiled, unit-tested, or benchmarked.
- **[PENDING CUTOVER]** `ibis-office-app` still compiles with legacy `ibis-*` UI/renderer crates as active production fallbacks until full verification and parity sign-off.


### Final Independence Audit (`SOURCE_ONLY` — 2026-12-13)
- **[UNVERIFIED]** Release dependency resolution (`cargo tree`) and workspace compilation (`cargo +1.95.0 check` / `cargo +1.95.0 test`) across the 25 `gear-*` crates have not been executed yet due to `SOURCE_ONLY` mode.
- **[LEGAL / INDEPENDENCE BLOCKER]** `GearOffice.exe` (`ibis-office-app`) still links 18 mandatory `ibis-*` crates (`AGPL-3.0-only`); GearOffice is NOT yet eligible for relicensing or removing `NOTICE` attribution.


### GearWriter 2.1 + GearRender 1.1 (`SOURCE_ONLY` — 2026-12-13)
- **[UNVERIFIED]** `structural.rs`, `pdf_export.rs`, `display_list.rs` DrawingML extensions, and `native_writer_render.rs` GPU image/transform handlers were authored in `SOURCE_ONLY` mode and have not yet been compiled or tested.
- **[LIMITATION]** Vector PDF export currently emits standard Type1 `/Times-Roman` text operators; full embedded Unicode TrueType font subsetting (via `krilla` / `subsetter`) for Vietnamese diacritics in exported PDFs is planned for the verification phase.


### GearSpreadsheet Native 3.1 + GearCalc 2.1 (`SOURCE_ONLY` — 2026-12-13)
- **[UNVERIFIED]** Live dispatcher additions in `gear-calc/src/evaluator.rs`, `gear-spreadsheet/src/{native_grid.rs, pivot.rs, features.rs}`, and `native_sheet_grid.rs` were authored in `SOURCE_ONLY` mode and have not yet been compiled or tested.
- **[SPILL / MULTI-CELL ARRAY LIMITATION]** `SEQUENCE` and `TEXTSPLIT` currently return the top-left scalar in scalar formula contexts; full multi-cell spill-range materialization into `IndexedCellStore` requires runtime integration in the verification phase.


### GearFormats 2.0 + GearODF 2.1 (`SOURCE_ONLY` — 2026-12-13)
- **[UNVERIFIED]** `emf.rs`, `eot.rs`, `xps.rs`, `rich_export.rs`, and `save_odt_edits_transactional` / `save_odp_edits_transactional` were authored in `SOURCE_ONLY` mode and have not yet been compiled or tested.
- **[LIMITATION]** MicroType Express (`MTX`) compressed EOT fonts and advanced GDI+ EMF records route to `ibis-eot` / `ibis-emf` fallbacks until clean-room parity is verified.


### GearAI Native 2.1 + Shared Office Services (`SOURCE_ONLY` — 2026-12-13)
- **[UNVERIFIED]** Production wiring in `ai_panel.rs`, `native_ai_bridge.rs`, `native_services.rs`, and `editor.rs` was authored in `SOURCE_ONLY` mode and has not yet been compiled or tested.


### GearShell 2.0 + GearApp 2.0 (`SOURCE_ONLY` — 2026-12-13)
- **[UNVERIFIED]** `crates/gear-app/`, `crates/gear-shell/src/{workspace.rs, ui_shell.rs}`, and `crates/ibis-office-app/src/main.rs` bootstrap call site were authored in `SOURCE_ONLY` mode and have not yet been compiled or tested.
- **[PENDING GPUI HOST CUTOVER]** `crates/gear-app/src/main.rs` currently runs the headless native workspace/lifecycle/GearBoost host; live GPUI window rendering remains on `ibis-office-app` (`GearOffice.exe`) until verification and GPUI view cutover.


### Final Gap Closure Audit (`SOURCE_ONLY` — 2026-12-13)
- **[FIXED IN SOURCE / UNVERIFIED]** Fixed 17 P0 API/type mismatches in `crates/gear-presentation-formats/src/{package.rs, reader.rs, writer.rs}`.
- **[PLACEHOLDER]** `crates/gear-pdf-ui/src/viewer.rs::bookmarks()` currently returns `Vec::new()` until `/Outlines` tree decoding is implemented in `gear-pdf`.
- **[BLOCKER FOR ZERO-IBIS]** Live GPUI window/ribbon host (`ibis-office-app` / `ibis-office-shell`), Presentation GPU renderer, and PDF `hayro-interpret` GPU renderer remain required before zero-`ibis` release cutover.
