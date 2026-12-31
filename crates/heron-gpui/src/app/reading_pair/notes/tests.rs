use std::fs;

use gpui::TestAppContext;
use heron_domain::links::LINKS_PATH;

use super::*;
use crate::app::reading_pair::anchors::tests::{drag_box, page_loaded};
use crate::app::tests::{click, pump_visual_until, setup_pdf_project};

#[gpui::test]
fn edits_link_notes_without_leaving_the_paper_or_losing_drafts(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let originals = ["src/train.py", "papers/fixture.pdf", LINKS_PATH].map(|name| {
        let path = project.join(name);
        let bytes = fs::read(&path).unwrap();
        (path, bytes)
    });
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    drag_box(view);
    click(view, "desk-connect");
    assert!(view.debug_bounds("desk-pair-inspector").is_none());
    click(view, "desk-toggle-inspector");
    let viewport = view.debug_bounds("pdf-scroll").unwrap();
    click(view, "pair-inspector-edit");
    assert_eq!(view.debug_bounds("pdf-scroll"), Some(viewport));
    let card = view.debug_bounds("desk-note-editor").unwrap();
    assert!(card.is_contained_within(&viewport));
    let frame = app.read_with(&*view, |app, _| app.paper_note_anchor().unwrap().frame);
    assert!(!card.intersects(&frame), "{card:?} covers {frame:?}");
    for selector in ["desk-note-save", "desk-note-cancel"] {
        let action = view.debug_bounds(selector).unwrap();
        assert!(action.is_contained_within(&card));
        assert!(action.top() >= card.bottom() - px(34.));
    }
    view.simulate_input("从倒数第二步采样");
    app.update_in(view, |_, window, _| assert!(!window.is_fullscreen()));
    view.simulate_keystrokes("f11");
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    app.update_in(view, |_, window, _| assert!(window.is_fullscreen()));
    let paper = view.debug_bounds("pdf-page").unwrap();
    let editor = view.debug_bounds("editor-scroll").unwrap();
    let note = view.debug_bounds("desk-note-editor").unwrap();
    assert!(paper.right() <= editor.left() && note.right() <= editor.left());
    assert!(editor.right() <= px(1920.) && note.bottom() <= px(1080.));
    view.simulate_keystrokes("enter");
    view.simulate_input("下一步：检查后验方差。");
    view.simulate_keystrokes("f11");
    view.simulate_resize(size(px(1440.), px(900.)));
    view.run_until_parked();
    app.update_in(view, |_, window, _| assert!(!window.is_fullscreen()));
    click(view, "pdf-next");
    click(view, "desk-more");
    assert!(view.debug_bounds("desk-more-menu").is_none());
    app.update_in(view, |app, _, cx| app.leave_pair(cx));
    view.run_until_parked();
    app.update_in(view, |app, window, cx| {
        assert!(page_loaded(app, 0));
        assert!(!app.on_window_should_close(window, cx));
        app.toggle_canvas_mode_action(cx);
        assert!(!app.canvas.active);
        assert!(app.editing_paper_note());
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 2);
    });
    click(view, "desk-note-save");
    let saved = app.read_with(&*view, |app, _| {
        let link = app.page_links().next().unwrap().1;
        assert_eq!(link.note, "从倒数第二步采样\n下一步：检查后验方差。");
        assert!(!app.editing_paper_note());
        link.clone()
    });
    let label: &'static str = Box::leak(format!("paper-note-{}", saved.id).into_boxed_str());
    let preview = view.debug_bounds(label).unwrap();
    click(view, label);
    let expanded = view.debug_bounds("desk-note-editor").unwrap();
    let anchor = app.read_with(&*view, |app, _| app.paper_note_anchor().unwrap());
    // The pair paper is narrower now, so the expanded editor may no longer
    // fit above the anchored text and placement moves it beside the text
    // instead of over the label. What must hold: the editor replaces the
    // label inside the same note column, stays on the paper, and never covers
    // the text it annotates.
    let paper_view = view.debug_bounds("pdf-scroll").unwrap();
    assert!(
        !expanded.intersects(&anchor.frame),
        "{expanded:?} covers {:?}",
        anchor.frame
    );
    assert!(
        expanded.left() <= preview.right() && expanded.right() >= preview.left(),
        "{expanded:?} left the note column {preview:?}"
    );
    assert!(
        expanded.is_contained_within(&paper_view),
        "{expanded:?} left the paper {paper_view:?}"
    );
    assert!(view.debug_bounds(label).is_none());
    assert!(view
        .debug_bounds("desk-note-save")
        .unwrap()
        .is_contained_within(&expanded));
    view.simulate_keystrokes("ctrl-a");
    view.simulate_input("取消草稿");
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(!app.editing_paper_note());
        assert_eq!(app.page_links().next().unwrap().1, &saved);
    });
    assert_eq!(view.debug_bounds(label), Some(preview));
    click(view, "pair-inspector-edit");
    view.simulate_keystrokes("ctrl-a backspace ctrl-s");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(!app.editing_paper_note());
        assert!(app.page_links().next().unwrap().1.note.is_empty());
    });
    click(view, "btn-undo");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.page_links().next().unwrap().1, &saved)
    });
    click(view, "btn-redo");
    app.read_with(&*view, |app, _| {
        assert!(app.page_links().next().unwrap().1.note.is_empty())
    });
    click(view, "btn-undo");
    app.update_in(view, |app, _, _| {
        app.session.take().unwrap().close().unwrap()
    });

    let (app, view) = cx.add_window_view(move |_, cx| {
        HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx)
    });
    view.simulate_resize(size(px(960.), px(640.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    app.update_in(view, |app, window, cx| {
        assert_eq!(app.page_links().next().unwrap().1, &saved);
        window.focus(&app.editor_focus, cx);
    });
    view.simulate_input("# draft");
    view.simulate_keystrokes("f11");
    app.update_in(view, |_, window, _| assert!(window.is_fullscreen()));
    view.simulate_input(" kept");
    view.simulate_keystrokes("f11");
    app.update_in(view, |_, window, _| assert!(!window.is_fullscreen()));
    view.simulate_keystrokes("shift-left shift-left");
    view.run_until_parked();
    let selection = app.read_with(&*view, |app, _| app.editor.as_ref().unwrap().selection());
    assert!(view.debug_bounds("desk-note-edit").is_none());
    assert!(view.debug_bounds("desk-rewire").is_none());
    assert!(view.debug_bounds("desk-disconnect").is_none());
    click(view, label);
    let note = view.debug_bounds("desk-note-editor").unwrap();
    assert!(note.right() <= view.debug_bounds("editor-scroll").unwrap().left());
    view.simulate_input("未保存");
    click(view, "desk-note-cancel");
    app.read_with(&*view, |app, _| {
        assert!(app.editor.as_ref().unwrap().text().contains("# draft kept"));
        assert_eq!(app.editor.as_ref().unwrap().selection(), selection);
        assert_eq!(app.page_links().next().unwrap().1, &saved);
    });
    for (path, bytes) in originals {
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}

#[gpui::test]
fn note_composition_scroll_and_retry_stay_inside_the_editor(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = crate::app::reading_pair::tests::locked::paired(cx, &fixture);
    drag_box(view);
    click(view, "desk-connect");
    assert!(view.debug_bounds("desk-pair-inspector").is_none());
    click(view, "desk-toggle-inspector");
    click(view, "pair-inspector-edit");
    let small = view.debug_bounds("desk-note-editor").unwrap();
    let page = view.debug_bounds("pdf-page").unwrap();
    let initial = app.read_with(&*view, |app, _| {
        app.session.as_ref().unwrap().state().registry_revision
    });
    let long = "中文批注与换行\n".repeat(24);
    view.simulate_input(&long);
    view.run_until_parked();
    let expanded = view.debug_bounds("desk-note-editor").unwrap();
    let footer = view.debug_bounds("desk-note-footer").unwrap();
    assert!(expanded.size.height > small.size.height);
    assert_eq!(expanded.size.height, px(220.));
    assert!(footer.is_contained_within(&expanded));
    let bottom = app.read_with(&*view, |app, _| {
        assert!(app.canvas.note_max_scroll > 0.);
        assert!(app.canvas.note_scroll_y > 0.);
        let cursor = long.encode_utf16().count();
        let caret = app
            .canvas_note_bounds_for_range(cursor..cursor, app.canvas.note_last_bounds.unwrap())
            .unwrap();
        assert!(caret.bottom() <= footer.top() && caret.top() >= expanded.top());
        app.canvas.note_scroll_y
    });
    view.simulate_event(gpui::ScrollEvent {
        position: expanded.center(),
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(72.))),
        modifiers: gpui::Modifiers::none(),
        touch_phase: gpui::TouchPhase::Moved,
        source: gpui::ScrollSource::Pointer,
    });
    view.run_until_parked();
    assert_eq!(view.debug_bounds("pdf-page").unwrap(), page);
    app.update_in(view, |app, window, cx| {
        assert!(app.canvas.note_scroll_y < bottom);
        app.canvas_note_replace_and_mark_input_range(None, "输入", None, window, cx);
    });
    view.run_until_parked();
    click(view, "desk-note-save");
    view.simulate_keystrokes("ctrl-s");
    app.update_in(view, |app, window, cx| {
        assert!(app.canvas_focus.is_focused(window));
        assert!(app.canvas.note_marked_range.is_some());
        app.canvas_note_unmark_text(window, cx);
    });
    view.simulate_input(&"长".repeat(1500));
    click(view, "desk-note-save");
    app.read_with(&*view, |app, _| {
        assert!(app.canvas.note_edit.as_ref().unwrap().error.is_some());
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            initial
        );
    });
    view.simulate_keystrokes("ctrl-a");
    view.simulate_input("修订后的批注");
    view.run_until_parked();
    assert_eq!(view.debug_bounds("desk-note-editor"), Some(small));
    click(view, "desk-note-save");
    app.read_with(&*view, |app, _| {
        assert!(!app.editing_paper_note());
        assert_eq!(app.page_links().next().unwrap().1.note, "修订后的批注");
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            initial + 1
        );
    });
}
