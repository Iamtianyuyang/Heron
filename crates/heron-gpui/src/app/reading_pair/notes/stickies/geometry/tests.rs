use super::*;
use crate::app::{
    reading_pair::{drag_box, page_loaded, tests::locked::paired},
    tests::{click, pump_visual_until, setup_pdf_project},
    EDITOR_GUTTER_WIDTH, EDITOR_LINE_HEIGHT, EDITOR_TOP_PADDING,
};
use gpui::{canvas, div, prelude::*, size, Entity, TestAppContext, VisualTestContext};
use heron_editor::{Position, TextRange};

struct Layers {
    covered: bool,
    target: RefCell<Option<Target>>,
}

impl Render for Layers {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        div()
            .relative()
            .size_full()
            .child(
                canvas(
                    move |bounds, window, cx| {
                        entity
                            .read(cx)
                            .target
                            .replace(Target::new(bounds, window, true));
                        window.insert_hitbox(bounds, HitboxBehavior::Normal);
                    },
                    |_, _, _, _| {},
                )
                .size_full(),
            )
            .when(self.covered, |layer| {
                layer.child(
                    div()
                        .absolute()
                        .top(px(0.))
                        .left(px(0.))
                        .size_full()
                        .occlude(),
                )
            })
    }
}

#[gpui::test]
fn rendered_frame_allows_transparent_layer_and_blocks_drawer(cx: &mut TestAppContext) {
    let (layers, view) = cx.add_window_view(|_, _| Layers {
        covered: false,
        target: RefCell::new(None),
    });
    for covered in [false, true, false] {
        layers.update(view, |layers, cx| {
            layers.covered = covered;
            cx.notify();
        });
        view.run_until_parked();
        view.update(|window, cx| {
            let slot = layers.read(cx).target.borrow();
            let target = slot.as_ref().unwrap();
            assert_eq!(target.accepts(target.visible.center(), window), !covered);
        });
    }
}

fn arm(app: &Entity<HeronApp>, view: &mut VisualTestContext) {
    if !app.read_with(&*view, |app, _| app.sticky_hit_needed()) {
        click(view, "desk-place-note");
    }
    view.run_until_parked();
}

fn round_trip(app: &HeronApp, window: &Window, cx: &App, position: Point<Pixels>) -> StickyAnchor {
    assert!(app.sticky_uncovered(position, window));
    let anchor = app.hit_sticky_anchor(position, cx).unwrap();
    assert!(app.hit_sticky_anchor(position, cx).is_none());
    let pin = app.visible_sticky_pin(&anchor, cx).unwrap();
    assert!((pin.x - position.x).abs() < px(0.05));
    assert!((pin.y - position.y).abs() < px(0.05));
    anchor
}

#[gpui::test]
fn selected_frame_allows_its_interior_but_blocks_real_controls_and_ports(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    drag_box(view);
    click(view, "desk-connect");
    app.read_with(&*view, |app, _| {
        assert!(app.sticky_geometry().frame.borrow().is_none())
    });
    arm(&app, view);
    app.update_in(view, |app, _, cx| {
        let selected = app.page_frames().next().unwrap().1.to_owned();
        app.selected_region = Some(selected);
        cx.notify();
    });
    view.run_until_parked();
    app.update_in(view, |app, window, cx| {
        let page = app.paper_page_bounds().unwrap();
        let center = page.origin + point(page.size.width * 0.45, page.size.height * 0.215);
        round_trip(app, window, cx, center);
        let corner = page.origin + point(page.size.width * 0.35, page.size.height * 0.19);
        assert!(!app.sticky_uncovered(corner, window));
        let obstacles = app
            .sticky_geometry()
            .frame
            .borrow()
            .as_ref()
            .unwrap()
            .obstacles
            .clone();
        let on_page = obstacles
            .iter()
            .filter(|area| page.contains(&area.center()));
        assert!(on_page.clone().count() >= 6);
        for obstacle in on_page {
            assert!(!app.sticky_uncovered(obstacle.center(), window));
        }
    });
}

fn check_frame_gates(app: &HeronApp, window: &Window, position: Point<Pixels>) {
    let frame = &app.sticky_geometry().frame;
    frame.borrow_mut().as_mut().unwrap().ready = false;
    assert!(!app.sticky_uncovered(position, window));
    {
        let mut slot = frame.borrow_mut();
        let frame = slot.as_mut().unwrap();
        frame.ready = true;
        frame.collecting = false;
    }
    assert!(!app.sticky_uncovered(position, window));
    {
        let mut slot = frame.borrow_mut();
        let frame = slot.as_mut().unwrap();
        frame.collecting = true;
        frame.generation ^= 1;
    }
    assert!(!app.sticky_uncovered(position, window));
    {
        let mut slot = frame.borrow_mut();
        let frame = slot.as_mut().unwrap();
        frame.generation ^= 1;
        frame.paper_width += px(4.);
    }
    assert!(!app.sticky_uncovered(position, window));
    {
        let mut slot = frame.borrow_mut();
        let frame = slot.as_mut().unwrap();
        frame.paper_width = app.reading_pair.as_ref().unwrap().split.paper_width;
        frame
            .obstacles
            .push(Bounds::centered_at(position, size(px(12.), px(12.))));
    }
    assert!(!app.sticky_uncovered(position, window));
    frame.borrow_mut().as_mut().unwrap().obstacles.pop();
    assert!(app.sticky_uncovered(position, window));
}

fn source_hits(app: &HeronApp, window: &Window, cx: &App) -> StickyAnchor {
    let viewport = app.editor_scroll.bounds();
    let left = viewport.left() + px(EDITOR_GUTTER_WIDTH);
    let top = viewport.top() + app.editor_scroll.offset().y + px(EDITOR_TOP_PADDING);
    let height = px(EDITOR_LINE_HEIGHT);
    let blank = point(left + px(110.), top + height * 1.5);
    check_frame_gates(app, window, blank);
    let gutter = point(left - px(5.), blank.y);
    assert!(app.hit_sticky_anchor(gutter, cx).is_none());
    assert!(!app.sticky_uncovered(gutter, window));
    assert!(app.hit_sticky_anchor(gutter, cx).is_none());
    let anchor = round_trip(app, window, cx, blank);
    assert!(matches!(anchor, StickyAnchor::Source {
        line: 2, column_utf16: 1, dx_milli, ..
    } if dx_milli > 0));
    let end = round_trip(app, window, cx, blank - point(px(0.), height));
    assert!(matches!(
        end,
        StickyAnchor::Source {
            line: 1,
            column_utf16: 5,
            ..
        }
    ));
    let continuation = round_trip(app, window, cx, blank + point(px(0.), height * 2.));
    assert!(matches!(continuation, StickyAnchor::Source {
        line: 3, column_utf16, ..
    } if column_utf16 > 1));
    let original = app.editor_scroll.offset();
    app.editor_scroll
        .set_offset(original - point(px(0.), height));
    assert!(app.sticky_matches(&anchor));
    assert!(app.visible_sticky_pin(&anchor, cx).is_none());
    app.sticky_uncovered(blank, window);
    assert!(app.hit_sticky_anchor(blank, cx).is_none());
    app.editor_scroll.set_offset(original);
    anchor
}

#[gpui::test]
fn paired_anchors_follow_verified_files_and_pages_across_switches(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let content = format!(
        "中😀文\r\n\r\n{}\r\n{}",
        "word ".repeat(120),
        "tail\r\n".repeat(150)
    );
    for path in ["src/train.py", "src/twin.py"] {
        std::fs::write(fixture.project.join(path), &content).unwrap();
    }
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    app.update_in(view, |app, _, cx| {
        assert!(app.load_paired_source("src/train.py", Some(1), cx))
    });
    view.run_until_parked();
    arm(&app, view);
    let (source, paper) = app.update_in(view, |app, window, cx| {
        let source = source_hits(app, window, cx);
        let first = app.editor_visible_layouts[0].1.clone();
        let empty = std::mem::replace(&mut app.editor_visible_layouts[1].1, first);
        assert!(app.visible_sticky_pin(&source, cx).is_none());
        app.editor_visible_layouts[1].1 = empty;
        assert!(app.visible_sticky_pin(&source, cx).is_some());
        let viewport = app.paired_pdf_scroll().unwrap().bounds();
        let visible = app.paper_page_bounds().unwrap().intersect(&viewport);
        let paper = round_trip(app, window, cx, visible.center());
        assert!(matches!(paper, StickyAnchor::Paper { page: 1, .. }));
        let digest = app.document.as_mut().unwrap().pdf_digest.take();
        assert!(!app.sticky_matches(&paper));
        assert!(app.visible_sticky_pin(&paper, cx).is_none());
        app.document.as_mut().unwrap().pdf_digest = digest;
        (source, paper)
    });
    for (path, visible) in [("src/twin.py", false), ("src/train.py", true)] {
        view.simulate_keystrokes("escape");
        app.update_in(view, |app, _, cx| {
            assert!(app.load_paired_source(path, Some(1), cx));
            assert!(app.visible_sticky_pin(&source, cx).is_none());
        });
        view.run_until_parked();
        arm(&app, view);
        app.read_with(&*view, |app, cx| {
            assert_eq!(app.sticky_matches(&source), visible);
            assert_eq!(app.visible_sticky_pin(&source, cx).is_some(), visible);
        });
    }
    view.simulate_keystrokes("escape");
    click(view, "pdf-zoom-in");
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    arm(&app, view);
    app.update_in(view, |app, window, cx| {
        let scaled = app.visible_sticky_pin(&paper, cx).unwrap();
        assert_eq!(round_trip(app, window, cx, scaled), paper);
        let cursor = TextRange::cursor(Position::default());
        app.editor
            .as_mut()
            .unwrap()
            .replace(cursor, "dirty")
            .unwrap();
        assert!(!app.sticky_matches(&source));
        assert!(app.visible_sticky_pin(&source, cx).is_none());
        assert!(app.editor.as_mut().unwrap().undo().unwrap());
        assert!(app.sticky_matches(&source));
        assert!(app.visible_sticky_pin(&source, cx).is_none());
    });
    view.simulate_keystrokes("escape");
    click(view, "pdf-next");
    pump_visual_until(view, &app, |app| page_loaded(app, 1));
    arm(&app, view);
    app.read_with(&*view, |app, cx| {
        assert!(app.sticky_matches(&paper));
        assert!(app.visible_sticky_pin(&paper, cx).is_none());
    });
}
