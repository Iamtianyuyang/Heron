use super::*;
use motion::{ease, progress, CONFIRM, PRESS};

mod placement;
#[cfg(test)]
mod tests;

type Rect = Bounds<Pixels>;

/// 端口三态图标（design/s3-toggle-and-resize.md §一）：可新建描加号、可断开描减号、
/// 拒绝态端口变灰。改接（redirect）不描，避免与「松开改接」混淆。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app::reading_pair::anchors::blocks) enum Glyph {
    Plus,
    Minus,
    Refuse,
    None,
}

#[derive(Clone, Copy)]
pub(in crate::app::reading_pair::anchors::blocks) struct Snap {
    pub(in crate::app::reading_pair::anchors::blocks) target: usize,
    pub(in crate::app::reading_pair::anchors::blocks) paper: usize,
    pub(in crate::app::reading_pair::anchors::blocks) code: usize,
    pub(in crate::app::reading_pair::anchors::blocks) color: u32,
    pub(in crate::app::reading_pair::anchors::blocks) verb: &'static str,
    pub(in crate::app::reading_pair::anchors::blocks) refused: Option<&'static str>,
    pub(in crate::app::reading_pair::anchors::blocks) glyph: Glyph,
}

pub(super) fn trace(route: &Route, color: u32, fraction: f32, window: &mut Window) {
    window.request_animation_frame();
    let Some(center) = route.at(fraction) else {
        return;
    };
    let radius = px(3.5);
    let dot = Rect::new(
        center - point(radius, radius),
        size(radius * 2., radius * 2.),
    );
    window.paint_quad(
        fill(dot, rgb(tokens::PANEL))
            .corner_radii(radius)
            .border_widths(px(1.5))
            .border_color(rgb(color)),
    );
}

impl Overlay {
    pub(in crate::app::reading_pair::anchors::blocks) fn redirect_snap(
        &self,
        wire: &Wire,
        target: usize,
        refused: Option<&'static str>,
    ) -> Snap {
        let (paper, code) = if self.ports[target].endpoint.paper {
            (target, wire.code)
        } else {
            (wire.paper, target)
        };
        Snap {
            target,
            paper,
            code,
            color: self.ports[paper].color,
            verb: "松开改接",
            refused,
            glyph: Glyph::None,
        }
    }

    pub(super) fn feedback(
        &self,
        app: &HeronApp,
        snap: Option<Snap>,
        badges: &parameters::Badges,
        window: &mut Window,
        cx: &gpui::App,
    ) -> Option<Bubble> {
        let anchors = &app.reading_pair.as_ref()?.anchors;
        let mut state = anchors.blocks.callout.borrow_mut();
        let now = cx.background_executor().now();
        let reduced = cx.reduce_motion();
        let blocked = anchors.blocks.refusal.as_deref();
        let snap = snap.or_else(|| {
            let id = blocked?;
            let wire = self
                .wires
                .iter()
                .find(|wire| wire.id == id && wire.stroke != Stroke::Omitted)?;
            let note = app
                .page_links()
                .any(|(_, link, _)| link.id == id && !link.note.is_empty());
            let reason = if note {
                "含批注，无法改接"
            } else {
                "此关联无法改接"
            };
            Some(self.redirect_snap(wire, wire.code, Some(reason)))
        });
        let Some(snap) = snap else {
            return state.leave(now, reduced, window);
        };
        let port = self.ports.get(snap.target)?;
        let label = snap.label(
            self.code_lines
                .get(snap.target)
                .copied()
                .filter(|&line| line > 0),
        );
        let color = if snap.refused.is_some() {
            MUTED
        } else {
            snap.color
        };
        let route = if let Some(wire) = self
            .wires
            .iter()
            .find(|wire| wire.paper == snap.paper && wire.code == snap.code)
        {
            self.route(wire)
        } else {
            planner::Planner::new(app, anchors.layout.get()?, &self.ports, &self.keys)
                .plan(snap.paper, snap.code)
        };
        let entering = state.enter(&port.endpoint, &label, now, reduced).map(ease);
        if blocked.is_none() {
            snap.paint(port, &route, entering, window);
        }
        if entering.is_some() && (!state.no_space || snap.refused.is_none()) {
            window.request_animation_frame();
        }
        let alpha = entering.unwrap_or(1.);
        if state.no_space {
            return None;
        }
        if let Some(last) = &mut state.last {
            last.amount = alpha;
            return Some(last.clone());
        }
        let mut bubble = Bubble::new(label, color, window);
        let Some(rect) = self.place_bubble(app, badges, snap, &route, bubble.rect.size) else {
            state.no_space = true;
            return None;
        };
        bubble.rect = rect;
        bubble.offset = if bubble.rect.center().y < port.center.y {
            2.
        } else {
            -2.
        };
        bubble.amount = alpha;
        state.last = Some(bubble.clone());
        Some(bubble)
    }
}

impl Snap {
    fn label(self, line: Option<u32>) -> SharedString {
        if let Some(reason) = self.refused {
            return reason.into();
        }
        let verb = self.verb;
        match line {
            Some(line) => format!("{verb} L{line}").into(),
            None => format!("{verb}原文").into(),
        }
    }

    fn paint(self, port: &Port, route: &Route, entering: Option<f32>, window: &mut Window) {
        if self.refused.is_some() {
            if let Some(path) = route.build(1.5, true) {
                window.paint_path(path, rgb(tokens::MUTED));
            }
            return;
        }
        if let Some(path) = route.build(2., false) {
            window.paint_path(path, rgb(self.color));
        }
        // A socket shows the incoming tone without recoloring the destination frame.
        let radius = px(7.5);
        let rim = Rect::new(
            port.center - point(radius, radius),
            size(radius * 2., radius * 2.),
        );
        window.paint_quad(
            fill(rim, rgba(0))
                .border_widths(px(1.6))
                .border_color(rgb(self.color))
                .corner_radii(radius),
        );
        if let Some(t) = entering {
            let radius = px(8. + t * 3.);
            let ring = Rect::new(
                port.center - point(radius, radius),
                size(radius * 2., radius * 2.),
            );
            window.paint_quad(
                fill(ring, rgba(0))
                    .border_widths(px(1.5))
                    .border_color(rgba((self.color << 8) | (190. * (1. - t)) as u32))
                    .corner_radii(radius),
            );
        }
    }
}

impl Overlay {
    /// 断线回缩 / 撤销拉出（design/s3-toggle-and-resize.md §四.2、§四.3）。
    /// 断开：整条线在 210ms 内从论文端口那头往回缩；撤销：同方向从端口拉出。
    pub(super) fn paint_retract(&self, app: &HeronApp, window: &mut Window, cx: &gpui::App) {
        let Some(pair) = &app.reading_pair else {
            return;
        };
        let mut slot = pair.anchors.motion.retract.borrow_mut();
        let Some(retract) = slot.as_ref() else {
            return;
        };
        let now = cx.background_executor().now();
        let Some(t) = progress(retract.start, now, motion::TRAVEL) else {
            *slot = None;
            return;
        };
        let (Some(route), color) = (retract.route.as_ref(), retract.color) else {
            window.request_animation_frame();
            return;
        };
        window.request_animation_frame();
        let eased = ease(t);
        let fraction = if retract.outward { eased } else { 1. - eased };
        if fraction <= 0. {
            return;
        }
        if let Some(path) = route.up_to(fraction, 1.25) {
            window.paint_path(path, rgb(color));
        }
        // 线头跟着走：回缩时收进端口，拉出时从端口探出来。
        if let Some(tip) = route.at(fraction) {
            let radius = px(2.6);
            window.paint_quad(
                fill(
                    Rect::new(tip - point(radius, radius), size(radius * 2., radius * 2.)),
                    rgb(color),
                )
                .corner_radii(radius),
            );
        }
    }
}

#[derive(Default)]
pub(in crate::app::reading_pair::anchors) struct Callout {
    target: Option<(Endpoint, SharedString)>,
    start: Option<Instant>,
    exit: Option<Instant>,
    last: Option<Bubble>,
    no_space: bool,
}

impl Callout {
    pub(in crate::app::reading_pair::anchors) fn interrupt(&mut self, held: bool) {
        let target = if held { self.target.take() } else { None };
        *self = Self {
            target,
            ..Self::default()
        };
    }

    pub(in crate::app::reading_pair::anchors) fn visible(&self) -> bool {
        self.target.is_some() || self.last.is_some()
    }

    fn enter(
        &mut self,
        endpoint: &Endpoint,
        label: &SharedString,
        now: Instant,
        reduced: bool,
    ) -> Option<f32> {
        if !self
            .target
            .as_ref()
            .is_some_and(|(old, text)| old == endpoint && text == label)
        {
            self.target = Some((endpoint.clone(), label.clone()));
            self.start = Some(now);
            self.exit = None;
            self.last = None;
            self.no_space = false;
        }
        if reduced {
            self.start = None;
        }
        progress(self.start?, now, CONFIRM)
    }

    fn leave(&mut self, now: Instant, reduced: bool, window: &mut Window) -> Option<Bubble> {
        self.target = None;
        let mut bubble = self.last.clone()?;
        let start = *self.exit.get_or_insert(now);
        if let Some(t) = progress(start, now, PRESS).filter(|_| !reduced) {
            bubble.amount *= 1. - ease(t);
            window.request_animation_frame();
            Some(bubble)
        } else {
            self.last = None;
            None
        }
    }
}

#[derive(Clone)]
pub(super) struct Bubble {
    rect: Rect,
    label: SharedString,
    color: u32,
    offset: f32,
    amount: f32,
}

impl Bubble {
    fn line(label: SharedString, alpha: u32, window: &Window) -> ShapedLine {
        let run = TextRun {
            len: label.len(),
            font: window.text_style().font(),
            color: rgba((tokens::TEXT << 8) | alpha).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        window
            .text_system()
            .shape_line(label, px(tokens::CAPTION), &[run], None)
    }

    fn new(label: SharedString, color: u32, window: &Window) -> Self {
        let width = Self::line(label.clone(), 255, window).width().ceil() + px(20.);
        Self {
            rect: Rect::new(Point::default(), size(width, px(24.))),
            label,
            color,
            offset: 0.,
            amount: 1.,
        }
    }

    pub(super) fn paint(mut self, window: &mut Window, cx: &mut gpui::App) {
        let alpha = (self.amount * 255.) as u32;
        self.rect.origin.y += px(self.offset * (1. - self.amount));
        window.paint_quad(
            fill(self.rect, rgba((tokens::PANEL << 8) | alpha))
                .border_widths(px(1.))
                .border_color(rgba((self.color << 8) | alpha))
                .corner_radii(px(tokens::CONTROL_RADIUS)),
        );
        let line = Self::line(self.label, alpha, window);
        let origin = point(self.rect.left() + px(10.), self.rect.top());
        let _ = line.paint(
            origin,
            self.rect.size.height,
            gpui::TextAlign::Left,
            None,
            window,
            cx,
        );
    }
}
