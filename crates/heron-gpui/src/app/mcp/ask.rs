//! Lifecycle of one user-approved question, bound to one connection.
use super::*;
use heron_mcp::desktop::DesktopJobProgress;
use heron_mcp::selection_task::{Intent, SelectionAnswer, MAX_PARTS};
use std::cell::Cell;

pub(super) struct TaskState {
    pub job: Box<SelectionTask>,
    pub reading: bool,
    pub answer: Option<SelectionAnswer>,
    pub selected: Option<usize>,
    pub revealed_in: Cell<Option<gpui::Size<gpui::Pixels>>>,
    pub preview: Option<heron_domain::links::PageArea>,
    pub source_located: bool,
    pub ignored: HashSet<usize>,
    pub accepted: Cell<Option<(u64, [bool; MAX_PARTS])>>,
}

impl TaskState {
    pub fn new(job: Box<SelectionTask>) -> Self {
        Self {
            job,
            reading: false,
            answer: None,
            selected: None,
            revealed_in: Cell::new(None),
            preview: None,
            source_located: false,
            ignored: HashSet::new(),
            accepted: Cell::new(None),
        }
    }

    pub fn expired(&self) -> bool {
        self.answer.is_none() && self.job.expires <= now_ms()
    }
}

pub(super) fn heading(label: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(px(tokens::BODY))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(tokens::TEXT))
        .whitespace_normal()
        .child(label.into())
}

pub(super) fn section_title(label: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(px(tokens::BODY))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(tokens::TEXT))
        .whitespace_normal()
        .child(label.into())
}

pub(super) fn caption(label: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(px(tokens::CAPTION))
        .text_color(rgb(tokens::MUTED))
        .line_height(px(19.))
        .whitespace_normal()
        .child(label.into())
}

fn task_title(intent: Intent) -> &'static str {
    match intent {
        Intent::Explain => "找对应代码",
        Intent::Split => "按步骤细分",
    }
}

impl HeronApp {
    pub(in crate::app) fn open_selection_assistant(&mut self, cx: &mut Context<Self>) {
        self.mcp_ui.open = true;
        self.mcp_ui.field.clear_input_focus();
        cx.notify();
    }

    pub(super) fn mcp_apply_task(&mut self, progress: Option<&DesktopJobProgress>) {
        let Some(state) = self.mcp_ui.task.as_mut() else {
            return;
        };
        let Some(progress) = progress.filter(|p| p.id == state.job.id) else {
            return;
        };
        if state.expired() || state.answer.is_some() {
            return;
        }
        match progress.stage.as_str() {
            "reading" => {
                state.reading = true;
                self.mcp_ui.status = None;
            }
            "returned" => {
                match SelectionAnswer::parse(&progress.result, state.job.paper_lines.len()) {
                    Ok(answer) => {
                        state.answer = Some(answer);
                        self.mcp_ui.scroll.set_offset(point(px(0.), px(0.)));
                        self.mcp_ui.status = None;
                        self.mcp_ui.error = None;
                    }
                    Err(_) => {
                        self.mcp_ui.error = Some("没有收到可核对的结果，请重新发送选区。".into());
                        self.mcp_ui.task = None;
                    }
                }
            }
            _ => (),
        }
    }

    fn send_selection_task(
        &mut self,
        intent: Intent,
        preview: &CurrentSelectionSnapshot,
        cx: &mut Context<Self>,
    ) {
        if self.mcp_ui.busy
            || self.mcp_ui.task.is_some()
            || self.mcp_ui.request.is_some()
            || self.mcp_ui.connected.is_none()
            || !self.mcp_connection_allowed()
        {
            return;
        }
        let result = self
            .analysis_selection_snapshot(true)
            .and_then(|mut selection| {
                selection.captured_at = preview.captured_at;
                if self.selection_is_dragging() || selection != *preview {
                    return Err("选区已改变，请核对后重新发送。".into());
                }
                SelectionTask::new(intent, selection)
            });
        self.mcp_ui.error = None;
        self.mcp_ui.status = None;
        match result {
            Ok(task) => {
                self.mcp_ui.busy = true;
                self.mcp_send_command(McpCommand::Dispatch(Box::new(task), None), cx);
            }
            Err(error) => self.mcp_ui.error = Some(error),
        }
        cx.notify();
    }

    fn copy_task_question(&mut self, cx: &mut Context<Self>) {
        let Some(task) = &self.mcp_ui.task else {
            return;
        };
        if task.expired() || task.answer.is_some() {
            return;
        }
        let purpose = match task.job.intent {
            Intent::Explain if task.job.paper_lines.is_empty() => {
                "解释所选代码，说明输入、输出和关键步骤。可用 heron_lookup_line 核对已有的论文关联。"
            }
            Intent::Explain => {
                "解释这段选区的含义，定位最直接的实现，说明具体文件、函数、行号与依据。公式中的符号与变量请用 bindings 配对。"
            }
            Intent::Split => {
                "把论文框按算法步骤细分，逐段解释并对应到最短的源码范围，每一步单独作为候选。公式中的符号与变量请用 bindings 配对。"
            }
        };
        self.mcp_copy_text(format!("请调用 Heron 的 heron_take_task，处理刚发出的任务。{purpose} 用 heron_find_code 查证，在这里回答我，并用 heron_submit_result 把回答和候选送回 Heron。证据不足请说明，不要猜测或修改文件。"),"已复制问题，粘贴到刚才配对的 AI 会话即可。",cx);
    }

    pub(super) fn end_mcp_task(&mut self, cx: &mut Context<Self>) {
        if self.mcp_ui.busy {
            return;
        }
        let Some(task) = &self.mcp_ui.task else {
            return;
        };
        if task.answer.is_some() || task.expired() {
            self.mcp_ui.task = None;
            self.mcp_ui.scroll.set_offset(point(px(0.), px(0.)));
            self.mcp_ui.error = None;
            self.mcp_ui.status = None;
        } else {
            let id = task.job.id.clone();
            self.mcp_ui.busy = true;
            self.mcp_send_command(McpCommand::CancelTask(id), cx);
        }
        cx.notify();
    }

    pub(super) fn render_mcp_task(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut panel = mcp_section("mcp-question");
        if let Some(state) = self.mcp_ui.task.as_ref() {
            if let Some(answer) = &state.answer {
                return self.render_mcp_review(state, answer, cx);
            }
            panel = panel
                .child(heading(if state.job.paper_lines.is_empty() {
                    "解释这段代码"
                } else {
                    task_title(state.job.intent)
                }))
                .child(caption(heron_domain::selection::snapshot_title(
                    &state.job.selection,
                )));
            if state.expired() {
                return panel
                    .child(caption("任务已过期，外部 AI 不能再检索本次源码。"))
                    .child(action_button(
                        "返回选区",
                        "mcp-task-close",
                        ButtonKind::Secondary,
                        true,
                        Self::end_mcp_task,
                        cx,
                    ))
                    .into_any_element();
            }
            return panel
                .child(
                    div()
                        .text_size(px(tokens::BODY))
                        .text_color(rgb(tokens::ACCENT))
                        .child(if state.reading {
                            "AI 已领取，等待回复"
                        } else {
                            "等待外部 AI 领取"
                        }),
                )
                .child(caption(if state.reading {
                    "可以继续阅读。回复后会在这里显示，未经确认不会生成关联。"
                } else {
                    "复制问题并粘贴到已配对的 AI 会话。MCP 不会自动启动模型。"
                }))
                .child(caption(format!(
                    "本次任务{}",
                    format_remaining(state.job.expires)
                )))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .when(!state.reading, |row| {
                            row.child(action_button(
                                "复制问题",
                                "mcp-task-copy",
                                ButtonKind::Primary,
                                !self.mcp_ui.busy,
                                Self::copy_task_question,
                                cx,
                            ))
                        })
                        .child(action_button(
                            "取消任务",
                            "mcp-task-cancel",
                            ButtonKind::Secondary,
                            !self.mcp_ui.busy,
                            Self::end_mcp_task,
                            cx,
                        )),
                )
                .into_any_element();
        }
        panel = panel.child(heading("当前选区"));
        if self.selection_is_dragging() {
            return panel
                .child(caption("松开鼠标后可以核对并发送选区。"))
                .into_any_element();
        }
        let snapshot = match self.analysis_selection_snapshot(true) {
            Ok(s) if !s.empty => Arc::new(s),
            Ok(_) => {
                return panel
                    .child(caption("框选论文、点选已有框，或在右侧选择代码。"))
                    .into_any_element()
            }
            Err(error) => return panel.child(caption(error)).into_any_element(),
        };
        let paper = snapshot.theory_ranges.first();
        if let Some(item) = paper {
            let page = item
                .area
                .as_ref()
                .map(|r| format!(" · 第 {} 页", r.page))
                .unwrap_or_default();
            panel = panel.child(caption(format!("{}{page}", item.path))).child(
                div()
                    .p_2()
                    .bg(rgb(tokens::SIDEBAR))
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .text_size(px(tokens::BODY))
                    .line_height(px(20.))
                    .whitespace_normal()
                    .child(heron_domain::selection::clip(&item.quote.text, 250)),
            );
            if item.quote.text.trim().is_empty() {
                return panel
                    .child(caption(
                        "框内没有可读文字。请改选带文字层的段落，或选择代码。",
                    ))
                    .into_any_element();
            }
        }
        if let Some(code) = snapshot.code_ranges.first() {
            panel = panel
                .child(caption(format!(
                    "代码 · {}{}",
                    code.label,
                    if code.buffer_dirty {
                        " · 含未保存修改"
                    } else {
                        ""
                    }
                )))
                .child(caption(selection_excerpt(&code.snippet)));
        }
        if let Some(link) = snapshot.links.iter().find(|l| l.link_id.is_some()) {
            panel = panel.child(caption(format!("已存关联 · {}", link.code.label())));
        }
        if paper.is_none() && snapshot.code_ranges.is_empty() {
            return panel
                .child(caption("请先点选具体的论文框或代码段。"))
                .into_any_element();
        }
        if let Err(error) = SelectionTask::check_input(Intent::Explain, &snapshot) {
            return panel.child(caption(error)).into_any_element();
        }
        let ready = !self.mcp_ui.busy && self.mcp_ui.heartbeat > 0 && self.mcp_connection_allowed();
        let ask = snapshot.clone();
        let split = paper.is_some();
        panel.child(caption("点击下方操作会分享选区原文、相关代码与批注，并允许本次任务只读检索 code/ 下的源码，最长 10 分钟。"))
            .child(div().flex().flex_wrap().gap_2().child(action_button(
                if split {task_title(Intent::Explain)}else{"解释这段代码"},"mcp-task-explain",ButtonKind::Primary,ready,
                move|app,cx|app.send_selection_task(Intent::Explain,&ask,cx),cx))
                .when(split,|row|row.child(action_button(task_title(Intent::Split),"mcp-task-split",ButtonKind::Secondary,ready,
                    move|app,cx|app.send_selection_task(Intent::Split,&snapshot,cx),cx))))
            .into_any_element()
    }
}
