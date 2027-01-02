use super::actions::{Action, Event};
use super::selection::Details;
use super::*;
use crate::app::design::tokens::{self, GRID};

mod commands;
mod content;
mod list;
mod sections;
use content::{filename, page_label, paper_title, Target};
pub(super) use list::Links;

fn keyboard<Button: gpui::StatefulInteractiveElement>(element: Button) -> Button {
    element.focusable().tab_stop(true).focus_visible(|style| {
        style.shadow(vec![gpui::BoxShadow::new(
            px(0.),
            px(0.),
            rgb(tokens::ACCENT).into(),
        )
        .spread_radius(px(2.))
        .inset()])
    })
}

fn row() -> gpui::Div {
    div()
        .w_full()
        .min_w(px(0.))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(2. * GRID))
}

fn caption(value: impl Into<SharedString>) -> gpui::Div {
    div()
        .min_w(px(0.))
        .truncate()
        .text_size(px(tokens::CAPTION))
        .text_color(rgb(tokens::MUTED))
        .child(value.into())
}

fn label(value: impl Into<SharedString>) -> gpui::Div {
    div()
        .min_w(px(0.))
        .truncate()
        .text_size(px(tokens::BODY))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(value.into())
}

fn section() -> gpui::Div {
    div()
        .flex_none()
        .w_full()
        .min_w(px(0.))
        .flex()
        .flex_col()
        .gap(px(GRID))
        .py(px(GRID))
}

fn skeleton() -> gpui::Div {
    section()
        .debug_selector(|| "pair-inspector-loading".into())
        .child(caption("正在读取原文…"))
        .children([0.92, 0.78, 0.55].map(crate::app::design::controls::loading_line))
}

struct Controls<'item> {
    app: &'item HeronApp,
    details: Option<&'item Details<'item>>,
    event: Option<Arc<Event>>,
    guard: Option<&'static str>,
}

impl Controls<'_> {
    fn actionable(
        &self,
        action: Action,
        name: String,
        content: gpui::Div,
        cx: &mut Context<HeronApp>,
    ) -> AnyElement {
        let selector = match action {
            Action::Paper => "pair-inspector-paper",
            Action::Source => "pair-inspector-source",
            Action::Note => "pair-inspector-edit",
            Action::Replace => "pair-inspector-replace",
            Action::Disconnect => "pair-inspector-disconnect",
            Action::Retry => "pair-inspector-retry",
            Action::Copy => "pair-inspector-copy",
        };
        let enabled = (self.guard.is_none() || action == Action::Copy)
            && self.app.inspector_allowed(action, self.details);
        let key = match self.event.as_ref().filter(|_| enabled) {
            Some(event) if action.is_command() => format!("{selector}-{:p}", Arc::as_ptr(event)),
            Some(_) => selector.to_owned(),
            None => format!("{selector}-disabled"),
        };
        let (content, position) = commands::track(content, action.is_command() && enabled);
        let element = content
            .rounded(px(tokens::CONTROL_RADIUS))
            .id(key)
            .accessibility_id(selector)
            .role(gpui::Role::Button);
        let Some(event) = self.event.clone().filter(|_| enabled) else {
            let reason = self.guard.unwrap_or("当前不可用");
            let message = format!("{name}，{reason}");
            return element
                .when(action.is_command(), |button| button.child(name))
                .aria_label(message.clone())
                .tooltip(move |_, cx| cx.new(|_| sidebar::NavigationTip(message.clone())).into())
                .text_color(rgb(tokens::DISABLED))
                .into_any_element();
        };
        let press = position.clone();
        let target = move |bounds, window: &Window| (selector, bounds, window.viewport_size());
        let primary = action == Action::Note;
        let title = name.clone();
        let element = element
            .debug_selector(move || selector.to_owned())
            .aria_label(name.clone())
            .tooltip(move |_, cx| cx.new(|_| sidebar::NavigationTip(name.clone())).into())
            .cursor_pointer()
            .when(primary, |button| {
                button
                    .bg(rgb(tokens::ACCENT_SOFT))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
            })
            .hover(move |style| {
                if primary {
                    style.bg(rgb(tokens::ACCENT)).text_color(rgb(tokens::PANEL))
                } else if action.is_command() {
                    style.bg(rgb(tokens::BG))
                } else {
                    style.bg(rgb(tokens::ACCENT_SOFT))
                }
            })
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |app, _, window, _| {
                    window.prevent_default();
                    if let (Some(pair), Some(label)) = (&app.reading_pair, &press) {
                        pair.navigator
                            .inspector
                            .pressed
                            .set(label.get().map(|bounds| target(bounds, window)));
                    }
                }),
            );
        let activate = cx.listener(move |app, click: &gpui::ClickEvent, window, cx| {
            if let (Some(label), gpui::ClickEvent::Mouse(_)) = (&position, click) {
                let down = app
                    .reading_pair
                    .as_ref()
                    .and_then(|pair| pair.navigator.inspector.pressed.take());
                let current = label.get().map(|bounds| target(bounds, window));
                if down.is_none() || down != current {
                    return;
                }
            }
            app.run_inspector_action(&event, action, window, cx);
        });
        if action.is_command() {
            controls::text_button(element, title, activate)
                .when(primary, |button| button.on_accent())
                .into_any_element()
        } else {
            controls::press_button(element, activate).into_any_element()
        }
    }

    fn control(
        &self,
        action: Action,
        title: &'static str,
        cx: &mut Context<HeronApp>,
    ) -> AnyElement {
        let content = div()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .h(px(7. * GRID))
            .px(px(2. * GRID))
            .text_size(px(tokens::CAPTION))
            .text_color(rgb(match action {
                Action::Disconnect => tokens::DANGER,
                Action::Replace => tokens::TEXT,
                _ => tokens::ACCENT,
            }))
            .when(!action.is_command(), |button| button.child(title));
        self.actionable(action, title.into(), content, cx)
    }
}

impl HeronApp {
    pub(in crate::app::reading_pair) fn render_pair_inspector(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let details = self.inspector_details();
        let controls = Controls {
            app: self,
            details: details.as_ref(),
            event: self.rendered_inspector_event(),
            guard: self.inspector_guard(cx),
        };
        let commands = controls.pinned_commands(window, cx);
        let failure = self.inspector_failure();
        let loading = self.inspector_loading();
        let mut body = div()
            .id("pair-inspector-body")
            .debug_selector(|| "pair-inspector-body".into())
            .flex_1()
            .when(commands.is_some(), |body| body.flex_initial())
            .min_h(px(0.))
            .w_full()
            .overflow_y_scroll()
            .px(px(tokens::PAGE_PAD))
            .bg(rgb(tokens::PANEL))
            .py(px(3. * GRID))
            .flex()
            .flex_col()
            .gap(px(tokens::SECTION_GAP));
        if let Some(reason) = controls.guard {
            body = body.child(caption(reason).flex_none().text_color(rgb(tokens::WARN)));
        }
        if let Some(error) = failure {
            body = body.child(
                section()
                    .child(label("原文加载失败").text_color(rgb(tokens::DANGER)))
                    .child(caption(truncate_text(error, 96)))
                    .child(controls.control(Action::Retry, "重新核对", cx)),
            );
        } else if loading {
            body = body.child(skeleton());
        }
        if let Some(details) = &details {
            body = body.child(controls.summary(details, cx));
            if failure.is_none() && !loading {
                body = body.children(controls.status(details, cx));
                if commands.is_none() {
                    body = body.children(controls.commands(details, cx));
                }
            }
            if details.region.is_some() {
                body = body.children(controls.note(details, cx));
            } else if details.count == 0 {
                body = body.child(self.association_steps());
            }
        } else if !loading && failure.is_none() {
            let selected = self.selected_code_id().is_some()
                || self.selected_region.is_some()
                || self.selected_link.is_some();
            body = body.child(if selected {
                section()
                    .child(label("选区已变化"))
                    .child(caption("请重新选择当前文件中的框或连线"))
                    .child(controls.control(Action::Retry, "重新核对", cx))
            } else {
                section()
                    .child(label("未选择内容"))
                    .child(self.association_steps())
            });
        }
        let identity = controls
            .event
            .as_ref()
            .map_or(0, |event| Arc::as_ptr(event) as usize);
        div()
            .id(("pair-inspector-context", identity))
            .on_key_down(commands::traverse)
            .size_full()
            .min_w(px(0.))
            .overflow_hidden()
            .flex()
            .flex_col()
            .font_features(tokens::tnum(&gpui::FontFeatures::default()))
            .text_color(rgb(tokens::TEXT))
            .child(
                row()
                    .h(px(tokens::BAR))
                    .px(px(4. * GRID))
                    .bg(rgb(tokens::PANEL))
                    .border_b_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .child(label("对照详情").flex_1())
                    .child(
                        keyboard(button(
                            "收起",
                            "pair-inspector-close",
                            Self::toggle_pair_inspector,
                            cx,
                        ))
                        .aria_label("收起对照详情"),
                    ),
            )
            .child(body)
            .when_some(commands, |panel, commands| {
                panel.child(commands).child(div().flex_1())
            })
            .children(controls.list(cx))
            .into_any_element()
    }

    /// 常驻的五步关联清单：只显示进度，不随选区切换而消失。
    fn association_steps(&self) -> gpui::Div {
        let frames = self.page_frames().next().is_some();
        let code_block = self.reading_pair.as_ref().is_some_and(|pair| {
            self.session.as_ref().is_some_and(|session| {
                session
                    .registry()
                    .file
                    .code_blocks
                    .iter()
                    .any(|block| block.code.path == pair.path)
            })
        });
        let code_selected = self.selected_code_id().is_some();
        let linked = self.page_links().next().is_some();
        let steps = [
            (frames, "1", "框选论文原文"),
            (frames, "2", "点「保留为块」"),
            (code_selected || code_block, "3", "选中源码"),
            (code_block, "4", "点「建代码块」"),
            (linked, "5", "拖动圆点完成关联"),
        ];
        div()
            .debug_selector(|| "pair-steps".into())
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(GRID))
            .child(caption("关联论文原文与代码"))
            .children(steps.into_iter().map(|(done, number, text)| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(2. * GRID))
                    .child(
                        div()
                            .flex_none()
                            .size(px(18.))
                            .rounded(px(9.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(rgb(if done {
                                tokens::ACCENT_SOFT
                            } else {
                                tokens::BG
                            }))
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(if done { tokens::OK } else { tokens::MUTED }))
                            .child(if done {
                                "✓".to_string()
                            } else {
                                number.to_string()
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(if done { tokens::MUTED } else { tokens::TEXT }))
                            .child(text),
                    )
                    .into_any_element()
            }))
    }
}
