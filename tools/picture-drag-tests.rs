#[path = "../crates/ibis-office-docx/src/picture_drag.rs"]
mod production;
use ibis_doc_model::*;

#[test]
fn dragging_preserves_picture_and_supports_undo() {
    let at = FlowPos::new(1, 0);
    let mut doc = FlowDocument { body: vec![Block::Paragraph(FlowParagraph { id: 1, ..Default::default() })], ..Default::default() };
    flow_command::apply_to(&mut doc, FlowCommand::InsertPicture { at, media: MediaId(42), size: EmuSize::new(1270000, 635000) }).unwrap();
    let before = doc.clone();
    let mut undo = vec![];
    for command in production::float_at(at, 2540000, 1270000) { undo.push(flow_command::apply_to(&mut doc, command).unwrap()); }
    let p = flow_command::paragraph(&doc, 1).unwrap();
    let FlowRunKind::Shape(shape) = &p.runs[0].kind else { panic!("Picture must float after dragging") };
    let anchor = shape.floating.as_ref().unwrap();
    assert_eq!((anchor.relative_h.as_str(), anchor.relative_v.as_str()), ("page", "page"));
    assert_eq!((anchor.offset_x, anchor.offset_y), (2540000, 1270000));
    assert_eq!((shape.frame.width, shape.frame.height), (1270000, 635000));
    assert!(matches!(&shape.kind, ShapeKind::Picture(pic) if pic.media == MediaId(42)));
    for command in undo.into_iter().rev() { flow_command::apply_to(&mut doc, command).unwrap(); }
    // Shape IDs are monotonic; compare restored content rather than the ID allocator.
    assert_eq!(doc.body, before.body);
}
