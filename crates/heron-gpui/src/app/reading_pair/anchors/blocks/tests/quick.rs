use super::*;
use gpui::MouseMoveEvent;

mod writer;

#[gpui::test]
fn quick_links_keep_the_draft_and_selection_after_external_changes(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let source = project.join("src/train.py");
    let original = fs::read_to_string(&source).unwrap();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    app.update_in(view, |app, _, cx| {
        app.editor
            .as_mut()
            .unwrap()
            .set_selection(TextRange {
                start: Position { line: 9, column: 4 },
                end: Position {
                    line: 9,
                    column: 16,
                },
            })
            .unwrap();
        cx.notify();
    });
    view.run_until_parked();
    let (variable, selected, selection, file) = app.read_with(&*view, |app, _| {
        let (_, layout) = app
            .editor_visible_layouts
            .iter()
            .find(|(row, _)| *row == 9)
            .unwrap();
        let offset = layout.x_for_index(layout.text.find("model").unwrap());
        let mut pointer = source_line(app, 10);
        pointer.x = app.editor_scroll.bounds().left() + px(EDITOR_GUTTER_WIDTH + 3.) + offset;
        (
            pointer,
            (app.selected_region.clone(), app.selected_link.clone()),
            app.editor.as_ref().unwrap().selection(),
            app.session.as_ref().unwrap().registry().file.clone(),
        )
    });
    drag_box(view);
    fs::write(&source, original.replace("model", "other")).unwrap();
    for parameter in [false, true] {
        if parameter {
            click(view, "desk-parameter");
            view.simulate_click(variable, Modifiers::none());
        } else {
            click(view, "desk-connect");
        }
        wait_saved(view, &app);
        app.read_with(&*view, |app, _| {
            assert_eq!(revision(app), 1, "stale source must not create a link");
            assert_eq!(app.session.as_ref().unwrap().registry().file, file);
            assert_eq!(app.selected_region, selected.0);
            assert_eq!(app.selected_link, selected.1);
            assert_eq!(app.editor.as_ref().unwrap().selection(), selection);
            assert_eq!(app.picking_parameter(), parameter);
            assert!(
                app.status.message.contains("已变化"),
                "{}",
                app.status.message
            );
        });
        assert!(view.debug_bounds("desk-cancel").is_some());
    }
    fs::write(&source, original).unwrap();
    view.simulate_click(variable, Modifiers::none());
    wait_saved(view, &app);
    app.update_in(view, |app, _, cx| {
        assert_eq!(revision(app), 2, "{}", app.status.message);
        let (_, link, _) = app.page_links().next().unwrap();
        assert_eq!(link.code.symbol.as_deref(), Some("model"));
        assert_eq!(app.selected_link.as_ref(), Some(&link.id));
        let mark = app.parameter_mark(&link.id).unwrap();
        assert_eq!(mark.number, 1);
        assert_eq!(app.editor.as_ref().unwrap().selection(), mark.range);
        let mut expected = file;
        expected.schema = heron_domain::links::DRAWING_SCHEMA;
        assert_eq!(
            app.session.as_ref().unwrap().registry().file.schema,
            expected.schema
        );
        app.undo_action(cx);
        assert_eq!(revision(app), 3);
        assert_eq!(app.session.as_ref().unwrap().registry().file, expected);
    });
}

#[gpui::test]
fn quick_link_rechecks_the_current_selection_and_draft_before_commit(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    drag_box(view);
    app.update_in(view, |app, _, cx| {
        app.connect_paper_box(cx);
        assert!(app.reading_pair.as_ref().unwrap().anchors.blocks.busy());
        app.jump_to_source_line(4, cx);
    });
    wait_saved(view, &app);
    app.update_in(view, |app, _, cx| {
        assert_eq!(revision(app), 1);
        assert_eq!(app.editor_cursor_position().unwrap().line, 3);
        assert!(app.paper_box_active());
        app.connect_paper_box(cx);
        let editor = app.editor.as_mut().unwrap();
        editor.replace_selection("temporary").unwrap();
        assert!(editor.undo().unwrap());
        assert!(!editor.dirty());
    });
    wait_saved(view, &app);
    app.update_in(view, |app, window, cx| {
        assert_eq!(revision(app), 1);
        let layout = app
            .reading_pair
            .as_ref()
            .unwrap()
            .anchors
            .layout
            .get()
            .unwrap();
        let event = gpui::MouseDownEvent {
            position: layout.visible.center(),
            button: MouseButton::Left,
            modifiers: Modifiers::none(),
            click_count: 1,
            first_mouse: false,
        };
        app.start_paper_box(&event, window, cx);
        let anchors = &app.reading_pair.as_ref().unwrap().anchors;
        let previous = anchors.draft.unwrap();
        assert!(anchors.draft == Some(previous));
        assert!(anchors.paper_pending.is_some());
        assert!(!anchors.paper_pending.unwrap().activated);
        app.move_paper_box(
            &MouseMoveEvent {
                position: event.position + at(8., 8.),
                pressed_button: Some(MouseButton::Left),
                modifiers: Modifiers::none(),
            },
            window,
            cx,
        );
        let anchors = &app.reading_pair.as_ref().unwrap().anchors;
        assert!(anchors.paper_pending.unwrap().activated);
        assert!(anchors.draft.unwrap().dragging);
    });
    wait_saved(view, &app);
    app.update_in(view, |app, _, cx| {
        assert_eq!(revision(app), 1);
        assert!(app.cancel_paper_box(cx));
    });
    drag_box(view);
    app.update_in(view, |app, _, cx| {
        app.connect_paper_box(cx);
        assert!(app.cancel_paper_box(cx));
    });
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), 1);
        assert!(!app.paper_box_active());
    });
    drag_box(view);
    app.update_in(view, |app, _, cx| {
        app.connect_paper_box(cx);
        assert!(!app.go_to_pdf_page(1, cx));
        assert!(page_loaded(app, 0));
        assert!(app.cancel_paper_box(cx));
        assert!(app.go_to_pdf_page(1, cx));
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 1));
    drag_box(view);
    app.update_in(view, |app, _, cx| {
        assert_eq!(revision(app), 1);
        let draft = app.reading_pair.as_ref().unwrap().anchors.draft.unwrap();
        app.connect_paper_box(cx);
        assert!(!app.load_paired_source("theory/ddpm.md", None, cx));
        let pair = app.reading_pair.as_ref().unwrap();
        assert_eq!(pair.path, "src/train.py");
        assert!(pair.anchors.draft == Some(draft));
        assert!(pair.anchors.blocks.busy());
        assert!(app.cancel_paper_box(cx));
        assert!(app.load_paired_source("theory/ddpm.md", None, cx));
    });
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), 1);
        assert_eq!(app.reading_pair.as_ref().unwrap().path, "theory/ddpm.md");
        assert!(!app.paper_box_active());
    });
}
