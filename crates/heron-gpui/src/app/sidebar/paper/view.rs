use super::*;
use crate::app::design::tokens;

impl HeronApp {
    fn paper_chapter_context_items(&self, row: usize) -> Vec<sidebar::ContextMenuItem> {
        let index = &self.sidebar.paper;
        let Some(chapter) = index.chapters.rows.get(row) else {
            return Vec::new();
        };
        let mut items = Vec::new();
        if let Some(location) = chapter.location.filter(|location| *location > 0) {
            items.push(sidebar::ContextMenuItem::action(
                "跳转到此章节",
                move |app, window, cx| {
                    if app
                        .sidebar
                        .paper
                        .chapters
                        .rows
                        .get(row)
                        .and_then(|chapter| chapter.location)
                        == Some(location)
                        && app.visit_paper_location(location, cx)
                    {
                        window.focus(&app.root_focus, cx);
                    }
                },
            ));
        } else {
            items.push(sidebar::ContextMenuItem::disabled(
                "跳转到此章节",
                "书签没有有效页码，请从页码索引跳转",
            ));
        }
        let title = chapter.title.clone();
        items.push(sidebar::ContextMenuItem::action(
            "复制标题",
            move |app, _, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(title.clone()));
                app.status = Status {
                    tone: Tone::Success,
                    message: format!("已复制章节标题 · {title}"),
                };
                cx.notify();
            },
        ));
        if !index.chapters.rows.is_empty() {
            let label = if index.show_grid() {
                "查看全部页码"
            } else {
                "切换页码索引"
            };
            items.push(sidebar::ContextMenuItem::action(
                label,
                |app, window, cx| {
                    app.toggle_paper_grid(cx);
                    window.focus(&app.sidebar.paper_focus, cx);
                },
            ));
        }
        items
    }

    fn paper_page_context_items(&self, page: usize) -> Vec<sidebar::ContextMenuItem> {
        let index = &self.sidebar.paper;
        let total_pages = self
            .document
            .as_ref()
            .and_then(|document| document.pdf.as_ref())
            .map(|pdf| pdf.document.page_count());
        let valid = total_pages.is_some_and(|total| page >= 1 && page <= total);
        let mut items = Vec::new();
        if valid {
            items.push(sidebar::ContextMenuItem::action(
                format!("跳转到第 {page} 页"),
                move |app, window, cx| {
                    let valid = app
                        .document
                        .as_ref()
                        .and_then(|document| document.pdf.as_ref())
                        .is_some_and(|pdf| page >= 1 && page <= pdf.document.page_count());
                    if valid && app.visit_paper_location(page, cx) {
                        window.focus(&app.root_focus, cx);
                    }
                },
            ));
        } else {
            items.push(sidebar::ContextMenuItem::disabled(
                format!("跳转到第 {page} 页"),
                "此页不在当前文档范围内",
            ));
        }
        if !index.chapters.rows.is_empty() {
            items.push(sidebar::ContextMenuItem::action(
                "返回章节索引",
                |app, window, cx| {
                    app.toggle_paper_grid(cx);
                    window.focus(&app.sidebar.paper_focus, cx);
                },
            ));
        }
        items
    }

    pub(in crate::app) fn render_paper_index(&self, cx: &mut Context<Self>) -> AnyElement {
        let index = &self.sidebar.paper;
        let pdf = self
            .document
            .as_ref()
            .and_then(|document| document.pdf.as_ref());
        let chapters = index.chapters.rows.len();
        let mut body = div()
            .id("paper-index")
            .bg(rgb(tokens::SIDEBAR))
            .child(
                div()
                    .flex_none()
                    .h(px(tokens::BAR))
                    .px(px(tokens::SECTION_GAP))
                    .flex()
                    .items_center()
                    .text_size(px(tokens::TITLE))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(tokens::TEXT))
                    .child(if index.show_grid() && pdf.is_some() {
                        "页码导航"
                    } else {
                        "文档目录"
                    }),
            )
            .track_focus(&self.sidebar.paper_focus)
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .when(index.show_grid(), |body| body.overflow_y_scroll());
        if let Some(pdf) = pdf.filter(|pdf| pdf.document.page_count() > 0) {
            let total = pdf.document.page_count();
            let range = index.pages(pdf.current_page, total);
            let grid = index.show_grid();
            let label = if grid && total > 999 {
                format!("{}–{}", range.start + 1, range.end)
            } else if grid && total > GROUP {
                format!("{}–{} / {total}", range.start + 1, range.end)
            } else {
                format!("{} / {total} 页", pdf.current_page + 1)
            };
            body = body.child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .px(px(8.))
                    .h(px(tokens::ROW))
                    .text_size(px(tokens::CAPTION))
                    .line_height(px(17.))
                    .text_color(rgb(tokens::MUTED))
                    .when(grid && total > GROUP, |bar| {
                        bar.child(index.group_button(false, range.start > 0, cx))
                    })
                    .child(
                        div()
                            .min_w(px(0.))
                            .truncate()
                            .font_features(self.numerals.features())
                            .child(label),
                    )
                    .when(grid && total > GROUP, |bar| {
                        bar.child(index.group_button(true, range.end < total, cx))
                    })
                    .when(chapters > 0, |bar| {
                        let label = if grid { "返回章节" } else { "全部页码" };
                        bar.child(
                            crate::app::design::controls::press_button(
                                div()
                                    .id("paper-grid-toggle")
                                    .debug_selector(|| "paper-grid-toggle".into())
                                    .role(gpui::Role::Button)
                                    .aria_label(label)
                                    .aria_selected(grid)
                                    .flex_none()
                                    .ml_auto()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(tokens::CONTROL_RADIUS))
                                    .text_color(rgb(tokens::ACCENT))
                                    .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                                        window.prevent_default()
                                    })
                                    .cursor_pointer()
                                    .hover(|style| style.bg(rgb(tokens::ACCENT_SOFT)))
                                    .child(label),
                                cx.listener(move |app, _: &gpui::ClickEvent, _, cx| {
                                    app.toggle_paper_grid(cx);
                                }),
                            )
                            .into_any_element(),
                        )
                    }),
            );
            let columns = if total > 999 { 3 } else { 5 };
            for start in range.clone().step_by(columns) {
                let row = div()
                    .flex_none()
                    .h(px(tokens::BAR))
                    .flex()
                    .px(px(8.))
                    .gap(px(tokens::GRID))
                    .font_features(self.numerals.features())
                    .children((start..start + columns).map(|page| {
                        if page < range.end {
                            index.page_button(page + 1, page == pdf.current_page, cx)
                        } else {
                            div().flex_1().into_any_element()
                        }
                    }));
                body = body.child(row);
            }
        }
        if chapters == 0
            && pdf.is_none_or(|pdf| pdf.document.page_count() == 0)
            && index.chapters.warning.is_none()
        {
            body = body.child(
                div()
                    .px(px(tokens::SECTION_GAP))
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .child("当前文档没有可跳转的章节。"),
            );
        }
        if let Some(message) = index.chapters.warning {
            body = body.child(
                div()
                    .px_2()
                    .text_size(px(tokens::CAPTION))
                    .line_height(px(17.))
                    .text_color(rgb(tokens::WARN))
                    .child(message),
            );
        }
        if !index.show_grid() {
            let processor = cx.processor(|app, range: Range<usize>, _, cx| {
                range.filter_map(|row| app.chapter_row(row, cx)).collect()
            });
            body = body.child(
                uniform_list("paper-chapters", chapters, processor)
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .track_scroll(&index.scroll),
            );
        }
        body.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .into_any_element()
    }

    fn chapter_row(&self, row: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let index = &self.sidebar.paper;
        let chapter = index.chapters.rows.get(row)?;
        let current = index.current == Some(row);
        let selected = index.selected == Some(ContextTarget::Chapter(row));
        let selected_focus = index.selected_focus.clone();
        let location = chapter.location;
        let target = match location {
            Some(number) if self.document.as_ref()?.is_pdf => number.to_string(),
            Some(line) => format!("L{line}"),
            None => "无页码".into(),
        };
        let label = format!("{} · {target}", chapter.title);
        let context_row = row;
        let mut button = div()
            .id(("paper-chapter", row))
            .debug_selector(move || format!("paper-chapter-{row}"))
            .role(gpui::Role::Button)
            .aria_label(label.clone())
            .aria_selected(current)
            .tooltip(move |_, cx| cx.new(|_| NavigationTip(label.clone())).into())
            .flex()
            .items_center()
            .gap(px(tokens::GRID))
            .w_full()
            .h(px(tokens::ROW))
            .pl(px(8. + 8. * chapter.depth.min(3) as f32))
            .pr_2()
            .text_size(px(self.nav_font))
            .line_height(px(20.))
            .text_color(rgb(if current || selected {
                tokens::ACCENT
            } else {
                tokens::TEXT
            }))
            .when(current, |row| {
                row.bg(rgb(tokens::ACCENT_SOFT))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
            })
            .when(selected, |row| {
                row.bg(rgb(tokens::ACCENT_SOFT))
                    .border_1()
                    .border_color(rgb(tokens::ACCENT))
            })
            .when(location.is_none(), |row| row.text_color(rgb(tokens::MUTED)))
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.prevent_default()
            })
            .cursor_pointer()
            .when(!current && !selected, |row| {
                row.hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
            })
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .child(chapter.title.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(tokens::CAPTION))
                    .font_features(self.numerals.features())
                    .line_height(px(17.))
                    .text_color(rgb(tokens::MUTED))
                    .child(target),
            );
        button = button.on_mouse_down(
            gpui::MouseButton::Right,
            cx.listener(move |app, event: &gpui::MouseDownEvent, window, cx| {
                if app.sidebar.paper.chapters.rows.get(context_row).is_none() {
                    return;
                }
                window.prevent_default();
                cx.stop_propagation();
                let focus = app.select_paper_context(ContextTarget::Chapter(context_row), cx);
                let items = app.paper_chapter_context_items(context_row);
                app.open_sidebar_context_menu(event.position, focus, items, window, cx);
            }),
        );
        let mut action = crate::app::design::controls::press_button(
            button,
            cx.listener(move |app, _: &gpui::ClickEvent, _, cx| {
                if let Some(location) = location {
                    app.visit_paper_location(location, cx);
                } else {
                    app.status = Status {
                        tone: Tone::Warn,
                        message: "书签没有有效页码，请从页码索引跳转".into(),
                    };
                    cx.notify();
                }
            }),
        );
        if selected {
            if let Some(focus) = selected_focus {
                action = action
                    .with_focus_handle(focus)
                    .with_press_key(("paper-chapter-press", row).into());
            }
        }
        Some(action.into_any_element())
    }
}

impl Index {
    fn group_button(&self, next: bool, enabled: bool, cx: &mut Context<HeronApp>) -> AnyElement {
        let (id, label, arrow) = if next {
            ("paper-next-group", "下一组页码", "›")
        } else {
            ("paper-prev-group", "上一组页码", "‹")
        };
        let group = if next {
            self.group + 1
        } else {
            self.group.saturating_sub(1)
        };
        let button = div()
            .id(id)
            .debug_selector(move || id.into())
            .role(gpui::Role::Button)
            .aria_label(label)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .size(px(24.))
            .rounded(px(tokens::CONTROL_RADIUS))
            .text_size(px(tokens::TITLE))
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.prevent_default()
            })
            .text_color(rgb(if enabled { tokens::ACCENT } else { FAINT }))
            .child(arrow);
        if enabled {
            crate::app::design::controls::press_button(
                button
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(tokens::ACCENT_SOFT))),
                cx.listener(move |app, _: &gpui::ClickEvent, _, cx| {
                    app.sidebar.paper.group = group;
                    cx.notify();
                }),
            )
            .into_any_element()
        } else {
            button.into_any_element()
        }
    }

    fn page_button(&self, page: usize, current: bool, cx: &mut Context<HeronApp>) -> AnyElement {
        let marks = self.marks.get(&page).copied().unwrap_or(0);
        let selected = self.selected == Some(ContextTarget::Page(page));
        let selected_focus = self.selected_focus.clone();
        let active = if current { "当前页" } else { "前往" };
        let label = format!("{active} 第 {page} 页 · {marks} 个原理块");
        let mut button = div()
            .id(("paper-page", page))
            .debug_selector(move || format!("paper-page-{page}"))
            .role(gpui::Role::Button)
            .aria_label(label.clone())
            .aria_selected(current)
            .tooltip(move |_, cx| cx.new(|_| NavigationTip(label.clone())).into())
            .flex_1()
            .min_w(px(0.))
            .h(px(36.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .rounded(px(tokens::CONTROL_RADIUS))
            .border_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .when(current, |button| button.border_color(rgb(tokens::ACCENT)))
            .when(selected, |button| button.border_color(rgb(tokens::ACCENT)))
            .bg(rgb(if current {
                tokens::ACCENT
            } else {
                tokens::PANEL
            }))
            .text_color(rgb(if current { tokens::PANEL } else { tokens::TEXT }))
            .text_size(px(tokens::CAPTION))
            .line_height(px(17.))
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.prevent_default()
            })
            .cursor_pointer()
            .hover(|style| style.border_color(rgb(tokens::ACCENT)))
            .child(page.to_string())
            .when(marks > 0, |button| {
                button.child(
                    div()
                        .text_color(rgb(if current {
                            tokens::PANEL
                        } else {
                            tokens::ACCENT
                        }))
                        .child(if marks > 99 {
                            "99+".into()
                        } else {
                            format!("{marks} 块")
                        }),
                )
            });
        button = button.on_mouse_down(
            gpui::MouseButton::Right,
            cx.listener(move |app, event: &gpui::MouseDownEvent, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                let focus = app.select_paper_context(ContextTarget::Page(page), cx);
                let items = app.paper_page_context_items(page);
                app.open_sidebar_context_menu(event.position, focus, items, window, cx);
            }),
        );
        let mut action = crate::app::design::controls::press_button(
            button,
            cx.listener(move |app, _: &gpui::ClickEvent, _, cx| {
                app.visit_paper_location(page, cx);
            }),
        );
        if selected {
            if let Some(focus) = selected_focus {
                action = action
                    .with_focus_handle(focus)
                    .with_press_key(("paper-page-press", page).into());
            }
        }
        action.into_any_element()
    }
}
