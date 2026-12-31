use super::*;
use crate::app::reading_pair::{drag_box, page_loaded};
use crate::app::tests::{click, pump_visual_until, setup_pdf_project};
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use std::fs;

impl HeronApp {
    pub(in crate::app) fn drawn_readonly_end(&self) -> Option<Point<Pixels>> {
        self.reading_pair
            .as_ref()?
            .anchors
            .blocks
            .painted_readonly_end
            .get()
    }

    pub(in crate::app) fn drawn_wire(&self, id: &str) -> Vec<Point<Pixels>> {
        let routes = self
            .reading_pair
            .as_ref()
            .unwrap()
            .anchors
            .blocks
            .painted_routes
            .borrow();
        let Some(route) = routes.get(id) else {
            return vec![];
        };
        (0..=64).filter_map(|i| route.at(i as f32 / 64.)).collect()
    }
}

mod actions;
mod commands;
mod connect;
mod density;
mod frame_links;
mod locked;
mod ordinary;
mod ports_interaction;
mod quick;
mod rapid;
mod redirect;
mod resize_interaction;
mod selection;
mod unpair;
mod wire_port_clarity;

fn at(left: f32, top: f32) -> Point<Pixels> {
    point(px(left), px(top))
}

#[test]
fn nested_ports_use_legacy_drop_priority_and_magnetic_distance() {
    let frame = |width, height| ports::Port {
        endpoint: ports::Endpoint {
            id: String::new(),
            paper: true,
        },
        bounds: Bounds::new(
            at(140. - width, 90. - height * 0.5),
            size(px(width), px(height)),
        ),
        center: at(140., 90.),
        color: 0,
        active: false,
        enabled: true,
    };
    let mut frames = [frame(120., 150.), frame(60., 40.), frame(12., 10.)];
    ports::spread_ports(&mut frames);
    assert_eq!(frames[2].center, at(140., 90.));
    assert!((frames[0].center.y - frames[2].center.y).abs() >= px(25.));
    assert_eq!(ports::wire_drop(&frames, at(134., 90.), true), Some(2));
    assert_eq!(ports::wire_drop(&frames, at(90., 90.), true), Some(1));
    assert_eq!(ports::wire_drop(&frames, at(13., 90.), true), Some(0));
    assert_eq!(ports::wire_drop(&frames, at(12., 90.), true), None);
    assert_eq!(ports::wire_drop(&frames, at(130., 90.), false), None);

    let mut clamped = [frame(279., 69.), frame(256., 28.)];
    clamped[0].bounds = Bounds::from_corners(at(476., 412.), at(755., 481.));
    clamped[0].center = at(755., 419.);
    clamped[1].bounds = Bounds::from_corners(at(476., 412.), at(732., 440.));
    clamped[1].center = at(732., 426.);
    ports::spread_ports(&mut clamped);
    assert!(clamped[0].center.y < clamped[1].center.y);
}

#[test]
fn column_ports_follow_text_order_and_keep_adjacent_targets_clear() {
    let column = |left, center| ports::Port {
        endpoint: ports::Endpoint {
            id: String::new(),
            paper: false,
        },
        bounds: Bounds::new(at(left, center - 10.), size(px(20.), px(20.))),
        center: at(12., center),
        color: 0,
        active: false,
        enabled: true,
    };
    let viewport = Bounds::from_corners(at(0., 0.), at(300., 300.));
    let mut pair = [column(130., 100.), column(60., 100.)];
    ports::spread_code_ports(&mut pair, viewport);
    assert_eq!(pair[0].center, at(12., 113.));
    assert_eq!(pair[1].center, at(12., 87.));
    for mut row in [
        vec![column(60., 100.), column(100., 100.), column(140., 100.)],
        vec![column(60., 10.), column(100., 10.), column(140., 30.)],
        vec![
            column(60., 100.),
            column(100., 100.),
            column(140., 120.),
            column(60., 80.),
        ],
    ] {
        ports::spread_code_ports(&mut row, viewport);
        for (index, port) in row.iter().enumerate() {
            assert!(port.enabled);
            assert!(port.hit_area().is_contained_within(&viewport));
            assert_eq!(ports::wire_drop(&row, port.center, false), Some(index));
            for prior in &row[..index] {
                assert!((port.center.y - prior.center.y).abs() >= px(12.));
            }
        }
    }
}

fn revision(app: &HeronApp) -> u64 {
    app.session.as_ref().unwrap().state().registry_revision
}

#[track_caller]
fn wait_saved(view: &mut VisualTestContext, app: &Entity<HeronApp>) {
    pump_visual_until(view, app, |app| {
        let anchors = &app.reading_pair.as_ref().unwrap().anchors;
        !anchors.blocks.busy() && anchors.paper_queue.is_none()
    });
}

fn source_line(app: &HeronApp, line: usize) -> Point<Pixels> {
    let viewport = app.editor_scroll.bounds();
    point(
        viewport.left() + px(EDITOR_GUTTER_WIDTH + 8.),
        viewport.top() + px(EDITOR_TOP_PADDING + (line as f32 - 0.5) * EDITOR_LINE_HEIGHT)
            - app.editor_scroll_offset,
    )
}

fn paper_frame(app: &HeronApp) -> Bounds<Pixels> {
    let layout = app
        .reading_pair
        .as_ref()
        .unwrap()
        .anchors
        .layout
        .get()
        .unwrap();
    assert_eq!(app.page_frames().count(), 1, "{}", app.status.message);
    layout.area(app.page_frames().next().unwrap().0)
}

fn drawn_paper_port(
    view: &mut VisualTestContext,
    app: &Entity<HeronApp>,
    key: PortKey,
) -> Point<Pixels> {
    let entity = app.clone();
    let center = std::rc::Rc::new(std::cell::Cell::new(None));
    let found = center.clone();
    let space = size(
        gpui::AvailableSpace::Definite(px(1920.)),
        gpui::AvailableSpace::Definite(px(1080.)),
    );
    view.draw(at(0., 0.), space, move |_, _| {
        gpui::canvas(
            move |_, window, cx| {
                let app = entity.read(cx);
                let layout = app
                    .reading_pair
                    .as_ref()
                    .unwrap()
                    .anchors
                    .layout
                    .get()
                    .unwrap();
                let mut badges = parameters::Badges::new(app, layout);
                let overlay = Overlay::layout(app, layout, &mut badges, window).unwrap();
                let index = overlay.find_port(&key).expect("paper port exists");
                found.set(Some(overlay.ports[index].center));
            },
            |_, _, _, _| {},
        )
    });
    view.run_until_parked();
    center.get().expect("drawn paper port center")
}

fn drag(
    view: &mut VisualTestContext,
    app: &Entity<HeronApp>,
    start: Point<Pixels>,
    end: Point<Pixels>,
    cancel: bool,
) {
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app.paper_gesture_active());
        assert!(app.status.tone != Tone::PaperCancelled);
        assert!(
            app.reading_pair
                .as_ref()
                .unwrap()
                .anchors
                .blocks
                .drag
                .is_some(),
            "missing drag from {start:?}: {}",
            app.status.message
        )
    });
    if cancel {
        view.simulate_keystrokes("escape");
    }
    view.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    wait_saved(view, app);
}

#[gpui::test]
fn zoomed_wire_follows_the_scrolled_frame_without_moving_the_code(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    drag_box(view);
    click(view, "desk-connect");
    wait_saved(view, &app);
    click(view, "pdf-zoom-in");
    let (before, code, revision_before, key) = app.update_in(view, |app, _, cx| {
        let scroll = app.paired_pdf_scroll().unwrap();
        let offset = scroll.offset();
        scroll.set_offset(offset - at(22., 80.));
        cx.notify();
        let region = app
            .page_links()
            .next()
            .unwrap()
            .1
            .region_id
            .clone()
            .unwrap();
        (
            paper_frame(app),
            app.editor_scroll.offset(),
            revision(app),
            PortKey::auto(FrameKey::Region(region)),
        )
    });
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        let pair = app.reading_pair.as_ref().unwrap();
        let layout = pair.anchors.layout.get().unwrap();
        let frame = paper_frame(app);
        assert!((frame.left() - before.left() + px(22.)).abs() <= px(1.));
        assert!((frame.top() - before.top() + px(80.)).abs() <= px(1.));
        let (area, _, _) = app.page_links().next().unwrap();
        let start = layout.normalized(frame.origin);
        assert_eq!(start, point(area.left, area.top));
    });
    let port = drawn_paper_port(view, &app, key);
    drag(view, &app, port, port + at(36., 8.), true);
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_scroll.offset(), code);
        assert_eq!(revision(app), revision_before);
        assert!(!app.paper_gesture_active());
    });
}

#[gpui::test]
fn two_columns_on_one_line_have_separate_reverse_drag_targets(cx: &mut TestAppContext) {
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
    click(view, "desk-paper-block");
    wait_saved(view, &app);
    for (start, end) in [(11, 16), (4, 10)] {
        app.update_in(view, |app, _, cx| {
            let range = TextRange {
                start: Position {
                    line: 9,
                    column: start,
                },
                end: Position {
                    line: 9,
                    column: end,
                },
            };
            app.editor.as_mut().unwrap().set_selection(range).unwrap();
            cx.notify();
        });
        view.run_until_parked();
        click(view, "desk-code-block");
        wait_saved(view, &app);
    }
    let (paper, gutter) = app.read_with(&*view, |app, _| {
        (
            paper_frame(app),
            point(
                app.editor_scroll.bounds().left() + px(12.),
                source_line(app, 10).y,
            ),
        )
    });
    for (delta, expected) in [(-13., "return"), (13., "model")] {
        drag(view, &app, gutter + at(0., delta), paper.center(), false);
        app.read_with(&*view, |app, _| {
            let (_, selected, _) = app
                .page_links()
                .find(|(_, link, _)| app.selected_link.as_ref() == Some(&link.id))
                .unwrap();
            assert_eq!(selected.code.snippet, expected);
            assert!(app.parameter_mark(&selected.id).is_none());
        });
    }
    app.read_with(&*view, |app, _| assert_eq!(app.page_links().count(), 2));
}

#[gpui::test]
fn explicit_column_block_keeps_its_wire_and_editor_selection(cx: &mut TestAppContext) {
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
    click(view, "desk-paper-block");
    wait_saved(view, &app);
    let (start, end) = app.read_with(&*view, |app, _| {
        let (_, layout) = app
            .editor_visible_layouts
            .iter()
            .find(|(row, _)| *row == 9)
            .unwrap();
        let offset = layout.text.find("model").unwrap();
        let origin = source_line(app, 10) - at(8., 0.);
        (
            origin + point(layout.x_for_index(offset), px(0.)),
            origin + point(layout.x_for_index(offset + 5), px(0.)),
        )
    });
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    view.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    click(view, "desk-code-block");
    wait_saved(view, &app);
    let (paper, gutter) = app.read_with(&*view, |app, _| {
        assert_eq!(
            app.editor.as_ref().unwrap().selected_text().unwrap(),
            "model"
        );
        let block = &app.session.as_ref().unwrap().registry().file.code_blocks[0];
        assert_eq!(block.code.snippet, "model");
        assert_eq!(
            (block.code.start_column, block.code.end_column),
            (Some(12), Some(17))
        );
        (
            paper_frame(app),
            point(app.editor_scroll.bounds().left() + px(12.), start.y),
        )
    });
    drag(view, &app, gutter, paper.center(), false);
    app.read_with(&*view, |app, _| {
        let (_, link, _) = app.page_links().next().expect("column link");
        assert_eq!(link.code.snippet, "model");
        assert!(app.parameter_mark(&link.id).is_none());
        assert!(!app.stale_parameter(&link.id));
    });
    view.simulate_click(start, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app.wire_drag().is_none());
        let selection = app.editor.as_ref().unwrap().selection();
        assert_eq!(selection.start, selection.end);
    });
}

#[gpui::test]
fn standalone_endpoints_reopen_connect_both_directions_and_cycle_links(cx: &mut TestAppContext) {
    let assert_linked_frame = |app: &HeronApp, links: usize| {
        let anchors = &app.reading_pair.as_ref().unwrap().anchors;
        assert_eq!(anchors.cache_key, Some((revision(app), 0)));
        assert_eq!(anchors.links.len(), links);
        assert_eq!(anchors.regions_may_repeat, links > 1);
        assert!(anchors.blocks.regions.is_empty());
        assert_eq!(app.page_links().count(), links);
        let (area, first, color) = app.page_links().next().unwrap();
        let mut frames = app.page_frames();
        assert_eq!(
            frames.next(),
            Some((area, first.region_id.as_deref().unwrap(), color))
        );
        assert!(frames.next().is_none());
    };
    let fixture = setup_pdf_project(false);
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let source = project.join("src/train.py");
    let original = fs::read(&source).unwrap();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    drag_box(view);
    click(view, "desk-paper-block");
    wait_saved(view, &app);
    assert!(view.debug_bounds("pdf-highlight-0").is_none());
    app.read_with(&*view, |app, _| {
        paper_frame(app);
    });
    for line in [3, 7] {
        let position = app.read_with(&*view, |app, _| source_line(app, line));
        view.simulate_click(position, Modifiers::none());
        view.run_until_parked();
        click(view, "desk-code-block");
        wait_saved(view, &app);
    }
    click(view, "btn-undo");
    app.read_with(&*view, |app, _| {
        assert_eq!(
            app.session
                .as_ref()
                .unwrap()
                .registry()
                .file
                .code_blocks
                .len(),
            1,
            "{}",
            app.status.message
        )
    });
    click(view, "btn-redo");
    app.update_in(view, |app, _, _| {
        let mut session = app.session.take().unwrap();
        assert_eq!(session.registry().file.code_blocks.len(), 2);
        session.close().unwrap();
    });
    let (app, view) = cx.add_window_view(move |_, cx| {
        HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx)
    });
    view.simulate_resize(size(px(1920.), px(1080.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    let (paper, first, second, initial) = app.read_with(&*view, |app, _| {
        let pair = app.reading_pair.as_ref().unwrap();
        assert_eq!(pair.path, "src/train.py");
        assert!(!pair.anchors.regions_may_repeat);
        assert_eq!(app.page_links().count(), 0);
        (
            paper_frame(app),
            source_line(app, 3),
            source_line(app, 7),
            revision(app),
        )
    });
    let region_id = app.read_with(&*view, |app, _| {
        app.page_frames().next().unwrap().1.to_owned()
    });
    let handle = drawn_paper_port(view, &app, PortKey::auto(FrameKey::Region(region_id)));
    drag(view, &app, handle, first, true);
    drag(view, &app, handle, at(100., 100.), false);
    drag(view, &app, handle, handle + at(1., 0.), false);
    app.read_with(&*view, |app, _| assert_eq!(revision(app), initial));
    drag(view, &app, handle, first, false);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), initial + 1, "{}", app.status.message);
        assert_linked_frame(app, 1);
    });
    let handle = app.read_with(&*view, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        let link = app.page_links().next().unwrap().1;
        ports::link_port_key(file, link, true)
    });
    let handle = drawn_paper_port(view, &app, handle);
    let connected = app.read_with(&*view, |app, _| {
        app.session.as_ref().unwrap().registry().file.clone()
    });
    view.simulate_mouse_down(handle, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(first, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app.wire_drag().unwrap().hint().contains("松开即断开"));
        assert_eq!(revision(app), initial + 1);
    });
    view.simulate_keystrokes("escape");
    view.simulate_mouse_up(first, MouseButton::Left, Modifiers::none());
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| assert_eq!(revision(app), initial + 1));
    drag(view, &app, handle, first, false);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), initial + 2, "{}", app.status.message);
        let file = &app.session.as_ref().unwrap().registry().file;
        assert_eq!(file.regions, connected.regions);
        assert_eq!(file.code_blocks, connected.code_blocks);
        assert_eq!(app.page_links().count(), 0);
    });
    click(view, "btn-undo");
    let restored = app.read_with(&*view, |app, _| {
        assert_eq!(app.session.as_ref().unwrap().registry().file, connected);
        revision(app)
    });
    let gutter = second - at(EDITOR_GUTTER_WIDTH + 8. - 12., 0.);
    fs::write(&source, b"external change").unwrap();
    drag(view, &app, gutter, paper.center(), false);
    app.read_with(&*view, |app, _| assert_eq!(revision(app), restored));
    fs::write(&source, &original).unwrap();
    drag(view, &app, gutter, paper.center(), false);
    let second_id = app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), restored + 1, "{}", app.status.message);
        assert_linked_frame(app, 2);
        app.selected_link.clone().unwrap()
    });
    view.simulate_click(paper.center(), Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_ne!(app.selected_link.as_deref(), Some(second_id.as_str()))
    });
    click(view, "btn-undo");
    app.read_with(&*view, |app, _| assert_linked_frame(app, 1));
    click(view, "btn-redo");
    app.read_with(&*view, |app, _| {
        assert_linked_frame(app, 2);
        assert_eq!(app.selected_link.as_ref(), Some(&second_id));
    });
    let first_gutter = first - at(EDITOR_GUTTER_WIDTH + 8. - 12., 0.);
    drag(view, &app, first_gutter, paper.center(), false);
    app.read_with(&*view, |app, _| {
        assert_linked_frame(app, 1);
        assert_eq!(app.page_links().next().unwrap().1.id, second_id);
        assert_eq!(
            app.session.as_ref().unwrap().registry().file.code_blocks,
            connected.code_blocks
        );
    });
    click(view, "btn-undo");
    app.read_with(&*view, |app, _| assert_linked_frame(app, 2));
    click(view, "btn-redo");
    app.read_with(&*view, |app, _| assert_linked_frame(app, 1));
    assert_eq!(fs::read(source).unwrap(), original);
}

#[test]
fn frame_wire_color_never_wraps_out_of_range_tones() {
    let muted = crate::app::design::tokens::MUTED;
    assert_eq!(muted, 0x60635F);
    assert_eq!(overlay::frame_wire_color(None), muted);
    // 合法档位保持原样：2 = 紫 0x7C3AED。
    assert_eq!(overlay::frame_wire_color(Some(2)), 0x7C3AED);
    // 越界档位不再 % 8 环绕成别的颜色，一律默认钢灰。
    assert_eq!(overlay::frame_wire_color(Some(9)), muted);
    assert_eq!(overlay::frame_wire_color(Some(u8::MAX)), muted);
}
