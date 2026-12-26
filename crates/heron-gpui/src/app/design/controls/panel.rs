use gpui::{
    div, prelude::*, px, rgb, size, svg, AnimationExt, App, BoxShadow, ClickEvent, ElementId,
    Entity, FocusHandle, MouseButton, Role, Subscription, Transformation, Window,
};

use super::super::{motion, tokens};

mod text;
pub(in crate::app) use text::{press_button, text_button, TextButton};

const PLATE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32">
    <rect x="1" y="1" width="30" height="30" rx="7"/>
</svg>"#;
const ICON: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"
    fill="none" stroke="black" stroke-width="1.5">
    <rect x="7.75" y="9.25" width="16.5" height="13.5" rx="2.5"/>
    <path d="M13.25 9.5V22.5"/>
</svg>"#;

type Activation = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub(in crate::app) struct PanelButton {
    id: ElementId,
    enabled: bool,
    expanded: bool,
    on_click: Activation,
}

pub(in crate::app) fn panel_button(
    id: impl Into<ElementId>,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> PanelButton {
    PanelButton {
        id: id.into(),
        enabled,
        expanded: false,
        on_click: Box::new(on_click),
    }
}

impl PanelButton {
    pub(in crate::app) fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = expanded;
        self
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Input {
    Pointer,
    Keyboard,
}

struct Press {
    focus: FocusHandle,
    source: Option<Input>,
    cancelled: Option<Input>,
    origin_blur: Option<Subscription>,
    plate: std::cell::RefCell<Option<text::Plate>>,
    _subscriptions: [Subscription; 2],
}

impl Press {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_focus(window, cx, None)
    }

    fn with_focus(window: &mut Window, cx: &mut Context<Self>, focus: Option<FocusHandle>) -> Self {
        let focus = focus.unwrap_or_else(|| cx.focus_handle().tab_stop(true));
        let blur = cx.on_blur(&focus, window, |state, _, cx| state.clear(cx));
        let activation = cx.observe_window_activation(window, |state, window, cx| {
            if !window.is_window_active() {
                state.clear(cx);
            }
        });
        Self {
            focus,
            source: None,
            cancelled: None,
            origin_blur: None,
            plate: Default::default(),
            _subscriptions: [blur, activation],
        }
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        if let Some(source) = self.source.take() {
            self.cancelled = Some(source);
            self.origin_blur = None;
            cx.notify();
        }
    }

    fn set(entity: &Entity<Self>, cx: &mut App, source: Input, pressed: bool) {
        if (entity.read(cx).source == Some(source)) != pressed {
            entity.update(cx, |state, cx| {
                if pressed && state.cancelled == Some(source) {
                    state.cancelled = None;
                }
                state.origin_blur = None;
                state.source = pressed.then_some(source);
                cx.notify();
            });
        }
    }

    fn bind(
        button: gpui::Stateful<gpui::Div>,
        press: Entity<Self>,
        on_click: Activation,
        watch_origin: bool,
    ) -> gpui::Stateful<gpui::Div> {
        let down = press.clone();
        let up = press.clone();
        let outside = press.clone();
        let key = press.clone();
        let release = press.clone();
        button
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                Self::set(&down, cx, Input::Pointer, true);
                if watch_origin {
                    // Keep the originating field alive until the action runs. Moving
                    // focus on mouse-down would cancel this very press on blur.
                    window.prevent_default();
                    let origin = window
                        .focused(cx)
                        .filter(|focus| focus != &down.read(cx).focus);
                    if let Some(origin) = origin {
                        down.update(cx, |state, cx| {
                            state.origin_blur =
                                Some(cx.on_blur(&origin, window, |state, _, cx| state.clear(cx)));
                        });
                    }
                }
            })
            .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                Self::set(&up, cx, Input::Pointer, false)
            })
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                Self::set(&outside, cx, Input::Pointer, false)
            })
            .on_key_down(move |event, _, cx| {
                let stroke = &event.keystroke;
                let active = matches!(stroke.key.as_str(), "enter" | "space")
                    && !stroke.modifiers.modified();
                Self::set(&key, cx, Input::Keyboard, active);
            })
            .on_key_up(move |_, _, cx| Self::set(&release, cx, Input::Keyboard, false))
            .on_click(
                move |event, window, cx| match (event, press.read(cx).cancelled) {
                    (ClickEvent::Mouse(_), Some(Input::Pointer))
                    | (ClickEvent::Keyboard(_), Some(Input::Keyboard)) => {}
                    _ => on_click(event, window, cx),
                },
            )
    }
}

fn press_scale(progress: f32) -> f32 {
    1. - 0.02 * progress.clamp(0., 1.)
}

fn face(expanded: bool, enabled: bool, progress: f32) -> impl IntoElement {
    let scale = press_scale(progress);
    let transform = Transformation::scale(size(scale, scale));
    let (plate, ink) = match (enabled, expanded) {
        (false, _) => (tokens::BG, tokens::DISABLED),
        (true, true) => (tokens::ACCENT_SOFT, tokens::ACCENT),
        (true, false) => (tokens::BG, tokens::TEXT),
    };
    div()
        .relative()
        .size_full()
        .children([(PLATE, plate), (ICON, ink)].map(|(data, color)| {
            svg()
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .size_full()
                .data(data)
                .text_color(rgb(color))
                .with_transformation(transform)
        }))
}

impl RenderOnce for PanelButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let expanded = self.expanded;
        let selector = self.id.clone();
        let id = if self.enabled {
            self.id.clone()
        } else {
            ElementId::NamedChild(self.id.clone().into(), "disabled".into())
        };
        let button = div()
            .id(id)
            .accessibility_id(self.id.to_string())
            .debug_selector(move || selector.to_string())
            .role(Role::Button)
            .aria_label(if expanded {
                "收起侧栏"
            } else {
                "展开侧栏"
            })
            .aria_expanded(expanded)
            .flex_none()
            .size(px(8. * tokens::GRID))
            .rounded(px(tokens::CONTROL_RADIUS));
        if !self.enabled {
            return button
                .aria_description("不可用")
                .child(face(expanded, false, 0.));
        }
        let press = window.use_keyed_state(self.id, cx, Press::new);
        let state = press.read(cx);
        let pressed = state.source.is_some();
        let animate = !cx.reduce_motion() && window.is_visible();
        let animation = motion::spring(if pressed && animate { 1. } else { 0. }, animate);
        let button = button
            .track_focus(&state.focus)
            .tab_stop(true)
            .focus_visible(|style| {
                style.shadow(vec![BoxShadow::new(
                    px(0.),
                    px(0.),
                    rgb(tokens::ACCENT).into(),
                )
                .spread_radius(px(2.))])
            })
            .cursor_pointer();
        Press::bind(button, press, self.on_click, false).child(
            div()
                .size_full()
                .when(pressed && !animate, |layer| layer.opacity(0.78))
                .with_spring("press", animation, move |layer, progress| {
                    layer.child(face(expanded, true, progress))
                }),
        )
    }
}
