use super::*;
use locked::paired;

mod shared;

fn click_inspector(view: &mut VisualTestContext, selector: &'static str) {
    if view.debug_bounds("desk-pair-inspector").is_none() {
        click(view, "desk-toggle-inspector");
    }
    click(view, selector);
}

fn setup(view: &mut VisualTestContext, app: &Entity<HeronApp>) -> (String, Point<Pixels>) {
    drag_box(view);
    click(view, "desk-connect");
    wait_saved(view, app);
    let (id, code) = app.read_with(&*view, |app, _| {
        (app.selected_link.clone().unwrap(), source_line(app, 3))
    });
    view.simulate_click(code, Modifiers::none());
    view.run_until_parked();
    click(view, "desk-code-block");
    wait_saved(view, app);
    assert!(view.debug_bounds("pdf-mode-wire").is_some());
    (id, code)
}

fn curve(app: &HeronApp, id: &str) -> Point<Pixels> {
    let anchors = &app.reading_pair.as_ref().unwrap().anchors;
    let routes = anchors.blocks.painted_routes.borrow();
    let route = routes
        .get(id)
        .unwrap_or_else(|| panic!("not painted: {id}"));
    let (area, _, _) = app.page_links().find(|(_, link, _)| link.id == id).unwrap();
    let paper = anchors.layout.get().unwrap().area(area);
    let end = app.editor_scroll.bounds().left() + px(12.);
    let hit = (1_i32..100)
        .filter_map(|step| {
            route
                .at(step as f32 / 100.)
                .map(|hit| ((step - 54).abs(), hit))
        })
        .filter(|(_, position)| {
            position.x > paper.right() + px(12.)
                && position.x < end - px(24.)
                && routes
                    .iter()
                    .all(|(other, line)| other == id || line.distance(*position, 6.) > 6.)
        })
        .min_by_key(|(offset, _)| *offset)
        .unwrap_or_else(|| panic!("no distinct visible branch: {id} {routes:?}"))
        .1;
    assert!(hit.x < end - px(24.));
    hit
}

fn preview(
    view: &mut VisualTestContext,
    app: &Entity<HeronApp>,
    id: &str,
    target: Point<Pixels>,
    hint: &str,
) {
    let (start, before) = app.read_with(&*view, |app, _| (curve(app, id), revision(app)));
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(target, Some(MouseButton::Left), Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), before);
        let actual = app.reading_pair.as_ref().unwrap().anchors.blocks.hint();
        assert!(
            actual.is_some_and(|message| message.contains(hint)),
            "{start:?} → {target:?}: {actual:?}, {}",
            app.status.message
        );
    });
    assert!(view.debug_bounds("desk-split-guide").is_none());
}

fn release(view: &mut VisualTestContext, app: &Entity<HeronApp>, target: Point<Pixels>) {
    view.simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
    wait_saved(view, app);
}

fn guide(view: &VisualTestContext, app: &Entity<HeronApp>, id: &str) -> Option<f32> {
    app.read_with(view, |app, cx| {
        app.reading_pair
            .as_ref()?
            .anchors
            .motion
            .travel(id, cx.background_executor().now())
    })
}

#[gpui::test]
fn unrelated_key_keeps_a_held_socket_static_until_release(cx: &mut TestAppContext) {
    use crate::app::reading_pair::anchors::motion::tests::{assert_idle, frame};

    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let (id, code) = setup(view, &app);
    click(view, "pdf-mode-wire");
    frame(view, 1000);
    let before = app.read_with(&*view, |app, _| revision(app));
    preview(view, &app, &id, code, "松开改接代码端");
    assert!(frame(view, 190) > 0);
    let assert_held = |view: &VisualTestContext| {
        app.read_with(view, |app, _| {
            let blocks = &app.reading_pair.as_ref().unwrap().anchors.blocks;
            assert!(blocks.dragging(), "held drag was cancelled");
            assert!(blocks.hint().unwrap().contains("松开改接代码端"));
            assert!(
                blocks.callout.borrow().visible(),
                "held socket lost its cue"
            );
            assert_eq!(revision(app), before);
        });
    };
    assert_idle(view);
    assert_held(view);
    view.simulate_keystrokes("q");
    view.run_until_parked();
    assert!(view.update(|window, _| window.last_input_was_keyboard()));
    assert_held(view);
    assert_idle(view);
    release(view, &app, code);
    app.read_with(&*view, |app, _| {
        let blocks = &app.reading_pair.as_ref().unwrap().anchors.blocks;
        assert!(!blocks.dragging());
        assert_eq!(revision(app), before + 1);
        assert!(app
            .page_links()
            .any(|(_, link, _)| link.id == id && link.code.start == 3));
    });
    assert_eq!(guide(view, &app, &id), Some(0.));
}

#[gpui::test]
fn reduced_motion_keeps_the_committed_link_static(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let (id, code) = setup(view, &app);
    click(view, "pdf-mode-wire");
    let before = app.read_with(&*view, |app, _| revision(app));
    preview(view, &app, &id, code, "松开改接代码端");
    app.read_with(&*view, |app, _| {
        let blocks = &app.reading_pair.as_ref().unwrap().anchors.blocks;
        assert!(
            blocks.callout.borrow().visible(),
            "held target lost on paint"
        );
    });
    release(view, &app, code);
    assert_eq!(app.read_with(&*view, |app, _| revision(app)), before + 1);
    assert_eq!(guide(view, &app, &id), None);
}

#[gpui::test]
fn drag_curve_to_either_endpoint_preserves_identity(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let (id, code) = setup(view, &app);
    let paper = app.read_with(&*view, |app, _| paper_frame(app));
    let offset = at(0., 120.);
    let start = paper.origin + offset;
    let end = paper.bottom_right() + offset;
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    view.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    click(view, "desk-paper-block");
    wait_saved(view, &app);
    let (region, before) = app.read_with(&*view, |app, _| {
        assert_ne!(app.selected_link.as_ref(), Some(&id));
        (app.selected_region.clone(), revision(app))
    });
    click(view, "pdf-mode-wire");
    preview(view, &app, &id, code, "松开改接代码端");
    assert_eq!(guide(view, &app, &id), None);
    release(view, &app, code);
    assert_eq!(guide(view, &app, &id), Some(0.));
    view.executor().advance_clock(Duration::from_millis(105));
    assert_eq!(guide(view, &app, &id), Some(0.5));
    view.executor().advance_clock(Duration::from_millis(105));
    assert_eq!(guide(view, &app, &id), None);
    let changed = app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), before + 1, "{}", app.status.message);
        assert_eq!(app.selected_link.as_ref(), Some(&id));
        let file = &app.session.as_ref().unwrap().registry().file;
        assert!(file.code_blocks.iter().any(|block| block.code.start == 10));
        let link = file.links.iter().find(|link| link.id == id).unwrap();
        assert_eq!(link.code.start, 3);
        file.clone()
    });
    let target = paper.center() + offset;
    preview(view, &app, &id, target, "松开改接论文端");
    release(view, &app, target);
    assert_eq!(guide(view, &app, &id), Some(1.));
    let after = app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), before + 2, "{}", app.status.message);
        assert_eq!(app.selected_link.as_ref(), Some(&id));
        assert_eq!(app.selected_region, region);
        assert_eq!(app.page_frames().count(), 2);
        app.session.as_ref().unwrap().registry().file.clone()
    });
    click(view, "btn-undo");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.session.as_ref().unwrap().registry().file, changed)
    });
    click(view, "btn-redo");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.session.as_ref().unwrap().registry().file, after)
    });
}

#[gpui::test]
fn invalid_drop_and_escape_keep_the_original_wire(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let (id, code) = setup(view, &app);
    click(view, "pdf-mode-wire");
    let (paper, saved) = app.read_with(&*view, |app, _| (paper_frame(app), revision(app)));
    preview(view, &app, &id, paper.center(), "当前端点");
    release(view, &app, paper.center());
    let blank = paper.origin - at(55., 55.);
    preview(view, &app, &id, blank, "空白");
    release(view, &app, blank);
    app.read_with(&*view, |app, _| {
        assert!(app.status.message.contains("空白"));
    });
    preview(view, &app, &id, code, "松开改接代码端");
    view.simulate_keystrokes("q");
    release(view, &app, blank);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), saved);
        assert!(app.status.message.contains("空白"));
    });
    preview(view, &app, &id, code, "松开改接代码端");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.status.message, Status::ready().message);
    });
    view.simulate_keystrokes("escape");
    release(view, &app, code);
    assert_eq!(guide(view, &app, &id), None);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), saved);
        assert!(app.status.tone == Tone::PaperCancelled);
    });
    preview(view, &app, &id, code, "松开改接代码端");
    app.read_with(&*view, |app, _| {
        assert!(app.status.tone == Tone::Info);
        assert_eq!(app.status.message, Status::ready().message);
    });
    view.simulate_keystrokes("escape");
    release(view, &app, code);
    drag(
        view,
        &app,
        code - at(EDITOR_GUTTER_WIDTH - 4., 0.),
        paper.center(),
        false,
    );
    preview(view, &app, &id, code, "目标已有关联");
    release(view, &app, code);
    assert_eq!(guide(view, &app, &id), None);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), saved + 1, "{}", app.status.message);
        assert!(app
            .page_links()
            .any(|(_, link, _)| link.id == id && link.code.start == 10));
    });
}

#[gpui::test]
fn protected_and_changed_sources_cannot_redirect(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let (id, _) = setup(view, &app);
    click(view, "pdf-mode-wire");
    let hit = app.read_with(&*view, |app, _| curve(app, &id));
    view.simulate_click(hit, Modifiers::none());
    view.run_until_parked();
    click_inspector(view, "pair-inspector-edit");
    view.simulate_input("保留在原线");
    click(view, "desk-note-save");
    wait_saved(view, &app);
    let saved = app.read_with(&*view, |app, _| revision(app));
    let hit = app.read_with(&*view, |app, _| curve(app, &id));
    let target = app.read_with(&*view, |app, _| source_line(app, 3));
    view.simulate_mouse_down(hit, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(target, Some(MouseButton::Left), Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| assert!(app.wire_drag().is_none()));
    release(view, &app, target);
    assert_eq!(guide(view, &app, &id), None);
    app.read_with(&*view, |app, _| assert_eq!(revision(app), saved));
    click(view, "btn-undo");
    let before = app.read_with(&*view, |app, _| revision(app));
    let code = app.read_with(&*view, |app, _| source_line(app, 3));
    preview(view, &app, &id, code, "松开改接代码端");
    fs::write(fixture.project.join("src/train.py"), "changed\n").unwrap();
    release(view, &app, code);
    assert_eq!(guide(view, &app, &id), None);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), before);
        assert_eq!(app.page_links().next().unwrap().1.code.start, 10);
    });
}

#[gpui::test]
fn wire_tool_is_limited_to_the_visible_pair(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let (id, code) = setup(view, &app);
    click(view, "pdf-mode-wire");
    let (hit, saved) = app.read_with(&*view, |app, _| (curve(app, &id), revision(app)));
    click(view, "desk-lines");
    click(view, "desk-lines-hidden");
    view.simulate_mouse_down(hit, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(code, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*view, |app, _| assert!(app.wire_drag().is_none()));
    view.simulate_keystrokes("escape");
    release(view, &app, code);
    app.read_with(&*view, |app, _| assert!(!app.pdf_wire_mode()));
    click(view, "desk-lines");
    click(view, "desk-lines-all");
    click(view, "pdf-mode-wire");
    preview(view, &app, &id, code, "松开改接代码端");
    view.simulate_resize(size(px(960.), px(640.)));
    view.run_until_parked();
    release(view, &app, code);
    let wire = view.debug_bounds("pdf-mode-wire").unwrap();
    let boxes = view.debug_bounds("pdf-mode-box").unwrap();
    assert!(wire.right() <= boxes.left());
    assert_eq!(
        wire.size.width,
        px(crate::app::design::controls::TOOL_WIDTH)
    );
    view.simulate_resize(size(px(840.), px(640.)));
    view.run_until_parked();
    assert!(view.debug_bounds("pdf-mode-wire").is_none());
    app.read_with(&*view, |app, _| assert_eq!(revision(app), saved));
}
