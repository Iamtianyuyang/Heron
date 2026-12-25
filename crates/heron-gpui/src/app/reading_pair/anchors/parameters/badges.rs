use gpui::{CursorStyle, Hitbox, HitboxBehavior};

use super::layout::Rect;
use super::*;

struct Endpoint {
    id: String,
    mark: ParameterMark,
    paper: bool,
    word: Rect,
    chip: Option<Rect>,
    hitbox: Option<Hitbox>,
}

#[derive(Default)]
pub(in crate::app::reading_pair::anchors) struct LayoutCache {
    view: Option<(gpui::ImageId, PageLayout, Rect)>,
    obstacles: Vec<Rect>,
    labels: Vec<(bool, usize, Option<Rect>)>,
}

impl Endpoint {
    fn new(link: &Link, mark: ParameterMark, word: Rect, paper: bool) -> Self {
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
    cue: Option<(usize, Instant)>,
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
        if index.by_line.is_empty() {
            return badges;
        }
        badges.enabled =
            !app.paper_box_active() && !app.editing_paper_note() && !app.research_copy_open();
        badges.active = app
            .selected_link
            .as_deref()
            .and_then(|id| app.parameter_mark(id))
            .map(|mark| mark.number);
        badges.cue = pair
            .anchors
            .cue
            .as_ref()
            .filter(|(id, _)| app.selected_link.as_ref() == Some(id))
            .and_then(|(_, start)| badges.active.map(|number| (number, *start)));
        app.reserve_margin_cards(layout.page, &mut badges.occupied);
        app.reserve_frame_controls(layout, &mut badges.occupied);
        let layouts = &app.editor_visible_layouts;
        let (Some((first, _)), Some((last, _))) = (layouts.first(), layouts.last()) else {
            return badges;
        };
        let visible =
            app.editor_wrap.row(*first).start.line..=app.editor_wrap.row(*last).start.line;
        let mut unique = HashMap::new();
        for &link_index in index.by_line.range(visible).flat_map(|(_, links)| links) {
            let Some(link) = session.registry().file.links.get(link_index) else {
                continue;
            };
            let Some(mark) = app.parameter_mark(&link.id) else {
                continue;
            };
            if let Some(&prior) = unique.get(&mark.number) {
                if app.selected_link.as_ref() == Some(&link.id) {
                    let endpoint: &mut Endpoint = &mut badges.endpoints[prior];
                    endpoint.id.clone_from(&link.id);
                }
                continue;
            }
            if let Some(code) = app.visible_code_bounds(&link.code) {
                unique.insert(mark.number, badges.endpoints.len());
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
        mark: ParameterMark,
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
            .map(|(_, start)| start)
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

    pub(super) fn position(&mut self, app: &HeronApp, page: PageLayout) {
        if self.endpoints.is_empty() {
            return;
        }
        let Some(pdf) = app.document.as_ref().and_then(|doc| doc.pdf.as_ref()) else {
            return;
        };
        let Some(image) = pdf.pages.get(&pdf.current_page) else {
            return;
        };
        let code_view = app.reserve_code_rows(&mut self.occupied);
        self.occupied
            .extend(self.endpoints.iter().map(|target| target.word));
        let Some(pair) = &app.reading_pair else {
            return;
        };
        let mut cache = pair.anchors.badge_layout.borrow_mut();
        let view = Some((image.id, page, code_view));
        if cache.view == view
            && cache.obstacles == self.occupied
            && cache.labels.len() == self.endpoints.len()
            && cache
                .labels
                .iter()
                .zip(&self.endpoints)
                .all(|(&(paper, number, _), target)| {
                    (paper, number) == (target.paper, target.mark.number)
                })
        {
            for (target, &(_, _, label)) in self.endpoints.iter_mut().zip(&cache.labels) {
                target.chip = label;
            }
            return;
        }
        cache.view = view;
        cache.obstacles.clone_from(&self.occupied);
        cache.labels.clear();
        for target in &mut self.endpoints {
            let width = px(16. + 7. * target.mark.number.ilog10() as f32);
            let view = if target.paper {
                page.visible
            } else {
                code_view
            };
            let chip = layout::nearest(target.word, view, width, target.paper, |rect| {
                !self
                    .occupied
                    .iter()
                    .any(|obstacle| rect.intersects(obstacle))
                    && (!target.paper || layout::blank(image, page.page, rect))
            });
            if let Some(rect) = chip {
                self.occupied.push(rect.dilate(px(2.)));
                target.chip = Some(rect);
            }
            cache.labels.push((target.paper, target.mark.number, chip));
        }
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
            .map(|target| target.mark.number);
        let pulse = self
            .cue
            .filter(|_| !cx.reduce_motion())
            .and_then(|(number, start)| {
                motion::progress(start, cx.background_executor().now(), motion::PARAMETER)
                    .map(|t| (number, (190. / 255.) * (1. - motion::ease(t))))
            });
        let mut animating = false;
        for target in self.endpoints {
            let number = target.mark.number;
            let active = hover.or(self.active) == Some(number);
            let color = PALETTE[target.mark.tone as usize % PALETTE.len()];
            if !target.paper {
                drawing::frame(window, target.word, color, active);
            }
            let Some(rect) = target.chip else { continue };
            if let Some((_, alpha)) = pulse.filter(|(value, alpha)| *value == number && *alpha > 0.)
            {
                window.paint_quad(
                    fill(rect.dilate(px(1.)), rgba(0))
                        .border_widths(px(2.))
                        .border_color(gpui::Hsla::from(rgb(color)).opacity(alpha))
                        .corner_radii(px(14.)),
                );
                animating = true;
            }
            Self::paint_label(rect, number.to_string().into(), color, active, window, cx);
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
                        app.follow_parameter(&target.id, target.paper, cx);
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
        let run = TextRun {
            len: label.len(),
            font: window.text_style().font(),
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
