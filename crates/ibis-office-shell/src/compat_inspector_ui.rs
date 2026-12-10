// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! Local-only Liquid Glass Compatibility Inspector UI Panel (§30).
//!
//! Powered strictly by `ibis_formats::CompatibilityInspector` & `SaveGuardEngine`
//! (zero DeepSeek API dependency, lazy on-demand inspection with zero startup overhead).

use gpui_kit::component::v_flex;
use gpui_kit::*;
use ibis_formats::{CompatibilityReport, RiskLevel, SaveGuardAssessment, SaveGuardVerdict, SupportLevel};

use crate::chrome::SidebarPanel;
use crate::design_system::GearTheme;
use crate::editor::SlideEditor;

impl SlideEditor {
    /// Runs the local Compatibility Inspector on demand for the active open document.
    pub fn inspect_document_compatibility(&self) -> Option<CompatibilityReport> {
        let source = self.source.as_deref()?;
        Some(source.inspect_compatibility(&self.presentation_for_save(), None))
    }

    /// Runs the local Dependency-aware Compatibility Save Guard for the active document.
    pub fn assess_current_save_guard(&self) -> Option<SaveGuardAssessment> {
        let source = self.source.as_deref()?;
        let ext = self.path.as_deref().and_then(|p| p.extension()).and_then(|e| e.to_str());
        Some(source.assess_save_guard(&self.presentation_for_save(), ext))
    }

    /// Renders a local Liquid Glass Compatibility Inspector sidebar panel showing all 6 support
    /// groups, risk severity badges, preservation guarantees, and Save Guard status.
    pub fn compatibility_inspector_panel(&self, _cx: &mut Context<Self>) -> Option<SidebarPanel> {
        let report = self.inspect_document_compatibility()?;
        let guard = self.assess_current_save_guard();
        let tokens = GearTheme::current();

        let verdict_label = guard
            .as_ref()
            .map(|g| format!("Save Guard: {} ({})", g.verdict.label_vi(), g.verdict.label_en()))
            .unwrap_or_else(|| "Save Guard: An toàn (SAFE)".to_string());
        let verdict_color = match guard.as_ref().map(|g| g.verdict) {
            Some(SaveGuardVerdict::Critical) => gpui::rgb(0xDC2626),
            Some(SaveGuardVerdict::Warning) => gpui::rgb(0xD97706),
            Some(SaveGuardVerdict::PreservationRequired) => gpui::rgb(0x2563EB),
            _ => gpui::rgb(0x16834A),
        };

        let mut list = v_flex().w_full().gap(px(8.)).p(px(12.));

        // Summary header card
        list = list.child(
            div()
                .w_full()
                .p(px(10.))
                .rounded(px(10.))
                .bg(tokens.surfaces.elevated)
                .border_1()
                .border_color(tokens.borders.subtle)
                .child(
                    v_flex()
                        .gap(px(4.))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tokens.text.primary)
                                .child(format!(
                                    "Định dạng: {} • {:?} • {} OPC parts",
                                    report.file_format, report.profile, report.total_parts
                                )),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(verdict_color)
                                .child(verdict_label),
                        ),
                ),
        );

        // 6 SupportLevel summary counts
        let levels = [
            SupportLevel::FullySupported,
            SupportLevel::PartiallySupported,
            SupportLevel::ReadOnly,
            SupportLevel::PreservedButNotEditable,
            SupportLevel::Unsupported,
            SupportLevel::NotVerified,
        ];
        let mut counts_col = v_flex().w_full().gap(px(3.)).p(px(8.)).rounded(px(8.)).bg(tokens.surfaces.inspector);
        for level in levels {
            let n = report.count_by_level(level);
            if n > 0 {
                counts_col = counts_col.child(
                    div()
                        .text_xs()
                        .text_color(tokens.text.secondary)
                        .child(format!("• {}: {n}", level.label_vi())),
                );
            }
        }
        list = list.child(counts_col);

        // Detailed findings
        if report.findings.is_empty() {
            list = list.child(
                div()
                    .text_xs()
                    .text_color(tokens.text.secondary)
                    .child("Không phát hiện rủi ro tương thích hay thành phần chưa hỗ trợ trong phạm vi đã kiểm tra."),
            );
        } else {
            for finding in &report.findings {
                let badge_color = match finding.risk_level {
                    RiskLevel::Critical | RiskLevel::High => gpui::rgb(0xDC2626),
                    RiskLevel::Medium => gpui::rgb(0xD97706),
                    RiskLevel::Low => gpui::rgb(0x2563EB),
                    RiskLevel::None => gpui::rgb(0x16834A),
                };
                list = list.child(
                    div()
                        .w_full()
                        .p(px(8.))
                        .rounded(px(8.))
                        .bg(tokens.surfaces.elevated)
                        .border_1()
                        .border_color(tokens.borders.subtle)
                        .child(
                            v_flex()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(badge_color)
                                        .child(format!(
                                            "[{}] {} ({})",
                                            finding.risk_level.label_en(),
                                            finding.feature_name,
                                            finding.support_level.label_vi()
                                        )),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(tokens.text.secondary)
                                        .child(format!("Vị trí: {} — {}", finding.document_location, finding.description)),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(tokens.text.tertiary)
                                        .child(format!("Bảo toàn: {} | Khuyến nghị: {}", finding.preservation_status, finding.recommended_action)),
                                ),
                        ),
                );
            }
        }

        Some(SidebarPanel {
            title: "Compatibility Inspector".into(),
            body: list.into_any_element(),
        })
    }
}
