use super::*;
use gpui::{ContentMask, TestAppContext, VisualTestContext};

fn dense() -> Overlay {
    let mut overlay = Overlay {
        passive_ports: true,
        ..Overlay::default()
    };
    let mut add_port = |paper, x, y| {
        let center = point(px(x), px(y));
        let index = overlay.ports.len();
        overlay.ports.push(Port {
            endpoint: Endpoint {
                id: index.to_string(),
                paper,
            },
            bounds: Bounds::new(center, size(px(24.), px(20.))),
            center,
            color: PALETTE[4],
            active: false,
            enabled: true,
        });
        index
    };
    let mut code = 0;
    for index in 0..100 {
        let family = index == 0 || index == 99;
        if family || index % 7 == 1 {
            code = add_port(false, 972., 200. + 5. * index as f32);
        }
        let paper = add_port(
            true,
            120. + 100. * (index % 7) as f32,
            270. + 5. * index as f32,
        );
        overlay.wires.push(Wire {
            id: index.to_string(),
            paper,
            code,
            active: index == 99,
            stroke: if family { Stroke::Full } else { Stroke::Faint },
            color: 0x2563EB,
        });
    }
    overlay
}

fn prime(overlay: &Overlay) -> WirePaths {
    let mut cache = WirePaths::default();
    for index in 0..overlay.wires.len() {
        let (curve, _) = overlay.faint_stroke(index);
        cache.get_or_build(index, curve, Curve::build).unwrap();
    }
    cache
}

#[test]
fn replays_only_matching_geometry_color_scale_and_order_between_live_wires() {
    let mut overlay = dense();
    let range = overlay.faint_run().unwrap();
    assert_eq!(range, 1..99);
    assert!(overlay
        .new_layer(range.clone(), &WirePaths::default(), 1.)
        .is_none());
    let cache = prime(&overlay);
    let layer = overlay.new_layer(range.clone(), &cache, 1.).unwrap();
    assert_eq!(layer.strokes.len(), 98);
    let wire = &overlay.wires[1];
    let key = overlay.key_pair(wire);
    let start = overlay.ports[wire.paper].center;
    let end = overlay.ports[wire.code].center;
    let clipped = Route::clipped(start, end, &[(0., 0.2), (0.8, 1.)]);
    overlay.detours.insert(key.clone(), clipped);
    assert!(!overlay.matches_layer(&layer, range.clone(), 1.));
    assert!(overlay.new_layer(range.clone(), &cache, 1.).is_none());
    overlay.detours.remove(&key);
    for index in [0, 99] {
        overlay.ports[overlay.wires[index].paper].center.x += px(1.);
    }
    assert!(overlay.matches_layer(&layer, range.clone(), 1.));
    assert!(!overlay.matches_layer(&layer, range.clone(), 1.25));
    assert!(!overlay.matches_layer(&layer, 0..98, 1.));
    overlay.wires.swap(1, 2);
    assert!(!overlay.matches_layer(&layer, range.clone(), 1.));
    overlay.wires.swap(1, 2);
    let paper = overlay.wires[98].paper;
    overlay.ports[paper].color = PALETTE[2];
    assert!(!overlay.matches_layer(&layer, range.clone(), 1.));
    overlay.ports[paper].color = PALETTE[4];
    overlay.ports[paper].center.x += px(0.125);
    assert!(!overlay.matches_layer(&layer, range.clone(), 1.));
    assert!(overlay.new_layer(range.clone(), &cache, 1.).is_none());
    overlay.ports[paper].center.x -= px(0.125);
    let shared = overlay.wires[98].code;
    overlay.ports[shared].center.y -= px(38.);
    assert!(!overlay.matches_layer(&layer, range, 1.));
}

#[test]
fn routed_pick_uses_the_visible_segments_outside_the_endpoint_band() {
    let mut overlay = dense();
    overlay.wires.truncate(1);
    overlay.wire_tool = true;
    let wire = &overlay.wires[0];
    let start = point(px(475.), px(260.));
    let end = point(px(972.), px(260.));
    overlay.ports[wire.paper].center = start;
    overlay.ports[wire.code].center = end;
    let key = overlay.key_pair(wire);
    let lane = [start, point(px(475.), px(175.)), point(px(840.), px(175.))];
    overlay
        .detours
        .insert(key.clone(), Route::via(&lane, end, 7.));
    let on_lane = point(px(610.), px(175.));
    let in_text = point(px(610.), px(260.));
    assert_eq!(overlay.closest_wire(on_lane), Some("0"));
    assert_eq!(overlay.closest_wire(in_text), None);
    let partial = Route::clipped(start, end, &[(0., 0.1), (0.9, 1.)]);
    overlay.detours.insert(key, partial);
    assert_eq!(overlay.closest_wire(on_lane), None);
    assert_eq!(overlay.closest_wire(in_text), None);
    assert_eq!(overlay.closest_wire(point(px(952.), px(260.))), Some("0"));
}

#[test]
fn keeps_runs_separate_and_rejects_interaction_omissions_and_overflow() {
    let mut overlay = dense();
    overlay.wires[41].stroke = Stroke::Full;
    assert_eq!(overlay.faint_run(), Some(42..99));
    overlay.wires[41].stroke = Stroke::Faint;
    overlay.wires[41].active = true;
    assert_eq!(overlay.faint_run(), Some(42..99));
    overlay.wires[41].active = false;
    overlay.wires[41].stroke = Stroke::Omitted;
    assert_eq!(overlay.faint_run(), None);
    overlay.wires[41].stroke = Stroke::Faint;
    // 悬停中的线由实时绘制提亮，缓存层必须绕开它，且不得整段放弃缓存。
    let hovered = overlay.wires[40].code;
    assert_eq!(overlay.wires[42].code, hovered);
    assert_ne!(overlay.wires[43].code, hovered);
    assert_eq!(overlay.faint_run_excluding(Some(hovered)), Some(43..99));
    assert_eq!(
        overlay.faint_run_excluding(Some(overlay.wires[40].paper)),
        Some(41..99)
    );
    overlay.passive_ports = false;
    assert_eq!(overlay.faint_run(), None);
    overlay.passive_ports = true;
    overlay.wires.resize_with(paths::MAX_PATHS + 1, || Wire {
        id: String::new(),
        paper: 0,
        code: 1,
        active: false,
        stroke: Stroke::Faint,
        color: 0x2563EB,
    });
    assert_eq!(overlay.faint_run(), None);
    overlay.wires.truncate(4);
    assert_eq!(overlay.faint_run(), None);
}

struct Host {
    layer: Entity<WireLayer>,
    clip: Pixels,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let layer = self.layer.clone();
        let mask = ContentMask {
            bounds: Bounds::new(Point::default(), size(self.clip, px(800.))),
        };
        gpui::canvas(
            move |bounds, window, cx| {
                window.with_content_mask(Some(mask), |window| {
                    WireLayer::prepaint(layer, bounds, window, cx)
                })
            },
            move |_, mut element, window, cx| {
                window.with_content_mask(Some(mask), |window| element.paint(window, cx));
            },
        )
        .size_full()
    }
}

#[gpui::test]
fn cached_view_replays_until_mask_change_or_forced_refresh(cx: &mut TestAppContext) {
    let overlay = dense();
    let layer = overlay.new_layer(1..99, &prime(&overlay), 1.).unwrap();
    let (host, view) = cx.add_window_view(|_, cx| Host {
        layer: cx.new(|_| layer),
        clip: px(700.),
    });
    let paints = |view: &VisualTestContext| {
        host.read_with(view, |host, cx| host.layer.read(cx).paints.get())
    };
    assert_eq!(paints(view), 98);
    host.update_in(view, |_, _, cx| cx.notify());
    view.run_until_parked();
    assert_eq!(paints(view), 0);
    host.update_in(view, |host, _, cx| {
        host.clip = px(300.);
        cx.notify();
    });
    view.run_until_parked();
    assert_eq!(paints(view), 98);
    host.update_in(view, |_, window, _| window.refresh());
    view.run_until_parked();
    assert_eq!(paints(view), 98);
}
