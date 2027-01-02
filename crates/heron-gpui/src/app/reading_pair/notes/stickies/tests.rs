use super::*;
use crate::app::reading_pair::tests::locked::{paired, with_busy_writer};
use crate::app::tests::{click, pump_visual_until, setup_pdf_project};
use gpui::{Modifiers, TestAppContext, VisualTestContext};

mod bounce;
mod cards;
mod context;

fn source_point(view: &mut VisualTestContext) -> Point<Pixels> {
    view.debug_bounds("editor-scroll").unwrap().origin
        + point(px(240.), px(EDITOR_TOP_PADDING + 2.5 * EDITOR_LINE_HEIGHT))
}

fn place(view: &mut VisualTestContext, at: Point<Pixels>) {
    click(view, "desk-place-note");
    view.simulate_click(at, Modifiers::none());
    view.run_until_parked();
    assert!(view.debug_bounds("desk-note-editor").is_some());
}

fn saved(app: &Entity<HeronApp>, view: &VisualTestContext) -> StickyNote {
    app.read_with(view, |app, _| {
        let session = app.session.as_ref().unwrap();
        assert!(!app.sticky_pending());
        assert_eq!(session.stickies().len(), 1);
        session.stickies()[0].clone()
    })
}

fn selection(app: &HeronApp) -> (TextRange, Option<String>, Option<String>, Option<String>) {
    (
        app.editor.as_ref().unwrap().selection(),
        app.selected_region.clone(),
        app.selected_link.clone(),
        app.selected_code_id().map(str::to_owned),
    )
}

#[gpui::test]
fn escape_on_dirty_sticky_asks_before_discarding_and_keeps_the_draft(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    view.simulate_keystrokes("shift-right");
    let source = source_point(view);
    place(view, source);
    view.simulate_input("还没保存的想法");
    view.simulate_keystrokes("escape");
    app.read_with(&*view, |app, _| {
        let edit = app
            .canvas
            .note_edit
            .as_ref()
            .expect("first Escape keeps the dirty sticky open");
        assert_eq!(edit.text, "还没保存的想法");
        assert!(edit.confirm_cancel);
        assert!(app.status.message.contains("还没有保存"));
        assert!(app.session.as_ref().unwrap().stickies().is_empty());
    });
    view.simulate_keystrokes("escape");
    app.read_with(&*view, |app, _| {
        assert!(app.canvas.note_edit.is_none());
        assert!(app.session.as_ref().unwrap().stickies().is_empty());
    });
    app.update_in(view, |app, _, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn sticky_crosses_panes_with_one_identity_and_independent_history(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, paper) = paired(cx, &fixture);
    view.simulate_keystrokes("shift-right");
    let initial = app.read_with(&*view, |app, _| selection(app));
    assert_ne!(initial.0.start, initial.0.end);
    let source = source_point(view);
    place(view, source);
    let card = view.debug_bounds("desk-note-editor").unwrap();
    assert!(view
        .debug_bounds("editor-scroll")
        .unwrap()
        .contains(&card.center()));
    view.simulate_input("无关联便签");
    click(view, "desk-note-save");
    let created = saved(&app, view);
    assert!(matches!(
        created.anchor,
        StickyAnchor::Source { line: 3, .. }
    ));
    assert_eq!(created.body, "无关联便签");
    click(view, "desk-source-note-pin");
    view.simulate_keystrokes("ctrl-a");
    view.simulate_input("横跨两栏");
    view.simulate_keystrokes("ctrl-s");
    view.run_until_parked();
    let edited = saved(&app, view);
    assert_eq!(edited.id, created.id);
    assert_eq!(edited.body, "横跨两栏");
    for cancel in [true, false] {
        let grip = view.debug_bounds("desk-note-grip").unwrap().center();
        view.simulate_mouse_down(grip, MouseButton::Left, Modifiers::none());
        view.run_until_parked();
        view.simulate_mouse_move(paper, Some(MouseButton::Left), Modifiers::none());
        view.run_until_parked();
        if cancel {
            view.simulate_keystrokes("escape");
        }
        view.simulate_mouse_up(paper, MouseButton::Left, Modifiers::none());
        view.run_until_parked();
        if cancel {
            assert_eq!(saved(&app, view), edited);
        }
    }
    let moved = saved(&app, view);
    assert_eq!(moved.id, edited.id);
    assert_eq!(moved.body, edited.body);
    let count = app.read_with(&*view, |app, _| {
        app.document
            .as_ref()
            .unwrap()
            .pdf
            .as_ref()
            .unwrap()
            .document
            .page_count()
    });
    let StickyAnchor::Paper {
        page, page_count, ..
    } = &moved.anchor
    else {
        panic!("move did not reach the paper");
    };
    assert_eq!(*page, 1);
    assert_eq!(*page_count as usize, count);
    assert!(view.debug_bounds("desk-paper-note-pin").is_some());
    click(view, "btn-undo");
    assert_eq!(saved(&app, view), edited);
    click(view, "btn-redo");
    assert_eq!(saved(&app, view), moved);
    if view.debug_bounds("desk-pair-inspector").is_none() {
        click(view, "desk-toggle-inspector");
    }
    click(view, "desk-sticky-delete");
    app.read_with(&*view, |app, _| {
        assert!(app.session.as_ref().unwrap().stickies().is_empty())
    });
    click(view, "btn-undo");
    assert_eq!(saved(&app, view), moved);
    app.update_in(view, |app, _, _| {
        assert_eq!(selection(app), initial);
        app.session.take().unwrap().close().unwrap();
    });
    let (restored, view) = cx.add_window_view(move |_, cx| {
        HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx)
    });
    view.simulate_resize(size(px(1920.), px(1080.)));
    pump_visual_until(view, &restored, |app| {
        crate::app::reading_pair::page_loaded(app, 0)
    });
    assert!(view.debug_bounds("editor-scroll").is_some());
    restored.read_with(&*view, |app, _| {
        assert_eq!(app.reading_pair.as_ref().unwrap().path, "src/train.py");
    });
    assert_eq!(saved(&restored, view), moved);
    assert!(view.debug_bounds("desk-paper-note-pin").is_some());
}

#[gpui::test]
fn paper_sticky_is_live_in_reading_only_mode_across_restarts(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, paper) = paired(cx, &fixture);
    place(view, paper);
    view.simulate_input("论文便签");
    click(view, "desk-note-save");
    let original = saved(&app, view);
    click(view, "desk-return");
    assert!(view.debug_bounds("editor-scroll").is_none());
    assert!(view.debug_bounds("desk-paper-note-pin").is_some());
    pump_visual_until(view, &app, |app| {
        !app.reading_write_pending() && !app.session.as_ref().unwrap().preferences_pending()
    });
    app.update_in(view, |app, _, _| {
        app.session.take().unwrap().close().unwrap()
    });
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    pump_visual_until(view, &app, |app| {
        crate::app::reading_pair::page_loaded(app, 0)
    });
    assert!(view.debug_bounds("editor-scroll").is_none());
    assert!(view.debug_bounds("desk-paper-note-pin").is_some());
    assert_eq!(saved(&app, view), original);
    click(view, "desk-paper-note-pin");
    view.simulate_keystrokes("ctrl-a");
    view.simulate_input("读者修订");
    click(view, "desk-note-save");
    let edited = saved(&app, view);
    assert_eq!(edited.id, original.id);
    assert_eq!(edited.anchor, original.anchor);
    assert_eq!(edited.body, "读者修订");
    click(view, "desk-sticky-delete");
    app.read_with(&*view, |app, _| {
        assert!(app.session.as_ref().unwrap().stickies().is_empty())
    });
    let at = view.debug_bounds("pdf-page").unwrap().origin + point(px(120.), px(95.));
    place(view, at);
    view.simulate_input("只读视图新便签");
    view.simulate_keystrokes("ctrl-s");
    view.run_until_parked();
    assert_eq!(saved(&app, view).body, "只读视图新便签");
    assert!(view.debug_bounds("editor-scroll").is_none());
}

#[gpui::test]
fn a_second_save_during_create_preserves_later_input_without_duplicate(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, paper) = paired(cx, &fixture);
    place(view, paper);
    view.simulate_input("已提交");
    app.update_in(view, |app, window, cx| {
        app.commit_canvas_note_edit(Some(window), cx);
        assert!(app.sticky_pending());
        app.canvas_note_replace_input_range(None, " · 继续输入", window, cx);
        app.commit_canvas_note_edit(Some(window), cx);
        app.cancel_canvas_note_edit(Some(window), cx);
        assert!(app.sticky_pending());
    });
    pump_visual_until(view, &app, |app| !app.sticky_pending());
    let created = saved(&app, view);
    assert_eq!(created.body, "已提交");
    app.read_with(&*view, |app, _| {
        let edit = app.canvas.note_edit.as_ref().unwrap();
        assert_eq!(edit.original, created.body);
        assert_eq!(edit.text, "已提交 · 继续输入");
        assert!(edit.is_dirty());
    });
    click(view, "desk-note-save");
    let edited = saved(&app, view);
    assert_eq!(edited.id, created.id);
    assert_eq!(edited.body, "已提交 · 继续输入");
    assert!(view.debug_bounds("desk-note-editor").is_none());
}

#[gpui::test]
fn invalid_and_busy_sticky_save_keep_the_single_editor_for_retry(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, paper) = paired(cx, &fixture);
    place(view, paper);
    for body in ["  ".to_owned(), "长".repeat(1366)] {
        view.simulate_keystrokes("ctrl-a");
        view.simulate_input(&body);
        click(view, "desk-note-save");
        app.read_with(&*view, |app, _| {
            let edit = app.canvas.note_edit.as_ref().unwrap();
            assert_eq!(edit.text, body);
            assert!(edit.error.is_some());
            assert!(app.session.as_ref().unwrap().stickies().is_empty());
        });
    }
    view.simulate_keystrokes("ctrl-a");
    view.simulate_input("保留原稿");
    let (_, before) = with_busy_writer(&fixture, view, &app, |view, _| {
        click(view, "desk-note-save")
    });
    app.read_with(&*view, |app, _| {
        let edit = app.canvas.note_edit.as_ref().unwrap();
        assert_eq!(edit.text, "保留原稿");
        assert!(edit.error.is_some());
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            before
        );
    });
    click(view, "desk-note-save");
    assert_eq!(saved(&app, view).body, "保留原稿");
    app.read_with(&*view, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            before + 1
        )
    });
    assert!(view.debug_bounds("desk-note-editor").is_none());
}

#[gpui::test]
fn escape_resize_and_unverified_source_do_not_place_or_clear_selection(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, paper) = paired(cx, &fixture);
    click(view, "desk-place-note");
    view.simulate_keystrokes("escape");
    app.read_with(&*view, |app, _| assert!(!app.sticky_hit_needed()));
    click(view, "desk-place-note");
    view.simulate_mouse_down(paper, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| assert!(app.sticky_pressed()));
    view.simulate_resize(size(px(1600.), px(900.)));
    view.simulate_mouse_up(paper, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    assert!(view.debug_bounds("desk-note-editor").is_none());
    view.simulate_input("draft");
    view.simulate_keystrokes("shift-left");
    let initial = app.read_with(&*view, |app, _| selection(app));
    assert_ne!(initial.0.start, initial.0.end);
    let source = source_point(view);
    click(view, "desk-place-note");
    view.simulate_click(source, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app.editor.as_ref().unwrap().dirty());
        assert_eq!(selection(app), initial);
        assert!(app.canvas.note_edit.is_none());
        assert!(!app.sticky_hit_needed());
        assert!(app.session.as_ref().unwrap().stickies().is_empty());
    });
}

#[gpui::test]
fn source_edit_marks_sticky_for_review_until_clean_again(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let source = source_point(view);
    place(view, source);
    view.simulate_input("source");
    click(view, "desk-note-save");
    pump_visual_until(view, &app, |app| !app.sticky_pending());
    let original = saved(&app, view);
    if view.debug_bounds("desk-pair-inspector").is_none() {
        click(view, "desk-toggle-inspector");
    }
    view.simulate_input("draft");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-source-note-pin").is_none());
    assert!(view.debug_bounds("desk-sticky-review").is_some());
    assert!(view.debug_bounds("desk-sticky-delete").is_none());
    view.simulate_keystrokes("ctrl-z");
    view.run_until_parked();
    assert_eq!(saved(&app, view), original);
    assert!(view.debug_bounds("desk-source-note-pin").is_some());
    assert!(view.debug_bounds("desk-sticky-review").is_none());
}
