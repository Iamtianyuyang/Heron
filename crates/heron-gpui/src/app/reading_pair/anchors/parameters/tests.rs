use super::*;
use crate::app::reading_pair::{drag_box, page_loaded};
use crate::app::tests::{click, pump_visual_until, setup_pdf_project};
use gpui::{Modifiers, TestAppContext};

#[test]
fn reveal_moves_only_clipped_axes_and_clamps_to_both_page_edges() {
    let viewport = Bounds::new(point(px(60.), px(70.)), size(px(400.), px(300.)));
    let offset = point(px(-80.), px(-60.));
    let maximum = point(px(200.), px(350.));
    let reveal = |left, top| {
        let frame = Bounds::new(point(px(left), px(top)), size(px(40.), px(20.)));
        interaction::reveal_offset(viewport, frame, offset, maximum)
    };
    assert_eq!(reveal(100., 190.), offset);
    assert_eq!(reveal(-10., 190.), point(px(0.), offset.y));
    assert_eq!(reveal(465., 190.), point(-maximum.x, offset.y));
    assert_eq!(reveal(100., 10.), point(offset.x, px(0.)));
    assert_eq!(reveal(100., 390.), point(offset.x, px(-240.)));
    assert_eq!(reveal(465., 565.), point(-maximum.x, -maximum.y));
}

#[test]
fn parameter_badge_avoids_handles_ink_and_gutter() {
    let view = Bounds::new(point(px(60.), px(0.)), size(px(400.), px(160.)));
    let word = Bounds::new(point(px(65.), px(60.)), size(px(110.), px(20.)));
    let handles = word.dilate(px(28.));
    let rect =
        layout::nearest(word, view, px(16.), true, |rect| !rect.intersects(&handles)).unwrap();
    assert!(rect.is_contained_within(&view));
    assert!(!rect.intersects(&handles));
    assert!(layout::nearest(word, view, px(16.), false, |_| false).is_none());
}

#[test]
fn code_markers_respect_long_line_numbers_and_occupied_ports() {
    let view = Bounds::new(point(px(600.), px(60.)), size(px(480.), px(360.)));
    let word = Bounds::new(
        point(px(725.), px(90.)),
        size(px(46.), px(EDITOR_LINE_HEIGHT * 3.)),
    );
    let port = Bounds::new(point(px(601.), word.top()), size(px(18.), px(16.)));
    let marker = layout::gutter(word, view, px(22.), px(16.), EDITOR_LINE_HEIGHT, |hit| {
        !hit.intersects(&port)
    })
    .unwrap();
    assert!(marker.top() >= word.top() + px(EDITOR_LINE_HEIGHT));
    assert!(marker.right() < view.left() + px(22.));
    assert!(layout::gutter(word, view, px(19.), px(16.), EDITOR_LINE_HEIGHT, |_| true).is_none());
    assert!(layout::gutter(word, view, px(22.), px(16.), EDITOR_LINE_HEIGHT, |_| false).is_none());
}

#[test]
fn parameter_creation_ids_sort_after_imports_without_reordering_imports() {
    let mut ids = ["lnk_gpui_10", "legacy-z", "lnk_gpui_f", "legacy-a"];
    ids.sort_by_cached_key(|id| creation_order(id));
    assert_eq!(ids, ["legacy-z", "legacy-a", "lnk_gpui_f", "lnk_gpui_10"]);
}

#[gpui::test]
fn parameter_pdf_pages_use_one_based_storage_across_reopen(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let paper = "papers/fixture.pdf";
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    app.update_in(view, |app, _, cx| {
        let session = app.session.as_ref().unwrap();
        session.save_reading_position(paper, 1, Some(4)).unwrap();
        session
            .save_reading_selection(Some(paper), None, None)
            .unwrap();
        app.document = Some(DocumentState::pdf(paper, None));
        app.save_current_reading_position(true, cx);
        let mut session = app.session.take().unwrap();
        assert_eq!(
            session
                .reading_state()
                .unwrap()
                .positions
                .iter()
                .find(|position| position.document_path == paper)
                .unwrap()
                .pdf_page,
            Some(4)
        );
        session.close().unwrap();
    });
    let (app, view) = cx.add_window_view(move |_, cx| {
        HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    for index in [1, 0, 3] {
        app.update_in(view, |app, _, cx| app.go_to_pdf_page(index, cx));
        pump_visual_until(view, &app, |app| page_loaded(app, index));
        app.read_with(&*view, |app, _| {
            let state = app.session.as_ref().unwrap().reading_state().unwrap();
            assert_eq!(
                state
                    .positions
                    .iter()
                    .find(|position| position.document_path == paper)
                    .unwrap()
                    .pdf_page,
                Some(index as u32 + 1)
            );
        });
    }
}

#[gpui::test]
fn parameter_reveals_both_scrolled_axes_and_returns_to_exact_code(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    let page = view.debug_bounds("pdf-page").unwrap();
    let start = page.origin + point(px(12.), px(12.));
    let end = start + point(px(30.), px(16.));
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    view.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    click(view, "desk-parameter");
    let variable = app.read_with(&*view, |app, _| {
        let viewport = app.editor_scroll.bounds();
        let (_, row) = app
            .editor_visible_layouts
            .iter()
            .find(|(id, _)| *id == 9)
            .unwrap();
        point(
            viewport.left()
                + px(EDITOR_GUTTER_WIDTH + 3.)
                + row.x_for_index(row.text.find("model").unwrap()),
            viewport.top() + px(EDITOR_TOP_PADDING + 9.5 * EDITOR_LINE_HEIGHT),
        )
    });
    view.simulate_click(variable, Modifiers::none());
    view.run_until_parked();
    click(view, "pdf-zoom-in");
    app.update_in(view, |app, _, cx| {
        let scroll = app.paired_pdf_scroll().unwrap();
        scroll.set_offset(point(-scroll.max_offset().x, px(-100.)));
        cx.notify();
    });
    view.run_until_parked();
    let code = app.read_with(&*view, |app, _| {
        let pair = app.reading_pair.as_ref().unwrap();
        let layout = pair.anchors.layout.get().unwrap();
        let frame = layout.area(app.page_links().next().unwrap().0);
        assert!(frame.right() < layout.visible.left() && frame.bottom() < layout.visible.top());
        let mut badges = Badges::new(app, layout);
        badges.position(app, layout);
        badges.center(false)
    });
    let (selected, offset) = app.update_in(view, |app, _, cx| {
        let anchors = &app.reading_pair.as_ref().unwrap().anchors;
        let offset = anchors.scroll.offset();
        app.request_paper_reveal();
        cx.notify();
        (app.selected_link.take().unwrap(), offset)
    });
    view.run_until_parked();
    app.update_in(view, |app, _, cx| {
        app.selected_link = Some(selected);
        cx.notify();
    });
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.paired_pdf_scroll().unwrap().offset(), offset);
    });
    view.simulate_click(code, Modifiers::none());
    app.read_with(&*view, |app, _| {
        let scroll = app.paired_pdf_scroll().unwrap();
        assert_eq!(scroll.offset(), point(px(0.), px(0.)));
    });
    assert!(view.update(|window, cx| window.simulate_next_frame(cx)) > 0);
    view.run_until_parked();
    let paper = app.read_with(&*view, |app, _| {
        let pair = app.reading_pair.as_ref().unwrap();
        let layout = pair.anchors.layout.get().unwrap();
        let (area, link, _) = app.page_links().next().unwrap();
        let frame = layout.area(area);
        assert!(frame.is_contained_within(&layout.visible));
        let mut badges = Badges::new(app, layout);
        badges.paper(link, app.reading_label(&link.id).unwrap(), frame);
        badges.position(app, layout);
        badges.center(true)
    });
    app.update_in(view, |app, _, cx| app.jump_to_source_line(1, cx));
    view.run_until_parked();
    view.simulate_click(paper, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(
            app.editor.as_ref().unwrap().selected_text().unwrap(),
            "model"
        );
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 2);
    });
    view.update(|_, cx| cx.set_reduce_motion(true));
    app.update_in(view, |app, _, cx| {
        let scroll = app.paired_pdf_scroll().unwrap();
        scroll.set_offset(point(-scroll.max_offset().x, px(-100.)));
        cx.notify();
    });
    view.run_until_parked();
    app.update_in(view, |app, _, cx| {
        let id = app.selected_link.clone().unwrap();
        let scroll = app.paired_pdf_scroll().unwrap();
        assert_ne!(scroll.offset(), Point::default());
        assert!(app.follow_parameter(&id, false, cx));
        app.interrupt_pair_motion(cx);
    });
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.paired_pdf_scroll().unwrap().offset(), Point::default());
        assert_eq!(Badges::cue_start(app), None);
    });
}

#[gpui::test]
fn parameter_pulse_uses_one_clock_across_reveal_and_stops_at_340ms(cx: &mut TestAppContext) {
    use crate::app::reading_pair::anchors::motion::tests::{assert_idle, frame};
    use crate::app::reading_pair::tests::locked::paired;

    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    drag_box(view);
    click(view, "desk-parameter");
    let range = TextRange {
        start: Position {
            line: 9,
            column: 11,
        },
        end: Position {
            line: 9,
            column: 16,
        },
    };
    app.update_in(view, |app, _, cx| app.connect_parameter(range, cx));
    pump_visual_until(view, &app, |app| !app.paper_box_active());
    assert!(app.read_with(&*view, |app, _| Badges::cue_start(app).is_some()));
    frame(view, 1000);
    assert_idle(view);
    let (id, start) = app.update_in(view, |app, _, cx| {
        let id = app.selected_link.clone().unwrap();
        assert!(app.follow_parameter(&id, false, cx));
        let start = Badges::cue_start(app).unwrap();
        (id, start)
    });
    view.run_until_parked();
    let (paper, code) = app.read_with(&*view, |app, _| {
        (
            app.drawn_marker(&id, true).unwrap(),
            app.drawn_marker(&id, false).unwrap(),
        )
    });
    assert!(frame(view, 170) > 0);
    app.read_with(&*view, |app, cx| {
        assert_eq!(Badges::cue_start(app), Some(start));
        let elapsed = cx.background_executor().now() - start;
        assert_eq!(elapsed, Duration::from_millis(170));
    });
    view.update(|window, _| {
        let scale = window.scale_factor();
        let quads = window.painted_quads();
        // The clicked source is steady. Only the corresponding destination
        // lifts; its original hitbox must still work while it is in flight.
        assert!(quads.iter().any(|q| q.bounds == code.scale(scale)));
        assert!(
            quads
                .iter()
                .any(|q| q.bounds.size == paper.size.scale(scale)
                    && q.bounds.contains(&paper.center().scale(scale))
                    && q.bounds.origin.y < (paper.top() - px(1.)).scale(scale)
                    && q.bounds.origin.y >= (paper.top() - px(4.5)).scale(scale)),
            "expected lift from {paper:?}, read {:?}",
            quads
                .iter()
                .filter(|q| q.bounds.contains(&paper.center().scale(scale)))
                .map(|q| q.bounds)
                .collect::<Vec<_>>()
        );
    });
    app.read_with(&*view, |app, _| {
        assert_eq!(app.drawn_marker(&id, true), Some(paper));
        assert_eq!(app.drawn_marker(&id, false), Some(code));
    });
    assert!(frame(view, 170) > 0);
    assert_idle(view);
    app.update_in(view, |app, _, cx| {
        assert!(app.follow_parameter(&id, true, cx));
    });
    view.run_until_parked();
    assert!(frame(view, 35) > 0);
    view.update(|_, cx| cx.set_reduce_motion(true));
    view.run_until_parked();
    frame(view, 0);
    view.update(|_, cx| cx.set_reduce_motion(false));
    view.run_until_parked();
    assert_idle(view);
    app.read_with(&*view, |app, _| assert_eq!(Badges::cue_start(app), None));
    app.update_in(view, |app, _, cx| {
        assert!(app.follow_parameter(&id, false, cx));
        app.interrupt_pair_motion(cx);
    });
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(Badges::cue_start(app), None);
        assert_eq!(app.editor.as_ref().unwrap().selection(), range);
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 2);
    });
    app.update_in(view, |app, _, cx| {
        assert!(app.follow_parameter(&id, false, cx));
        assert!(app.go_to_pdf_page(1, cx));
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 1));
    app.read_with(&*view, |app, _| {
        let anchors = &app.reading_pair.as_ref().unwrap().anchors;
        assert!(anchors.reveal.take().is_none());
        assert_eq!(Badges::cue_start(app), None);
    });
    app.update_in(view, |app, _, cx| assert!(app.go_to_pdf_page(0, cx)));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    app.read_with(&*view, |app, _| assert_eq!(Badges::cue_start(app), None));
}

#[gpui::test]
fn parameter_click_round_trip_guards_drafts_paths_and_edits(cx: &mut TestAppContext) {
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
    let (variable, blank) = app.read_with(&*view, |app, _| {
        let viewport = app.editor_scroll.bounds();
        let (_, layout) = app
            .editor_visible_layouts
            .iter()
            .find(|(row, _)| *row == 9)
            .unwrap();
        let offset = layout.x_for_index(layout.text.find("model").unwrap());
        let top = viewport.top() + px(EDITOR_TOP_PADDING + 9.5 * EDITOR_LINE_HEIGHT);
        (
            point(viewport.left() + px(EDITOR_GUTTER_WIDTH + 3.) + offset, top),
            point(viewport.right() - px(32.), top),
        )
    });
    drag_box(view);
    click(view, "desk-parameter");
    view.simulate_click(blank, Modifiers::none());
    view.run_until_parked();
    assert!(app.read_with(&*view, |app, _| app.picking_parameter()));
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-cancel").is_none());
    drag_box(view);
    click(view, "desk-parameter");
    view.simulate_click(variable, Modifiers::none());
    view.run_until_parked();
    let (id, code_badge, paper_badge) = app.read_with(&*view, |app, _| {
        let (area, link, _) = app.page_links().next().expect("parameter link");
        assert_eq!(link.code.snippet, "model");
        assert_eq!(link.code.symbol.as_deref(), Some("model"));
        assert_eq!(
            (link.code.start_column, link.code.end_column),
            (Some(12), Some(17))
        );
        let mark = app.parameter_mark(&link.id).unwrap();
        assert_eq!(mark.number, 1);
        let editor = app.editor.as_ref().unwrap();
        assert_eq!(editor.selection(), mark.range);
        let pair = app.reading_pair.as_ref().unwrap();
        let page = pair.anchors.layout.get().unwrap();
        let mut index = Index::default();
        for (path, paper, expected) in [
            ("src/train.py", "papers/fixture.pdf", true),
            ("src/copy.py", "papers/fixture.pdf", false),
            ("src/train.py", "papers/fixture.pdf", true),
            ("src/train.py", "papers/copy.pdf", false),
        ] {
            index.refresh(
                app.session.as_ref().unwrap(),
                editor,
                path,
                paper,
                &area.digest,
            );
            assert_eq!(index.mark(&link.id).is_some(), expected);
        }
        let mut badges = Badges::new(app, page);
        badges.paper(link, app.reading_label(&link.id).unwrap(), page.area(area));
        badges.position(app, page);
        (link.id.clone(), badges.center(false), badges.center(true))
    });
    click(view, "pdf-next");
    pump_visual_until(view, &app, |app| page_loaded(app, 1));
    app.update_in(view, |app, _, cx| app.jump_to_source_line(1, cx));
    view.run_until_parked();
    view.simulate_click(code_badge, Modifiers::none());
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    app.read_with(&*view, |app, _| {
        assert!(Badges::cue_start(app).is_some());
        assert_eq!(
            app.editor.as_ref().unwrap().selected_text().unwrap(),
            "model"
        );
        assert_eq!(
            app.saved_reading_position("papers/fixture.pdf")
                .unwrap()
                .pdf_page,
            Some(1)
        );
    });
    app.update_in(view, |app, _, cx| app.jump_to_source_line(1, cx));
    view.run_until_parked();
    view.simulate_click(paper_badge, Modifiers::none());
    view.run_until_parked();
    app.update_in(view, |app, _, cx| {
        let editor = app.editor.as_mut().unwrap();
        assert_eq!(editor.selected_text().unwrap(), "model");
        editor.replace_selection("other").unwrap();
        cx.notify();
    });
    view.run_until_parked();
    app.update_in(view, |app, _, cx| {
        assert!(app.stale_parameter(&id));
        app.editor.as_mut().unwrap().save().unwrap();
        app.jump_to_source_line(1, cx);
        assert!(app.follow_parameter(&id, true, cx));
        assert!(app.stale_parameter(&id));
        assert_eq!(app.editor_cursor_position().unwrap().line, 0);
    });
}
