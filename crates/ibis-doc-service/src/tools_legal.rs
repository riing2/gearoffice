// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! Unified Vietnam Legal & Administrative Tools registered directly in `catalog.rs`
//! (auto-discovered by `DynamicToolRegistry` and MCP without hardcoded prompt keywords).

use serde_json::{Value, json};

use crate::catalog::{Access, Tool, boolean, document_id, integer, object, string};
use crate::edit::only_known;
use crate::error::ToolError;
use crate::legal::kb::global_legal_kb;
use crate::legal::rules::{
    DocumentCategory, FormattingRuleSet, autofix_administrative_formatting, review_flow_document,
};
use crate::legal::templates::{generate_template, list_templates};
use crate::legal::workspace::global_workspace_profile;
use crate::service::{Args, Service};
use crate::tools_docx::flow_of;

pub(crate) fn read_tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "legal_search",
            description: "Search the local Vietnam Legal Knowledge Base (hybrid BM25, diacritic-insensitive) for statutes, decrees, circulars, articles, effective dates, and official sources (vbpl.vn / vanban.chinhphu.vn). Always call this before stating Vietnamese legal provisions.",
            access: Access::Read,
            returns_content: false,
            schema: &|| {
                object(
                    &[
                        ("query", string("Search query in Vietnamese (with or without diacritics) or document symbol (e.g. '30/2020/NĐ-CP', 'thể thức văn bản hành chính', 'thời hiệu khiếu nại').")),
                        ("field", string("Optional legal domain filter (e.g. 'Hành chính', 'Lao động', 'Dân sự', 'Khiếu nại').")),
                        ("include_expired", boolean("Include repealed/expired decrees in results (default true so superseded decrees are visibly warned).")),
                        ("limit", integer("Maximum results to return (default 5, max 20).")),
                    ],
                    &["query"],
                )
            },
            run: tool_legal_search,
        },
        Tool {
            name: "legal_verify_citation",
            description: "Verify a Vietnamese legal citation (e.g. '30/2020/NĐ-CP', '110/2004/NĐ-CP', '45/2019/QH14') against the local Legal Knowledge Base. Returns exact effective status (Còn hiệu lực / Hết hiệu lực / Đã sửa đổi bổ sung / Chưa xác minh), replacement decree if expired, and official source. Never fabricates unverified laws.",
            access: Access::Read,
            returns_content: false,
            schema: &|| {
                object(
                    &[("citation", string("Legal document symbol or citation string to verify (e.g. '110/2004/NĐ-CP')."))],
                    &["citation"],
                )
            },
            run: tool_legal_verify_citation,
        },
        Tool {
            name: "legal_review_document",
            description: "Inspect the currently open Word (.docx) document directly in Rust for Vietnamese administrative formatting compliance (A4 size, margins, Times New Roman, body font size, mandatory administrative sections per Nghị định 30/2020/NĐ-CP Phụ lục I), classify document genre (state agency vs personal petition vs contract), verify every cited Vietnamese statute/decree against the Legal Knowledge Base, detect missing placeholders, and flag state-secret markings.",
            access: Access::Read,
            returns_content: true,
            schema: &|| {
                object(
                    &[
                        document_id(),
                        ("rule_set", string("Optional formatting rule set id (default 'nd30-2020-pl1').")),
                        ("category", json!({ "enum": ["auto", "van_ban_hanh_chinh", "van_ban_qppl", "don_tu_ca_nhan", "hop_dong", "bieu_mau_hanh_chinh", "van_ban_thong_thuong"], "description": "Optional document category override; defaults to auto classification." })),
                    ],
                    &["document_id"],
                )
            },
            run: tool_legal_review_document,
        },
        Tool {
            name: "legal_list_templates",
            description: "List all 24 built-in structured Vietnamese administrative, public-service, petition, form, and civil contract document templates.",
            access: Access::Read,
            returns_content: false,
            schema: &|| {
                object(
                    &[("group", json!({ "enum": ["all", "hanh_chinh_cong_vu", "don_tu_ca_nhan"], "description": "Optional group filter." }))],
                    &[],
                )
            },
            run: tool_legal_list_templates,
        },
        Tool {
            name: "legal_generate_template",
            description: "Generate a clean, zero-fabrication Vietnamese administrative or personal document template populated from explicit user details and the configured Government Workspace Profile, marking missing data with [Cần bổ sung: ...].",
            access: Access::Read,
            returns_content: false,
            schema: &|| {
                object(
                    &[
                        ("template_id", string("Template id from legal_list_templates (e.g. 'cong_van', 'quyet_dinh', 'to_trinh', 'bao_cao', 'don_khieu_nai', 'hop_dong').")),
                        ("subject", string("Optional subject / trích yếu nội dung.")),
                        ("recipient", string("Optional recipient / Kính gửi.")),
                        ("body_summary", string("Optional core content summary to place into the template body.")),
                    ],
                    &["template_id"],
                )
            },
            run: tool_legal_generate_template,
        },
        Tool {
            name: "legal_get_workspace_profile",
            description: "Read the configured Government / Agency Workspace Profile (agency name, parent agency, department, locality, agency type, default signer title, business domains, local legal KB folder).",
            access: Access::Read,
            returns_content: false,
            schema: &|| object(&[], &[]),
            run: tool_legal_get_workspace_profile,
        },
        Tool {
            name: "legal_set_workspace_profile",
            description: "Update the configurable Government / Agency Workspace Profile (no hardcoded organizational hierarchy; supports provincial/commune UBND, departments, PVHCC, schools, clinics, public service units, or custom agencies).",
            access: Access::Read,
            returns_content: false,
            schema: &|| {
                object(
                    &[
                        ("agency_name", string("Official issuing agency/unit name.")),
                        ("parent_agency", string("Direct parent agency name (if any).")),
                        ("department", string("Department or division name.")),
                        ("locality", string("Locality / địa danh (e.g. 'Hà Nội', 'TP. Hồ Chí Minh', 'Đà Nẵng').")),
                        ("agency_type", string("Agency type code: ubnd_tinh_tp, ubnd_xa_phuong, co_quan_chuyen_mon, trung_tam_pvhcc, don_vi_su_nghiep, truong_hoc, tram_y_te, doanh_nghiep_to_chuc, or custom string.")),
                        ("default_signer_title", string("Default authorized signer title (e.g. 'CHỦ TỊCH', 'GIÁM ĐỐC').")),
                        ("business_domains", json!({ "type": "array", "items": { "type": "string" }, "description": "Primary operational/legal domains." })),
                        ("local_kb_folder", json!({ "type": ["string", "null"], "description": "Optional local folder containing agency legal documents." })),
                        ("formatting_rule_set", string("Default formatting rule set id (default 'nd30-2020-pl1').")),
                    ],
                    &[],
                )
            },
            run: tool_legal_set_workspace_profile,
        },
    ]
}

pub(crate) fn edit_tools() -> Vec<Tool> {
    vec![Tool {
        name: "legal_autofix_formatting",
        description: "Safely auto-fix ONLY quantitative administrative formatting violations on the open Word (.docx) document (A4 210x297mm paper, standard margins 20/20/30/20mm, Times New Roman Unicode font) in ONE atomic Undo step. NEVER modifies legal clauses, document numbers, dates, or signer lines.",
        access: Access::Edit,
        returns_content: false,
        schema: &|| {
            object(
                &[
                    document_id(),
                    ("rule_set", string("Optional formatting rule set id (default 'nd30-2020-pl1').")),
                    ("fix_page_setup", boolean("Fix A4 page size and margins to standard range (default true).")),
                    ("fix_font", boolean("Normalize body text runs to Times New Roman (default true).")),
                ],
                &["document_id"],
            )
        },
        run: tool_legal_autofix_formatting,
    }]
}

fn tool_legal_search(_service: &mut Service, args: &Value) -> Result<Value, ToolError> {
    only_known(args, &["query", "field", "include_expired", "limit"])?;
    let query = args.str_arg("query")?;
    let field = args.opt_str("field")?;
    let include_expired = args.get("include_expired").and_then(Value::as_bool).unwrap_or(true);
    let limit = args.opt_usize("limit")?.unwrap_or(5).clamp(1, 20);

    let kb = global_legal_kb().read().unwrap_or_else(|e| e.into_inner());
    let hits = kb.search(query, field, include_expired, limit);
    Ok(json!({
        "query": query,
        "count": hits.len(),
        "kb_document_count": kb.len(),
        "results": hits.iter().map(|h| h.to_json()).collect::<Vec<_>>(),
        "notice": if hits.is_empty() {
            "Không tìm thấy văn bản khớp trong Kho tri thức pháp luật cục bộ. Căn cứ pháp lý này chưa được xác minh đầy đủ."
        } else {
            "Nguồn tham chiếu từ Kho tri thức pháp luật cục bộ GearOffice (vbpl.vn / vanban.chinhphu.vn). Vui lòng đối chiếu bản hợp nhất mới nhất nếu cần."
        }
    }))
}

fn tool_legal_verify_citation(_service: &mut Service, args: &Value) -> Result<Value, ToolError> {
    only_known(args, &["citation"])?;
    let citation = args.str_arg("citation")?;
    let kb = global_legal_kb().read().unwrap_or_else(|e| e.into_inner());
    Ok(kb.verify_citation(citation).to_json())
}

fn tool_legal_review_document(service: &mut Service, args: &Value) -> Result<Value, ToolError> {
    only_known(args, &["document_id", "rule_set", "category"])?;
    let id = args.str_arg("document_id")?;
    let rule_id = args.opt_str("rule_set")?.unwrap_or("nd30-2020-pl1");
    let cat_override = match args.opt_str("category")? {
        None | Some("auto") => None,
        Some("van_ban_hanh_chinh") => Some(DocumentCategory::VanBanHanhChinh),
        Some("van_ban_qppl") => Some(DocumentCategory::VanBanQppl),
        Some("don_tu_ca_nhan") => Some(DocumentCategory::DonTuCaNhan),
        Some("hop_dong") => Some(DocumentCategory::HopDong),
        Some("bieu_mau_hanh_chinh") => Some(DocumentCategory::BieuMauHanhChinh),
        Some("van_ban_thong_thuong") => Some(DocumentCategory::VanBanThongThuong),
        Some(other) => return Err(ToolError::invalid(format!("Unknown category `{other}`"))),
    };

    let open = service.open_document(id)?;
    let flow = flow_of(open)?;
    let kb = global_legal_kb().read().unwrap_or_else(|e| e.into_inner());
    let rule_set = FormattingRuleSet::by_id(rule_id);
    let report = review_flow_document(flow, &kb, &rule_set, cat_override);
    Ok(report.to_json())
}

fn tool_legal_autofix_formatting(service: &mut Service, args: &Value) -> Result<Value, ToolError> {
    only_known(args, &["document_id", "rule_set", "fix_page_setup", "fix_font", "expected_revision"])?;
    let id = args.str_arg("document_id")?;
    let rule_id = args.opt_str("rule_set")?.unwrap_or("nd30-2020-pl1");
    let fix_page = args.get("fix_page_setup").and_then(Value::as_bool).unwrap_or(true);
    let fix_font = args.get("fix_font").and_then(Value::as_bool).unwrap_or(true);
    let rule_set = FormattingRuleSet::by_id(rule_id);
    autofix_administrative_formatting(service, id, &rule_set, fix_page, fix_font)
}

fn tool_legal_list_templates(_service: &mut Service, args: &Value) -> Result<Value, ToolError> {
    only_known(args, &["group"])?;
    let group = args.opt_str("group")?;
    let items = list_templates(group);
    Ok(json!({
        "count": items.len(),
        "templates": items,
    }))
}

fn tool_legal_generate_template(_service: &mut Service, args: &Value) -> Result<Value, ToolError> {
    only_known(args, &["template_id", "subject", "recipient", "body_summary"])?;
    let template_id = args.str_arg("template_id")?;
    let subject = args.opt_str("subject")?;
    let recipient = args.opt_str("recipient")?;
    let body_summary = args.opt_str("body_summary")?;
    let profile = global_workspace_profile().read().unwrap_or_else(|e| e.into_inner()).clone();
    let generated = generate_template(template_id, &profile, subject, recipient, body_summary)
        .map_err(ToolError::invalid)?;
    Ok(generated.to_json())
}

fn tool_legal_get_workspace_profile(_service: &mut Service, args: &Value) -> Result<Value, ToolError> {
    only_known(args, &[])?;
    let profile = global_workspace_profile().read().unwrap_or_else(|e| e.into_inner());
    Ok(profile.to_json())
}

fn tool_legal_set_workspace_profile(_service: &mut Service, args: &Value) -> Result<Value, ToolError> {
    only_known(
        args,
        &[
            "agency_name",
            "parent_agency",
            "department",
            "locality",
            "agency_type",
            "default_signer_title",
            "business_domains",
            "local_kb_folder",
            "formatting_rule_set",
        ],
    )?;
    let mut profile = global_workspace_profile().write().unwrap_or_else(|e| e.into_inner());
    profile.apply_update(args);
    Ok(json!({
        "updated": true,
        "profile": profile.to_json(),
    }))
}
