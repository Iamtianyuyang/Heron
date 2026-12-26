use super::*;

impl HeronApp {
    pub(in crate::app::reading_pair) fn focus_pdf_target(
        &mut self,
        id: &str,
        legacy: Option<u32>,
        cx: &mut Context<Self>,
    ) {
        if self.selected_link.as_deref() != Some(id) || self.editor_marked_range.is_some() {
            return;
        }
        self.prepare_paper_anchors();
        self.prepare_pair_route(cx);
        let Some(current) = self
            .reading_pair
            .as_ref()
            .and_then(|pair| pair.navigator.current.as_ref())
        else {
            return;
        };
        let line = match current.route {
            Route::Located { lines, .. } => Some(lines.0),
            Route::OffPage { line, .. } => Some(line),
            Route::Review if !current.key.blocked && current.key.checkpoint.is_none() => legacy,
            _ => None,
        };
        if let Some(line) = line {
            self.focus_pair_source(id, line, cx);
        }
    }

    pub(in crate::app::reading_pair) fn restore_tree_target(&mut self, cx: &mut Context<Self>) {
        self.prepare_paper_anchors();
        self.prepare_pair_route(cx);
        let Some(current) = self
            .reading_pair
            .as_ref()
            .and_then(|pair| pair.navigator.current.as_ref())
        else {
            return;
        };
        let Route::Located { lines, .. } = current.route else {
            return;
        };
        self.focus_pair_source(&current.key.link.clone(), lines.0, cx);
        if self.document.as_ref().is_some_and(|paper| paper.is_pdf) {
            self.request_paper_reveal();
        }
    }

    pub(in crate::app::reading_pair) fn revisit_paper_link(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self
            .document
            .as_ref()
            .and_then(|paper| paper.pdf.as_ref())
            .and_then(|pdf| pdf.linked_page)
        else {
            return;
        };
        let target = self
            .reading_pair
            .as_ref()
            .and_then(|pair| pair.navigator.current.as_ref())
            .filter(|current| self.pair_key().as_ref() == Some(&current.key))
            .and_then(|current| match current.route {
                Route::OffPage { page: linked, line } if linked == page => {
                    Some((current.key.clone(), line))
                }
                _ => None,
            });
        if !self.go_to_pdf_page(page, cx) {
            return;
        }
        if let Some((key, line)) = target {
            self.focus_pair_source(&key.link, line, cx);
            self.request_paper_reveal();
        }
    }

    fn focus_pair_source(&mut self, link: &str, line: u32, cx: &mut Context<Self>) {
        if !self.follow_parameter(link, true, cx) {
            self.jump_to_source_line(line, cx);
            self.request_source_alignment();
        }
    }

    pub(in crate::app::reading_pair::navigator) fn locate_pair_side(
        &mut self,
        key: &Arc<Key>,
        source: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.paper_box_active()
            || self.editing_paper_note()
            || self.editor_marked_range.is_some()
            || self.pair_key().as_ref() != Some(key)
        {
            return;
        }
        let Some(current) = self
            .reading_pair
            .as_ref()
            .and_then(|pair| pair.navigator.current.as_ref())
        else {
            return;
        };
        if !Arc::ptr_eq(key, &current.key) {
            return;
        }
        match current.route {
            Route::OffPage { .. } => self.revisit_paper_link(cx),
            Route::Located { lines, .. } if source => {
                self.reveal_pair_side(true, cx);
                self.focus_pair_source(&key.link, lines.0, cx);
                window.focus(&self.editor_focus, cx);
                window.notify_text_selection_changed(&self.editor_focus);
            }
            Route::Located { .. } => {
                self.reveal_pair_side(false, cx);
                if let Some((line, _)) = self.highlight {
                    self.scroll_markdown_to_line(line as u32);
                } else if !self.follow_parameter(&key.link, false, cx) {
                    self.request_paper_reveal();
                }
            }
            _ => return,
        }
        cx.notify();
    }

    pub(in crate::app::reading_pair::navigator) fn render_pair_route(
        &self,
        pair: &ReadingPair,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = pair.navigator.current.as_ref();
        let action = |selector: &'static str,
                      source: bool,
                      cx: &mut Context<Self>|
         -> controls::TextButton {
            let key = current.map(|value| value.key.clone());
            let button = div()
                .id(selector)
                .debug_selector(move || selector.into())
                .role(gpui::Role::Button)
                .h(px(30.))
                .min_w(px(0.))
                .flex()
                .items_center()
                .gap(px(tokens::GRID))
                .px(px(2. * tokens::GRID))
                .text_size(px(tokens::BODY))
                .text_color(rgb(tokens::TEXT))
                .rounded(px(tokens::CONTROL_RADIUS))
                .cursor_pointer()
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                    window.prevent_default()
                })
                .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)));
            controls::press_button(
                button,
                cx.listener(move |app, _: &gpui::ClickEvent, window, cx| {
                    if let Some(key) = &key {
                        app.locate_pair_side(key, source, window, cx);
                    }
                }),
            )
        };
        match current.map(|current| &current.route) {
            Some(Route::CopyEdit) => div()
                .debug_selector(|| "desk-route-copy-edit".into())
                .min_w(px(0.))
                .truncate()
                .text_size(px(tokens::CAPTION))
                .text_color(rgb(tokens::WARN))
                .child("副本已修改 · 原行仅供对照")
                .into_any_element(),
            Some(Route::Review) => div()
                .debug_selector(|| "desk-route-review".into())
                .min_w(px(0.))
                .truncate()
                .text_size(px(tokens::CAPTION))
                .text_color(rgb(tokens::WARN))
                .child("源码位置待核对")
                .into_any_element(),
            Some(Route::OffPage { page, .. }) => {
                let label = format!("关联在第 {} 页 · 返回原文", page + 1);
                action("desk-route-return", false, cx)
                    .aria_label(label.clone())
                    .bg(rgb(tokens::ACCENT_SOFT))
                    .text_color(rgb(tokens::ACCENT))
                    .font_features(self.numerals.features())
                    .with_content(div().min_w(px(0.)).truncate().child(label))
                    .into_any_element()
            }
            Some(Route::Located {
                title,
                color,
                symbol,
                file,
                lines: (start, end),
            }) => {
                let range = if start == end {
                    format!("L{start}")
                } else {
                    format!("L{start}–{end}")
                };
                let name = symbol
                    .as_ref()
                    .map(|symbol| SharedString::from(format!("{file} · {symbol}")))
                    .unwrap_or_else(|| file.clone());
                let tip = format!("{} · {range}", pair.path);
                let title_tip = title.to_string();
                div()
                    .w_full()
                    .min_w(px(0.))
                    .flex()
                    .gap(px(tokens::GRID))
                    .items_center()
                    .child(
                        action("desk-route-paper", false, cx)
                            .flex_1()
                            .aria_label(title_tip.clone())
                            .tooltip(move |_, cx| {
                                cx.new(|_| sidebar::NavigationTip(title_tip.clone())).into()
                            })
                            .bg(rgb(tokens::SIDEBAR))
                            .with_content(
                                div()
                                    .min_w(px(0.))
                                    .flex()
                                    .items_center()
                                    .gap(px(tokens::GRID))
                                    .child(
                                        div()
                                            .flex_none()
                                            .w(px(2. * tokens::GRID))
                                            .h(px(2. * tokens::GRID))
                                            .rounded_full()
                                            .bg(rgb(*color)),
                                    )
                                    .child(
                                        div()
                                            .min_w(px(0.))
                                            .truncate()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .child(title.clone()),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(tokens::BODY))
                            .text_color(rgb(tokens::MUTED))
                            .child("→"),
                    )
                    .child(
                        action("desk-route-code", true, cx)
                            .flex_1()
                            .min_w(px((range.chars().count() as f32 * 2. + 7.) * tokens::GRID))
                            .aria_label(tip.clone())
                            .tooltip(move |_, cx| {
                                cx.new(|_| sidebar::NavigationTip(tip.clone())).into()
                            })
                            .with_content(
                                div()
                                    .w_full()
                                    .min_w(px(0.))
                                    .flex()
                                    .items_center()
                                    .gap(px(tokens::GRID))
                                    .child(
                                        div()
                                            .debug_selector(|| "desk-route-symbol".into())
                                            .min_w(px(0.))
                                            .flex_1()
                                            .truncate()
                                            .text_ellipsis_middle()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .child(name),
                                    )
                                    .child(
                                        div()
                                            .debug_selector(|| "desk-route-lines".into())
                                            .flex_none()
                                            .min_w(px(7. * tokens::GRID))
                                            .whitespace_nowrap()
                                            .px(px(tokens::GRID))
                                            .h(px(20.))
                                            .line_height(px(20.))
                                            .rounded(px(tokens::GRID))
                                            .font_family(code_font())
                                            .font_features(self.numerals.features())
                                            .text_size(px(tokens::CAPTION))
                                            .text_color(rgb(tokens::ACCENT))
                                            .bg(rgb(tokens::ACCENT_SOFT))
                                            .child(range),
                                    ),
                            ),
                    )
                    .into_any_element()
            }
            _ => div()
                .debug_selector(|| "desk-route-empty".into())
                .flex()
                .items_center()
                .min_w(px(0.))
                .truncate()
                .text_size(px(tokens::CAPTION))
                .text_color(rgb(tokens::MUTED))
                .child(
                    div()
                        .min_w(px(0.))
                        .truncate()
                        .text_ellipsis_middle()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(tokens::TEXT))
                        .child(
                            pair.path
                                .rsplit('/')
                                .next()
                                .unwrap_or(&pair.path)
                                .to_owned(),
                        ),
                )
                .child(if self.document.as_ref().is_some_and(|doc| doc.is_pdf) {
                    match (
                        self.page_frames().next().is_some(),
                        self.page_links().next().is_some(),
                    ) {
                        (_, true) => "  ·  点选原文框查看对照",
                        (true, false) => "  ·  点选原文框或拖动圆点连线",
                        _ => "  ·  框选原文，选择「保留为块」",
                    }
                } else {
                    "  ·  选中原文，关联对应代码"
                })
                .into_any_element(),
        }
    }
}
