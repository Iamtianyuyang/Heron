use super::*;
use gpui::{div, prelude::*, size, Entity, TestAppContext};
use gpui_component::input::{Editor, EditorState};

#[test]
fn utf16_coordinates_preserve_empty_rows_and_exclude_surrogate_and_crlf_interiors() {
    let editor = EditorDocument::from_bytes("中😀文\r\n\r\n尾\n".as_bytes()).unwrap();
    let valid = [
        (1, 1, 0),
        (1, 2, 1),
        (1, 4, 2),
        (1, 5, 3),
        (2, 1, 0),
        (3, 2, 1),
        (4, 1, 0),
    ];
    for (line, column, scalar) in valid {
        let position = resolve(&editor, line, column).unwrap();
        assert_eq!(position.column, scalar);
        assert_eq!(coordinates(&editor, position), Some((line, column)));
    }
    for (line, column) in [
        (0, 1),
        (1, 0),
        (1, 3),
        (1, 6),
        (1, 7),
        (2, 2),
        (5, 1),
        (1, u32::MAX),
    ] {
        assert_eq!(resolve(&editor, line, column), None);
    }
}

#[test]
fn whitespace_offsets_follow_line_height_without_clamping_unrepresentable_points() {
    let mut caret = Caret {
        position: Position::default(),
        center: point(px(100.), px(80.)),
        height: px(20.),
    };
    assert_eq!(
        displaced(&caret, 3000, -250),
        Some(point(px(160.), px(75.)))
    );
    caret.height = px(32.);
    assert_eq!(
        displaced(&caret, 3000, -250),
        Some(point(px(196.), px(72.)))
    );
    for sign in [-1, 1] {
        assert!(displaced(&caret, sign * 1_024_000, sign * 1024).is_some());
        assert!(displaced(&caret, sign * 1_024_001, 0).is_none());
        assert!(displaced(&caret, 0, sign * 1025).is_none());
    }
}

struct EditorView(Entity<EditorState>);

impl Render for EditorView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(Editor::new(&self.0).h(gpui::relative(1.)))
    }
}

#[gpui::test]
fn component_excludes_gutter_scrollbar_and_stale_wrapped_rows(cx: &mut TestAppContext) {
    let content = format!(
        "中😀文\r\n\r\n{}\r\n{}",
        "word ".repeat(50),
        "line\r\n".repeat(150)
    );
    let editor = EditorDocument::from_bytes(content.as_bytes()).unwrap();
    cx.update(gpui_component::init);
    let (view, window) = cx.add_window_view(|window, cx| {
        EditorView(cx.new(|cx| {
            EditorState::new(window, cx)
                .line_number(true)
                .soft_wrap(true)
                .default_value(editor.lf_text())
        }))
    });
    window.simulate_resize(size(px(420.), px(780.)));
    window.run_until_parked();
    let entity = view.read_with(&*window, |view, _| view.0.clone());
    let layout = entity.read_with(&*window, |state, _| {
        let layout = ComponentLayout::measure(state).unwrap();
        let viewport = state.input_bounds();
        let middle = viewport.center().y;
        assert!(!layout.accepts(point(viewport.left() + px(1.), middle)));
        assert!(!layout.accepts(point(viewport.right() - px(1.), middle)));
        for (line, column) in [(1, 4), (1, 5), (2, 1)] {
            let position = resolve(&editor, line, column).unwrap();
            let pin = layout
                .caret(state, &editor, Location::Pin(position))
                .unwrap();
            let hit = layout
                .caret(state, &editor, Location::Hit(pin.center))
                .unwrap();
            assert_eq!(hit.position, position);
        }
        let wrapped = state.row_bounds(2).unwrap();
        let height = state.line_height().unwrap();
        assert!(wrapped.size.height > height);
        let second = point(wrapped.center().x, wrapped.top() + height * 1.5);
        let hit = layout.caret(state, &editor, Location::Hit(second)).unwrap();
        assert_eq!(hit.position.line, 2);
        assert!(hit.position.column > 0);
        assert!((hit.center.y - second.y).abs() < px(0.1));
        layout
    });
    entity.update(window, |state, cx| {
        state.set_scroll_offset(point(px(0.), px(-220.)), cx);
    });
    window.run_until_parked();
    entity.read_with(&*window, |state, _| {
        let stale = Location::Hit(state.input_bounds().center());
        assert!(layout.caret(state, &editor, stale).is_none());
    });
}
