// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Structured Vietnamese Administrative & Personal Document Template Library (`upgrade.md` §17–§18).
//!
//! Includes 24 verified template structures across:
//! - 15 Administrative / Public-Service document types (Nghị định 30/2020/NĐ-CP)
//! - 9 Personal / Civil / Petition / Form / Contract document types
//!
//! Safety guarantees:
//! - NEVER fabricates document numbers, issue dates, personal CCCD, official seals, or signer names.
//! - Marks every missing slot explicitly as `[Cần bổ sung: ...]`.
//! - Automatically populates configured fields from [`GovernmentWorkspaceProfile`] when available.

use serde_json::{Value, json};

use crate::legal::workspace::GovernmentWorkspaceProfile;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TemplateGroup {
    HanhChinhCongVu,
    DonTuBieuMauCaNhan,
}

impl TemplateGroup {
    pub fn as_code(self) -> &'static str {
        match self {
            Self::HanhChinhCongVu => "hanh_chinh_cong_vu",
            Self::DonTuBieuMauCaNhan => "don_tu_ca_nhan",
        }
    }

    pub fn label_vi(self) -> &'static str {
        match self {
            Self::HanhChinhCongVu => "Hành chính – Công vụ",
            Self::DonTuBieuMauCaNhan => "Đơn từ, Biểu mẫu & Dân sự",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DocumentTemplateMeta {
    pub id: &'static str,
    pub title: &'static str,
    pub group: TemplateGroup,
    pub short_desc: &'static str,
    pub reference_standard: &'static str,
}

/// Complete catalog of 24 Vietnamese administrative & personal document templates (`upgrade.md` §17–§18).
pub const ALL_TEMPLATES: &[DocumentTemplateMeta] = &[
    // --- Group A: 15 Hành chính – Công vụ ---
    DocumentTemplateMeta { id: "cong_van", title: "Công văn", group: TemplateGroup::HanhChinhCongVu, short_desc: "Văn bản trao đổi, đề nghị, hướng dẫn, trả lời giữa các cơ quan, tổ chức.", reference_standard: "Nghị định 30/2020/NĐ-CP (Phụ lục I)" },
    DocumentTemplateMeta { id: "quyet_dinh", title: "Quyết định (cá biệt)", group: TemplateGroup::HanhChinhCongVu, short_desc: "Quyết định ban hành quy định, thành lập tổ chức, phê duyệt hoặc nhân sự.", reference_standard: "Nghị định 30/2020/NĐ-CP (Phụ lục I)" },
    DocumentTemplateMeta { id: "bao_cao", title: "Báo cáo", group: TemplateGroup::HanhChinhCongVu, short_desc: "Báo cáo định kỳ, đột xuất, tổng kết tình hình thực hiện nhiệm vụ.", reference_standard: "Nghị định 30/2020/NĐ-CP (Phụ lục I)" },
    DocumentTemplateMeta { id: "ke_hoach", title: "Kế hoạch", group: TemplateGroup::HanhChinhCongVu, short_desc: "Kế hoạch triển khai công tác, nhiệm vụ theo giai đoạn hoặc chuyên đề.", reference_standard: "Nghị định 30/2020/NĐ-CP (Phụ lục I)" },
    DocumentTemplateMeta { id: "thong_bao", title: "Thông báo", group: TemplateGroup::HanhChinhCongVu, short_desc: "Thông báo kết luận cuộc họp, lịch công tác hoặc chủ trương triển khai.", reference_standard: "Nghị định 30/2020/NĐ-CP (Phụ lục I)" },
    DocumentTemplateMeta { id: "to_trinh", title: "Tờ trình", group: TemplateGroup::HanhChinhCongVu, short_desc: "Trình cấp có thẩm quyền xem xét, phê duyệt chủ trương, dự toán hoặc phương án.", reference_standard: "Nghị định 30/2020/NĐ-CP (Phụ lục I)" },
    DocumentTemplateMeta { id: "giay_moi", title: "Giấy mời", group: TemplateGroup::HanhChinhCongVu, short_desc: "Mời họp, hội nghị, làm việc chính thức.", reference_standard: "Nghị định 30/2020/NĐ-CP (Phụ lục I)" },
    DocumentTemplateMeta { id: "giay_gioi_thieu", title: "Giấy giới thiệu", group: TemplateGroup::HanhChinhCongVu, short_desc: "Giới thiệu cán bộ, công chức, nhân sự liên hệ công tác.", reference_standard: "Nghị định 30/2020/NĐ-CP (Phụ lục I)" },
    DocumentTemplateMeta { id: "bien_ban", title: "Biên bản", group: TemplateGroup::HanhChinhCongVu, short_desc: "Biên bản họp, làm việc, kiểm tra, bàn giao.", reference_standard: "Nghị định 30/2020/NĐ-CP (Phụ lục I)" },
    DocumentTemplateMeta { id: "chuong_trinh", title: "Chương trình", group: TemplateGroup::HanhChinhCongVu, short_desc: "Chương trình công tác, chương trình hành động hoặc chương trình hội nghị.", reference_standard: "Nghị định 30/2020/NĐ-CP (Phụ lục I)" },
    DocumentTemplateMeta { id: "phuong_an", title: "Phương án", group: TemplateGroup::HanhChinhCongVu, short_desc: "Phương án tổ chức thực hiện, xử lý tình huống hoặc sắp xếp công việc.", reference_standard: "Nghị định 30/2020/NĐ-CP (Phụ lục I)" },
    DocumentTemplateMeta { id: "huong_dan", title: "Hướng dẫn", group: TemplateGroup::HanhChinhCongVu, short_desc: "Hướng dẫn chuyên môn, nghiệp vụ triển khai thực hiện văn bản.", reference_standard: "Nghị định 30/2020/NĐ-CP (Phụ lục I)" },
    DocumentTemplateMeta { id: "cong_dien", title: "Công điện", group: TemplateGroup::HanhChinhCongVu, short_desc: "Chỉ đạo khẩn cấp về nhiệm vụ trọng tâm hoặc phòng chống thiên tai/sự cố.", reference_standard: "Nghị định 30/2020/NĐ-CP (Phụ lục I)" },
    DocumentTemplateMeta { id: "phieu_chuyen", title: "Phiếu chuyển", group: TemplateGroup::HanhChinhCongVu, short_desc: "Phiếu chuyển đơn thư, hồ sơ đến cơ quan có thẩm quyền giải quyết.", reference_standard: "Nghị định 30/2020/NĐ-CP (Phụ lục I)" },
    DocumentTemplateMeta { id: "giay_uy_quyen", title: "Giấy ủy quyền", group: TemplateGroup::HanhChinhCongVu, short_desc: "Ủy quyền thực hiện công việc cụ thể nhân danh cơ quan hoặc cá nhân.", reference_standard: "Bộ luật Dân sự 91/2015/QH13 & Nghị định 30/2020/NĐ-CP" },

    // --- Group B: 9 Đơn từ & Biểu mẫu cá nhân / dân sự ---
    DocumentTemplateMeta { id: "don_de_nghi", title: "Đơn đề nghị", group: TemplateGroup::DonTuBieuMauCaNhan, short_desc: "Đơn đề nghị cơ quan, tổ chức xem xét giải quyết yêu cầu hợp pháp.", reference_standard: "Biểu mẫu hành chính phổ thông" },
    DocumentTemplateMeta { id: "don_xin_xac_nhan", title: "Đơn xin xác nhận", group: TemplateGroup::DonTuBieuMauCaNhan, short_desc: "Đơn đề nghị xác nhận thông tin cư trú, công tác, hoàn cảnh hoặc sự việc.", reference_standard: "Biểu mẫu hành chính phổ thông" },
    DocumentTemplateMeta { id: "don_xin_nghi_phep", title: "Đơn xin nghỉ phép", group: TemplateGroup::DonTuBieuMauCaNhan, short_desc: "Đơn xin nghỉ phép năm hoặc nghỉ việc riêng theo Bộ luật Lao động.", reference_standard: "Bộ luật Lao động 45/2019/QH14 (Điều 113)" },
    DocumentTemplateMeta { id: "don_xin_viec", title: "Đơn xin việc", group: TemplateGroup::DonTuBieuMauCaNhan, short_desc: "Đơn ứng tuyển vị trí việc làm chuyên nghiệp, trung thực.", reference_standard: "Mẫu hồ sơ ứng tuyển" },
    DocumentTemplateMeta { id: "don_kien_nghi", title: "Đơn kiến nghị, phản ánh", group: TemplateGroup::DonTuBieuMauCaNhan, short_desc: "Kiến nghị, phản ánh với cơ quan nhà nước về bất cập hoặc đề xuất chính sách.", reference_standard: "Luật Tiếp công dân 42/2013/QH13" },
    DocumentTemplateMeta { id: "don_khieu_nai", title: "Đơn khiếu nại", group: TemplateGroup::DonTuBieuMauCaNhan, short_desc: "Đơn khiếu nại quyết định hành chính, hành vi hành chính theo Điều 8 Luật Khiếu nại.", reference_standard: "Luật Khiếu nại 02/2011/QH13 (Điều 8, Điều 9)" },
    DocumentTemplateMeta { id: "don_to_cao", title: "Đơn tố cáo", group: TemplateGroup::DonTuBieuMauCaNhan, short_desc: "Đơn tố cáo hành vi vi phạm pháp luật theo Điều 22–23 Luật Tố cáo.", reference_standard: "Luật Tố cáo 25/2018/QH14 (Điều 22, Điều 23)" },
    DocumentTemplateMeta { id: "bieu_mau_hanh_chinh", title: "Biểu mẫu hành chính (Tờ khai)", group: TemplateGroup::DonTuBieuMauCaNhan, short_desc: "Khung biểu mẫu kê khai thông tin hồ sơ hành chính có hướng dẫn điền.", reference_standard: "Nghị định 61/2018/NĐ-CP" },
    DocumentTemplateMeta { id: "hop_dong", title: "Hợp đồng dân sự / dịch vụ", group: TemplateGroup::DonTuBieuMauCaNhan, short_desc: "Khung hợp đồng cơ bản gồm chủ thể, đối tượng, giá trị, quyền nghĩa vụ và tranh chấp.", reference_standard: "Bộ luật Dân sự 91/2015/QH13 (Điều 117, Điều 398)" },
];

pub fn list_templates(group_filter: Option<&str>) -> Vec<Value> {
    ALL_TEMPLATES
        .iter()
        .filter(|t| {
            group_filter
                .filter(|g| !g.trim().is_empty() && *g != "all")
                .is_none_or(|g| t.group.as_code() == g.trim())
        })
        .map(|t| {
            json!({
                "id": t.id,
                "title": t.title,
                "group": t.group.as_code(),
                "group_label": t.group.label_vi(),
                "description": t.short_desc,
                "reference_standard": t.reference_standard,
            })
        })
        .collect()
}

/// Generated structured template output ready for user review or insertion into Writer.
#[derive(Clone, Debug)]
pub struct GeneratedTemplate {
    pub id: String,
    pub title: String,
    pub group: TemplateGroup,
    pub reference_standard: String,
    pub content: String,
    pub missing_fields: Vec<String>,
    pub formatting_spec: Value,
}

impl GeneratedTemplate {
    pub fn to_json(&self) -> Value {
        json!({
            "template_id": self.id,
            "template_title": self.title,
            "group": self.group.as_code(),
            "reference_standard": self.reference_standard,
            "content": self.content,
            "missing_fields": self.missing_fields,
            "formatting_spec": self.formatting_spec,
        })
    }
}

fn slot_or(val: Option<&str>, fallback_label: &str, missing: &mut Vec<String>) -> String {
    if let Some(s) = val.map(str::trim).filter(|s| !s.is_empty()) {
        s.to_string()
    } else {
        let marker = format!("[Cần bổ sung: {fallback_label}]");
        if !missing.contains(&marker) {
            missing.push(marker.clone());
        }
        marker
    }
}

/// Generates a clean, zero-fabrication Vietnamese template populated from explicit user parameters
/// and [`GovernmentWorkspaceProfile`].
pub fn generate_template(
    template_id: &str,
    profile: &GovernmentWorkspaceProfile,
    subject: Option<&str>,
    recipient: Option<&str>,
    body_summary: Option<&str>,
) -> Result<GeneratedTemplate, String> {
    let meta = ALL_TEMPLATES
        .iter()
        .find(|t| t.id == template_id.trim())
        .ok_or_else(|| format!("Không tìm thấy mẫu văn bản `{template_id}`. Hãy gọi `legal_list_templates` để xem danh sách 24 mẫu hỗ trợ."))?;

    let mut missing = Vec::new();
    let parent = if !profile.parent_agency.is_empty() {
        profile.parent_agency.to_uppercase()
    } else {
        slot_or(None, "Tên cơ quan chủ quản trực tiếp", &mut missing)
    };
    let agency = if !profile.agency_name.is_empty() {
        profile.agency_name.to_uppercase()
    } else {
        slot_or(None, "Tên cơ quan, tổ chức ban hành", &mut missing)
    };
    let locality = if !profile.locality.is_empty() {
        profile.locality.clone()
    } else {
        slot_or(None, "Địa danh", &mut missing)
    };
    let signer_title = if !profile.default_signer_title.is_empty() {
        profile.default_signer_title.to_uppercase()
    } else {
        slot_or(None, "Chức vụ người ký", &mut missing)
    };
    let doc_number = slot_or(None, "Số, ký hiệu văn bản", &mut missing);
    let doc_date = slot_or(None, "ngày ... tháng ... năm ...", &mut missing);
    let signer_name = slot_or(None, "Họ và tên người ký", &mut missing);
    let subj = slot_or(subject, "Trích yếu nội dung", &mut missing);
    let recip = slot_or(recipient, "Kính gửi / Cơ quan, cá nhân nhận", &mut missing);
    let body = slot_or(body_summary, "Nội dung chi tiết văn bản", &mut missing);

    let formatting_spec = json!({
        "paper": "A4 (210 x 297 mm)",
        "margins_mm": { "top": 20, "bottom": 20, "left": 30, "right": 20 },
        "font_family": "Times New Roman (Unicode TCVN 6909:2001)",
        "body_size_pt": "13–14 pt",
        "reference": meta.reference_standard,
    });

    let admin_header = format!(
        "{parent}\n{agency}\nSố: {doc_number}\n\nCỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM\nĐộc lập - Tự do - Hạnh phúc\n\n{locality}, {doc_date}\n"
    );
    let admin_footer = format!(
        "\nNơi nhận:\n- Như trên;\n- [Cần bổ sung: Nơi nhận khác];\n- Lưu: VT, [Cần bổ sung: Đơn vị soạn thảo].\n\n{signer_title}\n(Ký, ghi rõ họ tên và đóng dấu)\n\n{signer_name}"
    );

    let content = match meta.id {
        "cong_van" => format!(
            "{admin_header}V/v {subj}\n\nKính gửi: {recip}\n\n1. Bối cảnh / Căn cứ đề nghị:\n[Cần bổ sung: Căn cứ pháp lý đã xác minh hoặc công văn liên quan]\n\n2. Nội dung trao đổi / đề nghị:\n{body}\n\nĐề nghị {recip} quan tâm xem xét, phối hợp thực hiện.{admin_footer}"
        ),
        "quyet_dinh" => format!(
            "{admin_header}\nQUYẾT ĐỊNH\nVề việc {subj}\n\n{signer_title}\n\nCăn cứ [Cần bổ sung: Chức năng, nhiệm vụ, quyền hạn của cơ quan];\nCăn cứ [Cần bổ sung: Văn bản quy phạm pháp luật còn hiệu lực];\nTheo đề nghị của [Cần bổ sung: Đơn vị trình];\n\nQUYẾT ĐỊNH:\n\nĐiều 1. {body}\n\nĐiều 2. Quyết định này có hiệu lực thi hành kể từ ngày [Cần bổ sung: Ngày có hiệu lực].\n\nĐiều 3. [Cần bổ sung: Các cơ quan, đơn vị, cá nhân liên quan] chịu trách nhiệm thi hành Quyết định này.{admin_footer}"
        ),
        "bao_cao" => format!(
            "{admin_header}\nBÁO CÁO\n{subj}\n\nKính gửi: {recip}\n\nI. ĐẶC ĐIỂM TÌNH HÌNH\n[Cần bổ sung: Bối cảnh triển khai]\n\nII. KẾT QUẢ THỰC HIỆN\n{body}\n\nIII. TỒN TẠI, HẠN CHẾ VÀ NGUYÊN NHÂN\n[Cần bổ sung: Khó khăn, vướng mắc cụ thể]\n\nIV. PHƯƠNG HƯỚNG, NHIỆM VỤ VÀ KIẾN NGHỊ\n[Cần bổ sung: Nhiệm vụ trọng tâm và kiến nghị cụ thể]\n\nTrên đây là Báo cáo của {agency}, kính trình {recip} xem xét, chỉ đạo.{admin_footer}"
        ),
        "ke_hoach" => format!(
            "{admin_header}\nKẾ HOẠCH\n{subj}\n\nI. MỤC ĐÍCH, YÊU CẦU\n1. Mục đích: [Cần bổ sung: Mục đích cụ thể]\n2. Yêu cầu: [Cần bổ sung: Yêu cầu triển khai]\n\nII. NỘI DUNG VÀ TIẾN ĐỘ THỰC HIỆN\n{body}\n\nIII. KINH PHÍ THỰC HIỆN\n[Cần bổ sung: Nguồn kinh phí dự kiến]\n\nIV. TỔ CHỨC THỰC HIỆN\n[Cần bổ sung: Phân công trách nhiệm đơn vị chủ trì, phối hợp]{admin_footer}"
        ),
        "thong_bao" => format!(
            "{admin_header}\nTHÔNG BÁO\n{subj}\n\n{body}\n\n{agency} thông báo để các cơ quan, đơn vị và cá nhân có liên quan biết, phối hợp thực hiện.{admin_footer}"
        ),
        "to_trinh" => format!(
            "{admin_header}\nTỜ TRÌNH\nVề việc {subj}\n\nKính gửi: {recip}\n\nI. SỰ CẦN THIẾT VÀ CĂN CỨ TRÌNH\n[Cần bổ sung: Căn cứ pháp lý và thực tiễn]\n\nII. NỘI DUNG CHÍNH ĐỀ NGHỊ PHÊ DUYỆT\n{body}\n\nIII. ĐỀ XUẤT, KIẾN NGHỊ\nKính đề nghị {recip} xem xét, quyết định phê duyệt [Cần bổ sung: Nội dung đề nghị phê duyệt].\n\nHồ sơ gửi kèm theo Tờ trình gồm:\n- [Cần bổ sung: Danh mục tài liệu kèm theo].{admin_footer}"
        ),
        "giay_moi" => format!(
            "{admin_header}\nGIẤY MỜI\n{subj}\n\nKính gửi: {recip}\n\n{agency} trân trọng kính mời Quý đại biểu tham dự [Cần bổ sung: Tên cuộc họp / hội nghị]:\n1. Nội dung: {body}\n2. Thành phần: [Cần bổ sung: Thành phần tham dự]\n3. Thời gian: [Cần bổ sung: Giờ, ngày, tháng, năm]\n4. Địa điểm: [Cần bổ sung: Địa chỉ phòng họp / địa điểm]\n\nĐề nghị Quý đại biểu sắp xếp thời gian tham dự đúng giờ.{admin_footer}"
        ),
        "giay_gioi_thieu" => format!(
            "{admin_header}\nGIẤY GIỚI THIỆU\n\n{agency} trân trọng giới thiệu:\nÔng/Bà: [Cần bổ sung: Họ và tên người được giới thiệu]\nChức vụ: [Cần bổ sung: Chức vụ]\nĐược cử đến: {recip}\nVề việc: {body}\n\nĐề nghị Quý cơ quan tạo điều kiện để Ông/Bà hoàn thành nhiệm vụ.\nGiấy này có giá trị đến hết ngày [Cần bổ sung: Ngày hết hạn].{admin_footer}"
        ),
        "bien_ban" => format!(
            "{admin_header}\nBIÊN BẢN\n{subj}\n\nHôm nay, vào lúc [Cần bổ sung: Giờ] ngày {doc_date}, tại [Cần bổ sung: Địa điểm], chúng tôi gồm:\n1. Thành phần tham dự:\n- Chủ trì: [Cần bổ sung: Họ tên, chức vụ]\n- Thư ký: [Cần bổ sung: Họ tên, chức vụ]\n- Các thành viên tham dự: [Cần bổ sung: Danh sách]\n\n2. Nội dung làm việc:\n{body}\n\n3. Kết luận / Thống nhất:\n[Cần bổ sung: Các nội dung thống nhất]\n\nBiên bản kết thúc vào lúc [Cần bổ sung: Giờ] cùng ngày, đã được thông qua trước các thành viên và cùng ký xác nhận.\n\nTHƯ KÝ\n(Ký, ghi rõ họ tên)\n\nCHỦ TRÌ\n(Ký, ghi rõ họ tên)"
        ),
        "chuong_trinh" | "phuong_an" | "huong_dan" | "cong_dien" | "phieu_chuyen" | "giay_uy_quyen" => {
            let heading = meta.title.to_uppercase();
            format!(
                "{admin_header}\n{heading}\n{subj}\n\nKính gửi: {recip}\n\nI. CĂN CỨ VÀ MỤC TIÊU\n[Cần bổ sung: Căn cứ pháp lý đã xác minh]\n\nII. NỘI DUNG CHI TIẾT\n{body}\n\nIII. TỔ CHỨC THỰC HIỆN\n[Cần bổ sung: Thời hạn và trách nhiệm thực hiện]{admin_footer}"
            )
        }
        // --- Personal / Civil / Petition Templates (do NOT force state-agency issuing headers!) ---
        "don_khieu_nai" => format!(
            "CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM\nĐộc lập - Tự do - Hạnh phúc\n\n{locality}, {doc_date}\n\nĐƠN KHIẾU NẠI\n(Về việc: {subj})\n\nKính gửi: {recip}\n\nTên tôi là: [Cần bổ sung: Họ và tên người khiếu nại]\nSố CCCD/CMND: [Cần bổ sung: Số CCCD, ngày cấp, nơi cấp]\nĐịa chỉ liên hệ: [Cần bổ sung: Địa chỉ rõ ràng]\nSố điện thoại: [Cần bổ sung: Số điện thoại]\n\nCơ quan, tổ chức, cá nhân bị khiếu nại: [Cần bổ sung: Tên, địa chỉ bên bị khiếu nại]\n\nNội dung, lý do khiếu nại:\n{body}\n\nTài liệu, chứng cứ gửi kèm (bản sao):\n- [Cần bổ sung: Danh mục quyết định/hồ sơ liên quan]\n\nYêu cầu giải quyết:\n[Cần bổ sung: Đề nghị cụ thể theo quy định của Luật Khiếu nại số 02/2011/QH13]\n\nTôi xin cam đoan các nội dung trình bày trên là đúng sự thật và chịu trách nhiệm trước pháp luật.\n\nNGƯỜI KHIẾU NẠI\n(Ký và ghi rõ họ tên)\n[Cần bổ sung: Họ và tên]"
        ),
        "don_to_cao" => format!(
            "CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM\nĐộc lập - Tự do - Hạnh phúc\n\n{locality}, {doc_date}\n\nĐƠN TỐ CÁO\n(Về việc: {subj})\n\nKính gửi: {recip}\n\nNgười tố cáo: [Cần bổ sung: Họ và tên người tố cáo]\nSố CCCD/CMND: [Cần bổ sung: Số CCCD, ngày cấp, nơi cấp]\nĐịa chỉ cư trú và cách thức liên hệ: [Cần bổ sung: Địa chỉ, điện thoại]\n\nNgười bị tố cáo: [Cần bổ sung: Họ tên, chức vụ, đơn vị công tác nếu biết]\n\nNội dung hành vi vi phạm pháp luật bị tố cáo:\n{body}\n\nThông tin, tài liệu, bằng chứng kèm theo:\n- [Cần bổ sung: Danh mục tài liệu, chứng cứ cụ thể]\n\nĐề nghị cơ quan có thẩm quyền xem xét, giải quyết theo quy định của Luật Tố cáo số 25/2018/QH14 và giữ bí mật thông tin người tố cáo theo quy định pháp luật.\n\nNGƯỜI TỐ CÁO\n(Ký và ghi rõ họ tên)\n[Cần bổ sung: Họ và tên]"
        ),
        "hop_dong" => format!(
            "CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM\nĐộc lập - Tự do - Hạnh phúc\n\nHỢP ĐỒNG {subj}\nSố: {doc_number}\n\nHôm nay, ngày {doc_date}, tại {locality}, chúng tôi gồm:\n\nBÊN A: [Cần bổ sung: Tên tổ chức/cá nhân Bên A, địa chỉ, đại diện, MST/CCCD]\nBÊN B: [Cần bổ sung: Tên tổ chức/cá nhân Bên B, địa chỉ, đại diện, MST/CCCD]\n\nCăn cứ Bộ luật Dân sự số 91/2015/QH13 và nhu cầu, khả năng của hai bên, hai bên thống nhất ký kết Hợp đồng với các điều khoản sau:\n\nĐiều 1. Đối tượng và phạm vi hợp đồng\n{body}\n\nĐiều 2. Giá trị hợp đồng và phương thức thanh toán\n[Cần bổ sung: Giá trị, đồng tiền, tiến độ và phương thức thanh toán]\n\nĐiều 3. Thời hạn và địa điểm thực hiện\n[Cần bổ sung: Thời gian bắt đầu, kết thúc, địa điểm]\n\nĐiều 4. Quyền và nghĩa vụ của các bên\n[Cần bổ sung: Quyền và nghĩa vụ cụ thể của Bên A và Bên B]\n\nĐiều 5. Phạt vi phạm, bất khả kháng và giải quyết tranh chấp\n[Cần bổ sung: Mức phạt vi phạm và cơ quan giải quyết tranh chấp]\n\nĐiều 6. Hiệu lực hợp đồng\nHợp đồng được lập thành [Cần bổ sung: số bản] bản có giá trị pháp lý như nhau.\n\nĐẠI DIỆN BÊN A\t\t\tĐẠI DIỆN BÊN B\n(Ký, ghi rõ họ tên)\t\t\t(Ký, ghi rõ họ tên)"
        ),
        _ => {
            let heading = meta.title.to_uppercase();
            format!(
                "CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM\nĐộc lập - Tự do - Hạnh phúc\n\n{locality}, {doc_date}\n\n{heading}\n(Về việc: {subj})\n\nKính gửi: {recip}\n\nTên tôi là: [Cần bổ sung: Họ và tên]\nNgày sinh: [Cần bổ sung: Ngày/tháng/năm sinh]\nSố CCCD/CMND: [Cần bổ sung: Số CCCD, ngày cấp, nơi cấp]\nĐịa chỉ / Đơn vị công tác: [Cần bổ sung: Địa chỉ hoặc đơn vị]\nĐiện thoại liên hệ: [Cần bổ sung: Số điện thoại]\n\nNội dung trình bày và đề nghị:\n{body}\n\nHồ sơ / tài liệu đính kèm (nếu có):\n- [Cần bổ sung: Danh mục tài liệu]\n\nTôi xin cam đoan những thông tin nêu trên là đúng sự thật. Rất mong nhận được sự quan tâm, xem xét giải quyết của Quý cơ quan/đơn vị.\nXin trân trọng cảm ơn!\n\nNGƯỜI LÀM ĐƠN\n(Ký và ghi rõ họ tên)\n[Cần bổ sung: Họ và tên]"
            )
        }
    };

    Ok(GeneratedTemplate {
        id: meta.id.to_string(),
        title: meta.title.to_string(),
        group: meta.group,
        reference_standard: meta.reference_standard.to_string(),
        content,
        missing_fields: missing,
        formatting_spec,
    })
}
