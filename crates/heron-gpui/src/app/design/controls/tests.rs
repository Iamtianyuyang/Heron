use std::{cell::Cell, rc::Rc};

use gpui::{
    div, point, prelude::*, px, rgb, ClickEvent, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers,
    MouseButton, TestAppContext, VisualTestContext, Window,
};

use super::super::tests::{assert_idle, frame};
use super::super::tokens;
use super::{card, panel_button, text_button, tool_slider, TOOL_HEIGHT, TOOL_WIDTH};

mod scene;

struct Track {
    selected: Option<usize>,
    count: usize,
}

impl Render for Track {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .w(px(TOOL_WIDTH * self.count as f32))
            .h(px(TOOL_HEIGHT))
            .child(tool_slider(self.selected, self.count))
    }
}

fn slider_left(view: &mut VisualTestContext) -> Option<f32> {
    view.update(|window, _| {
        let scale = window.scale_factor();
        let pieces: Vec<_> = window
            .painted_quads()
            .into_iter()
            .filter(|quad| quad.background == gpui::Background::from(rgb(tokens::ACCENT_SOFT)))
            .collect();
        let bounds = pieces.first()?.bounds;
        assert_eq!(bounds.size.width.as_f32(), TOOL_WIDTH * scale);
        assert_eq!(bounds.size.height.as_f32(), TOOL_HEIGHT * scale);
        let mut area = 0.;
        for (index, piece) in pieces.iter().enumerate() {
            assert_eq!(piece.bounds, bounds);
            let visible = bounds.intersect(&piece.content_mask.bounds);
            assert!(!visible.is_empty());
            for other in &pieces[..index] {
                assert!(visible.intersect(&other.content_mask.bounds).is_empty());
            }
            area += visible.size.width.as_f32() * visible.size.height.as_f32();
        }
        assert!((area - TOOL_WIDTH * TOOL_HEIGHT * scale * scale).abs() < 0.001);
        Some(bounds.origin.x.as_f32() / scale)
    })
}

#[gpui::test]
fn slider_preserves_velocity_on_reversal_and_stops_at_rest(cx: &mut TestAppContext) {
    assert_eq!((TOOL_WIDTH, TOOL_HEIGHT), (44., 24.));
    let (track, view) = cx.add_window_view(|_, _| Track {
        selected: Some(0),
        count: 3,
    });
    assert_eq!(slider_left(view), Some(0.));
    track.update(view, |track, cx| {
        track.selected = Some(2);
        cx.notify();
    });
    view.run_until_parked();
    assert!(frame(view, 45) > 0);
    let before = slider_left(view).unwrap();
    assert!(before > 0. && before < TOOL_WIDTH);
    track.update(view, |track, cx| {
        track.selected = Some(0);
        cx.notify();
    });
    view.run_until_parked();
    assert_eq!(slider_left(view), Some(before));
    assert!(frame(view, 5) > 0);
    assert!(slider_left(view).unwrap() > before);
    frame(view, 1000);
    assert_eq!(slider_left(view), Some(0.));
    assert_idle(view);
}

#[gpui::test]
fn reduced_motion_and_changed_tool_availability_leave_no_stale_slider(cx: &mut TestAppContext) {
    let (track, view) = cx.add_window_view(|_, _| Track {
        selected: Some(0),
        count: 3,
    });
    track.update(view, |track, cx| {
        track.selected = Some(2);
        cx.notify();
    });
    view.run_until_parked();
    frame(view, 50);
    view.update(|_, cx| cx.set_reduce_motion(true));
    view.run_until_parked();
    assert_eq!(slider_left(view), Some(2. * TOOL_WIDTH));
    frame(view, 16);
    assert_idle(view);
    track.update(view, |track, cx| {
        track.count = 2;
        track.selected = None;
        cx.notify();
    });
    view.run_until_parked();
    assert_eq!(slider_left(view), None);
    track.update(view, |track, cx| {
        track.selected = Some(1);
        cx.notify();
    });
    view.run_until_parked();
    assert_eq!(slider_left(view), Some(TOOL_WIDTH));
    assert_eq!(frame(view, 16), 0);
    view.update(|_, cx| cx.set_reduce_motion(false));
    view.run_until_parked();
    assert_eq!(slider_left(view), Some(TOOL_WIDTH));
    assert_idle(view);
}

struct Toolbar {
    enabled: bool,
    activations: usize,
}

impl Render for Toolbar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let activate = cx.listener(|toolbar, _: &ClickEvent, _, cx| {
            toolbar.activations += 1;
            cx.notify();
        });
        div().size_full().child(
            panel_button("desk-toggle-sidebar", self.enabled, activate)
                .expanded(self.activations % 2 == 1),
        )
    }
}

fn press_key(view: &mut VisualTestContext, name: &str) -> Keystroke {
    let stroke = Keystroke {
        key: name.into(),
        ..Default::default()
    };
    view.simulate_event(KeyDownEvent {
        keystroke: stroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    stroke
}

#[gpui::test]
fn panel_tracks_native_activation_and_cancels_on_blur_or_disable(cx: &mut TestAppContext) {
    let (bar, view) = cx.add_window_view(|_, _| Toolbar {
        enabled: true,
        activations: 0,
    });
    let bounds = view.debug_bounds("desk-toggle-sidebar").unwrap();
    assert_eq!(bounds.size, gpui::size(px(32.), px(32.)));
    let center = bounds.center();
    view.simulate_mouse_down(center, MouseButton::Left, Modifiers::none());
    frame(view, 50);
    assert_eq!(view.debug_bounds("desk-toggle-sidebar"), Some(bounds));
    view.simulate_mouse_up(
        center + point(px(32.), px(0.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    assert_eq!(bar.read_with(view, |bar, _| bar.activations), 0);
    view.simulate_click(center, Modifiers::none());
    for name in ["enter", "space"] {
        let keystroke = press_key(view, name);
        view.simulate_event(KeyUpEvent { keystroke });
    }
    assert_eq!(bar.read_with(view, |bar, _| bar.activations), 3);
    let keystroke = press_key(view, "space");
    view.update(|window, cx| window.blur(cx));
    view.run_until_parked();
    view.simulate_event(KeyUpEvent { keystroke });
    frame(view, 1000);
    assert_eq!(frame(view, 16), 0);
    view.simulate_mouse_down(center, MouseButton::Left, Modifiers::none());
    bar.update(view, |bar, cx| {
        bar.enabled = false;
        cx.notify();
    });
    view.run_until_parked();
    view.simulate_mouse_up(center, MouseButton::Left, Modifiers::none());
    view.simulate_click(center, Modifiers::none());
    let keystroke = press_key(view, "space");
    view.simulate_event(KeyUpEvent { keystroke });
    assert_eq!(bar.read_with(view, |bar, _| bar.activations), 3);
}

#[gpui::test]
fn panel_rejects_release_after_deactivation_or_temporary_disable(cx: &mut TestAppContext) {
    let (bar, view) = cx.add_window_view(|_, _| Toolbar {
        enabled: true,
        activations: 0,
    });
    view.update(|window, _| window.activate_window());
    view.run_until_parked();
    let center = view.debug_bounds("desk-toggle-sidebar").unwrap().center();
    view.simulate_mouse_down(center, MouseButton::Left, Modifiers::none());
    view.deactivate_window();
    view.update(|window, _| window.activate_window());
    view.run_until_parked();
    view.simulate_mouse_up(center, MouseButton::Left, Modifiers::none());
    assert_eq!(bar.read_with(view, |bar, _| bar.activations), 0);
    view.simulate_mouse_down(center, MouseButton::Left, Modifiers::none());
    for enabled in [false, true] {
        bar.update(view, |bar, cx| {
            bar.enabled = enabled;
            cx.notify();
        });
        view.run_until_parked();
    }
    view.simulate_mouse_up(center, MouseButton::Left, Modifiers::none());
    assert_eq!(bar.read_with(view, |bar, _| bar.activations), 0);
    view.simulate_click(center, Modifiers::none());
    assert_eq!(bar.read_with(view, |bar, _| bar.activations), 1);
}

#[derive(Default)]
struct TextToolbar {
    target: Option<&'static str>,
    activations: Rc<Cell<usize>>,
    label: Rc<Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
}

impl Render for TextToolbar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = self.label.clone();
        let button = div()
            .on_children_prepainted(move |children, _, _| label.set(children.last().copied()))
            .id(self.target.unwrap_or("disabled"))
            .debug_selector(|| "text-button".into())
            .flex()
            .items_center()
            .justify_center()
            .w(px(32.))
            .h(px(28.))
            .text_size(px(tokens::CAPTION));
        let item = if self.target.is_some() {
            let button =
                button.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default());
            text_button(
                button,
                "保存",
                cx.listener(|bar, _, _, _| bar.activations.set(bar.activations.get() + 1)),
            )
            .into_any_element()
        } else {
            button.child("保存").into_any_element()
        };
        div().size_full().child(item)
    }
}

#[gpui::test]
fn text_button_releases_outside_and_cancels_on_disable_or_blur(cx: &mut TestAppContext) {
    let (bar, view) = cx.add_window_view(|_, _| TextToolbar {
        target: Some("save"),
        ..Default::default()
    });
    view.update(|window, _| window.activate_window());
    view.run_until_parked();
    let bounds = view.debug_bounds("text-button").unwrap();
    let center = bounds.center();
    let activations = bar.read_with(&*view, |bar, _| bar.activations.clone());
    view.simulate_mouse_down(center, MouseButton::Left, Modifiers::none());
    assert!(frame(view, 45) > 0);
    assert_eq!(view.debug_bounds("text-button"), Some(bounds));
    view.simulate_mouse_up(
        center + point(px(32.), px(0.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    frame(view, 1000);
    assert_idle(view);
    for replacement in [None, Some("other")] {
        view.simulate_mouse_down(center, MouseButton::Left, Modifiers::none());
        for target in [replacement, Some("save")] {
            bar.update(view, |bar, cx| {
                bar.target = target;
                cx.notify();
            });
            view.run_until_parked();
        }
        view.simulate_mouse_up(center, MouseButton::Left, Modifiers::none());
    }
    view.simulate_mouse_down(center, MouseButton::Left, Modifiers::none());
    view.deactivate_window();
    view.update(|window, _| window.activate_window());
    view.run_until_parked();
    view.simulate_mouse_up(center, MouseButton::Left, Modifiers::none());
    view.update(|window, cx| window.focus_next(cx));
    view.run_until_parked();
    let keystroke = press_key(view, "space");
    assert!(frame(view, 45) > 0);
    view.update(|window, cx| window.blur(cx));
    view.run_until_parked();
    view.simulate_event(KeyUpEvent { keystroke });
    assert_eq!(activations.get(), 0);
    view.update(|window, cx| window.focus_next(cx));
    view.run_until_parked();
    for name in ["enter", "space"] {
        let keystroke = press_key(view, name);
        view.simulate_event(KeyUpEvent { keystroke });
    }
    assert_eq!(activations.get(), 2);
    view.simulate_click(center, Modifiers::none());
    assert_eq!(activations.get(), 3);
    frame(view, 1000);
    assert_idle(view);
}

struct TabRow {
    activations: Rc<Cell<usize>>,
}

impl Render for TabRow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let activations = self.activations.clone();
        div()
            .flex()
            .child(text_button(
                div()
                    .id("tab-save")
                    .debug_selector(|| "tab-save".into())
                    .w(px(40.))
                    .h(px(28.))
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default()),
                "保存",
                cx.listener(move |_, _: &ClickEvent, _, _| {
                    activations.set(activations.get() + 1);
                }),
            ))
            .child(panel_button(
                "tab-disabled",
                false,
                cx.listener(|_, _: &ClickEvent, _, _| {}),
            ))
    }
}

#[gpui::test]
fn default_text_button_is_a_tab_stop_and_disabled_panel_button_is_skipped(cx: &mut TestAppContext) {
    let activations = Rc::new(Cell::new(0));
    let count = activations.clone();
    let (_, view) = cx.add_window_view(move |_, _| TabRow { activations: count });
    view.update(|window, _| window.activate_window());
    view.run_until_parked();
    view.update(|window, cx| window.focus_next(cx));
    view.run_until_parked();
    let keystroke = press_key(view, "enter");
    view.simulate_event(KeyUpEvent { keystroke });
    assert_eq!(activations.get(), 1);
    view.update(|window, cx| window.focus_next(cx));
    view.run_until_parked();
    let keystroke = press_key(view, "space");
    view.simulate_event(KeyUpEvent { keystroke });
    assert_eq!(activations.get(), 2);
}

struct Summary {
    top: f32,
}

impl Render for Summary {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let content = tokens::surface()
            .debug_selector(|| "summary-surface".into())
            .w_full()
            .h(px(56.));
        div()
            .w(px(180.))
            .pt(px(self.top))
            .child(card("summary", content))
    }
}

#[gpui::test]
fn card_lifts_only_its_surface_and_rests_when_deactivated(cx: &mut TestAppContext) {
    let (_, view) = cx.add_window_view(|_, _| Summary { top: 8. });
    view.update(|window, _| window.activate_window());
    view.run_until_parked();
    let before = view.debug_bounds("summary-surface").unwrap();
    view.simulate_mouse_move(before.center(), None, Modifiers::none());
    assert!(frame(view, 1000) > 0);
    let lifted = view.debug_bounds("summary-surface").unwrap();
    assert_eq!(lifted, before + point(px(0.), px(-2.)));
    assert_eq!(frame(view, 16), 0);
    view.deactivate_window();
    assert_eq!(view.debug_bounds("summary-surface"), Some(before));
    assert_eq!(frame(view, 16), 0);
}
