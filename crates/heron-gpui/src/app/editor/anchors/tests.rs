use super::*;
use crate::app::tests::{click, setup_project};
use gpui::TestAppContext;
use std::fs;

#[test]
fn preserves_monaco_columns_and_blank_lines_at_crlf_boundaries() {
    let mut editor = EditorDocument::from_bytes("🐦加abc\r\n\r\nnext".as_bytes()).unwrap();
    editor
        .set_selection(TextRange {
            start: Position { line: 0, column: 1 },
            end: Position { line: 2, column: 0 },
        })
        .unwrap();
    let anchor = selection_anchor(&editor, "code.py").unwrap();
    assert_eq!((anchor.start, anchor.end), (1, 2));
    assert_eq!((anchor.start_column, anchor.end_column), (Some(3), Some(1)));
    assert_eq!(anchor.snippet, "加abc\n");
    assert_eq!(
        column_position(&editor, 0, 3),
        Some(editor.selection().start)
    );
    assert_eq!(column_position(&editor, 0, 2), None);
    editor
        .set_selection(TextRange::cursor(Position { line: 1, column: 0 }))
        .unwrap();
    assert!(selection_anchor(&editor, "code.py").is_none());
    editor.replace_selection("draft").unwrap();
    assert!(selection_anchor(&editor, "code.py").is_none());
}

#[test]
fn line_starts_match_utf16_round_trips_including_empty_and_final_rows() {
    let editor = EditorDocument::from_bytes("🐦加abc\r\n\r\nnext\r\n".as_bytes()).unwrap();
    for line in 0..editor.len_lines() {
        let origin = editor
            .utf16_offset_at(Position { line, column: 0 })
            .unwrap();
        assert_eq!(
            column_position(&editor, line, 1),
            editor.position_at_utf16(origin)
        );
        assert_eq!(column_position(&editor, line, 0), None);
    }
    assert_eq!(column_position(&editor, editor.len_lines(), 1), None);
}

#[test]
fn whole_line_hashes_full_text_before_truncating_utf8_preview() {
    let source = format!("  {}纸张", "a".repeat(3997));
    let editor = EditorDocument::from_bytes(source.as_bytes()).unwrap();
    let anchor = selection_anchor(&editor, "code.py").unwrap();
    assert_eq!((anchor.start_column, anchor.end_column), (None, None));
    assert_eq!(anchor.snippet, &source[..3999]);
    assert_eq!(
        anchor.hash,
        format!(
            "sha256:{}",
            heron_store::sha256_hex(source.trim().as_bytes())
        )
    );
}

fn resize_anchor(
    start: u32,
    end: u32,
    start_column: Option<u32>,
    end_column: Option<u32>,
) -> CodeAnchor {
    CodeAnchor {
        path: "src/train.py".into(),
        symbol: None,
        language: None,
        start,
        end,
        start_column,
        end_column,
        snippet: String::new(),
        hash: "sha256:test".into(),
    }
}

#[test]
fn code_frame_resize_snaps_to_editor_rows_clamps_one_line_and_preserves_columns() {
    let viewport_top = px(100.);
    let scroll = px(20.);
    let content_top = viewport_top - scroll;
    let rows = [(0, 1), (1, 2), (2, 3), (3, 4), (4, 5)];
    let edge = |row: usize| {
        viewport_top + px(EDITOR_TOP_PADDING + row as f32 * EDITOR_LINE_HEIGHT) - scroll
    };
    let anchor = resize_anchor(2, 4, Some(3), Some(9));
    let range = |top: bool, y: Pixels| {
        snap_code_frame_range(&anchor, top, &rows, 5, content_top, EDITOR_LINE_HEIGHT, y).unwrap()
    };
    let moved_top = range(true, edge(2));
    assert_eq!((moved_top.start, moved_top.end), (3, 4));
    assert_eq!(
        (moved_top.start_column, moved_top.end_column),
        (Some(3), Some(9))
    );
    let shrunk = range(false, edge(2));
    assert_eq!((shrunk.start, shrunk.end), (2, 2));
    assert_eq!((shrunk.start_column, shrunk.end_column), (Some(3), Some(9)));
    let expanded = range(false, edge(4) + px(400.));
    assert_eq!((expanded.start, expanded.end), (2, 5));
    let clamped = range(true, edge(0) - px(400.));
    assert_eq!((clamped.start, clamped.end), (1, 4));
}

#[test]
fn code_frame_resize_maps_wrapped_rows_and_rejects_invalid_ranges() {
    let viewport_top = px(40.);
    let scroll = px(0.);
    let content_top = viewport_top - scroll;
    let wrapped = [(0, 1), (1, 2), (2, 2), (3, 4)];
    let edge = |row: usize| viewport_top + px(EDITOR_TOP_PADDING + row as f32 * EDITOR_LINE_HEIGHT);
    let anchor = resize_anchor(1, 4, None, None);
    let top = snap_code_frame_range(
        &anchor,
        true,
        &wrapped,
        4,
        content_top,
        EDITOR_LINE_HEIGHT,
        edge(2),
    )
    .unwrap();
    assert_eq!((top.start, top.end), (2, 4));
    assert_eq!((top.start_column, top.end_column), (None, None));
    let bottom = snap_code_frame_range(
        &anchor,
        false,
        &wrapped,
        4,
        content_top,
        EDITOR_LINE_HEIGHT,
        edge(4),
    )
    .unwrap();
    assert_eq!((bottom.start, bottom.end), (1, 4));
    let columns = resize_anchor(1, 2, Some(4), Some(8));
    let kept = snap_code_frame_range(
        &columns,
        false,
        &wrapped,
        4,
        content_top,
        EDITOR_LINE_HEIGHT,
        edge(1),
    )
    .unwrap();
    assert_eq!((kept.start, kept.end), (1, 1));
    assert_eq!((kept.start_column, kept.end_column), (Some(4), Some(8)));

    assert!(snap_code_frame_range(
        &resize_anchor(0, 2, None, None),
        true,
        &wrapped,
        4,
        content_top,
        EDITOR_LINE_HEIGHT,
        edge(1),
    )
    .is_none());
    assert!(snap_code_frame_range(
        &resize_anchor(3, 2, None, None),
        false,
        &wrapped,
        4,
        content_top,
        EDITOR_LINE_HEIGHT,
        edge(1),
    )
    .is_none());
    assert!(snap_code_frame_range(
        &resize_anchor(1, 5, None, None),
        false,
        &wrapped,
        4,
        content_top,
        EDITOR_LINE_HEIGHT,
        edge(1),
    )
    .is_none());
    assert!(snap_code_frame_range(
        &anchor,
        false,
        &[],
        4,
        content_top,
        EDITOR_LINE_HEIGHT,
        edge(1),
    )
    .is_none());
}

#[gpui::test]
fn opening_the_inspector_keeps_the_visible_source_row_in_place(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    // One unbreakable token per line: wrap rows follow the pane width, so a
    // narrower source column really adds rows and the reflow check below is
    // not satisfied by word-wrap quantisation.
    let long_line = format!("# {}\n", "x".repeat(2000));
    let source = format!(
        "{}target()\n{}",
        long_line.repeat(32),
        "next()\n".repeat(100)
    );
    fs::write(project.join("src/train.py"), &source).unwrap();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    click(view, "link-lnk_noise");
    click(view, "desk-edit-source");
    // As after a manual connection, the reader already chose their own
    // position. A narrower pane adds wrap rows *above* that position.
    app.update_in(view, |app, _, cx| app.jump_to_source_line(33, cx));
    view.run_until_parked();
    let row = |app: &HeronApp| {
        app.editor_wrap
            .row_for(app.editor_cursor_position().unwrap())
    };
    let top =
        |app: &HeronApp| app.editor_scroll.offset().y + px(row(app) as f32 * EDITOR_LINE_HEIGHT);
    let initial = app.update_in(view, |app, _, cx| {
        app.editor_scroll.set_offset(point(
            px(0.),
            px(160. - row(app) as f32 * EDITOR_LINE_HEIGHT),
        ));
        cx.notify();
        row(app)
    });
    view.run_until_parked();
    for opening in [true, false] {
        click(view, "desk-toggle-inspector");
        view.run_until_parked();
        app.read_with(&*view, |app, _| {
            assert_eq!(
                row(app) > initial,
                opening,
                "new wraps must exercise reflow"
            );
            assert_eq!(top(app), px(160.), "opening={opening}");
        });
    }
}

#[gpui::test]
fn paired_anchor_tracks_shaped_rows_across_wrap_resize_and_scroll(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let prefix = format!("# 🐦 理论 {}", "value = 1234; ".repeat(12));
    let source = format!("{prefix}target()\r\n{}", "next()\r\n".repeat(100));
    fs::write(project.join("src/train.py"), &source).unwrap();
    let (app, cx) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    click(cx, "link-lnk_noise");
    click(cx, "desk-edit-source");
    let anchor = app.update_in(cx, |app, _, cx| {
        app.jump_to_source_line(1, cx);
        let start = prefix.encode_utf16().count();
        app.editor
            .as_mut()
            .unwrap()
            .set_selection_utf16(start..start + 6)
            .unwrap();
        app.active_code_anchor().unwrap()
    });
    assert_eq!(anchor.snippet, "target");
    let mut whole = anchor.clone();
    whole.start_column = None;
    whole.end_column = None;
    for (width, height) in [(1440., 900.), (960., 640.)] {
        cx.simulate_resize(size(px(width), px(height)));
        cx.run_until_parked();
        let viewport = cx.debug_bounds("editor-scroll").unwrap();
        app.read_with(&*cx, |app, _| {
            let bounds = app.visible_code_bounds(&anchor).unwrap();
            let line = app.visible_code_bounds(&whole).unwrap();
            assert_eq!(line.intersect(&bounds), bounds);
            assert!(line.top() < bounds.top());
            assert!(bounds.top() >= viewport.top() + px(EDITOR_LINE_HEIGHT));
            assert_eq!(bounds.intersect(&viewport), bounds);
            let hit = app
                .editor_position_for_window_point(bounds.center())
                .unwrap();
            let selection = app.editor.as_ref().unwrap().selection();
            assert!((selection.start..selection.end).contains(&hit));
            let mut unrelated = anchor.clone();
            unrelated.path = "other.py".into();
            assert!(app.visible_code_bounds(&unrelated).is_none());
        });
    }
    for (line, visible) in [(98, false), (1, true)] {
        app.update_in(cx, |app, _, cx| app.jump_to_source_line(line, cx));
        cx.run_until_parked();
        app.read_with(&*cx, |app, _| {
            assert_eq!(app.visible_code_bounds(&anchor).is_some(), visible);
            assert_eq!(app.visible_code_bounds(&whole).is_some(), visible);
        });
    }
    assert_eq!(
        fs::read_to_string(fixture.project.join("src/train.py")).unwrap(),
        source
    );
}
