use gpui::{
    canvas, Div, Hsla, Interactivity, SharedString, Stateful, StyleRefinement, TransformationMatrix,
};

use super::*;

#[derive(IntoElement)]
pub(in crate::app) struct TextButton {
    button: Stateful<Div>,
    label: Option<SharedString>,
    content: Option<gpui::AnyElement>,
    keyboard: bool,
    animate_press: bool,
    tint: u32,
    on_click: Activation,
    focus: Option<FocusHandle>,
    press_key: Option<ElementId>,
}

pub(in crate::app) fn text_button(
    button: Stateful<Div>,
    label: impl Into<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> TextButton {
    TextButton {
        button,
        label: Some(label.into()),
        content: None,
        keyboard: true,
        animate_press: true,
        tint: tokens::ACCENT,
        on_click: Box::new(on_click),
        focus: None,
        press_key: None,
    }
}

pub(in crate::app) fn press_button(
    button: Stateful<Div>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> TextButton {
    TextButton {
        button,
        label: None,
        content: None,
        keyboard: true,
        animate_press: true,
        tint: tokens::ACCENT,
        on_click: Box::new(on_click),
        focus: None,
        press_key: None,
    }
}

impl TextButton {
    /// Persistent navigation is already marked by the active underline.
    pub(in crate::app) fn immediate_feedback(mut self) -> Self {
        self.animate_press = false;
        self
    }

    pub(in crate::app) fn on_accent(mut self) -> Self {
        self.tint = tokens::TEXT;
        self
    }

    pub(in crate::app) fn with_focus_handle(mut self, focus: FocusHandle) -> Self {
        self.focus = Some(focus);
        self
    }

    pub(in crate::app) fn with_press_key(mut self, key: ElementId) -> Self {
        self.press_key = Some(key);
        self
    }

    pub(in crate::app) fn with_content(mut self, content: impl IntoElement) -> Self {
        self.content = Some(content.into_any_element());
        self
    }
}

impl Styled for TextButton {
    fn style(&mut self) -> &mut StyleRefinement {
        self.button.style()
    }
}

impl InteractiveElement for TextButton {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.button.interactivity()
    }
}

impl StatefulInteractiveElement for TextButton {
    fn focusable(mut self) -> Self {
        self.keyboard = true;
        self
    }
}

pub(super) struct Plate {
    size: gpui::Size<gpui::Pixels>,
    key: SharedString,
    data: String,
}

impl Plate {
    fn new(size: gpui::Size<gpui::Pixels>) -> Self {
        let width = size.width.as_f32();
        let height = size.height.as_f32();
        let radius = tokens::CONTROL_RADIUS;
        Self {
            size,
            key: format!("heron-press-{width}-{height}").into(),
            data: format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}">
                    <rect width="{width}" height="{height}" rx="{radius}"/>
                </svg>"#
            ),
        }
    }
}

fn plate(press: Entity<Press>, progress: f32, pressed: bool, tint: u32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let alpha = if pressed { 1. } else { progress.clamp(0., 1.) };
            if alpha == 0. || bounds.is_empty() {
                return;
            }
            let cache = &press.read(cx).plate;
            if cache
                .borrow()
                .as_ref()
                .is_none_or(|plate| plate.size != bounds.size)
            {
                cache.replace(Some(Plate::new(bounds.size)));
            }
            let cached = cache.borrow();
            let plate = cached.as_ref().expect("nonempty button has a plate");
            let center = bounds.center();
            let factor = press_scale(progress);
            let scale = window.scale_factor();
            let transform = TransformationMatrix::unit()
                .translate(center.scale(scale))
                .scale(size(factor, factor))
                .translate(center.scale(-scale));
            let _ = window.paint_svg(
                bounds,
                plate.key.clone(),
                Some(plate.data.as_bytes()),
                transform,
                Hsla::from(rgb(tint)).opacity(0.14 * alpha),
                cx,
            );
        },
    )
    .size_full()
}

impl RenderOnce for TextButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = Element::id(&self.button).expect("stateful button has an id");
        let key = self
            .press_key
            .unwrap_or_else(|| ElementId::NamedChild(id.into(), "text-press".into()));
        let focus = self.focus;
        let press =
            window.use_keyed_state(key, cx, |window, cx| Press::with_focus(window, cx, focus));
        let state = press.read(cx);
        let pressed = state.source.is_some();
        let animate = self.animate_press
            && !cx.reduce_motion()
            && window.is_visible()
            && (pressed || state.cancelled.is_none());
        let animation = motion::spring(if pressed && animate { 1. } else { 0. }, animate);
        let button = self.button.when(self.keyboard, |button| {
            button
                .track_focus(&state.focus)
                .tab_stop(true)
                .focus_visible(|style| {
                    style.shadow(vec![BoxShadow::new(
                        px(0.),
                        px(0.),
                        rgb(tokens::ACCENT).into(),
                    )
                    .spread_radius(px(2.))
                    .inset()])
                })
        });
        Press::bind(button, press.clone(), self.on_click, true)
            .child(
                div()
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .size_full()
                    .with_spring("press", animation, move |layer, progress| {
                        layer.child(plate(press, progress, pressed, self.tint))
                    }),
            )
            .when_some(self.label, |element, label| element.child(label))
            .when_some(self.content, |element, content| element.child(content))
    }
}
