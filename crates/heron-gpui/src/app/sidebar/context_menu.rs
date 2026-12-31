use super::*;
use crate::app::design::tokens;
use gpui::{ClipboardItem, MouseButton, Point};
use std::rc::Rc;

pub(in crate::app) type ContextAction =
    Rc<dyn Fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>)>;

pub(in crate::app) struct ContextMenuItem {
    pub label: String,
    pub reason: Option<String>,
    pub action: Option<ContextAction>,
    pub dangerous: bool,
}

impl ContextMenuItem {
    pub(in crate::app) fn action(
        label: impl Into<String>,
        action: impl Fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>) + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            reason: None,
            action: Some(Rc::new(action)),
            dangerous: false,
        }
    }

    pub(in crate::app) fn dangerous(
        label: impl Into<String>,
        action: impl Fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>) + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            reason: None,
            action: Some(Rc::new(action)),
            dangerous: true,
        }
    }

    pub(in crate::app) fn disabled(label: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            reason: Some(reason.into()),
            action: None,
            dangerous: false,
        }
    }
}

pub(in crate::app) struct ContextMenu {
    pub(in crate::app) previous: FocusHandle,
    pub(in crate::app) focuses: Vec<FocusHandle>,
    pub(in crate::app) position: Point<Pixels>,
    pub(in crate::app) selected: usize,
    pub(in crate::app) items: Vec<ContextMenuItem>,
}

pub(in crate::app) fn copy_path_item(path: String) -> ContextMenuItem {
    ContextMenuItem::action("复制路径", move |app, _, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
        app.status = Status {
            tone: Tone::Success,
            message: format!("已复制路径 · {path}"),
        };
        cx.notify();
    })
}

impl ContextMenu {
    fn first_enabled(&self) -> usize {
        self.items
            .iter()
            .position(|item| item.action.is_some())
            .unwrap_or(0)
    }

    fn step(&mut self, delta: isize) {
        let len = self.items.len();
        if len == 0 {
            return;
        }
        let mut next = self.selected;
        for _ in 0..len {
            next = (next as isize + delta).rem_euclid(len as isize) as usize;
            if self.items[next].action.is_some() {
                self.selected = next;
                return;
            }
        }
    }

    fn focused(&self, window: &Window) -> Option<usize> {
        self.focuses
            .iter()
            .position(|focus| focus.is_focused(window))
    }
}

impl HeronApp {
    pub(in crate::app) fn open_sidebar_context_menu(
        &mut self,
        position: Point<Pixels>,
        previous: FocusHandle,
        items: Vec<ContextMenuItem>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let items = if items.is_empty() {
            vec![ContextMenuItem::disabled(
                "未选中可操作的内容",
                "请选择其他条目",
            )]
        } else {
            items
        };
        let focuses: Vec<_> = items
            .iter()
            .map(|_| cx.focus_handle().tab_stop(true))
            .collect();
        let selected = items
            .iter()
            .position(|item| item.action.is_some())
            .unwrap_or(0);
        window.focus(&focuses[selected], cx);
        self.desk.sidebar_menu = Some(ContextMenu {
            previous,
            focuses,
            position,
            selected,
            items,
        });
        cx.notify();
    }

    pub(in crate::app) fn sidebar_context_menu_open(&self) -> bool {
        self.desk.sidebar_menu.is_some()
    }

    pub(in crate::app) fn close_sidebar_context_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(menu) = self.desk.sidebar_menu.take() {
            window.focus(&menu.previous, cx);
            cx.notify();
        }
    }

    fn run_sidebar_context_action(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = self.desk.sidebar_menu.as_ref() else {
            return;
        };
        if index >= menu.items.len() || menu.items[index].action.is_none() {
            return;
        }
        let menu = self.desk.sidebar_menu.take().expect("checked context menu");
        let action = menu.items[index].action.clone();
        window.focus(&menu.previous, cx);
        if let Some(action) = action {
            action(self, window, cx);
        }
        cx.notify();
    }

    pub(in crate::app) fn on_sidebar_context_menu_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.sidebar_context_menu_open() {
            return;
        }
        let key = event.keystroke.key.as_str();
        if key == "f11" && !event.keystroke.modifiers.modified() {
            return;
        }
        if matches!(key, "enter" | "space") {
            if !event.keystroke.modifiers.modified() && !event.is_held {
                let index = self
                    .desk
                    .sidebar_menu
                    .as_ref()
                    .and_then(|menu| menu.focused(window).or(Some(menu.selected)));
                if let Some(index) = index {
                    window.prevent_default();
                    self.run_sidebar_context_action(index, window, cx);
                }
            }
            cx.stop_propagation();
            return;
        }
        if (event.keystroke.modifiers.modified()
            && !(event.keystroke.modifiers.shift && key == "tab")
            && key != "escape")
            || !matches!(key, "escape" | "up" | "down" | "home" | "end" | "tab")
        {
            cx.stop_propagation();
            return;
        }
        cx.stop_propagation();
        match key {
            "escape" if !event.is_held => self.close_sidebar_context_menu(window, cx),
            "tab" if !event.is_held => {
                window.prevent_default();
                let next = self.desk.sidebar_menu.as_mut().map(|menu| {
                    let start = menu.focused(window).unwrap_or(menu.selected);
                    menu.selected = start;
                    menu.step(if event.keystroke.modifiers.shift {
                        -1
                    } else {
                        1
                    });
                    menu.selected
                });
                if let Some(index) = next {
                    let focus = self
                        .desk
                        .sidebar_menu
                        .as_ref()
                        .map(|menu| menu.focuses[index].clone());
                    if let Some(focus) = focus {
                        window.focus(&focus, cx);
                    }
                }
                cx.notify();
            }
            "down" | "up" if !event.is_held => {
                let next = self.desk.sidebar_menu.as_mut().map(|menu| {
                    menu.selected = menu.focused(window).unwrap_or(menu.selected);
                    menu.step(if key == "down" { 1 } else { -1 });
                    menu.selected
                });
                if let Some(index) = next {
                    let focus = self
                        .desk
                        .sidebar_menu
                        .as_ref()
                        .map(|menu| menu.focuses[index].clone());
                    if let Some(focus) = focus {
                        window.focus(&focus, cx);
                    }
                }
                cx.notify();
            }
            "home" if !event.is_held => {
                let next = self.desk.sidebar_menu.as_mut().map(|menu| {
                    menu.selected = menu.first_enabled();
                    menu.selected
                });
                if let Some(index) = next {
                    let focus = self
                        .desk
                        .sidebar_menu
                        .as_ref()
                        .map(|menu| menu.focuses[index].clone());
                    if let Some(focus) = focus {
                        window.focus(&focus, cx);
                    }
                }
                cx.notify();
            }
            "end" if !event.is_held => {
                let next = self.desk.sidebar_menu.as_mut().map(|menu| {
                    menu.selected = menu
                        .items
                        .iter()
                        .rposition(|item| item.action.is_some())
                        .unwrap_or(0);
                    menu.selected
                });
                if let Some(index) = next {
                    let focus = self
                        .desk
                        .sidebar_menu
                        .as_ref()
                        .map(|menu| menu.focuses[index].clone());
                    if let Some(focus) = focus {
                        window.focus(&focus, cx);
                    }
                }
                cx.notify();
            }
            _ => {}
        }
    }

    pub(in crate::app) fn render_sidebar_context_menu(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let menu = self.desk.sidebar_menu.as_ref()?;
        let width = px(224.);
        let item_height = px(tokens::ROW);
        let separators = menu
            .items
            .iter()
            .enumerate()
            .filter(|(index, item)| {
                *index > 0 && item.dangerous && !menu.items[*index - 1].dangerous
            })
            .count();
        let height =
            px(tokens::BAR + menu.items.len() as f32 * tokens::ROW + separators as f32 * 9. + 14.);
        let viewport = window.viewport_size();
        let margin = px(8.);
        let max_x = (viewport.width - width - margin).max(margin);
        let max_y = (viewport.height - height - margin).max(margin);
        let x = if menu.position.x + width <= viewport.width - margin {
            menu.position.x.max(margin)
        } else {
            (menu.position.x - width).max(margin)
        }
        .min(max_x);
        let y = if menu.position.y + height <= viewport.height - margin {
            menu.position.y.max(margin)
        } else {
            (menu.position.y - height).max(margin)
        }
        .min(max_y);
        let mut panel = tokens::overlay()
            .id("sidebar-context-menu")
            .debug_selector(|| "sidebar-context-menu".into())
            .role(gpui::Role::Menu)
            .aria_label("操作菜单")
            .occlude()
            .absolute()
            .left(x)
            .top(y)
            .w(width)
            .max_h((viewport.height - margin * 2.).max(px(tokens::ROW)))
            .overflow_y_scroll()
            .p(px(6.))
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .h(px(tokens::BAR))
                    .px(px(2. * tokens::GRID))
                    .flex()
                    .items_center()
                    .text_size(px(tokens::CAPTION))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(tokens::MUTED))
                    .child(if menu.items.iter().any(|item| item.action.is_some()) {
                        "可用操作"
                    } else {
                        "暂无可用操作"
                    })
                    .border_b_1()
                    .border_color(rgba(tokens::BORDER_RGBA)),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation());
        for (index, item) in menu.items.iter().enumerate() {
            if index > 0 && item.dangerous && !menu.items[index - 1].dangerous {
                panel = panel.child(
                    div()
                        .debug_selector(|| "sidebar-context-separator".into())
                        .flex_none()
                        .h(px(1.))
                        .my(px(4.))
                        .mx(px(8.))
                        .bg(rgba(tokens::BORDER_RGBA)),
                );
            }
            let selected = index == menu.selected;
            let enabled = item.action.is_some();
            let focus = menu.focuses[index].clone();
            let label = if enabled {
                item.label.clone()
            } else {
                format!(
                    "{} · {}",
                    item.label,
                    item.reason.as_deref().unwrap_or("当前不可用")
                )
            };
            panel = panel.child(
                div()
                    .id(("sidebar-context-item", index))
                    .debug_selector(move || format!("sidebar-context-item-{index}"))
                    .role(gpui::Role::MenuItem)
                    .aria_label(label.clone())
                    .aria_selected(selected)
                    .aria_description(
                        item.reason
                            .clone()
                            .unwrap_or_else(|| "按 Enter 或空格执行".into()),
                    )
                    .h(item_height)
                    .flex_none()
                    .w_full()
                    .px(px(2. * tokens::GRID))
                    .flex()
                    .items_center()
                    .rounded(px(tokens::GRID))
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(if !enabled {
                        tokens::DISABLED
                    } else if item.dangerous {
                        tokens::DANGER
                    } else {
                        tokens::TEXT
                    }))
                    .track_focus(&focus)
                    .tab_stop(enabled)
                    .focus_visible(|style| {
                        style.shadow(vec![gpui::BoxShadow::new(
                            px(0.),
                            px(0.),
                            rgb(tokens::ACCENT).into(),
                        )
                        .spread_radius(px(2.))
                        .inset()])
                    })
                    .when(selected && enabled, |row| {
                        row.bg(rgb(tokens::NAV_SELECTED))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(if item.dangerous {
                                tokens::DANGER
                            } else {
                                tokens::ACCENT
                            }))
                    })
                    .when(selected && !enabled, |row| row.bg(rgb(tokens::BG)))
                    .when(enabled, |row| {
                        row.cursor_pointer()
                            .when(!selected, |row| {
                                row.hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                            })
                            .on_mouse_move(cx.listener(move |app, _, window, cx| {
                                let focus = app
                                    .desk
                                    .sidebar_menu
                                    .as_ref()
                                    .and_then(|menu| menu.focuses.get(index))
                                    .cloned();
                                if let Some(menu) = app.desk.sidebar_menu.as_mut() {
                                    if menu.selected != index {
                                        menu.selected = index;
                                        if let Some(focus) = focus {
                                            window.focus(&focus, cx);
                                        }
                                        cx.notify();
                                    }
                                }
                            }))
                            .on_click(cx.listener(move |app, _, window, cx| {
                                cx.stop_propagation();
                                app.run_sidebar_context_action(index, window, cx);
                            }))
                    })
                    .child(div().flex_1().min_w(px(0.)).truncate().child(label)),
            );
        }
        Some(
            div()
                .id("sidebar-context-dismiss")
                .debug_selector(|| "sidebar-context-dismiss".into())
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .size_full()
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|app, _, window, cx| {
                        cx.stop_propagation();
                        app.close_sidebar_context_menu(window, cx);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|app, _, window, cx| {
                        cx.stop_propagation();
                        app.close_sidebar_context_menu(window, cx);
                    }),
                )
                .child(panel)
                .into_any_element(),
        )
    }
}
