use super::super::view::dialog_button;
use super::*;
use crate::app::design::tokens;
use crate::app::widgets::ButtonKind;
use crate::app::window_toolbar_button;

impl HeronApp {
    pub(in crate::app) fn render_checkpoint_action(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.checkpoint_target()?;
        Some(window_toolbar_button(
            "保存研究断点",
            "desk-checkpoint-edit",
            Self::edit_checkpoint,
            cx,
        ))
    }

    pub(in crate::app) fn render_checkpoint_resume(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (label, selector) = self.checkpoint_entry()?;
        let generation = self.pdf_generation;
        Some(window_toolbar_button(
            label,
            selector,
            move |app, window, cx| {
                if app.pdf_generation == generation {
                    app.resume_checkpoint(window, cx);
                }
            },
            cx,
        ))
    }

    pub(in crate::app::snapshots::research_copy) fn on_checkpoint_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.snapshot_ui.active_field.is_none() {
            cx.stop_propagation();
            return;
        }
        if self.snapshot_ui.marked_range.is_some() {
            return;
        }
        let modifiers = event.keystroke.modifiers;
        match event.keystroke.key.as_str() {
            "escape" => self.cancel_checkpoint(false, window, cx),
            "tab" | "enter" => {
                let field = if self.snapshot_ui.active_field == Some(SnapshotField::Reason) {
                    SnapshotField::Next
                } else {
                    SnapshotField::Reason
                };
                self.focus_snapshot_field(field, window, cx);
            }
            "s" if modifiers.control || modifiers.platform => self.save_checkpoint(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(in crate::app::snapshots::research_copy) fn render_checkpoint_form(
        &self,
        error: Option<&str>,
        saving: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let dialog = self.snapshot_ui.research.dialog.as_ref().unwrap();
        let target = self
            .checkpoint_target()
            .map(|(link, page)| {
                let (start, _) = self.snapshot_ui.checkpoint_lines(link);
                format!("论文第 {page} 页   ·   {}  L{start}", link.code.path)
            })
            .unwrap_or_default();
        let draft = !self.snapshot_ui.reason.is_empty() || !self.snapshot_ui.next.is_empty();
        let panel = div()
            .id("desk-checkpoint-form")
            .debug_selector(|| "desk-checkpoint-form".to_string())
            .flex()
            .flex_col()
            .w(px(560.))
            .max_h(relative(0.94))
            .max_w(relative(0.94))
            .h(px(364.))
            .p_4()
            .gap_3()
            .rounded(px(tokens::CARD_RADIUS))
            .border_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .bg(rgb(tokens::PANEL))
            .text_color(rgb(tokens::TEXT))
            .text_size(px(tokens::BODY))
            .line_height(px(20.))
            .child(
                div()
                    .text_size(px(tokens::TITLE))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .h(px(tokens::BAR))
                    .flex_none()
                    .flex()
                    .items_center()
                    .border_b_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .child("保存研究断点"),
            )
            .child(
                div()
                    .text_color(rgb(tokens::MUTED))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .truncate()
                    .text_size(px(tokens::CAPTION))
                    .child(target),
            )
            .when(saving, |panel| panel.child("正在保存…"))
            .when(!saving, |panel| {
                panel
                    .child(
                        div().flex_none().flex().flex_col().gap_3().children(
                            [
                                (SnapshotField::Reason, "修改理由", "desk-checkpoint-reason"),
                                (SnapshotField::Next, "下一步", "desk-checkpoint-next"),
                            ]
                            .map(|(field, label, selector)| {
                                div()
                                    .flex_none()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(label)
                                    .child(self.render_snapshot_field(field, selector, cx))
                            }),
                        ),
                    )
                    .child(
                        div()
                            .id("desk-checkpoint-help")
                            .text_size(px(tokens::CAPTION))
                            .flex_1()
                            .min_h(px(0.))
                            .overflow_scroll()
                            .text_color(rgb(if error.is_some() {
                                tokens::DANGER
                            } else {
                                tokens::MUTED
                            }))
                            .child(
                                error
                                    .unwrap_or(
                                        "Tab 切换输入框，Ctrl+S 保存。放弃草稿会清除本次输入。",
                                    )
                                    .to_owned(),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap_2()
                            .child(dialog_button(
                                if draft { "放弃草稿" } else { "取消" },
                                "desk-checkpoint-cancel",
                                if draft {
                                    ButtonKind::Danger
                                } else {
                                    ButtonKind::Secondary
                                },
                                &dialog.cancel,
                                |app, window, cx| app.cancel_checkpoint(true, window, cx),
                                cx,
                            ))
                            .child(dialog_button(
                                "保存断点",
                                "desk-checkpoint-save",
                                ButtonKind::Primary,
                                &dialog.confirm,
                                Self::save_checkpoint,
                                cx,
                            )),
                    )
            });
        div()
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba((tokens::TEXT << 8) | 64))
            .child(panel)
            .into_any_element()
    }

    pub(super) fn checkpoint_location_label(&self) -> String {
        let state = &self.snapshot_ui.research.checkpoint;
        let Some(saved) = &state.current else {
            return String::new();
        };
        match state.location {
            Some(CheckpointLocation::Located { start, .. }) if start != saved.start => {
                format!("已移至 L{start}")
            }
            Some(CheckpointLocation::Ambiguous) => "多处相同代码，无法定位".into(),
            Some(CheckpointLocation::Changed) => "源码已变化，无法定位".into(),
            Some(CheckpointLocation::Unavailable) => "源码不可用".into(),
            Some(CheckpointLocation::Stale) => "论文或关联已失效".into(),
            _ => format!("研究位置 · L{}", saved.start),
        }
    }

    pub(in crate::app) fn render_checkpoint_summary(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let state = &self.snapshot_ui.research.checkpoint;
        let saved = state.current.as_ref()?;
        let document = self.document.as_ref()?;
        if !state.expanded
            || (self.reading_pair.is_none() && !self.snapshot_ui.checkpoint_blocks(&saved.link_id))
            || self.center_view != CenterView::Document
            || document.path != saved.paper
            || document.pdf.as_ref()?.current_page + 1 != saved.page as usize
        {
            return None;
        }
        let warning = self.snapshot_ui.checkpoint_blocks(&saved.link_id);
        Some(
            div()
                .debug_selector(|| "desk-checkpoint-summary".to_string())
                .flex_none()
                .h(px(tokens::ROW * 2. + 12.))
                .flex()
                .items_center()
                .gap_4()
                .px_4()
                .py_2()
                .border_t_1()
                .border_color(rgba(tokens::BORDER_RGBA))
                .bg(rgb(tokens::PANEL))
                .text_size(px(tokens::CAPTION))
                .line_height(px(17.))
                .child(
                    div()
                        .text_color(rgb(if warning {
                            tokens::WARN
                        } else {
                            tokens::ACCENT
                        }))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(self.checkpoint_location_label()),
                )
                .children(
                    [
                        ("desk-checkpoint-why", "修改理由", &saved.reason),
                        ("desk-checkpoint-todo", "下一步", &saved.next),
                    ]
                    .map(|(selector, label, text)| {
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .h_full()
                            .flex()
                            .flex_col()
                            .child(div().text_color(rgb(tokens::MUTED)).child(label))
                            .child(
                                div()
                                    .id(selector)
                                    .min_h(px(0.))
                                    .flex_1()
                                    .overflow_scroll()
                                    .text_color(rgb(tokens::TEXT))
                                    .text_size(px(tokens::BODY))
                                    .child(text.clone()),
                            )
                    }),
                )
                .child(window_toolbar_button(
                    "收起",
                    "desk-checkpoint-collapse",
                    |app, _, cx| {
                        app.snapshot_ui.research.checkpoint.expanded = false;
                        cx.notify();
                    },
                    cx,
                ))
                .into_any_element(),
        )
    }
}
