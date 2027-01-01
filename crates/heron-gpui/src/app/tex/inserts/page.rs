use super::*;

impl HeronApp {
    pub(super) fn paper_slice(
        &self,
        image: &Arc<RenderImage>,
        aspect: f32,
        start: u32,
        end: u32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let span = (end - start) as f32;
        let mut content = div()
            .absolute()
            .left(px(0.))
            .w_full()
            .top(relative(-(start as f32) / span))
            .h(relative(UNITS / span))
            .child(
                img(image.clone())
                    .absolute()
                    .size_full()
                    .object_fit(gpui::ObjectFit::Fill),
            )
            .child(self.pdf_annotation_layer(cx));
        for (area, key, color) in self.page_frames() {
            if area.bottom <= start || area.top >= end {
                continue;
            }
            let all = self
                .session
                .as_ref()
                .is_some_and(|session| session.stroke_mode() == heron_app::StrokeMode::All);
            let targets = self
                .page_wire_links()
                .filter(|(_, _, l, _)| l.region_id.as_deref() == Some(key))
                .filter(|(_, _, l, _)| self.ordinary_page_wire(&l.id))
                .filter_map(|((region, index), _, l, _)| {
                    let hit =
                        heron_app::associations::Hit::at(self.session.as_ref()?, region, index);
                    if self
                        .reading_pair
                        .as_ref()
                        .is_some_and(|p| p.path != l.code.path)
                    {
                        // Off-file links only name their destination; the empty
                        // hash keeps this Target from claiming a code match.
                        return all.then(|| {
                            (
                                Target {
                                    path: l.code.path.clone(),
                                    hash: String::new(),
                                    first: l.code.start.saturating_sub(1) as usize,
                                    last: l.code.end.saturating_sub(1) as usize,
                                },
                                hit,
                            )
                        });
                    }
                    let (first, last) = self.verified_source_lines(l)?;
                    Some((
                        Target {
                            path: l.code.path.clone(),
                            hash: self.editor.as_ref()?.file_hash().to_owned(),
                            first: first.saturating_sub(1) as usize,
                            last: last.saturating_sub(1) as usize,
                        },
                        hit,
                    ))
                })
                .collect();
            let key = key.to_owned();
            content = content.child(
                div()
                    .absolute()
                    .left(relative(area.left as f32 / UNITS))
                    .top(relative(area.top as f32 / UNITS))
                    .w(relative((area.right - area.left) as f32 / UNITS))
                    .h(relative((area.bottom - area.top) as f32 / UNITS))
                    .border_1()
                    .border_color(rgb(color))
                    .bg(rgba((color << 8) | 0x12))
                    .child(self.tex_page_ports(targets, color, cx))
                    .when(!self.tex.cutting, |b| {
                        b.cursor_pointer().on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |a, _, _, cx| a.select_region(&key, cx)),
                        )
                    }),
            )
        }
        let mut slice = div()
            .relative()
            .flex_none()
            .w_full()
            .aspect_ratio(aspect * UNITS / span)
            .overflow_hidden()
            .bg(rgb(PANEL))
            .child(content);
        if self.tex.cutting {
            let measure = Rc::new(Cell::new(None::<Bounds<Pixels>>));
            let click = measure.clone();
            let press = measure.clone();
            slice = slice
                .cursor(gpui::CursorStyle::Crosshair)
                .child(
                    gpui::canvas(
                        move |bounds, _, _| measure.set(Some(bounds)),
                        |_, _, _, _| (),
                    )
                    .absolute()
                    .size_full(),
                )
                .on_mouse_move(cx.listener(move |a, e: &gpui::MouseMoveEvent, _, cx| {
                    if let Some(b) = click.get() {
                        let y =
                            a.cut_position(start, end, (e.position.y - b.top()) / b.size.height);
                        if a.tex.guide != Some(y) {
                            a.tex.guide = Some(y);
                            cx.notify()
                        }
                    }
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |a, e: &gpui::MouseDownEvent, w, cx| {
                        if let Some(b) = press.get() {
                            let y = a.cut_position(
                                start,
                                end,
                                (e.position.y - b.top()) / b.size.height,
                            );
                            if let Some(anchor) = a.page_anchor(y) {
                                a.begin_insert(anchor, None, w, cx)
                            }
                        }
                    }),
                );
            if let Some(y) = self.tex.guide.filter(|y| *y >= start && *y <= end) {
                // A quiet preview rule only: the cutting animation stays at the
                // real cut, so hovering never shows a second pair of scissors.
                let ink = rgba((ACCENT << 8) | 0x59);
                slice = slice.child(
                    div()
                        .absolute()
                        .left(px(0.))
                        .top(relative((y - start) as f32 / span))
                        .w_full()
                        .h(px(1.))
                        .bg(ink)
                        .child(
                            div()
                                .absolute()
                                .left(px(0.))
                                .top(px(-2.))
                                .w(px(1.))
                                .h(px(5.))
                                .bg(ink),
                        )
                        .child(
                            div()
                                .absolute()
                                .right(px(0.))
                                .top(px(-2.))
                                .w(px(1.))
                                .h(px(5.))
                                .bg(ink),
                        ),
                )
            }
        }
        slice.into_any_element()
    }
    pub(in crate::app) fn tex_paper(
        &self,
        pdf: &PdfViewerState,
        image: &Arc<RenderImage>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.tex.hidden && !self.tex.cutting {
            return None;
        }
        let draft = self
            .tex
            .insert
            .as_ref()
            .filter(|d| self.on_current_page(&d.anchor));
        let mut items = self
            .records()
            .filter(|h| {
                matches!(&h.record, Record::Formula { .. })
                    && self.sticky_matches(&h.anchor)
                    && draft.and_then(|d| d.id.as_ref()) != Some(&h.id)
            })
            .map(|h| (h, false))
            .collect::<Vec<_>>();
        if let Some(d) = draft {
            items.push((
                Hit {
                    id: d.id.clone().unwrap_or_default(),
                    anchor: d.anchor.clone(),
                    record: Record::Formula {
                        text: d.field.text(cx),
                        mode: d.mode,
                        targets: d.targets.clone(),
                    },
                },
                true,
            ))
        }
        if !self.tex.cutting && !items.iter().any(|(h, _)| self.on_current_page(&h.anchor)) {
            return None;
        }
        items.sort_by(|(a, _), (b, _)| {
            let key = |h: &Hit| match &h.anchor {
                StickyAnchor::Paper { page, y_ppm, .. } => (*page, *y_ppm),
                _ => unreachable!(),
            };
            key(a).cmp(&key(b)).then(a.id.cmp(&b.id))
        });
        let mut cache = self.tex.paper_math.borrow_mut();
        let inputs = items
            .iter()
            .map(|(hit, _)| match &hit.record {
                Record::Formula { text, .. } => text.as_str(),
                _ => unreachable!(),
            })
            .collect::<Vec<_>>();
        let formulas = cache.parse(&inputs);
        let info = pdf.document.pages()[pdf.current_page];
        let aspect = info.width / info.height;
        let factor = self.pdf_zoom.factor();
        let mut stack = div()
            .relative()
            .debug_selector(|| "tex-page-stack".into())
            .w(relative(factor))
            .max_w(px(zoom::FIT_LIMIT * factor))
            .mx_auto()
            .flex()
            .flex_col()
            .bg(rgb(PANEL))
            .child(self.pdf_width_probe(cx));
        // Measure the viewport, not the zoomed paper. Changing zoom must not
        // feed the scaled width back into the next layout pass.
        let scroll = self.tex.scroll.clone();
        let entity = cx.entity();
        let probe = gpui::canvas(
            move |b, w, _| {
                let pane = b.size.width;
                let old = scroll.bounds().size.width;
                if old > px(0.) && pane > px(0.) && old != pane {
                    scroll.set_offset(zoom::reflow_offset(old, pane, scroll.offset(), factor));
                }
                if (pane - old).abs() > px(0.5) {
                    let entity = entity.clone();
                    w.on_next_frame(move |_, cx| {
                        entity.update(cx, |_, cx| cx.notify());
                    });
                }
            },
            |_, _, _, _| (),
        )
        .absolute()
        .size_full();
        let mut start = 0;
        // On the first frame the insert scroller has not been laid out.
        // Reuse the original paper viewport until its replacement is measured.
        let pane = self.reading_pair.as_ref().map_or_else(
            || {
                let measured = self.tex.scroll.bounds().size.width;
                if measured > px(0.) {
                    measured
                } else {
                    pdf.scroll.bounds().size.width
                }
            },
            |p| p.paper_pane_width(),
        );
        let page_width = f32::from(zoom::width(pane, factor)).max(1.);
        let clipped = (px(page_width + 2. * zoom::INSET) - pane).max(px(0.));
        let left = (-self.tex.scroll.offset().x).clamp(px(0.), clipped);
        let visible = super::formula::VisiblePaper {
            left,
            right: clipped - left,
        };
        for ((hit, editing), formula) in items.into_iter().zip(formulas) {
            if !self.on_current_page(&hit.anchor) {
                continue;
            }
            let y = position(&hit.anchor);
            if y > start {
                stack = stack.child(self.paper_slice(image, aspect, start, y, cx))
            }
            let (em, right) = pdf
                .texts
                .get(&pdf.current_page)
                .and_then(|text| text.body_metrics_at(y as f32 / UNITS))
                .unwrap_or((10. / info.height, 0.825));
            let style = super::formula::PaperType {
                visible,
                font: tokens::paper_font(em, page_width / aspect),
                measure: page_width * (2. * right - 1.),
                // Card padding and a small rounding allowance at fractional DPI.
                available: px((page_width - 32.).max(100.)),
            };
            stack = stack.child(self.insert_card(hit, editing, formula, style, window, cx));
            start = y;
        }
        if start < 1_000_000 {
            stack = stack.child(self.paper_slice(image, aspect, start, 1_000_000, cx))
        }
        Some(
            div()
                .relative()
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .child(probe)
                .child(
                    div()
                        .id("tex-paper")
                        .debug_selector(|| "tex-paper".into())
                        .track_scroll(&self.tex.scroll)
                        .size_full()
                        .bg(rgb(tokens::PAPER_DESK))
                        .overflow_scroll()
                        .p(px(zoom::INSET))
                        .on_scroll(cx.listener(|app, event: &gpui::ScrollEvent, window, cx| {
                            if event.modifiers.control {
                                app.on_pdf_scroll(event, window, cx);
                            } else if event.delta.pixel_delta(window.line_height()).x != px(0.) {
                                cx.notify();
                            }
                        }))
                        .child(stack),
                )
                .into_any_element(),
        )
    }
}
