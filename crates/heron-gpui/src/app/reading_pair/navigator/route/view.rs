use super::*;

impl HeronApp {
    pub(in crate::app::reading_pair) fn resume_pdf_target(
        &mut self,
        id: &str,
        legacy: Option<u32>,
        cx: &mut Context<Self>,
    ) {
        self.focus_pdf_target(id, legacy, cx);
        // Restoring a page the reader navigated to must not jump back to
        // the last link on a different page or trust a changed source.
        if self.located_wire(id) {
            self.request_paper_reveal();
            self.open_relation_sidebar(cx);
        }
    }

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
        let link = current.key.link.clone();
        let (first, last) = lines;
        // Report the verified range before focus: a numbered or parameter
        // target then overrides it with richer status text.
        self.status = Status {
            tone: Tone::Success,
            message: if first == last {
                format!("第 {first} 行")
            } else {
                format!("第 {first}–{last} 行")
            },
        };
        self.focus_pair_source(&link, first, cx);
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
        detailed: bool,
        show_symbol: bool,
        title_width: Option<Pixels>,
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
        let dirty = self.editor.as_ref().is_some_and(EditorDocument::dirty);
        let source = || {
            div()
                .min_w(px(0.))
                .flex()
                .items_center()
                .gap(px(tokens::GRID))
                .text_color(rgb(tokens::MUTED))
                .text_size(px(tokens::CAPTION))
                .when(detailed, |row| {
                    row.child(crate::app::design::icons::Icon::Code.draw(16., tokens::MUTED))
                        .child("源码")
                })
                .child(
                    div()
                        .debug_selector(|| "desk-route-file".into())
                        .min_w(px(0.))
                        .truncate()
                        .text_ellipsis_middle()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(tokens::TEXT))
                        .child(
                            pair.path
                                .rsplit(['/', '\\'])
                                .next()
                                .unwrap_or(&pair.path)
                                .to_owned(),
                        ),
                )
        };
        let row = || {
            div()
                .w_full()
                .min_w(px(0.))
                .flex()
                .gap(px(tokens::GRID))
                .items_center()
                .text_size(px(tokens::CAPTION))
        };
        if let Some(lines) = self.mcp_preview_source() {
            let status = if self.mcp_preview_accepted() {
                "已采纳"
            } else {
                "建议预览"
            };
            return row()
                .debug_selector(|| "desk-route-preview".into())
                .child(source())
                .child(
                    div()
                        .flex_none()
                        .text_color(rgb(tokens::ACCENT))
                        .child(format!("{status} · {}", line_range(lines))),
                )
                .into_any_element();
        }
        match current.map(|current| &current.route) {
            Some(state @ (Route::CopyEdit | Route::Review)) => {
                let (id, label) = if matches!(state, Route::CopyEdit) {
                    ("desk-route-copy-edit", "副本已修改 · 原行仅供对照")
                } else if dirty {
                    ("desk-route-review", "未保存")
                } else {
                    ("desk-route-review", "源码位置待核对")
                };
                row()
                    .debug_selector(move || id.into())
                    .child(source())
                    .child(div().flex_none().text_color(rgb(tokens::WARN)).child(label))
                    .into_any_element()
            }
            Some(Route::OffPage { page, .. }) => {
                let label = format!("返回第 {} 页", page + 1);
                let back = action("desk-route-return", false, cx)
                    .min_w(px(84.))
                    .justify_center()
                    .aria_label(format!("返回原文关联所在的第 {} 页", page + 1))
                    .flex_none()
                    .when_some(title_width, |el, width| el.max_w(width))
                    .bg(rgb(tokens::ACCENT_SOFT))
                    .text_color(rgb(tokens::ACCENT))
                    .font_features(self.numerals.features())
                    .with_content(div().min_w(px(0.)).truncate().child(label));
                row()
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .flex_none()
                            .when_some(title_width, |el, width| el.w(width).mr(px(20.)))
                            .child(back),
                    )
                    .child(source())
                    .into_any_element()
            }
            Some(Route::Located {
                title,
                color,
                symbol,
                file,
                lines: (start, end),
            }) => {
                let range = line_range((*start, *end));
                let tip = match symbol {
                    Some(symbol) => format!("{} · {symbol} · {range}", pair.path),
                    None => format!("{} · {range}", pair.path),
                };
                let title_tip = title.to_string();
                let function = symbol.as_ref().filter(|_| show_symbol).map(|name| {
                    if !detailed {
                        if let Some((_, local)) = name.rsplit_once("::") {
                            return SharedString::from(local.to_owned());
                        }
                    }
                    name.clone()
                });
                let marker = crate::app::design::icons::Icon::Arrow.draw(17., *color);
                div()
                    .w_full()
                    .min_w(px(0.))
                    .flex()
                    .gap(px(tokens::GRID))
                    .when(title_width.is_none(), |group| group.justify_center())
                    .items_center()
                    .child(
                        action("desk-route-paper", false, cx)
                            .when_some(title_width, |el, w| el.w(w).justify_end())
                            .max_w(title_width.unwrap_or(px(if detailed { 216. } else { 176. })))
                            .aria_label(title_tip.clone())
                            .tooltip(move |_, cx| {
                                cx.new(|_| sidebar::NavigationTip(title_tip.clone())).into()
                            })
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
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .child(title.clone()),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .debug_selector(|| "desk-relation-seam".into())
                            .flex_none()
                            .w(px(18.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(marker),
                    )
                    .child(
                        action("desk-route-code", true, cx)
                            .when(title_width.is_some(), |el| el.flex_1())
                            .when(!detailed, |el| el.px(px(tokens::GRID)))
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
                                    .when(title_width.is_some() && detailed, |row| {
                                        row.child(
                                            div()
                                                .flex_none()
                                                .flex()
                                                .items_center()
                                                .gap(px(tokens::GRID))
                                                .pr(px(tokens::GRID))
                                                .text_color(rgb(tokens::MUTED))
                                                .text_size(px(tokens::CAPTION))
                                                .child(
                                                    crate::app::design::icons::Icon::Code
                                                        .draw(16., tokens::MUTED),
                                                )
                                                .child("源码"),
                                        )
                                    })
                                    // When the identifiers compete for width, shrink the file
                                    // first. The line range stays fixed and same-file targets
                                    // can still be told apart by the function name.
                                    .child(
                                        div()
                                            .flex()
                                            .min_w(px(0.))
                                            .items_center()
                                            .gap(px(tokens::GRID))
                                            .child(
                                                div()
                                                    .debug_selector(|| "desk-route-file".into())
                                                    .when(function.is_some(), |el| el.flex_1())
                                                    .min_w(px(if function.is_some() {
                                                        72.
                                                    } else {
                                                        0.
                                                    }))
                                                    .truncate()
                                                    .text_ellipsis_start()
                                                    .font_weight(gpui::FontWeight::MEDIUM)
                                                    .text_color(rgb(tokens::TEXT))
                                                    .child(file.clone()),
                                            )
                                            .when_some(function, |group, name| {
                                                group
                                                    .child(
                                                        div()
                                                            .flex_none()
                                                            .when(detailed, |el| el.px(px(3.)))
                                                            .text_color(rgb(tokens::MUTED))
                                                            .child("·"),
                                                    )
                                                    .child(
                                                        div()
                                                            .debug_selector(|| {
                                                                "desk-route-symbol".into()
                                                            })
                                                            .min_w(px(0.))
                                                            .truncate()
                                                            .text_ellipsis_middle()
                                                            .font_family(code_font())
                                                            .text_size(px(tokens::CAPTION))
                                                            .text_color(rgb(tokens::MUTED))
                                                            .child(name),
                                                    )
                                            }),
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
                                            .font_family(code_font())
                                            .font_features(self.numerals.features())
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_size(px(tokens::CAPTION))
                                            .text_color(rgb(tokens::ACCENT))
                                            .child(range),
                                    ),
                            ),
                    )
                    .into_any_element()
            }
            _ if dirty => row()
                .debug_selector(|| "desk-route-empty".into())
                .child(source())
                .child(
                    div()
                        .flex_none()
                        .text_color(rgb(tokens::WARN))
                        .child("未保存"),
                )
                .into_any_element(),
            _ => row()
                .debug_selector(|| "desk-route-empty".into())
                .text_color(rgb(tokens::MUTED))
                .child(source())
                .child(if self.document.as_ref().is_some_and(|doc| doc.is_pdf) {
                    match (
                        self.page_frames().next().is_some(),
                        self.page_links().next().is_some(),
                    ) {
                        (_, true) => "  ·  点选原文块查看对照",
                        (true, false)
                            if self.session.as_ref().is_some_and(|s| {
                                s.registry()
                                    .file
                                    .code_blocks
                                    .iter()
                                    .any(|b| b.code.path == pair.path)
                            }) =>
                        {
                            "  ·  拖动圆点连接原文块与代码块"
                        }
                        (true, false) => "  ·  选中源码，点「建代码块」",
                        _ => "  ·  框选论文原文，点「保留为块」",
                    }
                } else {
                    "  ·  选中论文原文，关联对应代码块"
                })
                .into_any_element(),
        }
    }
}
