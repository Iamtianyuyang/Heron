use super::*;

mod docked;

fn clear_title(app: &Entity<HeronApp>, view: &mut VisualTestContext) {
    // Keep the fixture's title out of the space above the frame so automatic
    // placement starts on the same clear track as the DDPM comparison.
    app.update_in(view, |app, _, cx| {
        let blank = image::RgbaImage::from_pixel(612, 792, image::Rgba([255; 4]));
        let image = Arc::new(RenderImage::new([image::Frame::new(blank)]));
        app.document
            .as_mut()
            .unwrap()
            .pdf
            .as_mut()
            .unwrap()
            .pages
            .insert(0, image);
        cx.notify();
    });
    view.run_until_parked();
}

fn annotate_frame(app: &Entity<HeronApp>, view: &mut VisualTestContext) -> (String, &'static str) {
    click(view, "desk-connect");
    open_link_note(view);
    view.simulate_input("理由：从末步反向采样。\n下一步：检查后验方差。");
    click(view, "desk-note-save");
    let id = app.read_with(&*view, |app, _| app.selected_link.clone().unwrap());
    let card: &'static str = Box::leak(format!("paper-note-{id}").into_boxed_str());
    (id, card)
}

#[gpui::test]
fn ddpm_manual_note_and_shifted_move_target_survive_reopen(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    click(view, "desk-toggle-sidebar");
    let page = view.debug_bounds("pdf-page").unwrap();
    let paper = app.read_with(&*view, |app, _| {
        f32::from(app.reading_pair.as_ref().unwrap().paper_pane_width())
    });
    assert!(
        (f32::from(page.size.width) - (paper - 2. * crate::app::design::tokens::PAGE_PAD)).abs()
            <= 2.,
        "page {}px must fill the {paper}px paper pane",
        f32::from(page.size.width)
    );
    let start = page.origin + point(px(464.), px(121.));
    let end = start + point(px(306.), px(150.));
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    view.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    let (id, card) = annotate_frame(&app, view);
    clear_title(&app, view);
    grip(view, card);
    let initial = view.debug_bounds(card).unwrap();
    for (key, offset) in [("down", 8.), ("shift-down", 32.)] {
        view.simulate_keystrokes(key);
        view.run_until_parked();
        let bounds = view.debug_bounds(card).unwrap();
        assert!((bounds.top() - initial.top() - px(offset)).abs() <= px(1.));
        assert!((bounds.left() - start.x).abs() <= px(1.));
        assert_eq!(bounds.size, initial.size);
    }
    let saved = view.debug_bounds(card).unwrap();
    app.update_in(view, |app, _, _| {
        app.session.take().unwrap().close().unwrap()
    });
    let (app, view) = cx.add_window_view(move |_, cx| {
        HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx)
    });
    view.simulate_resize(size(px(1920.), px(1080.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    assert!(view.debug_bounds("desk-pair-inspector").is_none());
    let page = view.debug_bounds("pdf-page").unwrap();
    let paper = app.read_with(&*view, |app, _| {
        f32::from(app.reading_pair.as_ref().unwrap().paper_pane_width())
    });
    assert!(
        (f32::from(page.size.width) - (paper - 2. * crate::app::design::tokens::PAGE_PAD)).abs()
            <= 2.,
        "page {}px must fill the {paper}px paper pane",
        f32::from(page.size.width)
    );
    let restored = view.debug_bounds(card).unwrap();
    assert_eq!(restored, saved);
    app.read_with(&*view, |app, _| {
        let position = app
            .session
            .as_ref()
            .unwrap()
            .margin_position(PAPER, &position_key(&id))
            .unwrap();
        let origin = layout::saved_origin(position);
        assert!((restored.top() - page.top() - page.size.height * origin.y).abs() <= px(1.));
        assert!((restored.left() - page.left() - page.size.width * origin.x).abs() <= px(1.));
    });
    view.simulate_click(start + point(px(110.), px(60.)), Modifiers::none());
    view.run_until_parked();
    let handle = point(restored.right() + px(18.), start.y - px(8.));
    assert!(!restored.contains(&handle));
    view.simulate_mouse_down(handle, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    assert!(app.read_with(&*view, |app, _| app.frame_editor_cache().is_some()));
    view.simulate_keystrokes("escape");
    view.simulate_mouse_up(handle, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    click(view, "desk-toggle-inspector");
    let docked = view.debug_bounds("pdf-page").unwrap();
    let docked_paper = app.read_with(&*view, |app, _| {
        f32::from(app.reading_pair.as_ref().unwrap().paper_pane_width())
    });
    assert!(
        (f32::from(docked.size.width) - (docked_paper - 2. * crate::app::design::tokens::PAGE_PAD))
            .abs()
            <= 2.,
        "docked page {}px must fill the {docked_paper}px paper pane",
        f32::from(docked.size.width)
    );
    assert!(view.debug_bounds("desk-pair-inspector").is_some());
    let docked_card = view.debug_bounds(card).unwrap();
    assert!(docked_card.size.height <= saved.size.height);
    app.read_with(&*view, |app, _| {
        let position = app
            .session
            .as_ref()
            .unwrap()
            .margin_position(PAPER, &position_key(&id))
            .unwrap();
        let origin = layout::saved_origin(position);
        assert!((docked_card.top() - docked.top() - docked.size.height * origin.y).abs() <= px(1.));
        assert!(
            (docked_card.left() - docked.left() - docked.size.width * origin.x).abs() <= px(1.)
        );
    });
    let position = |view: &VisualTestContext| {
        app.read_with(view, |app, _| {
            app.session
                .as_ref()
                .unwrap()
                .margin_position(PAPER, &position_key(&id))
                .unwrap()
                .clone()
        })
    };
    let stored = position(view);
    click(view, "desk-toggle-sidebar");
    let narrow = view.debug_bounds("pdf-page").unwrap();
    assert!(narrow.size.width < docked.size.width);
    let projected = view.debug_bounds(card).unwrap();
    let origin = layout::saved_origin(&stored);
    assert!((projected.left() - narrow.left() - narrow.size.width * origin.x).abs() <= px(1.));
    assert!((projected.top() - narrow.top() - narrow.size.height * origin.y).abs() <= px(1.));
    let box_left = narrow.left() + narrow.size.width * (px(464.) / page.size.width);
    let box_width = narrow.size.width * (px(306.) / page.size.width);
    let frame_y = narrow.top() + narrow.size.height * (px(121.) / page.size.height);
    let shifted = point(box_left + box_width, frame_y);
    assert!(!projected.contains(&shifted));
    view.simulate_mouse_down(shifted, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    assert!(app.read_with(&*view, |app, _| app.frame_editor_cache().is_some()));
    view.simulate_keystrokes("escape");
    view.simulate_mouse_up(shifted, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    assert_eq!(position(view), stored);
    assert_eq!(view.debug_bounds(card), Some(projected));
}

#[gpui::test]
fn manual_note_stays_put_while_the_frame_grip_moves_and_returns(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    drag_box(view);
    let (id, card) = annotate_frame(&app, view);
    let printed = view.debug_bounds(card).unwrap();
    clear_title(&app, view);
    let page = view.debug_bounds("pdf-page").unwrap();
    let initial = view.debug_bounds(card).unwrap();
    let frame_top = page.top() + page.size.height * 0.19;
    let preferred_y = |view: &VisualTestContext| {
        app.read_with(view, |app, _| {
            let saved = app
                .session
                .as_ref()
                .unwrap()
                .margin_position(PAPER, &position_key(&id))
                .unwrap();
            page.top() + page.size.height * layout::saved_origin(saved).y
        })
    };
    grip(view, card);
    with_busy_writer(&fixture, view, &app, |view, _| {
        for (key, step) in [("down", 8.), ("shift-down", 32.)] {
            view.update(|window, cx| {
                assert!(window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx));
                window.draw(cx).clear(cx);
            });
            let preview = view.debug_bounds(card).unwrap();
            assert!((preview.top() - initial.top() - px(step)).abs() <= px(1.));
            assert_eq!(preview.left(), initial.left());
            assert!(app.read_with(&*view, |app, _| app.margin_write_pending()));
        }
    });
    view.run_until_parked();
    let displayed = view.debug_bounds(card).unwrap();
    assert!((preferred_y(view) - initial.top() - px(32.)).abs() <= px(1.));
    assert!(preferred_y(view) + displayed.size.height > frame_top);
    assert!((displayed.top() - preferred_y(view)).abs() <= px(1.));
    assert_eq!(displayed.left(), initial.left());
    let middle = page.left() + page.size.width * 0.45;
    let original = point(middle, frame_top - px(8.));
    assert!(displayed.contains(&original));
    // This fixture's note spans the full upper edge. Drag the exposed lower
    // grip and verify the frame delta independently of the saved note.
    let handle = point(middle, page.top() + page.size.height * 0.24 + px(8.));
    let moved = handle + point(px(24.), px(12.));
    view.simulate_mouse_down(handle, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(moved, Some(MouseButton::Left), Modifiers::none());
    view.run_until_parked();
    assert_eq!(view.debug_bounds(card), Some(displayed));
    app.read_with(&*view, |app, _| {
        assert!(app.frame_editor_cache().is_some());
        let area = app.page_frames().next().unwrap().0;
        let dx = page.size.width * (area.left as f32 / layout::SCALE - 0.35);
        let dy = page.size.height * (area.top as f32 / layout::SCALE - 0.19);
        assert!((dx - px(24.)).abs() <= px(1.));
        assert!((dy - px(12.)).abs() <= px(1.));
    });
    view.simulate_keystrokes("escape");
    view.simulate_mouse_up(moved, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    grip(view, card);
    view.simulate_keystrokes("up");
    view.run_until_parked();
    assert!((preferred_y(view) - initial.top() - px(24.)).abs() <= px(1.));
    assert!((view.debug_bounds(card).unwrap().top() - preferred_y(view)).abs() <= px(1.));
    view.simulate_keystrokes("down");
    view.run_until_parked();
    assert_eq!(view.debug_bounds(card), Some(displayed));
    let start = original;
    let end = start - point(px(32.), px(40.));
    let target = displayed.center() + (end - start);
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    view.run_until_parked();
    assert_eq!(view.debug_bounds(card).unwrap().center(), target);
    assert!(app.read_with(&*view, |app, _| app.frame_editor_cache().is_none()));
    view.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    assert_eq!(view.debug_bounds(card).unwrap().center(), target);
    click(view, "btn-undo");
    assert_eq!(view.debug_bounds(card), Some(displayed));
    click(view, "btn-redo");
    assert_eq!(view.debug_bounds(card).unwrap().center(), target);
    // History reloads the printed PDF. Check Home against that same raster.
    grip(view, card);
    view.simulate_keystrokes("home");
    view.run_until_parked();
    assert_eq!(view.debug_bounds(card), Some(printed));
    click(view, "btn-undo");
    assert_eq!(view.debug_bounds(card).unwrap().center(), target);
    click(view, "btn-redo");
    assert_eq!(view.debug_bounds(card), Some(printed));
    clear_title(&app, view);
    assert_eq!(view.debug_bounds(card), Some(initial));
    app.read_with(&*view, |app, _| {
        assert!(app.session.as_ref().unwrap().margin_positions().is_empty())
    });
    view.simulate_mouse_down(original, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    assert!(app.read_with(&*view, |app, _| app.frame_editor_cache().is_some()));
    view.simulate_keystrokes("escape");
    view.simulate_mouse_up(original, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
}

#[gpui::test]
fn grip_uses_its_own_target_and_keeps_the_heading_and_body_editable(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let (id, card) = note(&app, view);
    let label = Box::leak(format!("paper-grip-false-{id}").into_boxed_str());
    let line = app.read_with(&*view, |app, _| {
        let (_, link, _) = app.page_links().next().unwrap();
        app.margin_source_line(link).unwrap()
    });
    let title = Box::leak(format!("paper-note-heading-{id}-L{line}").into_boxed_str());
    let bounds = view.debug_bounds(card).unwrap();
    let heading = view.debug_bounds(title).unwrap();
    let target = view.debug_bounds(label).unwrap();
    assert_eq!(target.size, size(px(24.), px(24.)));
    assert_eq!(target.left(), bounds.left() + px(2.));
    assert!((target.center().y - bounds.center().y).abs() <= px(1.));
    assert_eq!(target.right(), heading.left());
    view.simulate_mouse_move(bounds.center(), None, Modifiers::none());
    view.run_until_parked();
    grip(view, card);
    assert_eq!(view.debug_bounds(title), Some(heading));
    assert_eq!(view.debug_bounds(label), Some(target));
    assert!(!app.read_with(&*view, |app, _| app.editing_paper_note()));
    for position in [heading.center(), bounds.origin + point(px(64.), px(20.))] {
        view.simulate_click(position, Modifiers::none());
        view.run_until_parked();
        assert!(app.read_with(&*view, |app, _| app.editing_paper_note()));
        click(view, "desk-note-cancel");
    }
}

#[gpui::test]
fn deactivation_dismisses_grip_keys_but_never_replaces_editor_focus(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    view.update(|window, _| window.activate_window());
    view.run_until_parked();
    let (_, card) = note(&app, view);
    grip(view, card);
    view.deactivate_window();
    view.update(|window, _| window.activate_window());
    view.run_until_parked();
    view.simulate_keystrokes("down");
    view.run_until_parked();
    app.update_in(view, |app, window, cx| {
        assert!(app.root_focus.is_focused(window));
        assert!(app.session.as_ref().unwrap().margin_positions().is_empty());
        window.focus(&app.editor_focus, cx);
        app.jump_to_source_line(4, cx);
    });
    view.run_until_parked();
    view.deactivate_window();
    view.update(|window, _| window.activate_window());
    view.run_until_parked();
    app.update_in(view, |app, window, _| {
        assert!(app.editor_focus.is_focused(window));
        assert_eq!(app.editor_cursor_position().unwrap().line, 3);
    });
}

#[gpui::test]
fn edge_and_repeated_home_do_not_bubble_or_create_history(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let (_, card) = note(&app, view);
    grip(view, card);
    view.simulate_keystrokes("shift-up");
    view.run_until_parked();
    view.update(|window, cx| {
        assert!(window.dispatch_keystroke(gpui::Keystroke::parse("up").unwrap(), cx));
        let repeat = gpui::KeyDownEvent {
            keystroke: gpui::Keystroke::parse("home").unwrap(),
            is_held: true,
            prefer_character_input: false,
        };
        assert!(
            !window
                .dispatch_event(repeat.to_platform_input(), cx)
                .propagate
        );
    });
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, 4);
        assert_eq!(session.margin_positions()[0].y, 0);
    });
    view.simulate_keystrokes("home");
    view.run_until_parked();
    view.update(|window, cx| {
        assert!(window.dispatch_keystroke(gpui::Keystroke::parse("home").unwrap(), cx));
    });
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, 5);
        assert!(session.margin_positions().is_empty());
    });
}
