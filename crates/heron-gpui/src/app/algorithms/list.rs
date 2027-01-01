use super::super::*;
use super::*;

impl HeronApp {
    pub(in crate::app) fn render_algorithms(
        &self,
        docked: bool,
        cx: &mut Context<Self>,
    ) -> Workspace {
        let mut notices = Vec::new();
        if let Some(index) = self.algorithm_ui.index.as_ref() {
            for (position, notice) in index.notices.iter().enumerate() {
                let selector = format!("algorithm-notice-{position}");
                notices.push(
                    div()
                        .debug_selector(move || selector.clone())
                        .flex_none()
                        .w_full()
                        .px(px(tokens::PAGE_PAD))
                        .py(px(tokens::GRID))
                        .bg(rgba(tokens::WARN_SOFT))
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::WARN))
                        .child(notice.clone())
                        .into_any_element(),
                );
            }
        }
        let tools = div()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .child(self.render_algorithm_header(cx))
            .when(!notices.is_empty(), |panel| {
                panel.child(
                    div()
                        .id("algorithm-notices")
                        .flex_none()
                        .max_h(px(3. * tokens::ROW))
                        .overflow_y_scroll()
                        .children(notices),
                )
            });
        self.render_algorithm_body(docked, cx)
            .id("algorithms-panel")
            .selector("algorithms-panel")
            .tools(tools)
    }

    pub(in crate::app) fn render_algorithm_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let (modules, linked) = self
            .algorithm_ui
            .index
            .as_ref()
            .map_or((0, 0), |index| (index.counts.modules, index.counts.linked));
        let mut summary = format!("{modules} 个模块 · {linked} 个引用完整");
        if self.algorithm_ui.index.is_some() && self.algorithm_ui.loading {
            summary.push_str(" · 正在重新索引…");
        }
        toolbar()
            .debug_selector(|| "algorithm-header".to_string())
            .py(px(tokens::GRID))
            .child(
                div()
                    .min_w(px(0.))
                    .max_w(px(40. * tokens::GRID))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .truncate()
                    .font_features(tokens::tnum(&gpui::FontFeatures::default()))
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .child(summary),
            )
            .child(self.render_algorithm_toolbar(cx))
            .into_any_element()
    }

    /// 上下文条右簇：搜索 → 三个筛选 → 未登记文件开关 → 重新索引。
    pub(in crate::app) fn render_algorithm_toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let counts = self
            .algorithm_ui
            .index
            .as_ref()
            .map(|index| index.counts)
            .unwrap_or_default();
        let unregistered = self
            .algorithm_ui
            .index
            .as_ref()
            .map(|index| index.unregistered_total)
            .unwrap_or_default();
        let mut toolbar = div()
            .debug_selector(|| "algorithm-toolbar".to_string())
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_row()
            .items_center()
            .flex_wrap()
            .justify_end()
            .gap(px(tokens::GRID))
            .child(self.render_algorithm_search_input(cx))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(tokens::GRID))
                    .child(algorithm_filter_button(
                        "全部",
                        counts.modules,
                        "algorithm-filter-all",
                        AlgorithmStatusFilter::All,
                        self.algorithm_ui.filter == AlgorithmStatusFilter::All,
                        cx,
                    ))
                    .child(algorithm_filter_button(
                        "引用完整",
                        counts.linked,
                        "algorithm-filter-linked",
                        AlgorithmStatusFilter::Linked,
                        self.algorithm_ui.filter == AlgorithmStatusFilter::Linked,
                        cx,
                    ))
                    .child(algorithm_filter_button(
                        "待补充",
                        counts.attention(),
                        "algorithm-filter-attention",
                        AlgorithmStatusFilter::Attention,
                        self.algorithm_ui.filter == AlgorithmStatusFilter::Attention,
                        cx,
                    )),
            );
        if unregistered > 0 {
            let open = self.algorithm_ui.unregistered_open;
            toolbar = toolbar.child(controls::press_button(
                div()
                    .id("algorithm-unregistered-toggle")
                    .aria_label(format!("未登记文件 {unregistered}"))
                    .aria_selected(open)
                    .debug_selector(|| "algorithm-unregistered-toggle".to_string())
                    .role(gpui::Role::Button)
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(tokens::GRID))
                    .h(px(controls::INPUT_HEIGHT))
                    .px(px(2. * tokens::GRID))
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .cursor_pointer()
                    .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .child(
                        div()
                            .font_features(tokens::tnum(&gpui::FontFeatures::default()))
                            .child(format!("{unregistered} 未登记")),
                    )
                    .child(if open { "▾" } else { "▸" }),
                cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_algorithm_unregistered(cx);
                }),
            ));
        }
        toolbar
            .child(algorithm_action_button(
                if self.algorithm_ui.loading {
                    "索引中…"
                } else {
                    "重新索引"
                },
                "algorithm-reload",
                !self.algorithm_ui.loading,
                self.algorithm_ui.index.is_none() && self.algorithm_ui.error.is_none(),
                Self::reload_algorithms_action,
                cx,
            ))
            .into_any_element()
    }

    pub(in crate::app) fn render_algorithm_search_input(
        &self,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.algorithm_ui.search_active;
        let value = self.algorithm_ui.query.clone();
        let mut input = controls::input("algorithm-search-input", active)
            .flex_1()
            .min_w(px(28. * tokens::GRID))
            .max_w(px(60. * tokens::GRID))
            .track_focus(&self.algorithm_focus)
            .tab_stop(true)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.focus_algorithm_search(window, cx);
                }),
            );
        if active {
            input = input
                .on_key_down(cx.listener(Self::on_algorithm_search_key_down))
                .child(AlgorithmSearchInputElement { app: cx.entity() });
        } else if value.is_empty() {
            input = input.child(controls::placeholder(SEARCH_PLACEHOLDER));
        } else {
            input = input.child(controls::value(single_line_display(&value)));
        }
        input.into_any_element()
    }

    pub(in crate::app) fn render_algorithm_body(
        &self,
        docked: bool,
        cx: &mut Context<Self>,
    ) -> Workspace {
        if self.algorithm_ui.loading && self.algorithm_ui.index.is_none() {
            return Workspace::new(controls::loading_rows(
                "algorithm-loading",
                "正在索引 code/ 与理论引用…",
            ));
        }
        if let Some(error) = self.algorithm_ui.error.clone() {
            let error_panel = div()
                .id("algorithm-error")
                .debug_selector(|| "algorithm-error".to_string())
                .overflow_y_scroll()
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .p(px(tokens::PAGE_PAD))
                .flex()
                .flex_col()
                .items_start()
                .gap(px(tokens::SECTION_GAP))
                .child(
                    div()
                        .w_full()
                        .p(px(tokens::PAGE_PAD))
                        .bg(rgb(tokens::DANGER).opacity(0.08))
                        .text_size(px(tokens::BODY))
                        .line_height(px(5. * tokens::GRID))
                        .text_color(rgb(tokens::DANGER))
                        .child(error),
                )
                .child(algorithm_action_button(
                    "重新索引",
                    "algorithm-retry",
                    true,
                    true,
                    Self::reload_algorithms_action,
                    cx,
                ));
            return Workspace::new(error_panel);
        }
        if self.algorithm_ui.index.as_ref().is_some_and(|index| {
            index.modules.is_empty()
                && !(index.unregistered_total > 0 && self.algorithm_ui.unregistered_open)
        }) {
            return Workspace::new(controls::empty_state_action(
                "algorithm-empty",
                "还没有可索引的 Python 模块",
                Some("算法模块来自 code/ 下的 .py 实现文件；测试目录与包初始化文件不计入。"),
                Some(algorithm_action_button(
                    "重新索引",
                    "algorithm-retry",
                    !self.algorithm_ui.loading,
                    true,
                    Self::reload_algorithms_action,
                    cx,
                )),
            ));
        }
        if self.algorithm_ui.index.is_some() {
            return self
                .render_algorithm_detail(docked, cx)
                .rail(self.render_algorithm_module_list(cx));
        }
        let waiting = div()
            .debug_selector(|| "algorithm-waiting".to_string())
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .p(px(tokens::PAGE_PAD))
            .text_size(px(tokens::BODY))
            .text_color(rgb(tokens::MUTED))
            .child("打开算法视图后建立索引。");
        Workspace::new(waiting)
    }

    pub(in crate::app) fn render_algorithm_module_list(
        &self,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(index) = self.algorithm_ui.index.as_ref() else {
            return div().into_any_element();
        };
        let visible = filter_modules(
            &index.modules,
            &self.algorithm_ui.query,
            self.algorithm_ui.filter,
        );
        let mut rows = Vec::new();
        let current = self
            .algorithm_ui
            .extra_cursor
            .map(|pos| visible.len() + pos)
            .or_else(|| {
                visible
                    .iter()
                    .position(|m| self.algorithm_ui.selected_id.as_deref() == Some(&m.id))
            })
            .unwrap_or(0);
        for (position, module) in visible.iter().enumerate() {
            let folder = self.algorithm_ui.folders.get(&module.path);
            let selected = self.algorithm_ui.extra_cursor.is_none()
                && self.algorithm_ui.selected_id.as_deref() == Some(module.id.as_str());
            let id = module.id.clone();
            let selector = format!("algorithm-module-{position}");
            let linked = module.resolved_theory() + module.resolved_validation();
            let mut row = rail_item(selected)
                .id(("algorithm-module", position))
                .when(current == position, |row| {
                    super::super::shell::rail_stop(row, &self.workspace_list_focus)
                })
                .role(gpui::Role::Button)
                .aria_label(format!("{} · {}", module.path, module.status.label()))
                .debug_selector(move || selector.clone())
                .aria_selected(selected)
                .tooltip({
                    let description = format!("{} · {}", module.path, module.status.label());
                    move |_, cx| {
                        cx.new(|_| super::super::sidebar::NavigationTip(description.clone()))
                            .into()
                    }
                })
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    if this.algorithm_ui.marked_range.is_some() {
                        return;
                    }
                    this.algorithm_ui.clear_input_focus();
                    window.focus(&this.workspace_list_focus, cx);
                    this.select_algorithm_module(&id, cx);
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(2. * tokens::GRID))
                        .child(
                            div()
                                .min_w(px(0.))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .truncate()
                                .text_ellipsis_middle()
                                .font_family(code_font())
                                .text_size(px(tokens::BODY))
                                .font_weight(if selected {
                                    gpui::FontWeight::MEDIUM
                                } else {
                                    gpui::FontWeight::NORMAL
                                })
                                .text_color(rgb(if selected {
                                    tokens::ACCENT
                                } else {
                                    tokens::TEXT
                                }))
                                .child(module.name.clone()),
                        )
                        .when_some(folder, |line, parent| {
                            line.child(
                                div()
                                    .flex_none()
                                    .max_w(relative(0.52))
                                    .truncate()
                                    .text_ellipsis_middle()
                                    .text_size(px(tokens::CAPTION))
                                    .text_color(rgb(tokens::MUTED))
                                    .child(parent.clone()),
                            )
                        })
                        .when(
                            matches!(
                                module.status,
                                ModuleStatus::Unreadable | ModuleStatus::Partial
                            ),
                            |line| line.child(algorithm_status_chip(module.status)),
                        ),
                )
                .child(
                    div()
                        .flex_none()
                        .w(px(6. * tokens::GRID))
                        .flex()
                        .justify_end()
                        .font_features(tokens::tnum(&gpui::FontFeatures::default()))
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::MUTED))
                        .child(if linked == 0 {
                            "–".into()
                        } else {
                            linked.to_string()
                        }),
                );
            if !selected {
                row = row.hover(|style| style.bg(rgba(tokens::HOVER_RGBA)));
            }
            rows.push(row.into_any_element());
        }
        if visible.is_empty() && !index.modules.is_empty() {
            rows.push(controls::empty_state_action(
                "algorithm-filter-empty",
                "没有匹配的算法模块",
                None,
                Some(algorithm_action_button(
                    "重置筛选",
                    "algorithm-reset-filters",
                    true,
                    false,
                    Self::clear_algorithm_filters,
                    cx,
                )),
            ));
        }

        let mut content = div()
            .id("algorithm-module-list")
            .debug_selector(|| "algorithm-module-list".to_string())
            .track_scroll(&self.algorithm_ui.scroll)
            .when(
                !visible.is_empty() || self.algorithm_ui.unregistered_open,
                |list| {
                    list.aria_label("算法模块，按上下键选择")
                        .on_key_down(cx.listener(Self::on_module_key))
                },
            )
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .children(rows);
        if index.truncated_files > 0 {
            content = content.child(
                div()
                    .debug_selector(|| "algorithm-truncated-note".to_string())
                    .px(px(2. * tokens::GRID))
                    .py(px(tokens::GRID))
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .child(format!(
                        "已索引前 {} 个实现文件，另有 {} 个超出上限未读取。",
                        index.counts.modules, index.truncated_files
                    )),
            );
        }
        if index.unregistered_total > 0 && self.algorithm_ui.unregistered_open {
            let total = index.unregistered_total;
            let shown = index.unregistered.len();
            let title = if shown < total {
                format!("未登记文件 · 前 {shown} / {total}")
            } else {
                format!("未登记文件 · {total}")
            };
            content = content.child(
                div()
                    .border_t_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .h(px(tokens::BAR))
                    .px(px(tokens::SECTION_GAP))
                    .flex_none()
                    .flex()
                    .items_center()
                    .text_size(px(tokens::BODY))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(tokens::TEXT))
                    .child(title),
            );
            for (position, file) in index.unregistered.iter().enumerate() {
                let path = file.path.clone();
                let selector = format!("algorithm-unregistered-{position}");
                let description = format!("{} · {}", file.path, file.reason);
                let selected = self.algorithm_ui.extra_cursor == Some(position);
                content = content.child(
                    rail_item(selected)
                        .id(("algorithm-unregistered", position))
                        .when(current == visible.len() + position, |row| {
                            super::super::shell::rail_stop(row, &self.workspace_list_focus)
                        })
                        .debug_selector(move || selector.clone())
                        .role(gpui::Role::Button)
                        .aria_label(description.clone())
                        .tooltip(move |_, cx| {
                            cx.new(|_| crate::app::sidebar::NavigationTip(description.clone()))
                                .into()
                        })
                        .h(px(tokens::ROW + 4. * tokens::GRID))
                        .flex_col()
                        .items_start()
                        .justify_center()
                        .gap(px(0.))
                        .cursor_pointer()
                        .when(!selected, |row| {
                            row.hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.open_algorithm_source(&path, None, cx);
                        }))
                        .child(
                            div()
                                .w_full()
                                .min_w(px(0.))
                                .truncate()
                                .text_ellipsis_middle()
                                .font_family(code_font())
                                .child(file.path.clone()),
                        )
                        .child(
                            div()
                                .w_full()
                                .min_w(px(0.))
                                .truncate()
                                .text_size(px(tokens::CAPTION))
                                .text_color(rgb(tokens::MUTED))
                                .child(
                                    file.reason
                                        .split('，')
                                        .next()
                                        .unwrap_or_default()
                                        .to_owned(),
                                ),
                        ),
                );
            }
        }

        rail()
            .min_h(px(0.))
            .child(rail_heading("算法模块").child("引用"))
            .child(content)
            .into_any_element()
    }
}
