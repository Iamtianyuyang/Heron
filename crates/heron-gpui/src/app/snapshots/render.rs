//! `impl HeronApp` 的render部分：从 `snapshots.rs` 原样切出。

use super::super::{code_font, design, shell, HeronApp};
use super::*;
impl HeronApp {
    pub(crate) fn on_snapshot_input_mouse_down(
        &mut self,
        field: SnapshotField,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was_active =
            self.snapshot_ui.active_field == Some(field) && self.snapshot_focus.is_focused(window);
        if !was_active {
            self.focus_snapshot_field(field, window, cx);
            return;
        }
        let Some(index) = self.snapshot_character_index_for_point(event.position) else {
            return;
        };
        let text = self.snapshot_field_text().to_owned();
        self.snapshot_ui.cursor = clamp_boundary(&text, offset_from_utf16(&text, index));
        self.snapshot_ui.anchor = None;
        self.snapshot_ui.marked_range = None;
        window.notify_text_selection_changed(&self.snapshot_focus);
        cx.notify();
    }

    pub(crate) fn render_snapshots(&self, cx: &mut Context<Self>) -> Workspace {
        let ui = &self.snapshot_ui;
        let busy = ui.busy();
        let has_base = ui.base.is_some();
        let capture_label = if ui.capturing {
            "保存中…"
        } else if has_base {
            "保存快照"
        } else {
            "保存当前快照"
        };
        let inspect_label = if ui.inspecting {
            "核对中…"
        } else {
            "核对变化"
        };
        let count = ui.history.len();
        let focused = ui.timeline.position(
            ui.history
                .iter()
                .position(|(_, s)| ui.base.as_ref().is_some_and(|b| b.id == s.id)),
            count,
        );
        let mut timeline = div()
            .id("snapshot-timeline")
            .track_scroll(&ui.timeline.scroll)
            .on_key_down(cx.listener(move |app, event, _, cx| {
                app.snapshot_ui
                    .timeline
                    .navigate(event, focused, count, 0, cx);
            }))
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll();
        for (index, (saved, snapshot)) in ui.history.iter().enumerate() {
            let selected = ui.base.as_ref().is_some_and(|base| base.id == snapshot.id);
            let id = snapshot.id.clone();
            let generation = self.snapshot_generation;
            let seconds = saved
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            let time = format!(
                "{:02}:{:02}:{:02}",
                seconds / 3600 % 24,
                seconds / 60 % 60,
                seconds % 60
            );
            timeline = timeline.child(
                rail_item(selected)
                    .id(("snapshot-time", index))
                    .role(gpui::Role::Button)
                    .aria_selected(selected)
                    .aria_label(format!("{time} UTC · {}", snapshot.id))
                    .when(!busy && count > 1 && index == focused, |row| {
                        shell::rail_stop(row, &self.workspace_list_focus)
                    })
                    .debug_selector(move || format!("snapshot-time-{index}"))
                    .when(!selected && !busy, |row| {
                        row.cursor_pointer()
                            .hover(|s| s.bg(rgba(tokens::HOVER_RGBA)))
                            .on_click(cx.listener(move |app, _, window, cx| {
                                cx.stop_propagation();
                                if generation != app.snapshot_generation || app.snapshot_ui.busy() {
                                    return;
                                }
                                let Some((_, base)) =
                                    app.snapshot_ui.history.iter().find(|(_, s)| s.id == id)
                                else {
                                    return;
                                };
                                let base = base.clone();
                                app.snapshot_ui.select_base(base);
                                app.inspect_project_changes(window, cx);
                            }))
                    })
                    .child(
                        div()
                            .flex_none()
                            .font_family(code_font())
                            .text_size(px(tokens::CAPTION))
                            .child(time),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .child(short_snapshot_id(&snapshot.id).to_owned()),
                    ),
            );
        }
        let rail = rail()
            .child(rail_heading("本次会话"))
            .child(
                div()
                    .h(px(tokens::ROW_COMPACT))
                    .flex_none()
                    .px_2()
                    .flex()
                    .items_center()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .truncate()
                    .child("最近 20 条 · UTC"),
            )
            .child(timeline);
        let header_actions =
            div()
                .flex()
                .items_center()
                .gap_1()
                .flex_none()
                .when(has_base, |actions| {
                    actions
                        .child(snapshot_button(
                            capture_label,
                            "snapshot-capture",
                            ui.mode.is_none(),
                            !busy,
                            Self::capture_project_snapshot,
                            cx,
                        ))
                        .child(snapshot_button(
                            inspect_label,
                            "snapshot-inspect",
                            false,
                            !busy,
                            Self::inspect_project_changes,
                            cx,
                        ))
                        .child(snapshot_button(
                            "另建项目",
                            "snapshot-fork-mode",
                            false,
                            !busy,
                            Self::begin_snapshot_fork,
                            cx,
                        ))
                });
        let header = toolbar()
            .id("snapshot-header")
            .debug_selector(|| "snapshot-header".to_string())
            .overflow_x_scroll()
            .child(motion::appear(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_size(px(tokens::TITLE))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(match ui.mode {
                        Some(SnapshotMode::Restore) => "文件变化",
                        Some(SnapshotMode::Fork) => "另建项目",
                        None => "快照详情",
                    }),
                match ui.mode {
                    Some(SnapshotMode::Restore) => "snapshot-title-restore",
                    Some(SnapshotMode::Fork) => "snapshot-title-fork",
                    None => "snapshot-title-detail",
                },
                cx,
            ))
            .child(header_actions);

        let mut body = div()
            .id("snapshot-body-scroll")
            .debug_selector(|| "snapshot-body".to_string())
            .text_size(px(tokens::BODY))
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_y_scroll()
            .bg(rgb(tokens::PANEL))
            .p_4()
            .flex()
            .flex_col()
            .gap_3();

        if let Some(error) = ui
            .error
            .as_ref()
            .filter(|error| **error != self.status.message)
        {
            body = body.child(
                div()
                    .debug_selector(|| "snapshot-error".to_string())
                    .w_full()
                    .px_3()
                    .py_2()
                    .border_l(px(2.))
                    .border_color(rgb(tokens::DANGER))
                    .bg(rgb(tokens::DANGER_SOFT))
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(tokens::DANGER))
                    .child(error.clone()),
            );
        }

        let Some(base) = &ui.base else {
            body = body.child(
                start_view(
                    "snapshot-empty",
                    design::icons::Icon::History.draw(32., tokens::MUTED),
                    if ui.capturing {
                        "正在保存快照…"
                    } else {
                        "还没有快照"
                    },
                    "快照会在本机保存项目文件、标注和关联。你可以比较源码改动，或从快照另建项目。",
                )
                .child(
                    div()
                        .debug_selector(|| "snapshot-empty-capture".into())
                        .child(snapshot_button(
                            capture_label,
                            "snapshot-capture",
                            true,
                            !busy,
                            Self::capture_project_snapshot,
                            cx,
                        )),
                ),
            );
            let page = Workspace::new(body).selector("snapshot-panel");
            return if ui.history.is_empty() {
                page
            } else {
                page.rail(rail)
            };
        };

        let git_meta = match (&base.branch, &base.revision) {
            (Some(branch), Some(revision)) => format!(
                "{branch} · {revision}{}",
                if base.dirty {
                    " · 有本地修改"
                } else {
                    ""
                }
            ),
            (None, Some(revision)) => revision.to_string(),
            _ => "未记录 Git 提交".to_string(),
        };
        body = body.child(
            div()
                .debug_selector(|| "snapshot-base-card".to_string())
                .w_full()
                .pb_3()
                .border_b_1()
                .border_color(rgba(tokens::BORDER_RGBA))
                .flex_none()
                .bg(rgb(tokens::PANEL))
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(tokens::BODY))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgb(tokens::TEXT))
                                .child(format!("快照 {}", short_snapshot_id(&base.id))),
                        )
                        .child(
                            div()
                                .px_2()
                                .py(px(1.))
                                .text_size(px(tokens::CAPTION))
                                .text_color(rgb(tokens::ACCENT))
                                .child(format!("{} 个文件", base.files.len())),
                        )
                        .child(
                            div()
                                .text_size(px(tokens::CAPTION))
                                .text_color(rgb(tokens::MUTED))
                                .child(format!("内容 {}", format_snapshot_size(base.bytes))),
                        ),
                )
                .when_some(base.records.as_ref(), |panel, records| {
                    panel.child(
                        div()
                            .text_size(px(tokens::BODY))
                            .text_color(rgb(tokens::TEXT))
                            .child(format!(
                                "{} 个区域　{} 处关联　{} 条 PDF 标注　{} 张便签",
                                records.regions,
                                records.links,
                                records.annotations,
                                records.stickies
                            )),
                    )
                })
                .child(
                    div()
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::MUTED))
                        .truncate()
                        .child(git_meta),
                ),
        );

        match ui.mode {
            Some(SnapshotMode::Restore) => {
                if let Some(diff) = &ui.diff {
                    body = self.render_snapshot_restore(body, diff, cx);
                }
            }
            Some(SnapshotMode::Fork) => {
                body = self.render_snapshot_fork(body, cx);
            }
            None => {
                let mut files = div().flex_none().flex().flex_col().child(
                    div()
                        .h(px(tokens::ROW))
                        .flex()
                        .items_center()
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::MUTED))
                        .child("快照内的文件"),
                );
                for path in base.files.keys().take(ui.shown) {
                    files = files.child(
                        div()
                            .h(px(tokens::ROW))
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(design::icons::Icon::Document.draw(16., tokens::MUTED))
                            .child(
                                div()
                                    .min_w(px(0.))
                                    .truncate()
                                    .font_family(code_font())
                                    .text_size(px(tokens::CODE))
                                    .line_height(px(tokens::CODE_LINE))
                                    .child(path.clone()),
                            ),
                    );
                }
                if base.files.len() > ui.shown {
                    files = files.child(snapshot_button(
                        "再显示 50 项",
                        "snapshot-inventory-more",
                        false,
                        !busy,
                        Self::show_more_snapshot_files,
                        cx,
                    ));
                }
                body = body.child(files);
            }
        }

        Workspace::new(body)
            .selector("snapshot-panel")
            .tools(header)
            .rail(rail)
    }

    pub(crate) fn render_snapshot_restore(
        &self,
        mut body: gpui::Stateful<gpui::Div>,
        diff: &SnapshotDiff,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let ui = &self.snapshot_ui;
        let busy = ui.busy();
        let changes = &diff.changes;
        if diff.records_changed {
            body = body.child(
                div()
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(tokens::TEXT))
                    .child(
                        "标注或关联已有变化。恢复源码会保留当前标注，另建项目可查看快照中的版本。",
                    ),
            );
        }
        if changes.is_empty() {
            return body.child(
                div()
                    .debug_selector(|| "snapshot-no-changes".to_string())
                    .w_full()
                    .p_4()
                    .flex_none()
                    .border_b_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .bg(rgb(tokens::PANEL))
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::OK))
                    .child("磁盘上的项目文件与快照一致。"),
            );
        }
        body = body.child(
            div()
                .debug_selector(|| "snapshot-summary".to_string())
                .w_full()
                .text_size(px(tokens::BODY))
                .text_color(rgb(tokens::MUTED))
                .child(format!(
                    "共 {} 项变化。仅勾选两边都有的源码；论文、笔记、卡片、新增和移走的文件保持现状。",
                    changes.len()
                )),
        );
        let mut file_list = div()
            .id("snapshot-files-scroll")
            .debug_selector(|| "snapshot-files".to_string())
            .w_full()
            .flex_none()
            .max_h(px(tokens::ROW * 6.))
            .overflow_y_scroll()
            .border_b_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .bg(rgb(tokens::PANEL));
        let visible = ui.shown.min(changes.len());
        for (index, row) in changes.iter().take(visible).enumerate() {
            let path = row.path.clone();
            let selected = ui.selected.contains(&row.path);
            let has_draft = self.snapshot_has_draft_for(&row.path);
            let enabled = row.eligible && !has_draft && !busy;
            let toggle_path = path.clone();
            let checkbox = div()
                .debug_selector(move || format!("snapshot-file-toggle-{index}"))
                .w(px(15.))
                .h(px(15.))
                .flex_none()
                .rounded_sm()
                .border_1()
                .border_color(if selected {
                    rgb(tokens::ACCENT)
                } else if enabled {
                    rgb(tokens::DISABLED)
                } else {
                    rgba(tokens::BORDER_RGBA)
                })
                .bg(rgb(if selected {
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
                .child(if selected { "✓" } else { "" });
            let label = div()
                .id(("snapshot-file-row", index))
                .debug_selector(move || format!("snapshot-file-{index}"))
                .w_full()
                .min_w(px(0.))
                .px_2()
                .h(px(tokens::ROW))
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .border_b_1()
                .border_color(rgba(tokens::BORDER_RGBA))
                .when(enabled, |this| {
                    this.cursor_pointer()
                        .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.toggle_snapshot_file(window, toggle_path.clone(), cx);
                        }))
                })
                .child(checkbox)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .truncate()
                        .text_size(px(tokens::BODY))
                        .text_color(rgb(if enabled || selected {
                            tokens::TEXT
                        } else {
                            tokens::DISABLED
                        }))
                        .child(row.path.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(if has_draft {
                            tokens::WARN
                        } else {
                            tokens::MUTED
                        }))
                        .child(if has_draft {
                            "有草稿".to_string()
                        } else {
                            snapshot_kind_label(row.kind).to_string()
                        }),
                );
            let mut row_element = label;
            if row.kind == SnapshotChangeKind::Changed && row.preview_available {
                let diff_path = path.clone();
                let loading = ui.loading_pair.as_deref() == Some(path.as_str());
                let enabled = !busy;
                let mut button = div()
                    .id(("snapshot-diff-button", index))
                    .debug_selector(move || format!("snapshot-diff-{index}"))
                    .px_2()
                    .py(px(4.))
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .border_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .bg(rgb(tokens::PANEL))
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(if enabled {
                        tokens::TEXT
                    } else {
                        tokens::DISABLED
                    }))
                    .child(if loading { "读取中…" } else { "看差异" });
                if enabled {
                    button = button
                        .hover(|style| style.opacity(0.88))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.compare_snapshot_file(window, diff_path.clone(), cx);
                        }));
                }
                row_element = row_element.child(button);
            }
            file_list = file_list.child(row_element);
        }
        if visible < changes.len() {
            file_list = file_list.child(div().w_full().p_2().flex().justify_center().child(
                snapshot_button(
                    "再显示 50 项",
                    "snapshot-show-more",
                    false,
                    !busy,
                    Self::show_more_snapshot_files,
                    cx,
                ),
            ));
        }
        body = body.child(file_list);

        if let Some(pair) = &ui.pair {
            body = body.child(self.render_snapshot_pair(pair));
        } else if ui.loading_pair.is_some() {
            body = body.child(
                div()
                    .debug_selector(|| "snapshot-diff-loading".to_string())
                    .w_full()
                    .p_3()
                    .flex_none()
                    .border_b_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .bg(rgb(tokens::PANEL))
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(tokens::MUTED))
                    .child("正在读取差异…"),
            );
        }

        if ui.confirming_restore {
            body = body
                .child(
                    div()
                        .debug_selector(|| "snapshot-confirm".to_string())
                        .w_full()
                        .p_3()
                        .rounded(px(tokens::CARD_RADIUS))
                        .border_1()
                        .border_color(rgba((tokens::DANGER << 8) | 102))
                        .bg(rgba(tokens::DIFF_DEL_RGBA))
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(tokens::BODY))
                                .text_color(rgb(tokens::DANGER))
                                .child("恢复会覆盖当前内容。回退前会保存当前版本，若文件再次变化，整组停止。"),
                        )
                        .child(
                            div()
                                .text_size(px(tokens::BODY))
                                .text_color(rgb(tokens::TEXT))
                                .child(ui.selected.join("、")),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap_2()
                                .flex_wrap().justify_end().child(snapshot_button(
                                    "取消",
                                    "snapshot-cancel-confirm",
                                    false,
                                    !busy,
                                    Self::cancel_restore_confirmation,
                                    cx,
                                )).child(snapshot_button(
                                    "确认回退所选源码",
                                    "snapshot-confirm-restore",
                                    true,
                                    !busy,
                                    Self::confirm_restore_selected,
                                    cx,
                                )),
                        ),
                );
        } else {
            body = body.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(snapshot_button(
                        if ui.restoring {
                            "回退中…".to_string()
                        } else {
                            format!("回退所选 {} 份源码…", ui.selected.len())
                        },
                        "snapshot-restore",
                        true,
                        !busy && !ui.selected.is_empty(),
                        Self::request_restore_selected,
                        cx,
                    ))
                    .child(snapshot_button(
                        "清空选择",
                        "snapshot-clear-selection",
                        false,
                        !busy && !ui.selected.is_empty(),
                        Self::clear_snapshot_selection,
                        cx,
                    )),
            );
        }
        body
    }
}
