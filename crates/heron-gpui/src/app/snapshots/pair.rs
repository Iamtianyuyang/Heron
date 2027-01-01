//! `impl HeronApp` 的pair部分：从 `snapshots.rs` 原样切出。

use super::super::{code_font, HeronApp};
use super::*;
impl HeronApp {
    pub(crate) fn render_snapshot_pair(&self, pair: &SnapshotPair) -> AnyElement {
        Self::render_diff_panel(
            &pair.path,
            &self.snapshot_ui.pair_rows,
            self.snapshot_ui.pair_truncated,
            false,
        )
    }

    pub(crate) fn render_diff_panel(
        path: &str,
        rows: &[SnapshotDiffRow],
        truncated: bool,
        research: bool,
    ) -> AnyElement {
        let has_rows = !rows.is_empty();
        let mut list = div()
            .id(format!("snapshot-diff-scroll-{path}"))
            .debug_selector(|| "snapshot-diff-scroll".to_string())
            .w_full()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .font_family(code_font())
            .text_size(px(tokens::CODE))
            .line_height(px(tokens::CODE_LINE))
            .font_features(tokens::tnum(&gpui::FontFeatures::default()));
        for (index, row) in rows.iter().enumerate() {
            let cell = |line: &Option<(usize, String)>, addition: bool| {
                let changed = row.changed && line.is_some();
                let text = line
                    .as_ref()
                    .map(|(number, text)| {
                        let sign = if !changed {
                            " "
                        } else if addition {
                            "+"
                        } else {
                            "-"
                        };
                        format!("{number:>4} {sign} {text}")
                    })
                    .unwrap_or_default();
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .px_2()
                    .py(px(2.))
                    .truncate()
                    .when(changed, |cell| {
                        cell.bg(rgba(if addition {
                            tokens::DIFF_ADD_RGBA
                        } else {
                            tokens::DIFF_DEL_RGBA
                        }))
                    })
                    .text_color(rgb(tokens::TEXT))
                    .child(text)
            };
            list = list.child(
                div()
                    .id(("snapshot-diff-row", index))
                    .w_full()
                    .flex()
                    .flex_row()
                    .h(px(tokens::ROW_COMPACT))
                    .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                    .child(
                        cell(&row.current, research)
                            .border_r_1()
                            .border_color(rgba(tokens::BORDER_RGBA)),
                    )
                    .child(cell(&row.snapshot, !research)),
            );
        }
        if !has_rows {
            list = list.child(
                div()
                    .p_3()
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(tokens::MUTED))
                    .child("两个版本都是空文件"),
            );
        }
        div()
            .debug_selector(|| "snapshot-diff-panel".to_string())
            .w_full()
            .h(px(if research {
                (rows.len() as f32 * 24. + 48.).clamp(90., 330.)
            } else {
                300.
            }))
            .flex()
            .flex_col()
            .flex_none()
            .border_b_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .bg(rgb(tokens::PANEL))
            .overflow_hidden()
            .child(
                div()
                    .flex_none()
                    .h(px(tokens::ROW))
                    .w_full()
                    .flex()
                    .flex_row()
                    .border_b_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .bg(rgb(tokens::SIDEBAR))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .h_full()
                            .flex()
                            .items_center()
                            .border_r_1()
                            .border_color(rgba(tokens::BORDER_RGBA))
                            .child(
                                div()
                                    .debug_selector(|| "snapshot-diff-current".to_string())
                                    .flex_1()
                                    .min_w(px(0.))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .truncate()
                                    .px_2()
                                    .text_size(px(tokens::CAPTION))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(tokens::TEXT))
                                    .child(if research {
                                        format!("+ 副本当前 · {path}")
                                    } else {
                                        format!("- 当前磁盘 · {path}")
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .h_full()
                            .flex()
                            .items_center()
                            .child(
                                div()
                                    .debug_selector(|| "snapshot-diff-snapshot".to_string())
                                    .flex_1()
                                    .min_w(px(0.))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .truncate()
                                    .px_2()
                                    .text_size(px(tokens::CAPTION))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(tokens::TEXT))
                                    .child(if research {
                                        "− 创建时"
                                    } else {
                                        "+ 项目快照"
                                    }),
                            ),
                    ),
            )
            .when(truncated, |this| {
                this.child(
                    div()
                        .flex_none()
                        .px_2()
                        .py_1()
                        .bg(rgba(tokens::WARN_SOFT))
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::WARN))
                        .child(if research {
                            format!("从首处差异起仅比较 {DIFF_LINE_LIMIT} 行，后续内容未比较。")
                        } else {
                            format!("差异较大，仅显示前 {DIFF_LINE_LIMIT} 行")
                        }),
                )
            })
            .child(list)
            .into_any_element()
    }

    pub(crate) fn render_snapshot_fork(
        &self,
        mut body: gpui::Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let ui = &self.snapshot_ui;
        let busy = ui.busy();
        let local_active = ui.fork_local;
        let mut form = div()
            .debug_selector(|| "snapshot-fork-panel".to_string())
            .w_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .child("项目文件会写入新目录，标注和关联保存在本机。副本与原项目各自独立。"),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child("新项目目录名")
                    .child(self.render_snapshot_input(cx)),
            )
            .child(
                div()
                    .id("snapshot-fork-local")
                    .debug_selector(|| "snapshot-fork-local".to_string())
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.toggle_snapshot_local(window, cx);
                    }))
                    .child(
                        div()
                            .w(px(15.))
                            .h(px(15.))
                            .rounded_sm()
                            .border_1()
                            .border_color(rgb(if local_active {
                                tokens::ACCENT
                            } else {
                                tokens::DISABLED
                            }))
                            .bg(rgb(if local_active {
                                tokens::ACCENT
                            } else {
                                tokens::PANEL
                            }))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(tokens::CAPTION))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(tokens::PANEL))
                            .child(if local_active { "✓" } else { "" }),
                    )
                    .child(
                        div()
                            .text_size(px(tokens::BODY))
                            .text_color(rgb(tokens::TEXT))
                            .child("放在本机研究副本目录"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap_2()
                    .child(snapshot_button(
                        "取消",
                        "snapshot-fork-cancel",
                        false,
                        !busy,
                        |app, window, cx| {
                            if app.snapshot_ui.busy() {
                                return;
                            }
                            app.snapshot_ui.clear_input_focus();
                            app.snapshot_ui.mode = None;
                            window.focus(&app.root_focus, cx);
                            cx.notify();
                        },
                        cx,
                    ))
                    .child(snapshot_button(
                        if ui.forking {
                            "创建中…"
                        } else if local_active {
                            "创建研究副本"
                        } else {
                            "选择位置并创建副本"
                        },
                        "snapshot-fork-create",
                        ui.fork_target.is_none(),
                        !busy && !ui.fork_name.trim().is_empty(),
                        Self::create_snapshot_fork,
                        cx,
                    )),
            );
        if let Some(target) = &ui.fork_target {
            form = form.child(
                div()
                    .debug_selector(|| "snapshot-fork-result".to_string())
                    .w_full()
                    .p_3()
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .bg(rgba(tokens::DIFF_ADD_RGBA))
                    .border_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .debug_selector(|| "snapshot-fork-target".to_string())
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .truncate()
                            .text_size(px(tokens::BODY))
                            .text_color(rgb(tokens::TEXT))
                            .child(target.display().to_string()),
                    )
                    .child(snapshot_button(
                        "打开研究副本",
                        "snapshot-open-fork",
                        true,
                        !busy,
                        Self::open_snapshot_fork,
                        cx,
                    )),
            );
        }
        body = body.child(form);
        body
    }

    pub(crate) fn render_snapshot_input(&self, cx: &mut Context<Self>) -> AnyElement {
        self.render_snapshot_field(SnapshotField::ForkName, "snapshot-fork-name", cx)
    }

    pub(crate) fn render_snapshot_field(
        &self,
        field: SnapshotField,
        selector: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.snapshot_ui.active_field == Some(field);
        let value = self.snapshot_value(field).to_owned();
        let listener = cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
            cx.stop_propagation();
            this.on_snapshot_input_mouse_down(field, event, window, cx);
        });
        let mut input = div()
            .id(selector)
            .debug_selector(move || selector.to_string())
            .h(px(28.))
            .w_full()
            .overflow_hidden()
            .px_2()
            .flex()
            .items_center()
            .rounded(px(tokens::CONTROL_RADIUS))
            .border_1()
            .border_color(if active {
                rgb(tokens::ACCENT)
            } else {
                rgba(tokens::BORDER_RGBA)
            })
            .bg(rgb(tokens::PANEL))
            .text_size(px(tokens::BODY))
            .text_color(rgb(tokens::TEXT))
            .cursor(CursorStyle::IBeam)
            .aria_label(field.placeholder())
            .when(field == SnapshotField::ForkName, |input| {
                input.track_focus(&self.snapshot_focus).tab_stop(true)
            })
            .on_mouse_down(MouseButton::Left, listener);
        if active {
            input = input
                .when(field != SnapshotField::ForkName, |input| {
                    input.track_focus(&self.snapshot_focus)
                })
                .on_key_down(cx.listener(Self::on_snapshot_field_key_down))
                .child(SnapshotInputElement { app: cx.entity() });
        } else if value.is_empty() {
            input = input.child(
                div()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::DISABLED))
                    .child(field.placeholder()),
            );
        } else {
            input = input.child(
                div()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .truncate()
                    .child(value),
            );
        }
        input.into_any_element()
    }
}
