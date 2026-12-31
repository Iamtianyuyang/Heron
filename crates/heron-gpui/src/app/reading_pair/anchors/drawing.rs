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
    /// 静止态的底色浓度：越靠前的框越接近正文，所以底纹和描边都更实。
    fn fill_alpha(self) -> u32 {
        match self {
            Self::Paper => 0x10,
            Self::Code => 0x0c,
            Self::Related => 0x08,
            Self::Rest => 0x04,
            Self::Quiet => 0x02,
        }
    }

    /// 描边不透明度。所有强调层级都保留原色相，只靠透明度区分强弱。
    fn edge_alpha(self) -> u32 {
        match self {
            Self::Paper | Self::Code => 0xda,
            Self::Related => 0xb0,
            Self::Rest => 0x88,
            Self::Quiet => 0x60,
        }
    }

    pub(super) fn edge(self, color: u32) -> gpui::Rgba {
        rgba((color << 8) | self.edge_alpha())
    }

    /// 四边闭合描边的宽度。左侧仍是强调层级的主描边，其余三边保持 1 DIP；
    /// 每条边都不超过自身方向可用尺寸的一半，极小的框里也不会互相覆盖。
    fn frame_edges(self, bounds: Bounds<Pixels>) -> gpui::Edges<Pixels> {
        let width = match self {
            Self::Paper | Self::Code => 2.,
            Self::Related => 1.5,
            Self::Rest | Self::Quiet => 1.,
        };
        let half_width = bounds.size.width * 0.5;
        let half_height = bounds.size.height * 0.5;
        gpui::Edges {
            left: px(width).min(half_width).min(half_height),
            top: px(1.).min(half_height),
            bottom: px(1.).min(half_height),
            right: px(1.).min(half_width),
        }
    }

    pub(super) fn reading_frame(self, bounds: Bounds<Pixels>, color: u32) -> gpui::PaintQuad {
        fill(bounds, rgba((color << 8) | self.fill_alpha()))
            .border_color(self.edge(color))
            .border_widths(self.frame_edges(bounds))
            .corner_radii(px(FRAME_RADIUS))
    }
}

pub(super) fn frame(window: &mut Window, bounds: Bounds<Pixels>, color: u32, active: bool) {
    let emphasis = if active {
        Emphasis::Paper
    } else {
        Emphasis::Rest
    };
    let preview = emphasis
        .reading_frame(bounds, color)
        .border_color(rgb(color));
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
                    let viewport = app.editor_scroll.bounds();
                    wires.prepare_wires(&layout_entity, bounds, window, cx);
                    wires.prepare_leads(viewport, window);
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

#[cfg(test)]
mod emphasis_fade_tests {
    use super::*;

    #[test]
    fn resting_tints_and_edges_fade_in_order_without_shifting_hue() {
        let color = 0x2A5FA8;
        let order = [
            Emphasis::Paper,
            Emphasis::Code,
            Emphasis::Related,
            Emphasis::Rest,
            Emphasis::Quiet,
        ];
        for pair in order.windows(2) {
            assert!(pair[1].fill_alpha() < pair[0].fill_alpha(), "{pair:?}");
            assert!(pair[1].edge_alpha() <= pair[0].edge_alpha(), "{pair:?}");
        }
        // 选中态（Paper）的描边比静止态（Rest）更强。
        assert!(Emphasis::Paper.edge_alpha() > Emphasis::Rest.edge_alpha());
        let expected = rgb(color);
        for emphasis in order {
            let edge = emphasis.edge(color);
            assert_eq!(
                (edge.r, edge.g, edge.b),
                (expected.r, expected.g, expected.b),
                "{emphasis:?} changed hue"
            );
        }
    }

    #[test]
    fn every_tone_keeps_a_four_sided_outline_even_when_quiet_or_tiny() {
        let tones = [
            Emphasis::Paper,
            Emphasis::Code,
            Emphasis::Related,
            Emphasis::Rest,
            Emphasis::Quiet,
        ];
        let bounds = gpui::Bounds::new(
            gpui::point(px(12.), px(24.)),
            gpui::size(px(200.), px(120.)),
        );
        for emphasis in tones {
            let edges = emphasis.frame_edges(bounds);
            assert_eq!(edges.top, px(1.), "{emphasis:?} top");
            assert_eq!(edges.bottom, px(1.), "{emphasis:?} bottom");
            assert_eq!(edges.right, px(1.), "{emphasis:?} right");
            assert!(edges.left >= px(1.), "{emphasis:?} lost its left edge");
        }
        // 正常尺寸下左侧主描边厚度保持原有层级。
        assert_eq!(Emphasis::Paper.frame_edges(bounds).left, px(2.));
        assert_eq!(Emphasis::Code.frame_edges(bounds).left, px(2.));
        assert_eq!(Emphasis::Related.frame_edges(bounds).left, px(1.5));
        assert_eq!(Emphasis::Rest.frame_edges(bounds).left, px(1.));

        let tiny = gpui::Bounds::new(gpui::point(px(0.), px(0.)), gpui::size(px(2.), px(1.)));
        for emphasis in tones {
            let edges = emphasis.frame_edges(tiny);
            for edge in [edges.left, edges.top, edges.right, edges.bottom] {
                assert!(edge > px(0.), "{emphasis:?} hid a side");
            }
            assert!(
                edges.left + edges.right <= tiny.size.width,
                "{emphasis:?} overlapping horizontal edges"
            );
            assert!(
                edges.top + edges.bottom <= tiny.size.height,
                "{emphasis:?} overlapping vertical edges"
            );
        }
    }
}
