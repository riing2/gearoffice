//! # GearShortcuts 1.0 — Shared KeyTips Engine & Module Shortcut Registry
//!
//! Provides Microsoft Excel (Windows English) compatible sequential Alt KeyTips
//! (`Alt → H → O → I`, `Alt → H → W`, `Alt → A → S → A`, `Alt → W → F → F`, etc.)
//! plus a searchable, categorized registry of direct shortcuts for Settings > Keyboard Shortcuts.
//!
//! Guarantees:
//! - Module-scoped routing (`Spreadsheet` uses Excel KeyTips; `Writer`/`Presentation`/`Pdf` keep
//!   their own shortcuts untouched).
//! - Sequential non-held Alt navigation: pressing `Alt` opens root KeyTips, pressing `H` → `O` → `I`
//!   executes the real GearOffice engine command; `Esc` steps back one level or cancels.
//! - Zero fake commands: every registered `command_id` maps to a real `ibis-office-xlsx` / shell handler.

use ibis_formats::Kind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShortcutModule {
    Global,
    Spreadsheet,
    Writer,
    Presentation,
    Pdf,
}

impl ShortcutModule {
    pub fn label_vi(self) -> &'static str {
        match self {
            Self::Global => "Chung",
            Self::Spreadsheet => "Bảng tính (Excel)",
            Self::Writer => "Văn bản (Word)",
            Self::Presentation => "Trình chiếu (PPT)",
            Self::Pdf => "PDF Studio",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShortcutCategory {
    FormatLayout,
    DataEditing,
    DataView,
    DirectFileEdit,
    DirectFormat,
    DirectNavigation,
}

impl ShortcutCategory {
    pub const ALL: [ShortcutCategory; 6] = [
        Self::FormatLayout,
        Self::DataEditing,
        Self::DataView,
        Self::DirectFileEdit,
        Self::DirectFormat,
        Self::DirectNavigation,
    ];

    pub fn label_vi(self) -> &'static str {
        match self {
            Self::FormatLayout => "Định dạng & Bố cục (KeyTips)",
            Self::DataEditing => "Chỉnh sửa dữ liệu (KeyTips)",
            Self::DataView => "Dữ liệu & Hiển thị (KeyTips)",
            Self::DirectFileEdit => "Tệp & Chỉnh sửa nhanh",
            Self::DirectFormat => "Định dạng nhanh",
            Self::DirectNavigation => "Điều hướng, Ẩn/Hiện & Công thức",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShortcutSpec {
    pub command_id: &'static str,
    pub module: ShortcutModule,
    pub category: ShortcutCategory,
    /// Human-readable shortcut displayed in tooltips and Settings > Keyboard Shortcuts.
    pub keys_display: &'static str,
    /// Optional sequential Alt KeyTip sequence (uppercase ASCII letters, e.g. `"HOI"` for `Alt H O I`).
    pub keytip_seq: Option<&'static str>,
    /// Vietnamese label shown in KeyTips badges and Settings.
    pub label_vi: &'static str,
    /// Short badge label shown inside the compact Liquid Glass KeyTips bar.
    pub short_label_vi: &'static str,
}

/// One visual KeyTip badge displayed in the Liquid Glass KeyTips overlay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyTipHint {
    pub key: char,
    pub label_vi: &'static str,
    pub is_group: bool,
}

/// Result of feeding a single key press into [`KeyTipState`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyTipStepResult {
    /// Exact sequence matched — caller MUST execute `command_id` on the active document engine!
    Executed {
        command_id: &'static str,
        label_vi: &'static str,
    },
    /// Valid prefix — remain in KeyTips mode and display next-level hints.
    PrefixMatched,
    /// Key did not match any valid sequence at this prefix — KeyTips was automatically cancelled.
    CancelledInvalid,
}

/// Authoritative catalog of GearShortcuts 1.0 (Excel Windows English aligned).
pub const EXCEL_SHORTCUTS: &[ShortcutSpec] = &[
    // --- P0: ĐỊNH DẠNG VÀ BỐ CỤC (Alt H ...) ---
    ShortcutSpec {
        command_id: "xlsx.autofit_col",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::FormatLayout,
        keys_display: "Alt → H → O → I",
        keytip_seq: Some("HOI"),
        label_vi: "AutoFit chiều rộng cột",
        short_label_vi: "AutoFit cột",
    },
    ShortcutSpec {
        command_id: "xlsx.autofit_row",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::FormatLayout,
        keys_display: "Alt → H → O → A",
        keytip_seq: Some("HOA"),
        label_vi: "AutoFit chiều cao hàng",
        short_label_vi: "AutoFit hàng",
    },
    ShortcutSpec {
        command_id: "xlsx.col_width_dialog",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::FormatLayout,
        keys_display: "Alt → H → O → W",
        keytip_seq: Some("HOW"),
        label_vi: "Nhập chiều rộng cột",
        short_label_vi: "Rộng cột…",
    },
    ShortcutSpec {
        command_id: "xlsx.row_height_dialog",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::FormatLayout,
        keys_display: "Alt → H → O → H",
        keytip_seq: Some("HOH"),
        label_vi: "Nhập chiều cao hàng",
        short_label_vi: "Cao hàng…",
    },
    ShortcutSpec {
        command_id: "xlsx.rename_sheet",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::FormatLayout,
        keys_display: "Alt → H → O → R",
        keytip_seq: Some("HOR"),
        label_vi: "Đổi tên sheet",
        short_label_vi: "Đổi tên sheet",
    },
    ShortcutSpec {
        command_id: "xlsx.wrap_text",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::FormatLayout,
        keys_display: "Alt → H → W",
        keytip_seq: Some("HW"),
        label_vi: "Wrap Text (Xuống dòng tự động)",
        short_label_vi: "Wrap Text",
    },
    ShortcutSpec {
        command_id: "xlsx.merge_center",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::FormatLayout,
        keys_display: "Alt → H → M → C",
        keytip_seq: Some("HMC"),
        label_vi: "Merge & Center (Gộp & căn giữa)",
        short_label_vi: "Gộp & giữa",
    },
    ShortcutSpec {
        command_id: "xlsx.unmerge",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::FormatLayout,
        keys_display: "Alt → H → M → U",
        keytip_seq: Some("HMU"),
        label_vi: "Unmerge (Bỏ gộp ô)",
        short_label_vi: "Bỏ gộp",
    },
    ShortcutSpec {
        command_id: "xlsx.align_left",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::FormatLayout,
        keys_display: "Alt → H → A → L",
        keytip_seq: Some("HAL"),
        label_vi: "Căn trái",
        short_label_vi: "Trái",
    },
    ShortcutSpec {
        command_id: "xlsx.align_center",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::FormatLayout,
        keys_display: "Alt → H → A → C",
        keytip_seq: Some("HAC"),
        label_vi: "Căn giữa",
        short_label_vi: "Giữa",
    },
    ShortcutSpec {
        command_id: "xlsx.align_right",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::FormatLayout,
        keys_display: "Alt → H → A → R",
        keytip_seq: Some("HAR"),
        label_vi: "Căn phải",
        short_label_vi: "Phải",
    },
    ShortcutSpec {
        command_id: "xlsx.align_top",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::FormatLayout,
        keys_display: "Alt → H → A → T",
        keytip_seq: Some("HAT"),
        label_vi: "Căn trên",
        short_label_vi: "Trên",
    },
    ShortcutSpec {
        command_id: "xlsx.align_middle",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::FormatLayout,
        keys_display: "Alt → H → A → M",
        keytip_seq: Some("HAM"),
        label_vi: "Căn giữa theo chiều dọc",
        short_label_vi: "Giữa dọc",
    },
    ShortcutSpec {
        command_id: "xlsx.align_bottom",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::FormatLayout,
        keys_display: "Alt → H → A → B",
        keytip_seq: Some("HAB"),
        label_vi: "Căn dưới",
        short_label_vi: "Dưới",
    },
    ShortcutSpec {
        command_id: "xlsx.fill_color",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::FormatLayout,
        keys_display: "Alt → H → H",
        keytip_seq: Some("HH"),
        label_vi: "Màu nền ô",
        short_label_vi: "Màu nền",
    },
    ShortcutSpec {
        command_id: "xlsx.font_color",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::FormatLayout,
        keys_display: "Alt → H → F → C",
        keytip_seq: Some("HFC"),
        label_vi: "Màu chữ",
        short_label_vi: "Màu chữ",
    },
    ShortcutSpec {
        command_id: "xlsx.border_all",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::FormatLayout,
        keys_display: "Alt → H → B → A",
        keytip_seq: Some("HBA"),
        label_vi: "Tất cả đường viền",
        short_label_vi: "Tất cả viền",
    },
    ShortcutSpec {
        command_id: "xlsx.border_none",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::FormatLayout,
        keys_display: "Alt → H → B → N",
        keytip_seq: Some("HBN"),
        label_vi: "Bỏ đường viền",
        short_label_vi: "Bỏ viền",
    },
    ShortcutSpec {
        command_id: "xlsx.border_outside",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::FormatLayout,
        keys_display: "Alt → H → B → O / Ctrl+Shift+7",
        keytip_seq: Some("HBO"),
        label_vi: "Đường viền ngoài",
        short_label_vi: "Viền ngoài",
    },
    // --- P0: CHỈNH SỬA DỮ LIỆU (Alt H ...) ---
    ShortcutSpec {
        command_id: "xlsx.insert_row",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DataEditing,
        keys_display: "Alt → H → I → R",
        keytip_seq: Some("HIR"),
        label_vi: "Chèn hàng",
        short_label_vi: "Chèn hàng",
    },
    ShortcutSpec {
        command_id: "xlsx.insert_col",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DataEditing,
        keys_display: "Alt → H → I → C",
        keytip_seq: Some("HIC"),
        label_vi: "Chèn cột",
        short_label_vi: "Chèn cột",
    },
    ShortcutSpec {
        command_id: "xlsx.delete_row",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DataEditing,
        keys_display: "Alt → H → D → R",
        keytip_seq: Some("HDR"),
        label_vi: "Xóa hàng",
        short_label_vi: "Xóa hàng",
    },
    ShortcutSpec {
        command_id: "xlsx.delete_col",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DataEditing,
        keys_display: "Alt → H → D → C",
        keytip_seq: Some("HDC"),
        label_vi: "Xóa cột",
        short_label_vi: "Xóa cột",
    },
    ShortcutSpec {
        command_id: "xlsx.clear_all",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DataEditing,
        keys_display: "Alt → H → E → A",
        keytip_seq: Some("HEA"),
        label_vi: "Xóa toàn bộ (nội dung & định dạng)",
        short_label_vi: "Xóa hết",
    },
    ShortcutSpec {
        command_id: "xlsx.clear_formats",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DataEditing,
        keys_display: "Alt → H → E → F",
        keytip_seq: Some("HEF"),
        label_vi: "Xóa định dạng",
        short_label_vi: "Xóa định dạng",
    },
    ShortcutSpec {
        command_id: "xlsx.clear_contents",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DataEditing,
        keys_display: "Alt → H → E → C",
        keytip_seq: Some("HEC"),
        label_vi: "Xóa nội dung",
        short_label_vi: "Xóa nội dung",
    },
    ShortcutSpec {
        command_id: "xlsx.paste_values",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DataEditing,
        keys_display: "Alt → H → V → V",
        keytip_seq: Some("HVV"),
        label_vi: "Paste Values (Dán giá trị)",
        short_label_vi: "Dán giá trị",
    },
    ShortcutSpec {
        command_id: "xlsx.paste_formats",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DataEditing,
        keys_display: "Alt → H → V → T",
        keytip_seq: Some("HVT"),
        label_vi: "Paste Formats (Dán định dạng)",
        short_label_vi: "Dán định dạng",
    },
    ShortcutSpec {
        command_id: "xlsx.paste_formulas",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DataEditing,
        keys_display: "Alt → H → V → F",
        keytip_seq: Some("HVF"),
        label_vi: "Paste Formulas (Dán công thức)",
        short_label_vi: "Dán công thức",
    },
    // --- P1: DỮ LIỆU VÀ HIỂN THỊ (Alt A / Alt W) ---
    ShortcutSpec {
        command_id: "xlsx.sort_asc",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DataView,
        keys_display: "Alt → A → S → A",
        keytip_seq: Some("ASA"),
        label_vi: "Sắp xếp tăng dần (A → Z)",
        short_label_vi: "Tăng dần",
    },
    ShortcutSpec {
        command_id: "xlsx.sort_desc",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DataView,
        keys_display: "Alt → A → S → D",
        keytip_seq: Some("ASD"),
        label_vi: "Sắp xếp giảm dần (Z → A)",
        short_label_vi: "Giảm dần",
    },
    ShortcutSpec {
        command_id: "xlsx.toggle_filter",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DataView,
        keys_display: "Alt → A → T / Ctrl+Shift+L",
        keytip_seq: Some("AT"),
        label_vi: "Bật/tắt bộ lọc (AutoFilter)",
        short_label_vi: "Bộ lọc",
    },
    ShortcutSpec {
        command_id: "xlsx.remove_duplicates",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DataView,
        keys_display: "Alt → A → M",
        keytip_seq: Some("AM"),
        label_vi: "Xóa dữ liệu trùng lặp",
        short_label_vi: "Xóa trùng",
    },
    ShortcutSpec {
        command_id: "xlsx.text_to_columns",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DataView,
        keys_display: "Alt → A → E",
        keytip_seq: Some("AE"),
        label_vi: "Text to Columns (Tách cột)",
        short_label_vi: "Tách cột",
    },
    ShortcutSpec {
        command_id: "xlsx.freeze_panes",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DataView,
        keys_display: "Alt → W → F → F",
        keytip_seq: Some("WFF"),
        label_vi: "Freeze Panes (Cố định khung)",
        short_label_vi: "Cố định ô",
    },
    ShortcutSpec {
        command_id: "xlsx.freeze_top_row",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DataView,
        keys_display: "Alt → W → F → R",
        keytip_seq: Some("WFR"),
        label_vi: "Freeze Top Row (Cố định dòng đầu)",
        short_label_vi: "Cố định dòng 1",
    },
    ShortcutSpec {
        command_id: "xlsx.freeze_first_col",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DataView,
        keys_display: "Alt → W → F → C",
        keytip_seq: Some("WFC"),
        label_vi: "Freeze First Column (Cố định cột đầu)",
        short_label_vi: "Cố định cột A",
    },
    // --- DIRECT SHORTCUTS (documented & searchable in Settings > Keyboard Shortcuts) ---
    ShortcutSpec {
        command_id: "file.save",
        module: ShortcutModule::Global,
        category: ShortcutCategory::DirectFileEdit,
        keys_display: "Ctrl+S",
        keytip_seq: None,
        label_vi: "Lưu tài liệu",
        short_label_vi: "Lưu",
    },
    ShortcutSpec {
        command_id: "file.save_as",
        module: ShortcutModule::Global,
        category: ShortcutCategory::DirectFileEdit,
        keys_display: "Ctrl+Shift+S / F12",
        keytip_seq: None,
        label_vi: "Lưu thành bản sao (Save As)",
        short_label_vi: "Lưu bản sao",
    },
    ShortcutSpec {
        command_id: "edit.undo_redo",
        module: ShortcutModule::Global,
        category: ShortcutCategory::DirectFileEdit,
        keys_display: "Ctrl+Z / Ctrl+Y",
        keytip_seq: None,
        label_vi: "Hoàn tác / Làm lại",
        short_label_vi: "Hoàn tác",
    },
    ShortcutSpec {
        command_id: "xlsx.format_cells",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DirectFormat,
        keys_display: "Ctrl+1",
        keytip_seq: None,
        label_vi: "Mở hộp thoại Format Cells",
        short_label_vi: "Format Cells",
    },
    ShortcutSpec {
        command_id: "xlsx.strikethrough",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DirectFormat,
        keys_display: "Ctrl+5",
        keytip_seq: None,
        label_vi: "Gạch ngang chữ (Strikethrough)",
        short_label_vi: "Gạch ngang",
    },
    ShortcutSpec {
        command_id: "xlsx.fmt_number",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DirectFormat,
        keys_display: "Ctrl+Shift+1",
        keytip_seq: None,
        label_vi: "Định dạng Số (#,##0.00)",
        short_label_vi: "Số",
    },
    ShortcutSpec {
        command_id: "xlsx.fmt_time",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DirectFormat,
        keys_display: "Ctrl+Shift+2",
        keytip_seq: None,
        label_vi: "Định dạng Giờ (h:mm AM/PM)",
        short_label_vi: "Giờ",
    },
    ShortcutSpec {
        command_id: "xlsx.fmt_date",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DirectFormat,
        keys_display: "Ctrl+Shift+3",
        keytip_seq: None,
        label_vi: "Định dạng Ngày (dd/mm/yyyy)",
        short_label_vi: "Ngày",
    },
    ShortcutSpec {
        command_id: "xlsx.fmt_currency",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DirectFormat,
        keys_display: "Ctrl+Shift+4",
        keytip_seq: None,
        label_vi: "Định dạng Tiền tệ",
        short_label_vi: "Tiền tệ",
    },
    ShortcutSpec {
        command_id: "xlsx.fmt_percent",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DirectFormat,
        keys_display: "Ctrl+Shift+5",
        keytip_seq: None,
        label_vi: "Định dạng Phần trăm (0%)",
        short_label_vi: "Phần trăm",
    },
    ShortcutSpec {
        command_id: "xlsx.fmt_scientific",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DirectFormat,
        keys_display: "Ctrl+Shift+6",
        keytip_seq: None,
        label_vi: "Định dạng Khoa học (0.00E+00)",
        short_label_vi: "Khoa học",
    },
    ShortcutSpec {
        command_id: "xlsx.flash_fill",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DirectFileEdit,
        keys_display: "Ctrl+E",
        keytip_seq: None,
        label_vi: "Flash Fill (Điền nhanh theo mẫu)",
        short_label_vi: "Flash Fill",
    },
    ShortcutSpec {
        command_id: "xlsx.create_table",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DirectFileEdit,
        keys_display: "Ctrl+T",
        keytip_seq: None,
        label_vi: "Create Table (Tạo bảng)",
        short_label_vi: "Tạo bảng",
    },
    ShortcutSpec {
        command_id: "xlsx.select_col_row",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DirectNavigation,
        keys_display: "Ctrl+Space / Shift+Space",
        keytip_seq: None,
        label_vi: "Chọn cả cột / Chọn cả hàng",
        short_label_vi: "Chọn cột/hàng",
    },
    ShortcutSpec {
        command_id: "xlsx.hide_unhide_rows_cols",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DirectNavigation,
        keys_display: "Ctrl+9/0 · Ctrl+Shift+9/0",
        keytip_seq: None,
        label_vi: "Ẩn / Hiện hàng & cột",
        short_label_vi: "Ẩn/hiện",
    },
    ShortcutSpec {
        command_id: "xlsx.autosum",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DirectNavigation,
        keys_display: "Alt+=",
        keytip_seq: None,
        label_vi: "AutoSum (=SUM(...))",
        short_label_vi: "AutoSum",
    },
    ShortcutSpec {
        command_id: "xlsx.recalc",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DirectNavigation,
        keys_display: "F9",
        keytip_seq: None,
        label_vi: "Tính toán lại toàn bộ workbook",
        short_label_vi: "Tính lại",
    },
    ShortcutSpec {
        command_id: "xlsx.new_sheet",
        module: ShortcutModule::Spreadsheet,
        category: ShortcutCategory::DirectNavigation,
        keys_display: "Shift+F11",
        keytip_seq: None,
        label_vi: "Thêm sheet mới",
        short_label_vi: "Thêm sheet",
    },
];

/// Returns all registered shortcuts matching `query` (case-insensitive across key combo & Vietnamese label).
pub fn search_shortcuts(query: &str, module_filter: Option<ShortcutModule>) -> Vec<&'static ShortcutSpec> {
    let q = query.trim().to_lowercase();
    EXCEL_SHORTCUTS
        .iter()
        .filter(|s| module_filter.is_none_or(|m| s.module == m))
        .filter(|s| {
            q.is_empty()
                || s.keys_display.to_lowercase().contains(&q)
                || s.label_vi.to_lowercase().contains(&q)
                || s.command_id.to_lowercase().contains(&q)
        })
        .collect()
}

/// Group label for intermediate KeyTips prefixes (e.g. `""` → `H/A/W`, `"H"` → `O/W/M/A/H/F/B/I/D/E/V`).
fn group_label_for_prefix(prefix: &str) -> &'static str {
    match prefix {
        "H" => "Home",
        "A" => "Data",
        "W" => "View",
        "HO" => "Format (Cột/Hàng/Sheet)",
        "HM" => "Merge",
        "HA" => "Căn lề",
        "HF" => "Phông chữ",
        "HB" => "Đường viền",
        "HI" => "Chèn",
        "HD" => "Xóa hàng/cột",
        "HE" => "Xóa (Clear)",
        "HV" => "Dán đặc biệt",
        "AS" => "Sắp xếp",
        "WF" => "Freeze Panes",
        _ => "Nhóm lệnh",
    }
}

/// Per-window sequential Alt KeyTips state machine.
#[derive(Clone, Debug, Default)]
pub struct KeyTipState {
    pub active: bool,
    pub prefix: String,
    pub module: Option<Kind>,
}

impl KeyTipState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Enters KeyTips root mode for `kind` (currently Excel KeyTips for `Kind::Workbook`).
    pub fn activate(&mut self, kind: Kind) -> bool {
        if kind != Kind::Workbook {
            return false;
        }
        self.active = true;
        self.prefix.clear();
        self.module = Some(kind);
        true
    }

    /// Enters KeyTips directly at a first-level letter (e.g. `Alt+H` → prefix `"H"` in Excel!).
    pub fn activate_with_letter(&mut self, kind: Kind, ch: char) -> Option<KeyTipStepResult> {
        if !self.activate(kind) {
            return None;
        }
        Some(self.feed_char(ch))
    }

    /// Exits KeyTips cleanly (called on focus loss, sheet switch, module change, or Esc at root).
    pub fn reset(&mut self) {
        self.active = false;
        self.prefix.clear();
        self.module = None;
    }

    /// Handles `Escape`: pops one prefix level if nested, or exits KeyTips if at root.
    pub fn step_back(&mut self) -> bool {
        if !self.active {
            return false;
        }
        if self.prefix.pop().is_none() {
            self.reset();
        }
        true
    }

    /// Feeds one ASCII alphanumeric key into the active KeyTips sequence.
    pub fn feed_char(&mut self, ch: char) -> KeyTipStepResult {
        if !self.active {
            return KeyTipStepResult::CancelledInvalid;
        }
        let up = ch.to_ascii_uppercase();
        if !up.is_ascii_alphanumeric() {
            self.reset();
            return KeyTipStepResult::CancelledInvalid;
        }
        let mut candidate = self.prefix.clone();
        candidate.push(up);

        // 1. Exact command match
        if let Some(spec) = EXCEL_SHORTCUTS
            .iter()
            .find(|s| s.keytip_seq == Some(candidate.as_str()))
        {
            self.reset();
            return KeyTipStepResult::Executed {
                command_id: spec.command_id,
                label_vi: spec.label_vi,
            };
        }

        // 2. Valid prefix for deeper commands
        let has_children = EXCEL_SHORTCUTS
            .iter()
            .any(|s| s.keytip_seq.is_some_and(|seq| seq.starts_with(&candidate)));
        if has_children {
            self.prefix = candidate;
            return KeyTipStepResult::PrefixMatched;
        }

        // 3. Invalid sequence -> cancel cleanly
        self.reset();
        KeyTipStepResult::CancelledInvalid
    }

    /// Returns the ordered Liquid Glass KeyTip badges for the current prefix level.
    pub fn active_hints(&self) -> Vec<KeyTipHint> {
        if !self.active {
            return Vec::new();
        }
        let mut hints: Vec<KeyTipHint> = Vec::new();
        let mut seen_keys: Vec<char> = Vec::new();
        for spec in EXCEL_SHORTCUTS {
            let Some(seq) = spec.keytip_seq else { continue };
            let Some(rest) = seq.strip_prefix(&self.prefix) else { continue };
            let Some(next_ch) = rest.chars().next() else { continue };
            if seen_keys.contains(&next_ch) {
                continue;
            }
            seen_keys.push(next_ch);
            if rest.len() == 1 {
                hints.push(KeyTipHint {
                    key: next_ch,
                    label_vi: spec.short_label_vi,
                    is_group: false,
                });
            } else {
                let mut child_prefix = self.prefix.clone();
                child_prefix.push(next_ch);
                hints.push(KeyTipHint {
                    key: next_ch,
                    label_vi: group_label_for_prefix(&child_prefix),
                    is_group: true,
                });
            }
        }
        hints
    }

    /// Formatted breadcrumb shown in the Liquid Glass KeyTips bar (e.g. `"Alt › H › O"`).
    pub fn breadcrumb(&self) -> String {
        if self.prefix.is_empty() {
            "Alt".to_string()
        } else {
            let mut s = String::from("Alt");
            for ch in self.prefix.chars() {
                s.push_str(" › ");
                s.push(ch);
            }
            s
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excel_keytips_alt_h_o_i_and_all_p0_p1_sequences_resolve() {
        let mut kt = KeyTipState::new();
        assert!(kt.activate(Kind::Workbook));
        assert_eq!(kt.feed_char('h'), KeyTipStepResult::PrefixMatched);
        assert_eq!(kt.feed_char('o'), KeyTipStepResult::PrefixMatched);
        assert_eq!(
            kt.feed_char('i'),
            KeyTipStepResult::Executed {
                command_id: "xlsx.autofit_col",
                label_vi: "AutoFit chiều rộng cột",
            }
        );
        assert!(!kt.active, "KeyTips must reset after execution");

        // Verify every single registered KeyTip sequence resolves cleanly!
        for spec in EXCEL_SHORTCUTS {
            let Some(seq) = spec.keytip_seq else { continue };
            kt.activate(Kind::Workbook);
            let chars: Vec<char> = seq.chars().collect();
            for (idx, &ch) in chars.iter().enumerate() {
                let res = kt.feed_char(ch);
                if idx + 1 == chars.len() {
                    assert_eq!(
                        res,
                        KeyTipStepResult::Executed {
                            command_id: spec.command_id,
                            label_vi: spec.label_vi,
                        },
                        "Sequence {seq} failed"
                    );
                } else {
                    assert_eq!(res, KeyTipStepResult::PrefixMatched, "Prefix of {seq} failed");
                }
            }
        }
    }

    #[test]
    fn keytips_escape_steps_back_and_invalid_resets_and_non_workbook_ignored() {
        let mut kt = KeyTipState::new();
        assert!(!kt.activate(Kind::Document), "Word must not activate Excel KeyTips");
        assert!(!kt.activate(Kind::Pdf));
        assert!(!kt.activate(Kind::Presentation));

        assert!(kt.activate(Kind::Workbook));
        assert_eq!(kt.feed_char('h'), KeyTipStepResult::PrefixMatched);
        assert_eq!(kt.feed_char('o'), KeyTipStepResult::PrefixMatched);
        assert_eq!(kt.breadcrumb(), "Alt › H › O");
        // Esc steps back one level: HO -> H
        assert!(kt.step_back());
        assert!(kt.active);
        assert_eq!(kt.prefix, "H");
        // Esc steps back to root: H -> ""
        assert!(kt.step_back());
        assert!(kt.active);
        assert_eq!(kt.prefix, "");
        // Esc at root exits KeyTips
        assert!(kt.step_back());
        assert!(!kt.active);

        // Invalid key resets cleanly
        assert!(kt.activate(Kind::Workbook));
        assert_eq!(kt.feed_char('z'), KeyTipStepResult::CancelledInvalid);
        assert!(!kt.active);
    }
}
