use super::*;
use heron_app::StrokeMode;

fn wait_for_stroke(view: &mut VisualTestContext, app: &Entity<HeronApp>) {
    pump_visual_until(view, app, |app| {
        !app.session.as_ref().unwrap().preferences_pending()
    });
}

#[gpui::test]
fn rapid_mode_changes_block_close_and_project_switch_until_last_choice_is_saved(
    cx: &mut TestAppContext,
) {
    let fixture = setup_pdf_project(false);
    let other = setup_pdf_project(false);
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    app.update_in(view, |app, window, cx| {
        let key = app.session.as_ref().unwrap().project_key().to_owned();
        for mode in [StrokeMode::Hidden, StrokeMode::Focus, StrokeMode::All] {
            app.save_stroke(mode, cx);
            assert_eq!(app.session.as_ref().unwrap().stroke_mode(), mode);
            assert!(app.session.as_ref().unwrap().preferences_pending());
        }
        assert!(!app.on_window_should_close(window, cx));
        app.load_project(other.project.clone(), cx);
        assert_eq!(app.session.as_ref().unwrap().project_key(), key);
    });
    wait_for_stroke(view, &app);
    app.update_in(view, |app, _, cx| {
        app.load_project(other.project.clone(), cx);
        assert_eq!(
            app.session.as_ref().unwrap().stroke_mode(),
            StrokeMode::Auto
        );
        app.load_project(fixture.project.clone(), cx);
        assert_eq!(app.session.as_ref().unwrap().stroke_mode(), StrokeMode::All);
    });
}

#[gpui::test]
fn leaving_the_visible_source_range_does_not_reselect_or_realign(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let path = project.join("src/train.py");
    let source = fs::read_to_string(&path).unwrap();
    fs::write(path, source + &"# note\n".repeat(180)).unwrap();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    drag_box(view);
    click(view, "desk-connect");
    let (selected, page, initial) = app.read_with(&*view, |app, _| {
        (
            app.selected_link.clone(),
            app.paired_pdf_scroll().unwrap().offset(),
            revision(app),
        )
    });
    for (offset, visible) in [(-1190., false), (0., true)] {
        app.update_in(view, |app, _, cx| {
            app.editor_scroll.set_offset(at(0., offset));
            cx.notify();
        });
        view.run_until_parked();
        for choice in ["desk-lines-focus", "desk-lines-hidden", "desk-lines-auto"] {
            click(view, "desk-lines");
            click(view, choice);
            wait_for_stroke(view, &app);
            app.read_with(&*view, |app, _| {
                assert_eq!(app.selected_link, selected);
                assert_eq!(app.paired_pdf_scroll().unwrap().offset(), page);
                assert_eq!(app.editor_scroll.offset(), at(0., offset));
                assert_eq!(revision(app), initial);
                let link = app.page_links().next().unwrap().1;
                assert_eq!(app.visible_code_bounds(&link.code).is_some(), visible);
            });
        }
    }
}

#[gpui::test]
fn choosing_line_visibility_keeps_the_page_controls_and_note_keyboard(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    drag_box(view);
    click(view, "desk-connect");
    let original = app.read_with(&*view, |app, _| (app.selected_link.clone(), revision(app)));
    for (width, height) in [(1920., 1080.), (960., 640.)] {
        view.simulate_resize(size(px(width), px(height)));
        view.run_until_parked();
        let prev = view.debug_bounds("pdf-prev").unwrap();
        let next = view.debug_bounds("pdf-next").unwrap();
        let indicator = view.debug_bounds("pdf-page-indicator").unwrap();
        assert!(prev.right() <= indicator.left() && indicator.right() <= next.left());
        let bar = view.debug_bounds("desk-top-bar").unwrap();
        // 缩放与连线显示方式都收在「⋯」里；常驻行只留页码与模式分段。
        assert!(view.debug_bounds("pdf-zoom-in").is_none());
        assert!(view.debug_bounds("desk-lines").is_none());
        let page = view.debug_bounds("pdf-page").unwrap();
        for (mode, button) in [
            (StrokeMode::Hidden, "desk-lines-hidden"),
            (StrokeMode::Focus, "desk-lines-focus"),
            (StrokeMode::Auto, "desk-lines-auto"),
            (StrokeMode::All, "desk-lines-all"),
        ] {
            click(view, "desk-more");
            let menu = view.debug_bounds("desk-more-menu").unwrap();
            let options = view.debug_bounds("desk-lines").unwrap();
            assert!(menu.contains(&options.center()));
            let zoom = view.debug_bounds("pdf-zoom-in").unwrap();
            assert!(menu.contains(&zoom.center()));
            click(view, "desk-lines");
            assert!(view.debug_bounds("desk-more-menu").is_none());
            let choice = view.debug_bounds(button).unwrap();
            assert!(choice.top() > bar.bottom());
            assert!(choice.left() >= bar.left() && choice.right() <= bar.right());
            assert_eq!(view.debug_bounds("pdf-page").unwrap(), page);
            click(view, button);
            app.read_with(&*view, |app, _| {
                assert_eq!(app.session.as_ref().unwrap().stroke_mode(), mode);
                assert_eq!((app.selected_link.clone(), revision(app)), original);
            });
        }
    }
    click(view, "desk-lines");
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-density-menu").is_none());
    click(view, "desk-note-edit");
    view.simulate_input("原文");
    // 批注有未保存内容时「⋯」被 `guard_paper_note` 挡住：菜单不打开，
    // 也不会把焦点从批注输入框拿走，接着输入的字仍然进同一条批注。
    click(view, "desk-more");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-more-menu").is_none());
    assert!(view.debug_bounds("desk-lines").is_none());
    view.simulate_input("批注");
    wait_for_stroke(view, &app);
    click(view, "desk-note-save");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.page_links().next().unwrap().1.note, "原文批注");
        assert_eq!(revision(app), original.1 + 1);
    });
}
