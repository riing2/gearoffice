// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! P4 — Future-Proof Compatibility Engine Verification (`AGENTS.md` §10).
//!
//! Verifies:
//! 1. End-to-end XLSX edit of a DIRECT dependency cell (`A1`) of an unknown future
//!    `_xlfn.FUTURE_2030(A1)` formula preserves both the `_xlfn.` formula syntax AND
//!    Excel's cached value (`98765.5`) instead of overwriting it with `#NAME?`.
//! 2. `CapabilityReport` / `Source::inspect_capabilities()` accurately detects
//!    Strict OOXML, VBA macros, digital signatures, external links, Power Query /
//!    Data Model (`DataMashup` / `xl/model/`), `mc:AlternateContent`, `mc:Ignorable`,
//!    `extLst` URIs, unknown future parts, and unsupported future `_xlfn.*` formulas.
//! 3. `CompatibilityHandlerRegistry` dispatches registered XML/Drawing/Rendering
//!    extension handlers and defaults safely to `ExtensionOutcome::PreserveOriginal`
//!    for unrecognized future extensions.
//! 4. Dynamic registration via `ibis_calc::functions::registry` automatically upgrades
//!    a future `_xlfn.*` formula from unsupported to supported in `inspect_package`.

use std::sync::Arc;

use ibis_calc::eval::{Ctx, Value};
use ibis_calc::formula::Expr;
use ibis_calc::functions::registry::{self, ExtensionFunctionInfo};
use ibis_doc_model::{CellEdit, CellInput, CellValue, Command, Document, ShapeKind, SheetCommand};
use ibis_formats::compat::{
    CompatibilityHandlerRegistry, CompatibilityProfile, ExtensionContext, ExtensionHandler, ExtensionOutcome,
    FeatureCategory, FeatureStatus, HandlerKind, global_handler_registry, inspect_package,
};
use ibis_ooxml::{Package, SaveOptions};

#[test]
fn editing_direct_dependency_of_unknown_xlfn_formula_preserves_cached_value_and_prefix() {
    let raw = ibis_formats::blank_file(ibis_formats::Kind::Workbook).unwrap();
    let mut pkg = Package::open(raw).unwrap();

    // Inject A1 = 10 and B1 = _xlfn.FUTURE_2030(A1) with valid cached value 98765.5.
    let sheet_part = "xl/worksheets/sheet1.xml";
    let sheet_xml = String::from_utf8(pkg.read(sheet_part).unwrap()).unwrap();
    let row_xml = r#"<row r="1"><c r="A1"><v>10</v></c><c r="B1"><f>_xlfn.FUTURE_2030(A1)</f><v>98765.5</v></c></row>"#;
    let mutated = if sheet_xml.contains("<sheetData/>") {
        sheet_xml.replacen("<sheetData/>", &format!("<sheetData>{row_xml}</sheetData>"), 1)
    } else {
        sheet_xml.replacen("</sheetData>", &format!("{row_xml}</sheetData>"), 1)
    };
    pkg.set_bytes(sheet_part, mutated.into_bytes());
    let initial = pkg.save(SaveOptions::default()).unwrap();

    let opened = ibis_formats::open(initial).unwrap();

    // Capability report must immediately surface _xlfn.FUTURE_2030 as an unsupported future formula.
    let caps = opened.source.inspect_capabilities();
    assert_eq!(caps.detected_profile, CompatibilityProfile::FuturePreserving);
    assert!(caps.unsupported_future_formulas.contains(&"_xlfn.FUTURE_2030".to_string()));
    assert!(caps.requires_caution_on_edit());
    assert!(caps.warnings().iter().any(|w| w.contains("_xlfn.FUTURE_2030")));

    // Edit A1 directly (10 -> 20), triggering recalculation on dependent B1!
    let slide = &opened.presentation.slides[0];
    let mut doc = Document::new(opened.presentation.clone());
    doc.execute(vec![Command::Sheet(SheetCommand::SetCells {
        sheet: slide.id,
        edits: vec![CellEdit {
            row: 0,
            column: 0,
            input: CellInput::Value(CellValue::Number(20.0)),
        }],
    })])
    .unwrap();

    // In-memory model AND saved XML must preserve Excel's cached value 98765.5 (never clobbered with #NAME?)!
    let saved = opened.source.save(doc.presentation(), SaveOptions::default()).unwrap();
    let saved_pkg = Package::open(saved.clone()).unwrap();
    saved_pkg.validate().expect("saved XLSX must pass OPC validation");

    let saved_sheet_xml = String::from_utf8(saved_pkg.read(sheet_part).unwrap()).unwrap();
    assert!(
        saved_sheet_xml.contains("_xlfn.FUTURE_2030(A1)"),
        "unknown _xlfn formula syntax must survive dependency edit: {saved_sheet_xml}"
    );
    assert!(
        saved_sheet_xml.contains("<v>98765.5</v>"),
        "cached value of unknown _xlfn formula must NOT be overwritten with #NAME?: {saved_sheet_xml}"
    );

    let reopened = ibis_formats::read(&saved).unwrap();
    let sh = reopened.slides[0]
        .shapes
        .iter()
        .find_map(|s| if let ShapeKind::Sheet(sh) = &s.kind { Some(sh) } else { None })
        .unwrap();
    assert_eq!(sh.cell(0, 0).map(|c| &c.value), Some(&CellValue::Number(20.0)));
    assert_eq!(sh.cell(0, 1).map(|c| &c.value), Some(&CellValue::Number(98765.5)));
}

#[test]
fn capability_detector_identifies_macros_signatures_power_query_extlst_mc_and_unknown_parts() {
    let raw = ibis_formats::blank_file(ibis_formats::Kind::Workbook).unwrap();
    let mut pkg = Package::open(raw).unwrap();

    // 1. VBA macro part
    pkg.set_bytes("xl/vbaProject.bin", b"VBA-STUB".as_slice());
    pkg.set_override("xl/vbaProject.bin", "application/vnd.ms-office.vbaProject").unwrap();

    // 2. Digital signature part
    pkg.set_bytes("_xmlsignatures/sig1.xml", b"<Signature/>".as_slice());
    pkg.set_override("_xmlsignatures/sig1.xml", "application/vnd.openxmlformats-package.digital-signature-xmlsignature+xml").unwrap();

    // 3. Power Query DataMashup inside customXml + Power Pivot xl/model
    pkg.set_bytes(
        "customXml/item1.xml",
        br#"<?xml version="1.0" encoding="UTF-8"?><DataMashup xmlns="http://schemas.microsoft.com/DataMashup">stub</DataMashup>"#.as_slice(),
    );
    pkg.set_override("customXml/item1.xml", "application/xml").unwrap();
    pkg.set_bytes("xl/model/item.data", b"MODEL-STUB".as_slice());
    pkg.set_override("xl/model/item.data", "application/octet-stream").unwrap();

    // 4. Unknown future top-level OPC part
    pkg.set_bytes("gearFuture2035/manifest.xml", b"<future/>".as_slice());
    pkg.set_override("gearFuture2035/manifest.xml", "application/xml").unwrap();

    // 5. External hyperlink relationship
    pkg.add_relationship(
        "xl/worksheets/sheet1.xml",
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink",
        "https://example.invalid/gearoffice",
        true,
    )
    .unwrap();

    // 6. mc:Ignorable + mc:AlternateContent + extLst URI in workbook.xml
    let wb = String::from_utf8(pkg.read("xl/workbook.xml").unwrap()).unwrap();
    let wb_with_mc = wb
        .replacen(
            "<workbook ",
            r#"<workbook xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:x15="http://schemas.microsoft.com/office/spreadsheetml/2010/11/main" mc:Ignorable="x15 go35" "#,
            1,
        )
        .replacen(
            "</workbook>",
            concat!(
                r#"<mc:AlternateContent><mc:Choice Requires="go35"><x15:futureChoice/></mc:Choice><mc:Fallback/></mc:AlternateContent>"#,
                r#"<extLst><ext uri="{GEAROFFICE-FUTURE-EXT-2035}"><x15:prop/></ext></extLst>"#,
                "</workbook>"
            ),
            1,
        );
    pkg.set_bytes("xl/workbook.xml", wb_with_mc.into_bytes());

    let report = inspect_package(&pkg);
    assert!(report.has_macros);
    assert!(report.has_digital_signatures);
    assert!(report.has_power_query_or_data_model);
    assert!(report.has_external_links);
    assert!(report.has_alternate_content);
    assert!(report.ignorable_prefixes.contains(&"x15".to_string()));
    assert!(report.ignorable_prefixes.contains(&"go35".to_string()));
    assert!(report.extension_uris.contains(&"{GEAROFFICE-FUTURE-EXT-2035}".to_string()));
    assert!(report.unknown_parts.contains(&"gearFuture2035/manifest.xml".to_string()));
    assert!(report.requires_caution_on_edit());
    assert!(report.warnings().len() >= 4, "expected clear warnings for macros, signatures, PQ, external links");
}

#[test]
fn strict_ooxml_namespace_detected_as_ecma376_strict_profile() {
    let raw = ibis_formats::blank_file(ibis_formats::Kind::Document).unwrap();
    let mut pkg = Package::open(raw).unwrap();
    let doc_xml = String::from_utf8(pkg.read("word/document.xml").unwrap()).unwrap();
    let strict_xml = doc_xml.replace(
        "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
        "http://purl.oclc.org/ooxml/wordprocessingml/main",
    );
    pkg.set_bytes("word/document.xml", strict_xml.into_bytes());

    let report = inspect_package(&pkg);
    assert!(report.is_strict_ooxml);
    assert_eq!(report.detected_profile, CompatibilityProfile::Ecma376Strict);
    assert!(report.features.iter().any(|f| f.category == FeatureCategory::StrictOoxml));
}

#[test]
fn compatibility_handler_registry_dispatches_and_preserves_unknown_extensions() {
    struct FutureDrawingHandler;
    impl ExtensionHandler for FutureDrawingHandler {
        fn id(&self) -> &str {
            "gearoffice.drawing.test2035"
        }
        fn kind(&self) -> HandlerKind {
            HandlerKind::DrawingExtension
        }
        fn extension_uri(&self) -> &str {
            "{GEAR-TEST-DRAWING-2035}"
        }
        fn handle(&self, ctx: &ExtensionContext<'_>) -> ExtensionOutcome {
            ExtensionOutcome::Handled(format!("handled:{}", ctx.part_name))
        }
    }

    let local = CompatibilityHandlerRegistry::new();
    let unknown_ctx = ExtensionContext {
        part_name: "ppt/slides/slide1.xml",
        extension_uri: "{UNKNOWN-FUTURE-2099}",
        xml_snippet: "<future/>",
    };
    assert_eq!(
        local.dispatch(&unknown_ctx),
        ExtensionOutcome::PreserveOriginal,
        "unrecognized future extension must default to lossless PreserveOriginal"
    );

    local.register(Arc::new(FutureDrawingHandler));
    assert!(local.supports("{GEAR-TEST-DRAWING-2035}"));
    assert_eq!(local.registered_uris(), vec!["{GEAR-TEST-DRAWING-2035}".to_string()]);
    assert_eq!(
        local.dispatch(&ExtensionContext {
            part_name: "ppt/slides/slide1.xml",
            extension_uri: "{GEAR-TEST-DRAWING-2035}",
            xml_snippet: "<d/>",
        }),
        ExtensionOutcome::Handled("handled:ppt/slides/slide1.xml".to_string())
    );
    assert!(local.unregister("{GEAR-TEST-DRAWING-2035}"));
    assert!(!local.supports("{GEAR-TEST-DRAWING-2035}"));

    // Also verify global registry integrates with inspect_package FeatureStatus::Supported
    // AND dynamic formula registration integrates with inspect_package unsupported_future_formulas.
    let global_uri = "{GEAR-GLOBAL-EXT-TEST-2035}";
    struct GlobalTestHandler(&'static str);
    impl ExtensionHandler for GlobalTestHandler {
        fn id(&self) -> &str { "gear.global.test" }
        fn kind(&self) -> HandlerKind { HandlerKind::XmlExtension }
        fn extension_uri(&self) -> &str { self.0 }
        fn handle(&self, _ctx: &ExtensionContext<'_>) -> ExtensionOutcome {
            ExtensionOutcome::Handled("ok".to_string())
        }
    }
    struct GlobalGuard(&'static str, &'static str);
    impl Drop for GlobalGuard {
        fn drop(&mut self) {
            global_handler_registry().unregister(self.0);
            registry::unregister(self.1);
        }
    }
    fn stub_fn(_c: &mut Ctx, _args: &[Expr]) -> Value {
        Value::Number(1.0)
    }
    let fn_name = "GEAR.P4_DYNAMIC_FN";
    global_handler_registry().register(Arc::new(GlobalTestHandler(global_uri)));
    registry::register(
        ExtensionFunctionInfo {
            name: fn_name.to_string(),
            prefix: "_xlfn.".to_string(),
            min_args: 0,
            max_args: 1,
            volatile: false,
        },
        stub_fn,
    );
    let _guard = GlobalGuard(global_uri, fn_name);

    let raw = ibis_formats::blank_file(ibis_formats::Kind::Workbook).unwrap();
    let mut pkg = Package::open(raw).unwrap();
    let wb = String::from_utf8(pkg.read("xl/workbook.xml").unwrap()).unwrap();
    pkg.set_bytes(
        "xl/workbook.xml",
        wb.replacen("</workbook>", &format!("<extLst><ext uri=\"{global_uri}\"/></extLst></workbook>"), 1)
            .into_bytes(),
    );
    let sheet_xml = String::from_utf8(pkg.read("xl/worksheets/sheet1.xml").unwrap()).unwrap();
    let row_xml = r#"<row r="1"><c r="A1"><f>_xlfn.GEAR.P4_DYNAMIC_FN()</f><v>1</v></c></row>"#;
    let mutated = if sheet_xml.contains("<sheetData/>") {
        sheet_xml.replacen("<sheetData/>", &format!("<sheetData>{row_xml}</sheetData>"), 1)
    } else {
        sheet_xml.replacen("</sheetData>", &format!("{row_xml}</sheetData>"), 1)
    };
    pkg.set_bytes("xl/worksheets/sheet1.xml", mutated.into_bytes());

    let report = inspect_package(&pkg);
    assert!(
        report.unsupported_future_formulas.is_empty(),
        "dynamically registered extension formula must be recognized as supported"
    );
    let ext_feat = report
        .features
        .iter()
        .find(|f| f.category == FeatureCategory::ExtensionList && f.detail == global_uri)
        .expect("extLst URI must be detected");
    assert_eq!(ext_feat.status, FeatureStatus::Supported);
}
