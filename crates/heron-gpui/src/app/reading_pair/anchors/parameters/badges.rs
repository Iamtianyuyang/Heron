use gpui::{CursorStyle, Hitbox, HitboxBehavior};

use super::layout::Rect;
use super::*;

mod placement;

const INKS: [u32; 6] = [0x006b66, 0xa0460c, 0x7046a4, 0x15559b, 0x9a375c, 0x4c641a];

pub(super) fn ink(tone: u8) -> u32 {
    INKS[tone as usize % INKS.len()]
}

/// One quick lift, then a softer landing. No repeated oscillation.
fn jump(t: f32) -> f32 {
    let phase = if t < 0.36 { t / 0.36 } else { (1. - t) / 0.64 };
    phase * phase * (3. - 2. * phase)
}

fn highlight(window: &mut Window, word: Rect, color: u32, active: bool, amount: f32) {
    let block = word.size.height > px(28.);
    let ink = gpui::Hsla::from(rgb(color));
    let opacity = (if active { 0.17 } else { 0.095 }) + amount * 0.14;
    let thickness = px(if active { 2. } else { 1.25 });
    let mut edges = gpui::Edges::default();
    if block {
        edges.left = thickness.min(word.size.width);
    } else {
        edges.bottom = thickness.min(word.size.height);
    }
    window.paint_quad(
        fill(
            word,
            ink.opacity(if block { opacity * 0.62 } else { opacity }),
        )
        .border_color(ink.opacity(if active { 1. } else { 0.82 }))
        .border_widths(edges)
        .corner_radii(px(2.5)),
    );
}

struct Endpoint {
    id: String,
    mark: Label,
    paper: bool,
    word: Rect,
    chip: Option<Rect>,
    hitbox: Option<Hitbox>,
}

#[derive(Default)]
pub(in crate::app::reading_pair::anchors) struct LayoutCache {
    view: Option<(gpui::ImageId, PageLayout, Rect, Pixels)>,
    obstacles: Vec<Rect>,
    labels: Vec<(bool, Label, Option<Rect>)>,
}

#[cfg(test)]
impl HeronApp {
    pub(in crate::app) fn drawn_marker(&self, id: &str, paper: bool) -> Option<Rect> {
        let key = self.reading_label(id)?.key;
        self.reading_pair
            .as_ref()?
            .anchors
            .badge_layout
            .borrow()
            .labels
            .iter()
            .find(|(side, label, _)| *side == paper && label.key == key)?
            .2
    }
}

impl Endpoint {
    fn width(&self) -> Pixels {
        px(16. + 7. * self.mark.number.ilog10() as f32)
    }

    fn new(link: &Link, mark: Label, word: Rect, paper: bool) -> Self {
        Self {
            id: link.id.clone(),
            mark,
            word,
            paper,
            chip: None,
            hitbox: None,
        }
    }
}

#[derive(Default)]
pub(in crate::app::reading_pair::anchors) struct Badges {
    endpoints: Vec<Endpoint>,
    occupied: Vec<Rect>,
    active: Option<usize>,
    cue: Option<(usize, Instant, bool)>,
    enabled: bool,
}

impl Badges {
    pub(in crate::app::reading_pair::anchors) fn label_bounds(
        &self,
    ) -> impl Iterator<Item = Rect> + '_ {
        self.endpoints.iter().filter_map(|target| target.chip)
    }

    pub(in crate::app::reading_pair::anchors) fn overlaps_label(&self, bounds: Rect) -> bool {
        self.label_bounds().any(|rect| rect.intersects(&bounds))
    }

    pub(in crate::app::reading_pair::anchors) fn new(app: &HeronApp, layout: PageLayout) -> Self {
        let mut badges = Self::default();
        let (Some(pair), Some(session)) = (&app.reading_pair, &app.session) else {
            return badges;
        };
        let index = &pair.anchors.parameters;
        if index.groups.labels.is_empty() {
            return badges;
        }
        badges.enabled =
            !app.paper_box_active() && !app.editing_paper_note() && !app.research_copy_open();
        badges.active = app
            .selected_link
            .as_deref()
            .and_then(|id| app.reading_label(id))
            .map(|mark| mark.key);
        badges.cue = pair
            .anchors
            .cue
            .as_ref()
            .filter(|(id, _, _)| app.selected_link.as_ref() == Some(id))
            .and_then(|(_, start, to_code)| badges.active.map(|key| (key, *start, !to_code)));
        app.reserve_margin_cards(layout.page, &mut badges.occupied);
        app.reserve_frame_controls(layout, &mut badges.occupied);
        let layouts = &app.editor_visible_layouts;
        let (Some((first, _)), Some((last, _))) = (layouts.first(), layouts.last()) else {
            return badges;
        };
        let first = app.editor_wrap.row(*first).start.line;
        let last = app.editor_wrap.row(*last).start.line;
        let mut unique = HashMap::new();
        for link_index in index.groups.visible(first, last) {
            let Some(link) = session.registry().file.links.get(link_index) else {
                continue;
            };
            if link.code.end as usize <= first || app.snapshot_ui.checkpoint_paper_stale(&link.id) {
                continue;
            }
            let Some(mark) = app.reading_label(&link.id) else {
                continue;
            };
            // A local ① only identifies a step within its own outer frame.
            // Do not project numbers from adjacent pages into this viewport.
            if let Some(root) = mark.root {
                let area = session.registry().file.regions[root].theory.area.as_ref();
                if area.is_none_or(|a| {
                    Some(a.page as usize) != pair.anchors.cache_key.map(|(_, p)| p + 1)
                }) {
                    continue;
                }
            }
            if let Some(&prior) = unique.get(&mark.key) {
                if app.selected_link.as_ref() == Some(&link.id) {
                    let endpoint: &mut Endpoint = &mut badges.endpoints[prior];
                    endpoint.id.clone_from(&link.id);
                }
                continue;
            }
            if let Some(code) = app.visible_code_bounds(&link.code) {
                unique.insert(mark.key, badges.endpoints.len());
                badges
                    .endpoints
                    .push(Endpoint::new(link, mark, code, false));
            }
        }
        badges
    }

    pub(in crate::app::reading_pair::anchors) fn paper(
        &mut self,
        link: &Link,
        mark: Label,
        word: Rect,
    ) {
        self.endpoints.push(Endpoint::new(link, mark, word, true));
    }

    pub(in crate::app::reading_pair::anchors) fn reserve_wire(
        &mut self,
        obstacles: impl Iterator<Item = Rect>,
        code: Rect,
    ) {
        if self.occupied.is_empty() && self.endpoints.is_empty() && !self.enabled {
            return;
        }
        self.occupied
            .extend(obstacles.map(|rect| rect.dilate(px(2.))));
        self.reserve_frame(code);
    }

    pub(in crate::app::reading_pair::anchors) fn reserve_frame(&mut self, bounds: Rect) {
        if self.occupied.is_empty() && self.endpoints.is_empty() && !self.enabled {
            return;
        }
        for horizontal in [bounds.left(), bounds.right()] {
            self.occupied.push(Bounds::new(
                point(horizontal - px(1.), bounds.top()),
                size(px(2.), bounds.size.height),
            ));
        }
        for vertical in [bounds.top(), bounds.bottom()] {
            self.occupied.push(Bounds::new(
                point(bounds.left(), vertical - px(1.)),
                size(bounds.size.width, px(2.)),
            ));
        }
    }

    pub(in crate::app::reading_pair::anchors) fn reserve_ports(
        &mut self,
        app: &HeronApp,
        layout: PageLayout,
        ports: impl Iterator<Item = Rect>,
    ) {
        if self.occupied.is_empty() {
            app.reserve_margin_cards(layout.page, &mut self.occupied);
            app.reserve_frame_controls(layout, &mut self.occupied);
        }
        self.occupied.extend(ports);
    }

    pub(in crate::app::reading_pair::anchors) fn reserve_count(
        &mut self,
        rect: Rect,
        paper: Option<(&RenderImage, Rect)>,
    ) -> bool {
        let padded = rect.dilate(px(1.));
        if self.occupied.iter().any(|area| padded.intersects(area))
            || self
                .endpoints
                .iter()
                .any(|target| padded.intersects(&target.word))
            || paper.is_some_and(|(image, page)| !layout::blank(image, page, padded))
        {
            return false;
        }
        self.occupied.push(padded);
        true
    }

    pub(in crate::app::reading_pair::anchors) fn place(
        &mut self,
        app: &HeronApp,
        page: PageLayout,
        window: &mut Window,
    ) {
        self.position(app, page);
        if self.enabled {
            for target in &mut self.endpoints {
                if let Some(rect) = target.chip {
                    target.hitbox = Some(window.insert_hitbox(
                        rect.dilate(px(1.)),
                        HitboxBehavior::BlockMouseExceptScroll,
                    ));
                }
            }
        }
    }

    #[cfg(test)]
    pub(in crate::app::reading_pair::anchors) fn cue_start(app: &HeronApp) -> Option<Instant> {
        let anchors = &app.reading_pair.as_ref().unwrap().anchors;
        Self::new(app, anchors.layout.get().unwrap())
            .cue
            .map(|(_, start, _)| start)
    }

    #[cfg(test)]
    pub(super) fn center(&self, paper: bool) -> Point<Pixels> {
        self.endpoints
            .iter()
            .find(|target| target.paper == paper)
            .unwrap()
            .chip
            .unwrap()
            .center()
    }

    pub(in crate::app::reading_pair::anchors) fn paint(
        self,
        entity: Entity<HeronApp>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let hover = self
            .endpoints
            .iter()
            .find(|target| {
                target
                    .hitbox
                    .as_ref()
                    .is_some_and(|hitbox| hitbox.is_hovered(window))
            })
            .map(|target| target.mark.key);
        let pulse = self
            .cue
            .filter(|_| !cx.reduce_motion())
            .and_then(|(key, start, paper)| {
                motion::progress(start, cx.background_executor().now(), motion::PARAMETER)
                    .map(|t| (key, paper, jump(t)))
            });
        let mut animating = false;
        for target in self.endpoints {
            let active = hover.or(self.active) == Some(target.mark.key);
            let amount = pulse
                .filter(|(key, paper, _)| *key == target.mark.key && *paper == target.paper)
                .map(|(_, _, amount)| {
                    animating = true;
                    amount
                })
                .unwrap_or_default();
            let color = ink(target.mark.tone);
            highlight(window, target.word, color, active, amount);
            let Some(mut rect) = target.chip else {
                continue;
            };
            // Only the drawing moves. The document, pointer target and
            // cached layout remain fixed throughout the acknowledgement.
            rect.origin.y -= px(3.5 * amount);
            if active || amount > 0. {
                window.paint_quad(
                    fill(
                        rect.dilate(px(1.5 + amount)),
                        gpui::Hsla::from(rgb(color)).opacity(0.16 + 0.15 * amount),
                    )
                    .corner_radii(px(12.)),
                );
            }
            window.paint_quad(fill(rect, rgb(color)).corner_radii(px(8.)));
            Self::paint_text(
                rect,
                target.mark.number.to_string().into(),
                0xffffff,
                window,
                cx,
            );
            let Some(hitbox) = target.hitbox else {
                continue;
            };
            window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
            let entity = entity.clone();
            window.on_mouse_event(move |event: &gpui::MouseDownEvent, phase, window, cx| {
                if phase.bubble()
                    && event.button == MouseButton::Left
                    && hitbox.contains(&event.position)
                    && hitbox.is_hovered_at(event.position, window)
                {
                    entity.update(cx, |app, cx| {
                        app.follow_badge(&target.id, target.paper, cx);
                    });
                    cx.stop_propagation();
                }
            });
        }
        if animating {
            window.request_animation_frame();
        }
    }

    pub(in crate::app::reading_pair::anchors) fn paint_label(
        rect: Rect,
        label: SharedString,
        color: u32,
        active: bool,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        window.paint_quad(
            fill(rect, rgb(PANEL))
                .border_color(rgb(color))
                .border_widths(px(if active { 1.5 } else { 1.25 }))
                .corner_radii(px(8.)),
        );
        Self::paint_text(rect, label, color, window, cx);
    }

    fn paint_text(
        rect: Rect,
        label: SharedString,
        color: u32,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let mut font = window.text_style().font();
        font.weight = gpui::FontWeight::SEMIBOLD;
        let run = TextRun {
            len: label.len(),
            font,
            color: rgb(color).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window
            .text_system()
            .shape_line(label, px(11.), &[run], None);
        let origin = point(rect.center().x - line.width() * 0.5, rect.top());
        let _ = line.paint(
            origin,
            rect.size.height,
            gpui::TextAlign::Left,
            None,
            window,
            cx,
        );
    }
}
