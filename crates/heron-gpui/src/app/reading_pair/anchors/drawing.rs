use super::*;

const FRAME_RADIUS: f32 = 3.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Emphasis {
    Paper,
    Code,
    Related,
    Rest,
    Quiet,
}

impl Emphasis {
    pub(super) fn edge(self, color: u32) -> gpui::Rgba {
        if self == Self::Quiet {
            rgba((color << 8) | 0x70)
        } else {
            rgb(color)
        }
    }

    pub(super) fn reading_frame(self, bounds: Bounds<Pixels>, color: u32) -> gpui::PaintQuad {
        let (alpha, width) = match self {
            Self::Paper => (0x22, 2.),
            Self::Code => (0x17, 2.),
            Self::Related => (0x14, 1.5),
            Self::Rest => (0x10, 1.),
            Self::Quiet => (0x0c, 1.),
        };
        fill(bounds, rgba((color << 8) | alpha))
            .border_color(self.edge(color))
            .border_widths(gpui::Edges {
                left: px(width).min(bounds.size.width),
                ..Default::default()
            })
            .corner_radii(px(FRAME_RADIUS))
    }
}

pub(super) fn frame(window: &mut Window, bounds: Bounds<Pixels>, color: u32, active: bool) {
    let emphasis = if active {
        Emphasis::Paper
    } else {
        Emphasis::Rest
    };
    let preview = emphasis.reading_frame(bounds, color);
    window.paint_quad(preview.border_widths(px(if active { 1.8 } else { 1. })));
}

impl HeronApp {
    pub(in crate::app) fn update_paper_layout(
        &self,
        page: Bounds<Pixels>,
        window: &mut Window,
    ) -> PageLayout {
        let visible = page.intersect(&window.content_mask().bounds);
        self.record_sticky_paper(page, visible, window);
        let layout = PageLayout { page, visible };
        if let Some(pair) = &self.reading_pair {
            pair.anchors.layout.set(Some(layout));
            self.reveal_selected_frame(layout, window);
        }
        layout
    }

    pub(in crate::app) fn interactive_paper_page(
        &self,
        page: gpui::Div,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        if self.reading_pair.is_none() {
            return page;
        }
        let entity = cx.entity();
        let layout_entity = entity.clone();
        // 无模式：页面本体是框选画布，指针就是十字；框体与把手的形状由
        // set_frame_drag_cursor 在悬停时覆盖。
        page.cursor(gpui::CursorStyle::Crosshair)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::start_paper_box))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::paper_context_actions))
            .on_mouse_move(cx.listener(Self::move_paper_box))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::finish_paper_box))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::finish_paper_box))
            .child(
                gpui::canvas(
                    move |page, window, cx| {
                        let app = layout_entity.read(cx);
                        let layout = app.update_paper_layout(page, window);
                        (layout, app.frame_controls(layout, window))
                    },
                    move |_, (layout, controls), window, cx| {
                        let app = entity.read(cx);
                        let Some(pair) = &app.reading_pair else {
                            return;
                        };
                        let crowded = app.crowded_page(layout);
                        let now = cx.background_executor().now();
                        let controls = controls.filter(|controls| controls.visible(app, window));
                        let mut frames: Vec<_> = app
                            .page_frames()
                            .filter(|(_, region, _)| !app.has_reading_label(region))
                            .map(|(area, region, color)| {
                                let size = u64::from(area.right.saturating_sub(area.left))
                                    * u64::from(area.bottom.saturating_sub(area.top));
                                (size, area, region, color)
                            })
                            .collect();
                        frames.sort_by_key(|item| std::cmp::Reverse(item.0));
                        for (_, area, region, color) in frames {
                            let bounds = layout.area(area);
                            if bounds.intersects(&layout.visible) {
                                let emphasis = pair.anchors.blocks.paper_emphasis(
                                    region,
                                    app.selected_region.as_deref(),
                                    crowded,
                                );
                                let quad = emphasis.reading_frame(bounds, color);
                                window.paint_quad(quad);
                                if emphasis == Emphasis::Paper {
                                    if let Some(t) = pair.anchors.motion.settle(region, now) {
                                        let fade = (128. / 255.) * (1. - motion::ease(t));
                                        let edge = gpui::Hsla::from(rgb(color)).opacity(fade);
                                        window.paint_quad(
                                            fill(bounds.dilate(px(1.5)), rgba(0))
                                                .border_color(edge)
                                                .border_widths(px(1.5))
                                                .corner_radii(px(4.5)),
                                        );
                                        window.request_animation_frame();
                                    }
                                }
                            }
                        }
                        if let Some(queue) = &pair.anchors.paper_queue {
                            for (area, color) in queue.previews() {
                                let bounds = layout.area(area);
                                if bounds.intersects(&layout.visible) {
                                    frame(window, bounds, color, false);
                                }
                            }
                        }
                        if let Some(draft) = pair.anchors.draft {
                            let bounds = layout.rect(draft.start, draft.end);
                            if !bounds.is_empty() {
                                frame(window, bounds, ACCENT, true);
                            }
                        }
                        if let Some(area) = app.mcp_preview_area() {
                            let bounds = layout.area(area);
                            if bounds.intersects(&layout.visible) {
                                frame(window, bounds, ACCENT, true);
                            }
                        }
                        if let Some(controls) = controls {
                            controls.paint(window, now, cx.reduce_motion());
                        }
                        app.set_frame_drag_cursor(window);
                        Self::capture_motion_scroll(entity.clone(), window);
                        Self::capture_page_drag(entity.clone(), window);
                    },
                )
                .absolute()
                .left(px(0.))
                .top(px(0.))
                .size_full(),
            )
            .children(self.render_margin_cards(window, cx))
    }

    pub(in crate::app) fn render_pair_wires(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pdf = self.document.as_ref()?.pdf.as_ref()?;
        pdf.pages.get(&pdf.current_page)?;
        if self.alternate_paper() {
            return Some(self.tex_wires(cx));
        }
        let entity = cx.entity();
        let layout_entity = entity.clone();
        Some(
            gpui::canvas(
                move |bounds, window, cx| {
                    let app = layout_entity.read(cx);
                    let layout = app.reading_pair.as_ref()?.anchors.layout.get()?;
                    let mut badges = parameters::Badges::new(app, layout);
                    let mut wires = blocks::Overlay::layout(app, layout, &mut badges, window)?;
                    badges.place(app, layout, window);
                    wires.prepare_wires(&layout_entity, bounds, window, cx);
                    Some((wires, badges))
                },
                move |_, overlay, window, cx| {
                    let Some((wires, badges)) = overlay else {
                        return;
                    };
                    wires.paint(entity.clone(), &badges, window, cx);
                    badges.paint(entity.clone(), window, cx);
                },
            )
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .size_full()
            .into_any_element(),
        )
    }
}
