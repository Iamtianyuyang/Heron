use super::editor::*;
use super::*;

#[test]
fn sticky_placeholder_leaves_save_shortcuts_to_the_footer() {
    let sticky = CanvasNoteTarget::Sticky {
        id: None,
        serial: 1,
    };
    let link = CanvasNoteTarget::LinkNote {
        link_id: "link".into(),
    };
    assert_eq!(note_placeholder(&sticky), "写下便签…");
    assert_eq!(
        note_placeholder(&link),
        "写下批注（Ctrl+Enter 保存，Esc 取消）"
    );
}

fn note_positions() -> Vec<CanvasNoteGlyphPosition> {
    vec![
        CanvasNoteGlyphPosition {
            byte: 0,
            x: 10.0,
            y: 10.0,
            line_height: 18.0,
        },
        CanvasNoteGlyphPosition {
            byte: 1,
            x: 50.0,
            y: 10.0,
            line_height: 18.0,
        },
        CanvasNoteGlyphPosition {
            byte: 2,
            x: 100.0,
            y: 10.0,
            line_height: 18.0,
        },
        CanvasNoteGlyphPosition {
            byte: 3,
            x: 10.0,
            y: 28.0,
            line_height: 18.0,
        },
        CanvasNoteGlyphPosition {
            byte: 4,
            x: 60.0,
            y: 28.0,
            line_height: 18.0,
        },
    ]
}

#[test]
fn note_selection_is_drawn_per_visual_line() {
    let bounds = Bounds::new(point(px(0.), px(0.)), size(px(300.), px(142.)));
    let quads = canvas_note_selection_quads(&note_positions(), 1..4, bounds, 0.0);
    assert_eq!(quads.len(), 2);
    assert_eq!(f32::from(quads[0].bounds.origin.x), 50.0);
    assert_eq!(f32::from(quads[0].bounds.origin.y), 10.0);
    assert_eq!(f32::from(quads[0].bounds.size.width), 50.0);
    assert_eq!(f32::from(quads[1].bounds.origin.x), 10.0);
    assert_eq!(f32::from(quads[1].bounds.origin.y), 28.0);
    assert_eq!(f32::from(quads[1].bounds.size.width), 50.0);

    let scrolled = canvas_note_selection_quads(&note_positions(), 1..4, bounds, 12.0);
    assert_eq!(f32::from(scrolled[0].bounds.origin.y), -2.0);
    assert_eq!(f32::from(scrolled[1].bounds.origin.y), 16.0);
}

#[test]
fn note_selection_at_wrap_boundary_marks_both_line_edges() {
    let bounds = Bounds::new(point(px(0.), px(0.)), size(px(300.), px(142.)));
    let quads = canvas_note_selection_quads(&note_positions(), 2..3, bounds, 0.0);
    assert_eq!(quads.len(), 2);
    assert_eq!(f32::from(quads[0].bounds.origin.x), 100.0);
    assert_eq!(f32::from(quads[0].bounds.size.width), 4.0);
    assert_eq!(f32::from(quads[1].bounds.origin.x), 10.0);
    assert_eq!(f32::from(quads[1].bounds.size.width), 4.0);
}
