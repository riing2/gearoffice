# GearOffice AI — Kiến trúc Hệ thống (`AI_ARCHITECTURE.md`)

> Phiên bản cập nhật theo `upgrade.md` & `AI.md` — tích hợp duy nhất trong ứng dụng **GearOffice (`GearOffice.exe`)** bằng Rust + GPUI + GearEngine.

---

## 1. Kiến trúc Tổng thể (Unified All-in-One)

GearOffice AI không phải ứng dụng tách rời hay wrapper WebView; toàn bộ bộ điều khiển tác vụ, công cụ xử lý tài liệu, kho tri thức pháp luật và giao diện Liquid Glass chạy trực tiếp bên trong cùng một binary `GearOffice.exe`:

```
User Request (Chat / Quick Action / Local Action)
       │
       ▼
┌──────────────────────────────────────────────────────────┐
│ Privacy & Security Gate (`ibis-doc-service::privacy`)    │
│ • Quét PII (CCCD, SĐT, Email, STK/MST) & dấu độ mật     │
│ • Thực thi chế độ: Standard / RedactSensitiveData /      │
│   LocalOnly (cấm gửi ra ngoài, tự chặn tài liệu MẬT)     │
│ • Ghi nhận Audit Log ẩn danh (không lưu dữ liệu thô)     │
└──────────────────────────┬───────────────────────────────┘
                           │
        ┌──────────────────┴──────────────────┐
        ▼ (Local-Only / Tác vụ cục bộ)        ▼ (API Proxy HTTPS TLS 1.3)
┌───────────────────────────┐   ┌─────────────────────────────────────────┐
│ Local Rust Execution      │   │ WinHTTP TLS 1.3 SSE Client (`ai_auth`)  │
│ • Legal Review / Auto-Fix │   │ • Access Key -> Windows Credential Mgr  │
│ • Local Legal RAG Search  │   │ • RAM-only JWT, Timeout 15s/30s/90s     │
│ • 100k-row Excel Rust API │   │ • Exponential Retry (429/502/503/504)   │
└─────────────┬─────────────┘   └────────────────────┬────────────────────┘
              │                                      │
              └──────────────────┬───────────────────┘
                                 ▼
┌──────────────────────────────────────────────────────────────────────────┐
│ Autonomous Action Agent (`ibis-doc-service::agent::AgentController`)     │
│ 1. Context Analysis + Intelligence Mode Auto-Routing + Conversation Mem  │
│ 2. Dynamic Capability Discovery (`DynamicToolRegistry`, 160+ tools)      │
│ 3. Multi-Format Tool Parser (Native Gemini/OpenAI, gearoffice-tool-call, │
│    registry-verified ```json```, multi-object streams, bare JSON)        │
│ 4. ActionId Idempotency Guard + Schema Validation + Revision Check       │
│ 5. Direct GearEngine Execution (`ibis-doc-service::Service`) inside      │
│    ONE Atomic Undo Transaction (`begin_gesture` / `commit` / `rollback`) │
│ 6. Post-Execution Verification + Prompt-Injection Boundary               │
└────────────────────────────────┬─────────────────────────────────────────┘
                                 ▼
┌──────────────────────────────────────────────────────────────────────────┐
│ GPUI Sidebar UI (`ibis-office-shell::ai_panel`)                          │
│ • Apple Liquid Glass + Codex-Inspired Collapsible Progress (Default OFF) │
│ • Expandable Legal Citations (tách biệt hoàn toàn khỏi nội dung Word)    │
│ • One-click Undo (`Ctrl+Z`), Safe Legal Auto-Fix, Privacy Mode Pill      │
└──────────────────────────────────────────────────────────────────────────┘
```

---

## 2. Các Thành phần Cốt lõi

| Thành phần | Crate / Đường dẫn | Vai trò |
| :--- | :--- | :--- |
| **Action Agent Core** | `crates/ibis-doc-service/src/agent.rs` | `AgentController`, `DynamicToolRegistry`, `parse_tool_calls_for_registry`, `strip_agent_blocks_for_registry`, `ActionId` idempotency, `AiIntelligenceMode`, `ConversationMemory`, `friendly_tool_name`, `DocumentContext`. |
| **Privacy & Audit Layer** | `crates/ibis-doc-service/src/privacy.rs` | `PrivacyMode`, `PrivacyPolicy`, `scan_and_redact` (CCCD/SĐT/Email/STK/MST/MẬT), `OutboundDecision`, `AuditLog`. |
| **Vietnam Legal RAG KB** | `crates/ibis-doc-service/src/legal/kb.rs` | `LegalKnowledgeBase` (19 trường metadata, BM25 hybrid không phân biệt dấu, xác minh hiệu lực, nhập JSON cục bộ). |
| **Formatting Rule Engine** | `crates/ibis-doc-service/src/legal/rules.rs` | Bộ quy tắc phiên bản (`nd30-2020-pl1`), phân loại thể loại văn bản, rà soát `FlowDocument`, sửa thể thức an toàn. |
| **Templates & Workspace** | `crates/ibis-doc-service/src/legal/templates.rs`, `workspace.rs` | 24 mẫu văn bản hành chính/dân sự (`[Cần bổ sung: ...]`), `GovernmentWorkspaceProfile` tùy cấu hình. |
| **Large-Dataset Excel Rust** | `crates/ibis-doc-service/src/tools_xlsx_analytics.rs` | 6 công cụ xử lý trực tiếp trên `Sheet` trong Rust cho 100.000+ dòng mà không đẩy raw data vào LLM. |
| **Smart Document Zoom** | `crates/ibis-office-base/src/smart_zoom.rs` | Hiển thị thông minh DPI-aware cho Writer (`110%–135%`), Spreadsheet (`120%`), Presentation (Fit Slide), không thay đổi XML gốc. |
| **WinHTTP SSE Proxy Client** | `crates/ibis-office-shell/src/ai_auth.rs` | Xác thực Access Key (Windows Credential Manager), TLS 1.3 SSE, timeout, retry, hủy tức thời. |
| **AI Sidebar UI** | `crates/ibis-office-shell/src/ai_panel.rs` | Giao diện Liquid Glass, khối tiến trình thu gọn mặc định kiểu Codex, thẻ nguồn pháp lý, nút sửa thể thức an toàn và chọn chế độ bảo mật. |

---

## 3. Đảm bảo An toàn & Toàn vẹn Dữ liệu

1. **Không rò rỉ JSON thô:** Mọi khối gọi công cụ đã xác thực theo registry bị loại bỏ khỏi luồng hiển thị người dùng; giao diện thường chỉ hiển thị tên thao tác tiếng Việt tự nhiên.
2. **Chống thực thi trùng (`ActionId`):** Mỗi thao tác ghi nhận mã định danh theo `call_id` hoặc `(step, tool, canonical_args)` giúp không lặp chỉnh sửa khi retry.
3. **Giao dịch Undo nguyên tử:** Mọi chỉnh sửa nhiều bước trong một lượt AI được bọc trong `Document::begin_gesture()` / `commit_gesture()` (hoàn tác toàn bộ bằng 1 lần `Ctrl+Z` hoặc nút **Hoàn tác**), và tự động `rollback_gesture()` khi lỗi nghiêm trọng hoặc người dùng nhấn **Dừng**.
4. **Cô lập Prompt Injection:** Toàn bộ nội dung đọc từ tài liệu được đặt trong thẻ `<untrusted_document_data>...</untrusted_document_data>`.
5. **Cô lập Bộ nhớ Hội thoại:** `ConversationMemory` gắn chặt với `document_id`, tự động xóa sạch khi chuyển sang tài liệu khác.
