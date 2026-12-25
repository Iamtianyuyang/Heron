use gpui::{
    point, px, rgb, size, Hsla, Modifiers, Pixels, Point, ScrollDelta, ScrollEvent, ScrollSource,
    TestAppContext, TouchPhase, VisualTestContext,
};
use heron_domain::{links::LINKS_PATH, links_yaml};

use super::{assert_idle, frame};
use crate::app::{
    design::tokens,
    tests::{click, legacy_contract_file, setup_project, Fixture},
    HeronApp,
};

const FIRST: &str = "pair-inspector-link-lnk_noise";
const SECOND: &str = "pair-inspector-link-lnk_noise_02";
const THIRD: &str = "pair-inspector-link-lnk_noise_03";
const FIFTH: &str = "pair-inspector-link-lnk_noise_05";
const SIXTH: &str = "pair-inspector-link-lnk_noise_06";
const LAST: &str = "pair-inspector-link-lnk_noise_10";

fn ten_links() -> Fixture {
    let fixture = setup_project();
    let mut file = legacy_contract_file();
    for index in 2..=10 {
        let mut region = file.regions[0].clone();
        region.id = format!("reg_noise_{index:02}");
        let mut link = file.links[0].clone();
        link.id = format!("lnk_noise_{index:02}");
        link.region_id = Some(region.id.clone());
        file.regions.push(region);
        file.links.push(link);
    }
    file.sort();
    std::fs::write(fixture.project.join(LINKS_PATH), links_yaml(&file).unwrap()).unwrap();
    fixture
}

fn open<'a>(cx: &'a mut TestAppContext, fixture: &Fixture) -> &'a mut VisualTestContext {
    let (app, view) = cx.add_window_view(|_, cx| {
        HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx)
    });
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.update(|window, _| window.activate_window());
    view.run_until_parked();
    app.update_in(view, |app, _, cx| {
        app.open_document("theory/ddpm.md", cx);
        assert!(app.load_paired_source("src/train.py", None, cx));
        app.select_link("lnk_noise", cx);
        cx.notify();
    });
    view.run_until_parked();
    if view.debug_bounds("desk-pair-inspector").is_none() {
        click(view, "desk-toggle-inspector");
    }
    view
}

fn alpha(view: &mut VisualTestContext, selector: &'static str) -> f32 {
    let row = view
        .debug_bounds(selector)
        .expect("expected a mounted link row");
    let panel = view.debug_bounds("desk-pair-inspector").unwrap();
    assert_eq!(row.intersect(&panel), row);
    let accent = Hsla::from(rgb(tokens::ACCENT_SOFT));
    view.update(|window, _| {
        let bounds = row.scale(window.scale_factor());
        let mut matches = window
            .painted_quads()
            .into_iter()
            .filter(|quad| {
                quad.bounds == bounds && quad.content_mask.bounds.contains(&bounds.center())
            })
            .filter_map(|quad| quad.background.as_solid())
            .filter(|color| *color == accent.opacity(color.a));
        // GPUI culls completely transparent quads. Later samples must show
        // the same row with a nonzero background at the same bounds.
        let opacity = matches.next().map_or(0., |color| color.a);
        assert!(matches.next().is_none(), "overlapping link backgrounds");
        opacity
    })
}

fn hover_alpha(view: &mut VisualTestContext, selector: &'static str) -> f32 {
    let pointer = view.debug_bounds(selector).unwrap().center();
    view.simulate_mouse_move(pointer, None, Modifiers::none());
    alpha(view, selector)
}

fn first_three(view: &mut VisualTestContext) -> [f32; 3] {
    // The selected row and the hovered row paint a background. Move the
    // pointer between rows without advancing the executor clock.
    let first = alpha(view, FIRST);
    let second = hover_alpha(view, SECOND);
    let third = hover_alpha(view, THIRD);
    [first, second, third]
}

fn scroll(view: &mut VisualTestContext, position: Point<Pixels>, delta: f32) {
    view.simulate_event(ScrollEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.), px(delta))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
        source: ScrollSource::Pointer,
    });
}

#[gpui::test]
fn visible_links_stagger_and_return_opaque(cx: &mut TestAppContext) {
    let fixture = ten_links();
    let view = open(cx, &fixture);
    let pointer = view.debug_bounds(THIRD).unwrap().center();
    let panel = view.debug_bounds("desk-pair-inspector").unwrap();
    let fifth = view.debug_bounds(FIFTH).unwrap();
    assert_eq!(fifth.intersect(&panel), fifth);
    assert!(view.debug_bounds(SIXTH).is_none());
    assert!(view.debug_bounds(LAST).is_none());
    assert_eq!(first_three(view), [0.; 3]);
    assert!(frame(view, 8) > 0);
    let [early, second, third] = first_three(view);
    assert!(early > 0. && early < 1.);
    assert_eq!([second, third], [0.; 2]);
    assert!(frame(view, 16) > 0);
    let [first, second, third] = first_three(view);
    assert!(first > early && first < 1.);
    assert!(second > 0. && second < first);
    assert_eq!(third, 0.);
    assert!(frame(view, 16) > 0);
    let [first, second, third] = first_three(view);
    assert!(first < 1. && first > second && second > third && third > 0.);

    scroll(view, pointer, -200.);
    assert!(view.debug_bounds(FIRST).is_none());
    assert!(view.debug_bounds(LAST).is_some());
    assert_eq!(hover_alpha(view, LAST), 1.);
    scroll(view, pointer, 200.);
    assert!(view.debug_bounds(LAST).is_none());
    assert_eq!(first_three(view), [1.; 3]);
    frame(view, 16);
    assert_idle(view);
    assert_eq!(first_three(view), [1.; 3]);
}

#[gpui::test]
fn last_visible_link_finishes_without_waiting_for_offscreen_rows(cx: &mut TestAppContext) {
    let fixture = ten_links();
    let view = open(cx, &fixture);
    assert!(frame(view, 80) > 0);
    let fifth = hover_alpha(view, FIFTH);
    assert!(fifth > 0. && fifth < 1.);
    // The fifth row starts at 64ms and finishes at 224ms.
    assert!(frame(view, 144) > 0);
    assert_eq!(alpha(view, FIFTH), 1.);
    assert_idle(view);
}

#[gpui::test]
fn single_link_is_immediately_visible_and_idle(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let view = open(cx, &fixture);
    assert!(view.debug_bounds(SECOND).is_none());
    assert_eq!(alpha(view, FIRST), 1.);
    frame(view, 16);
    assert_idle(view);
}

#[gpui::test]
fn reduction_settles_visible_links_without_replay(cx: &mut TestAppContext) {
    let fixture = ten_links();
    let view = open(cx, &fixture);
    assert!(frame(view, 24) > 0);
    let [first, second, third] = first_three(view);
    assert!(first < 1. && first > second && second > 0.);
    assert_eq!(third, 0.);
    view.update(|_, cx| cx.set_reduce_motion(true));
    view.run_until_parked();
    assert_eq!(first_three(view), [1.; 3]);
    frame(view, 16);
    assert_idle(view);
    view.update(|_, cx| cx.set_reduce_motion(false));
    view.run_until_parked();
    assert_eq!(first_three(view), [1.; 3]);
    assert_idle(view);
}
