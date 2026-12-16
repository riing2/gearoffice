// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! A picture in a sheet's drawing whose `xdr:spPr` has no `a:xfrm` (some makers leave it out) is placed by its anchor.
use ibis_doc_model::ShapeKind;
use ibis_ooxml::{Package, SaveOptions};

/// A 1 x 1 PNG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0, 0x1f, 0x00, 0x05, 0x00, 0x01, 0xff, 0x89, 0x99, 0x3d, 0x1d, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

#[test]
fn a_one_cell_anchored_picture_without_xfrm_is_on_the_sheet() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test/editing");
    let mut package = Package::open(std::fs::read(root.join("xlsx-table.xlsx")).unwrap()).unwrap();
    let sheet = "xl/worksheets/sheet1.xml";
    package.set_bytes("xl/media/probe.png", PNG.to_vec());
    package.set_override("xl/media/probe.png", "image/png").unwrap();
    let drawing = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><xdr:oneCellAnchor><xdr:from><xdr:col>0</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>4</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:ext cx="1905000" cy="952500"/><xdr:pic><xdr:nvPicPr><xdr:cNvPr id="3" name="Image 2"/><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill><a:blip xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:embed="rId1"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr></xdr:pic><xdr:clientData/></xdr:oneCellAnchor></xdr:wsDr>"#;
    package.set_bytes("xl/drawings/probe.xml", drawing.as_bytes().to_vec());
    package.set_override("xl/drawings/probe.xml", "application/vnd.openxmlformats-officedocument.drawing+xml").unwrap();
    package.add_relationship("xl/drawings/probe.xml", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image", "../media/probe.png", false).unwrap();
    let rid = package.add_relationship(sheet, "http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing", "../drawings/probe.xml", false).unwrap();
    let xml = String::from_utf8(package.read(sheet).unwrap()).unwrap();
    let xml = xml.replacen("</worksheet>", &format!(r#"<drawing xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="{rid}"/></worksheet>"#), 1);
    package.set_bytes(sheet, xml.into_bytes());
    let data = package.save(SaveOptions::default()).unwrap();
    let p = ibis_formats::read(&data).unwrap();
    let pictures: Vec<_> = p.slides.iter().flat_map(|s| &s.shapes).filter(|s| matches!(s.kind, ShapeKind::Picture(_))).collect();
    assert_eq!(pictures.len(), 1, "the picture is on the sheet");
    assert_eq!((pictures[0].frame.width, pictures[0].frame.height), (1_905_000, 952_500));
}

/// A chart written without `c:numCache` and `c:strCache` draws the values of the cells it names.
#[test]
fn a_sheet_chart_without_caches_reads_its_cells() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test/editing");
    let bytes = std::fs::read(root.join("xlsx-sales.xlsx")).unwrap();
    let series_of = |p: &ibis_doc_model::Presentation| -> Vec<(Vec<Option<f64>>, Vec<String>)> {
        p.slides
            .iter()
            .flat_map(|s| &s.shapes)
            .filter_map(|s| match &s.kind {
                ShapeKind::Chart(c) => Some(c),
                _ => None,
            })
            .flat_map(|c| c.groups.iter().flat_map(|g| g.series.iter().map(|s| (s.values.iter().map(|v| v.map(|n| n.0)).collect(), s.categories.clone()))))
            .collect()
    };
    let with_caches = series_of(&ibis_formats::read(&bytes).unwrap());
    assert!(with_caches.iter().any(|(v, _)| v.iter().any(Option::is_some)), "the file's chart has data");
    let mut package = Package::open(bytes).unwrap();
    let part = "xl/charts/chart1.xml";
    let mut xml = String::from_utf8(package.read(part).unwrap()).unwrap();
    for tag in ["numCache", "strCache", "multiLvlStrCache"] {
        while let (Some(a), Some(b)) = (xml.find(&format!("<c:{tag}>")), xml.find(&format!("</c:{tag}>"))) {
            xml.replace_range(a..b + format!("</c:{tag}>").len(), "");
        }
    }
    package.set_bytes(part, xml.into_bytes());
    let without = series_of(&ibis_formats::read(&package.save(SaveOptions::default()).unwrap()).unwrap());
    assert_eq!(without, with_caches, "the cells give the same data the caches did");
}

fn build_xlsx_with_drawing(drawing_xml: &str) -> Vec<u8> {
    let mut package = Package::open(ibis_formats::blank_file(ibis_formats::Kind::Workbook).unwrap()).unwrap();
    let sheet = "xl/worksheets/sheet1.xml";
    package.set_bytes("xl/media/probe.png", PNG.to_vec());
    package.set_override("xl/media/probe.png", "image/png").unwrap();
    package.set_bytes("xl/drawings/probe.xml", drawing_xml.as_bytes().to_vec());
    package.set_override("xl/drawings/probe.xml", "application/vnd.openxmlformats-officedocument.drawing+xml").unwrap();
    package
        .add_relationship(
            "xl/drawings/probe.xml",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image",
            "../media/probe.png",
            false,
        )
        .unwrap();
    let rid = package
        .add_relationship(
            sheet,
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing",
            "../drawings/probe.xml",
            false,
        )
        .unwrap();
    let xml = String::from_utf8(package.read(sheet).unwrap()).unwrap();
    let xml = xml.replacen(
        "</worksheet>",
        &format!(r#"<drawing xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="{rid}"/></worksheet>"#),
        1,
    );
    package.set_bytes(sheet, xml.into_bytes());
    package.save(SaveOptions::default()).unwrap()
}

/// GearSheet 1.2.1 P0: `xdr:oneCellAnchor` with positive `xdr:ext`, `a:xfrm/a:ext cx="0" cy="0"`,
/// rotation, flipH/flipV, and `srcRect` crop MUST use the positive anchor box while preserving
/// rotation, flips, crop, placement (`MoveOnly`), print setting, and original PNG bytes!
#[test]
fn one_cell_anchor_with_zero_ext_xfrm_uses_anchor_and_preserves_props() {
    let drawing = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing"
          xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
          xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <xdr:oneCellAnchor>
    <xdr:from><xdr:col>1</xdr:col><xdr:colOff>9525</xdr:colOff><xdr:row>2</xdr:row><xdr:rowOff>19050</xdr:rowOff></xdr:from>
    <xdr:ext cx="1905000" cy="952500"/>
    <xdr:pic>
      <xdr:nvPicPr><xdr:cNvPr id="5" name="ZeroExtPic"/><xdr:cNvPicPr/></xdr:nvPicPr>
      <xdr:blipFill>
        <a:blip r:embed="rId1"/>
        <a:srcRect l="10000" t="20000" r="15000" b="5000"/>
        <a:stretch><a:fillRect/></a:stretch>
      </xdr:blipFill>
      <xdr:spPr>
        <a:xfrm rot="5400000" flipH="1" flipV="1">
          <a:off x="0" y="0"/>
          <a:ext cx="0" cy="0"/>
        </a:xfrm>
        <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
      </xdr:spPr>
    </xdr:pic>
    <xdr:clientData fPrintsWithSheet="0"/>
  </xdr:oneCellAnchor>
</xdr:wsDr>"#;

    let bytes = build_xlsx_with_drawing(drawing);
    let opened = ibis_formats::open(bytes).unwrap();
    let slide = &opened.presentation.slides[0];
    let pics: Vec<_> = slide.shapes.iter().filter(|s| matches!(s.kind, ShapeKind::Picture(_))).collect();
    assert_eq!(pics.len(), 1);
    let pic = pics[0];
    // Quarter-turn rotated (5400000 = 90 deg): anchor swaps width/height about center
    assert_eq!((pic.frame.width, pic.frame.height), (952_500, 1_905_000));
    assert_eq!(pic.rotation, 5_400_000);
    assert!(pic.flip_h);
    assert!(pic.flip_v);
    assert_eq!(slide.shape_placements.get(&pic.id), Some(&ibis_doc_model::ObjectPlacement::MoveOnly));
    assert_eq!(slide.shape_prints.get(&pic.id), Some(&false));
    if let ShapeKind::Picture(p) = &pic.kind {
        assert_eq!((p.crop.left, p.crop.top, p.crop.right, p.crop.bottom), (10_000, 20_000, 15_000, 5_000));
        assert_eq!(opened.presentation.media.iter().find(|m| m.id == p.media).unwrap().data.as_ref(), PNG);
    } else {
        panic!("expected Picture");
    }

    // Round-trip save -> reopen preserves exact PNG bytes and positive picture dimensions!
    let saved = opened.source.save(&opened.presentation, SaveOptions::default()).unwrap();
    let reopened = ibis_formats::read(&saved).unwrap();
    let pics2: Vec<_> = reopened.slides[0].shapes.iter().filter(|s| matches!(s.kind, ShapeKind::Picture(_))).collect();
    assert_eq!(pics2.len(), 1);
    assert!(pics2[0].frame.width > 0 && pics2[0].frame.height > 0);
    if let ShapeKind::Picture(p2) = &pics2[0].kind {
        assert_eq!(reopened.media.iter().find(|m| m.id == p2.media).unwrap().data.as_ref(), PNG, "PNG media bytes must stay lossless");
    }
}

/// GearSheet 1.2.1: missing `a:ext`, single zero dimension (`cx=0` or `cy=0`), positive `a:xfrm`,
/// `twoCellAnchor`, and `absoluteAnchor` all produce exact positive frames!
#[test]
fn xfrm_variants_two_cell_and_absolute_anchors_produce_valid_frames() {
    let drawing = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing"
          xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
          xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <!-- 1. a:xfrm with missing a:ext -->
  <xdr:oneCellAnchor>
    <xdr:from><xdr:col>0</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>0</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>
    <xdr:ext cx="1000000" cy="500000"/>
    <xdr:pic>
      <xdr:nvPicPr><xdr:cNvPr id="10" name="MissingExt"/><xdr:cNvPicPr/></xdr:nvPicPr>
      <xdr:blipFill><a:blip r:embed="rId1"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill>
      <xdr:spPr><a:xfrm><a:off x="0" y="0"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr>
    </xdr:pic>
    <xdr:clientData/>
  </xdr:oneCellAnchor>
  <!-- 2. a:xfrm with single zero dimension (cx=0, cy>0) -->
  <xdr:oneCellAnchor>
    <xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>0</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>
    <xdr:ext cx="1200000" cy="600000"/>
    <xdr:pic>
      <xdr:nvPicPr><xdr:cNvPr id="11" name="SingleZeroW"/><xdr:cNvPicPr/></xdr:nvPicPr>
      <xdr:blipFill><a:blip r:embed="rId1"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill>
      <xdr:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="600000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr>
    </xdr:pic>
    <xdr:clientData/>
  </xdr:oneCellAnchor>
  <!-- 3. positive a:xfrm -->
  <xdr:oneCellAnchor>
    <xdr:from><xdr:col>2</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>0</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>
    <xdr:ext cx="1400000" cy="700000"/>
    <xdr:pic>
      <xdr:nvPicPr><xdr:cNvPr id="12" name="PositiveXfrm"/><xdr:cNvPicPr/></xdr:nvPicPr>
      <xdr:blipFill><a:blip r:embed="rId1"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill>
      <xdr:spPr><a:xfrm><a:off x="100" y="200"/><a:ext cx="1400000" cy="700000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr>
    </xdr:pic>
    <xdr:clientData/>
  </xdr:oneCellAnchor>
  <!-- 4. twoCellAnchor with zero ext xfrm -->
  <xdr:twoCellAnchor editAs="oneCell">
    <xdr:from><xdr:col>0</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>2</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>
    <xdr:to><xdr:col>2</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>5</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>
    <xdr:pic>
      <xdr:nvPicPr><xdr:cNvPr id="13" name="TwoCellZeroExt"/><xdr:cNvPicPr/></xdr:nvPicPr>
      <xdr:blipFill><a:blip r:embed="rId1"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill>
      <xdr:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr>
    </xdr:pic>
    <xdr:clientData/>
  </xdr:twoCellAnchor>
  <!-- 5. absoluteAnchor with zero ext xfrm -->
  <xdr:absoluteAnchor>
    <xdr:pos x="914400" y="457200"/>
    <xdr:ext cx="1828800" cy="914400"/>
    <xdr:pic>
      <xdr:nvPicPr><xdr:cNvPr id="14" name="AbsoluteZeroExt"/><xdr:cNvPicPr/></xdr:nvPicPr>
      <xdr:blipFill><a:blip r:embed="rId1"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill>
      <xdr:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr>
    </xdr:pic>
    <xdr:clientData/>
  </xdr:absoluteAnchor>
</xdr:wsDr>"#;

    let bytes = build_xlsx_with_drawing(drawing);
    let pres = ibis_formats::read(&bytes).unwrap();
    let slide = &pres.slides[0];
    let pics: Vec<_> = slide.shapes.iter().filter(|s| matches!(s.kind, ShapeKind::Picture(_))).collect();
    assert_eq!(pics.len(), 5, "All 5 embedded pictures must be read");
    assert_eq!((pics[0].frame.width, pics[0].frame.height), (1_000_000, 500_000));
    assert_eq!((pics[1].frame.width, pics[1].frame.height), (1_200_000, 600_000));
    assert_eq!((pics[2].frame.width, pics[2].frame.height), (1_400_000, 700_000));
    assert!(pics[3].frame.width > 0 && pics[3].frame.height > 0, "twoCellAnchor must have positive size");
    assert_eq!(slide.shape_placements.get(&pics[3].id), Some(&ibis_doc_model::ObjectPlacement::MoveOnly));
    assert_eq!(
        (pics[4].frame.x, pics[4].frame.y, pics[4].frame.width, pics[4].frame.height),
        (914_400, 457_200, 1_828_800, 914_400)
    );
    assert_eq!(slide.shape_placements.get(&pics[4].id), Some(&ibis_doc_model::ObjectPlacement::Free));
}

/// Optional local-only verification on the user's real sample workbook (skipped cleanly if absent;
/// NEVER committed to GitHub!).
#[test]
fn local_sample_fixture_36_pictures_across_6_sheets_if_present() {
    let sample = std::path::Path::new(r"C:\Users\Admin\Downloads\danh-sach-bong-chuyen-7-doi-2026-12-16.xlsx");
    if !sample.exists() {
        return;
    }
    let bytes = std::fs::read(sample).expect("read sample xlsx");
    let opened = ibis_formats::open(bytes).expect("open sample xlsx");
    let mut total_pics = 0usize;
    let mut sheets_with_pics = 0usize;
    for slide in &opened.presentation.slides {
        let count = slide
            .shapes
            .iter()
            .filter(|s| matches!(s.kind, ShapeKind::Picture(_)))
            .inspect(|s| {
                assert!(
                    s.frame.width > 0 && s.frame.height > 0,
                    "Every embedded picture on {:?} must have positive width & height, got {:?}",
                    slide.name,
                    s.frame
                );
            })
            .count();
        if count > 0 {
            sheets_with_pics += 1;
            total_pics += count;
        }
    }
    assert_eq!(total_pics, 36, "Expected all 36 embedded PNG pictures");
    assert_eq!(sheets_with_pics, 6, "Expected pictures across exactly 6 sheets");

    // Round-trip Save -> Reopen preserves all 36 pictures & media bytes!
    let saved = opened.source.save(&opened.presentation, SaveOptions::default()).expect("round-trip save");
    let reopened = ibis_formats::read(&saved).expect("reopen saved");
    let reopened_pics: usize = reopened
        .slides
        .iter()
        .flat_map(|s| &s.shapes)
        .filter(|s| matches!(s.kind, ShapeKind::Picture(_)) && s.frame.width > 0 && s.frame.height > 0)
        .count();
    assert_eq!(reopened_pics, 36, "All 36 pictures with positive frames must survive Save -> Reopen");
}
