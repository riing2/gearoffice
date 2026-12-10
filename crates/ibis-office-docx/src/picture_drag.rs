//! Commit an inline image drag as one undoable set of standard DOCX anchor edits.
use ibis_doc_model::{FlowCommand, FlowPos, FloatingAnchor, PictureWrapType};

pub(crate) fn float_at(at: FlowPos, x: i64, y: i64) -> Vec<FlowCommand> {
    vec![
        FlowCommand::SetPictureWrap { at, wrap: PictureWrapType::InFrontOfText },
        FlowCommand::SetPictureFloating { at, anchor: Some(FloatingAnchor {
            relative_h: "page".into(), relative_v: "page".into(),
            offset_x: x, offset_y: y, wrap: "none".into(), behind_doc: false,
            layout_in_cell: false, ..Default::default()
        }) },
        FlowCommand::SetShapeGeometry { at, size: None, offset: Some((x, y)) },
    ]
}
