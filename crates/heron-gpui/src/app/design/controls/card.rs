use gpui::{
    div, point, prelude::*, px, rgba, size, AnimationExt, AnyElement, App, Bounds, BoxShadow,
    ContentMask, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels, Point,
    Subscription, Window,
};

use super::super::{motion, tokens};

#[derive(IntoElement)]
struct Card {
    id: ElementId,
    content: AnyElement,
}

pub(in crate::app) fn card(
    id: impl Into<ElementId>,
    content: impl IntoElement,
) -> impl IntoElement {
    Card {
        id: id.into(),
        content: content.into_any_element(),
    }
}

struct Hover {
    inside: bool,
    exit_position: Point<Pixels>,
    _activation: Subscription,
}

impl Hover {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let activation = cx.observe_window_activation(window, |state, _, cx| {
            if state.inside {
                cx.notify();
            }
        });
        Self {
            inside: false,
            exit_position: window.mouse_position(),
            _activation: activation,
        }
    }
}

impl RenderOnce for Card {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let hover = window.use_keyed_state(self.id.clone(), cx, Hover::new);
        let state = hover.read(cx);
        // Movement listeners are suspended while inactive or reduced. Sample the
        // current pointer on resume and keep the last painted point for fade-out.
        let position = if state.inside {
            window.mouse_position()
        } else {
            state.exit_position
        };
        let animate = !cx.reduce_motion() && window.is_visible() && window.is_window_active();
        let target = if animate && state.inside { 1. } else { 0. };
        let listener = hover.clone();
        let layer = Lift {
            content: self.content,
            position,
            progress: 0.,
        };
        div()
            .id(self.id)
            .w_full()
            .min_w(px(0.))
            .flex_none()
            .on_hover(move |inside, _, cx| {
                listener.update(cx, |state, cx| {
                    state.inside = *inside;
                    if !*inside {
                        state.exit_position = position;
                    }
                    cx.notify();
                });
            })
            .when(animate, |root| {
                root.on_mouse_move(move |event, _, cx| {
                    if hover.read(cx).inside && position != event.position {
                        cx.notify(hover.entity_id());
                    }
                })
            })
            .child(layer.with_spring(
                "card-lift",
                motion::spring(target, animate),
                |mut layer, progress| {
                    layer.progress = progress.clamp(0., 1.);
                    layer
                },
            ))
    }
}

struct Lift {
    content: AnyElement,
    position: Point<Pixels>,
    progress: f32,
}

impl Element for Lift {
    type RequestLayoutState = ();
    type PrepaintState = Bounds<Pixels>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.content.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Bounds<Pixels> {
        let offset = point(px(0.), px(-2. * self.progress));
        window.with_element_offset(offset, |window| {
            self.content.prepaint(window, cx);
        });
        bounds + offset
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        surface: &mut Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if self.progress > 0. {
            let shade = rgba(tokens::BORDER_RGBA).opacity(self.progress);
            window.paint_drop_shadows(
                *surface,
                px(tokens::CARD_RADIUS).into(),
                &[BoxShadow::new(px(0.), px(3.), shade.into()).blur_radius(px(8.))],
            );
        }
        self.content.paint(window, cx);
        if self.progress > 0. {
            let bounds = surface.inset(px(tokens::GRID));
            let glow = rgba(tokens::HOVER_RGBA).opacity(self.progress);
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                window.paint_drop_shadows(
                    Bounds::centered_at(self.position, size(px(48.), px(48.))),
                    px(24.).into(),
                    &[BoxShadow::new(px(0.), px(0.), glow.into()).blur_radius(px(20.))],
                );
            });
        }
    }
}
