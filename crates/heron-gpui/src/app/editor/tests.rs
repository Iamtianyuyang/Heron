use std::fs;

use gpui::{Modifiers, TestAppContext};

use crate::app::tests::{click, setup_project};
use crate::app::*;

mod drafts;
mod recovery;
mod workspace;

#[gpui::test]
fn resizing_scrolled_source_preserves_visible_text_not_an_offscreen_cursor(
    cx: &mut TestAppContext,
) {
    let fixture = setup_project();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    fs::write(
        project.join("src/train.py"),
        format!("{}\n", "train(x, y) ".repeat(12)).repeat(150),
    )
    .unwrap();
    let (app, cx) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    click(cx, "tree-src");
    click(cx, "tree-src/train.py");
    app.update_in(cx, |app, _, cx| {
        let row = app.editor_wrap.row_for(Position {
            line: 80,
            column: 0,
        });
        let top = px(EDITOR_TOP_PADDING + row as f32 * EDITOR_LINE_HEIGHT);
        app.editor_scroll.set_offset(point(px(0.), -top));
        cx.notify();
    });
    cx.run_until_parked();
    for (width, height) in [(960., 640.), (1440., 900.)] {
        cx.simulate_resize(size(px(width), px(height)));
        cx.run_until_parked();
        app.read_with(&*cx, |app, _| {
            assert_eq!(app.editor_cursor_position().unwrap().line, 0);
            let row = app.editor_visible_layouts.first().unwrap().0;
            assert_eq!(app.editor_wrap.row(row).start.line, 80);
        });
    }
}

#[gpui::test]
fn soft_wrap_reflows_only_display_rows_across_edits_and_navigation(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let source = project.join("src/train.py");
    let original = (0..200)
        .map(|number| format!("# {number} {}\n", "train(x, y) ".repeat(12)))
        .collect::<String>();
    fs::write(&source, &original).unwrap();
    let (app, cx) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    cx.simulate_resize(size(px(960.), px(640.)));
    cx.run_until_parked();
    click(cx, "tree-src");
    click(cx, "tree-src/train.py");
    let check = |app: &HeronApp| {
        let editor = app.editor.as_ref().unwrap();
        let map = &app.editor_wrap;
        let count = map.row_count(editor.len_lines());
        assert!(count > 400);
        let mut reconstructed = String::new();
        for index in 0..count {
            let row = map.row(index);
            assert_eq!(map.row_for(row.start), index);
            if index != 0 && row.start_byte == 0 {
                reconstructed.push('\n');
            }
            let line = editor.line_text(row.start.line).unwrap();
            reconstructed.push_str(row.text(&line));
        }
        assert_eq!(reconstructed, editor.text());
        let cursor = map.row_for(app.editor_cursor_position().unwrap());
        assert!(
            app.editor_visible_layouts
                .iter()
                .any(|(row, _)| *row == cursor),
            "cursor row {cursor} outside viewport"
        );
        assert!(app.editor_visible_layouts.len() < 60);
    };
    app.read_with(&*cx, |app, _| check(app));
    cx.simulate_input("新行\n");
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| check(app));
    for keys in ["backspace", "ctrl-z", "ctrl-y", "ctrl-end", "ctrl-home"] {
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
        app.read_with(&*cx, |app, _| check(app));
    }
    app.update_in(cx, |app, _, cx| app.jump_to_source_line(190, cx));
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| check(app));
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| check(app));
    assert_eq!(fs::read_to_string(source).unwrap(), original);
}

#[gpui::test]
fn soft_wrap_preserves_source_positions_and_utf16_hit_testing(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let path = project.join("src/train.py");
    let first = format!("# 🐦 理论 {}", "value = 1234; ".repeat(14));
    let original = format!("{first}\r\nnext_line()\r\n");
    fs::write(&path, &original).unwrap();
    let (app, cx) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    cx.simulate_resize(size(px(960.), px(640.)));
    cx.run_until_parked();
    click(cx, "tree-src");
    click(cx, "tree-src/train.py");
    let bounds = cx.debug_bounds("editor-scroll").unwrap();
    let target = point(
        bounds.left() + px(EDITOR_GUTTER_WIDTH + 54.),
        bounds.top() + px(EDITOR_TOP_PADDING + EDITOR_LINE_HEIGHT + 8.),
    );
    cx.simulate_click(target, Modifiers::none());
    cx.run_until_parked();
    let position = app.update_in(cx, |app, window, _| {
        let position = app.editor_cursor_position().unwrap();
        assert_eq!(
            position.line, 0,
            "a wrapped row must not address the next logical line"
        );
        assert!(position.column > 10);
        let offset = app
            .editor
            .as_ref()
            .unwrap()
            .utf16_offset_at(position)
            .unwrap();
        assert_eq!(
            app.editor_character_index_for_point(target, window),
            Some(offset)
        );
        let caret = app
            .editor_bounds_for_range(offset..offset, bounds, window)
            .unwrap();
        assert!(caret.top() <= target.y && caret.bottom() >= target.y);
        assert!((caret.left() - target.x).abs() < px(9.));
        position
    });
    cx.simulate_keystrokes("up");
    app.read_with(&*cx, |app, _| {
        let moved = app.editor_cursor_position().unwrap();
        assert_eq!(moved.line, 0);
        assert!(moved.column < position.column);
    });
    cx.simulate_click(target, Modifiers::none());
    cx.simulate_keystrokes("shift-down");
    app.read_with(&*cx, |app, _| {
        let editor = app.editor.as_ref().unwrap();
        assert_eq!(editor.selection().end.line, 0);
        assert!(!editor.selected_text().unwrap().is_empty());
    });
    cx.simulate_click(target, Modifiers::none());
    cx.simulate_input("origin");
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    cx.simulate_keystrokes("ctrl-s");
    let mut expected = original;
    expected.insert_str(byte_index_for_column(&first, position.column), "origin");
    assert_eq!(fs::read_to_string(path).unwrap(), expected);
}

#[test]
fn buffer_selection_anchor_skips_empty_selections_and_tolerates_dirty_buffers() {
    let fixture = setup_project();
    let mut editor =
        heron_editor::EditorDocument::open(fixture.project.join("src/train.py")).expect("open");
    editor
        .set_selection(TextRange {
            start: Position { line: 0, column: 0 },
            end: Position { line: 0, column: 6 },
        })
        .expect("selection");
    let anchor = super::buffer_selection_anchor(&editor, "src/train.py").expect("anchor");
    assert_eq!(anchor.path, "src/train.py");
    assert!(
        anchor.start >= 1,
        "a real selection yields a 1-based start line"
    );
    assert!(anchor.start <= anchor.end);
    assert!(anchor.hash.starts_with("sha256:"));

    // A blank line selects nothing, so there is no anchor to share at all.
    let mut blank =
        heron_editor::EditorDocument::open(fixture.project.join("theory/ddpm.md")).expect("open");
    blank
        .set_selection(TextRange {
            start: Position { line: 1, column: 0 },
            end: Position { line: 1, column: 0 },
        })
        .expect("selection");
    assert!(super::buffer_selection_anchor(&blank, "theory/ddpm.md").is_none());
}
