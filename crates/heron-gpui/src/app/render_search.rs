//! `app.rs` 拆出的搜索浮层渲染。

use super::*;

impl HeronApp {
    pub(crate) fn render_search_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.search_open {
            return None;
        }
        let mut mode_buttons: Vec<AnyElement> = Vec::new();
        for (mode, label, selector) in SEARCH_MODES {
            if mode == SearchMode::Associations
                && (self.canvas.active || self.center_view != CenterView::Document)
            {
                continue;
            }
            let selected = self.search_mode == mode;
            let listener = cx.listener(move |this, _, window, cx| {
                this.set_search_mode(mode, cx);
                this.focus_search(window, cx);
                cx.notify();
            });
            mode_buttons.push(
                div()
                    .id(selector)
                    .debug_selector(move || selector.to_string())
                    .role(gpui::Role::Button)
                    .aria_selected(selected)
                    .aria_label(label)
                    .hover(|s| s.bg(rgba(tokens::HOVER_RGBA)))
                    .px_2()
                    .py(px(design::tokens::GRID))
                    .border_b(px(2.))
                    .border_color(if selected { rgb(ACCENT) } else { rgba(0) })
                    .cursor_pointer()
                    .text_size(px(design::tokens::CAPTION))
                    .when(selected, |button| {
                        button.font_weight(gpui::FontWeight::SEMIBOLD)
                    })
                    .text_color(rgb(if selected { TEXT } else { MUTED }))
                    .on_click(listener)
                    .child(label)
                    .into_any_element(),
            );
        }
        let mut result_rows: Vec<AnyElement> = Vec::new();
        for (index, result) in self.search_results.iter().enumerate() {
            let selected = index == self.search_selected;
            let (tag, title, location, detail) = match result {
                SearchResult::Association(_) => break,
                SearchResult::Path(entry) => ("文件", entry.name.clone(), None, entry.path.clone()),
                SearchResult::Region(hit) => {
                    let context = if hit.summary.trim().is_empty() {
                        truncate_text(&hit.quote, 96)
                    } else {
                        truncate_text(&hit.summary, 96)
                    };
                    let detail = if context.is_empty() {
                        hit.path.clone()
                    } else {
                        format!("{} · {}", hit.path, context)
                    };
                    ("区域", hit.label.clone(), None, detail)
                }
                SearchResult::Content(hit) => (
                    "内容",
                    format!("{}:{}", hit.path, hit.line),
                    None,
                    hit.text.clone(),
                ),
                SearchResult::Symbol(hit) => (
                    code_symbol_kind_label(hit.kind),
                    hit.qualified_name.clone(),
                    Some(format!("{}:{} ·", hit.path, hit.line)),
                    hit.detail.clone(),
                ),
            };
            let tag_width =
                (tag.chars().count() as f32 * design::tokens::CAPTION + 8.).clamp(24., 56.);
            let listener = cx.listener(move |this, _, window, cx| {
                this.activate_search_result(index, window, cx);
            });
            result_rows.push(
                div()
                    .id(("search-result", index))
                    .role(gpui::Role::Button)
                    .aria_selected(selected)
                    .min_h(px(tokens::ROW))
                    .debug_selector(move || format!("search-result-{index}"))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py(px(design::tokens::GRID))
                    .rounded(px(design::tokens::GRID))
                    .cursor_pointer()
                    .when(selected, |row| row.bg(rgb(tokens::NAV_SELECTED)))
                    .when(!selected, |row| {
                        row.hover(|style| style.bg(rgb(tokens::SIDEBAR)))
                    })
                    .on_click(listener)
                    .child(
                        div()
                            .w(px(tag_width))
                            .flex_none()
                            .text_size(px(design::tokens::CAPTION))
                            .text_color(rgb(MUTED))
                            .child(tag),
                    )
                    .child(
                        div()
                            .w(px(if matches!(result, SearchResult::Path(_)) {
                                152.
                            } else {
                                176.
                            }))
                            .flex_none()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .truncate()
                            .when(
                                matches!(result, SearchResult::Path(_) | SearchResult::Content(_)),
                                |item| item.text_ellipsis_middle(),
                            )
                            .text_size(px(design::tokens::CAPTION))
                            .when(matches!(result, SearchResult::Content(_)), |item| {
                                item.font_features(self.numerals.features())
                            })
                            .font_weight(if selected {
                                gpui::FontWeight::SEMIBOLD
                            } else {
                                gpui::FontWeight::MEDIUM
                            })
                            .text_color(rgb(TEXT))
                            .child(title),
                    )
                    .when_some(location, |row, location| {
                        row.child(
                            div()
                                .flex_none()
                                .max_w(relative(0.4))
                                .truncate()
                                .text_size(px(design::tokens::CAPTION))
                                .font_features(self.numerals.features())
                                .text_color(rgb(MUTED))
                                .child(location),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .truncate()
                            .when(matches!(result, SearchResult::Path(_)), |item| {
                                item.text_ellipsis_middle()
                            })
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(MUTED))
                            .child(detail),
                    )
                    .into_any_element(),
            );
        }
        let footer = if self.search_loading {
            div()
                .text_size(px(design::tokens::CAPTION))
                .text_color(rgb(MUTED))
                .debug_selector(|| "search-loading".into())
                .child(match self.search_mode {
                    SearchMode::QuickOpen => "正在查找文件…",
                    SearchMode::Content => "正在搜索项目内容…",
                    SearchMode::Symbols => "正在查找符号…",
                    SearchMode::Associations => "正在查找关联…",
                })
                .into_any_element()
        } else if let Some(error) = &self.search_error {
            let detail = error.clone();
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .w_full()
                .child(
                    div()
                        .id("search-error-detail")
                        .debug_selector(|| "search-error".to_string())
                        .flex_1()
                        .min_w(px(0.))
                        .overflow_hidden()
                        .truncate()
                        .text_size(px(design::tokens::CAPTION))
                        .text_color(rgb(ERROR))
                        .child(error.clone())
                        .tooltip(move |_, cx| {
                            cx.new(|_| sidebar::NavigationTip(detail.clone())).into()
                        }),
                )
                .child(
                    div()
                        .id("search-retry")
                        .debug_selector(|| "search-retry".into())
                        .role(gpui::Role::Button)
                        .aria_label("重试搜索")
                        .flex_none()
                        .px_2()
                        .py(px(design::tokens::GRID))
                        .rounded(px(design::tokens::GRID))
                        .border_1()
                        .border_color(rgba(design::tokens::BORDER_RGBA))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(tokens::HOVER_RGBA)))
                        .active(|s| s.bg(rgb(tokens::NAV_SELECTED)))
                        .text_size(px(design::tokens::CAPTION))
                        .text_color(rgb(ACCENT))
                        .on_click(cx.listener(|this, _, _, cx| this.refresh_search(cx)))
                        .child("重试"),
                )
                .into_any_element()
        } else if self.search_mode == SearchMode::Associations {
            let count = self.search_results.len();
            let message = if count == 0 {
                if self.search_query.trim().is_empty() {
                    "当前没有可定位的关联".to_string()
                } else {
                    "未找到关联，试试更短的关键词".to_string()
                }
            } else {
                format!(
                    "{} / {count} 条关联 · ↑ ↓ 选择 · Enter 定位 · Esc 关闭",
                    self.search_selected + 1
                )
            };
            div()
                .when(count == 0, |footer| {
                    footer.debug_selector(|| "search-empty".into())
                })
                .font_features(self.numerals.features())
                .text_size(px(design::tokens::CAPTION))
                .text_color(rgb(design::tokens::MUTED))
                .child(message)
                .into_any_element()
        } else if self.search_mode == SearchMode::Symbols {
            if self.search_results.is_empty() {
                div()
                    .debug_selector(|| "search-empty".to_string())
                    .text_size(px(design::tokens::CAPTION))
                    .text_color(rgb(MUTED))
                    .child(if self.search_query.trim().is_empty() {
                        "当前源码没有可列出的函数、类或方法。"
                    } else {
                        "当前文件没有匹配的函数、类或方法。"
                    })
                    .into_any_element()
            } else {
                div()
                    .w_full()
                    .flex()
                    .justify_between()
                    .text_size(px(design::tokens::CAPTION))
                    .font_features(self.numerals.features())
                    .text_color(rgb(MUTED))
                    .child(format!(
                        "{} 个声明{}",
                        self.search_results.len(),
                        if self.search_truncated {
                            " · 已截断"
                        } else {
                            ""
                        }
                    ))
                    .child("Ctrl+T · 当前文件")
                    .into_any_element()
            }
        } else if self.search_query.trim().is_empty() {
            div()
                .text_size(px(design::tokens::CAPTION))
                .text_color(rgb(FAINT))
                .child("↑ ↓ 选择    Enter 打开    Esc 关闭")
                .into_any_element()
        } else if self.search_results.is_empty() {
            let message = if self.search_diagnostics > 0 {
                format!("没有匹配结果 · 跳过 {} 个文件", self.search_diagnostics)
            } else if self.search_mode == SearchMode::QuickOpen {
                "未找到文件，输入文件名的一部分即可查找。".to_string()
            } else {
                "项目中未找到匹配内容，试试更短的关键词。".to_string()
            };
            div()
                .debug_selector(|| "search-empty".to_string())
                .text_size(px(design::tokens::CAPTION))
                .font_features(self.numerals.features())
                .text_color(rgb(MUTED))
                .child(message)
                .into_any_element()
        } else {
            div()
                .w_full()
                .flex()
                .justify_between()
                .text_size(px(design::tokens::CAPTION))
                .font_features(self.numerals.features())
                .text_color(rgb(MUTED))
                .child(format!("{} 条结果", self.search_results.len()))
                .child(format!(
                    "{} {} 项{}{}",
                    "扫描",
                    self.search_scanned,
                    if self.search_truncated {
                        " · 已截断"
                    } else {
                        ""
                    },
                    if self.search_diagnostics > 0 {
                        format!(" · 跳过 {} 个文件", self.search_diagnostics)
                    } else {
                        String::new()
                    }
                ))
                .into_any_element()
        };
        let input_listener = cx.listener(|this, _, window, cx| {
            this.focus_search(window, cx);
        });
        Some(design::motion::appear(
            div()
                .id("search-overlay")
                .debug_selector(|| "search-overlay".to_string())
                .absolute()
                .top(px(design::tokens::TOPBAR_HEIGHT + design::tokens::GRID))
                .left(px(0.))
                .right(px(0.))
                .flex()
                .justify_center()
                .occlude()
                .on_key_down(cx.listener(Self::on_search_key_down))
                .child(
                    design::tokens::overlay()
                        .w(px(720.))
                        .max_w(relative(0.9))
                        .flex()
                        .flex_col()
                        .gap(px(2. * tokens::GRID))
                        .p(px(tokens::SECTION_GAP))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .px_1()
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_1()
                                        .children(mode_buttons),
                                )
                                .child(
                                    div()
                                        .id("search-close")
                                        .role(gpui::Role::Button)
                                        .aria_label("关闭搜索")
                                        .hover(|s| s.bg(rgba(tokens::HOVER_RGBA)))
                                        .active(|s| s.bg(rgb(tokens::NAV_SELECTED)))
                                        .px_2()
                                        .py(px(design::tokens::GRID))
                                        .rounded(px(design::tokens::CONTROL_RADIUS))
                                        .cursor_pointer()
                                        .text_size(px(design::tokens::CAPTION))
                                        .text_color(rgb(MUTED))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.close_search(Some(window), cx);
                                            cx.notify();
                                        }))
                                        .child("Esc"),
                                ),
                        )
                        .child(
                            div()
                                .id("search-input")
                                .debug_selector(|| "search-input".to_string())
                                .track_focus(&self.search_focus)
                                .cursor(gpui::CursorStyle::IBeam)
                                .on_mouse_down(gpui::MouseButton::Left, input_listener)
                                .h(px(tokens::BAR))
                                .px_2()
                                .flex()
                                .items_center()
                                .rounded(px(design::tokens::CONTROL_RADIUS))
                                .border_1()
                                .border_color(rgb(ACCENT))
                                .bg(rgb(tokens::PANEL))
                                .text_size(px(tokens::BODY))
                                .text_color(rgb(TEXT))
                                .child(SearchInputElement { app: cx.entity() }),
                        )
                        .children(self.association_results(cx))
                        .when(!result_rows.is_empty(), |this| {
                            this.child(
                                div()
                                    .id("search-results")
                                    .max_h(px(340.))
                                    .overflow_y_scroll()
                                    .children(result_rows),
                            )
                        })
                        .child(
                            div()
                                .border_t_1()
                                .border_color(rgba(tokens::BORDER_RGBA))
                                .px_2()
                                .pt_2()
                                .child(footer),
                        ),
                ),
            "search-surface-enter",
            cx,
        ))
    }
}
