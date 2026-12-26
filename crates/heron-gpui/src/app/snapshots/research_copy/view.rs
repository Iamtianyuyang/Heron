use super::*;
use crate::app::design::tokens;
use crate::app::widgets::ButtonKind;
use crate::app::window_toolbar_button;

pub(super) use crate::app::widgets::dialog_button;

fn destination_label(path: &std::path::Path) -> String {
    let label = path.to_string_lossy();
    #[cfg(windows)]
    if let Some(extended) = label.strip_prefix(r"\\?\") {
        return match extended.strip_prefix(r"UNC\") {
            Some(network) => format!(r"\\{network}"),
            None => extended.to_string(),
        };
    }
    label.into_owned()
}

impl HeronApp {
    pub(in crate::app) fn research_project_title(&self) -> &'static str {
        let research = &self.snapshot_ui.research;
        if research.baseline.is_some() {
            "Heron · 研究副本"
        } else if research.identity_error.is_some() {
            "Heron · 身份待核对"
        } else {
            "Heron"
        }
    }

    pub(in crate::app) fn render_research_copy_action(&self, cx: &mut Context<Self>) -> AnyElement {
        let research = &self.snapshot_ui.research;
        let (title, selector) = if research.baseline.is_some() {
            ("查看差异", "desk-copy-diff")
        } else if research.identity_error.is_some() {
            ("检查副本", "desk-copy-error")
        } else {
            ("创建研究副本", "desk-copy-create")
        };
        window_toolbar_button(title, selector, Self::open_research_copy, cx)
    }

    pub(in crate::app) fn on_research_copy_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editing_checkpoint() {
            self.on_checkpoint_key(event, window, cx);
            return;
        }
        let Some(dialog) = &self.snapshot_ui.research.dialog else {
            return;
        };
        cx.stop_propagation();
        if event.is_held || matches!(dialog.stage, Stage::Creating) {
            return;
        }
        let can_confirm = matches!(dialog.stage, Stage::Preview(_));
        let confirming = can_confirm && dialog.confirm.is_focused(window);
        match event.keystroke.key.as_str() {
            "tab" if can_confirm && !confirming => window.focus(&dialog.confirm, cx),
            "tab" => window.focus(&dialog.cancel, cx),
            "enter" | "space" if confirming => self.confirm_research_copy(window, cx),
            "escape" | "enter" | "space" => self.dismiss_research_copy(window, cx),
            _ => {}
        }
    }

    pub(in crate::app) fn render_research_copy_dialog(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let dialog = self.snapshot_ui.research.dialog.as_ref()?;
        let (title, body) = match &dialog.stage {
            Stage::Editing { error, saving } => {
                return Some(self.render_checkpoint_form(error.as_deref(), *saving, cx))
            }
            Stage::Loading | Stage::CheckingCheckpoint(_) => {
                ("正在核对文件…", div().into_any_element())
            }
            Stage::Creating => (
                "正在创建研究副本…",
                div()
                    .child("核对完文件和关联后将自动打开副本，请稍候。")
                    .into_any_element(),
            ),
            Stage::Preview(plan) => (
                "创建研究副本",
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(format!(
                        "复制已保存的项目文件（{} 个，{}）、关联、批注和阅读位置。",
                        plan.file_count(),
                        format_snapshot_size(plan.bytes())
                    ))
                    .child(
                        div()
                            .text_color(rgb(tokens::TEXT))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("修改只保存在副本中，原项目保持不变。"),
                    )
                    .child("打开副本后，可随时与创建时的源码对比。")
                    .child(
                        div()
                            .debug_selector(|| "desk-copy-destination".to_string())
                            .font_family(code_font())
                            .text_size(px(tokens::CODE))
                            .line_height(px(tokens::CODE_LINE))
                            .bg(rgb(tokens::SIDEBAR))
                            .p_2()
                            .text_color(rgb(tokens::TEXT))
                            .flex()
                            .flex_wrap()
                            .child("保存到：")
                            .children(
                                destination_label(plan.destination())
                                    .split_inclusive(std::path::MAIN_SEPARATOR)
                                    .map(|part| {
                                        div().flex_none().whitespace_nowrap().child(part.to_owned())
                                    }),
                            ),
                    )
                    .into_any_element(),
            ),
            Stage::Difference {
                path,
                rows,
                truncated,
                identical,
            } => {
                let body = if rows.is_empty() {
                    div()
                        .child(if *identical {
                            format!("{path} · 与创建时的代码一致。")
                        } else if *truncated {
                            format!("{path} · 文件不同，部分变化超出预览范围。")
                        } else {
                            format!("{path} · 仅换行格式不同。")
                        })
                        .into_any_element()
                } else {
                    Self::render_diff_panel(path, rows, *truncated, true)
                };
                ("研究副本 · 已保存的差异（只读）", body)
            }
            Stage::Failed(error) => (
                "无法完成研究副本操作",
                div()
                    .text_color(rgb(tokens::DANGER))
                    .child(error.clone())
                    .into_any_element(),
            ),
        };
        let preview = matches!(dialog.stage, Stage::Preview(_));
        let diff = matches!(dialog.stage, Stage::Difference { .. });
        let panel = div()
            .id("desk-copy-dialog")
            .debug_selector(|| "desk-copy-dialog".to_string())
            .flex()
            .flex_col()
            .w(px(600.))
            .max_h(relative(0.92))
            .max_w(relative(0.94))
            .when(!diff, |panel| panel.h(px(300.)))
            .when(diff, |panel| panel.w(relative(0.92)))
            .gap_3()
            .rounded(px(tokens::CARD_RADIUS))
            .border_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .bg(rgb(tokens::PANEL))
            .p_4()
            .text_color(rgb(tokens::MUTED))
            .text_size(px(tokens::BODY))
            .line_height(px(tokens::CODE_LINE))
            .child(
                div()
                    .flex_none()
                    .text_size(px(tokens::TITLE))
                    .text_color(rgb(tokens::TEXT))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .h(px(tokens::BAR))
                    .flex()
                    .items_center()
                    .border_b_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .child(title),
            )
            .child(
                div()
                    .id("desk-copy-body")
                    .min_h(px(0.))
                    .overflow_scroll()
                    .when(!diff, |body| body.flex_1())
                    .child(body),
            )
            .when(!matches!(dialog.stage, Stage::Creating), |panel| {
                panel.child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap_2()
                        .child(dialog_button(
                            if diff {
                                "返回对照"
                            } else if preview {
                                "取消"
                            } else {
                                "关闭"
                            },
                            "desk-copy-cancel",
                            ButtonKind::Secondary,
                            &dialog.cancel,
                            Self::dismiss_research_copy,
                            cx,
                        ))
                        .when(preview, |actions| {
                            actions.child(dialog_button(
                                "创建并打开",
                                "desk-copy-confirm",
                                ButtonKind::Primary,
                                &dialog.confirm,
                                Self::confirm_research_copy,
                                cx,
                            ))
                        }),
                )
            });
        Some(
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
                .into_any_element(),
        )
    }
}
