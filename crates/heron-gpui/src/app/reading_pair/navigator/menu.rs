use super::bar::{layout, INSET};
use super::*;
use crate::app::design::tokens;

type Item = (&'static str, &'static str, Action);

pub(super) struct Menu {
    previous: FocusHandle,
    focus: FocusHandle,
    selected: Option<&'static str>,
}

#[derive(Clone, Copy)]
enum Action {
    Window(fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>)),
    View(CenterView),
    Command(fn(&mut HeronApp, &mut Context<HeronApp>)),
}

// Reading tools remain separate from the project menu, even in narrow windows.

impl HeronApp {
    fn can_show_desk_menu(&self) -> bool {
        self.uses_desk_bar() && !self.shell_menu_open()
    }

    pub(in crate::app) fn pair_menu_open(&self) -> bool {
        self.desk.menu.is_some() && self.can_show_desk_menu()
    }

    pub(super) fn open_pair_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel_gesture_active()
            || self.guard_paper_note("打开更多操作", cx)
            || self.guard_file_composition(cx)
        {
            return;
        }
        self.close_stroke_menu(cx);
        let menu = Menu {
            previous: window
                .focused(cx)
                .unwrap_or_else(|| self.root_focus.clone()),
            focus: cx.focus_handle(),
            selected: None,
        };
        window.focus(&menu.focus, cx);
        self.desk.menu = Some(menu);
        cx.notify();
    }

    fn close_pair_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = self.desk.menu.take() {
            window.focus(&menu.previous, cx);
            cx.notify();
        }
    }

    pub(in crate::app::reading_pair) fn leave_pair(&mut self, cx: &mut Context<Self>) {
        if self.guard_paper_box(cx)
            || self.guard_paper_note("返回原文", cx)
            || self.guard_source_draft(cx)
        {
            cx.notify();
            return;
        }
        self.restore_paper_editor(cx);
        self.editing = false;
        self.remember_pdf_choice(cx);
        cx.notify();
    }

    fn menu_items(&self, _width: Pixels) -> Vec<Item> {
        let mut items: Vec<Item> = crate::app::chrome::PRIMARY_NAV
            .into_iter()
            .filter(|(_, _, view)| *view != CenterView::Document)
            .map(|(label, id, view)| {
                let selector = if view == CenterView::Settings {
                    "menu-view-settings"
                } else {
                    id
                };
                (label, selector, Action::View(view))
            })
            .collect();
        if self.reading_pair.is_none() {
            return items;
        }
        items.push(("撤销", "btn-undo", Action::Window(Self::undo_toolbar)));
        items.push(("重做", "btn-redo", Action::Window(Self::redo_toolbar)));
        if self
            .document
            .as_ref()
            .is_some_and(|paper| paper.pdf.is_some())
        {
            items.push((
                "建代码块",
                "desk-code-block",
                Action::Command(Self::save_code_block),
            ));
        }
        items.push(("返回原文", "desk-return", Action::Command(Self::leave_pair)));
        items
    }

    fn run_pair_command(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        self.close_pair_menu(window, cx);
        match action {
            Action::Window(command) => command(self, window, cx),
            Action::View(view) => self.switch_center_view(view, window, cx),
            Action::Command(command) => command(self, cx),
        }
    }

    pub(in crate::app) fn on_pair_menu_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let items = self.menu_items(window.viewport_size().width);
        let Some(menu) = self.desk.menu.as_mut() else {
            return;
        };
        cx.stop_propagation();
        let count = items.len();
        let selected = items.iter().position(|item| Some(item.1) == menu.selected);
        match event.keystroke.key.as_str() {
            "escape" if !event.is_held => self.close_pair_menu(window, cx),
            "home" if !event.is_held => {
                menu.selected = items.first().map(|item| item.1);
                cx.notify();
            }
            "end" if !event.is_held => {
                menu.selected = items.last().map(|item| item.1);
                cx.notify();
            }
            "down" | "up" => {
                let next = if event.keystroke.key == "down" {
                    selected.map_or(0, |current| (current + 1) % count)
                } else {
                    selected.map_or(count - 1, |current| (current + count - 1) % count)
                };
                menu.selected = Some(items[next].1);
                cx.notify();
            }
            "enter" | "space" if !event.is_held => {
                if let Some(index) = selected {
                    self.run_pair_command(items[index].2, window, cx);
                }
            }
            _ => {}
        }
    }

    fn pair_secondary(&self, width: Pixels, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("desk-file-actions")
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(tokens::GRID))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|app, _, window, cx| {
                    window.prevent_default();
                    if let Some(menu) = &app.desk.menu {
                        window.focus(&menu.previous, cx);
                    }
                }),
            )
            .on_click(cx.listener(|app, _, _, cx| {
                app.desk.menu = None;
                cx.stop_propagation();
                cx.notify();
            }))
            .when(!self.has_parked_source_drafts(), |row| {
                row.children(self.render_checkpoint_action(cx))
                    .child(self.render_research_copy_action(cx))
            })
            .when(width < px(1200.), |row| {
                row.children(self.render_checkpoint_resume(cx))
            })
            .children(self.render_file_revert(cx))
    }

    /// 低频控件：标注工具、缩放、自动显示、贴签、保存、检视都收在这一屏里。
    fn pair_low_frequency(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let pdf = self
            .document
            .as_ref()
            .is_some_and(|paper| paper.pdf.is_some());
        let dirty = self.editor.as_ref().is_some_and(EditorDocument::dirty);
        div()
            .id("desk-more-low-frequency")
            .debug_selector(|| "desk-more-low-frequency".into())
            .w_full()
            .mt(px(tokens::GRID))
            .pt(px(tokens::GRID))
            .border_t_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(tokens::GRID))
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.prevent_default()
            })
            // 点这里的控件等于「用完了 ⋯」：捕获阶段先收起菜单，控件自己的点击照常执行，
            // 这样贴签、缩放、标注仍然看到的是「菜单已关闭」的状态。
            .capture_any_mouse_up(cx.listener(|app, _, window, cx| {
                if app.desk.menu.is_some() {
                    app.close_pair_menu(window, cx);
                }
            }))
            .when(pdf, |row| {
                row.child(self.pdf_annotate_controls(cx))
                    .children(self.zoom_group(cx))
                    .children(self.view_group(cx))
            })
            .child(
                button(
                    if self.sticky_hit_needed() {
                        "取消"
                    } else {
                        "贴签"
                    },
                    "desk-place-note",
                    Self::toggle_sticky,
                    cx,
                )
                .w(px(layout::STICKY))
                .aria_label(if self.sticky_hit_needed() {
                    "取消放置便签"
                } else {
                    "在论文或源码上放置便签"
                })
                .when(self.sticky_hit_needed(), |item| {
                    item.bg(rgb(tokens::ACCENT_SOFT))
                        .text_color(rgb(tokens::ACCENT))
                }),
            )
            .child(
                button("保存", "btn-save", Self::save_editor_action, cx)
                    .w(px(9. * tokens::GRID))
                    .aria_label(if dirty {
                        "保存更改，有未保存的修改"
                    } else {
                        "保存更改，当前没有未保存的修改"
                    })
                    .when(dirty, |item| {
                        item.bg(rgb(tokens::ACCENT_SOFT))
                            .text_color(rgb(tokens::ACCENT))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                    })
                    .when(!dirty, |item| item.text_color(rgb(tokens::MUTED))),
            )
            .child(
                button(
                    "检视",
                    "desk-toggle-inspector",
                    Self::toggle_pair_inspector,
                    cx,
                )
                .w(px(9. * tokens::GRID))
                .aria_label("显示或收起关联检视器")
                .aria_expanded(
                    self.reading_pair
                        .as_ref()
                        .is_some_and(|pair| pair.inspector_visible()),
                )
                .when(
                    self.reading_pair
                        .as_ref()
                        .is_some_and(|pair| pair.inspector_visible()),
                    |item| {
                        item.bg(rgb(tokens::ACCENT_SOFT))
                            .text_color(rgb(tokens::ACCENT))
                    },
                ),
            )
    }

    /// 顶栏只留结论，`SQLite · rev N` 这类开发者信息放到更多里。
    fn pair_dev_info(&self) -> impl IntoElement {
        let (revision, regions, links) = self
            .session
            .as_ref()
            .map(|session| {
                (
                    session.state().registry_revision,
                    session.registry().file.regions.len(),
                    session.registry().file.links.len(),
                )
            })
            .unwrap_or((0, 0, 0));
        div()
            .debug_selector(|| "desk-more-dev-info".into())
            .w_full()
            .mt(px(tokens::GRID))
            .pt(px(tokens::GRID))
            .border_t_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .px(px(INSET))
            .text_size(px(tokens::CAPTION))
            .text_color(rgb(tokens::MUTED))
            .font_features(self.numerals.features())
            .child(format!(
                "SQLite · rev {revision} · {regions} 区域 · {links} 关联"
            ))
    }

    pub(in crate::app) fn render_pair_menu(
        &self,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.can_show_desk_menu() {
            return None;
        }
        let top = px(tokens::TOPBAR_HEIGHT + tokens::GRID);
        if let Some(menu) = self.stroke_menu(cx) {
            return Some(
                tokens::overlay()
                    .debug_selector(|| "desk-density-menu".into())
                    .absolute()
                    .top(top)
                    .right(px(INSET))
                    .w(px(356.))
                    .p(px(INSET))
                    .occlude()
                    .child(menu)
                    .into_any_element(),
            );
        }
        let menu = self.desk.menu.as_ref()?;
        let mut panel = tokens::overlay()
            .id("desk-more-menu")
            .debug_selector(|| "desk-more-menu".into())
            .absolute()
            .right(px(
                if self.reading_pair.is_some() || self.standalone_pdf() {
                    INSET
                } else {
                    2. * INSET
                },
            ))
            .top(top)
            .w(px(if self.reading_pair.is_some() {
                248.
            } else {
                180.
            }))
            .p(px(INSET))
            .occlude()
            .flex()
            .flex_col()
            .on_click(|_, _, cx| cx.stop_propagation());
        for (label, selector, action) in self.menu_items(width) {
            panel = panel.child(
                div()
                    .id(selector)
                    .debug_selector(move || selector.to_owned())
                    .role(gpui::Role::Button)
                    .aria_label(label)
                    .w_full()
                    .h(px(tokens::ROW))
                    .px(px(INSET))
                    .flex()
                    .items_center()
                    .text_size(px(tokens::BODY))
                    .cursor_pointer()
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .when(menu.selected == Some(selector), |row| {
                        row.bg(rgb(tokens::ACCENT_SOFT))
                            .text_color(rgb(tokens::ACCENT))
                    })
                    .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                    .on_click(cx.listener(move |app, _, window, cx| {
                        cx.stop_propagation();
                        app.run_pair_command(action, window, cx);
                    }))
                    .child(label),
            );
        }
        if self.reading_pair.is_some() {
            panel = panel
                .child(self.pair_secondary(width, cx))
                .child(self.pair_low_frequency(cx));
        } else if self.standalone_pdf() && width < px(1200.) {
            let page_ready = self
                .document
                .as_ref()
                .and_then(|doc| doc.pdf.as_ref())
                .is_some_and(|pdf| pdf.pages.contains_key(&pdf.current_page));
            panel = panel.child(
                div()
                    .id("desk-pdf-secondary")
                    .flex()
                    .flex_wrap()
                    .gap(px(tokens::GRID))
                    .capture_any_mouse_up(
                        cx.listener(|app, _, window, cx| app.close_pair_menu(window, cx)),
                    )
                    .when(self.compact_pdf_tools(width) && page_ready, |row| {
                        row.child(self.paper_sticky_actions(cx))
                    })
                    .children(self.render_checkpoint_resume(cx)),
            );
        }
        panel = panel.child(self.pair_dev_info());
        Some(
            div()
                .id("desk-more-mask")
                .track_focus(&menu.focus)
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .size_full()
                .occlude()
                .on_click(cx.listener(|app, _, window, cx| {
                    cx.stop_propagation();
                    app.close_pair_menu(window, cx);
                }))
                .child(panel)
                .into_any_element(),
        )
    }
}
